# STEP-0713 — M24：双击 UI 链路接通（`script.ui` → `sico-runner --grant-ui`）

日期：2026-12-14。承接 [STEP-0682](./STEP-0682-m24-ui-runner-adapter.md) §9 的缺口：**已授权的 `script.ui` 包在 `sico-app run` 与 `sico-desktop-host open` 上没有任何落点**——两条入口都只会走 Wasmtime 进程后端，而 Wasmtime 不提供 `sico:script/ui@1.0.0` 的 host import，UI 包因此既无法运行、也没有类型化诊断。本轮接通全链并**默认拒绝**（`script.ui` 从不自动授予）。

## 1. 设计决策

**A. 新能力 `script.ui`（`SCRIPT_UI_CAPABILITY`）**：精确映射唯一的 `sico:script/ui@1.0.0` import（`SCRIPT_UI_INTERFACE_V1`）。`sico:script/ui@0.9.0` / `@2.0.0` / 无版本号均**不在**映射表内，落到 `capabilities_for_imports` 的 `UnknownCapability` 类型化拒绝。

**B. 能力集从 import 推导，不再硬编码**：`build_script_v1` 原先写死 `["script.args","script.stdio"]`；现改为 `capabilities_for_imports(component_imports(...))`。非 command 组件（如 scalar 组件）推导出**空集**。曾尝试在 build 期加「必须 import WASI CLI world」的强校验，但会打断 `runner/sico-runner/tests/provenance_runtime.rs` 的 `minimal_guest` 等标量夹具，**已回退**——非 command 组件推导空集，`authorize` 的闭包闸门仍会拦下 grant/manifest 不匹配。

**C. 默认拒绝**：`authorize` 的语义是 `granted = manifest ∩ host_grants`，`script.ui` 只有被显式请求才出现；`sico-app run` 必须显式 `--grant script.ui`；`sico-desktop-host open` 只能靠**持久化 allow-persistent 决策**或显式 `--grant`，两者皆无则类型化拒绝。任何情况下都不存在「UI 自动授予」。

**D. runner 路径（`sico-runtime`）**：`run_authorized_package_with_arguments` 先写临时 component，再按 `requires_ui_runner(package)`（= `granted` 含 `script.ui`）分流：
- **UI 分支** → `ui_runner_command`：`resolve_ui_runner()`（`SICO_RUNNER` → 同级 `bin/sico-runner(.exe)` → `../runner/sico-runner(.exe)` → PATH 名称）得到 runner 可执行文件，拼 `--grant-ui --fuel <n> --cancel-after-ms <ms> <component> [-- guest args...]`。缺 runner ⇒ `PackageRuntimeError::RunnerUnavailable(String)`，**绝不静默回退 Wasmtime**。
- **非 UI 分支** → 原 Wasmtime 命令逐字节不变（同一份 `wasmtime_command`）。
- **组合边界（v0，类型化拒绝）**：runner 路径只服务 `{script.args, script.stdio, script.ui}`；其余已授予能力（app 作用域 storage、network、clock、random、log）⇒ `PackageRuntimeError::UnsupportedRunnerCapability(Vec<String>)`。
- **退出码映射**（`classify_runner_fault`，RFC-0029）：`0–119` 为 guest 自身映射结果（`fault = None`）；`122` DomainError、`123` Cancelled、`124` Timeout、`125` ResourceLimit；其余（含 121、126–127、无码）⇒ HostFatal。

**E. 入口接线**：`sico-app run` 读 `arguments`（`--` 之后），UI 包先 `resolve_ui_runner()` 失败即报错；`sico-desktop-host open` 同理，`prepare_open` 对 UI 包**不解析 Wasmtime**（无 Wasmtime 的机器也能开 UI 应用）。

**F. 双击的持久化决策（`sico-desktop-host`）**：`open_with_persisted_decisions` 先用调用方显式 `--grant` 调 `open_installed`；命中 `HostError::Package(PackageError::HostDenied(_))` 时读 `persisted_decisions`（`PermissionStore::resolve` 在**全量请求**的包上，绑定的正是持久化记录）并把 `allow-persistent` 的能力并入 grant 重试。`authorize` 是严格的（`requested.difference(host_grants)` 非空 ⇒ `HostDenied`），所以裸双击（无 `--grant`）在 `{args,stdio,ui}` 包上必然 `HostDenied`，持久化回退必然触发；无持久化决策 ⇒ 拒绝（**无隐式自动授予**）。

## 2. 变更清单（全部在 mission 作用域内）

