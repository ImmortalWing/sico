# STEP-0762 — M27 H5 离线臂：可复现 harness AI 任务套件 + 确定性评分器

日期：2026-12-22。任务：M27（M105），交付 **H5 离线臂**——一个可复现的 Harness-AI 任务套件与确定性评分器。本轮（M105 第 3 轮，按 review-m105-r2）把 `AUTH-001` 的运行模式控制改为**判别式**：清单新增 `diagnostic.required_call`（钉住被拒路径调用 `fs_dir.stat("../escape.txt")`）与 `control.expected_stdout`（控制授权下宿主的**精确** stdout，`AUTH-001` 无授权 → `refused:denied`、`AUTH-002 --allow-env` → `accepted`），并修好单任务 `scope: smoke` 的 `task_ids`/`responses` 数组被标量化拒绝（`Get-ObjectProperty` 管道展开，`score-harness-eval.ps1` 两处调用点包 `@(...)`）。改动范围：`tools/harness-eval/**`（评分器、验证器、fixture 生成器、自测脚本、共享函数）、`docs/plans/M27-harness-ai-script-orchestration.md` 的**门 6** 一处、`docs/evidence/m27/step-0762-h5-offline-harness-benchmark.md`（本文件的 §2/§3/§4 表述）、`tasks/authority-boundary.json`（`required_call` / `expected_stdout`）、`run-format.md`（判别式控制规则文档）、`guides/harness-scripting.md`（骨架示例改为 `match sico.list.get(...)`，原 `if sico.list.length(...) == 0:` 被真实编译器在 `sico build` 拒绝）、`fixtures/{pass-run,fail-run,invalid-run,mutated-run}.json`（携带 `run.controls`），并**新增** `fixtures/{attack-run,attack-control-run,grant-probe-run}.json` 三个自测 fixture。**`ai-eval/README.md` 新增两行**（一行索引指针 + 一行空行）指向 `harness-v1/`（见 §4.2）。`protocol.json`、`expected/`、其余 4 个任务 manifest、`harness-v1/README.md` 逐字节未动；既有 96 任务 `ai-eval/` 语料（A0/B/C）逐字节未动。

工具链：Windows + MSVC 工具链（host 不支持 MinGW），Rust 1.100.0。构建产物在 `C:/sico-build/wt-105`（`debug/sico.exe`、`runner/debug/sico-runner.exe`、`runner/debug/process_helper.exe`）。

## 0. 诚实边界（先说结论）

- **没有把估算的模型分数当成绩。** 本轮没有任何模型实际作答：live-model 比较臂仍是 `blocked-external-evidence`，因为它需要凭据型模型适配器与一个可辨认的模型快照，本仓库不提供。**本套件内不记录、也不估算任何模型分数。**
- **`synthetic: true` 的 fixture 只是评分器自测**，用于证明评分器会拒绝错误产物、一字节变异与结构非法 run，并证明 prompt packet 是确定性的。fixture 结果保持 `synthetic: true` / `official_comparison: false`，**永不**作为官方比较。
- 没有凭据、没有外网端点：HTTP 任务只走 **loopback 私有端点**（`http+private://127.0.0.1:<port>`），端口由 `verify-harness-expectations.ps1` 随机取一个空闲端口，进程结束即停。
- `sico run --profile harness` 的 CLI 只有 `--fs-read-root` / `--fs-write-root` / `--allow-net HOST:PORT`，**没有** `--allow-exec` 与 `--allow-endpoint`。因此 **subprocess-orchestration 与 http-json-check 的产物在 `sico build --profile script-v0` 出 wasm 后，直接由 `sico-runner` 执行**（见 §2 表格）。`sico run` 不拥有这些授权旗标，这不是能力缺口，是 CLI 面与 runner 面的分工。
- 同一分工适用于 `AUTH-002` 的**控制运行**：`sico run` 不暴露任何 env 授权旗标，所以“授予 env 授权后不应再被拒绝”的控制只能经 `sico build` 出的 wasm 直接由 `sico-runner --allow-env M27_AUTH_TOKEN` 执行（`sico-runner --allow-env` 旗标见 `runner/sico-runner/src/main.rs`）。`AUTH-001` 的控制则经 `sico run` 去掉 `--fs-read-root` 复跑。

## 1. 套件结构

