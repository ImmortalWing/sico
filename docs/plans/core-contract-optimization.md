# Sico 核心合同优化计划

> Status: in progress
> Registered: 2026-11-27
> Owner directive: 根据底层合同审查建议生成优化方案并执行
> Current execution: Phase 1 complete (STEP-0659); Phase 2 not started, no STEP reserved

## 1. 目标

在不削弱安全、确定性和独立验证的前提下，消除三类结构性问题：

1. 语言/运行时合同把临时实现策略当成永久底层规则；
2. 自举验收把语义等价、实现布局、冻结基线和 validator 结果混成一个门；
3. 权威文档、路线图验证器和实际执行政策互相分叉。

本计划不改变 M22 既有七门，不提高任何平台或生产证据等级，不授权 commit/push。

## 2. 已确认的问题

| ID | 问题 | 类别 | 优先级 |
|---|---|---|---|
| C-01 | Script 线性内存 `minimum == maximum`，更低限额只能拒绝启动 | Runtime/Component 合同 | P0 |
| C-02 | `A == B == C`、guest/Rust parity、frozen SHA 与 validator 轴混淆 | 自举验收 | P0 |
| C-03 | Canonical JSON 承担 guest 编译器大规模内部传输 | 自举架构 | P1 |
| C-04 | 默认任意精度 `Int` 与生产固定宽度整数模型长期分裂 | 语言语义 | P1 |
| C-05 | 旧 fs/HTTP WIT 使用字符串错误，与具名错误合同冲突 | WIT/错误模型 | P1 |
| C-06 | UI enum append-only 与穷尽匹配的前向兼容冲突 | WIT/兼容性 | P1 |
| C-07 | 根目标、代理指南、STEP 编号和权威顺序冲突 | 治理 | P0 |
| C-08 | 路线图验证器仍执行已取代的 M25 GUI 转换器发布门 | 治理/验证 | P0 |
| C-09 | 无 JavaScript 绑定原则与 M15 JS shim + Core Wasm 证据不一致 | 平台路线 | P2 |

## 3. 分阶段实施

### Phase 1：治理与验收口径收敛（已完成：STEP-0659）

范围：

- 同步 M25 发布门到 2026-11-19 owner 裁决：GUI 格式转换器外移，v1.0 只依赖语言核心；
- 修复 `tools/validate-step-0124.ps1` 的旧门强制和 `-SelfTest` 空引用；
- 清理 `AGENT_GOAL.md` 的重复章节和自动提交/推送授权，使其与仓库代理指南一致；
- 建立本步骤可复现验证器，检查新发布门、权威顺序和 STEP-0659 唯一性；
- 同步计划索引、STATUS、STEP 记录与 steps README。

非目标：

- 不修改 `selfhost/parser.sico` 或 `selfhost/codegen.sico`；
- 不重编号历史 STEP；
- 不改变 M22 门状态；
- 不修改 CI workflow。

退出条件：

- `validate-step-0124.ps1` 正向与负向自测均通过；
- `validate-step-0659.ps1` 通过；
- `git diff --check` 通过；
- 旧 M25 GUI 转换器发布门不再被验证器强制。

实施结果（STEP-0659，2026-11-27）：上述退出条件已满足。路线图正反验证、STEP-0659 正反验证与 `git diff --check` 均通过；未运行 Cargo/全 workspace，因为本阶段只修改文档和 PowerShell 静态验证器。

### Phase 2：自举验收轴拆分

范围：

- W3-b 报告分别输出 guest/Rust parity、Rust/frozen drift、validator 三个轴；
- 严格冻结门保持不变，直到 owner 批准新的验收合同；
- 站点账本继续作为覆盖/定位工具，不替代整文件与语料差分；
- 评估 `B == C` 固定点门与跨实现语义等价门的 ADR 修订。

退出条件：