| 文件 | 变更 |
|---|---|
| `crates/sico-package/src/lib.rs` | `SCRIPT_UI_INTERFACE_V1` / `SCRIPT_UI_CAPABILITY` 常量；`capabilities_for_imports` 增加精确 `sico:script/ui@1.0.0` 映射；`is_supported_capability` / v1 manifest 允许列表（`args\|stdio\|ui`）；`build_script_v1` 改为从 `component_imports` 推导能力集与 `source_effects`；`authorize` 增加**闭包闸门**：v1 script 包的 `imported` 必须含 `script.args`，否则 `ImportManifestMismatch`（非 command 组件可被 pack，但永不成为合法 script 包） |
| `crates/sico-runtime/src/lib.rs` | `SCRIPT_UI_CAPABILITY` 引入；`PackageRuntimeError::RunnerUnavailable(String)` / `UnsupportedRunnerCapability(Vec<String>)` + `Display`；`run_authorized_package_with_arguments`（ui/wasmtime 分流、guest 实参转发、runner 退出码分类）；`requires_ui_runner` / `resolve_ui_runner` / `runner_executable_name` / `sibling_ui_runner` / `ui_runner_command` / `classify_runner_fault`；抽出 `wasmtime_command`（字节不变） |
| `crates/sico-app-cli/src/lib.rs` | `run_package` 读 `arguments`；**实参拒绝改为 `!ui_runner && !arguments.is_empty()`**——非 script 入口（`main()`）与非 UI script 包（Wasmtime 路径无 `args` 形参）都类型化拒绝，只有 runner 路径转发；UI 包先 `resolve_ui_runner()`；改调 `run_authorized_package_with_arguments`；抽出 `finish_package_run` 助手（退出码映射 + `Script runner` / `Runtime` 前缀诊断） |
| `crates/sico-desktop-host/src/lib.rs` | `open_command` 改调 `run_authorized_package_with_arguments(..., &[])`；`prepare_open` 对 UI 包走 `resolve_ui_runner()`（不解析 Wasmtime）；新增 `open_with_persisted_decisions` / `persisted_decisions` / `full_request_opened`；`prepare_open` 对 `--permission deny` **立即失败关闭**（持久化 allow-persistent 决策不可覆盖显式拒绝） |
| `crates/sico-runtime/tests/ui_runner.rs`（新增） | `requires_ui_runner` 判据 + `UnsupportedRunnerCapability` 类型化拒绝 |
| `crates/sico-app-cli/tests/cli.rs` | 新增 `run_grants_script_ui_to_the_in_process_runner`（拉起子进程注入 `SICO_RUNNER` 假 runner，断言 `--grant-ui` / `--fuel` / `--cancel-after-ms` / component 路径 / `--` 之后的 guest 实参）；round-2 新增 `run_refuses_arguments_on_the_wasmtime_script_path`（非 ui script 包 `--` 实参类型化拒绝、runner 未启动）与 `run_refuses_when_the_ui_runner_is_missing`（`SICO_RUNNER` 缺失 → `EXIT_TOOL_ERROR` + "Script UI runner unavailable"） |
| `crates/sico-desktop-host/tests/ui_runner_open.rs`（新增） | 首次 `open --grant …` 路由到 runner 并记录 allow-persistent；随后**裸双击**（无 `--grant`）复用持久化决策再次路由到 runner；round-2 增加第三次 `open --permission deny`（持久化 allow-persistent 不可覆盖显式拒绝，runner 未启动） |
| `crates/sico-app-cli/Cargo.toml`、`crates/sico-desktop-host/Cargo.toml` | dev-deps 增加 `wasm-encoder`（测试构造带 UI import 的 component） |
| `Cargo.lock` | 同步提交两条 `wasm-encoder` dev-dep 依赖边（`sico-app-cli`、`sico-desktop-host`），闭合 `--locked` 构建 |
| `crates/sico-package/tests/package.rs` | `script_input()` 换用 `composed_command()`；新增 `importing_components` 与 3 条能力推导/拒绝测试；roundtrip 与精确映射测试同步更新 |

> 注：`Cargo.lock` 不在 mission 作用域内，但 manifest 依赖变更（`wasm-encoder` dev-deps）要求同步提交锁文件，否则 `--locked` 构建（CI/release）失败——这是合并必需的提交。

## 3. 验证

均在 worktree `wt-2` 内、`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu`、`$USERPROFILE/.cargo/bin/cargo.exe`、`--offline`：

- `cargo test -p sico-package -p sico-runtime -p sico-app-cli --offline` → **全绿，87 passed / 0 failed**（含新增 `ui_runner` 3 条、`cli.rs` 9 条）。
- `cargo test -p sico-desktop-host --test ui_runner_open --test platform_parity --offline` → **4 passed / 0 failed**（`ui_runner_open` 1、`platform_parity` 3）。
- `cargo fmt --all -- --check` → **OK**。
- `cargo clippy -p sico-package -p sico-runtime -p sico-app-cli -p sico-desktop-host --offline --all-targets -- -D warnings` → **OK**（修掉 `index as u32` 截断、`.ends_with(".wasm")` 大小写比较、`run_package` 过长）。
- 干净 `git archive`（提交后 tip）上 `cargo metadata --format-version 1 --locked --offline` → **exit 0**（闭合 P1-2；此前 exit 101）。
- `tools/verify.ps1 -Scope ui` → **`VERIFY_OK`**（219.5s；runner UI e2e：`test result: ok. 3 passed` + `8 passed`，含 `real_backend::a_source_compiled_guest_builds_a_real_os_window` 与 `..._terminates_on_the_host_close_event`）。日志：`target/verify-logs/verify-ui-20261214-135010.log`。

