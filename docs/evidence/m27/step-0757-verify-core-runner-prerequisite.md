# STEP-0757 — 证据：`tools/verify.ps1 -Scope core` 自满足 sico-runner 前置（M99）

日期：2026-12-21（返工：2026-12-22，review round 1 的两个 P2 已修）。任务：M99
（worktree `wt-99`，分支 `feat/verifycore-build-the-runner-prerequisite`，base `dev`）。

背景：M97（STEP-0754）让授予的 `harness_run` 集成测试在
`runner/sico-runner/target/debug/sico-runner.exe` 缺失时**大声失败**（原先静默早退，
gate 4c 空跑通过）。这是诚实行为，但 `tools/verify.ps1 -Scope core` 只构建**根 workspace**，
而 `runner/sico-runner` 是**独立 Cargo workspace**，因此冷树上 `-Scope core` 会因一个与
被测代码无关的原因变红。干净树叙事重要：M27 的 gate 7 正是干净 Windows 主机，gate 4c
依赖 `-Scope core` 全绿。tower 决策：`-Scope core` 必须**自满足自身前置**（构建 runner 并
导出 `SICO_RUNNER`）或**以指明确切命令的可行动错误失败**——绝不静默通过，绝不留下
未记录依赖。

范围：`tools/verify.ps1`、`docs/evidence/m27/`（本证据）。

---

## 1. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `tools/verify.ps1` | 修改 | `-Scope core` 新增「runner 前置」步骤：runner 二进制缺失时以 MSVC 工具链构建 `runner/sico-runner` 并导出 `SICO_RUNNER`；新增 `Resolve-RunnerToolchain`/`Resolve-RunnerToolchainHost` 助手与 `-RunnerBuildTimeoutSec` 参数；帮助文本明示 core scope 的 runner 前置与 `-Toolchain` 的主机解析语义（返工后：`rustup which` 解析真实主机，仅拒 `-gnu`） |
| `docs/evidence/m27/step-0757-*.md` | 新增 | 本证据 |

## 2. 设计要点

- **问题**：M97 的 `granted_harness_run_passes_the_sico_run_summary_through`
  （`crates/sico-mcp-server/tests/harness_mcp.rs`）在
  `runner/sico-runner/target/debug/sico-runner.exe` 缺失时断言失败并提示构建命令。
  `-Scope core` 的 `cargo test --workspace` 只覆盖根 workspace，**从不构建** runner
  （独立 workspace），所以冷树上 core scope 必红——与 M99 之前的行为一致，属真实缺陷。
- **修复（verify.ps1 半边）**：`-Scope core` 在测试阶段之前新增
  `Invoke-LoggedStep 'runner prerequisite (sico-runner debug binary)'`：
  1. 若 `runner/sico-runner/target/debug/sico-runner.exe` 已存在 → 复用，不重建（发布门
     `release-windows.ps1` 会在调用本 scope 前预构建它）。
  2. 若不存在 → 以 **MSVC** 工具链运行
     `cargo build --locked --offline --manifest-path runner\sico-runner\Cargo.toml`
     （有界，`Invoke-BoundedProcess`，超时即 `RUNNER_BUILD_TIMEOUT`）。
  3. 构建后仍缺失 → `PREFLIGHT_SICO_RUNNER_MISSING`，消息**指明确切命令**
     `cargo build --locked --offline --manifest-path <manifest>` 与 MSVC 要求。
  4. 成功 → `$env:SICO_RUNNER = <产物路径>`，测试环境继承该值。
