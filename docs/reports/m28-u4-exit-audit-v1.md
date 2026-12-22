# M28 U4 出口审计报告（v1）

> 平台：`SUNPC`（Windows x64），工具链：根 workspace `1.100.0-x86_64-pc-windows-gnu` / runner `1.100.0-x86_64-pc-windows-msvc`，令牌：`prism-v1.1`。
> 结论：**M28 U0–U4 机制、预算、交互动效、`ui@2.0.0` 消费端视觉证据（`Sico_Prism` `gallery-v2` 6 帧 + `data-viewer` 3 帧，`d1c26df`）与 M24 `not-enabled` producer（RFC-0065 §S5，`set-focus` on disabled control）已全部在新鲜 GNU（`1.100.0-x86_64-pc-windows-gnu`）下通过验证（`frame_corpus` 10/10、`verify.ps1 -Scope ui` 28/28、`ui::tests` 11/11、`ui_idle_wait` 7/7、`ui_motion` 6/6、`sico-process-provider` 5×6=30/30、`sico-desktop-host` 11/11）；待本次提交后的干净 SHA 复核与 E4 独立 CI dispatch，M28 overall 维持 `NO-GO`（就绪待关门）。**

## 1. 门状态核对

| 项 | 状态 | 实际证据 |
|---|---|---|
| U0 合同冻结 | 已完成 | ADR-0022、RFC-0064、RFC-0065（含 `not-enabled` declared-but-unproduced 声明） |
| U1/U2 交互与角色/禁用/焦点 | 已完成 | `ui@1.1` 全链路、`wait_event`、popup `select`、Tab/Enter/Space/Escape、显式 `--show-window`、`--dump-frame`；I1–I3/M1/M7 闭合 |
| U3 8 个基础控件（`ui@2.0.0`） | 已完成 | `card`/`divider`/`checkbox`/`toggle`/`slider`/`text_input`/`scroll`/`tabs` 全链路（tree/layout/render/backend/windowed/runner/semantics/IR/codegen/e2e），`Scroll` D2D 裁剪，`Tabs` 激活页绘制，U3 交互事件路由 |
| U4 1,000 帧预算 | 已通过 | `u4_thousand_frames_remain_byte_identical_and_bounded`：`frames=1000 elapsed_ms=1484`（约 1.48 ms/帧），逐字节一致 |
| U4 空闲 `wait_event` 预算 | 已通过 | 真实 `sico-runner` 运行 `gallery.sico`（`wait_event(1000)`）：`cpu_ms=0 wall_ms=3264.9 cpu_pct=0% rss_mb=60.3 handles=370` |
| U4 Prism 消费端兼容 | 转换器与 Gallery 完成 | 转换器 6 纯离线双进程一致 + 2 交互帧全目视审核、九用例 `clean-room-consumer` 全绿；`gallery.sico` 已迁移 `ui@1.1` / `prism-v1.1` 与 `button_role`，经 `tools/export-gallery.ps1` 完成 4 视图参考帧重冻结与 DPI 96 目视审核 |
| 动效（120ms/160ms/180ms + reduced-motion） | 已落地（工作区未提交） | `sico-ui-renderer-d2d` `motion_and_pointer` 与 `runner/sico-runner/tests/ui_motion.rs` 6/6 通过，覆盖 hover/press/dropdown 过渡、`reduced_motion`/`--disable-motion` 即时吸附、无头静止；settled interactive idle `wait_event` 实测 `cpu_percent=0.000`（`wall_seconds=10.093`） |
| 全量回归与边界 | 本地 GNU 全绿 | 2026-12-22 新鲜 GNU：`verify.ps1 -Scope ui`（28/28）、`ui::tests`（11/11，含 `NotEnabled`）、`ui_idle_wait`（7/7）、`ui_motion`（6/6）、`sico-ui-renderer-d2d`（79/79，3 ignored，`frame_corpus` 10/10）、`sico-process-provider`（5×6=30/30，flake 已修）、`sico-desktop-host`（11/11）；M22 `selfhost_compiler` 差异归 M22 轨道 |

## 2. 下一步（进入 WP3 / M27）

1. 上述残余（`ui@2.0.0` 消费端视觉证据、`not-enabled` producer、`frame_corpus` 重冻结、`sico-process-provider` flake）已于 2026-12-22 全部关闭，详见 [`m24-exit-audit-2026-12-22-v5-gnu-refresh.md`](./m24-exit-audit-2026-12-22-v5-gnu-refresh.md)；
2. 唯一待外部完成项：推送精确 SHA 后的 **E4 独立 CI dispatch**。
