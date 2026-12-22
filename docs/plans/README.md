# 执行计划索引

> 当前顺序：实际证据 → accepted RFC/ADR → STATUS → 当前计划。历史 STEP 不重编号；新 STEP 只在入口与有界出口明确时分配。

## 当前工作包

| 计划 | 状态 | 内容 |
|---|---|---|
| [策略与执行重排](./strategy-review-replan-v1.md) | 当前路线 | WP1 发布、WP2 UI/Prism、WP3 Harness、WP4 M22 |
| [WP1 M25 RC](./WP1-m25-release-candidate-execution.md) | 编排已实现，候选证据待补 | 五 scope、可复现构建、Sandbox、双裁决 |
| [WP2 ui@1.1](./WP2-ui-1-1-minimal-ui-execution.md) | 核心已实现 | wait/select/roles/enabled/focus/show-window |
| [WP2 Prism](./WP2-prism-consumer-execution.md) | 八帧完成并目视审核 | 转换器、九用例、6 离线 + 2 交互帧 |
| [WP3–WP4 后续规划](./WP3-WP4-next-execution-plan.md) | 已规划 | M28 U3/U4、M27 H1–H4、M22 差异、WP1 外部收尾 |
| [M22 当前交接](../handoff-m22.md) | WP4 维护态 | 冻结 SOA 扩张，后续 records 重基线 |

## 里程碑合同

- [M14](./M14-application-ready-language.md) · [M15](./M15-web-ui-platform.md) · [M16](./M16-native-automation-host.md) · [M17](./M17-vision-ml-ecosystem.md)
- [M18](./M18-ai-application-pilots.md) · [M19](./M19-production-engineering.md) · [M20](./M20-platform-breadth-language-v1.md) · [M21](./M21-developer-experience-and-stdlib.md)
- [M22](./M22-compiler-self-host.md) · [M23](./M23-language-v1-batch-3.md) · [M24](./M24-vision-closure-gui-application-pilot.md) · [M25](./M25-release-v1-completion.md)
- [M26](./M26-pdf-document-processing.md) · [M27](./M27-harness-ai-script-orchestration.md) · [M28](./M28-native-ui-interaction-motion-controls.md)
- [语言 v1 batch 4](./language-v1-batch4-option-variant-match.md) · [核心合同优化](./core-contract-optimization.md) · [M22 重启评估（历史输入）](./M22-restart-assessment-v1.md)
- [数值与表格数据生态规划（NumPy / Pandas 对标包，Phase D0–D2 已落地，D4 外部消费者推进中）](./data-array-dataframe-ecosystem.md)
- [原生桌面弹窗演进方案（替换 PowerShell WinForms，Phase A & B 已落地，9f274f9）](./native-desktop-dialogs.md)

旧 M22–M26 执行队列已废弃并删除；需要旧文本时引用归档提交，不恢复为现行计划。
