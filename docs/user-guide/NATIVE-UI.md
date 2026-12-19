> [English](./NATIVE-UI.en.md) · [中文](./NATIVE-UI.md)

# 原生 UI 当前能力

平台：Windows x64。默认 headless；这是一份能力说明，不等于 M24/M28 overall GO 或生产声明。

## 可用能力

| 表面 | 能力 |
|---|---|
| `ui@1.0` | 窗口、行列/文本、按钮、下拉、图片预览、进度、set-text/set-progress/draw-image、poll-event、run；旧 ABI 保持兼容 |
| `ui@1.1` | 追加上述表面的 `button-role`、`set-enabled`、`set-focus`、`wait-event` 和 `focus` 事件 |
| 交互 | popup `select(handle,index)`、Tab/Shift+Tab、Enter/Space、Escape dismiss、2px 焦点环 |
| 可见性 | 默认隐藏；`sico-runner --grant-ui --show-window` 或 desktop-host UI 打开路径显示 |

使用新 intrinsic 的 Sico 模块导入 `ui@1.1`，并声明 `ui_role`（primary/secondary）及四事件 `ui_event`；旧模块继续导入 1.0。详见 `wit/script-ui-v1.1/ui.wit` 和 `tests/end-to-end/script-ui-1-1.sico`。

## 边界

- UI 默认拒绝；无授权返回 `authority-denied`，无后端不广告接口。
- 树保存 role/enabled；focus/popup 只在宿主呈现层。离线帧不读时钟，也不绘制焦点环或弹层。
- 禁用控件不产激活事件并在 Tab 中跳过；非法句柄、错误类型和 limit+1 类型化拒绝。
- 当前 `ui-error` 仍无独立 render-failed 可达面；帧读回和点击注入是宿主审计能力，不是 guest API。
- U3 控件、动效和跨平台原生 UI 不在当前交付内。

## 复核

```powershell
.\tools\verify.ps1 -Scope ui
cargo test --offline -p sico-ui-renderer-d2d
```

关键测试：`ui_source`、`ui_click_routing`、`ui_idle_wait`、`frame_corpus`、`layout_corpus`，以及 `real_backend_routes_dropdown_and_keyboard_focus`。Prism 转换器另有独立九用例验收。
