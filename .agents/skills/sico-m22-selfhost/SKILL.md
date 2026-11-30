---
name: sico-m22-selfhost
description: Sico M22 编译器自举轨（selfhost/、燃料墙、W2/W3/W4 差分与 S5 验证）的硬性操作纪律与真源入口。凡改动 selfhost/、运行 M22 验证或更新 M22 进度时先读本技能。
---

# Sico M22 编译器自举轨

## 真源入口（按需阅读，勿全量通读台账）

- 当前门状态与最新 STEP：`docs/STATUS.md`（M22 节）与 `docs/plans/M22-compiler-self-host.md`
- 当前活跃交接：`docs/handoff-m22.md`（历史流水账已归档至 `docs/ledger/handoff-m22-log.md`）
- 历史审计细则（原 `AGENTS.md §10.1–§10.11`）：`docs/reports/m22-agents-addenda-archive.md`

## 硬性操作纪律

1. **不动判据与基准**：不得修改 M22 七门、ADR-0015 的 `A == B == C`、证据等级、Rust oracle 语义或冻结语料（`selfhost/corpus-v0.json` 235 条 + `selfhost/corpus-w1/`，DIVERGENCE_WAIVER 保持 0）。
2. **双文件单写约束**：`selfhost/parser.sico` 与 `selfhost/codegen.sico` 同一时间只允许一个写入方。
3. **燃料与内存限额**：不得在无证据支撑下上调 fuel 或内存限额。
4. **单实例验证**：运行 `tools/validate-m22-s5-dev.ps1` 时遵守单实例规则，禁止并发跑多个实例；dev-tier 绿灯不等于出口证据，不得关闭门。
5. **诚实判读**：未跑完整出口电池与独立 CI 前，M22 overall 保持 NO-GO；区分可达性缺口与能力缺口（必要时做最小扰动验证）。
