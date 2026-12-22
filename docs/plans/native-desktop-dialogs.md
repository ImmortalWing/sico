# 原生桌面弹窗演进方案（`implemented — Phase A & B, committed 9f274f9`）

> 状态：阶段 A 与阶段 B 已实现并完成单元测试、无头集成测试与 PNG 目视审核（已提交 `9f274f9`；不预占 `M`/`STEP` 号）
> 日期：2026-12-22
> 关联代码：[`crates/sico-ui-renderer-d2d/src/dialog/`](../../crates/sico-ui-renderer-d2d/src/dialog/)、[`crates/sico-desktop-host/src/lib.rs`](../../crates/sico-desktop-host/src/lib.rs)、[`crates/sico-desktop-host/src/bin/sico-desktop-launcher.rs`](../../crates/sico-desktop-host/src/bin/sico-desktop-launcher.rs)

## 1. 背景与现状

此前 `sico-desktop-launcher.exe` 已使用 Windows GUI 子系统（`#![cfg_attr(windows, windows_subsystem = "windows")]`）并给子进程加上 `CREATE_NO_WINDOW`（`0x0800_0000`），但错误弹窗与权限确认弹窗仍通过 `powershell.exe` 拉起 WinForms，存在冷启动延迟、视觉割裂和 PowerShell 5.1 外部依赖。

## 2. 已实现方案（保持 `sico-desktop-host` `#![forbid(unsafe_code)]`）

### 阶段 A：原生 Win32 错误弹窗（已完成）
- 在 `crates/sico-ui-renderer-d2d/src/dialog/` 新增 `mod.rs`、`win.rs` 与 `unsupported.rs`，将 `MessageBoxW` 的 `unsafe` 调用严格隔离在 `dialog/win.rs`（复用已固定的 `windows = "0.52"` `Win32_UI_WindowsAndMessaging`）。
- 分配/OS 调用前执行类型化拒绝：空标题、`limit+1`（标题 256 B / 正文 8 KiB）与内部 `\0`；提供 `bound_dialog_message` 按 UTF-8 字符边界安全截断。
- `sico-desktop-host::show_native_error_dialog` 已移除 `ERROR_DIALOG_SCRIPT`，改调 `dialog::show_error_dialog`，保留非 Windows / 失败时的 stderr 回退与无头测试钩子 `SICO_TEST_ERROR_DIALOG_CAPTURE`。

### 阶段 B：Sico Direct2D 原生权限确认弹窗（已完成）
- 在 `crates/sico-ui-renderer-d2d/src/dialog/permission.rs` 实现 `sico.desktop.permission-prompt.v0` 对话框（`640×480`，96-DPI），支持每帧/每窗口显式 `ThemeSpec`（不修改进程全局主题，默认 `Terracotta + Mica`）。
- `build_permission_tree` 为离线帧渲染与真实交互窗口共享单一树定义：展示应用 ID / 版本、完整 64 位十六进制签名指纹与包摘要、`Scroll`（`560×108`，32px 整行步进）能力列表及三按钮（`仅允许一次` / 主按钮 `始终允许` / `拒绝`）。
- `PermissionDialogController` 统一处理点击命中、Tab/Shift+Tab 焦点、Enter/Space 激活、Escape/关闭窗口默认拒绝与方向键滚动；同时在 `Layout::hit` 中补齐 `NodeKind::Scroll` 祖先视口裁剪，防止不可见滚动项吞没下方按钮点击。
- `sico-desktop-host::native_permission_dialog` 已移除 `PERMISSION_DIALOG_SCRIPT`，改调 `dialog::show_permission_dialog`，保留 `SICO_TEST_PERMISSION_CHOICE` 无头测试钩子。

### 验证与视觉审核
- 单元测试（`sico-ui-renderer-d2d`）：`dialog` 拒绝/边界测试、`native_dialogs`（双次离线确定性、焦点/主题差异、超限拒绝、点击/键盘/滚动控制）全通过。
- 集成测试（`sico-desktop-host`）：`launcher_without_arguments_uses_native_error_dialog_seam`、`permission_choice_seam_covers_deny_allow_once_and_allow_persistent` 全通过。
- 固定 DPI PNG 目视审核（`640×480`，`Terracotta + Mica` 默认/聚焦滚动、`Cobalt + Prism`）：无重叠、无裁切、完整 64 位十六进制可读、滚动按整行对齐、焦点环清晰、主次按钮层级明确、无通道颠倒（参考帧 SHA-256：`205aae63...` / `5a8d11a0...` / `71a0cf70...`）。

## 3. 非目标与边界

- 不绕过签名验证或默认拒绝语义；不改变 `sico-host-core::PermissionStore` 授权合同。
- 不在 `sico-desktop-host` 主 crate 内写入任何 `unsafe` 代码。
- `show_native_ui_preview` / `UI_PREVIEW_SCRIPT` 不在本方案范围内，维持现状。
- 不在完成全部验证前移除现有测试回退钩子。
