# 2026-12-21 — M81：干净已提交 SHA 的 M25 候选编排（诚实部分证据，候选未产出，v1.0 保持 NO-GO）

日期：2026-12-21。任务：M81 m25rc clean-SHA release candidate（分支 `feat/m25rc-clean-sha-release-candidate-eviden`，worktree `wt-81`）。承接 owner 路由（2026-12-20）：P1 = 在干净已提交 SHA 上运行完整候选编排。**未取号 STEP**（M25 计划「no STEP numbers reserved」），以日期命名。按 mission 逐项记录真实数字；任何未跑 scope、冷启动前置、外部阻塞逐字写明，不粉饰。**本轮结论：干净候选未产出；`v1.0` GO 保持 NO-GO；新增一条具名阻塞（主机缺 GNU C 编译工具链），既有 Windows Sandbox D1–D3 与 Authenticode 签名阻塞原样保留。**

## 1. 基线记录（任务 1，构建前）

| 项 | 值 |
|---|---|
| 工作树 | `D:\SorftWare\sico\.tower\worktrees\wt-81`（仅本分支写入方） |
| 分支 | `feat/m25rc-clean-sha-release-candidate-eviden`（base `dev`） |
| **clean 已提交 SHA** | `443dd98fe12194b1ff8b48b7f88a7d155ec8a2f6`（`dev` tip，与 mission 给出的 clean SHA 一致） |
| 构建前 `git status --short` | 空（clean） |
| rustc | `rustc 1.100.0 (0ef1bc386 2026-11-09)`，host `x86_64-pc-windows-gnu`（`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu` 下） |
| cargo | `cargo 1.100.0 (3acc79c0c 2026-11-05)` |
| Wasmtime（打包 Runtime） | `wasmtime 46.0.1 (823d1b8f2 2026-06-24)`，位于主检出 `D:\SorftWare\sico\target\tooling\wasmtime-v46.0.1-x86_64-mingw\wasmtime.exe`，旁附 `LICENSE` |
| 工具链选择 | `rust-toolchain.toml` channel `1.100.0`（无 host 后缀）；`rustup default` = `stable-x86_64-pc-windows-msvc`；安装的 1.100.0 有 `x86_64-pc-windows-gnu` 与 `x86_64-pc-windows-msvc` 两套 |
| 环境前置 | `verify.ps1 -Scope docs` 在干净树先行跑过：**exit 0，6/6 PASS**（de-risk，`verify-docs-20261221-102116.log`） |

> 说明：`release-windows.ps1` 的 `Assert-SafeChildPath` 强制 `OutputRoot` 必须在仓库根之下（`release-windows.ps1:406-412`），无法写「仓库外」；本运行把 OutputRoot 与日志放在**被 gitignore 的** `target/` 与 `.tmp/` 下（`dist/` 亦被忽略但非构建产物目录），未进入版本控制。此为工具硬约束，非省略。

## 2. 候选编排（任务 2：`tools/release-windows.ps1`，无跳过）

命令（worktree 内，`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu`）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools/release-windows.ps1 `
  -OutputRoot target/release-outputs/build-1 `
  -RuntimePath "D:\SorftWare\sico\target\tooling\wasmtime-v46.0.1-x86_64-mingw\wasmtime.exe"
