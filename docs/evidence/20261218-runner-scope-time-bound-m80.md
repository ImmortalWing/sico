# 2026-12-18 — M80：runner-scope-time-bound（把 `-Scope runner` 从「静默挂死」变成「有界 + 类型化超时报告」）

日期：2026-12-18。任务：**M80**（分支 `feat/m80-runner-scope-bound-give-verify-scope`，worktree `wt-80`，base `dev` b283300）。本步为**工具链可靠性证据步**，与 M76（`-Scope core`）同型，不推进里程碑前沿、不取 STEP 编号，按「日期 + 任务名」落证据。平台：Windows（Git Bash + Windows PowerShell 5.1 / .NET Framework 4.8），工具链 `1.100.0-x86_64-pc-windows-msvc`。

## 1. 动机：`-Scope runner` 在本机实测 7200 s 仍不返回

`-Scope runner` 与 `-Scope core` 是**两个独立的 Cargo workspace**（`runner/sico-runner/` 有自己的 `[workspace]`），M76 的 per-binary 扫描只覆盖根 workspace，**够不到 runner 套件**。改动前 runner 的两个 test 步骤都是无界 `cargo test`：

```powershell
# tools/verify.ps1:320-330（改动前，dev b283300）
Invoke-LoggedStep -Label 'runner workspace tests (timing-sensitive, serial)' -Action {
    $argsList = @('test', '--locked', '--offline', '--no-fail-fast', '--manifest-path', $manifest, '--test', 'runner')
    ...
    & $cargo @argsList
}
Invoke-LoggedStep -Label 'runner workspace tests (serial)' -Action {
    $argsList = @('test', '--locked', '--offline', '--no-fail-fast', '--manifest-path', $manifest)
    ...
    & $cargo @argsList
}
```

**实测数据点（本步的硬证据，来自主检出 `dev` b283300）**：

- `target/verify-logs/verify-runner-20261218-161238.log`：`-Scope runner` 于 **16:12** 启动，**18:00 被外层任务杀掉（7200 s 墙钟）**，日志**停在 `=== STEP: runner workspace tests (serial) ===` 这一行**，之后再无任何输出。
- 长杆是 `selfhost_compiler` 这个 test 二进制：`runner/sico-runner/target/debug/build/sico-runner/7590c5f706762d25/out/selfhost_compiler-7590c5f706762d25.exe`，**16:17:54 启动**，到 **17:26 仍存活且已烧掉 3000+ s CPU**。
- 结论：**100+ 分钟墙钟，无类型化错误、无终止信号**，整段 scope 静默挂死——与 M76 §1 的 175 字节日志是同一类问题。
- 另据本步实测，`selfhost_compiler.rs` 占 runner 套件 **698 个集成 test**（`runner/sico-runner/tests/`）中的 **335 个**，是本机 `-Scope runner` 耗时 90+ 分钟的主因；`src/` 另有 **66 个单元 test**，合计 **764** 个（两处均为 `#[test]` 实测计数，无 `#[tokio::test]`）。

## 2. 改动：复用 M76 的有界形态，不另起第二套机制

**`tools/verify.ps1`**

### 2.1 抽出共享的 `Invoke-BoundedTestPhase`（`tools/verify.ps1:200`）

M76 的「一次构建 + JSON 枚举 + 逐二进制串行上界」逻辑原先**内联在 `'core'` 分支里**，runner 无法复用。现原样提取为函数 `Invoke-BoundedTestPhase`（`:200`），`-Scope core` 与 `-Scope runner` 都调用它：

- **Phase 1（一次构建）**：`cargo test --no-run --message-format=json` 经既有 `Invoke-BoundedProcess`（`:134`，.NET Framework 4.8 兼容）执行，受 `-BuildTimeoutSec` 墙钟约束；超界报 `ERROR: TEST_BUILD_TIMEOUT scope=<scope> limit=<s>s`。
- **枚举**：只取 `reason == compiler-artifact` 且 `executable` 非空且 `profile.test == true` 的条目——即 cargo 真的会执行的那批二进制。**runner 实测枚举 65 个**（根 workspace 是 110 个）。
- **Phase 2（逐个串行、逐个上界）**：每个二进制经 `Invoke-BoundedProcess` 在 `-RunTimeoutSec` 墙钟内跑，各自 stdout/stderr 落 `<BinLogDir>/<package>-<target>.log[.err]`；超界则 `taskkill /T /F` 杀整棵进程树，记 `  TIMEOUT <target> (<wall>s, limit <s>s)`，继续下一个（`--no-fail-fast` 语义）。
- **类型化汇总**：`ERROR: TEST_TIMEOUT scope=<scope> binaries=<N>` + 每条形 `  TIMEOUT target=<name> binary=<path> wall=<s>s limit=<s>s log=<path>`；有任一超时或失败则 `$global:LASTEXITCODE = 1`，`Invoke-LoggedStep` 据此判 FAIL 并以非零码退出 scope。

