# 2026-12-18 — M76：core-test-hang（把 `-Scope core` 从「静默挂死」变成「有界 + 类型化超时报告」）

日期：2026-12-18。任务：**M76**（分支 `feat/core-test-hang-isolate-the-workspace-tes`，worktree `wt-76`，base `dev`）。本步为**工具链可靠性证据步**，不推进里程碑前沿、不取 STEP 编号（STEP 取号归里程碑轨；本步按任务要求以「日期 + 任务名」命名落证据）。平台：Windows（Git Bash + Windows PowerShell 5.1 / .NET Framework 4.8），工具链 `1.100.0-x86_64-pc-windows-msvc`（rustup 当前 active 默认；`...\-gnu` 亦已安装但未用于本步证明）。

## 1. 原始「红」态：`-Scope core` 不可测量

改动前的 test 步骤是**单一、无界、无 `--no-fail-fast`** 的一次调用（`tools/verify.ps1`，`'cargo test (workspace)'`）：

```
cargo test --locked --offline --workspace --all-targets --all-features
```

在 `dev` 上两次超时（2400 s、5400 s）被杀；其日志 `target/verify-logs/verify-core-20261218-084823.log` 全文 **175 字节**，停在最后一行 `=== STEP: cargo test (workspace) ===`，**之后无任何输出**——无类型化错误、无终止信号，整段 scope 静默挂死。

### 1.1 二分定位：唯一不返回的二进制

用一个临时驱动（`target/hang-hunt/hunt.py`，落在 `target/` 下、非仓库文件）把 workspace 的 **110 个 test 二进制逐个串行**跑一遍，每个给 240 s 墙钟、stdout/stderr 各自落文件（这样「挂住时最后打印的那条 test」不会被父进程缓冲吞掉）：

- 汇总：`HUNT_DONE pass=104 fail=5 timeout=1`（5 个 fail 全为 sico-cli 的环境性问题，见 §6）。
- **唯一 TIMEOUT**：`sico-desktop-host` 的 test target **`windows_host`**，**240.9 s**（在 240 s 边界被杀）。
- 挂住前最后打印的 test：`bare_open_without_flags_does_not_usage_exit`（`crates/sico-desktop-host/tests/windows_host.rs:126`），harness 自己打印 `has been running for over 60 seconds` 后再无输出。
- 二进制（挂住态）：`target/debug/build/sico-desktop-host/8ca333d6c1c836c1/out/windows_host-8ca333d6c1c836c1.exe`。
- `dev` 上更早的观察：该 test 静默 **90 分钟**；进程 CPU 仅 **0.14 s**——**阻塞等待，不是忙等**（与 STEP-0730 关心的 busy-wait 形态相反）。

## 2. 根因：工具侧明确，测试侧未识别（r1 复审后更正）

**挂死的实际根因仍未识别。** 本节只记录被代码与实测共同支持的事实。

1. **工具侧根因（明确）**：`-Scope core` 的 test 步骤是**单次无界、无 `--no-fail-fast`** 的 `cargo test` 调用，没有 per-binary 墙钟、也没有类型化错误。任何一个不返回的二进制都会把整个 scope 拖死，且**不产生任何错误**——这正是 §1 的 175 字节日志。本步真正兑现的保证就在这里（§3.3）。
2. **测试侧候选机制（未确认的假说）**：base 版 test 在**进程内**直接调 `run()`；`native_permission_dialog`（`crates/sico-desktop-host/src/lib.rs:769-802`）会 spawn `powershell.exe -STA` 跑一段 `System.Windows.Forms` 脚本，`ShowDialog()` **阻塞等用户点按**。
3. **该假说在 `--permission` 已提供时被代码排除**：`native_permission_dialog` 全库只有两个调用点——`resolve_trust`（`lib.rs:433`）与 `apply_permissions`（`lib.rs:511`），二者都写成 `matches.get_one::<String>("permission").map(parse_choice).transpose()?.unwrap_or(native_permission_dialog(...)?)`，即**只有 `--permission` 缺省时才会走到对话框**。而本步挂住的那条 test 恰好**传了** `--permission allow-persistent`（`prepare_open` 的 `lib.rs:219-228` 把同一份 `matches` 透传下去），因此这条路径**不会**触发对话框。
4. **测试无法在进程内自救（事实）**：仓库对测试强制 `-F unsafe-code`，`std::env::set_var` 不可用；`native_permission_dialog` 唯一的非交互出口是环境变量 `SICO_TEST_PERMISSION_CHOICE`（`lib.rs:772`）。工作区已确立的非交互做法是**把该 seam 注入子进程**（`tests/ui_runner_open.rs:6-10,131-141`），§3.1 据此加固。

