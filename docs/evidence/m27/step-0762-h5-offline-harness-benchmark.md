# STEP-0762 — M27 H5 离线臂：可复现 harness AI 任务套件 + 确定性评分器

日期：2026-12-22。任务：M27（M105），交付 **H5 离线臂**——一个可复现的 Harness-AI 任务套件与确定性评分器。本轮只新增 `ai-eval/harness-v1/**`、`tools/harness-eval/**`、本文档与 `step-0762-h5-offline-harness-benchmark.json`，并只改写 `docs/plans/M27-harness-ai-script-orchestration.md` 的**门 6** 一条。**既有 `ai-eval/` 文件逐字节未动。**

工具链：Windows + MSVC 工具链（host 不支持 MinGW），Rust 1.100.0。构建产物在 `C:/sico-build/wt-105`（`debug/sico.exe`、`runner/debug/sico-runner.exe`、`runner/debug/process_helper.exe`）。

## 0. 诚实边界（先说结论）

- **没有把估算的模型分数当成绩。** 本轮没有任何模型实际作答：live-model 比较臂仍是 `blocked-external-evidence`，因为它需要凭据型模型适配器与一个可辨认的模型快照，本仓库不提供。**本套件内不记录、也不估算任何模型分数。**
- **`synthetic: true` 的 fixture 只是评分器自测**，用于证明评分器会拒绝错误产物、一字节变异与结构非法 run，并证明 prompt packet 是确定性的。fixture 结果保持 `synthetic: true` / `official_comparison: false`，**永不**作为官方比较。
- 没有凭据、没有外网端点：HTTP 任务只走 **loopback 私有端点**（`http+private://127.0.0.1:<port>`），端口由评分器随机取一个空闲端口，进程结束即停。
- `sico run --profile harness` 的 CLI 只有 `--fs-read-root` / `--fs-write-root` / `--allow-net HOST:PORT`，**没有** `--allow-exec` 与 `--allow-endpoint`。因此 **subprocess-orchestration 与 http-json-check 的产物在 `sico build --profile script-v0` 出 wasm 后，直接由 `sico-runner` 执行**（见 §2 表格）。`sico run` 不拥有这些授权旗标，这不是能力缺口，是 CLI 面与 runner 面的分工。

## 1. 套件结构

