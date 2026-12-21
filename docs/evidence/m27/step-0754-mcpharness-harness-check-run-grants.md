# STEP-0754 — 证据：M27 gate 4c — `sico-mcp-server` 暴露 harness `check`/`run` 工具与显式授权

日期：2026-12-21。任务：M97（worktree `wt-97`，分支
`feat/mcpharness-expose-harness-check-and-run`，base `dev`）。

背景：M27 计划 §Phase H3（exit gate 4）要求「`sico-mcp-server` exposes harness-profile
check/run with explicit grant declarations so AI agents can author, check, dry-run, and
execute harness scripts in one loop」。gate 4c 此前 OPEN，因为
`crates/sico-mcp-server/src/lib.rs` 的 `TOOL_NAMES` 仍恰为
`inspect`/`validate_fix`/`plan_execution`/`summarize_execution`，AI 代理无法通过 MCP
执行 harness 脚本。本片新增 `harness_check` 与 `harness_run` 两个 MCP 工具，复用
STEP-0747 / M84 已落地的 `sico run --profile harness` 冻结预设与 `sico.run.summary.v0`
摘要——这是接线与授权，不是新的运行时工作。gate 4c 的状态由 tower 关闭，本片不自行改门。

范围：`crates/sico-mcp-server/**`（Cargo.toml、src/lib.rs、tests/harness_mcp.rs）、
`docs/evidence/m27/`（本证据）。

---

## 1. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `crates/sico-mcp-server/Cargo.toml` | 修改 | 增加 `sico-cli`（同 `tooling` 层，边界内合法）库依赖，用于进程内调用 `sico_cli::run` |
| `crates/sico-mcp-server/src/lib.rs` | 修改 | `TOOL_NAMES` 扩为 6；新增 `harness_check`/`harness_run` 工具、严格输入契约（deny-unknown-fields + 显式界）、显式授权默认拒绝（含空数组，见 §3b）、`--json` 摘要透传与编译诊断透传、`harness_run` 的 `dry_run`（编译不执行，见 §3c）、Windows 保留设备名拒绝；既有四个工具与 schema 不变 |
| `crates/sico-mcp-server/tests/harness_mcp.rs` | 新增 | 9 个端到端集成测试：schema 授权声明、授予的 check（干净/脏）、授予的 run 摘要透传、缺授权/空授权的类型化拒绝、编译失败诊断透传、dry-run（编译不执行 / profile 门失败）、未知字段/溢出/歧义授权/保留设备名拒绝 |
| `docs/evidence/m27/step-0754-*.md` | 新增 | 本证据 |

## 2. 设计要点

- **两个工具，四个动词**：`harness_check`（author 后的 check：解析 + 静态语义，零执行、
  零授权、零运行时代价——**注意：`sico check` 不运行 script-profile ABI 门
  `validate_script_declarations` 也不 codegen，因此 `clean:true` 不代表脚本在 harness
  profile 下可执行**，详见 §3c 修复）、`harness_run`（execute：真实执行并透传摘要）与
  `harness_run` 的 `dry_run`（真正的 harness-profile dry-run：经 `sico build --profile
  script-v0` 编译并在 script-profile 门下判定 `compiled`，不执行任何东西）。计划里的
  「author」由代理自身完成——脚本以内联 `source` 文本随调用传入，无需磁盘握手。
- **显式授权、默认拒绝**：`harness_run` 的 `input` 要求显式 `grants` 声明（schema 中
  `required: ["source","grants"]`，且 `grants` 带 `minItems: 1`、`maxItems: 16`）。
  `grants` 字段**缺席或为空数组** → 同一类型化拒绝
  `{ ok:false, error:{ code:"harness_grant_missing", ... } }`，**不启动任何执行**（review
  round 1 P1 修复：空数组此前会绕过守卫并以无授权旗标执行，现已与缺席走同一拒绝路径）。
  每个 grant 对象恰好声明一种权威（`fs-read-root` / `fs-write-root` / `allow-net`，各一），
  0 或 2+ 种、或未知种类（如 `spawn-shell`）→ `invalid_grant`/`invalid_input`。授权原样
  转发为 `sico run --profile harness --fs-read-root ...` 的显式标志，无隐式/环境权限。
