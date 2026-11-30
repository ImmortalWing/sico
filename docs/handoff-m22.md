# M22 活跃交接单（Living Handoff）

> 历史流水账（STEP-0389 至 STEP-0672 完整原文，396 KB）已逐字归档至 [`docs/ledger/handoff-m22-log.md`](./ledger/handoff-m22-log.md)。本文件只保留当前活跃状态（保持 **< 3 KB**）；每次阶段收口后覆盖更新本页四节，历史条目追加至台账。

## 1. 当前目标

- **总状态**：M22 整体仍 **NO-GO**（门 1/5/6 GO、门 2 PARTIAL、门 3 NO-GO、门 4/7 不沿用 GO；唯一真源见 [`docs/STATUS.md`](./STATUS.md) 与 [`docs/plans/M22-compiler-self-host.md`](./plans/M22-compiler-self-host.md)）。
- **最新完成**：`STEP-0672`（2026-11-29）—— 扩展 `scc` 每实参循环的 `sccall_call_segment` 识别点分 intrinsic（`sico . fam . mem (`），`CALL-SHAPE ×3` 修复，套件 `277 → 280`（`280/7/14`），W4 双语料全绿且与 `0667` 逐位同；详见 [`STEP-0672`](./steps/STEP-0672-m22-scc-call-segment-dotted-intrinsic.md)。
- **下一刀候选（剩余 7 项）**：
  1. `stream ×3`：`construct_field_value_ir` 字段值级联只覆盖原子值，intrinsic 调用值待接；
  2. `split + arena`：no-let return 流，`sef` 嵌在 `body_statement_count` 门内的路由问题 / return 语法覆盖；
  3. `MS-001` 重冻结；
  4. `t2_g3`。

## 2. 已拍板约束

- 不改 M22 七门、ADR-0015 `A == B == C`、证据等级、Rust oracle 语义或冻结语料（`selfhost/corpus-v0.json` 235 条 + `selfhost/corpus-w1/`，DIVERGENCE_WAIVER = 0）。
- `selfhost/parser.sico` 与 `selfhost/codegen.sico` 同一时间只允许一个写入方。
- 不得无证据上调 fuel/内存限额；`tools/validate-m22-s5-dev.ps1` 严格单实例运行，dev-tier 绿灯不可当出口证据。

## 3. 精确文件路径

- 计划与真源：`docs/plans/M22-compiler-self-host.md`、`docs/STATUS.md`
- 核心 guest 源码：`selfhost/parser.sico`、`selfhost/codegen.sico`
- 最新 STEP：`docs/steps/STEP-0672-m22-scc-call-segment-dotted-intrinsic.md`
- 历史审计与流水账：`docs/reports/m22-agents-addenda-archive.md`、`docs/ledger/handoff-m22-log.md`

## 4. 下一步验证命令

```powershell
# 查看当前改动与状态
git status --short
# 运行 M22 S5 dev-tier 验证（严禁并发双开）
.\tools\validate-m22-s5-dev.ps1
```