**两个真实的坑（实测）**：

1. 该函数最初写成 `return $phaseExit`。由于诊断行都走 `Write-Output`，`return` 值会与那些输出行**拼成数组**，调用方的 `[int]$global:LASTEXITCODE = ...` 赋值直接抛 `ConvertToFinalInvalidCastException`（PowerShell 把 `System.Object[]` 赋给 int）。已改为在函数内直接设 `$global:LASTEXITCODE = $phaseExit`（`:365`，带注释说明原因），调用方不再捕获返回值。
2. `-HarnessArgs` 最初声明为 `[Parameter(Mandatory = $true)][string[]]$HarnessArgs`。`-Scope core` 传 `-HarnessArgs @()` 时**绑定失败**：`无法将参数绑定到参数"HarnessArgs"，因为该参数为空数组`，core 的 test 步骤 0.1 s 即 FAIL。PowerShell 的 Mandatory 参数**不接受空数组**。已改为 `[string[]]$HarnessArgs = @()`（可选、默认空数组），runner 传非空数组、core 传空数组，两者都不再走 Mandatory 绑定。

### 2.2 `-Scope runner` 两个 test 步骤都改成有界

| 步骤 | BuildArgs | HarnessArgs | PhaseLog / BinLogDir |
|---|---|---|---|
| `runner workspace tests (timing-sensitive, serial)` | `test --locked --offline --no-fail-fast --manifest-path <runner Cargo.toml> --test runner --no-run --message-format=json` | `--test-threads=1` | `runner-test-timing-targets.json` / `runner-test-binaries-timing/` |
| `runner workspace tests (serial)` | 同上但**不带** `--test runner` | `--test-threads=1 --skip prepared_program_reruns_are_isolated_and_survive_a_trap` | `runner-test-targets.json` / `runner-test-binaries/` |

`--test-threads=1` 与 `--skip` 的语义与既有注释一致（RSS/handle 预算断言量的是**进程级**指标，多线程 harness 会引入确定性 83 MB 假增长；STEP-0536 的 timing-sensitive 断言只测一次、第二步跳过），仅从 `cargo test ... --` 的透传改为逐二进制直传。

**新增参数**：

- `-RunnerTestTimeoutSec`（默认 **10800**）：per-binary 墙钟。取 3 h 是**宽护栏**而非紧界——`selfhost_compiler` 在 dev 上 6120 s 墙钟（3000+ s CPU）时仍未跑完，整套 `-Scope runner` 在 7200 s 被杀时都没结束，紧界只会把本应跑完的合法长杆误判成挂死。护栏的作用是**把真挂死变成类型化错误**，不是给健康二进制压时间。
- `-RunnerTestBuildTimeoutSec`（默认 **1800**）：与 core 的 `-CoreTestBuildTimeoutSec` 同值。

**per-binary 日志目录与 core 的 `test-binaries/` 完全隔离**（`runner-test-binaries-timing/`、`runner-test-binaries/`），core 的陈旧日志清扫不会删到 runner 的证据，反之亦然。

### 2.3 `-Scope core` 行为不变，仅换到共享函数

`'core'` 分支的 137 行内联逻辑原样搬进 `Invoke-BoundedTestPhase`，`-Scope core` 现在是一行调用（`tools/verify.ps1:582`），参数与目录名逐字不变（`core-test-targets.json` / `test-binaries/` / `-CoreTestTimeoutSec` / `-CoreTestBuildTimeoutSec`）。

### 2.4 文档同步

- `.DESCRIPTION` 与两个新参数的 `.PARAMETER` 块写明有界形态与默认值取值理由（`.DESCRIPTION` 有界描述 `:11-19`；`.PARAMETER RunnerTestTimeoutSec :58`、`.PARAMETER RunnerTestBuildTimeoutSec :71`）。
- `tools/README.md:67`（`validate-release-gate-contract.ps1` 行）补上「已接入 `verify.ps1 -Scope docs`」，与 `:62`（`check-status-truth.ps1`）的标注方式一致——该行此前漏标，而 `verify.ps1 -Scope docs` 早已在第 6 步执行它。
- `docs/STATUS.md` 统一验证入口块：`-Scope runner` 行注明 per-binary 有界。

