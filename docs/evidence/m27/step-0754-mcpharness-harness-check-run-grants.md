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
| `crates/sico-mcp-server/src/lib.rs` | 修改 | `TOOL_NAMES` 扩为 6；新增 `harness_check`/`harness_run` 工具、严格输入契约（deny-unknown-fields + 显式界）、显式授权默认拒绝、`--json` 摘要透传；既有四个工具与 schema 不变 |
| `crates/sico-mcp-server/tests/harness_mcp.rs` | 新增 | 5 个端到端集成测试：schema 授权声明、授予的 check（干净/脏）、授予的 run 摘要透传、缺授权的类型化拒绝、未知字段/溢出/歧义授权拒绝 |
| `docs/evidence/m27/step-0754-*.md` | 新增 | 本证据 |

## 2. 设计要点

- **两个工具，四个动词**：`harness_check`（author 后的 check/dry-run：解析 + 静态语义，
  零执行、零授权、零运行时代价）与 `harness_run`（execute：真实执行并透传摘要）。
  计划里的「author」由代理自身完成——脚本以内联 `source` 文本随调用传入，无需磁盘握手。
- **显式授权、默认拒绝**：`harness_run` 的 `input` 要求显式 `grants` 声明（schema 中
  `required: ["source","grants"]`）。`grants` 字段缺席 → 类型化拒绝
  `{ ok:false, error:{ code:"harness_grant_missing", ... } }`，**不启动任何执行**。每个
  grant 对象恰好声明一种权威（`fs-read-root` / `fs-write-root` / `allow-net`，各一），
  0 或 2+ 种、或未知种类（如 `spawn-shell`）→ `invalid_grant`/`invalid_input`。授权原样
  转发为 `sico run --profile harness --fs-read-root ...` 的显式标志，无隐式/环境权限。
- **进程内复用已验证路径，非第二引擎**：`harness_run` 经 `sico_cli::run` 在进程内调用
  `run --profile harness --json`（注入 stdin/stdout/stderr 缓冲），因此与 CLI 完全同构：
  同一内容寻址缓存、同一 grant 策略、同一 `sico.run.summary.v0` 摘要。`harness_check`
  经 `sico_cli::run` 调用 `check --json`，取 `sico.diagnostics.v0`。argv 全部由有界、
  调用方提供的字符串构成——从不经过 shell，从不拼接命令串。
- **边界纪律**：`source` ≤ 1 MiB（协议上限）；staging 文件名是单个有界路径组件
  （拒绝 `..`/分隔符/超长）；`grants` ≤ 16、每值 ≤ 4 KiB；`args` ≤ 64、每参 ≤ 4 KiB；
  响应 ≤ 2 MiB（两条被捕获 guest 流各 ≤ 1 MiB 加上信封），超限返回 `response_too_large`。
  `harness_check` 拒绝任何 `grants` 字段（静态检查不授予任何东西）。staging 临时目录
  在 drop 时清理，不残留脚本。未知字段一律 `deny_unknown_fields` 拒绝。
- **既有工具不变**：四个 `sico.ai-tool.v0` 工具及其 schema 逐字未动（既有单测
  `initialize_negotiates_and_lists_the_four_frozen_tools`、512-变异拒绝语料、
  真实 stdio 往返全部仍绿）；仅 `tools/list` 的计数断言改为 `TOOL_NAMES.len()`。

## 3. 契约与诚实性核对

- **默认拒绝的证据**：`harness_run_without_a_grant_declaration_is_a_typed_refusal` 断言
  `error.code == "harness_grant_missing"` 且响应中无 `summary` 字段（未执行）。
- **透传证据**：授予的 run 返回 `summary.schema == "sico.run.summary.v0"`、
  `summary.profile == "harness"`、`exit_code 0`、`stdout == "payload"`、
  `stdout_bytes 7`、`grants[0]["fs-read-root"] == <授予根>`；脚本自身的 `--` 参数
  （`alpha|beta`）也断言透传。staging 目录在响应后删除（临时目录清理）。
