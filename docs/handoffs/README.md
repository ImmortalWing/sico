# Task handoffs

本目录保存阶段性的短交接文档。当前总状态入口是 [`STATUS.md`](../STATUS.md)；当前 M22 活跃交接在 [`handoff-m22.md`](../handoff-m22.md)（历史流水账已归档至 [`docs/ledger/handoff-m22-log.md`](../ledger/handoff-m22-log.md)）。

| Active handoff | Status | Scope |
|---|---|---|
| [`handoff-m22.md`](../handoff-m22.md) | 短活体交接（< 3 KB）；M22 仍 NO-GO，权威状态以 [`STATUS.md`](../STATUS.md) 与 [`M22 计划`](../plans/M22-compiler-self-host.md) 为准 | M22 编译器自举轨当前目标、已拍板约束、精确路径与下一步命令 |

## 阶段交接规范（短交接优先于长会话压缩）

阶段结束、需要新开会话接力时，新增或更新一份 **< 3 KB** 的交接单，固定包含四节：

1. **当前目标**：一句话写清当前阶段目标、最新完成点与待解阻塞；
2. **已拍板约束**：已决定的架构/合同边界，避免下一会话重复踩坑或重翻旧账；
3. **精确文件路径**：本阶段涉及的关键代码、测试、计划与 STEP 路径；
4. **下一步验证命令**：新会话接手后可直接执行的最小复现/验证命令。

历史长流水账一律迁入 `docs/ledger/` 逐字归档，不留在活跃 handoff 中。[`M10 STEP-0098`](./M10-STEP-0098.md) 等旧 handoff 作为历史上下文保留；已完成 step 的权威记录位于 `docs/steps` 与 `docs/reports`。
