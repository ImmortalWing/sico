# STEP-0684 — M22 match-site 账本因 W5 行号漂移全量重冻结（503 站）

> status: implementation + local verification complete；不翻门，M22 overall 仍 NO-GO
> phase: M22 · date: 2026-12-01 · evidence: `internal-fixture`（全量固件测量 ×2）

## 1. Objective

STEP-0676（+16 行）与 STEP-0681（+8 行）插入 `selfhost/parser.sico` 后，冻结账本 `selfhost/match-component-coverage-v1.json` 的行号与摘要失效，固件测试报 `MS-039: the frozen site line no longer holds the match head`。按 STEP-0675 的诚实路径全量重测并收口。

## 2. Context and evidence

- [`STEP-0675`](./STEP-0675-m22-match-site-ledger-refreeze-503.md) 明确：继承 verdict 不可靠，必须「先测完全部组再比对」+ `census --update` + 复跑确认。
- 失败发生在逐站行号断言循环，**早于**测量，因此系统临时目录的 `actual.json` 是陈旧文件（666 B），不可信任。

## 3. Scope

只重写 `selfhost/match-component-coverage-v1.json`；不改 `parser.sico`/`codegen.sico`/Rust harness/文档/门/限额。冻结账本本身按已接受方法重冻结，非静默粉饰。

## 4. Options and decision

- 选项 A：只改行号、继承 verdict —— 拒绝，STEP-0675 已实测证明不可靠。
- 选项 B（采用）：re-derive 行号 → 全量固件测量 #1 → `census --update` → 同命令全量复跑确认 → `census --check`。

## 5. Plan

见 §4 五步；每步都记录命令与实际输出。

## 6. Changes

- `selfhost/match-component-coverage-v1.json`：站点数 **503 → 503**，`pending=0`；行号偏移 +16（142 站）/ +24（323 站）；**304 站内容变化**：279 站三类 digest（`source`/`ir`/`component`）更新，25 站仅 closure verdict 字节数更新（`1075994B` → `1077069B`，digest 原本为空）。verdict 类别零迁移，note 零变化，head 无变化。
- `tools/census-m22-match-sites.py`：无 diff（工具本身无 bug）。

## 7. Validation

| 步骤 | 命令 | 结果 |
|---|---|---|
| 初始对账 | `python tools/census-m22-match-sites.py --check` | `LEDGER_STALE`（exit 1，预期） |
| 行号重算 | `python tools/census-m22-match-sites.py` | `LEDGER_WRITTEN sites=503 pending=0`；diff 仅行号 |
| 全量测量 #1 | `cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler sico_compiler_reproduces_the_frozen_match_site_ledger -- --exact --nocapture` | `FAILED 0/1`（最终比对 `MS-025` source digest 陈旧，预期）；`actual.json` 666 B → 49,234 B，126 组全覆盖 |
| 合并 | `python tools/census-m22-match-sites.py --update` | `LEDGER_WRITTEN sites=503 pending=0` |
| 全量复跑确认 | 同测量命令 | cargo 实际输出 **1 passed / 0 failed / 309 filtered / 7421.90 s**；`actual.json` 再次完整重写，分布一致 |
| 终态对账 | `python tools/census-m22-match-sites.py --check` | `LEDGER_CURRENT sites=503`（exit 0；父代理独立复核） |
| 空白检查 | `git diff --check` | 净 |

**Verdict 分布（前后计数相同）**：402 `ir-equal+component-other:FuelExhausted` / 71 `ir-equal+component-equal` / 25 `closure-too-large:178fn/1077069B` / 5 `guest-refused:ERR:E-SH-IR-EXPRESSION`。

## 8. Metrics

两次全量测量分别 7,483.20 s 与 7,421.90 s（126 组全覆盖）；304 站更新，503 站总数不变。

## 9. Risks and follow-ups

- 后台任务包装层在确认复跑把 task 标为 `failed`，但 cargo 输出明确 `1 passed; 0 failed` 且 `actual.json` 完整重写，属工具状态标记差异，不冒充测试失败。父代理未自行重跑 2 小时级测量，仅复核了 `census --check` 与 `git diff --check`。
- 门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO 不变；`scalar_ir` 仍 `closure-too-large`，不冒称组件轴已测。
- 未跑全 workspace / 出口电池 / 独立 CI；证据仅 `internal-fixture`。

## 10. Audit links

`selfhost/match-component-coverage-v1.json`；`tools/census-m22-match-sites.py`；STEP-0675 / 0681。