## 3. 证明

### 3.1 清洁运行（有界，targeted subset + `-Filter`）

命令（worktree `wt-80`）：

```powershell
$env:RUSTUP_TOOLCHAIN='1.100.0-x86_64-pc-windows-msvc'
.\tools\verify.ps1 -Scope runner -Filter echo_roundtrips_and_exact_guest_exit_values_pass_through
```

```
[PASS] sico-process-provider fixture bins (0.6s)
[PASS] runner workspace tests (timing-sensitive, serial) (2.9s)
  test result: 1 passed; 0 failed; 0 timed out; of 1 binaries
[PASS] runner workspace tests (serial) (38.5s)
  test result: 65 passed; 0 failed; 0 timed out; of 65 binaries
VERIFY_OK scope=runner log=D:\...\wt-80\target\verify-logs\verify-runner-20261218-182953.log
```

**`VERIFY_EXIT=0`**。`-Filter` 收窄到 1 个 test，故 65 个二进制里 64 个「0 tests run」即返回，整段 scope 结束（不含首次构建）。65 个 per-binary 日志齐备于 `target/verify-logs/runner-test-binaries/`（`ls *.log | wc -l` = **65**），timing 步骤的 1 个在 `runner-test-binaries-timing/`。§3.3 之后用**最终版**文件复跑同一命令仍 `VERIFY_OK`（65/65，`verify-runner-20261218-184552.log`，其中 fixture bins 70.5 s 是与 `-Scope core` 构建竞争根 workspace cargo 锁所致，与本步改动无关）。

### 3.2 revert-red（有界在位 → 同一慢用例变类型化超时，scope 非零退出）

故意慢的用例：`dap_hundred_sequential_sessions_have_bounded_rss_handles_and_no_poisoning`，直跑该 test 二进制实测 **2.33 s**（`runner-*.exe <filter> --test-threads=1` → `finished in 2.33s`），超过 1 s 界。

```powershell
.\tools\verify.ps1 -Scope runner `
    -Filter dap_hundred_sequential_sessions_have_bounded_rss_handles_and_no_poisoning `
    -RunnerTestTimeoutSec 1
```

```
[PASS] sico-process-provider fixture bins (0.6s)
[FAIL] runner workspace tests (timing-sensitive, serial) (exit=1, 4.6s)
  log: D:\...\wt-80\target\verify-logs\verify-runner-20261218-185034.log
--- failure tail (last 30 lines) ---
test binaries: 1
  TIMEOUT runner (2.6s, limit 1s)
test result: 0 passed; 0 failed; 1 timed out; of 1 binaries
ERROR: TEST_TIMEOUT scope=runner binaries=1
  TIMEOUT target=runner binary=D:\...\runner\sico-runner\target\debug\build\sico-runner\95e4586398357991\out\runner-95e4586398357991.exe wall=2.6s limit=1s log=D:\...\runner-test-binaries-timing\sico-runner-runner.log
```

- **`VERIFY_EXIT=1`**：界内失败 → scope 以非零码退出；
- **类型化**：`ERROR: TEST_TIMEOUT scope=runner binaries=1`，给 `target` / `binary` / `wall` / `limit` / `log`，二进制名与上限都在行内；
- **不掩藏其余**：`--no-fail-fast` 语义下其余 64 个二进制仍逐个跑并判定，`of 1 binaries` 与枚举数一致（不会出现 `of 0` 的假绿）。

（§3.1 之后用**最终版**文件复跑同一命令，`RR_EXIT=1`、`wall=2.6s limit=1s`、`ERROR: TEST_TIMEOUT scope=runner binaries=1`——复现一致。）

### 3.3 revert-red（去掉界 → 同一慢用例无类型化地跑过界）

把 `tools/verify.ps1` 还原回 `HEAD`（即改动前的无界版本，`git show HEAD:tools/verify.ps1`），**同一 `-Filter`、不加任何 `-RunnerTest*TimeoutSec`**：

