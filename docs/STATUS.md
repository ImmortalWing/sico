# Sico project status

> - governance (owner 2026-11-19): 里程碑只记录语言核心；应用/外部项目（GUI 格式转换器、M26 PDF、Three.js 类似、vision 包）用独立编号 `sico案例程序/<name>/` + `PRJ-xxxx`（仓库外），不占 M/STEP。取代 DIRECTION.md §2 2026-09-22/24 应用层部分；M25 发布门只依赖语言核心。
> - **历史台账**：原内联历史记录已迁入 [`docs/ledger/`](./ledger/)，含 [`status-log.md`](./ledger/status-log.md)（291 条更新日志 + 9 条现行步骤快照 + 1 条阶段状态，2026-11-21 迁入；2026-11-28 追加原 STATUS.md 顶部 M22 步骤块与 §0–§8 历史内容）与 [`status-decisions.md`](./ledger/status-decisions.md)（已作废步骤 + 决策历史），**逐字保留**；项目当前状态见下方 current-step 块与 [`docs/ROADMAP.md`](./ROADMAP.md)。
> - phase: M22 compiler self-host in progress / NO-GO；M0–M21 完成（M12 full GO、M13 收口、M14–M16 GO、M17 NO-GO、M18 GO 4/5、M19 部分、M20 NO-GO、M21 GO）；M25 release 门 = M23 语言批 + M24 原生 UI 库机制；GUI 格式转换器与 M26 PDF 为外部 `PRJ-xxxx`（非发布门）。

> - current step (M25 轨): **STEP-0668**（M25 kickoff 盘点片：§13 降 bullet 级 + v1.0 bundle 清单 + X6 可执行性实测）= 按 [`M25 计划 §7`](./plans/M25-release-v1-completion.md) kickoff 要求完成三件：① §13 从 STEP-0170 的 **8 行领域级表**降到 **29 条 bullet 级**逐项映射 = **GO 12 / 部分 13 / NO-GO 0 / 外部门控 4**；② 冻结 **v1.0 bundle 组成清单**（自 `tools/install-windows.ps1` 硬校验实测，非声明：`bin/sico.exe`、`bin/sico-app.exe`、`bin/sico-dev.ps1`、`runtime/wasmtime.exe`、`LICENSE`，`sico-desktop-host.exe` 可选）；③ **修正一处启动前误判**：`tests/language-matrix/application-profile-v0.json` 实测 34 executable + 32 refused 行且**已含 `enum-payload-match-option-v0`** ⇒ batch 4（RFC-0056）矩阵行早已落地，**X2 语言 v1 冻结缺口收窄为三件**（`SEMANTICS.md` 草案→冻结、batch 1–4 迁移说明无制品、RFC-0003 仍 `proposed`）。**关键判读**：`NO-GO = 0` 不等于可发布——13 条「部分」中语言与规范 4 条 + 审计 4 条共 8 条的收口门同为 **M25 §3.2 语言 v1 冻结**，这是 v1.0 release GO 的真实关键路径。**另实测两项 X6 环境阻塞**（全新主机按 AGENTS.md §8 标准命令集跑不起来）：① 仓库钉的 `1.100.0-x86_64-pc-windows-gnu` 工具链 `bin/` **缺 `rustc.exe`**；② 仓库任何位置均未记录 `RUSTFLAGS='--cfg sha2_backend="soft"'` 硬依赖（实测该 cfg 使 `sico-ecosystem` 33.38 s 构建成功 EXIT=0）。**纯测量 + 文档片，零生产代码改动，未翻任何门；M25 仍 `planned`，M22 overall 仍 NO-GO。** 2026-11-29。
> - prior step (M22 轨): **STEP-0667**（M22 W4 拒绝对账收口 + 语料基线对齐 193）= 按 2026-11-28 owner 裁决 ③ 收口 W4 对账轴：`corpus-parity-map-v1.json` **33→46 条（+13，纯插入）**，清零全部 `structural`；`tools/reconcile-m22-w4-refusals.py` 冻结基线 **178→193**（`FROZEN_SCRIPT_ABI` 28→31、`FROZEN_MISC` 34→46、`FROZEN_LEXICAL` 116 不变）。重跑双语料：check **162/162 exact / 0 structural / 0 zero**，build **193 条 = 162 exact / 31 not-guest-reachable / 0 structural / 0 zero** 且 `composition_matches_frozen=True`；两份报告均通过工具自带 `--validate-report`（exit 0）。**收口来自映射合同而非编译器改动**：`compiler.sico` 与 compiler Component SHA 与 STEP-0665 逐位相同。**未翻任何门，M22 overall 仍 NO-GO（门 2 PARTIAL、门 3/6/7 NO-GO）**；W4 对账轴收口不等于门 2 翻 GO。2026-11-28。
> - prior step: **STEP-0666**（M22 W3-b guest 有界 `List` for-loop 降低）= guest 顶层单次 `List[I64]` / `List[Text]` for-loop 降低；7 个正反回归通过，两个真实 fixture canonical IR 全等、words Component 全等且 validator 接受；越界形状继续 typed 拒绝。**未翻任何门，M22 overall 仍 NO-GO**。2026-11-28。
> - prior record: **STEP-0665**（M22 W3-b 组件面当前源快照复测 + W4 拒绝映射注册）= 42 条 accepted = **17 component-equal-frozen-drift**（guest↔Rust 字节一致 + 双侧 validator accepted）+ 25 guest-domain typed 拒，冻结报告 13/29 未改写；W4 新固定五源码快照 **160 exact / 2 structural / 0 zero**，STEP-0664 剩余 7 条 structural 全部归因为双侧拒绝对并注册映射。**未翻任何门，M22 overall 仍 NO-GO**。2026-11-28。
> - prior step: **STEP-0662**（M22 W3-b 解析器收敛与 W4 固定快照对账）= 修复 checked 算术左侧嵌套调用、嵌套 `if` 尾部闭合与窄路由 decline；三项定向差分通过。W3-b 全量重测：Rust validator **42/42**，guest **15/42** 可发射且两侧 validator accepted，已执行 **45/45** 个相同有界输入语义 case 一致；**27 条 guest typed 拒**、42 条 frozen drift，严格仍 **0/42**。W4 check-refused **162/162** 固定快照对账：**95 exact / 63 structural / 4 zero-lowered**；独立报告校验通过。**未翻任何门，M22 overall 仍 NO-GO（门 2 PARTIAL、门 3/6/7 NO-GO）**。2026-11-28。
> - prior step: **STEP-0661**（M22 W3-b 独立验收轴：**组件字节 / 两侧 validator / v0 frozen drift / 真实 typed outcome 分离测量**）= 新增 ignored 全量探针、`sico.m22.w3b-semantic-parity.v1` 报告与版本化验证器；42 条 accepted 的 Rust 组件 **42/42 validator accepted**，guest **13/42** 可发射且两侧 validator accepted，已执行 **39/39** 个相同有界输入语义 case 一致；**29 条 guest typed 拒**、42 条 frozen drift 均显式保留。v0/v1 manifest、旧冻结报告与严格判据未改，严格仍 **0/42**。**未翻任何门，M22 overall 仍 NO-GO（门 2 PARTIAL、门 3/6/7 NO-GO）**。2026-11-28。
> - prior record: **STEP-0660**（M22 W3-b 前置修复与版本化基线：**E2029 顺序同名 `for` 重绑定误报修复 + v1 Script build corpus**）= `active_for_bindings` 按名字维护遮蔽栈；语义套件 **16/16**；全量 235 条重放 **verdict 235/235 一致、accepted 42/42**；新增版本化 `script-build-corpus-v1.json`（**235 条 / 42 accepted / 193 refused**），42 组件双构建字节一致、共 **186,277 B**、wasmparser 0.253.0 接受；**v0 未修改**；严格冻结口径仍 **0/42**。**未翻任何门，M22 overall 仍 NO-GO（门 2 PARTIAL、门 3/6/7 NO-GO）**。2026-11-27。