## 4. 诚实收窄与残留

- **`cargo test -p sico-desktop-host` 整包未跑绿**：`windows_host.rs::bare_open_without_flags_does_not_usage_exit` 在本机（交互式 Windows 桌面）会阻塞在**原生权限对话框**上（约 80s 后 `native permission dialog failed` 断言失败）。**这是预存问题、非本轮引入**——把 `crates/sico-desktop-host/src/lib.rs` 恢复为 HEAD（`20e3f95`）版本后直跑同一条测试，行为完全相同（同样挂起、同样失败）。无头环境（CI）下该对话框无法阻塞，故本机会挂起。本轮未「顺路」修它，也未改测试。
- **持久化回退依赖 store 布局**：`full_request_opened` 直接按 `apps/<app_identity>/revisions/<revision_digest>/app.sapp` 读取（与 `sico-host-core` 的 `revision_path` 一致）。若 host-core 改写该布局，此处会静默失去持久化回退（裸双击退回 `HostDenied` 拒绝，仍 fail closed，但不再是「用持久化决策打开」）。
- **runner 限额只透传两项，同一包在两条路径的生效上限并不一致**：UI 路径把 `--fuel` 与 `--cancel-after-ms`（effective limits，已含 provenance 收窄）传给 runner；内存 / 表 / 实例 / hostcall 等上限**不**传给 runner，由 runner 自身的 `RunnerLimits` 兜底。以标准 Script profile 包（`script_profile_limits()`，`sico-package`）为例，两条路径的生效上限为：
  - **内存**：Wasmtime 路径 `min(64 MiB 包声明, 2560 MiB host)` = **64 MiB**；runner 路径是 runner 自身默认 `RunnerLimits::default().memory_bytes` = **2560 MiB**（`runner/sico-runner/src/limits.rs`），**约 40x 放宽**。
  - **hostcall fuel**：Wasmtime 路径 `min(100 000, 1 000 000)` = **100 000**；runner 路径是 runner 自身默认 `hostcall_fuel` = **`128 << 20`（134 217 728）**，**约 1342x 放宽**。
  - **fuel / 取消窗口**：两条路径一致（`--fuel 1 000 000`、`--cancel-after-ms 5000`）。
  provenance 收窄只作用于透传字段，UI 路径上未透传字段由 runner 默认兜底。这是 tower 已接受的 **v0 边界**；runner 侧 `limits` CLI 对齐（把 `memory`/`hostcall` 等作为可传参数、或按包预算收敛，使两条路径的生效上限逐字段一致）登记为**后续 STEP 待办**。
- **UI 应用的 5 秒取消窗口与 1M fuel（v0 边界）**：CLI 打包的 UI 应用生效 `--fuel 1 000 000` 与 `--cancel-after-ms 5000`。runner 中 `--cancel-after-ms` 在计时线程里 `token.request(CancellationSource::Timer)`（`runner/sico-runner/src/main.rs`），运行结果映射为 **`Cancelled` → 退出码 123**（`RunOutcome` 到退出码映射，`lib.rs`；**不是** `Timeout` 124——尽管 `classify_runner_fault` 确实把 124 映射为 `Timeout`）。因此一个 UI 应用运行超过 **5 秒**即被取消（退出 123，`fault = Cancelled`），或在此之前先耗尽 **1M fuel**——两者都在长时间交互前触发，UI 应用暂不能作为长驻前台进程运行。延长窗口 / 按应用配置取消时限登记为后续 STEP。
- **`UnsupportedRunnerCapability` 目前只能构造性触发**：v1 manifest 的允许列表本身只放 `{args,stdio,ui}`，storage/network 等无法出现在真实 v1 包上，所以该守卫是对未来放开允许列表的防御（测试用直接构造 `granted_capabilities` 触发）。
- **门 5（真双击证据）仍欠**：本轮以假 runner（`.cmd` 写 `%*`）验证命令行契约，尚未在真实 `sico-runner` + 真实 UI 包 + 真实双击下取证。

## 5. 收口数据

- 证据等级：**A（可执行证据）** 于 §3 所列命令；门 5 证据等级仍为 **设计+夹具**（假 runner）。
- 未翻任何 gate；未改 `docs/STATUS.md` / `docs/ROADMAP.md`；未 commit/push 到 `dev`。
- 变更文件即 §2 清单（**11 个作用域内文件** + `Cargo.lock`——后者为作用域外但合并必需的提交，因 `wasm-encoder` dev-deps 需同步更新锁文件）；最终 `git diff --name-only dev...HEAD` = **12 文件**，`.tmp/` 计数为 0。
