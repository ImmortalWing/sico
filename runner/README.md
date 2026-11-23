# runner/ —— Sico Script 执行与 DAP（独立 Cargo workspace）

本目录是 **`sico-runner` 独立 Cargo workspace**（不在根 `Cargo.toml` 的 `members` 里），负责 Script 执行与 DAP 集成。**独立 workspace 的后果**：根命令 `cargo fmt --all -- --check` 不覆盖它，`tools/run-ci.ps1` 单独跑 `fmt (runner)` / `clippy (runner)`；本机验证请用 `--manifest-path .\runner\sico-runner\Cargo.toml`（AGENTS.md §8）。

## 角色

按 [AGENTS.md §4](../AGENTS.md)：Runtime/runner 拥有 Store 生命周期、限额、调度、取消与类型化执行结果。它**不**拥有源码语义重释，也**不**是编译器。

## 源文件（`sico-runner/src/`）

| 文件 | 职责 |
|---|---|
| `lib.rs` | 库根：组件加载、Store 构建与类型化执行 |
| `main.rs` / `bin/` | CLI 入口 |
| `bootstrap.rs` | 启动与宿主能力接线 |
| `dap.rs` | Debug Adapter Protocol 集成 |
| `scheduler.rs` | 调度（bounded structured concurrency） |
| `stream_provider.rs` | 流式 provider 边界 |
| `http2.rs` | HTTP/2 传输（与 `crates/sico-http-provider` 配合） |
| `picker.rs` / `picker_d2d.rs` | 路径选择器与 D2D 变体 |
| `ui.rs` | UI 能力接线 |

## 测试

- `tests/` 下的集成与固件测试（含 M22 燃料剖析 `m22_fuel_profile.rs`、oracle 对拍 `selfhost_compiler.rs`）。
- 本机验证：`cargo test --locked --offline --manifest-path .\runner\sico-runner\Cargo.toml`（AGENTS.md §8）。

## 开发者须知

- **独立 workspace**：所有 cargo 命令必须带 `--manifest-path`；不要假设根 workspace 状态适用于它。
- **平台句柄线程亲和**：持有窗口句柄/线程亲和资源的类型必须显式声明 `!Send`/`!Sync`（`PhantomData<*mut ()>` 等刻意标记 + 编译期负约束断言），不得依赖偶然字段；`HWND`/`HDC`/`HBITMAP` 等 `windows` 0.52 句柄是 `pub struct(pub isize)`（本身 `Send+Sync`），一旦失去裸指针字段，跨线程误用会静默成立（AGENTS.md §7 来源 STEP-0577）。
- **Win32 失败不得静默吞掉**：`DestroyWindow`/`BeginPaint`/`SetWindowLongPtrW`/`SelectObject` 等返回值要么传播为类型化错误，要么在代码中注释说明为何可忽略；`BeginPaint` 失败时不得调用 `EndPaint`。