- **为何 MSVC**：runner 依赖 `ring`（经 `sico-http-provider`/`wasmtime`），其 cc-rs 构建需要
  真实 C 工具链：GNU 目标要 `gcc.exe`，MSVC 目标要 `cl.exe`。tower 钉死：本机 runner
  无法在 GNU 下构建，故 `-Scope core` **绝不**把 runner 构建交给 GNU 工具链。返工后
  （review round 1 的 P2-1）不再以 `$Toolchain -match 'msvc'` 子串判定：`Resolve-RunnerToolchainHost`
  用 `rustup which --toolchain <名> rustc` 解析**真实主机**（返回的 rustc 路径含
  `-pc-windows-msvc`/`-pc-windows-gnu`），因此 rustup 有效的**部分 channel**（如
  `-Toolchain 1.100.0`，本机解析为 `1.100.0-x86_64-pc-windows-msvc`）不再被误诊为 GNU；
  仅当解析主机为 `-gnu` 时以「具名解析结果 + 原因」拒绝（`stable-x86_64-pc-windows-gnu`
  与本机已装的 `1.100.0-x86_64-pc-windows-gnu` 均如此），rustup 无法解析的名字以「未安装/
  不可解析」拒绝（`rustup toolchain install <名>` 提示）。省略 `-Toolchain` 时仍取与
  `rust-toolchain.toml` channel 匹配的已装 MSVC 工具链，否则首个已装 MSVC，否则可行动
  拒绝。
- **为何导出 SICO_RUNNER**：pinned 设计是「MCP 测试先解析 `SICO_RUNNER`（断言文件存在），
  回退到 `runner/sico-runner/target/debug/sico-runner.exe`」。verify.ps1 导出 `SICO_RUNNER`
  到刚构建的产物，使 core 保持 hermetic、gate 4c 非空跑。**注**：本机当前测试代码只
  硬断言**回退路径**（尚未先读 `SICO_RUNNER`），因此构建到回退路径即可让现有测试变绿；
  `SICO_RUNNER`-优先的测试侧改动在 `crates/sico-mcp-server`（本片范围外），见 §6。
- **与既有惯例对齐**：`release-windows.ps1:443-455` 与
  `docs/evidence/20261218-core-test-hang-m76.md` 已用同一 idiom（构建 debug 二进制 +
  导出 `SICO_RUNNER`，缺失产物为 `PREFLIGHT_SICO_RUNNER_MISSING`）。本片把该惯例接入
  `-Scope core`，并**不弱化** M97 的大声失败（runner 无法解析时仍以可行动错误失败）。

## 3. 契约与诚实性核对

- **不静默跳过**：M97 的 `granted_harness_run...` 断言保持（构建后 runner 存在 → 测试真
  执行）；若构建失败或产物缺失，core scope 以类型化 `PREFLIGHT_SICO_RUNNER_MISSING` /
  `RUNNER_BUILD_FAILED` / `RUNNER_BUILD_TIMEOUT` 失败，绝不静默通过。
- **类型化失败（四个，全部可达）**：返工后（review round 1 的 P2-2）
  `RUNNER_BUILD_LAUNCH_FAILED` 由 `try/catch` 捕获 `Invoke-BoundedProcess` 的启动异常并
  具名确切命令与底层错误（`Invoke-LoggedStep` 不再把它吞成泛型 `[FAIL]`）——四个类型化
  失败 `RUNNER_BUILD_LAUNCH_FAILED` / `RUNNER_BUILD_TIMEOUT` / `RUNNER_BUILD_FAILED` /
  `PREFLIGHT_SICO_RUNNER_MISSING` **均可达**，无一为死代码；`$null` 结果分支已删除
  （`Invoke-BoundedProcess` 成功时恒返回对象）。
- **可行动错误命名确切命令**：`PREFLIGHT_SICO_RUNNER_MISSING` 消息给出
  `cargo build --locked --offline --manifest-path runner\sico-runner\Cargo.toml` 与 MSVC
  工具链要求。
- **不引入 GNU/环境漂移**：runner 前置始终 MSVC；`RUSTUP_TOOLCHAIN` 仅在该步骤内临时
  覆盖并恢复，不污染后续 `fmt`/`clippy`/`test`/`validate-module-boundaries` 步骤的工具链。