- **进程内复用已验证路径，非第二引擎**：`harness_run` 经 `sico_cli::run` 在进程内调用
  `run --profile harness --json`（注入 stdin/stdout/stderr 缓冲），因此与 CLI 完全同构：
  同一内容寻址缓存、同一 grant 策略、同一 `sico.run.summary.v0` 摘要。`harness_check`
  经 `sico_cli::run` 调用 `check --json`，取 `sico.diagnostics.v0`。argv 全部由有界、
  调用方提供的字符串构成——从不经过 shell，从不拼接命令串。
- **边界纪律**：`source` ≤ 1 MiB（协议上限）；staging 文件名是单个有界路径组件
  （拒绝 `..`/分隔符/超长，**以及 Windows 保留设备名** `CON`/`PRN`/`AUX`/`NUL`/`COM1-9`/
  `LPT1-9`——含尾点与点后缀基名，大小写不敏感；否则 `dir\\NUL` 写入丢弃源、`sico check`
  读到空文件导致假 `clean:true`，见 §3c）；`grants` ≤ 16、每值 ≤ 4 KiB；`args` ≤ 64、
  每参 ≤ 4 KiB。
  **`harness_run`** 的响应有显式 2 MiB 上限（两条被捕获 guest 流各 ≤ 1 MiB 加上信封），
  超限返回 `response_too_large`；**`harness_check`** 无独立 2 MiB 守卫，其响应由 CLI 的
  100-诊断上限（实测约 40 KB）加 64 KiB stderr 截断间接有界（review round 1 note）。
  `harness_check` 拒绝任何 `grants` 字段（静态检查不授予任何东西）。staging 临时目录
  在 drop 时清理，不残留脚本。未知字段一律 `deny_unknown_fields` 拒绝。
- **既有工具不变**：四个 `sico.ai-tool.v0` 工具及其 schema 逐字未动（既有单测
  `initialize_negotiates_and_lists_the_registered_tools`（原
  `..._the_four_frozen_tools`，因工具数已为 6 而改名）、512-变异拒绝语料、
  真实 stdio 往返全部仍绿）；仅 `tools/list` 的计数断言改为 `TOOL_NAMES.len()`。

## 3. 契约与诚实性核对

- **默认拒绝的证据**：`harness_run_without_a_grant_declaration_is_a_typed_refusal` 断言
  `error.code == "harness_grant_missing"` 且响应中无 `summary` 字段（未执行）；
  `harness_run_with_an_empty_grant_declaration_is_a_typed_refusal`（review round 1 回归）
  对 `grants: []` 断言同一 `harness_grant_missing`，且无 `summary` 与 `exit_code`（未执行）。
- **编译失败证据**：`harness_run_surfaces_compiler_diagnostics_without_a_summary` 对缺失
  `end function` 的脚本断言 `ok:false`、非零 `exit_code`、`summary:null` 且
  `diagnostics` 非空（review round 1 修复：此前该路径返回无原因的
  `{ok:false, summary:null, stderr:""}`）。
- **授予的 run 非空跑**：`granted_harness_run_passes_the_sico_run_summary_through` 在
  runner 二进制缺失时**断言失败并给出构建提示**（review round 1 修复：此前静默早退导致
  空跑通过），保证 gate 4c 依赖的测试确实执行。
- **透传证据**：授予的 run 返回 `summary.schema == "sico.run.summary.v0"`、
  `summary.profile == "harness"`、`exit_code 0`、`stdout == "payload"`、
  `stdout_bytes 7`、`grants[0]["fs-read-root"] == <授予根>`；脚本自身的 `--` 参数
  （`alpha|beta`）也断言透传。staging 目录在响应后删除（临时目录清理）。
- **红线核对**：未改 runner/runtime/provider；未注入 env/secret；`sico.ai-tool.v0`
  表面（execute_value）仍是「有界输入、零副作用」的单一安全边界——harness 工具是
  唯一故意例外（编译/执行），并在 crate 文档注释中明示。模块边界校验
  `MODULE_BOUNDARIES_OK model=openjdk-style packages=31 exceptions=4`（`sico-cli` 属
  `tooling`，`sico-mcp-server → sico-cli` 为层内合法依赖）。

## 3b. 评审回合 1 修复（review-m97-r1：p1-1items / fix-then-merge）

