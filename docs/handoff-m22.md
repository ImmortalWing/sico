# M22 活跃交接单（Living Handoff）

> 历史流水账（STEP-0389 至 STEP-0672 完整原文，396 KB）已逐字归档至 Git 分支 `dev0.0.2`（`docs/ledger/handoff-m22-log.md`）。本文件只保留当前活跃状态（保持 **< 3 KB**）；每次阶段收口后覆盖更新本页四节，历史条目追加至归档分支。

## 1. 当前目标

- **总状态**：M22 整体仍 **NO-GO**（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO；唯一真源见 [`docs/STATUS.md`](./STATUS.md) 与 [`docs/plans/M22-compiler-self-host.md`](./plans/M22-compiler-self-host.md)）。依 owner 裁决 O1–O6（STEP-0706）已转 **stop-loss + Route-B**，不再阻塞 v1.0 发布。
- **最新完成**：`STEP-0712`——`selfhost/codegen.sico` 整文件仍停在**类型化拒绝前沿**（`ERR:E-SH-IR-EXPRESSION`）；`selfhost_local_bounds` 已修至 busiest=248（STEP-0711）；`selfhost/` 账本当前为 546 站 / 136 组。
- **下一刀候选**：`STEP-0719`（由并行 M22 前沿会话认领为证据记录；本页不占用、不预分配）。

## 2. 已拍板约束

- 不改 M22 七门、ADR-0015 `A == B == C`、证据等级、Rust oracle 语义或冻结语料（`selfhost/corpus-v0.json` 235 条 + `selfhost/corpus-w1/`，DIVERGENCE_WAIVER = 0）。
- `selfhost/parser.sico` 与 `selfhost/codegen.sico` 同一时间只允许一个写入方。
- 不得无证据上调 fuel/内存限额；dev-tier 绿灯不可当出口证据（出口证据须独立 CI 裁决 + 门复审）。

## 3. 精确文件路径

- 计划与真源：`docs/plans/M22-compiler-self-host.md`、`docs/STATUS.md`
- 核心 guest 源码：`selfhost/parser.sico`、`selfhost/codegen.sico`
- 冻结语料：`selfhost/corpus-v0.json`、`selfhost/corpus-w1/`
- 前沿探针与证据：`tools/probe-m22-frontend-frontier.ps1`、`docs/evidence/m22/`

## 4. 下一步验证命令

```powershell
git status --short
.\tools\verify.ps1 -Scope docs
# 探针按文档以 PowerShell 7（pwsh）运行；本机未装 pwsh，需先安装或用 powershell 5.1 代替
pwsh -File tools/probe-m22-frontend-frontier.ps1
```