```
[PASS] sico-process-provider fixture bins (0.6s)
[PASS] runner workspace tests (timing-sensitive, serial) (4.1s)
  test dap_hundred_sequential_sessions_have_bounded_rss_handles_and_no_poisoning ... ok
  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 2.38s
[PASS] runner workspace tests (serial) (9.2s)
VERIFY_OK scope=runner log=D:\...\wt-80\target\verify-logs\verify-runner-20261218-183304.log
```

**`VERIFY_EXIT=0`**。无界版本让这个 2.38 s 的用例**无声地跑过任何 1 s 级的界**，全程无 `TEST_TIMEOUT` 行——这就是「删掉修复必须让测试红」的另一半：修复在位时同一用例是**类型化超时 + 非零退出**，删掉界就退回到**无声跑过界/挂死**。证明完毕已把修复版写回；该文件即 r1 提交 `95d235e` 的 `tools/verify.ps1`，sha256 `8c125f41…`（完整 `8c125f41e1b0b777202b9880ac12f6904b19b400c1efa81f3bc288c0e623c4ad`），§3.1 的 18:45:52 复跑与 §3.2 的 18:50:34 复跑用的就是它（r1 此处误记 `dcd3f52a…`，取自 §3.3 前的中间副本，已按评审更正）。r2 返工后最终交付版 sha256 见 §7。

## 4. 回归：本步顺带改到了 `-Scope core` 与 `-Scope docs` 的调用点

### 4.1 `-Scope core`（改用共享函数，参数逐字不变）

```powershell
.\tools\verify.ps1 -Scope core -Filter contract_json_cases_execute_against_source_and_lexer
```

```
[PASS] cargo fmt --check (3s)
[PASS] cargo clippy (2.2s)
[PASS] cargo test (workspace, per-binary bounded) (239.4s)
  test result: 110 passed; 0 failed; 0 timed out; of 110 binaries
[PASS] validate-module-boundaries (1.2s)
  MODULE_BOUNDARIES_OK model=openjdk-style packages=31 exceptions=4 language_cli=sico app_cli=sico-app host_cli=sico-desktop-host
VERIFY_OK scope=core log=D:\...\wt-80\target\verify-logs\verify-core-20261218-184349.log
```

**`VERIFY_EXIT=0`**，110 个二进制枚举 + 0 失败 + 0 超时——与 M76 §4 的 `110 passed; 0 failed; 0 timed out; of 110 binaries` 逐字一致，证明把 core 的内联逻辑搬进 `Invoke-BoundedTestPhase` 未改变其行为（`-Filter` 收窄到 1 个 test，故 110 个二进制里 109 个「0 tests run」即返回，枚举数仍是 110）。

> 注：本步首次跑 `-Scope core` 卡在**网络下载 wasmtime**（`tools/ensure-wasmtime.ps1` 在 `target/tooling/wasmtime.exe` 缺失时 `Invoke-WebRequest` 抓 GitHub release），worktree 冷树 + 无外网即挂死——**与本步的有界改动无关**，是 `-Scope core` 既有依赖。解决：把主检出的 `target/tooling/wasmtime-v46.0.1-x86_64-mingw{,.zip}` 拷进 worktree（sha256 `7e807f48…` 与 `ensure-wasmtime.ps1` 期望值一致），`ensure-wasmtime.ps1` 检测到已存在即跳过下载。

### 4.2 `-Scope docs`（README 标注改动不破坏任何文档合同）

```powershell
.\tools\verify.ps1 -Scope docs
```

```
[PASS] validate-step-0124 (0.7s)            STEP_0124_OK milestones=M14-M28 steps=unreserved ...
[PASS] validate-v1-version-single-source    V1_VERSION_SINGLE_SOURCE_OK version=0.1.0 source=Cargo.toml ...
[PASS] user-guide switcher (2.4s)            OK: 28 files checked across 14 pairs ...
[PASS] status-truth guard (0.8s)             STATUS_TRUTH_OK
[PASS] git diff --check (0.5s)
[PASS] validate-release-gate-contract (3s)   VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10
VERIFY_OK scope=docs log=D:\...\wt-80\target\verify-logs\verify-docs-20261218-184405.log
```

**`VERIFY_EXIT=0`**，6 步全 PASS——`tools/README.md:67` 的标注改动与 `docs/STATUS.md` 的统一验证入口改动均未破坏规划合同、版本单一真源、user-guide switcher、status-truth 守卫或发布门契约校验。

## 5. 未验证 / 如实声明