## 0. Milestone verdicts（2026-11-28 判读）

| 里程碑 | 裁决 | 门状态 / 关键依据 | 最新切片 | 下一步 / 核心阻塞 |
|---|---|---|---|---|
| M0–M13 | 完成 | M12 完整 GO（STEP-0127，10/10）；M13 收口（STEP-0128 live-model 0.9095） | STEP-0128 | — |
| M14 | GO | STEP-0141 出口审计；gate 7 blocked-external-evidence | STEP-0141 | — |
| M15 | GO | 7/7（STEP-0158/0162） | STEP-0158 | — |
| M16 | GO | 7/7（STEP-0159）；Windows 真实路径 GDI PrintWindow + SendInput 闭环 | STEP-0159 | — |
| M17 | NO-GO | 门 1 GO（STEP-0166）；门 2/4 待 M24 | STEP-0166 | 待 M24 |
| M18 | GO 4/5 | 组合项 4 = GUI 格式转换器（外部 `PRJ-0001`，`案例项目/gui-converter/`），待 M24 | STEP-0165 | 待 M24 |
| M19 | GO（部分） | 部分门 | — | — |
| M20 | NO-GO（部分） | 部分门 | — | — |
| M21 | GO | — | — | — |
| M22 | NO-GO | 门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO；门 4 不沿用 GO | STEP-0667 | 紧凑二进制 IR 传输 / W5 最小自编译子集 / ADR-0015 自举固定点 |
| M23 | 项 3 deferred-external | 项 1/2 落地（RFC-0048/0049）；项 4 closed | STEP-0328/0329 | 项 3 owner 凭据语料复测未关闭 |
| M24 | NO-GO | 渲染器核心 only（STEP-0338 Fluent-subset Direct2D）；#3 JPEG 与门 1 加速器为外部门 | STEP-0338 | OS 窗口壳/事件泵/runner 接线未做 ⇒ 无 guest 可见 UI；GUI 转换器 = 外部 `PRJ-0001` |
| M25 | 计划 | release v1.0 完成审计；门 = M23 语言批 + M24 原生 UI 库机制 | — | 待 M23/M24 |
| M26 | 计划 | PDF 文档处理，排在 M25 后 | — | 仅计划与 owner 指令，无实现 STEP |

