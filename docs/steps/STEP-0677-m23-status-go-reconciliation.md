# STEP-0677 — M23 出口状态对账：STATUS 与 STEP-0500 GO 裁决对齐

> status: complete
> phase: M23
> started: 2026-12-01
> completed: 2026-12-01
> owners: autonomous-agent
> evidence class: `internal-fixture` / documentation reconciliation

## 1. Objective

消除 `docs/STATUS.md` 与 M23 已生效出口裁决之间的陈旧矛盾：STATUS §0 仍把
M23 记作「项 3 deferred-external / 项 3 owner 凭据语料复测未关闭」，而
STEP-0500 已明确裁决 M23 整体 **GO**、三项残余全部闭合。

## 2. Context and evidence

- [`M23 计划 §8/§10`](../plans/M23-language-v1-batch-3.md)：四项逐项闭合；§10 三项残余分别由 STEP-0489/0498/0500 关闭。
- [`STEP-0328`](./STEP-0328-m23-rfc0048-infix-comparisons-and.md) / [`STEP-0329`](./STEP-0329-m23-rfc0049-let-bound-if-match.md)：项 1/2 实现（RFC-0048/0049 accepted）。
- [`STEP-0489`](./STEP-0489-m23-diagnostics-catalog-full-extension.md)：`diagnostics/catalog.json` + `semantic-case-map.json` 全量扩展。
- [`STEP-0498`](./STEP-0498-m23-item3-corpus-freeze-and-d3-record.md)：项 3 owner 复审 AI 语料 + RFC-0046 §3 D3 stands。
- [`STEP-0500`](./STEP-0500-m23-exit-verdict-independent-ci-green.md)：独立 CI 绿，M23 出口裁决 **GO**。
- 本地事实核对：`diagnostics/catalog.json` 含 E2021–E2027、E2031；`ai-eval/runs/item3-2026-10-21/` 含 README、corpus、prompt-packets.json、run.json。

## 3. Scope

只改 `docs/STATUS.md` 的 phase 行与 §0 里程碑表 M23 行，并新增本 STEP 记录。
不改任何语言表面、编译器、运行时、语料或诊断代码；不重新裁决 M23。

## 4. Options and decision

- 选项 A：保留陈旧行，仅在新段落说明 —— 会让 §0 门表继续给出错误的里程碑裁决。
- 选项 B（采用）：把 §0 M23 行改为 STEP-0500 的 GO 裁决并保留完整证据链。
- 撤销条件：若 owner 推翻 STEP-0500 或后续证据证明残余未闭合，回退本行并 reopen M23。

## 5. Plan

1. 核对 STEP-0500 / 0489 / 0498 与本地制品；
2. 更新 STATUS phase 行与 §0 M23 行；
3. 运行 `verify.ps1 -Scope docs`。

## 6. Changes

- `docs/STATUS.md`：phase 行加入「M23 GO（STEP-0500）」；§0 M23 行由「项 3 deferred-external」改为 GO，列出四项目闭合证据与无里程碑内残余。
- `docs/steps/STEP-0677-m23-status-go-reconciliation.md`（本文件）。
- `docs/steps/README.md` 索引行。

## 7. Validation

- 事实核对：`catalog.json` 诊断码、`ai-eval/runs/item3-2026-10-21/` 目录内容均存在（见 §2），与 STEP-0489/0498 记录一致。
- `.\tools\verify.ps1 -Scope docs` → **PASS**（`validate-step-0124` 0.4s、`git diff --check` 0.3s，日志 `target/verify-logs/verify-docs-20261201-093251.log`）；本步不跑编译器/运行时测试（零代码改动）。

## 8. Metrics

无性能数据。文档改动 2 处；核对制品 2 组。

## 9. Risks and follow-ups

AI 生成噪声降低主张仍为 `blocked-external-evidence`，本里程碑未主张，不能被解释为 live-model 证据。
M25 v1.0 冻结可据此把 M23 记为已 GO，但 M25 仍需 M24 与自身冻结门。

## 10. Audit links

STEP-0328 / 0329 / 0489 / 0498 / 0500；RFC-0048 / 0049 / 0046；`docs/STATUS.md` §0。
