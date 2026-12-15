# STEP-0728 — M22：owner 取消永久 stop-loss，里程碑重开为普通状态（合同状态修正，非翻门）

日期：2026-12-15。任务：M25（分支 `feat/m22-cancel-the-permanent-stop-loss-and-r`，worktree `wt-25`）。承接 M20 路线成本裁决（零 diff）、M19 STEP-0722 C1 裁决（合并 `8c1a6b2`）与 M17 状态刷新（STEP-0723）。本轮为**合同状态修正**，不是门翻转：owner 取消 M22 的永久 NO-GO / stop-loss 指定，使 M22 回到可经门 + 出口审计达 GO 的普通里程碑。**任何门值、STEP 前沿编号、闭包定义、账本计数与冻结语料均未改变**。

## 1. Owner 指令（逐字）

> 「取消永久no-go」（owner 决策，2026-12-15）。

这是**合同状态**修正：它取消的是 M22 上的永久 stop-loss / Route-B 指定（contract state），使 M22 恢复为普通里程碑；**不是**任何门值翻转。

## 2. 状态行 before / after（`docs/STATUS.md` M22 行状态单元格，字符精确）

**before**（M17 合并 `5857923` 快照）：

```
| **M22（编译器自举）** | **NO-GO（已止损，Route-B）** |
```

**after**（2026-12-15，本记录）：

```
| **M22（编译器自举）** | **NO-GO（进行中；永久 stop-loss 已由 owner 2026-12-15 取消）** |
```

**差异**：仅状态单元格（第 2 列）从「已止损，Route-B」改为「进行中；永久 stop-loss 已由 owner 2026-12-15 取消」；该行摘要列（第 3 列）及其余全部字符逐字未动（`依 owner 裁决 O1–O6（STEP-0706）转 stop-loss + Route-B，不再阻塞 v1.0 发布；…`、工具链修正句、前沿描述块、门值未变句、overall 仍 NO-GO 均原样保留，作为已接受历史）。

## 3. 八个门值未变（逐字引用）

门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO；M22 overall 仍为 **NO-GO**。以上字符串在本次编辑前后逐字相同。

## 4. 后果（合同状态修正的直接含义）

- **R3 四步 stop-loss 窗口规则不再适用**：停滞的实施 STEP 不再计入四步窗口，实施 STEP 不再配给；「仅文档/测量 STEP 不计数」口径随窗口一并失效（该口径以窗口存在为前提）。
- **路线 A / B / C / D 重新进入范围**：M20 路线成本裁决「当前 stop-loss 内无路线可闭合 M22」的前提（stop-loss 窗口存在）不复存在；**路线 A（前端拓宽，一次一扇门）重新可用**，已计划的 **M21（C1 限定兄弟模块调用，实测 107 站）是路线 A 的第一扇门**。M20 裁决本身照原文保留（作为关于 stop-loss 窗口的陈述仍为真），仅补注一句——该窗口已不复存在。
- **M22 回到普通里程碑**：经七门 + R6 出口审计即可达 GO（M20 曾判 C 为 stop-loss 内唯一有界闭合器；该前提不再成立）。

## 5. 未改变（诚实边界）

- **门值**：八个门值 + overall NO-GO，见 §3，逐字未变。
- **闭包定义**：5 文件闭包按冻结原文不变（未重定义、未收缩）。
- **STEP 前沿编号**：不推进（前沿仍为 STEP-0722，合并 `8c1a6b2`；本文件为记录号 STEP-0728，不推进前沿）。
- **账本计数**：`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（§6 复测）。
- **冻结语料**：`selfhost/corpus-v0.json`、`selfhost/corpus-w1/` 未触碰；DIVERGENCE_WAIVER = 0 未变。
- **产品源**：`selfhost/`、`runner/`、`crates/` 零改动。
- **未 push**：本分支未推送，无任何远程副作用。
- **M22 是否阻塞 v1.0 发布**：是独立决策，本轮维持现状不变；本记录不隐含任一答案。

## 6. 验证（2026-12-15，本 worktree）

- `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs` → 3/3 PASS（exit 0）。
- `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope match` → `LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（exit 0）。
- `wc -c docs/handoff-m22.md` → 3057 B（< 3072）。
- `git diff --check` = OK。

## 7. 收口数据

- 变更文件：`docs/STATUS.md`（仅 M22 行状态单元格）、`docs/plans/M22-compiler-self-host.md`（仅新增一条 2026-12-15 blockquote 记录）、`docs/ledger/m22-plan-log.md`（仅追加）、`docs/handoff-m22.md`（总状态行 framing）、`docs/evidence/m22/step-0728-*.md`（本轮新增）。
- 分支：`feat/m22-cancel-the-permanent-stop-loss-and-r`（worktree `wt-25`），未 push。
