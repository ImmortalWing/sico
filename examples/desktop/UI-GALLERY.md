# UI Gallery — M24 原生 GUI 能力陈列馆（`sico.ui.*`）

一个用 **Sico 源码**编写的桌面 GUI demo，目标是把 M24 原生 UI 库（宿主面 `sico:script/ui@1.0.0`）的**全部节点与事件面**在一处演示完整。对应实现：[`examples/desktop/ui-gallery.sico`](./ui-gallery.sico)。

## 覆盖的 M24 GUI 能力

`ui-gallery.sico` 触达 WIT 契约 [`wit/script-ui-v1/ui.wit`](../../../wit/script-ui-v1/ui.wit) 的**全部 13 个函数**：

| 类别 | 函数 | demo 用法 |
|---|---|---|
| 建树 | `window` | 720×520 主窗口 "Sico UI Gallery (M24)" |
| | `column` / `row` | 垂直主列 + 底部横向按钮行（嵌套布局） |
| | `text` | 状态行 + 计数行两个文本节点 |
| | `button` | Increment / Redraw / Reset 三个按钮 |
| | `dropdown` | Crimson/Teal/Amber 三色调色板 |
| | `image_preview` | 4×4 预览面 |
| | `progress` | 进度条（done=clicks, of=10） |
| 状态 | `set_text` | 刷新计数/状态文本 |
| | `set_progress` | 随点击数推进进度条 |
| | `draw_image` | 每次重绘上送 4×4×4=64 字节真实 BGRA8 缓冲 |
| 帧与事件 | `run` | 每次派发后呈现一帧（ADR-0018 §3：帧是 UI 状态的纯函数） |
| | `poll_event` | 泵一次 OS 事件队列，得 `Option[ui_event]` |

事件侧覆盖 pinned `ui_event` 三分支的**完整 typed match**：`click(id)`（区分三个按钮）、`select(handle, index)`（调色板换色）、`closed`（退出循环）。

交互闭环：点 Increment 计数+1、Reset 清零、Redraw 重画预览、下拉换色会重绘预览缓冲并更新状态行——每次派发都重呈现一帧，直到窗口关闭。

## 构建 / 打包

```powershell
# 源码 → Component（导入完整 ui@1 面）
sico build --profile script-v0 --output ui-gallery.component.wasm examples/desktop/ui-gallery.sico

# Component → .sapp（Script 包）
sico-app pack --script --app-id dev.sico.ui-gallery --app-version 0.1.0 `
  -o ui-gallery.sapp ui-gallery.component.wasm
```

已验证：`sico build`（release `sico.exe`，script-v0 profile）**exit 0**，产出 16,629 B Component，导入完整 `sico:script/ui@1.0.0` 面。

## 运行方式与边界

- **命令行 runner 真实窗口已接通**（STEP-0682 / STEP-0713）：
  ```powershell
  sico-runner --json --grant-ui --fuel 8000000000 ui-gallery.component.wasm
  ```
- **双击 `.sapp` 路径**：`sico-desktop-host` 已接通 `script.ui` → `sico-runner --grant-ui`（STEP-0713），但端到端真双击桌面证据仍待补齐（M24 门 5 仍 NO-GO）。
- 同源副本已收拢至同级仓库 [`../Sico_Prism/apps/gallery/`](../../../Sico_Prism/apps/gallery/)，由 Prism 侧负责真实窗口抓帧与视觉参考证据。

## 设计约束备注（v0 语言 profile）

demo 在 v0 script profile 约束下编写，这些限制塑造了实现形状（均非 bug）：

- **用户 record 不能跨函数边界作参数**（标量 ABI）⇒ 全部可变状态（`clicks`/`swatch`）与 8 个句柄都留在 `main` 局部，辅助函数只收发 `U64`/`Text`。
- **无** `sico.u8.from_u64` / `sico.bytes.from_list` / `sico.text.repeat` / `sico.text.char` / `sico.u64.checked_rem` ⇒ 无法手搓任意像素缓冲，`draw_image` 用 `sico.bytes.concat` 在有界循环里拼出尺寸精确匹配的 64 字节填充（BGRA 通道为 ASCII 占位，同 e2e `script-ui-window.sico` 的 `"rgba"` 做法）。
- **无** Bool 取反 / 整数取模的 lowering ⇒ 预览为纯色填充而非棋盘。

## 关联

- WIT 契约：[`wit/script-ui-v1/ui.wit`](../../../wit/script-ui-v1/ui.wit)
- 事件 pin：RFC-0056 D5（`ui_event` 三分支 typed match，E2028 校验）
- 权威同 API 参考：[`Sico_Prism apps/converter/converter.sico`](../../../Sico_Prism/apps/converter/converter.sico)、[`tests/end-to-end/script-ui-window.sico`](../../tests/end-to-end/script-ui-window.sico)
- 执行证据同构：[`runner/sico-runner/tests/ui_source.rs`](../../../runner/sico-runner/tests/ui_source.rs)