- **红线核对**：未改 runner/runtime/provider/MCP 产品代码；未改 MCP 测试（范围外，见 §6）；
  未改门/状态文档（tower 负责）。

## 4. 验证命令与结果

| # | 路径 | 命令 | 结果 |
|---|---|---|---|
| A | 复现（改动前） | `tools/verify.ps1 -Scope core`（runner 二进制缺席） | `exit=1`；`[FAIL] cargo test`（105.5s）：`114 passed; 2 failed; 0 timed out; of 116 binaries`。两处断言失败：`harness_mcp.rs:268`（"sico-runner is not built … build it with `cargo build -p sico-runner` under runner/sico-runner"）与 `test_command.rs:83`（"build the runner workspace first … missing"）。另 `[FAIL] harness_mcp (exit 101)`、`[FAIL] test_command (exit 101)` |
| B | (a) runner 缺席 | `tools/verify.ps1 -Scope core`（runner 二进制缺席） | `exit=0`；`[PASS] runner prerequisite (2.4s)`：MSVC 工具链 `1.100.0-x86_64-pc-windows-msvc` 构建 runner（依赖已缓存）→ 复制产物到规范路径 `runner\sico-runner\target\debug\sico-runner.exe` → `SICO_RUNNER` 导出；`fmt` 3.3s / `clippy` 41.5s / `test` 355.6s：`116 passed; 0 failed; 0 timed out; of 116 binaries`；`validate-module-boundaries` `MODULE_BOUNDARIES_OK packages=31`；`VERIFY_OK scope=core` |
| C | (b) runner 在场 | `tools/verify.ps1 -Scope core`（runner 二进制在场，gate-4c 测试确执行） | `exit=0`；`[PASS] runner prerequisite (0s)`（复用既有规范路径产物，未重建）；`fmt` 3s / `clippy` 2.4s / `test` 107.9s：`116 passed; 0 failed; of 116`；`MODULE_BOUNDARIES_OK`；`VERIFY_OK`。授予的 `granted_harness_run_passes_the_sico_run_summary_through` 真执行（`sico-mcp-server-harness_mcp.log`：`test result: ok. 9 passed; 0 failed`） |
| D | (c) 端到端 | `tools/verify.ps1 -Scope core`（fmt+clippy+test+模块边界全绿） | 与 B/C 同一绿色结果（B/C 两轮均跑完 fmt+clippy+test+模块边界，D 即其组合） |
| E | 文档合同 | `tools/verify.ps1 -Scope docs` | `exit=0`；`validate-step-0124` `STEP_0124_OK` / `validate-v1-version-single-source` `V1_VERSION_SINGLE_SOURCE_OK version=0.1.0` / user-guide switcher `OK: 28 files across 14 pairs` / status-truth guard `STATUS_TRUTH_OK` / `git diff --check` / `validate-release-gate-contract` `VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10` 全 PASS；`VERIFY_OK scope=docs` |
| I | 文档合同（返工后复跑） | `tools/verify.ps1 -Scope docs` | `exit=0`；同上六项全 PASS（`STEP_0124_OK`、`0.1.0`、`28 files across 14 pairs`、`STATUS_TRUTH_OK`、`git diff --check`、`VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10`）；`VERIFY_OK scope=docs` |
| F | `-Toolchain *-gnu` 拒绝（返工后） | `tools/verify.ps1 -Scope core -Toolchain <gnu>`（runner 缺席） | `exit=1`（0.1s，**构建前**拒绝）：`ERROR: the runner prerequisite cannot build under toolchain '1.100.0-x86_64-pc-windows-gnu': rustup resolves it to the GNU host, but ring (pulled in by sico-http-provider and wasmtime) needs MSVC cl.exe, not GNU gcc.exe; pass an MSVC toolchain via -Toolchain, e.g. -Toolchain 1.100.0-x86_64-pc-windows-msvc`；`stable-x86_64-pc-windows-gnu` 同样。绝不触发 GNU 构建 |
| G | `-Toolchain 1.100.0` 部分 channel（返工后） | `tools/verify.ps1 -Scope core -Toolchain 1.100.0`（runner 缺席） | `exit=0`；`[PASS] runner prerequisite (2.6s)`：`rustup which` 解析真实主机 → `building runner workspace (toolchain 1.100.0-x86_64-pc-windows-msvc) ...`（**不再被误诊为 GNU**）→ 复制到规范路径 → `SICO_RUNNER` 导出；`fmt` 3.2s / `clippy` 2.9s / `test` 118.7s：`116 passed; 0 failed; 0 timed out; of 116 binaries`；`MODULE_BOUNDARIES_OK packages=31`；`VERIFY_OK scope=core` |
| H | 默认调用（复用，返工后） | `tools/verify.ps1 -Scope core`（runner 在场） | `exit=0`；`[PASS] runner prerequisite (0s)`：`runner already present: ...`（复用，未重建）；`fmt` 3.2s / `clippy` 2.5s / `test` 107.6s：`116 passed; 0 failed; of 116`；`MODULE_BOUNDARIES_OK packages=31`；`VERIFY_OK scope=core` |

