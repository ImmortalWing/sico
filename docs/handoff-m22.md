# M22 活跃交接单（Living Handoff）

> 本文件只保留当前活跃状态（< 3 KB）；历史流水账见 `docs/ledger/m22-plan-log.md`，历史报告保持原文。

## 1. 当前目标

- **总状态**：M22 overall 仍 **NO-GO**；门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO。永久 stop-loss 已由 owner 2026-12-15 取消，M22 不阻塞 v1.0 发布。
- **当前路线**：`docs/plans/strategy-review-replan-v1.md` WP4。立即冻结新的 SOA 功能扩张，只允许 Rust oracle 正确性修复和证据维护；v1.0 后按 ADR-0017 Option A 做 records 重基线，再推进真实自编译、`B == C` 与 R6。
- **实测基线**：账本 **549 站 / 136 组，0 pending / 0 陈旧**，`epoch=sico-m22-match-harness-v1`；STEP-0750 在 tip `6087c9b` 以 `census --check` 只读复核仍绿（`LEDGER_CURRENT sites=549 groups=136`，exit 0），数字所有权在 STEP-0745。九源整文件 pin 为 **3 byte-exact / 6 拒绝**（STEP-0735 @ `f6475f8` 定格；STEP-0751 于 M88 合入后 tip `32287db` 复测仍 **3 byte-exact / 6 拒绝**，无判决移动，`parser.sico` arena guard 已复测），不构成自举不动点。
- **在飞主线**：当前没有 W5 前端扩张工作项，也没有 ADR-0017 Option A 实施片。records 重基线前置盘点见 STEP-0750；发布关键路径为 WP1 M25 候选与 WP2 `ui@1.1`，见 `docs/handoff-current.md`。

## 2. 已拍板约束

- 不改七门值、ADR-0015、证据等级、Rust oracle 或冻结语料；不把首个拒绝位置或站点数量当完成度。
- `selfhost/parser.sico` 与 `selfhost/codegen.sico` 同一时间只允许一个写入方；不得无证据上调 fuel/内存/local 限额。
- 进度只认整文件通过、真实自编译、`B == C` 和预算；dev-tier 绿灯不代替独立 CI 与出口审计。

## 3. 精确文件路径

- 当前路线：`docs/plans/strategy-review-replan-v1.md` WP4
- 计划与状态：`docs/plans/M22-compiler-self-host.md`、`docs/STATUS.md`
- 最新证据：`docs/evidence/m22/step-0751-whole-file-pin-remeasure-post-m88.md`（M88 后九源整文件 pin 复测，无判决移动）；前置盘点 `docs/evidence/m22/step-0750-m22-adr0017-option-a-prereq-inventory.md`；账本数字所有者 `docs/evidence/m22/step-0745-match-closure-remeasure.md`
- 双实现登记：`docs/reports/dual-implementation-register-v1.md`
- 冻结语料：`selfhost/corpus-v0.json`、`selfhost/corpus-w1/`

## 4. 下一步验证命令

```powershell
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope docs
```

重新开启 records 重基线前须确认 v1.0 路线门和 ADR-0017 Option A 实施片已单独登记，不顺取本交接单中的历史 W5 工作。