## 3. 改动（94ca781 快照：4 个文件，`+359 / -9`）

> 行数说明：`+359/-9` 是 **94ca781**（本步首次交付）的 `git diff --stat dev...94ca781`。r1 整改（§8）后 tip 为 **4 文件，+425/-9**（`git diff --stat dev...4581e29`）；r2 整改（§9）的增量与最终 tip stat 记于 §9.4。

### 3.1 `crates/sico-desktop-host/tests/windows_host.rs`

`bare_open_without_flags_does_not_usage_exit` 不再进程内调 `run()`，改为**spawn host 二进制为子进程**，把 `SICO_TEST_PERMISSION_CHOICE=allow-persistent` 注入子进程：

- 新增 `invoke_child(args) -> (i32, String, String)`（`tests/windows_host.rs:204`），用 `Command::new(env!("CARGO_BIN_EXE_sico-desktop-host"))` + `.env("SICO_TEST_PERMISSION_CHOICE", "allow-persistent")`（`:207`）+ `Stdio::null/piped`；
- test 本体（`:127`）改调 `invoke_child(...)`（`:151`），仍断言 `EXIT_ERROR` 与 `no Wasmtime runtime found`；
- 新增 `use std::process::{Command, Stdio}`。

结果：test 变为**确定且非交互**，与 `ui_runner_open.rs` 的既有模式一致。**注意**：这是**加固**（去掉对交互对话框/环境的依赖），**不是**对已观测挂死的已证根因修复——§2 已说明该路径在 `--permission` 提供时被代码排除，挂死根因仍未识别。

### 3.2 `tests/architecture/module-boundaries.json`

把 `"sico-process-provider"` 加入 `runtime` 模块数组。这是改动前就存在的红（`tools/validate-module-boundaries.ps1` 报 `workspace package 'sico-process-provider' has no module assignment`）；该 crate 是无依赖叶子、与已在 `runtime` 的 `sico-http-provider` 同级、无被依赖方。

### 3.3 `tools/verify.ps1`

`'cargo test (workspace)'` 换成 `'cargo test (workspace, per-binary bounded)'`：

- **Phase 1（一次构建）**：`cargo test --locked --offline --workspace --all-targets --all-features --no-fail-fast --no-run --message-format=json`，从 JSON 里**只**枚举 `reason == compiler-artifact` 且 `executable` 非空且 `profile.test == true` 的条目（**不是** `target.test`，也**不是** `kind`），于是 Phase 2 执行的正是 cargo 会执行的那批二进制（实测 110 个）。
- **Phase 2（逐个串行、逐个上界）**：每个二进制在 `-CoreTestTimeoutSec` 墙钟内跑，各自 `stdout`/`stderr` 落 `$LogDir/test-binaries/<package>-<target>.log[.err]`；超界则 `taskkill /T /F` 杀整棵进程树并继续下一个（`--no-fail-fast` 语义），最后以类型化错误汇总：
  ```
  ERROR: TEST_TIMEOUT scope=core binaries=<N>
    TIMEOUT target=<name> binary=<path> wall=<s>s limit=<s>s log=<path>
  ```
  单个二进制跑不通（`could not launch`）也计为 FAIL 并继续。