## 1. M22 current detail

**M22 overall 仍 NO-GO。** 门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO；门 4 在 `B(S)` 实测前不沿用 GO。已闭合：R0（STEP-0535 整改收口 + `tools/validate-m22-s5.ps1` 版本化电池）、W3-a（STEP-0626，`formatter.sico` 整组件逐字节等同）、B4、P0–P2（装配重写）、B2（值索引）；STEP-0663/0664 已清零 W4 guest 声音洞，STEP-0666 补齐有界 `List[I64]`/`List[Text]` `for` 循环，**STEP-0667 已按裁决 ③ 收口 W4 对账轴（162 条：**162 exact / 0 structural / 0 zero**；build 语料 193 条 = 162 exact / 31 not-guest-reachable，`matches_frozen=True`；收口全来自映射合同 33→46 条，`compiler.sico` SHA 与 STEP-0665 逐位相同）**。**2026-11-28 owner 路径修剪**：① R1 519 站点账本退回纯定位工具、`RFC-0058` 记为 `deferred`；② 解绑跨实现 Wasm 逐字节门，改以 `script-build-corpus-v1.json` + 语义等价 + `wasmparser` 通过 + 自举不动点 **`B == C`** 收口（见 [`ADR-0015`](./adr/ADR-0015-compiler-bootstrap-closure-v0.md) 修正案）；③ W4 收口口径定为 `zero = 0` + 清零剩余 7 条 `structural` + 基线对齐 193，不追 span 三元组；④ 停止追补外部脚本全集剩余 26 条窄路由，主线收缩为 **紧凑二进制 IR 传输（`sico-ir::binary`）→ `selfhost/` 最小自编译子集（W5）→ `B == C` 不动点 / `.sapp` 信任链 / 门 4 预算实测**。**核心阻塞**：门 3（`B == C` 不动点未达成 + `.sapp` 信任链未演示）；紧凑二进制 IR 未接入 guest 传输；**`runner/sico-runner/tests/selfhost_compiler.rs` 51 条失败未收口**（36 条 HEAD 既有 = 提交 `cd5ad33` 内存模型改为可增长后未刷新的 Component 尺寸 pin；15 条工作树新增 = 4 文件 WIP 引入，其中 3 条为真字节不一致、1 条 `refuses_the_component_emission_outside_the_subset` 期望 typed refusal 却 exit 0 发出 Component，须单独归因而非改断言；两组均未静默刷新，详见 [STEP-0667 §5.1](./steps/STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md)）。计划正文见 [`docs/plans/M22-compiler-self-host.md`](./plans/M22-compiler-self-host.md)，历史流水账见 [`docs/ledger/m22-plan-log.md`](./ledger/m22-plan-log.md)。

## 2. Archived ledger

STATUS 历史（M0–M14 旧记录、M22 步骤块、§0–§8 历史内容）已迁入 [`docs/ledger/status-log.md`](./ledger/status-log.md)（2026-11-21 首迁 + 2026-11-28 追加），**逐字保留**；本文件只保留当前裁决、门状态、最新切片、核心阻塞与下一步。

**治理锚点（当前步骤链之外仍需可定位的记录）**：`STEP-0659`（核心合同优化 Phase 1 —— M25 发布门改为 M23 语言批 + M24 原生 UI 库机制、清理自动 commit/push 授权、新增 `tools/validate-step-0659.ps1` 索引/治理验证器）已完成并登记于 [`docs/steps/`](./steps/README.md)；`tools/validate-step-0659.ps1` 断言本文件必须保留 `STEP-0659` 登记，故此处显式留名，其 full 记录见 ledger 与 steps 索引。

## 3. Next step

M22（按 2026-11-28 修剪后主线）：W4 对账轴已由 **STEP-0667 收口**（`zero = 0`、`structural = 0`、build 语料基线对齐 193 且 `matches_frozen=True`），主线下一项为优先接入 `sico-ir::binary` 紧凑二进制 IR 传输（解除 8 MiB 通道墙）；同时须先收口 `selfhost_compiler.rs` 的 51 条测试失败（见 [STEP-0667 §5.1](./steps/STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md)，尺寸 pin 刷新属合同变更须 owner 裁决）；随后按 `selfhost/` 自身源码需求推进 W5 最小自编译子集，最终闭合 `B == C` 不动点、`.sapp` 信任链与门 4 预算实测。七门全部满足前 M22 overall 不得改 GO。GUI 格式转换器为外部 `PRJ-0001`（`案例项目/gui-converter/`），非仓库里程碑项。