评审于提交 1c04201 完成，确认：四个既有工具 schema 逐字不变、四组 limit+1 类型化拒绝、
模块边界、缺授权拒绝均复现；并亲自从 wt-97 以 `CARGO_TARGET_DIR=C:/sico-build/wt97-core`
运行 `tools/verify.ps1 -Scope core` → `VERIFY_OK`（见 §5）。要求修复项与处置：

- **P1（必修）空数组绕过默认拒绝**：`grants: []` 反序列化为 `Some(vec![])`，此前绕过
  缺授权守卫并以无授权旗标执行。修复：`harness_run` 将缺席**或空**授权统一走
  `harness_grant_missing` 类型化拒绝（不执行）；schema 增加 `minItems: 1`；新增回归测试
  `harness_run_with_an_empty_grant_declaration_is_a_typed_refusal`。
- **P2（同批）编译诊断透传**：`sico run --json` 在编译失败时向 stdout 写
  `sico.diagnostics.v0` 并退出非零、无摘要；此前响应为无原因的
  `{ok:false, summary:null, stderr:""}`。修复：无摘要可解析时透传诊断数组（响应新增
  `diagnostics` 字段）；新增测试 `harness_run_surfaces_compiler_diagnostics_without_a_summary`。
- **P2（同批）runner 缺失不再空跑**：`granted_harness_run_...` 在 runner 二进制缺失时改为
  **断言失败并提示构建命令**（此前 `eprintln! + return` 使 gate 4c 依赖的测试空跑通过）。
- **P2（同批）陈旧测试名**：`initialize_negotiates_and_lists_the_four_frozen_tools` →
  `initialize_negotiates_and_lists_the_registered_tools`（现断言 6 个工具）。
- **note：2 MiB 响应界的准确化**：仅 `harness_run` 有显式 2 MiB 守卫；`harness_check`
  由 CLI 100-诊断上限（约 40 KB）+ 64 KiB stderr 截断间接有界（见 §2 边界纪律）。

## 3c. 评审回合 2 修复（review-m97-r2：p2-2items / fix-then-merge）

评审于提交 36a5ccd 完成，确认回合 1 的 P1 真正闭合（含回退回归测试证明非空跑）、
`-Scope core` 在本机 tip 上 116/116 全绿。两处 P2（本片范围内）与一处 minor 处置：

- **P2（tower 决策）`harness_check` 非 harness-profile dry-run**：`sico check` 只做
  语法 + 静态语义，`validate_script_declarations`（script-profile ABI 门）只在 build/run
  路径运行，`check` 无 `--profile`；故 `clean:true` 不代表脚本在 harness profile 下可执行。
  修复（按 tower 决策落地真实 dry-run，而非仅改措辞）：`harness_run` 新增 `dry_run`
  （布尔、可选、默认 false）；为真时经 `sico build --profile script-v0`（该门确实运行）编译
  **不执行任何东西**，返回独立 schema `sico.mcp.harness_dry_run.response.v0` 的
  `{ executed:false, compiled, diagnostics, stderr }`——**无 run summary、无执行
  exit_code**，调用方不会误认为 run。授权仍 required（缺席/空 → 同一 `harness_grant_missing`
  类型化拒绝），grant 对象仍全量校验但**不转发**（`build` 无 grant 标志且不执行）。
  **注：`sico build` 无 `--json` 标志**（tower 建议的 `build --profile script-v0 --json`
  实际不存在，会触发 clap 拒绝）；故 `compiled` 来自 build 的退出码 + 其 stderr 文本
  （profile 门信息如 `script profile requires an explicit record ScriptInput
  declaration`），结构化 `diagnostics` 另由 `sico check --json` 提供。响应仍在 1 MiB 源 /
  2 MiB 响应界内。**响应字段变化**：`harness_run` 响应新增 `diagnostics` 字段（回合 1
  已加，成功时为空数组）；`harness_run` 的既有字段（`schema`/`ok`/`exit_code`/`summary`/
  `stderr`）含义不变；dry-run 走**独立 schema**，不改变 run 响应的任何既有字段。
  测试：`harness_dry_run_compiles_a_valid_script_without_executing`（`compiled:true`、
  `executed:false`、无 summary/exit_code——脚本读取缺失的 `data.txt`，真实 run 会
  read-denied，故证明未执行）、`harness_dry_run_fails_the_profile_gate_for_a_script_with_no_records`
  （空源：`compiled:false`、stderr 含 `ScriptInput`）、缺授权/空授权的 dry_run 仍为
  `harness_grant_missing`（并入两个拒绝测试）。