运行环境：Windows 主机，根 workspace `rust-toolchain.toml` channel `1.100.0`，debug
profile，工具链 `1.100.0-x86_64-pc-windows-msvc`。

## 5. 未运行项 / 如实陈述

- **首次复现尝试为环境性失败，非任务问题**：根测试构建期间因 `D:` 盘满触发 `LNK1318`/
  `LNK1140`（PDB 错误）。清理 D: 后以 `CARGO_TARGET_DIR=C:/sico-build/wt99-core` 复跑，
  得到上文 A 的真实复现。本片所有构建产物均置于 `C:`（`D:` 当时 100% 满，C: 约 202G
  空闲；mission note 明确允许 `CARGO_TARGET_DIR` 指向 `C:/sico-build/wt99-core`）。
- **冷 runner 构建时长**：隔离直接 `cargo build`（runner 独立 workspace，无缓存）4m47s；
  `-Scope core` 的构建分支仅 2.4s（依赖已由复现/预热缓存）。
- **首次 path-(a) 尝试被并发代理干扰**：报告 `RUNNER_BUILD_FAILED exit=1` 且零错误文本
  （stderr 全为 `Compiling`，构建在 `sico-package` 处被中断）——6 个孤儿
  cargo/rustc/link 进程（本片自身先前构建）与 18 个其他代理的 cargo 进程争用包缓存锁。
  杀掉 6 个已退出孤儿后，隔离验证 `Invoke-BoundedProcess` 正确包装该构建
  （`ExitCode=0`，重链 1.63s）且直接 `cargo build` 成功（4m47s），path-(a) 重试通过。
  **未杀其他代理的 cargo 进程**。
- **wasmtime 无网络回退**：冷 worktree 无 `target/`，`tools/ensure-wasmtime.ps1` 尝试下载
  v46.0.1 失败（无网络）；从主 checkout 复制已解压工具到
  `target/tooling/wasmtime-v46.0.1-x86_64-mingw/`（gitignored 环境设置，非源码改动）。
- **docs scope 首轮失败（已修复）**：`validate-release-gate-contract` 报
  `LOCATOR_UNRESOLVED REQ-VERIFY-SCOPE-CORE`——本片改写 `.PARAMETER Scope` core 行时
  移除了冻结契约定位符子串 `- core   : root workspace fmt --check`（契约以子串存在性解析）。
  已改为保留原前缀并追加 runner 前置说明，复跑 `-Scope docs` GREEN（见 E）。
- **未运行**：无独立 `-Scope runner` 运行（本片只让 core scope 构建 runner 产物，runner
  workspace 自身测试由其既有 scope/CI 覆盖）；未运行 release-windows.ps1 发布门。
