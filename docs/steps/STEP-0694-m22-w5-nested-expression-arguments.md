# STEP-0694 — M22 W5：实参位置的嵌套表达式（`bytes.at` cursor、`text.join` list）

> status: implementation + whole-file byte-exact + incremental ledger re-freeze complete（2026-12-02；不翻门；未 commit/push）
> milestone: M22 W5-3
> 前置: [STEP-0692](./STEP-0692-m22-w5-while-condition-scriptinput-projection-argument.md)

## 1. 起点：W5 剩余文件的真实前沿普查

STEP-0692 结束时已知 7 个 selfhost 文件仍为 typed refusal，但只有 `compiler.sico` 的前沿被编号实证过。为避免在结构性阻塞上消耗，本步先一次性测出全部剩余文件的真实形状（临时探针 `zz_probe_remaining_pins`，测后删除）：

| 文件 | 拒绝形状（实测） | 性质 |
|---|---|---|
| `compiler.sico` | `CALL-TARGET` | 跨模块限定名调用（`compiler_parser.lossless_tokens`），需链接单元 |
| `compiler_lexer.sico` | `CALL-SHAPE` | **实参位置嵌套表达式**（本步靶点） |
| `compiler_parser.sico` | `EXPRESSION` | 待诊断 |
| `compiler_semantics.sico` | `CALL-TARGET` | 跨模块 |
| `codegen.sico` | `CALL-ARGUMENT` | 待诊断 |
| `checker.sico` | `CALL-TARGET` | 跨模块 |
| `parser_driver.sico` | `GWPACK-OTHER` | 待诊断 |

三个 `CALL-TARGET` 都是 `use` 引入的跨模块调用。整文件 pin 对单文件 lower，被调函数声明不在本文件内，属 G1 跨模块链接单元，单文件路径无法推进——这一点在本步被显式确认，避免继续在 `compiler.sico` 上做无效尝试。

因此选择 `compiler_lexer.sico`（`CALL-SHAPE`，单文件可解析）。

## 2. 编号实证：两个连续出口

对 `parser.sico` 全部 `CALL-SHAPE` 出口临时编号（317 处），跑整文件 pin：

- 第一次：`CALL-SHAPE-P040` → `while_bytes_at_rhs_packed`（`parser.sico:3937`），判定 `sbi_comma2` 不是逗号。
- 修法后再次编号：`CALL-SHAPE-P162` → `gw_text_list_binary_packed`（`parser.sico:8242`），判定 `gla_comma` 不是逗号。

两次编号后均完整恢复源码，`sha256` 与备份一致、编号残留 0、`git diff --check` 净。

对应源码中的两处真实调用：

```
compiler_lexer.sico:393
  let next = sico.bytes.at(src, add(start, U64.literal(1)), I64.literal(-1))

compiler_lexer.sico:448
  return sico.text.join(append_token(out, "Eof", size, size, src), "")
```

共同形状：**intrinsic 的某个实参位置是一个嵌套用户调用，而 lowering 假设该位置是单个 token**（变量名/参数名/字面量）。第一个实参后直接取 `+1` 当逗号，遇到 `name(` 就判 CALL-SHAPE。

## 3. 修法

两处都改为"先按括号配对切出实参边界，再交给已有的表达式通道"，不新增 lowering 逻辑：

### 3.1 `while_bytes_at_rhs_packed`（`bytes.at` 的 cursor 位置）

- 逗号判定失败时，若 `cursor` 的下一个 token 是 `(`，用 `matching_close` 求实参结束，重定位 `comma2`/`default`，并置 `sbi_cursor_is_expr`。
- cursor 的类型检查块整体让位给 `sbi_cursor_is_expr` 分支（不再要求 cursor 是局部或参数名）。
- 求值复用 `construct_expression_parts`（返回 `count\nvalue\njson`）：
  - `sbi_cursor_expr_count` / `sbi_cursor_value` / `sbi_cursor_json` 直接取自该 pack；
  - `sbi_default_result = base + expr_count`，`sbi_result = default_result + 1`；
  - 总指令数 `sbi_count = 2 + expr_count`。
- 指令拼接与计数统一由 `sbi_cursor_prefixed` 决定，取代原先"是否 param"的二分。

### 3.2 `gw_text_list_binary_packed`（`text.join` / `list.append` 的 list 位置）

- `gla_comma` 判定失败时，若 list 实参是 `name(`，用 `matching_close` 求结束，重定位 `gla_comma`/`gla_text_idx`。
- 其余保持不变：list 段本来就交给 `gw_rhs_packed` 求值（`gla_list_idx..gla_comma`），现在该区间可以包含完整调用表达式。

两处均为受约束分支：括号不配对、缺少逗号、类型不符仍按原错误码拒绝。

## 4. 结果

- `compiler_lexer.sico` 整文件 pin 由 `RunOutcome::Domain("CALL-SHAPE")` 变为 **`Output`，且与 Rust oracle 逐字节相等**（122,623 B）。
- 整文件 pin 8/8 全绿（其余 6 个文件维持各自原有的 typed refusal，未被本步影响）。
- 投影族回归 3/3 绿。
- 账本站点 503 → **505**（本步新增两个 `match`），脏组 **47/126**，增量重冻结结果见 §5。

## 5. 账本增量重冻结

按 STEP-0690/0691 路径，不跑全量：

- 干跑判脏：`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_DIRTY_DRY_RUN=1` → **47 of 126 groups dirty（3.39 s）**。
- 脏组并行测量：`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_PARALLEL=4` → **1 passed / 0 failed / 312 filtered，1,476.04 s**（47 组）。
- `census --update` = `LEDGER_WRITTEN sites=505 pending=0 measured=47 adopted_legacy=0`；`census --check` = `LEDGER_CURRENT sites=505 groups=126 epoch=sico-m22-match-harness-v1`。
- 重复干跑 = **0 of 126 dirty**（账本已新鲜）。
- `verify.ps1 -Scope match` = `VERIFY_OK`，`-Scope docs` = `VERIFY_OK`。

**站点数同步（防漂移常量）**：`EXPECTED_SITES` 503 → **505**，固件两处 `assert_eq!(sites, …)` 与三处失败文案同步。按函数聚合对比旧账本，站点数变化只发生在 `while_bytes_at_rhs_packed`（2 → 4，即本步新增的两个 `match`），其余 125 组函数计数零变化——这证明 +2 是改动的直接后果，不是枚举漂移。

## 6. 诚实收窄

- **未落地最小夹具**。先尝试构造 `bytes.at(src, step(...), default)` + `join(tag(...), "")` 的最小源，实测走的是 `main` 的直线路径（返回 `EXPRESSION`），未命中 general-while 路径；改成含 `while` 的形状后又在 `set` 语境落到另一出口（`CALL-SHAPE`）。判定继续试探路径分派的成本高于收益，故以整文件 pin 作为证据面：该 pin 修法前是 `CALL-SHAPE`、修法后逐字节相等，本身就是强归因。**这是本步的证据级别收窄，需在门复审时知悉。**
- 本步只推进了 `compiler_lexer.sico` 一个文件；`compiler_parser` / `codegen` / `parser_driver` 的前沿未动，三个跨模块 `CALL-TARGET` 明确不在单文件路径能力内。
- 未运行全量 296 用例；账本按脏组增量重冻结，未重跑 126 组全量。
- 未翻任何门（M22 overall 仍 NO-GO：门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO）；未改冻结语料、七门、ADR-0015；未 commit/push。