```

- 未传 `-AllowDirty`（工作树 clean，见 §1），未传 `-SkipQualityGates`。
- 启动约 10:22，结束约 10:43（约 21 分钟）。
- **结果：`GATE_EXIT=1`**，中止于 `verification scope 'core' failed with exit code 1`（`release-windows.ps1:51` throw）。
- **零发布产物产出**：中止发生在第一个 scope（core）的测试阶段，早于 `cargo build --release`（`release-windows.ps1:272`）与打包阶段，`target/release-outputs/` 不存在。

### 2.1 每 scope 结果（只跑到了 core）

| scope | 结果 | 明细 |
|---|---|---|
| core | **FAIL** | `cargo fmt --check` PASS（6.9s）；`cargo clippy` PASS（98.5s）；`cargo test` FAIL（586.6s）：113 个二进制，**108 passed / 5 failed / 0 timed out**；module-boundaries 未跑（门在 test 后，未到达） |
| runner | 未运行 | 门中止于 core |
| ui | 未运行 | 门中止于 core |
| docs | 未运行 | 门中止于 core（本任务在 §1 单独跑过 docs，6/6 PASS） |
| match | 未运行 | 门中止于 core |

### 2.2 core 失败的 5 个二进制（均为 `sico-cli` 集成测试，exit 101，<1.3s）

`tetris_vision_chain`（1.3s）、`test_command`（0.3s）、`checked_result_seam`（1s）、`modules_command`（1s）、`packages_resolve`（0.8s）。

**根因（第一层，逐字）**：全部 5 个失败的断言均为
「`sico: sico-runner executable not found (SICO_RUNNER, sibling, or PATH)`」或
「`build the runner workspace first (...\runner\sico-runner\target\debug\sico-runner.exe missing)`」。

这 5 个测试（及 `packages_command.rs`）的 runner 解析辅助逻辑（如 `crates\sico-cli\tests\modules_command.rs:96-102`）为：
`if std::env::var_os("SICO_RUNNER").is_none() { let runner = CARGO_MANIFEST_DIR/../../runner/sico-runner/target/debug/sico-runner.exe; if runner.is_file() { env SICO_RUNNER } }`——**冷工作树里该二进制不存在**，测试未设 `SICO_RUNNER` 就调用 `sico`，`sico` 以 127 退出。

**这是冷启动前置缺口，不是源码回归**：主检出存在该二进制（`runner\sico-runner\target\debug\sico-runner.exe`，23,667,712 字节，构建于 2026-12-18），故 dev 上 core 绿；fresh worktree 无此物，而 gate 的 scope 顺序为 `core → runner → ui → docs → match`，runner scope 在 core 之后才构建 runner workspace，**无法先行满足 core 的前置**。`verify.ps1` 的 runner scope 对 `sico-process-provider --bins` 有同样的「先建 fixture」步骤（`verify.ps1:514-516`），但对 `sico-runner` 主二进制无等价步骤。已作为 finding 上报（见 §6）。

## 3. 第二层阻塞：GNU 目标在本主机不可构建（具名外部/环境阻塞）

修复第一层前置（构建 runner 二进制）后，gate 仍无法产出 GNU 候选，原因如下（全部实测）：

1. **gate 强制 GNU**：`release-windows.ps1:244-251` 要求 `rustc -vV` 的 host 为 `x86_64-pc-windows-gnu`，否则 throw；`validate-release-manifest.ps1:14` 强制 `manifest.target == x86_64-pc-windows-gnu`。
2. **主机默认工具链是 MSVC**：`rust-toolchain.toml` channel `1.100.0` 解析到已安装的 `1.100.0-x86_64-pc-windows-msvc`（`rustup default` = `stable-x86_64-pc-windows-msvc`）。主检出二进制均为 MSVC：`runner\sico-runner\target\debug\sico-runner.exe` 含 `VCRUNTIME140.dll` 导入。
3. **GNU C 编译缺 `gcc.exe`**：GNU 目标上 `cc`（`cargo tree -i cc`：根 workspace 由 `ring v0.17.14` 经 `rcgen/rustls → sico-http-provider` 引入；runner workspace 由 `ring` + `wasmtime v47.0.2`/`wasmtime-internal-fiber` 引入）需要真实的 MinGW/Cygwin `gcc`。rustup GNU 工具链自带的 `self-contained\x86_64-w64-mingw32-gcc.exe` **只作链接器，不能编译 C**——其旁 `GCC-WARNING.txt` 逐字：「gcc.exe contained in this folder cannot be used for compiling C files - it is only used as a linker. In order to be able to compile projects containing C code use the GCC provided by MinGW or Cygwin.」。全机有界搜索（`C:\Program Files\Git\mingw64\bin`、`C:\msys64\mingw64\bin`、`C:\mingw64`、`C:\Program Files\mingw64`）未发现 `gcc.exe`。
4. **GNU 目标还缺可用的 `dlltool.exe`**：GNU 链接需要 MinGW `dlltool`；PATH 上无此物；rustup 自带的 `self-contained\dlltool.exe` 存在但 rustc 调用它时报 `CreateProcess` 错（构建日志：`error: dlltool could not create import library ... dlltool.exe: CreateProcess`）。
5. **实测 GNU runner 构建失败**：把 `self-contained` 目录加入 PATH 后重试 `cargo build --locked --offline --manifest-path runner/sico-runner/Cargo.toml`，仍失败——`error occurred in cc-rs: failed to find tool "gcc.exe": program not found`（windows-sys 经 dlltool 亦失败）。
6. **受影响范围精确**：6 个 release 包（`sico-cli`、`sico-app-cli`、`sico-language-server`、`sico-ai-tools`、`sico-registry-server`、`sico-desktop-host`）**均不依赖** `ring`/`sico-http-provider`（`cargo tree -p <pkg> -i ring` 为空）。因此 GNU 的 gcc 需求只落在 **core 与 runner 两个验证 scope**（core 的 `--workspace --all-targets` 编译 `sico-http-provider`→ring；runner 构建 runner workspace），release 构建本身不需要 gcc。

### 3.1 gate 工具链不一致（MSVC 构建 + GNU 声明，实测证明）

`verify.ps1` core scope 在未传 `-Toolchain` 时**删除** `Env:RUSTUP_TOOLCHAIN`（`verify.ps1:614-616`）；因 `release-windows.ps1` 以 `&` 在进程内调用 verify（`Invoke-VerificationScope`，`release-windows.ps1:45-63`），该删除对 gate 进程持续生效，使 core 之后各 scope 与 `cargo build --release`（`release-windows.ps1:272`）全部回落到 `rust-toolchain.toml` 默认（MSVC），而 manifest 的 `toolchain.rustc` 取自 GNU 时代的捕获（`release-windows.ps1:245`）。

**实证**（`verify-core-20261221-102239.log` clippy 步骤）：编译了 `windows_x86_64_msvc v0.52.6`、`find-msvc-tools v0.1.11`、`windows-targets v0.52.6`、`windows v0.52.0`——MSVC 目标 crate，**证明 core scope 实际以 MSVC 构建**。同一步骤也成功编译 `ring v0.17.14`（GNU 下因缺 gcc 必然失败），进一步印证 MSVC。

结论：即便绕过第一层前置，gate 也会产出「manifest 声明 GNU、实际 MSVC 构建」的不一致候选——这不是一个可发布的候选。

## 4. 两次独立 clean build 与全资产比较（任务 3，诚实未达）

- Build 1（§2）在 core scope 中止，**未进入 release 构建与打包**，产出资产集为空。
- Build 2 **未运行**：build 1 未产出可比较的资产集，无「全资产 SHA-256 比较」可言。准备但未使用资产比较脚本 `.tmp\compare-assets.ps1`（幂等、退出码 0=全同）。
- 因此 M25 门 3「two independent clean builds byte-identical」与「reproducible bundle」在本次运行中**未达到**，逐字记录，不声称。

## 5. 诚实裁决

- **clean 已提交 SHA 完整候选：未产出**（GNU 目标在本主机不可构建 + gate 工具链不一致 + 冷启动 runner 前置缺口）。
- **`v1.0` release GO：保持 NO-GO**。新增具名阻塞：主机缺 GNU C 编译工具链（MinGW `gcc` 与可用 `dlltool`，GNU 目标上 `ring`/`wasmtime` 经 `cc` 需要）。
- **既有外部阻塞原样保留，未声称解决**：Windows Sandbox D1–D3（install/run/upgrade/uninstall 只读沙箱证据）；Authenticode 签名（`DEC-M25-SIGNING-DEFERRAL`）。
- **未做**：未 tag、未 publish、未签名、未创建 `v1.0` 标签、未 bump `1.0.0`（与 WP1 裁决一致：RC 只是证据通道/候选标签）。

## 6. 上报 finding（tower 协议，均不在本任务 scope 内修复）

| 类型/严重度 | 标题 | 位置 |
|---|---|---|
| improve / high | Release gate cannot produce a GNU-target candidate on this host: no MinGW gcc for C compilation | `tools/release-windows.ps1:244-251`；`tools/verify.ps1:593-643` |
| bug / high | verify.ps1 core scope strips `RUSTUP_TOOLCHAIN`, so gate scopes build MSVC while the release manifest claims GNU | `tools/verify.ps1:593-616`；`tools/release-windows.ps1:45-63,244-280` |
| improve / medium | Cold-tree release gate fails at core: sico-cli integration tests need a runner binary no in-gate step builds first | `crates/sico-cli/tests/*.rs`；`tools/release-windows.ps1:264-270` |

## 7. 命令与退出码

| 命令 | 结果 |
|---|---|
| `verify.ps1 -Scope docs`（干净树，de-risk） | exit 0，6/6 PASS |
| `release-windows.ps1`（无跳过，build-1） | **exit 1**，core scope test 失败，`GATE_EXIT=1` |
| runner GNU 前置构建（`cargo build --manifest-path runner/sico-runner/Cargo.toml`，GNU） | exit 101（cc-rs 缺 gcc.exe / dlltool CreateProcess） |
| `git status --short`（任务后） | 空（本次全部写入在 `target/`、`.tmp/`、`docs/evidence/m25/` 下，前两者 gitignore） |

日志（未提交，均在被忽略路径下）：`.tmp/release-build1.log`（gate 全输出 2550 B / 25 行）、`target/verify-logs/verify-core-20261221-102239.log`、`target/verify-logs/test-binaries/sico-cli-{tetris_vision_chain,test_command,checked_result_seam,modules_command,packages_resolve}.log`、`.tmp/prereq-runner-build.log`/`.tmp/prereq-runner-build2.log`（GNU 前置构建失败日志）。

## 8. 要达到候选所需（后续接手路径）

1. 让 GNU 目标可构建：在主机提供 MinGW-w64 工具链（`gcc.exe` + `dlltool.exe` 入 PATH），或把发布目标改为 `x86_64-pc-windows-msvc`（须同步放宽 `release-windows.ps1:244-251` 与 `validate-release-manifest.ps1:14`，并保证 manifest 与产物一致）。
2. 修复 gate 工具链不一致：在 `release-windows.ps1` 顶层解析一个工具链并断言各阶段一致（或在 `Invoke-VerificationScope` 透传 `-Toolchain`，不再依赖 `verify.ps1` 的删除分支）。
3. 冷启动前置：在验证循环前构建 `runner/sico-runner` debug 二进制（或导出 `SICO_RUNNER`）。
4. 然后重跑本 §2 命令（无跳过），完成两次独立 clean build 与全资产 SHA-256 比较。
5. Windows Sandbox D1–D3 与 Authenticode 签名仍为 owner/外部阻塞，未闭合前 v1.0 GO 保持 NO-GO。

## 9. 未验证项（明示）

- 未运行 `-Scope runner`/`ui`/`match`（gate 中止于 core，本任务未单独跑）；`-Scope docs` 单独跑过且 PASS。
- 未产出任何发布资产（无 asset hash 表可写）；未做两次构建比较。
- 零 Rust/脚本源码改动；`tools/release-windows.ps1` 与 `tools/validate-release-manifest.ps1` 逐字节未动（本任务仅新增证据文档）。

---

## 10. M83 跟进（2026-12-21）：门具名工具链、冷启动前置与 GNU C 前置检查

日期：2026-12-21。任务：M83 gatefix release gate toolchain and cold-tree prerequisites（分支 `feat/gatefix-release-gate-toolchain-and-cold`，worktree `wt-83`）。承接 M81 §8 的接手路径。**本轮结论：门已改为「单工具链显式透传 + 逐 scope 主机断言 + GNU C 类型化前置检查 + 冷启动 runner 构建」；本机仍无法产出 GNU 候选，因主机缺 MinGW-w64 的 `gcc.exe` 与可用 `dlltool.exe`，门在首个长构建前以类型化 `PREFLIGHT_GNU_C_MISSING` 拒绝。GNU 目标契约未放宽、目标未切换、MSVC 证据仍须另行具名（strategy-review-replan-v1 §9）。**

### 10.1 门修复内容（源码级）

`tools/release-windows.ps1`：

1. **单工具链解析**：`Get-ToolchainChannel` 读 `rust-toolchain.toml` channel（`1.100.0`）；`Resolve-GateToolchain` 解析为 `1.100.0-x86_64-pc-windows-gnu`（经 `rustup which --toolchain` + `rustup run <tc> rustc -vV` 校验 host），并把 `$env:RUSTUP_TOOLCHAIN` 钉在门进程上。缺工具链或 host 非 GNU 为类型化拒绝（`PREFLIGHT_TOOLCHAIN_MISSING` / `PREFLIGHT_TOOLCHAIN_HOST_MISMATCH`）。
2. **逐 scope 透传 + 主机断言**：`Invoke-VerificationScope` 对每个 scope 显式传 `-Toolchain $gateToolchain`（修复 M81 §3.1 的「verify.ps1 core 删除 `RUSTUP_TOOLCHAIN` → 门按 MSVC 构建、manifest 声明 GNU」）；scope 结束后用 `rustc -vV` 探测实际 host 记入 `verification[].toolchainHost`，任一 scope host ≠ GNU 即 `VERIFICATION_TOOLCHAIN_MISMATCH` 拒绝。manifest 增 `toolchain.name`。
3. **GNU C 类型化前置**：`Test-GnuCCompiler` 在首个长构建（runner 构建 / core 验证）之前运行——`gcc.exe` 必须真正 `-c` 编译一个 C 源（rustup 自带 self-contained gcc 只能当链接器，不能编译 C），`dlltool.exe` 必须用 `.def` 实际生成导入库（rustup 自带 self-contained dlltool 在 rustc 调用时报 CreateProcess）。缺/坏为 `PREFLIGHT_GNU_C_MISSING` / `PREFLIGHT_GNU_C_BROKEN`，逐字具名并给出修复建议；`-SkipQualityGates` 时降级为警告（发布包不编译 C，M81 §3.6）。
4. **冷启动 runner 构建**：验证循环前 `cargo build --locked --offline --manifest-path runner/sico-runner/Cargo.toml` 构建 debug 二进制并导出 `SICO_RUNNER`，修复 M81 §2.2 的「core scope 里 sico-cli 集成测试因冷工作树无 runner 二进制而失败」；产物缺失为 `PREFLIGHT_SICO_RUNNER_MISSING`。

`tools/validate-release-manifest.ps1`：新增 `TOOLCHAIN_IDENTITY_INVALID`（`toolchain.name` 必须以 GNU 结尾）、`VERIFICATION_TOOLCHAIN_HOST_MISSING`、`VERIFICATION_TOOLCHAIN_MISMATCH`（逐 scope `toolchainHost` 必须为 `x86_64-pc-windows-gnu`），即「manifest 永不声明未构建的目标」。

`tools/test-release-manifest.ps1`：新增 revert-red——MSVC host、缺 host、非 GNU 工具链名；以及 `release-windows.ps1` 的源码契约断言（`-Toolchain` 透传、`PREFLIGHT_GNU_C_*`、`PREFLIGHT_SICO_RUNNER_MISSING`、`VERIFICATION_TOOLCHAIN_MISMATCH`）。

### 10.2 回归证明（旧行为接受，新行为拒绝）

- 旧 `validate-release-manifest.ps1`（`git show HEAD:tools/validate-release-manifest.ps1`，即 M81 版本）对 `target/tmp/release-manifest-test/msvc-host.json`（core 记 `toolchainHost=x86_64-pc-windows-msvc`）：**exit 0，`RELEASE_MANIFEST_OK`**——正是 M81 §3.1 的洞（接受 MSVC 证据）。
- 新 `validate-release-manifest.ps1` 对同一 manifest：**拒绝 `VERIFICATION_TOOLCHAIN_MISMATCH scope=core host=x86_64-pc-windows-msvc`**。
- `powershell -File tools/test-release-manifest.ps1` → `RELEASE_MANIFEST_TESTS_OK valid=1 revert_red=missing-runner,msvc-host,no-host,bad-toolchain-name source_contract=release-windows`（exit 0）。

### 10.3 干净 SHA 门运行（本机实测，诚实拒绝）

命令（worktree 内，`git status` 空，无 `-AllowDirty` / `-SkipQualityGates`）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools/release-windows.ps1 `
  -OutputRoot target/release-outputs/build-1 `
  -RuntimePath "D:\SorftWare\sico\target\tooling\wasmtime-v46.0.1-x86_64-mingw\wasmtime.exe"
```

- 干净已提交 SHA：`42c5288`（门运行时的分支 tip）。
- 结果：**exit 1，约 4.4s**（无任何长构建启动；此前 M81 首失败在 ~21 分钟的 core scope 测试阶段）。类型化拒绝逐字：
  `PREFLIGHT_GNU_C_MISSING tool=gcc.exe fix='install MinGW-w64 (gcc), add its bin to PATH, or set SICO_MINGW_BIN'`
- 前置检查分支实测（AST 提取 `Test-GnuCCompiler` 驱动，脚本 `.tmp/probe-preflight-branches.ps1`，未提交）：
  - 无 gcc（PATH 无 + 无 `SICO_MINGW_BIN`）→ `PREFLIGHT_GNU_C_MISSING tool=gcc.exe ...`（实测）；
  - 假 gcc（不能编译 C）→ `PREFLIGHT_GNU_C_BROKEN tool=gcc.exe detail='cc-rs needs a real C compiler; rustup self-contained gcc is a linker only' gcc=<path>`（实测）；
  - `dlltool.exe` 分支（`PREFLIGHT_GNU_C_MISSING tool=dlltool.exe` / `..._BROKEN tool=dlltool.exe`）为代码审查级——本机 gcc 检查先触发，dlltool 分支未实测；`-SkipQualityGates` 警告分支同为代码审查级（未跑长构建，避免触发完整发布链）。
- 主机前置逐字：`gcc.exe` 不在 PATH；`dlltool.exe` 不在 PATH；已装工具链仅 `1.100.0-x86_64-pc-windows-gnu` 与 `1.100.0-x86_64-pc-windows-msvc`（默认 active = MSVC）。
- 门日志：`.tmp/gatefix-build1.log`（未提交，gitignored；530 B / 8 行，SHA-256 `fa9a1d17e8eca8219c8bdeda42d1813a1b50d4980892e6804c95be92475fd5ef`）。

### 10.4 诚实裁决

- **GNU 候选仍未产出**：本机缺 MinGW-w64 `gcc.exe` 与可用 `dlltool.exe`，门以类型化拒绝中止——这是修复后的正确行为，不是放松。
- **`v1.0` release GO：保持 NO-GO**。具名阻塞更新为：主机缺 GNU C 编译工具链（MinGW-w64 `gcc` + 可用 `dlltool`，供 core/runner 验证 scope 的 cc-rs：`ring`/`wasmtime`）。既有 Windows Sandbox D1–D3 与 Authenticode 签名阻塞原样保留。
- **GNU 目标契约未放宽**：`release-windows.ps1` 的 host 检查与 `validate-release-manifest.ps1` 的 target 检查原样保留（并新增逐 scope host 断言与工具链名检查）；目标未切换 MSVC；未 tag、未 publish、未签名、未 bump 版本。
- **未跑**：`-Scope core/runner/ui/match`（门在 GNU C 前置处拒绝，未进入任何 scope）；`-SkipQualityGates` 全链（未跑长构建）。
- **后续接手路径**（更精确）：在主机提供 MinGW-w64（`gcc.exe` + 可用 `dlltool.exe` 入 PATH，或设 `SICO_MINGW_BIN`），重跑本 §10.3 命令（无跳过）；再完成 M81 §8.2/§8.3（双次 clean build 全资产比较、Sandbox D1–D3）。