- **日志名消歧（r1 更正，`verify.ps1:414-428`）**：日志名必须同时带 **package 与 target**。有两个 crate 的 test target 同名（`sico-app-cli` 与 `sico-cli` 各有一个叫 `cli`）；r1 之前日志名只由 `$binary.Target` 得出，于是两个 `cli` 都写 `test-binaries/cli.log`，**后者覆盖前者**（实测 `cli.log` 只剩 `sico-cli` 的 12 条 test，`sico-app-cli` 的输出已丢失）——任何一个超时/失败时，报告里指向的日志可能装的是**另一个二进制**的输出。现按 `$safePkg-$safeName` 命名（如 `sico-cli-cli.log` / `sico-app-cli-cli.log` / `sico-cli-test_command.log`），并**清掉已不存在的 target 的陈旧日志**，避免后续报告引用上一次运行的文件。
- **汇总行（r1 更正）**：仅在真的执行过二进制（`$binaries.Count -gt 0`）时打印汇总，且计数词改为 cargo 之外的措辞——`test result: N passed; N failed; N timed out; of N binaries`。r1 之前构建失败也会打印 `test result: 0 passed; ... of 0`。
- 新增参数 `-CoreTestTimeoutSec`（默认 **300**）与 `-CoreTestBuildTimeoutSec`（默认 **1800**）及对应 `.PARAMETER` 文档。
- 新增 `Invoke-BoundedProcess`（`tools/verify.ps1:106`）：**Windows PowerShell 5.1 跑的是 .NET Framework 4.8**，`Start-Process -RedirectStandardOutput` 会留下 `$proc.ExitCode = $null`（实测会让「构建失败」被误判成 `exit=` 空值 → `$coreTestExit` 变 `$null` → 枚举被跳过 → 报 `of 0` 的假绿），且 `ProcessStartInfo.ArgumentList` / `.StandardOutputFilename` 在 .NET Framework 上**不存在**（实测超时 660 s）。故该 helper 直接驱动 `System.Diagnostics.Process`：`UseShellExecute=$false`、`RedirectStandardOutput/Error=$true`、`ReadToEndAsync()` 排空管道（避免写满死锁）、250 ms `Refresh()` 轮询、`WaitForExit()` 后读 `$proc.ExitCode`；超界时 ExitCode 记 `-1`。
- **默认界的文档（`verify.ps1:41-46`，r1 更正）**：原文写「every healthy binary in this workspace completes in under 5 s」，与实测不符——绿色运行里 **`sico_http_provider` 为 30.09 s**（49 tests）、`cli` 为 4.64 s。现改为陈述真实值，并说明 300 s 默认相对观测到的 30 s 最大值约 **10x** 余量。

## 4. 证明：`-Scope core` 在界内绿（r1 之前运行）

命令（worktree `wt-76`）：

```powershell
$env:SICO_RUNNER='D:\SorftWare\sico\runner\sico-runner\target\debug\sico-runner.exe'
$env:RUSTUP_TOOLCHAIN='1.100.0-x86_64-pc-windows-msvc'
.\tools\verify.ps1 -Scope core -Toolchain 1.100.0-x86_64-pc-windows-msvc
```

结果（stdout `target/verify-logs/proof5.stdout`，`VERIFY_EXIT=0`）：

```
[PASS] cargo fmt --check (3.9s)
[PASS] cargo clippy (2.6s)
[PASS] cargo test (workspace, per-binary bounded) (111.7s)
  test result: 110 passed; 0 failed; 0 timed out; of 110
[PASS] validate-module-boundaries (1.2s)
  MODULE_BOUNDARIES_OK model=openjdk-style packages=31 exceptions=4 language_cli=sico app_cli=sico-app host_cli=sico-desktop-host
VERIFY_OK scope=core log=D:\SorftWare\sico\.tower\worktrees\wt-76\target\verify-logs\verify-core-20261218-134627.log
```

- 总墙钟（`date` 计时）：**13:46:26 → 13:48:27 = 121 s**（其中 test 步骤 111.7 s，110 个二进制逐个串行）。
- 单独复验 `cargo test --locked --offline -p sico-desktop-host --test windows_host`（置 `SICO_TEST_WASMTIME`）：**4 passed，0.25 s**（挂住态是 240.9 s 被杀 / 90 分钟静默）。
- 语法校验：`[System.Management.Automation.Language.Parser]::ParseFile(tools/verify.ps1)` → **`PARSE_OK`**（0 错误）。

## 5. revert-red

