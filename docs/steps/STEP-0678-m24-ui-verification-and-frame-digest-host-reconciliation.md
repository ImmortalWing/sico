# STEP-0678 — M24 UI 验证与冻结语料证据宿主对账

> status: complete
> phase: M24
> started: 2026-12-01
> completed: 2026-12-01
> owners: autonomous-agent
> evidence class: `internal-fixture` + `clean-room-consumer`（UI e2e 既有标签，本步不混用）

## 1. Objective

复跑 M24 UI e2e 套件并直接跑 Direct2D 冻结语料测试，判定 STEP-0668 登记的
`controls` 摘要漂移是新回归还是已登记的 evidence-host-local 行为。

## 2. Context and evidence

- [`frame_corpus.rs`](../../crates/sico-ui-renderer-d2d/tests/frame_corpus.rs) 文件头：2026-11-20 owner 批准把 `controls` 从 `a797c72f…` 重冻结为独立 CI（`windows-2025`）的 `1ec38463…`，并明确选择 option A —— 在与 2026-11-18 冻结机相同的 DirectWrite 光栅化宿主机上出现本地不匹配是**预期行为**，不是渲染回归。
- [`ADR-0018 §3`](../adr/ADR-0018-native-renderer-fluent-subset-v0.md)：冻结语料是 evidence-host local。
- `docs/STATUS.md` STEP-0668 段把该本地漂移登记为「只登记、不静默重冻结、不裁决」。
- `tools/verify.ps1 -Scope ui` 只覆盖 runner workspace 六个 UI 测试二进制，不覆盖根 workspace 的 `frame_corpus`。

## 3. Scope

只做验证与状态登记：不改渲染器、不改冻结语料、不改窗口壳或 runner 接线、不翻 M24 门。

## 4. Options and decision

- 选项 A：把本机 `a797c72f…` 再次写入冻结语料 —— 拒绝。会与 CI 证据宿主冲突，且违背 2026-11-20 owner 批准的 option A。
- 选项 B（采用）：保留 HEAD 的 `1ec38463…`，把本机差异登记为已授权的 evidence-host-local 行为，并说明 `core` scope 在本机仍会因该测试变红。

## 5. Plan

1. `verify.ps1 -Scope ui`；
2. 直接 `cargo test -p sico-ui-renderer-d2d --test frame_corpus -- --test-threads=1`；
3. 在 STATUS 追加更正登记，写本 STEP。

## 6. Changes

- `docs/STATUS.md`：追加 M24 更正登记段（冻结漂移已由 e4f2287 处理，本机差异属预期）。
- `docs/steps/STEP-0678-m24-ui-verification-and-frame-digest-host-reconciliation.md`（本文件）。
- `docs/steps/README.md` 索引行。

## 7. Validation

- `.\tools\verify.ps1 -Scope ui` → **PASS**：6 个测试二进制共 **13 + 7 + 4 + 4 + 3 + 8 = 39 passed / 0 failed**（含 `ui_source::real_backend` 两条真源码 × 真 OS 窗口 clean-room-consumer 证据）。日志 `target/verify-logs/verify-ui-20261201-092526.log`。
- `cargo test -p sico-ui-renderer-d2d --test frame_corpus -- --test-threads=1` → **4 passed / 1 failed**：唯一失败 `frame_corpus_digests_are_frozen`，`controls` 本机实测 `a797c72fa884bff8…`、HEAD 期望 `1ec38463383daf82d…`；同组 `rendering_the_same_tree_twice_is_byte_identical` 通过 ⇒ 单次运行确定性完好。该失败与 `frame_corpus.rs` 文件头注释的 option A 后果逐字一致。
- `.\tools\verify.ps1 -Scope docs` → **PASS**（`validate-step-0124` + `git diff --check`，日志 `target/verify-logs/verify-docs-20261201-093251.log`）。
- 未跑：根 workspace `core` 全量、独立 CI、跨平台宿主。

## 8. Metrics

UI e2e 39/39；frame corpus 4/5（1 条为已登记的宿主差异）。证据等级：UI e2e 六二进制为 `internal-fixture` 与既有 `clean-room-consumer` 混合，逐项按原测试标签；本步不重新标注。

## 9. Risks and follow-ups

- 本机 `verify.ps1 -Scope core` 会因 `frame_corpus_digests_are_frozen` 红；不得将其当作新缺陷，也不得据此宣称跨宿主像素一致。
- M24 门 5 仍 NO-GO：G4 `select` 合同缺口、门 3（M17 显式审计）与门 6/7 未满足；本步未翻任何门。

## 10. Audit links

提交 `e4f2287`（2026-11-20 重冻结）；`docs/STATUS.md` STEP-0668 段；`tools/verify.ps1 -Scope ui` 日志。
