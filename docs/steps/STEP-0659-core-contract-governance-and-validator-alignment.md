# STEP-0659 — 核心合同优化计划登记与治理/验收口径收敛

> status: complete
> phase: core contract optimization / governance
> started: 2026-11-27
> completed: 2026-11-27
> owners: coding-agent
> evidence: internal-fixture / static-verification

## 1. Objective

执行 [`core-contract-optimization.md`](../plans/core-contract-optimization.md) Phase 1：消除 M25 发布门、根目标执行政策和路线图验证器之间的权威冲突，并修复验证器负向自测缺陷。

## 2. Context and evidence

- 2026-11-19 owner 裁决：里程碑只记录语言核心，GUI 格式转换器与 M26 PDF 工具外移为独立 `PRJ-xxxx`；M25 v1.0 发布门只依赖语言核心。
- [`docs/ROADMAP.md`](../ROADMAP.md) M25 已按新裁决登记，但 [`docs/plans/M25-release-v1-completion.md`](../plans/M25-release-v1-completion.md) 与 [`tools/validate-step-0124.ps1`](../../tools/validate-step-0124.ps1) 仍强制 GUI converter GO。
- `validate-step-0124.ps1 -SelfTest` 实测因不存在的 `case` 键触发空引用。
- [`AGENT_GOAL.md`](../../AGENT_GOAL.md) 与 [`agents.md`](../../agents.md) 在自动提交/推送授权上冲突，且根目标含重复状态章节。

## 3. Scope

包含：

- 新增核心合同优化计划与索引；
- 同步 M25 计划到新发布门；
- 修复路线图验证器与负向自测；
- 清理根目标重复章节和提交政策冲突；
- 新增 STEP-0659 可复现验证器；
- 同步 STATUS、steps README 与本记录。

不包含：

- 修改 selfhost 热文件；
- 重编号历史 STEP；
- 修改 Component/Runtime/WIT 字节合同；
- 修改 CI workflow；
- commit/push。

## 4. Validation

计划验证：

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/validate-step-0124.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/validate-step-0124.ps1 -SelfTest
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/validate-step-0659.ps1
git diff --check
```

结果（2026-11-27，Windows PowerShell）：

- `validate-step-0124.ps1`：EXIT=0，输出 `STEP_0124_OK`；
- `validate-step-0124.ps1 -SelfTest`：EXIT=0，8 个负向用例全部拒绝；
- `validate-step-0659.ps1`：EXIT=0，输出 `STEP_0659_OK`；
- `validate-step-0659.ps1 -SelfTest`：EXIT=0，9 个负向用例全部拒绝；
- `git diff --check`：EXIT=0；仅报告既有 `docs/STATUS.md` CRLF→LF 转换警告，无空白错误。

未运行 Cargo、runner 或全 workspace 测试：本步骤没有修改编译代码、Runtime、WIT、selfhost 热文件或 CI。证据等级为 `internal-fixture / static-verification`，不代表任何 M22 门或平台能力翻转。

## 5. Risks and follow-ups

- Phase 2–5 需要独立入口与 STEP，不得预分配编号；
- Script 内存、WIT 错误和枚举兼容变更会改变公开合同，必须先冻结 RFC/ADR；
- 历史重复 STEP 仍保留，重编号需 owner 裁决。