**5.1 恢复 base 形态并不能复现挂死（如实记录）。** 把 `windows_host.rs` `git checkout` 回 base、重建（二进制回到 `8ca333d6c1c836c1`），再以 `-CoreTestTimeoutSec 60` 跑 `-Scope core`：

```
[PASS] cargo test (workspace, per-binary bounded) (146.2s)
  test result: 110 passed; 0 failed; 0 timed out; of 110
VERIFY_OK scope=core log=...\verify-core-20261218-133922.log
```

**110 全过、0 超时**——对话框挂死在本轮会话里**不再复现**：base 直接跑 `windows_host`（`cwd=crates/sico-desktop-host`、置 `SICO_TEST_WASMTIME`）也在 **0.2 s** 内返回。这与代码一致：该 test 传了 `--permission allow-persistent`，而对话框只在 `--permission` 缺省时才会被触达（`lib.rs:433/:511`），所以这条链路本就**不会**走到 `ShowDialog()`。**挂死根因因此仍未识别**，本会话也无法按需复现（240.9 s / 90 min 是改动前实测）。

**5.2 改按任务的另一许可形态（「remove the bound」）演示界本身（r1 之前运行）。** 任务原文允许 `restore the unbounded form ... (or remove the bound)`。把 per-binary 界收到 **1 s**（`-CoreTestTimeoutSec 1`）跑真实语料，界立刻在真实二进制上触发：

```
[FAIL] cargo test (workspace, per-binary bounded) (exit=1, 78.8s)
  test result: 89 passed; 0 failed; 21 timed out; of 110
ERROR: TEST_TIMEOUT scope=core binaries=21
  TIMEOUT target=lifecycle binary=...\sico-host-core\86f82eb79f9f24c7\out\lifecycle-86f82eb79f9f24c7.exe wall=2.7s limit=1s log=...\test-binaries\lifecycle.log
  ...（其余 20 个：backend / security_properties / sico_runtime / publisher_lifecycle / provider_corpus /
       sico_http_provider / frame_corpus / tetris_vision_chain / cli / secure_update / packages_resolve /
       modules_command / test_command / packages_command / signed_registry / binary_carrying /
       semantic_properties / frontend_properties / sico_lexer / sico_source）
```

- **类型化**：`ERROR: TEST_TIMEOUT scope=core binaries=21`，逐个给 `target` / `binary` / `wall` / `limit` / `log`；
- **有界**：整段 scope 在 **88 s** 内结束（13:44:35 → 13:46:03），而非像 §1 那样静默挂死；
- **不掩藏其余**：`--no-fail-fast` 语义下 89 个仍被判为 passed，`of 110` 与枚举数一致（不会出现 `of 0` 的假绿）。

**5.3 恢复修复后重新跑默认界** → 回到绿（§4 的 `proof5`，110/110，`VERIFY_OK`，121 s）。

## 6. 未验证 / 如实声明

- **挂死的精确机制未识别（r1 复审后如实）**：240.9 s / 90 分钟是改动前实测证据（§1.1），但 base 形态现在 0.2 s 返回，且 `--permission allow-persistent` 使该 test 的路径在代码层面**排除**了对话框（`lib.rs:433/:511`）。因此「`powershell.exe` WinForms `ShowDialog()` 阻塞」只能作为**未确认的假说**保留，不是本轮实测、也不是已证根因。§3.1 把 test 变成**确定非交互**（子进程 + `SICO_TEST_PERMISSION_CHOICE` seam）是**加固**：无论将来 `open` 链路是否真的走到对话框，都不再依赖它。真正的保证是 §3.3 的工具侧有界化——`-Scope core` 会在界内以 `ERROR: TEST_TIMEOUT` 报出 `windows_host`，而不是拖死整段 scope。
- **r1 之前误报的产品侧 finding 已撤回**：本步 r1 前曾把「`--permission allow-persistent` 在进程内 `run()` 路径上未短路对话框」报为 `bug` finding（指向 `crates/sico-desktop-host/src/lib.rs:769-802`）。r1 复审证明该陈述与代码矛盾（对话框只在 `--permission` 缺省时被触达），故**该 finding 不再成立、予以撤回**；其对应的问题描述已按 §2 更正。
- **`test_command` 的环境依赖**：`crates/sico-cli/tests/test_command.rs:83` 硬编码 `crates/sico-cli/../../runner/sico-runner/target/debug/sico-runner.exe`；worktree 里没有 runner 的构建产物（runner 是独立 Cargo workspace，`cargo test --workspace` 不会构建它）→ exit 101。`SICO_RUNNER` 环境变量能救其中 4 个 sico-cli test，但救不了它。本步通过**在 worktree 内构建 runner workspace**（`cargo build --locked --offline --manifest-path runner/sico-runner/Cargo.toml`，**2m56s**，产物 `runner/sico-runner/target/debug/sico-runner.exe`，23,666,688 B，exit 0）来对齐 `dev` 主检出的既有环境。未改动任何 `crates/**` 产品代码。
- **未跑**：`-Scope docs`、`-Scope match`、`-Scope ui`、`-Scope runner`；也未用 `1.100.0-x86_64-pc-windows-gnu` 工具链复验（本步用 rustup active 默认的 msvc，而 `.\tools\verify.ps1 -Scope core` 不带 `-Toolchain` 时走的正是该默认）。
- **未纳入提交**：`target/`（含 `target/hang-hunt/`、`target/verify-logs/`、`target/tooling/`、runner 构建产物）全部为构建/临时输出，未 `git add`。

