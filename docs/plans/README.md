# 执行计划索引

> 当前顺序：实际证据 → accepted RFC/ADR → STATUS → 当前计划。历史 STEP 不重编号；新 STEP 只在入口与有界出口明确时分配。

## 当前工作包

| 计划 | 状态 | 内容 |
|---|---|---|
| [策略与执行重排](./strategy-review-replan-v1.md) | 当前路线 | WP1 发布、WP2 UI/Prism、WP3 Harness、WP4 M22 |
| [WP1 M25 RC](./WP1-m25-release-candidate-execution.md) | 编排已实现，候选证据待补 | 五 scope、可复现构建、Sandbox、双裁决 |
| [语言与标准库下一阶段演进（AI-First）](./language-stdlib-next-evolution.md) | 已规划（下一步主线） | `Float64`、结构化跨包 ABI、确定性 stdlib 包、AI 分发与 Skill 同步（明确不做 IDE 插件与脚手架） |
| [数值与表格数据生态规划](./data-array-dataframe-ecosystem.md) | Phase D0–D2/D4 已落地 | `ndarray@1.0.0` / `csv-io@1.0.0` / `dataframe@1.0.0` / `data-viewer` |
| [M22 当前交接](../handoff-m22.md) | WP4 维护态 | 冻结 SOA 扩张，后续 records 重基线 |

## 里程碑合同（现行索引）

- [M14](./M14-application-ready-language.md) · [M15](./M15-web-ui-platform.md) · [M16](./M16-native-automation-host.md) · [M17](./M17-vision-ml-ecosystem.md)
- [M18](./M18-ai-application-pilots.md) · [M19](./M19-production-engineering.md) · [M20](./M20-platform-breadth-language-v1.md) · [M21](./M21-developer-experience-and-stdlib.md)
- [M22](./M22-compiler-self-host.md) · [M23](./M23-language-v1-batch-3.md) · [M24](./M24-vision-closure-gui-application-pilot.md) · [M25](./M25-release-v1-completion.md)
- [M26](./M26-pdf-document-processing.md) · [M27](./M27-harness-ai-script-orchestration.md) · [M28](./M28-native-ui-interaction-motion-controls.md)

已完成或被取代的历史计划（`M1`–`M13`、`core-contract-optimization`、`language-v1-batch4-option-variant-match`、`M22-restart-assessment-v1`、`native-desktop-dialogs`、`WP2-ui-1-1-minimal-ui-execution`、`WP2-prism-consumer-execution`、`WP3-WP4-next-execution-plan`）已于 2026-12-23 从工作树清理，完整内容保留于 Git 历史中。