- 同一批记录可独立回答“guest 是否正确”“Rust 是否漂移”“组件是否合法”；
- 不静默修改冻结 manifest；
- 现有严格门不会因报告拆分被洗绿。

实施结果（[STEP-0661](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0661-m22-w3b-independent-semantic-parity-report.md)，2026-11-28）：新增 `sico.m22.w3b-semantic-parity.v1` 报告与版本化验证器，对 42 条 accepted 分别记录 guest/Rust 组件字节轴、两侧独立 validator、Rust/v0 frozen drift，以及三个相同有界输入下的真实 typed `RunOutcome`。Rust validator 42/42 accepted；guest 13/42 可发射且 validator accepted；已执行语义 case 39/39 equal；29 条 guest 拒绝与 42 条 frozen drift 显式保留，严格 v0 仍 0/42。旧冻结报告与判据未改。仍未完成：ADR-0015 的 `B == C` / 跨实现语义等价修订，以及授权 fs/HTTP/stream/task 全量 E2E；不得把本片通用 default-deny 探针称为完整 E2E 或门翻转。

### Phase 3：Script 可增长内存合同

范围：

- 修订 RFC-0029，区分 initial linear memory、maximum linear memory、arena ceiling 和 Host policy limit；
- 发射器使用较小的 initial memory 与保留的 maximum；
- package/runtime 只拒绝低于 initial 的限额，不再把 maximum 当下限；
- 更新 Component 字节快照、memory ceiling 测试与真实 runner 证据；
- 自举大内存需求通过显式 profile/包配置表达。

前置条件：

- 先完成 Component 字节变化的全仓影响盘点；
- 冻结新的 memory schema 与限额语义；
- 准备 golden/rebaseline 清单，禁止静默更新期望。

退出条件：

- 低限额 Script 能启动并在真实增长时触发 typed limit；
- 高内存自举工况仍可通过显式配置运行；
- Component validator、package/runtime 与 runner 限额一致。

### Phase 4：WIT 错误与枚举兼容合同

范围：

- 新 WIT 接口统一使用封闭错误枚举或 `stable code + message`；
- 旧 fs/HTTP 字符串错误通过新版本迁移，不原地破坏既有包；
- Component 边界的开放错误族使用 `Unknown` 或显式 non-exhaustive 合同；
- 任何 enum case 追加必须明确是 wire-additive 还是 source-breaking。

退出条件：

- 新接口无需解析 Host 文本即可处理错误；
- 穷尽匹配兼容策略有正反例和版本化迁移说明；
- compiler/runner/WIT 判别表有一致性验证。

### Phase 5：owner 决策项

以下项目不自动实施，必须先有正式 RFC/ADR 或 owner 指令：

- `Int` 最终采用可执行任意精度，还是降为 check-only；
- Web Host 是否允许 JS canonical-ABI shim，以及何种证据可称“一等支持”；
- ADR-0017 Option A 重基线提前，还是正式改选 Option B；
- 历史重复 STEP 的重编号方案。

## 4. 验证策略

| 阶段 | 窄验证 | 扩展验证 |
|---|---|---|
| Phase 1 | 规划验证器正向/负向自测、STEP-0659 验证器、diff check | 文档索引与治理扫描 |
| Phase 2 | W3-b 记录校验与报告快照 | 小规模真实 Rust/guest 双轴测量 |
| Phase 3 | codegen/package/runtime 单测、Component 字节检查 | Script 端到端与 self-host 高内存工况 |
| Phase 4 | WIT parser、compiler/runner 判别一致性、compile-fail 例 | 跨版本消费者与 hostile corpus |

## 5. 风险与回退

- 文档合同变更不得删除历史裁决，只能标记 superseded 并链接替代者；
- Component 字节变化必须绑定精确候选 SHA，未完成重基线不得声称兼容；
- 任何阶段发现与现有 dirty 工作树冲突时，停止并重新读取最新快照；
- 回退仅限本阶段创建或修改的文件，不使用破坏性 Git 命令。