## 7. 改动文件清单

| 文件 | 改动 |
|---|---|
| `tools/verify.ps1` | 新增 `-CoreTestTimeoutSec` / `-CoreTestBuildTimeoutSec`；test 步骤改为「一次构建 + 逐二进制串行上界」；新增 `Invoke-BoundedProcess`（.NET Framework 4.8 兼容）；**r1**：日志名按 `<package>-<target>` 消歧 + 陈旧日志清理 + 汇总行仅在真跑过二进制时打印并改称 `binaries` + `-CoreTestTimeoutSec` 文档更正（~30 s 实测最大值） |
| `crates/sico-desktop-host/tests/windows_host.rs` | `bare_open_without_flags_does_not_usage_exit` 改为 spawn 子进程并注入 `SICO_TEST_PERMISSION_CHOICE`（新增 `invoke_child`）；**r1**：注释更正为「根因未识别 / 对话框假说未确认 / 代码排除该路径」 |
| `tests/architecture/module-boundaries.json` | `runtime` 增加 `sico-process-provider` |
| `docs/evidence/20261218-core-test-hang-m76.md` | 本文件 |

## 8. r1 复审整改（review-m76-r1，verdict p2-3items / fix-then-merge）

复审（在 `%TEMP%` 副本与裸命令下独立验证）确认核心交付成立：注入失败 test → `FAIL zz_review_forced_failure (exit 101, 0.2s)` → `110 passed; 1 failed; 0 timed out; of 111` → step exit 1 → `VERIFY_EXIT=1` 且真实断言进了 per-binary 日志；裸 `.\tools\verify.ps1 -Scope core` 三次 `VERIFY_OK`（115 s / 114 s / 132 s，计数一致、无文件抖动）；300 s 界触发类型化（90 passed / 20 timed out / `ERROR: TEST_TIMEOUT binaries=20`）；构建界触发（`ERROR: TEST_BUILD_TIMEOUT limit=1s`）；`windows_host` 仍断言同样三个条件且 `SICO_TEST_PERMISSION_CHOICE` 在 `lib.rs:772` 生效；module-boundaries 在 base 75dee46 确实为红且本次指派正确。**无逻辑改动**，本步只做三项 P2 措辞/命名修正：

### 8.1 根因措辞（§2.1/§2.2 + `windows_host.rs:140-149`）

原表述「`--permission allow-persistent` 在该路径上不起作用（实测：对话框仍然弹出）」与代码矛盾——`native_permission_dialog` 全库只有两个调用点（`lib.rs:433` `resolve_trust`、`lib.rs:511` `apply_permissions`），都写成 `matches.get_one("permission").map(parse_choice).transpose()?.unwrap_or(native_permission_dialog(...)?)`，**只有 `--permission` 缺省时才触达对话框**；`prepare_open`（`lib.rs:219-228`）透传同一份 `matches`，而本 test 传了 `--permission allow-persistent`。已更正为：**挂死根因未识别**、对话框是**未确认假说**、且**代码排除**该 test 路径的对话框。`windows_host.rs:140-149` 注释同步改为「child-seam spawn 是加固、非已证根因修复」。§3.1 的「加固」说明与 §5.1 的「0.2 s 返回」也改为与代码一致。**工具侧有界化（§3.3）才是真正的保证**，已明确写出。

