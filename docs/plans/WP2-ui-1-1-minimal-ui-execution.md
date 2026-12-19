# WP2：`ui@1.1` 最小可用 UI

> 状态：核心实现与聚焦回归已完成；最终全量验证和 Prism 离线证据继续收口。合同为 RFC-0064、RFC-0065 §S1–S3、ADR-0020/0022。

## 已交付

- `wit/script-ui-v1.1/ui.wit`：追加 `button-role`、`set-enabled`、`set-focus`、`wait-event` 和 `focus` 事件。
- 源码 → IR → Component → runner 全链路；使用新 intrinsic 的模块导入 1.1，旧模块继续导入 1.0。
- runner 分离旧六错误/三事件 ABI 与 v1.1 类型，两个版本共享后端且 default-deny。
- `ButtonRole`/`enabled` 树状态；primary/secondary/disabled 固定令牌渲染；禁用点击无事件。
- `PresentationOverlay` 承载 focus/popup；popup 交付 `select(handle,index)`，Tab/Shift+Tab、Enter/Space、Escape 有对应路由。
- 默认 headless；`--show-window` 和 desktop-host UI 打开路径显式显示窗口。
- 令牌升级为 `prism-v1.1`，`BORDER_STRONG=#858B91`；controls/row 帧经双进程输出与 PNG 目视检查后重冻结。

## 不变量

- `wit/script-ui-v1/ui.wit` 不变，旧组件 ABI 不变。
- 离线帧不读时钟，也不绘制 focus/popup；交互与离线证据分开。
- 非法句柄、错误类型、禁用激活和 limit+1 均在副作用前拒绝。
- Win32/D2D `unsafe` 与 `!Send/!Sync` 边界不变；核心仓库不反向依赖 Prism。

## 关键文件

`runner/sico-runner/src/ui.rs`、`crates/sico-ui-renderer-d2d/src/{tree,presentation,windowed}.rs`、`render/win.rs`、`shell/win.rs`、`tests/end-to-end/script-ui-1-1.sico`。

## 验证与残余

```powershell
.\tools\verify.ps1 -Scope ui
cargo test --offline -p sico-ui-renderer-d2d
```

已通过上述两套测试及真实后端 dropdown/focus 路由测试。U3 控件、动效、U4 预算和 M28 overall 出口不在本切片；Prism 应用与八帧见 `WP2-prism-consumer-execution.md`。