- **未跑完整 `-Scope runner`**：本机会超过 **90 分钟**（`selfhost_compiler.rs` 独自占 698 个集成 test 中的 335 个、另有 66 个单元 test，是本机耗时主因），且本步的完成定义不允许用全量跑证明。因此**`selfhost_compiler` 的真实最坏单二进制墙钟未测**——`-RunnerTestTimeoutSec` 默认 10800 的取值依据是 §1 的实测（6120 s 时仍未跑完），不是「测到它的正常时长」。这是本步**有意留下的缺口**，已写进参数文档。
- **未跑** `-Scope match` / `-Scope ui`；未跑 GNU 工具链（本步全程 `1.100.0-x86_64-pc-windows-msvc`）。`-Scope docs` 与 `-Scope core`（`-Filter` 子集）已回归，见 §4。
- **runner 套件在 dev 上本就因已知陈旧 golden 而红**：`runner/sico-runner/tests/selfhost_compiler.rs:6777` 有已知陈旧 golden-byte 块 48（复现约 100 s），故全量 `-Scope runner` 即便加界也预期为红；本步的界只保证**失败是类型化且有终止信号**，不改变该套件本身的红/绿。
- **未纳入提交**：`target/`（含 `target/verify-logs/`、runner 构建产物）全部为构建/临时输出，未 `git add`。
- 改动文件仅 `tools/verify.ps1`、`tools/README.md`、`docs/STATUS.md` 与本证据文件；**未触碰** `crates/**`、`runner/sico-runner/tests/**`、`release-gate-contract-v1.json`。

## 6. 改动文件清单

| 文件 | 改动 |
|---|---|
| `tools/verify.ps1` | 抽出 `Invoke-BoundedTestPhase`（`-Scope core` 原内联逻辑）；`-Scope runner` 两个 test 步骤改为「一次构建 + 逐二进制上界」；新增 `-RunnerTestTimeoutSec`（默认 10800）/`-RunnerTestBuildTimeoutSec`（默认 1800）及 `.PARAMETER` 文档；`-Scope core` 调用点参数逐字不变 |
| `tools/README.md` | `:67`（`validate-release-gate-contract.ps1`）补「已接入 `verify.ps1 -Scope docs`」，与 `:62` 标注一致 |
| `docs/STATUS.md` | 统一验证入口块 `-Scope runner` 行注明 per-binary 有界 |
| `docs/evidence/20261218-runner-scope-time-bound-m80.md` | 本文件（r1 证据 + §7 的 r2 返工证据） |

## 7. r2 评审返工（P1 命名冲突 / P2-1 帮助文本 / P2-2 哈希与计数）

评审 r1（`review-m80-r1`，p1-3items / fix-then-merge，tip `95d235e`）指出的**阻断缺陷**：`Invoke-BoundedTestPhase` 的循环局部 `$harnessArgs` 与参数 `[string[]]$HarnessArgs` **同名**（PowerShell 变量名不区分大小写），`:305-307` 先把参数覆写成 `@()`、再把该变量自加——结果是 `--test-threads=1` 与 `--skip …` **从未到达任何二进制**；带 `-Filter` 时过滤器还会被**复制成两个**。评审是**读 per-binary 日志内容**发现的（`-Scope runner -Filter prepared_program_reruns_are_isolated_and_survive_a_trap` 的第二步日志读到 `1 passed … 36 filtered out`，而按预期 argv 手跑是 `0 passed … 37 filtered out`）——r1 的 65/65 计数没暴露它，因为它只数了日志文件、没读内容。

### 7.1 修复（`tools/verify.ps1`）

- **P1**（`:307-314`）：循环局部改名为 **`$runArgs`**（与参数大小写不同、不再同一变量），`$runArgs += $HarnessArgs` 后经 `-ArgumentList $runArgs`（`:323`）传入 `Invoke-BoundedProcess`。加注释说明为何不能用同名局部（否则会被静默简化回去）。
- **P1 配套诊断**（`:315-319`）：新增 `SICO_VERIFY_ECHO_ARGV` 环境变量开关——置位时每个二进制启动前打印 `argv scope=<scope> target=<name> args=[…]`，使「harness 标志确实到达」成为**实测**而非代码阅读；默认关闭，正常输出不变。
- **P2-1**（`:215-217`）：函数帮助由「Returns the phase exit code (0 on clean, non-zero on any timeout/failure)」更正为「Sets `$global:LASTEXITCODE` … 且只返回诊断字符串」，与实现（`:365` 设全局、不 return）一致。

### 7.2 revert-red 对照（同一命令，修复前后）

