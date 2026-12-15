# Sico project status

> - **治理边界**（owner 2026-11-19）：里程碑（M/STEP 共享序列）只记录语言核心；外部应用项目（GUI 格式转换器、PDF 工具等）归外部仓库（如 `../Sico Prism`）或独立 `PRJ-xxxx`，不占 M/STEP。M25 发布门只依赖语言核心（M23 + M24 原生 UI 机制）。
> - **历史归档**：完整历史状态日志、决策台账、早期原型与 `docs/steps/` 已归档于 Git 分支 `dev0.0.2`。本文件只维护**当前主干状态**；架构主线与踩坑经验见 [`docs/ARCHITECTURE-AND-PITFALLS.md`](./ARCHITECTURE-AND-PITFALLS.md)。

## 当前总览（2026-12-14）

| 里程碑 / 轨道 | 状态 | 摘要与真实残余 |
|---|---|---|
| **M0–M16、M21、M23** | **GO** | 语言基线、Script/并发/HTTP 宿主、DX/stdlib、语言 v1 第三批（STEP-0500）均已达成。 |
| **M17–M20** | **外部化 / NO-GO** | M17/M18 剩余项挂在外部应用轨；macOS/Android 平台广度不在本阶段发布范围（owner 2026-11-29 裁决）。 |
| **M22（编译器自举）** | **NO-GO（已止损，Route-B）** | 依 owner 裁决 O1–O6（STEP-0706）转 stop-loss + Route-B，不再阻塞 v1.0 发布；`selfhost/` 账本当前为 546 站 / 136 组，`selfhost_local_bounds` 已修至 busiest=248（STEP-0711），`codegen.sico` 整文件仍停在类型化拒绝前沿（STEP-0712）。 |
| **M24（原生 UI 机制）** | **进行中（门 5 NO-GO）** | 渲染器令牌集已切换为 `prism-v1`（STEP-0716 / ADR-0020）；`image_preview` 已实现等比缩放与 6px 圆角裁剪（STEP-0717）；`script.ui` → `sico-runner --grant-ui` 双击链路已接线（STEP-0713）；GUI 转换器已迁至同级仓库 `../Sico Prism/apps/converter/`（STEP-0718）。**残余**：组件主/次按钮显式角色、键盘焦点/禁用状态、下拉框文本渲染与 `select` 事件、真双击桌面证据（四项已按 2026-12-14 重定交棒 **M28 U1/U2**）；证据主机由 CI `windows-2025` 迁回本机待 owner 追认（归 **M24/owner**，M28 不吸收）。**2026-12-15 方向闭合**：门 5 四项 UI 残余已交棒 M28 U1/U2，证据主机追认仍属 M24/owner，M24 仍 NO-GO。 |
| **M25（v1.0 发布门）** | **NO-GO** | 可复现双次 clean 构建已绿（`SOURCE_DATE_EPOCH=1700000000`，STEP-0707）；`SEMANTICS.md` 52 条确认规则冻结（21 条草案延 v1.1）；版本单一真源守卫已落地（STEP-0683）。**残余**：M24 机制面（G1–G6）证据、干净主机沙箱验证、本机 `ring` 构建缺 `gcc.exe`（外部环境依赖）、Authenticode 签名（显式延期）。 |
| **M27（Harness-AI 脚本与编排轨）** | **planned（并行/不阻塞 v1.0）** | 2026-12-14 登记，目标成为 AI Harness 第一语言选择（替代 `.ps1`/`.py`/`.mjs` 胶水脚本）：`fs-dir@1`、`process@1`（无 shell 白名单子进程）、`env@1`、Harness 标准库、`tools/` 狗粮替换与 AI 对比评测；计划见 [`M27-harness-ai-script-orchestration.md`](./plans/M27-harness-ai-script-orchestration.md)，未预占 STEP 编号。 |
| **M28（原生 UI 交互、动效与控件扩展）** | **planned（并行/不阻塞 v1.0）** | 2026-12-14 登记，在 `sico` 独立基座内补齐非忙等事件循环、交互窗口可见性（含 `.sapp` 双击弹出）、可开关呈现层动效（120ms–180ms 缓出）、hover/pressed/焦点/禁用态、显式按钮角色、下拉框弹出 `select` 与高频基础控件原语（`text_input`/`checkbox`/`toggle`/`slider`/`card`/`scroll`/`tabs`）；计划见 [`M28-native-ui-interaction-motion-controls.md`](./plans/M28-native-ui-interaction-motion-controls.md)，未预占 STEP 编号。 |
| **Sico Prism（M26 / 外部应用）** | **进行中** | 独立仓库 `../Sico Prism` 持有设计真源（`DESIGN.md`）、转换器参考应用（`apps/converter/`）与控件集合演示（`apps/gallery/`）。**残余**：转换器布局与 RFC-0057 重编码升级、八类参考 PNG 产出与目视审核、JPEG 核心包重钉（外部发布门 E2）。 |

## 统一验证入口

```powershell
.\tools\verify.ps1 -Scope docs     # 规划合同 + 版本单一真源 + git diff --check
.\tools\verify.ps1 -Scope ui       # M24 基座 runner UI e2e（5 套核心测试，不依赖外部仓库）
.\tools\verify.ps1 -Scope runner   # 独立 runner/sico-runner 全量测试
.\tools\verify.ps1 -Scope core     # 根 workspace fmt + clippy + test + 模块边界
.\tools\verify.ps1 -Scope match    # M22 账本离线新鲜度校验
```