- **P2 Windows 保留设备名**：`staging_file_name` 此前接受字母数字/`.`/`_`/`-`，`NUL`/
  `nul`/`NUL.` 通过 → `fs::write(dir\\NUL, source)` 写入 NUL 设备、源被丢弃、`sico check`
  读到空文件 → 假 `clean:true`。修复：按 Windows 匹配规则（首个 `.` 前的基名，大小写不
  敏感）拒绝 `CON`/`PRN`/`AUX`/`NUL`/`COM1-9`/`LPT1-9`（含尾点与点后缀），类型化
  `invalid_input`（不可信输入，AGENTS.md §3 默认类型化拒绝）。测试：`NUL`/`nul`/`NUL.`/
  `com1`/`LPT9.txt` 均拒绝；同名合法的 `check.sico` 仍接受（不误伤）。
- **minor 空-on-success 断言**：`granted_harness_run_...` 现断言成功响应的 `diagnostics`
  为空数组（此前无测试覆盖）。

## 4. 验证命令与结果

| # | 命令 | 结果 |
|---|---|---|
| A | `cargo test -p sico-mcp-server`（全量：单测 + 集成） | **16 通过 / 0 失败**：既有 7 个单测（含 512-变异语料、真实 stdio 往返）全绿；新 9 个集成测试全绿 |
| B | `cargo clippy -p sico-mcp-server --all-targets` | **无警告**（回合 1 修复 `needless_pass_by_value`、`similar_names`、`or-patterns`、`len-zero`、underscore binding 共 5 处；回合 3 修复 `items_after_statements`、`needless_borrow` 共 2 处） |
| C | `cargo fmt -p sico-mcp-server --check` | **通过** |
| D | `tools/validate-module-boundaries.ps1` | **MODULE_BOUNDARIES_OK** model=openjdk-style packages=31 exceptions=4 |
| E | `tools/verify.ps1 -Scope docs` | **VERIFY_OK**：`validate-step-0124` → `STEP_0124_OK steps=unreserved`（既有语料未覆盖本次新增 STEP-0754，无预留冲突）、`validate-v1-version-single-source`、user-guide switcher、`check-status-truth`、`git diff --check`、`validate-release-gate-contract` 全部通过 |
| F | `tools/verify.ps1 -Scope core`（`CARGO_TARGET_DIR=C:/sico-build/wt97-core`） | **VERIFY_OK scope=core**（回合 1 修复后的 tip 上自行运行）：fmt PASS（2.9s）、clippy PASS（3.6s）、`cargo test --workspace` **116 passed / 0 failed / 0 timed out of 116 binaries**、`validate-module-boundaries` OK |
| G | `tools/verify.ps1 -Scope core`（`CARGO_TARGET_DIR=C:/sico-build/wt97-core-r3`） | **VERIFY_OK scope=core**（回合 2 修复后的 tip 上自行运行）：fmt PASS（3.1s）、clippy PASS（36.1s）、`cargo test --workspace` **116 passed / 0 failed / 0 timed out of 116 binaries**、`validate-module-boundaries` OK |

- A 的 9 个新集成测试：`harness_tools_are_listed_with_explicit_grant_declarations`、
  `granted_harness_check_reports_clean_and_dirty_scripts`、
  `granted_harness_run_passes_the_sico_run_summary_through`、
  `harness_run_without_a_grant_declaration_is_a_typed_refusal`、
  `harness_run_with_an_empty_grant_declaration_is_a_typed_refusal`（review round 1 回归）、
  `harness_run_surfaces_compiler_diagnostics_without_a_summary`（review round 1）、
  `harness_dry_run_compiles_a_valid_script_without_executing`（review round 2）、
  `harness_dry_run_fails_the_profile_gate_for_a_script_with_no_records`（review round 2）、
  `harness_inputs_refuse_unknown_fields_and_overflow`。每个测试将 server 作为真实 MCP
  stdio 子进程（`CARGO_BIN_EXE_sico-mcp-server`）驱动，`SICO_CACHE_DIR` 隔离、
  `SICO_RUNNER` 指向 worktree 内新建的 `runner/sico-runner/target/debug/sico-runner.exe`
  （同 commit 05d48fc 构建），脚本源随调用内联，不依赖外部夹具。其中仅
  `granted_harness_run_passes_the_sico_run_summary_through` 需要 runner 二进制（缺失即
  断言失败并提示构建）；check、缺授权拒绝、空授权拒绝、dry-run（编译不执行与
  profile 门失败）、编译诊断与溢出/保留设备名拒绝均无需 runner。