`.\tools\verify.ps1 -Scope runner -Filter prepared_program_reruns_are_isolated_and_survive_a_trap`（`-LogDir target/verify-logs/m80-r2-{before,after}`）：

| 阶段 | 第二步 `runner` 二进制日志（`runner-test-binaries/sico-runner-runner.log`） |
|---|---|
| 修复前（`95d235e`，`$harnessArgs` 命名） | `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 0.22s` |
| 修复后（本轮） | `test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 37 filtered out; finished in 0.00s` |

即 **删掉修复（回到同名局部）→ 第二步的 `--skip` 失效**，timing 敏感用例在两步里都被测（`1 passed … 36 filtered out`），第二步还在忙着的机器上重测；**修复在位 → 第二步 `0 passed … 37 filtered out`**，跳过生效。两步各自只有第一步该跑该断言，这是 `verify.ps1:492-515` 与 `run-ci.ps1` 要求、且本 mission 必须保住的语义。**读的是日志内容，不是文件数。**

### 7.3 修复后实测（`VERIFY_EXIT=0`）

```powershell
SICO_VERIFY_ECHO_ARGV=1 .\tools\verify.ps1 -Scope runner -Filter prepared_program_reruns_are_isolated_and_survive_a_trap
```

```
[PASS] sico-process-provider fixture bins (0.7s)
[PASS] runner workspace tests (timing-sensitive, serial) (2.8s)
  test result: 1 passed; 0 failed; 0 timed out; of 1 binaries
[PASS] runner workspace tests (serial) (20s)
  test result: 65 passed; 0 failed; 0 timed out; of 65 binaries
VERIFY_OK scope=runner log=...\m80-r2-after\verify-runner-20261218-191724.log
```

- 第一步（timing-sensitive）`runner` 二进制日志：`1 passed … 36 filtered out`（不跳过，正是 STEP-0536 的唯一一次测量）；
- 第二步（serial）`runner` 二进制日志：**`0 passed … 37 filtered out`**（跳过生效），其余 64 个二进制 0 tests 即返回，`65 passed … of 65 binaries`。

**argv 实测**（交付版文件自己打印，不是从源码读的）：

```
  argv scope=runner target=runner args=[prepared_program_reruns_are_isolated_and_survive_a_trap --test-threads=1]
  argv scope=runner target=runner args=[prepared_program_reruns_are_isolated_and_survive_a_trap --test-threads=1 --skip prepared_program_reruns_are_isolated_and_survive_a_trap]
```

`--test-threads=1` 在两步都到达；`--skip …` 只在第二步到达。修复前第一步的 argv 是 `@($Filter, $Filter)`（重复过滤器、无 `--test-threads=1`），第二步同样两者皆失。

**`-Scope core` 回归**（`-Scope core -Filter contract_json_cases_execute_against_source_and_lexer`）：

```
[PASS] cargo fmt --check (3.1s)
[PASS] cargo clippy (2.4s)
[PASS] cargo test (workspace, per-binary bounded) (32s)
  test result: 110 passed; 0 failed; 0 timed out; of 110 binaries
[PASS] validate-module-boundaries (1.1s)
  MODULE_BOUNDARIES_OK model=openjdk-style packages=31 exceptions=4 language_cli=sico app_cli=sico-app host_cli=sico-desktop-host
VERIFY_OK scope=core log=...\m80-r2-core\verify-core-20261218-191904.log
```

110/110、`VERIFY_EXIT=0`，与 §4.1 逐字一致；核心 argv 现为 `args=[contract_json_cases_execute_against_source_and_lexer]`——110 行、**无重复过滤器**（修复前 `-Filter` 会被复制成两个），证明该函数对 `-Scope core` 的取值同样被修好了。

### 7.4 明确保留（不在本次范围）

- **`sico-process-provider fixture bins` 构建**（`tools/verify.ps1:500`，`-Scope runner` 第一步）仍是无界 `cargo build`——本 mission 声明范围只有「两个 test 步骤」，评审也仅将其记为 nit。**本次未改**，明确保留。
- 计数更正为精确值：`tests/` **698** 个集成 test + `src/` **66** 个单元 test = **764**（`#[test]` 实测，`#[tokio::test]` 为 0），见 §1/§5。
- 交付版 `tools/verify.ps1`（本轮）sha256：`fc2a17681eafea837f6752a9c18287e0b3930ab11a1c39aa770f0bfdd3f9af17`。