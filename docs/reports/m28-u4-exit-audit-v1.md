# M28 U4 出口审计报告（v1）

> 平台：`SUNPC`（Windows x64），工具链：根 workspace `1.100.0-x86_64-pc-windows-gnu` / runner `1.100.0-x86_64-pc-windows-msvc`，令牌：`prism-v1.1`。
> 结论：**M28 U0–U3 机制与 U4 预算实测完成；交互动效（hover/pressed 120ms 过渡、`SPI_GETCLIENTAREAANIMATION` 降级）与 `Sico_Prism` `gallery` 重冻结视觉帧保持未闭环，M28 overall 维持 `NO-GO`（进行中）。**

## 1. 门状态核对

| 项 | 状态 | 实际证据 |
|---|---|---|
| U0 合同冻结 | 已完成 | ADR-0022、RFC-0064、RFC-0065（含 `not-enabled` declared-but-unproduced 声明） |
| U1/U2 交互与角色/禁用/焦点 | 已完成 | `ui@1.1` 全链路、`wait_event`、popup `select`、Tab/Enter/Space/Escape、显式 `--show-window`、`--dump-frame`；I1–I3/M1/M7 闭合 |
| U3 8 个基础控件（`ui@2.0.0`） | 已完成 | `card`/`divider`/`checkbox`/`toggle`/`slider`/`text_input`/`scroll`/`tabs` 全链路（tree/layout/render/backend/windowed/runner/semantics/IR/codegen/e2e），`Scroll` D2D 裁剪，`Tabs` 激活页绘制，U3 交互事件路由 |
| U4 1,000 帧预算 | 已通过 | `u4_thousand_frames_remain_byte_identical_and_bounded`：`frames=1000 elapsed_ms=1484`（约 1.48 ms/帧），逐字节一致 |
| U4 空闲 `wait_event` 预算 | 已通过 | 真实 `sico-runner` 运行 `gallery.sico`（`wait_event(1000)`）：`cpu_ms=0 wall_ms=3264.9 cpu_pct=0% rss_mb=60.3 handles=370` |
| U4 Prism 消费端兼容 | 转换器完成 / gallery 源码迁移 | 转换器 6 纯离线双进程一致 + 2 交互帧全目视审核、九用例 `clean-room-consumer` 全绿；`gallery.sico` 已迁移 `ui@1.1` 并通过编译与 default-deny（`exit=121`） |
| 动效（120ms/160ms/180ms + reduced-motion） | 未完成 | 后续独立切片 |
| 全量回归与边界 | 部分残余 | `verify.ps1 -Scope ui`（10/10）、`docs`、`sico-ui-renderer-d2d`（59/59）、`sico-runner` `ui::tests`（10/10）全绿；`runner -RunnerPartition fast`（65/65）已通过；`selfhost_compiler`（2 项 M22 既有差异）与 `core` `sico-process-provider`（1 项既有失败）与 M28 无关 |

## 2. 下一步（进入 WP3 / M27）

1. M28 动效与 `gallery` 视觉帧重冻结可在需要时独立收口；
2. 按 [WP3-WP4-next-execution-plan.md](../plans/WP3-WP4-next-execution-plan.md) 进入 **WP3 / M27 H1–H4**（Harness-AI：`fs-dir@1`/`process@1`/`env@1`、标准库包、仓内狗粮替换）。
