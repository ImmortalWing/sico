# M13 计划：AI 工具链收尾

> - status: in-progress (STEP-0119 完成于 2026-08-04；STEP-0120 ADR-0011 完成于 2026-09-01；STEP-0121 MCP 层完成于 2026-09-02)
> - created: 2026-08-04
> - phase: M13 (并行支持轨道；M11/M12 主线不变)
> - reserved steps: STEP-0119–0123
> - entry requirement: 除当前仓库状态外无其他要求；与 M11 实现并行推进，正如 STEP-0074 在 M7 期间那样
> - decision record: 仓库 owner 于 2026-08-04 批准本轨道与 STEP-0119 启动；live-model 凭据（DeepSeek API）由 owner 承诺，待交付

## 1. 目标

弥合「AI 能检查/理解/修复 Sico 代码」与 `AGENT_GOAL.md` §13 中 AI 工作流完成标准之间的差距，仅使用仓库本地证据，外加一次由外部门控的权威 live-model 评估。

当前的测量基线（见 `target/ai-eval-experiments/report-hy3.md`）为：

- 总得分 0.8846，覆盖 96 个固定任务 × 30 次尝试（2,880 次尝试，subagent 作为模型，`official_comparison=true` 仅在当时批准的 subagent 替代方案下使用）；
- repair 1.000, understanding 0.982–1.000;
- 生成逐字节匹配 A0=0.0 / B=0.2 / C=0.3，主要由 `canonical-source-mismatch` 主导（约 750 个失败）。

M13 之所以存在，是因为剩余的 AI 缺口具体且可闭合：生成质量存在一个占主导、已被测量的失败类别；没有任何 ADR 确定 `AGENT_GOAL.md` §11/§13 所需的数值质量预算；不存在 agent 框架集成层（MCP / function-calling 工具 schema）；semantic-index 的准确度/延迟以及 error taxonomy 的 `observed_ai_frequency` 仍未测量。

## 2. 与 M11/M12 的关系及外部门

M11（STEP-0104–0110）与 M12（STEP-0111–0118）不变地推进。M13 的步骤从 STEP-0119 开始编号，这是 M12 预留之后的第一个空闲块。M13 的工作不得修改 M10 冻结的声明（有界事件、脱敏、精确 DAP），也不得改动 M11 实现下的 semantic/IR 契约；当 guide 或 scorer 的改动触及这些层面时，该改动是增量的，并单独验证。

外部门在每个 M13 步骤都会重新检查：

- **Live-model 凭据与成本授权**（由仓库 owner 承诺的 DeepSeek API）：交付后，届时会对一个权威 live-model 评估步骤编号，并在现有 `sico-ai-eval-v1` 协议下运行。在此之前，subagent 运行仅作为工程反馈，不产生官方模型得分，依据 `docs/STATUS.md` §6。
- 公开部署、第三方 pilot 与移动端 runner 仍被推迟，且不属于 M13 范围。

## 3. 范围与非目标

### 3.1 范围内

- 对测得的生成差距进行失败归因，并给出一次已评分、重新运行的基线；
- 对 scorer 和/或 guide 的改动，使生成评分对规范化格式诚实；
- 由重新测量的基线推导出的数值质量预算 ADR；
- 暴露现有 `sico.ai-tool.v0` 操作的 agent 框架集成层；
- 测量 semantic-index 查询的准确度/延迟与真实的观测错误频率；
- 对照四个 AI 工作流完成标准进行收尾审计。

### 3.2 非目标

- 不改变 96 任务协议的任务集或评分标识（规范化是 scorer 的选项，不是重写任务）；
- 除 guide 已记录的内容外，不进行模型训练、微调或特定 provider 的提示词调优；
- 不做多位置或 >256 字节的 AI 编辑；`validate_fix` 的边界保持冻结；
- 不提供超出现有工具边界、具有 filesystem/process/network 副作用的 MCP server；
- 在经授权的凭据产生得分之前，不声称 live-model 得分；
- 不中断或重新界定 M11/M12 的范围。

## 4. 执行顺序

### STEP-0119：生成质量归因、scorer 决策与重新测量的基线

交付：