### 8.2 日志名消歧（`verify.ps1:414-428`）

两个 target 同名 `cli`（`sico-app-cli` 与 `sico-cli`）；原按 `$binary.Target` 命名 → 都写 `test-binaries/cli.log`，**后者覆盖前者**（复审实测：`cli.log` 只剩 `sico-cli` 的 12 条 test，`sico-app-cli` 输出已丢失）。已改为按 **`<package>-<target>`** 命名（`sico-cli-cli.log` / `sico-app-cli-cli.log` / `sico-cli-test_command.log` …），并**清掉已不存在的 target 的陈旧日志**（`verify.ps1:420-428`），避免后续报告引用上一次运行的文件。

### 8.3 两处不实陈述

- `verify.ps1:41-46` 原写「every healthy binary in this workspace completes in under 5 s」，与实测不符：绿色运行里 `sico_http_provider` 为 **30.09 s**（49 tests）、`cli` 为 4.64 s。改为陈述真实值，并说明 300 s 默认对 30 s 观测最大值约 **10x** 余量。
- 证据 §3 头部原写「3 个文件，+225/-9」，实际是 **4 个文件，+359/-9**（`git diff --stat dev...94ca781`），已改正；与本报告 §7 表格一致。

### 8.4 整改后复验（裸命令，worktree `wt-76`，r1 tip `4581e29` 上）

```
[PASS] cargo fmt --check (3.9s)
[PASS] cargo clippy (4.5s)
[PASS] cargo test (workspace, per-binary bounded) (120.4s)
  test result: 110 passed; 0 failed; 0 timed out; of 110 binaries
[PASS] validate-module-boundaries (1.1s)
  MODULE_BOUNDARIES_OK model=openjdk-style packages=31 exceptions=4 language_cli=sico app_cli=sico-app host_cli=sico-desktop-host
VERIFY_OK scope=core log=D:\SorftWare\sico\.tower\worktrees\wt-76\target\verify-logs\verify-core-20261218-144236.log
```

- 命令：`.\tools\verify.ps1 -Scope core`（裸、无额外参数，`VERIFY_EXIT=0`）；总墙钟 **132 s**（14:42:35 → 14:44:47）。
- 两个 `cli` target 的消歧日志：`test-binaries/sico-app-cli-cli.log` 与 `test-binaries/sico-cli-cli.log`（各自含各自 crate 的 test；互相独立，无覆盖）。
- 陈旧日志清理生效：`test-binaries/` 只余当前枚举的 target 对应文件。

## 9. r2 复审整改（review-m76-r2，verdict p2-1items / fix-then-merge）

r2 复审在 tip `4581e29` 上**再次独立复验**整个交付且成立：注入失败 test → `FAIL cli exit 101` → `109 passed; 1 failed; 0 timed out; of 110 binaries` → `VERIFY_EXIT=1`，FAIL 行指向消歧日志 `sico-app-cli-cli.log` 且该日志含 `assertion \`left == right\` failed: reviewer forced failure`；两次连续干净运行计数一致（`VERIFY_OK` 110/110，118 s / 112 s）且无仓库抖动；1 s 界报 `ERROR: TEST_TIMEOUT binaries=21`（87 s，21 条日志路径全部消歧）；两个 `cli` 日志互异且各含自身 crate 的 test；清理逻辑不删本次运行所需的日志；计时措辞与实测一致（`sico_http_provider` 30.54 s 最大）。本步只做 **1 处阻塞措辞 + 4 处便宜清理**，无行为改动。

### 9.1 阻塞（P2-1）：`invoke_child` 的 doc comment 复述了已撤回的对话框机制

r1 只改了 `windows_host.rs:140-149`，但下方 50 行的 `invoke_child` doc comment（`windows_host.rs:199-203`）新写了一句把撤回机制当**事实**的断言：