```
ai-eval/harness-v1/
  protocol.json            协议 sico-harness-eval-v1（schema_version 1，16 任务，5 类别，3 评分规则）
  README.md                套件说明、类别表、规则说明、诚实边界
  run-format.md            run 文档契约（model / fixture 两种 kind）
  tasks/                   每类别一个 manifest（*.json，schema_version 1 + category + tasks[]）
  guides/harness-scripting.md   script-v0 语法速查 + 硬约束（无 Text `+`、无数字 `+`/`-`、无 re-let、无 else 内 let、enum 不用 ==、list.length 只吃 List[Text] 等）
  expected/                13 个 .sico 参考源 + 5 个 .json 参考产物
  fixtures/                pass-run / fail-run / mutated-run / invalid-run（synthetic）
  runs/                    （空，等待真实 run）
tools/harness-eval/
  harness-eval-common.ps1      共享函数（UTF-8 JSON、规范化、SHA-256、任务清单读取）
  validate-harness-eval.ps1    套件结构断言（协议 id、16 任务、类别计数、唯一 task_id、文件存在、规则合法）
  prepare-harness-eval.ps1     生成 prompt packet（含防泄漏断言）
  score-harness-eval.ps1       确定性评分器
  verify-harness-expectations.ps1  用真实工具链复验 16 个参考产物，落证据 JSON
  make-harness-fixtures.ps1    生成 4 个 fixture run（可复现）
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
- AUTH-003 是**负例**：真实编译器的类型门会拒绝缺 `size` 字段的 `WalkEntry`，check exit 1 + `E2028`。评分器对 check 模式只要求 **exit_code 一致**且 stderr 里的 `E\d+` 码一致；`E2028` 是观测值，评分器不断言它等于 2028 这个具体数字。
- 5 个 `structured-json-match-v1` 任务的 run stdout 与 `expected/*.json` **逐字段一致**（由评分器断言）。

## 3. 评分器自测（`test-harness-eval.ps1`）

27 条断言全部通过；`HARNESS_EVAL_TEST_OK assertions=27`。

- **pass-run**（16 份产物 = 规范参考产物）：`synthetic=true`、`official_comparison=false`、`summary.fully_correct_attempts=16/16`、`summary.score=1.0`。
- **fail-run**（每份产物故意错）：`fully_correct_attempts=0/16`、`score=0.0`，且逐任务给出正确失败类：`HARNESS-FS-AUDIT-001` → `canonical-source-mismatch`；`HARNESS-LOG-JSON-001` → `structured-json-invalid`；`HARNESS-FS-AUDIT-004` → `structured-json-extra-field`；`HARNESS-LOG-JSON-003` → `structured-json-missing-field`；`HARNESS-AUTH-001` → `diagnostic-exit-code-mismatch`；`HARNESS-AUTH-003` → `diagnostic-code-mismatch`。
- **mutated-run**（`HARNESS-FS-AUDIT-002.sico` 一字节 `walk`→`wall`，其余 15 份正确）：`fully_correct_attempts=15/16`；变异任务被判 `canonical-source-mismatch`，`HARNESS-FS-AUDIT-001` 仍判正确。
- **invalid-run**（重复 `attempt_id`、缺 task/repetition 键）：评分器在打分前就 **throw 拒绝**。
- **确定性**：两次 `prepare-harness-eval.ps1` 输出逐字节相等，`sha256_a = sha256_b = 3167cd6973598a257f0bab1208136a6080940af72526d453bcaff3faa5d7fdbf`。
- **防泄漏**：prompt packet 中不含 `ai-eval/harness-v1/expected/`、不含 `ai-eval/harness-v1/fixtures/`，且非诊断任务不含期望产物正文。

`validate-harness-eval.ps1` 输出 `HARNESS_EVAL_VALIDATE_OK protocol=sico-harness-eval-v1 tasks=16`。

## 4. 本轮未做 / 残留

- **live-model 臂未做**，仍是 `blocked-external-evidence`（需模型适配器与模型快照；见门 6）。`ai-eval/harness-v1/runs/` 保持空目录。
- 本轮**没有**跑 `-Scope core` / `runner` / `ui` / `match`（本轮只增文档、JSON、PowerShell 与 Sico 源码，未改任何 Rust crate）。`-Scope docs` 实跑结果：

  ```text
  [PASS] validate-step-0124 (0.3s)
    STEP_0124_OK milestones=M14-M28 steps=unreserved layers=language,web-ui,native-automation,external-vision-model,external-applications,production-engineering,platform-breadth-language-v1,compiler-self-host,language-v1-batch-3,native-ui-mechanism,release-v1-completion,external-pdf-document-processing,harness-ai-script-orchestration,native-ui-interaction-motion-controls
  [PASS] validate-v1-version-single-source (0.1s)
    V1_VERSION_SINGLE_SOURCE_OK version=0.1.0 source=Cargo.toml cli=env!CARGO_PKG_VERSION docs=2 installer_gate=preserved binary=not-required
  [PASS] user-guide switcher (0.9s)
    OK: 28 files checked across 14 pairs, all conform to the standard switcher line
  [PASS] status-truth guard (0.2s)
    STATUS_TRUTH_OK
  [PASS] git diff --check (0.2s)
  [PASS] validate-release-gate-contract (1.1s)
    VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10
  VERIFY_OK scope=docs
  ```
- 既有 `ai-eval/` 语料逐字节未动：`tools/validate-ai-eval.ps1` 仍输出 `AI_EVAL_DATASET_OK protocol=v1 tasks=96 generation=30 understanding=30 repair=36 A0=32 B=32 C=32`。
- 临时目录与证据 JSON 中的一次性端口号属运行痕迹；端口每次由 `verify-harness-expectations.ps1` 随机取空闲端口，因此 **JSON 里的 `loopback_port` 每次运行都不同**（内容不变）。