- 一份针对 `target/ai-eval-experiments/score-hy3-full.json` 的归因报告，按候选（A0/B/C）、按任务、按性质（仅格式 vs 实质性 token 差异）量化 `canonical-source-mismatch`，包括对代表性失败进行的 formatter 规范化实验；
- 在步骤文档中记录一项决策：为 scorer 加入规范化归一化（例如在候选存在 formatter 时，先对两侧格式化再逐字节比较），和/或在三个 `ai-eval/guides/` 文档与提示词包中明确说明规范化输出要求；
- 实现所选改动并更新验证器；
- 重新运行 96×30 subagent 评估，在更新后的 scorer 下产生新的测量基线，存储于 `target/ai-eval-experiments/`，并遵循与 hy3 运行相同的 run-format 纪律。

出口证据：

- 每个重新分类的失败都可从存储的运行产物中复现；
- scorer 的改动是 fail-closed 的（先前逐字节相同的任务仍被评分为正确）；
- 新基线按候选报告生成/修复/理解得分，与 hy3 报告可比。

### STEP-0120：AI 质量预算 ADR（ADR-0011）

交付：

- 一份为 AI 工作流指标确定数值预算的 ADR，如 `AGENT_GOAL.md` §11 在真实基线存在后所要求：各类别最低得分（generation/understanding/repair）、评估范围与重复次数，以及哪个 scorer 模式是权威的。

出口证据：

- 预算引用 STEP-0119 的测量基线，并以 STEP-0123 可用的通过/失败阈值形式表述；
- 任何 subagent 基线无法证明的预算，推迟到 live-model 运行而非直接断言。

### STEP-0121：agent 框架集成层

交付：

- 一个新 crate（临时名称 `sico-mcp-server`，按 ADR-0007 纪律更新包数量与模块边界），将四个冻结的 `sico.ai-tool.v0` 操作（inspect / validate_fix / plan_execution / summarize_execution）暴露为带 JSON Schema 注册的 MCP 工具；
- 与现有工具相同的 fail-closed 行为：无 filesystem 写入、无进程启动、无网络、工具本身不发起模型调用；
- 向 `ai-eval/tooling-cases.json` 添加契约用例（AIT-025+）并覆盖验证器。

出口证据：

- 所有现有 512 个无效输入变异仍通过新传输 fail-closed；
- 一个真实 MCP client 会话对仓库 fixture 执行 inspect→edit→validate_fix 往返；
- 模块边界验证器覆盖新包。

### STEP-0122：测量完成

交付：

- 对现有 10 模块 fixture 语料加上编译器产生的索引进行 semantic-index 查询准确度与延迟基准测试，记录于 `semantic-index/` 或 `target/evidence/`；
- `ai-eval/error-taxonomy.json` 中的 `observed_ai_frequency` 替换为来自 STEP-0119 运行产物的测量频率（随后由 live-model 运行刷新）。

出口证据：

- 数字可从已提交的 fixture 与记录的命令中复现；
- taxonomy 改动仅是数据变更，并由现有 ai-eval 验证器验证。

### STEP-0123：AI 工具链收尾审计

交付：

- 一份对四个 `AGENT_GOAL.md` §13 AI 工作流标准进行评分的审计报告：(a) 查询协议稳定性，(b) 结构化稳定诊断，(c) 可复现基准，(d) 达到数值质量预算；
- 每个标准给出 GO/NO-GO，并附残差登记。

出口证据：

- (d) 只有在 ADR-0011 的预算被一次测量运行满足时才可完全 GO；若 live-model 凭据仍不可用，则 (d) 报告为 `blocked-external-evidence`，而非从 subagent 运行推断。

## 5. Live-model 评估插入规则

当 owner 交付 DeepSeek API 凭据与成本授权时：

- 一个新步骤（在插入时编号）在 `sico-ai-eval-v1` 下运行权威评估，并记录 provider、model、成本与原始响应；
- 其结果取代 subagent 基线，用于 ADR-0011 预算检查；
- 在此之前，任何 M13 步骤都不得报告 live-model 得分。

## 6. M13 出口门

当以下条件满足时，M13 为 GO：

1. 生成评分对规范化格式诚实，且存在重新测量的基线；
2. ADR-0011 从测量数据确定数值预算；
3. agent 框架集成层以 fail-closed 方式暴露 AI 工具操作；
4. semantic-index 的准确度/延迟与观测错误频率已被测量；
5. STEP-0123 审计按 §13 的每项标准记录 GO/blocked 状态，并重新检查外部门；

并遵循常设规则：subagent 证据绝不替代 live-model 凭据，且 M11/M12 的声明保持不变。