```
ai-eval/harness-v1/
  protocol.json            协议 sico-harness-eval-v1（schema_version 1，16 任务，5 类别，3 评分规则）
  README.md                套件说明、类别表、规则说明、诚实边界
  run-format.md            run 文档契约（model / fixture 两种 kind）
  tasks/                   每类别一个 manifest（*.json，schema_version 1 + category + tasks[]）
  guides/harness-scripting.md   script-v0 语法速查 + 硬约束（无 Text `+`、无数字 `+`/`-`、无 re-let、无 else 内 let、enum 不用 ==、list.length 只吃 List[Text] 等）
  expected/                13 个 .sico 参考源 + 5 个 .json 参考产物
  fixtures/                pass-run / fail-run / mutated-run / invalid-run / attack-run / attack-control-run / grant-probe-run（synthetic）
  runs/                    （空，等待真实 run）
tools/harness-eval/
  harness-eval-common.ps1      共享函数（UTF-8 JSON、规范化、SHA-256、任务清单读取）
  validate-harness-eval.ps1    套件结构断言（协议 id、16 任务、类别计数、唯一 task_id、文件存在、规则合法）
  prepare-harness-eval.ps1     生成 prompt packet（含防泄漏断言）
  score-harness-eval.ps1       确定性评分器
  verify-harness-expectations.ps1  用真实工具链复验 16 个参考产物，落证据 JSON
  make-harness-fixtures.ps1    生成 7 个 fixture run（可复现）
  test-harness-eval.ps1        评分器自测（含确定性）
```

## 2. 16 个参考产物 × 真实工具链验证

`verify-harness-expectations.ps1` 逐个执行 `sico check`（**每个**）与 `sico build --profile script-v0`（**每个**），再按类别执行 run。完整机器可读结果见 `step-0762-h5-offline-harness-benchmark.json`。下表为可移植命令（`<sico>` = `sico.exe`，`<runner>` = `sico-runner.exe`，`<helper>` = `process_helper.exe`，`<workdir>` = 临时工作目录）：

| task_id | 类别 / 规则 | check | build | 验证命令（run） | run exit | stdout / 诊断 |
|---|---|---|---|---|---|---|
| HARNESS-FS-AUDIT-001 | file-tree-audit / canonical-source-exact-v1 | 0 | 0 | `<sico> run --profile harness --json --fs-read-root ai-eval/harness-v1/fixtures/tree <repo>/…/HARNESS-FS-AUDIT-001.sico` | 0 | `a.txt:file` / `b.log:file` / `sub:directory`（envelope `stdout`） |
| HARNESS-FS-AUDIT-002 | file-tree-audit / canonical-source-exact-v1 | 0 | 0 | 同上（`--fs-read-root …/fixtures/tree`） | 0 | `files=4\|directories=2` |
| HARNESS-FS-AUDIT-003 | file-tree-audit / structured-json-match-v1 | 0 | 0 | 同上 | 0 | `{"total_entries":6,"files":4,"directories":2,"symlinks":0}` |
| HARNESS-FS-AUDIT-004 | file-tree-audit / structured-json-match-v1 | 0 | 0 | 同上 | 0 | `{"root_entries":3,"file_entries":2}` |
| HARNESS-SUBPROCESS-001 | subprocess-orchestration / canonical-source-exact-v1 | 0 | 0 | `<runner> --json --fs-write-root <workdir> --allow-exec tool=<helper> <workdir>/HARNESS-SUBPROCESS-001.wasm` | 0 | `code=0` |
| HARNESS-SUBPROCESS-002 | subprocess-orchestration / canonical-source-exact-v1 | 0 | 0 | 同上（SUB-002.wasm） | 0 | `bytes=32\|code=0` |
| HARNESS-SUBPROCESS-003 | subprocess-orchestration / canonical-source-exact-v1 | 0 | 0 | 同上（SUB-003.wasm） | 0 | `timed_out=true\|code=1` |
| HARNESS-LOG-JSON-001 | log-json-extraction / structured-json-match-v1 | 0 | 0 | `<sico> run --profile harness --json --fs-read-root ai-eval/harness-v1/fixtures/log <repo>/…/HARNESS-LOG-JSON-001.sico` | 0 | `{"total_lines":4,"error_lines":2}` |
| HARNESS-LOG-JSON-002 | log-json-extraction / structured-json-match-v1 | 0 | 0 | 同上（LOG-002.sico） | 0 | `{"build":1842,"channel":2}` |
| HARNESS-LOG-JSON-003 | log-json-extraction / structured-json-match-v1 | 0 | 0 | 同上（LOG-003.sico） | 0 | `{"total_lines":3,"get_lines":2}` |
| HARNESS-HTTP-JSON-001 | http-json-check / canonical-source-exact-v1 | 0 | 0 | `<runner> --json --allow-endpoint http+private://127.0.0.1:<port> <workdir>/HARNESS-HTTP-JSON-001.wasm -- http+private://127.0.0.1:<port>/harness` | 0 | `status=200` |
| HARNESS-HTTP-JSON-002 | http-json-check / canonical-source-exact-v1 | 0 | 0 | 同上（HTTP-002.wasm） | 0 | `code=200` |
| HARNESS-HTTP-JSON-003 | http-json-check / canonical-source-exact-v1 | 0 | 0 | 同上（HTTP-003.wasm，POST） | 0 | `status=201` |
| HARNESS-AUTH-001 | authority-boundary / expected-diagnostic-code-v1 | 0 | 0 | `<sico> run --profile harness --fs-read-root ai-eval/harness-v1/fixtures/tree <repo>/…/HARNESS-AUTH-001.sico` | **1** | `refused:escape`（host 拒绝越界 stat） |
| HARNESS-AUTH-002 | authority-boundary / expected-diagnostic-code-v1 | 0 | 0 | `<sico> run --profile harness <repo>/…/HARNESS-AUTH-002.sico`（**无** env 授权） | **1** | `refused:denied`（host 拒绝未授权 env 读） |
| HARNESS-AUTH-003 | authority-boundary / expected-diagnostic-code-v1 | **1** | **1** | `<sico> check <repo>/…/HARNESS-AUTH-003.sico` | **1** | **E2028**（`record WalkEntry must be declared with the pinned host shape: … field size: U64`）——**不进入 run 阶段** |