- **reviewer 实测（review-m99-r1，与本片差异如实记录）**：干净树（空 `CARGO_TARGET_DIR`）
  `[PASS] runner prerequisite (320s)`，而本片上报表 B 为 2.4s（依赖已由复现/预热缓存）与
  隔离直接构建 4m47s——320s 为无缓存冷树的真实成本，仍在默认 1800s 内。reviewer 另验证：
  exe 移走 + `SICO_RUNNER` 清空时 `harness_mcp` exit 101（panic 于 `harness_mcp.rs:268`）、
  `test_command` exit 101（panic 于 `test_command.rs:83`），证明本步承重而非装饰。

## 6. 后续（本片范围外，tower 开单）

tower-pinned 设计要求 MCP 测试**先解析 `SICO_RUNNER`（断言文件存在）**，回退到
`runner/sico-runner/target/debug/sico-runner.exe`。当前
`crates/sico-mcp-server/tests/harness_mcp.rs` 只硬断言回退路径、`spawn()` 无条件用回退
路径覆盖 `SICO_RUNNER`（未先读既有 `SICO_RUNNER`）。所需测试侧改动（**不在本片范围**，
未实施）：

- `spawn()`（约 162-182 行）：改用仓库惯例
  `if std::env::var_os("SICO_RUNNER").is_none() { ...回退路径 is_file() 则设 SICO_RUNNER... }`，
  不覆盖既有 `SICO_RUNNER`。
- `granted_harness_run_passes_the_sico_run_summary_through`（约 265-274 行）：先取
  `SICO_RUNNER`（`PathBuf`），否则回退到路径；对**解析结果**断言 `is_file()`（保持大声
  失败），失败消息提示「设置 SICO_RUNNER 或 `cargo build -p sico-runner` under
  runner/sico-runner（或 `tools/verify.ps1 -Scope runner`）」。

verify.ps1 半边（本片）把 runner 构建到**回退路径**并导出 `SICO_RUNNER`，故上述改动落地
前，现有测试已因回退路径存在而变绿；改动落地后则 `SICO_RUNNER`-优先解析生效，两者一致。

## 7. 返工（review round 1 → round 2）

review-m99-r1（2026-12-22）判定 `p2-2items`，merge 建议 merge。两项均为「声明 vs 现实」
不符，本仓库不发布此类，tower 要求一轮返工：

- **P2-1（tools/verify.ps1:181-185）**：`-Toolchain 1.100.0`（rustup 有效部分 channel，
  core 块本身解析为 `1.100.0-x86_64-pc-windows-msvc`）被 `$Toolchain -match 'msvc'` 误判为
  「GNU 需要 gcc.exe」而拒绝，诊断错误。修复：新增 `Resolve-RunnerToolchainHost`，以
  `rustup which --toolchain <名> rustc` 解析**真实主机**，仅拒 `-gnu`（消息具名解析结果与
  原因）；`-gnu` 请求仍快速大声失败。同时更新 `.PARAMETER Toolchain` 帮助文本（原称「任意
  已装 rustup 工具链可用于 core scope」，现明示主机解析、仅拒 `-gnu`、不可解析即拒绝）。
- **P2-2（tools/verify.ps1:729-732）**：`RUNNER_BUILD_LAUNCH_FAILED` 分支不可达
  （`Invoke-BoundedProcess` 启动失败时 `throw`，`Invoke-LoggedStep` 吞为泛型 `[FAIL]`）。
  修复：`try/catch` 捕获并具名 `RUNNER_BUILD_LAUNCH_FAILED`（确切命令 + 底层错误），删除
  `$null` 死分支；四个类型化失败全部可达（见 §3）。
- 未移动冻结定位符 `- core   : root workspace fmt --check`（release-gate 验证器按子串
  解析，本片此前已因此踩过一次 `LOCATOR_UNRESOLVED`）。
- 未运行 release-windows.ps1 发布门；无测试侧改动；未 push。
