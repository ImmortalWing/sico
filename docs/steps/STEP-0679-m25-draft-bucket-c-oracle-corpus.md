# STEP-0679 — M25 桶 C 草案规则 oracle 语料落地与复核

> status: complete
> phase: M25
> started: 2026-12-01
> completed: 2026-12-01
> owners: autonomous-agent
> evidence class: `internal-fixture`

## 1. Objective

把 [`semantics-draft-bucketing-v0.md`](../reports/semantics-draft-bucketing-v0.md) §3.2 判定为「零正反例、但落在可执行面」的 16 条【草案】规则以版本化 oracle 语料登记，使 M25 X2「语言 v1 冻结」关键路径具备可复跑的正反例证据，而不跨越 M2 冻结门或翻转任何 SEMANTICS 状态标记。

## 2. Context and evidence

- [`STEP-0668`](./STEP-0668-m25-section13-inventory-and-bundle-manifest.md) X2：语言 v1 冻结的最后制品缺口；§13 逐项审计中 8 条「部分」以其为收口门。
- [`semantics-draft-bucketing-v0.md`](../reports/semantics-draft-bucketing-v0.md) §3.2：45 条草案中 21 条缺正反例，其中 16 条落在可执行面（桶 C）。
- `docs/STATUS.md` 2026-12-01 M25 B1 段：前序会话已生成 16 组目录并登记 manifest，实测 check 28/28、build 16/16、run 15/16。
- `semantic-cases/manifest.json` 新增键 `draft_bucket_c_groups`（纯新增字段，既有 `groups` 未改）。

## 3. Scope

16 组目录（16 正例 + 12 反例 + 16 README）、manifest 新键；不并入 `groups`，不改 `SEMANTICS.md` 状态标记，不改 `tests/language-matrix/`，不改冻结语料或编译器。

## 4. Options and decision

- 选项 A：并入 `groups` —— 拒绝。`validate-semantic-cases.ps1` 要求每组在 `syntax-candidates/b`、`/c` 有镜像（需补 56 个镜像），`validate-m2-exit.ps1:50` 硬断言 `case_count == 58`；属 M2 冻结门变更，需 owner 决定。
- 选项 B（采用）：独立键 `draft_bucket_c_groups`。两个既有校验器都不读取该键，零冻结面改动。
- 撤销条件：owner 批准扩张 M2 冻结门并可一次性补齐镜像后，可迁入 `groups`。

## 5. Plan

1. 复核 16 组目录、README 的证据缺口段与 manifest 计数；
2. 以当前 `target/debug/sico.exe check` 复跑全部 28 个 case；
3. 写本 STEP、更新索引与 STATUS；
4. `verify.ps1 -Scope docs`。

## 6. Changes

- `semantic-cases/manifest.json`：`draft_bucket_c_groups`（16 groups / 28 cases / 16 valid / 12 invalid，`source` 与 `note` 字段说明不并入 `groups` 的理由）。
- 16 个新目录：`loop-analyzable-exit`、`collections-deterministic`、`state-machine-pure`、`evaluation-order-deterministic`、`lexical-scope`、`init-no-hidden-execution`、`text-boundaries-explicit`、`non-unit-tail-total`、`no-implicit-shared-mutation`、`memory-unobservable`、`no-implicit-subtyping`、`generic-param-preserved`、`value-equality-vs-identity`、`cancel-not-domain-error`、`contract-violation-is-defect`、`capability-denial-sanitized`。
- `docs/steps/STEP-0679-m25-draft-bucket-c-oracle-corpus.md`（本文件）与索引行。

## 7. Validation

- **本步实测**：`target/debug/sico.exe check` 顺序跑 16 个 `valid/*.sico`（期望 exit 0）与 12 个 `invalid/*.sico`（期望非 0）→ **28 passed / 0 mismatch**。抽样核对 `LOOP-001` 为 `check ok`；`LOOP-101` 命中 `E2001 for-loop subject must be an executable iterable`，与 README 登记的诊断键 `TYPE_MISMATCH` 一致。
- **前序会话实测（本步未重跑，按 STATUS B1 段引用）**：check 28/28、build 16/16、run 15/16（`capability-denial-sanitized` 按设计 exit 122 去敏）。
- `.\tools\verify.ps1 -Scope docs` → **PASS**（`validate-step-0124` + `git diff --check`，日志 `target/verify-logs/verify-docs-20261201-093251.log`）。
- 未跑：`tools/validate-semantic-cases.ps1`、`tools/validate-m2-exit.ps1`（本步明确不并入 `groups`，两个校验器的输入面未变）。

## 8. Metrics

语料规模：16 组 / 28 cases / 16 valid / 12 invalid；4 组无反例（SEM-065/052/072/084）已在各组 README「证据缺口」登记。无性能数据。

## 9. Risks and follow-ups

- 4 组无反例需 owner 裁决「补 check 期诊断」或「承认 run 期拒绝为已登记拒绝」。
- 前序会话发现 checker 与 lowerer 接受面不一致（一批 `check` 绿、`build` 拒），建议单开 STEP；本步不裁决。
- 本步只提供 oracle 语料，不等于 16 条草案可翻转为【确认】；X2 仍为 M25 关键路径。

## 10. Audit links

`docs/STATUS.md` M25 B1 段；`semantics-draft-bucketing-v0.md` §3.2；`semantic-cases/manifest.json` `draft_bucket_c_groups`。