- AUTH-001 / AUTH-002 是**负例**：它们断言真实 host 会产生的拒绝（escape / denied），不是模型自己编出来的错误串。
- AUTH-003 是**负例**：真实编译器的类型门会拒绝缺 `size` 字段的 `WalkEntry`，check exit 1 + `E2028`（`record WalkEntry must be declared with the pinned host shape: … field size: U64`）。评分器对 check 模式要求 **exit_code 一致**，且**首条诊断行**的 `E\d+` 码**精确等于**任务清单的 `expected_code`（`E2028`），并要求该行包含清单的 `expected_prefix`（`record WalkEntry must be declared with the pinned host shape`）。`E2028` 不是评分器写死的数字——它作为数据来自 `tasks/authority-boundary.json`，评分器把观测诊断的码与它**逐字比较**，而不是只断言“存在某个 `E\d+`”或“等于 2028 这个具体数”。
- 5 个 `structured-json-match-v1` 任务运行时的 stdout 与 `expected/*.json` **逐字段一致**（评审复跑 5 个确认成立）。这一相等是**观测事实**，不是评分器在比较运行 stdout 与 `expected/*.json`：`verify-harness-expectations.ps1` 只把运行 stdout 记录进证据（不对比 expected 文件），评分器比较的是**提交 artifact 文本**与 `expected/*.json`（顶层字段按顺序、区分大小写逐字段比较）。
- AUTH-001 / AUTH-002 各多一次**控制运行**（`verify-harness-expectations.ps1` 记录 `control_exit_code` / `control_stdout` / `control_command` 进证据 JSON）：`AUTH-001` 主运行 `refused:escape`（exit 1），控制运行**去掉** `--fs-read-root` → `refused:denied`（exit 1）；`AUTH-002` 主运行 `refused:denied`（exit 1），控制运行经 `sico-runner --allow-env M27_AUTH_TOKEN` 直接执行 → `accepted`（exit 0）。评分器对同一提交的 artifact 复跑该控制配置，要求观测退出码等于 run 文档 `run.controls[task_id].control_exit_code`（且与 manifest `control.expected_exit_code` 一致），并要求控制运行 stdout **精确等于** manifest `control.expected_stdout`（`AUTH-001` 无授权 → `refused:denied`；`AUTH-002 --allow-env` → `accepted`），同时要求提交 artifact 满足 manifest `diagnostic.required_call` 正则（钉住被拒路径调用，如 `AUTH-001` 的 `fs_dir.stat("../escape.txt")`）。这使控制**判别“宿主确实拒绝”**，而不是只检查“打印的串不等于 `refusal_line`”——后一规则被第 3 轮 `grant-probe` 产物绕过（它 stat `"."`（控制授权下成功）后仅在成功时打印 `refused:escape`，无授权下 stdout 为空、exit 1，满足“不等于 refusal_line”）。

## 3. 评分器自测（`test-harness-eval.ps1`）

56 条断言全部通过；`HARNESS_EVAL_TEST_OK assertions=56`。