- 运行环境：Windows 主机，`rust-toolchain.toml` 1.100.0（MSVC），debug profile。

## 5. 未运行项 / 如实陈述

- **`tools/verify.ps1 -Scope core`（根 workspace 全量 fmt+clippy+test）**：首次提交时未自行
  运行——本机 D: 盘曾 100%（链接时 `LNK1180: 没有足够的磁盘空间完成链接`），worktree 拥有
  独立 `target/`，全量 `--workspace --all-targets --all-features` 构建需要数 GB 新增空间，
  当时不可行，已如实以 **crate 级等价检查替代**（A、B、C、D，均绿）。
  随后 **reviewer（review-m97-r1）亲自从 wt-97 以 `CARGO_TARGET_DIR=C:/sico-build/wt97-core`
  运行 `-Scope core` → `VERIFY_OK`**（fmt PASS、clippy PASS 37s、116/116 binaries passed /
  0 failed / 0 timed out、module boundaries OK）。
  **回合 1 修复后，本片在释放磁盘后以同一 `CARGO_TARGET_DIR` 自行重跑 `-Scope core` →
  `VERIFY_OK scope=core`**（§4 F：116 passed / 0 failed / 0 timed out）。
  **回合 2 修复后再次以 `CARGO_TARGET_DIR=C:/sico-build/wt97-core-r3` 自行重跑
  `-Scope core` → `VERIFY_OK scope=core`**（§4 G：fmt PASS、clippy PASS 36.1s、
  116 passed / 0 failed / 0 timed out），即当前 tip 的全量根 workspace 检查已绿。
  注意：回合 1 修复后 `-Scope core` 要求 runner 二进制已构建（授予的 run 测试在缺失时
  断言失败而非空跑）。
- **`tools/verify.ps1 -Scope runner`**：未运行（runner 独立 workspace，本片未改 runner）。
- **`dry_run` 设计决策（如实）**：`sico build` **没有** `--json` 标志（tower 建议的
  `build --profile script-v0 --json` 实际不存在，会触发 clap 未知参数拒绝），因此 dry-run 的
  `compiled` 由 build 退出码判定、profile 门信息取自其 stderr 文本，结构化 `diagnostics`
  另由 `sico check --json` 提供。这是 crates/sico-mcp-server 范围内可行的真实
  harness-profile dry-run，未弱化声称：`harness_check` 的注释与 schema/tool 描述已改为
  「语法 + 静态语义，clean 不代表 harness-profile 可执行」（§3c）。dry-run 响应为独立
  schema，`harness_run` 既有字段含义不变。
- **gate 4c 状态**：本片不自行关闭；由 tower 依据本证据与测试结果裁决。
- **runner 侧优化**：未做（超出范围）；warm-cache 预算（4b）与本片无关。
- **release 构建**：未做；调试构建仅用于测试，产物不入库。

## 6. 证据标签与诚实性核对

- **`internal-fixture`**：A 在测试内驱动真实 server 二进制与真实 `sico-runner`，语料为
  测试内联脚本，判决可复现。
- **诚实性**：首次提交时未自行运行 `-Scope core`（磁盘不足），如实记录并以 crate 级检查
  替代、未粉饰为「全绿」；reviewer 随后实际运行 `-Scope core` → `VERIFY_OK`；回合 1 修复后
  本片在磁盘释放后自行重跑 `-Scope core` → `VERIFY_OK`（§4 F）；回合 2 修复后再次自行重跑
  → `VERIFY_OK`（§4 G），均如实归因。
  `-Scope docs` 运行结果见 §4 E；回合 2 的两处 P2（check 非 dry-run、NUL 假 clean）与
  minor（诊断空-on-success）已按 §3c 处置；未宣称 gate 4c 关闭。