- **红线核对**：未改 runner/runtime/provider；未注入 env/secret；`sico.ai-tool.v0`
  表面（execute_value）仍是「有界输入、零副作用」的单一安全边界——harness 工具是
  唯一故意例外（编译/执行），并在 crate 文档注释中明示。模块边界校验
  `MODULE_BOUNDARIES_OK model=openjdk-style packages=31 exceptions=4`（`sico-cli` 属
  `tooling`，`sico-mcp-server → sico-cli` 为层内合法依赖）。

## 4. 验证命令与结果

| # | 命令 | 结果 |
|---|---|---|
| A | `cargo test -p sico-mcp-server`（全量：单测 + 集成） | **12 通过 / 0 失败**：既有 7 个单测（含 512-变异语料、真实 stdio 往返）全绿；新 5 个集成测试全绿 |
| B | `cargo clippy -p sico-mcp-server --all-targets` | **无警告**（修复 `needless_pass_by_value`、`similar_names`、`or-patterns`、`len-zero`、underscore binding 共 5 处） |
| C | `cargo fmt -p sico-mcp-server --check` | **通过** |
| D | `tools/validate-module-boundaries.ps1` | **MODULE_BOUNDARIES_OK** model=openjdk-style packages=31 exceptions=4 |
| E | `tools/verify.ps1 -Scope docs` | **VERIFY_OK**：`validate-step-0124` → `STEP_0124_OK steps=unreserved`（既有语料未覆盖本次新增 STEP-0754，无预留冲突）、`validate-v1-version-single-source`、user-guide switcher、`check-status-truth`、`git diff --check`、`validate-release-gate-contract` 全部通过 |

- A 的 5 个新集成测试：`harness_tools_are_listed_with_explicit_grant_declarations`、
  `granted_harness_check_reports_clean_and_dirty_scripts`、
  `granted_harness_run_passes_the_sico_run_summary_through`、
  `harness_run_without_a_grant_declaration_is_a_typed_refusal`、
  `harness_inputs_refuse_unknown_fields_and_overflow`。每个测试将 server 作为真实 MCP
  stdio 子进程（`CARGO_BIN_EXE_sico-mcp-server`）驱动，`SICO_CACHE_DIR` 隔离、
  `SICO_RUNNER` 指向 worktree 内新建的 `runner/sico-runner/target/debug/sico-runner.exe`
  （同 commit 05d48fc 构建），脚本源随调用内联，不依赖外部夹具。
- 运行环境：Windows 主机，`rust-toolchain.toml` 1.100.0（MSVC），debug profile。

## 5. 未运行项 / 如实陈述

- **`tools/verify.ps1 -Scope core`（根 workspace 全量 fmt+clippy+test）**：本机 D: 盘
  已 100%（链接时 `LNK1180: 没有足够的磁盘空间完成链接`），且 worktree 拥有独立
  `target/`，全量 `--workspace --all-targets --all-features` 构建需要数 GB 新增空间，
  不可行。已用 **crate 级等价检查替代**：`cargo test -p sico-mcp-server`（A）、
  `cargo clippy -p sico-mcp-server --all-targets`（B）、`cargo fmt -p sico-mcp-server
  --check`（C）、`tools/validate-module-boundaries.ps1`（D）。本片改动仅落在
  `sico-mcp-server` 与文档；其余 crate 未触及，`-p sico-mcp-server` 的
  fmt/clippy/test 与边界校验均单独通过。
- **`tools/verify.ps1 -Scope runner`**：未运行（runner 独立 workspace，本片未改 runner）。
- **gate 4c 状态**：本片不自行关闭；由 tower 依据本证据与测试结果裁决。
- **runner 侧优化**：未做（超出范围）；warm-cache 预算（4b）与本片无关。
- **release 构建**：未做；调试构建仅用于测试，产物不入库。

## 6. 证据标签与诚实性核对

- **`internal-fixture`**：A 在测试内驱动真实 server 二进制与真实 `sico-runner`，语料为
  测试内联脚本，判决可复现。
- **诚实性**：`-Scope core` 全量未跑（磁盘满），如实记录并以 crate 级检查替代，未粉饰为
  「全绿」；`-Scope docs` 运行结果见 §5 E；未宣称 gate 4c 关闭。