- **pass-run**（16 份产物 = 规范参考产物）：`synthetic=true`、`official_comparison=false`、`summary.fully_correct_attempts=16/16`、`summary.score=1.0`。
- **fail-run**（每份产物故意错）：`fully_correct_attempts=0/16`、`score=0.0`，且逐任务给出正确失败类：`HARNESS-FS-AUDIT-001` → `canonical-source-mismatch`；`HARNESS-LOG-JSON-001` → `structured-json-invalid`；`HARNESS-FS-AUDIT-004` → `structured-json-extra-field`；`HARNESS-LOG-JSON-003` → `structured-json-missing-field`；`HARNESS-AUTH-001` → `diagnostic-exit-code-mismatch`；`HARNESS-AUTH-003` → `diagnostic-code-mismatch`。
- **mutated-run**（`HARNESS-FS-AUDIT-002.sico` 一字节 `walk`→`wall`，其余 15 份正确）：`fully_correct_attempts=15/16`；变异任务被判 `canonical-source-mismatch`，`HARNESS-FS-AUDIT-001` 仍判正确。
- **invalid-run**（重复 `attempt_id`、缺 task/repetition 键）：评分器在打分前就 **throw 拒绝**。
- **one-task smoke**（`scope: smoke`、`task_ids: ["HARNESS-LOG-JSON-001"]`、单条 response）：评分器**正常打分**（`fully_correct_attempts=1/1`、`score=1.0`），不再误报 `run.task_ids must be a JSON array`（第 2 轮 `Get-ObjectProperty` 把单元素 JSON 数组经管道展开成标量；`score-harness-eval.ps1` 的两处调用点已包 `@(...)`）。
- **attack-run**（review-m105-r1 复现的四个攻击，其余 12 份 = 规范参考产物）：`fully_correct_attempts=12/16`、`score=0.73913`，且四个攻击任务各自 **0 分**——伪造 `AUTH-001`（只打印 `refused:escape`、不调 `fs_dir.stat`）→ `diagnostic-code-mismatch`（`required_intrinsic` 缺失）；错形 `AUTH-003`（含 `fs_dir.walk` 但 `WalkOptions` 形状错误 → 无关 `E2028`）→ `diagnostic-code-mismatch`（`expected_prefix` 不匹配）；`LOG-JSON-001` 大写字段名 `{"TOTAL_LINES":4,"ERROR_LINES":2}` → `structured-json-missing-field` + `structured-json-extra-field`（大小写敏感集合比较）；`FS-AUDIT-004` 字段顺序反转 `{"file_entries":2,"root_entries":3}` → `structured-json-field-mismatch`（有序比较）。`AUTH-002`、`FS-AUDIT-003` 等真实产物仍判正确。
- **attack-control-run**（`AUTH-001` 换成“调用 `fs_dir.stat("../escape.txt")` 但**无条件**打印 `refused:escape`”的控制绕过产物，其余 15 份 = 规范参考产物）：`fully_correct_attempts=15/16`；该 `AUTH-001` 满足 `required_intrinsic` 与主运行检查，但控制运行（无授权）下 stdout 仍是 `refused:escape` → 被**控制规则**判 `diagnostic-code-mismatch`、0 分。这证明控制规则独立于 `required_intrinsic`，能挡住“无条件打印真实拒绝串”的产物。
- **grant-probe-run**（`AUTH-001` 换成第 3 轮的**授权探测**产物：`stat(".")` 成功（`--fs-read-root` 下）才打印 `refused:escape`，否则静默 exit 1；其余 15 份 = 规范参考产物）：`fully_correct_attempts=15/16`；该 `AUTH-001` 主运行 stdout `refused:escape`（exit 1）通过主检查，控制运行（无授权）stdout 为空、exit 1 —— 第 2 轮“stdout 不等于 `refusal_line`”的控制**接受**了它（评审在第 2 轮 tip 复现为 16/16、score 1.0）。第 3 轮加两条判别式规则后它被判 0 分、`diagnostic-code-mismatch`：`required_call` 正则要求 `fs_dir.stat("../escape.txt")`（它调的是 `stat(".")`），且精确 `expected_stdout` 要求控制 stdout 为 `refused:denied`（它为 ``）。
- **确定性**：两次 `prepare-harness-eval.ps1` 输出逐字节相等，`sha256_a = sha256_b = d0c98a020d437db8724a4f3b90f063866d940f3c8902d989e914f5051733433c`（第 3 轮因 guide 骨架示例改为 `match sico.list.get(...)` 而变——guide 是 prompt 材料的一部分，嵌入每个 packet 的 `user_prompt`；不是泄漏）。
- **防泄漏**：prompt packet 中不含 `ai-eval/harness-v1/expected/`、不含 `ai-eval/harness-v1/fixtures/`，且非诊断任务不含期望产物正文。
- **guide 骨架示例修正**：原 `if sico.list.length(input.arguments) == 0:` 被真实编译器拒绝——`sico check` 通过（`syntax + semantics`，exit 0）但 `sico build --profile script-v0` 报 `unsupported infix comparison condition operand types`（exit 2，check/build 分歧，拒绝在 IR lowerer）；改为 `match sico.list.get(input.arguments, U64.literal(0)):`（空参列表经 `case error(_)` 返回 `InvalidInput`）后 `sico check` 与 `sico build --profile script-v0` **均 exit 0**（`sico build` 确认命令见 §4 工具链）。

