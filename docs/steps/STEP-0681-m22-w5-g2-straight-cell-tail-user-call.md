# STEP-0681 — M22 W5-2（G2）：直线 cell 函数尾部用户调用委托

> status: implementation + local verification complete；不翻门，M22 overall 仍 NO-GO
> phase: M22 · date: 2026-12-01 · evidence: `internal-fixture`

## 1. Objective

修复 `compiler.sico` 整文件自编译的**首个**类型化拒绝，使 W5-2（G2）前沿向后推进，且不 widening 语言表面。

## 2. Context and evidence

- [`STEP-0680`](./STEP-0680-m22-w5-g2-frontier-diagnosis.md) 已把 checked-div 嵌套实参定位为 `CALL-TYPE`，但整文件 pin 为 `EXPRESSION`，说明另有更早缺口。
- 二分结果：前 22 个函数全部降低成功；首个翻转点 `constant_core_hex`（`selfhost/compiler.sico:400-406`），最小形状 = `let` + `set` 的直线函数，尾部 `return` 是已声明用户调用。
- 根因：`fixed_literal_or_delegated_packed`（`selfhost/parser.sico:9357`）原来只把 `sico`-rooted 表达式委托给 `gw_rhs_packed`；用户调用落到 `fixed_literal_const_instruction` 被直接拒。

## 3. Scope

只改 `selfhost/parser.sico`（+8 行，W5-1 的 +16 行完整保留）与测试 pin/回归测试。不改语言表面、codegen、冻结语料、限额、门或 Rust oracle。

## 4. Options and decision

- 选项 A：在 `fixed_literal_const_instruction` 宽放所有调用 —— 拒绝，会绕过 typed 拒绝。
- 选项 B（采用）：仅当被调函数在源码中**已声明**，或原有 `sico` 路径成立，才委托给既有 typed 路径 `gw_rhs_packed`；字面量路径逐字节不变。未声明被调函数仍 `EXPRESSION`、类型不符仍 `TYPE-MISMATCH`。

## 5. Plan

二分定位 → 最小形状探针 → 受约束委托臂 → oracle 字节级回归 → 更新整文件 pin → 复跑。

## 6. Changes

- `selfhost/parser.sico:9357` `fixed_literal_or_delegated_packed`：+8 行委托臂。
- `runner/sico-runner/tests/selfhost_compiler.rs`：`compiler.sico` 整文件 pin 由 `ERR:E-SH-IR-EXPRESSION` 更正为 `ERR:E-SH-IR-SCICOND`；新增 `straight_cell_return_user_call_matches_rust_oracle`（Rust oracle 字节相等 + 两个 typed 反例）。所有临时探针已删除（grep `tmp_probe` = 0）。

## 7. Validation

- `cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1` → **8 passed / 0 failed / 302 filtered**（父代理独立复跑确认）。
- `cargo test --test selfhost_compiler straight_cell_return_user_call_matches_rust_oracle -- --test-threads=1` → **1 passed / 0 failed**，含 `assert_bytes_equal(rust_ir(...))`。
- 子代理全量 `selfhost_compiler`：`294 passed / 1 failed / 15 ignored`；唯一失败为冻结账本行号漂移，已由 [`STEP-0684`](./STEP-0684-m22-match-site-ledger-refreeze-503.md) 全量重冻结收口。

## 8. Metrics

生产改动 +8 行；整文件 pin 身份推进一次；新前沿 `int_constant_core_hex`（`compiler.sico:421-447`，`sico`-rooted 条件 ⇒ `SCICOND`）。无性能数据。

## 9. Risks and follow-ups

- 行号偏移使 503 站账本陈旧，已由 STEP-0684 处理；本步不宣称账本已由自己重冻结。
- W5-2 未完全闭合（新前沿仍在）；门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO 不变。

## 10. Audit links

STEP-0676 / 0679 / 0680 / 0684；`selfhost/compiler.sico:400-447`；`selfhost/parser.sico:9357`。
