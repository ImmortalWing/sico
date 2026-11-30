---
name: sico-m24-win32-ui
description: Sico M24 原生 UI 库（sico-ui-renderer-d2d、Win32 窗口壳、runner ui@1 接线与 GUI 试点）的平台安全约束、渲染规范与验证流程。凡改动 Direct2D/Win32 UI 代码或测试时先读本技能。
---

# Sico M24 原生 UI 与 Win32 渲染约束

## 真源入口

- 计划与当前门状态：`docs/plans/M24-vision-closure-gui-application-pilot.md`
- 关键实现记录：`docs/steps/STEP-0338-m24-native-ui-fluent-d2d-renderer.md`、`STEP-0577-m24-window-shell-event-pump.md`、`STEP-0581-m24-runner-ui-d2d-backend-wiring.md`
- 核心源码：`crates/sico-ui-renderer-d2d/src/shell/win.rs`、`events.rs`、`runner/sico-runner/src/ui.rs`

## Win32 / Direct2D 必守规则

1. **显式 `!Send` / `!Sync`**：持有平台句柄或线程亲和资源的类型必须用 `PhantomData<*mut ()>` / `PhantomPinned` 显式标记 `!Send`/`!Sync`，并附编译期负约束断言；不得依赖偶然字段维持线程亲和性（`windows` 0.52 的 `HWND`/`HDC`/`HBITMAP` 为 `pub struct(pub isize)`，本身 `Send + Sync`）。
2. **严禁静默吞错**：`DestroyWindow`、`BeginPaint`、`SetWindowLongPtrW`、`SelectObject` 等 Win32 API 的失败返回值必须传播为类型化错误，或在代码中注释说明为何可忽略；`BeginPaint` 失败时不得调用 `EndPaint`；销毁失败时不得释放仍被 `GWLP_USERDATA` 引用的状态内存。
3. **渲染与像素格式**：完整 `windows` crate 钉 0.52（走预编译 import lib）；DIB 须用 `BITMAPV5HEADER` + `BI_BITFIELDS` + BGRA mask；像素格式须为 `B8G8R8A8_UNORM` + `PREMULTIPLIED`。
4. **类型化拒绝优先**：`ui@1` 后端不得对非法句柄/参数静默返回 `Ok`（例如控件类型不匹配或尺寸越界须返回 `wrong-parent-kind` / `limit`）；真窗口测试与 `ScriptedUi` 夹具的契约必须一致。

## 验证与视觉检查

- 运行 UI 端到端测试：`.\tools\verify.ps1 -Scope ui`（覆盖 `ui_guest_visible`、`ui_frame_determinism`、`ui_click_routing`、`ui_authority`、`ui_source`、`g6_converter_pilot`）。
- 涉及 UI 布局、控件渲染、字体截断/换行/对齐改动时，导出实际渲染 PNG 帧并用 `read_file` 直接目视检查后再汇报完成。
- 证据标签严格区分：`internal-fixture`（手编 Component）与 `clean-room-consumer`（真实源码编译 + 真窗口）不得混用。