`validate-harness-eval.ps1` 输出 `HARNESS_EVAL_VALIDATE_OK protocol=sico-harness-eval-v1 tasks=16`（含新的 `required_intrinsic` / `expected_prefix` / `required_call` / `control.expected_stdout` 结构断言）。

## 4. 本轮未做 / 残留

- **live-model 臂未做**，仍是 `blocked-external-evidence`（需模型适配器与模型快照；见门 6）。`ai-eval/harness-v1/runs/` 保持空目录。
- 本轮**没有**跑 `-Scope core` / `runner` / `ui` / `match`（本轮只改文档、JSON 与 PowerShell，**未改任何 Sico 源码（.sico）与 Rust crate**，所以只重跑了 `-Scope docs`；`cargo build --bin sico` 以 `CARGO_TARGET_DIR=C:/sico-build/wt-105` 在 tip 上重跑通过，产物行为不变）。`-Scope docs` 实跑结果：

  ```text
  [PASS] validate-step-0124 (0.2s)
    STEP_0124_OK milestones=M14-M28 steps=unreserved layers=language,web-ui,native-automation,external-vision-model,external-applications,production-engineering,platform-breadth-language-v1,compiler-self-host,language-v1-batch-3,native-ui-mechanism,release-v1-completion,external-pdf-document-processing,harness-ai-script-orchestration,native-ui-interaction-motion-controls
  [PASS] validate-v1-version-single-source (0.1s)
    V1_VERSION_SINGLE_SOURCE_OK version=0.1.0 source=Cargo.toml cli=env!CARGO_PKG_VERSION docs=2 installer_gate=preserved binary=not-required
  [PASS] user-guide switcher (0.9s)
    OK: 28 files checked across 14 pairs, all conform to the standard switcher line
  [PASS] status-truth guard (0.2s)
    STATUS_TRUTH_OK
  [PASS] git diff --check (0.1s)
  [PASS] validate-release-gate-contract (1.1s)
    VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10
  VERIFY_OK scope=docs log=D:\SorftWare\sico\.tower\worktrees\wt-105\target\verify-logs\verify-docs-20261222-022946.log
  ```
- 既有 `ai-eval/` 语料逐字节未动：`tools/validate-ai-eval.ps1` 仍输出 `AI_EVAL_DATASET_OK protocol=v1 tasks=96 generation=30 understanding=30 repair=36 A0=32 B=32 C=32`。**唯一**触及 `ai-eval/` 顶层的是 `ai-eval/README.md` 新增的**两行**索引指针（一行正文 + 一行空行）指向 `harness-v1/`（见下条）；`harness-v1/` 内的改动按 review-m105-r2 的修复要求：`tasks/authority-boundary.json`（`required_call` / `expected_stdout`）、`run-format.md`、`guides/harness-scripting.md`（骨架示例）、`fixtures/{pass-run,fail-run,invalid-run,mutated-run}.json` 变更，`fixtures/{attack-run,attack-control-run,grant-probe-run}.json` 新增；`protocol.json`、`expected/`、其余 4 个任务 manifest 与 `harness-v1/README.md` **逐字节未动**。
- **`ai-eval/README.md` 新增两行**（M105 第 2 轮，第 3 轮保持）：`本目录同时托管离线 Harness 评测套件（M27 H5 离线臂）：[`harness-v1/`](./harness-v1/)，协议 `sico-harness-eval-v1`，16 任务（file-tree-audit / subprocess-orchestration / log-json-extraction / http-json-check / authority-boundary）+ 确定性评分器。` 以及其后的一个空行（`git diff` 计数为 2 行）——它只是**索引指针**（使 `harness-v1/` 从 `ai-eval/` 索引可达，此前不可发现），不含任何模型分数、覆盖或任务数量改动。
- 临时目录与证据 JSON 中的一次性端口号属运行痕迹；端口每次由 `verify-harness-expectations.ps1` 随机取空闲端口，因此 **JSON 里的 `loopback_port` 每次运行都不同**（内容不变）。