# Sico project status

> - **治理边界**（owner 2026-11-19）：里程碑（M/STEP 共享序列）只记录语言核心；外部应用项目（GUI 格式转换器、PDF 工具等）归外部仓库（如 `../Sico Prism`）或独立 `PRJ-xxxx`，不占 M/STEP。M25 发布门只依赖语言核心（M23 + M24 原生 UI 机制）。
> - **历史归档**：完整历史状态日志、决策台账、早期原型与 `docs/steps/` 已归档于 Git 分支 `archive-v0.0.2-history`。本文件只维护**当前主干状态**；架构主线与踩坑经验见 [`docs/ARCHITECTURE-AND-PITFALLS.md`](./ARCHITECTURE-AND-PITFALLS.md)。

## 当前总览

| 里程碑 / 轨道 | 状态 | 摘要与真实残余 |
|---|---|---|
| **M0–M16、M21、M23** | **GO** | 语言基线、Script/并发/HTTP 宿主、DX/stdlib、语言 v1 第三批（STEP-0500）均已达成。 |
| **M17–M20** | **外部化 / NO-GO** | M17/M18 剩余项挂在外部应用轨；macOS/Android 平台广度不在本阶段发布范围（owner 2026-11-29 裁决）。 |
| **M22（编译器自举）** | **NO-GO（进行中；永久 stop-loss 已由 owner 2026-12-15 取消）** | 依 owner 裁决 O1–O6（STEP-0706）转 stop-loss + Route-B，不再阻塞 v1.0 发布；`selfhost/` 账本当前为 546 站 / 136 组（`epoch=sico-m22-match-harness-v1`），前沿为 **STEP-0735**（2026-12-16，W5 前沿复探，复探基础 `f6475f8`）：C1 已由 **STEP-0724** 闭合——限定兄弟调用 `callee.fn(...)` 在成员已声明 + `use` 行在场时**降级**（未解析者仍 `ERR:E-SH-IR-CALL-TARGET`），但**模块集驱动（Phase 2）未做**，两模块输入仍 `ERR:E-SH-IR-MODULE`，故四个 C1 pin（`compiler.sico:859`/`checker.sico:29`/`compiler_parser.sico:6`/`parser_driver.sico:34`）未转绿；前沿探针 **71 例**较 STEP-0536 记录表 **6 例前移**（全部为前端拓宽：`named-record-return-type-statements` / `record-construct-unsupported-value` / T2-g3 操作数 `text-length` 三例 / `match-bytes-slice`，由 STEP-0537~0723 的 W5 前端片推进，非 STEP-0724/0719 所致），记录表已对账；九源整文件 pin **3 byte-exact（`compiler_lexer`/`formatter`/`parser`）/ 6 拒绝**，前沿阻塞器仍为 `codegen.sico` 的 `ERR:E-SH-IR-CALL-ARGUMENT`（`cg_stream_alias_section_hex:279`，M14 W5-18b 在飞）；前步 STEP-0719（`codegen.sico` 整文件 `ERR:E-SH-IR-EXPRESSION` 定位至 `cg_b_string`）、STEP-0720（MSVC 复检 W5-18a）仍为前步；**工具链修正（2026-12-15）**：本机 MSVC 可用（VS 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`），GNU `1.100.0-x86_64-pc-windows-gnu` 不可构建 runner 套件，STEP-0719「无 C 编译器 / BLOCKED-EXTERNAL」声明已作废；主线在永久 stop-loss 下**恢复主动推进**（(2) 紧凑 IR 传输 → (3) W5 最小自编译 → (4) R5 自举闭环 → (5) R6 出口审计），**门值未变**（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO），overall 仍 NO-GO。 |
| **M24（原生 UI 机制）** | **进行中（门 5 NO-GO）** | 渲染器令牌集已切换为 `prism-v1`（STEP-0716 / ADR-0020）；`image_preview` 已实现等比缩放与 6px 圆角裁剪（STEP-0717）；`script.ui` → `sico-runner --grant-ui` 双击链路已接线（STEP-0713）；GUI 转换器已迁至同级仓库 `../Sico Prism/apps/converter/`（STEP-0718）。**残余**：组件主/次按钮显式角色、键盘焦点/禁用状态、下拉框文本渲染与 `select` 事件、真双击桌面证据（四项已按 2026-12-14 重定交棒 **M28 U1/U2**）；证据主机由 CI `windows-2025` 迁回本机待 owner 追认（归 **M24/owner**，M28 不吸收）。**2026-12-15 方向闭合**：门 5 四项 UI 残余已交棒 M28 U1/U2，证据主机追认仍属 M24/owner，M24 仍 NO-GO。 |
| **M25（v1.0 发布门）** | **NO-GO** | 可复现双次 clean 构建已绿（`SOURCE_DATE_EPOCH=1700000000`，STEP-0707）；`SEMANTICS.md` 52 条确认规则冻结（21 条草案延 v1.1）；版本单一真源守卫已落地（STEP-0683）。**残余**：M24 机制面（G1–G6）证据、干净主机沙箱验证、本机 GNU 工具链下 `ring` 因 `gcc.exe` 不在 PATH 失败（可用 MSVC 工具链，非外部硬阻塞）、Authenticode 签名（显式延期）。 |
| **M27（Harness-AI 脚本与编排轨）** | **进行中（实现已合；env 时钟对 STEP-0741 已从编译源可达）** | 2026-12-14 登记，目标成为 AI Harness 第一语言选择（替代 `.ps1`/`.py`/`.mjs` 胶水脚本）：`fs-dir@1`、`process@1`（无 shell 白名单子进程）、`env@1`、Harness 标准库、`tools/` 狗粮替换与 AI 对比评测；计划见 [`M27-harness-ai-script-orchestration.md`](./plans/M27-harness-ai-script-orchestration.md)。**2026-12-15 合同追认**：合同集 ADR-0021 + RFC-0060/0061/0062/0063 经 owner 追认（「两套都接受」），转 `accepted` 实现合同（对应 M27 Phase H0 入口门 5 条件）。**已合**：`env@1`（STEP-0729，allowlisted 环境 provider）、`process@1`（STEP-0730，allowlisted 无 shell 子进程）、`fs-dir@1`（STEP-0727，scoped 目录 provider）、五个 `sico:script@1.2.0` 能力臂（STEP-0731）与 build 清单校验（STEP-0733）、env 时钟对 `now_monotonic_ms`/`elapsed_ms`（STEP-0741，从编译源打通的唯一 env 面）与 env 时钟端到端（STEP-0742，S6 时钟对 swap 守卫）。**残余（勿误读为 done）**：env `get`/`list_keys`/`platform` 与 process@1.2.0 / fs-dir@1.2.0 **尚不可从编译源触达**（env 时钟对已由 STEP-0741 打通为 intrinsic 臂）——env `get`/`list_keys`/`platform` 与 process/fs-dir 接口前端仍无对应 intrinsic 名、instance type、扫描臂与 import/lowering 接线，host 侧与能力臂对未接线面为「死面」（无源能产出对应 import）；审计与 env 分片路线（S0–S7，STEP-0739 已记录 env 源绑定裁定）见 [`docs/reports/m27-host-reachability-audit.md`](./reports/m27-host-reachability-audit.md)。 |
| **M28（原生 UI 交互、动效与控件扩展）** | **进行中（并行/不阻塞 v1.0）** | 2026-12-14 登记，在 `sico` 独立基座内补齐非忙等事件循环、交互窗口可见性（含 `.sapp` 双击弹出）、可开关呈现层动效（120ms–180ms 缓出）、hover/pressed/焦点/禁用态、显式按钮角色、下拉框弹出 `select` 与高频基础控件原语（`text_input`/`checkbox`/`toggle`/`slider`/`card`/`scroll`/`tabs`）；计划见 [`M28-native-ui-interaction-motion-controls.md`](./plans/M28-native-ui-interaction-motion-controls.md)。**已落地**：STEP-0730（U1a 非忙等交互事件循环）、STEP-0732（U1b console-control 夹具解析真实 CPython）、STEP-0737（`sico:script/process@1.2.0` 真实 WIT Lift/Lower ABI 证明）、STEP-0738（门 3 Unix 隔离残余复证）、STEP-0740（门 3 Linux 零孤儿断言非常量化）、STEP-0739（cfg(unix) 编译断裂修复 + Linux 构建门禁）。**残余**：U1–U4 其余实现与出口审计未做，未翻任何门。**2026-12-15 合同追认**：M28 合同集 ADR-0022 + RFC-0064/0065 经 owner 追认（「两套都接受」），转 `accepted` 实现合同（对应 M28 Phase U0 入口门 3 条件，门表行未动）。 |
| **Sico Prism（M26 / 外部应用）** | **进行中** | 独立仓库 `../Sico Prism` 持有设计真源（`DESIGN.md`）、转换器参考应用（`apps/converter/`）与控件集合演示（`apps/gallery/`）。**残余**：转换器布局与 RFC-0057 重编码升级、八类参考 PNG 产出与目视审核、JPEG 核心包重钉（外部发布门 E2）。 |

## 统一验证入口

```powershell
.\tools\verify.ps1 -Scope docs     # 规划合同 + 版本单一真源 + git diff --check
.\tools\verify.ps1 -Scope ui       # M24 基座 runner UI e2e（5 套核心测试，不依赖外部仓库）
.\tools\verify.ps1 -Scope runner   # 独立 runner/sico-runner 全量测试
.\tools\verify.ps1 -Scope core     # 根 workspace fmt + clippy + test + 模块边界
.\tools\verify.ps1 -Scope match    # M22 账本离线新鲜度校验
```
