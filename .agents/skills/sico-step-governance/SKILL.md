---
name: sico-step-governance
description: Sico 里程碑、STEP 取号、RFC/ADR 合同、证据分级与短交接（handoff）治理规范。凡分配 STEP、更新 STATUS/ROADMAP/plans 或编写阶段 handoff 时先读本技能。
---

# Sico 里程碑、STEP 与交接治理

## 路线图边界（owner 指令 2026-11-19）

- **里程碑（M/STEP 共享序列）只记录语言核心**：M0–M13 语言基础、M14 接受 oracle、M15/M16 宿主能力机制、M22 编译器自举、M23 language v1 第三批、M24 原生 UI 库机制、M25 release v1.0。
- **外部应用项目独立编号**（`sico案例程序/<name>/` + `PRJ-xxxx`，仓库外，不占 M/STEP）：M17 vision 包、M18/M24 GUI 格式转换器、M26 PDF 工具 + GUI、Three.js 类似功能。M25 发布门只依赖语言核心（M22 + M23 + M24 原生 UI 库机制）。

## STEP 取号与合同纪律

1. **取号前防冲突**：并行 worktree 共享 STEP 序列（M24 worktree `E:\github\sico-m24` 占 STEP-0330–0337）；取号前先查 `docs/steps/README.md` 与 `docs/handoff-m22.md`。`origin/dev` 另有一套 STEP-0279–0283 历史，禁止覆盖或隐式合并。
2. **不预分配未来 STEP**：只在入口门满足且工作有有界出口测试时分配；语言/WIT 合同须先 RFC 冻结，跨组件架构须先 ADR 冻结。
3. **Owner 待裁项不得自动执行**：STEP-0576 文档治理（README 20 组同号 / 0175 重编号 / 0440–0485 悬空引用）需等 owner 裁决。
4. **证据标签不可互换**：`internal-fixture`、`clean-room-consumer`、`external-pilot`、`production` 分别登记；合同测试只是 `contract-verified`，不等于运行时支持；live-model 评测须记录模型、版本、提示词、语料、预算与原始证据。

## 阶段交接（Handoff）规范

- 阶段结束时在 `docs/handoffs/` 写简短交接单（建议 **< 3 KB**），包含四项：**当前目标、已拍板决策、精确文件路径、下一步验证命令**。
- 历史流水账归档至 `docs/ledger/`（逐字保留，不删除、不改写），活跃 handoff 只留当前状态。

## 文档验证

```powershell
.\tools\verify.ps1 -Scope docs
```