> `/// ... an in-process \`run\` on the bare-open path would block on the native permission`
> `/// dialog instead.`

该句对这条路径为假，理由与 `:140-149` 现在所述相同：`native_permission_dialog` 只有两个调用点（`lib.rs:433` `resolve_trust`、`:511` `apply_permissions`），都只在 `--permission` 缺省时触达，而本 test 传了 `--permission allow-persistent`（`windows_host.rs:151-156`）。文件因此自相矛盾，并复述了分支已在证据 `:127` 撤回的断言。

**已改为**（只保留真实理由，一句）：

> `/// Spawns the \`sico-desktop-host\` binary as a child process so the headless`
> `/// permission seam (\`SICO_TEST_PERMISSION_CHOICE\`) can be injected into the`
> `/// child: the workspace forbids mutating this process's environment, so the`
> `/// seam has to go into a separate process. The child spawn also keeps the`
> `/// regression non-interactive.`

### 9.2 四处便宜清理

1. **证据 §3 行数**：`+359/-9` 是 94ca781 快照；r1 后 tip 为 `git diff --stat dev...4581e29` = **4 文件，+425/-9**。§3 头部已标注「94ca781 快照」并在其下加注说明 r1/r2 增量与最终 tip stat（§9.4）。
2. **§4 与 §5.2 标记**：两条转写是 r1 之前的运行（旧输出格式 `of 110`、`test-binaries\lifecycle.log`），已加「（r1 之前运行）」标记，避免与 §3.3 对当前输出的描述不一致。
3. **陈旧日志清理加守卫（`verify.ps1:420-428`）**：原清理在枚举为零（构建失败、`$expectedLogs` 为空）时也会执行，会**删掉上一次运行的 evidence**。已用 `if ($binaries.Count -gt 0)` 包住：构建失败时保留既有日志。
4. **`Invoke-BoundedProcess` doc 的「streaming」措辞**：原写「streaming its stdout and stderr to files」，实际是 `ReadToEndAsync()` 缓冲、在进程退出/被杀后才写文件。已改为「buffering … (ReadToEndAsync) and writing both to files after the process exits or is killed」。

### 9.3 分支 grep：无残留的撤回机制断言

```
grep -rn 'block on the native permission dialog|would block on the native|native permission dialog instead|blocking WinForms|dialog (a blocking WinForms|ShowDialog() blocks|dialog, which otherwise waits' (rs|ps1|md|json，排除 target/) → 0 命中
grep -rn 'native_permission_dialog|ShowDialog' → 仅 lib.rs:433/:511/:769/:805（定义与两个调用点，产品代码未改）与证据文件里明确标注「未确认假说/代码排除该路径」的条目
```

结论：`windows_host.rs` 已无任何 `block` 相关断言；分支上不再有任何把对话框当作**事实**的表述。

### 9.4 整改后复验（裸命令，worktree `wt-76`，tip 上）

```
[PASS] cargo fmt --check (4.1s)
[PASS] cargo clippy (5.1s)
[PASS] cargo test (workspace, per-binary bounded) (136.5s)
  test result: 110 passed; 0 failed; 0 timed out; of 110 binaries
[PASS] validate-module-boundaries (1.7s)
  MODULE_BOUNDARIES_OK model=openjdk-style packages=31 exceptions=4 language_cli=sico app_cli=sico-app host_cli=sico-desktop-host
VERIFY_OK scope=core log=D:\SorftWare\sico\.tower\worktrees\wt-76\target\verify-logs\verify-core-20261218-152205.log
```

- 命令：`.\tools\verify.ps1 -Scope core`（裸、无额外参数，`VERIFY_EXIT=0`）；总墙钟 **149 s**（15:22:04 → 15:24:33）。
- r2 增量（提交 `3591e18` vs `4581e29`）：3 文件，**+75/-14**（含 §9 证据追加；行为逻辑无改动）；r2 提交后的最终 tip stat：`git diff --stat dev...3591e18` = **4 文件，+486/-9**（即 `dev...HEAD`，含 r1+r2 全部）。
- 挂死根因仍**未识别**（§2/§8.1 立场不变）；本步未改变任何行为逻辑。
