# STEP-0699 — 守卫链尾部的绑定与前缀语句（`let` / `set` / 入口块）

> status: implementation + oracle byte-exact fixtures + ledger re-freeze complete（2026-12-03；不翻门；未 commit/push）
> milestone: M22 W5-6（`codegen.sico` 前沿）
> 关联: [STEP-0696](./STEP-0696-m22-w5-guard-clause-chains.md)（`guard_chain_function_ir` 首次落地、显式拒绝含 `let` 的函数）、[STEP-0695](./STEP-0695-m22-w5-intrinsic-argument-positions.md)、账本 `selfhost/match-component-coverage-v1.json`

## 1. 前沿

STEP-0696 把 `codegen.sico` 的整文件拒绝锁在「用户调用条件守卫 + 一条 `let` + 最终 `return`」上，并登记了三重原因（`control_if_function_ir` 要求 `I64`/`U64` 条件、`guard_chain_function_ir` 见 `let` 即退、`fixed_guard_chain_ir` 因 arity=2 返回 `SKIP:ARITY`）。

本片拆掉第二重：`guard_chain_function_ir` 现在接受守卫链之外的绑定语句。三个具体形状：

| 形状 | 样例 | 语句归属 |
|---|---|---|
| 守卫之后一条 `let` + 最终 return | `cg_stream_alias_entry_hex`（codegen.sico:259-271） | 尾块（最后一个守卫的 else 链尾） |
| 守卫**之前**一条 `let`，之后五条 `let` + 一条 `set` | `cg_run_body_hex_from_ir`（codegen.sico:747-763） | 前缀 → 入口块 0；尾部 → 尾块 |
| 守卫返回嵌套用户调用（非字面量） | 上面两个函数都有 | 走既有 `gcf_value_packed` 委托 |

## 2. 修法（`selfhost/parser.sico`，`guard_chain_function_ir`）

1. **去掉 `let` 的一票否决**（预扫描只保留 `while`/`match`/`else`），改为在扫描循环里新增 `let` 与 `set` 两个分支。
2. **绑定降级**：`gw_rhs_packed(... base = gcf_next)` → `count/value/kind/pieces`，再发 `write_local_instruction_json(gcf_next + count, cell, value, <语句起点>, <表达式终点>)`；`gcf_next` 推进到 `write_result + 1`。与 `fixed_guard_chain_ir` 的既有写法逐字对齐。
3. **语句归属**：`gcf_n == 0`（还没有守-卫）→ 追加到 `gcf_entry_instr`（入口块 0 的 instructions）；否则 → `gcf_pre_instr`（尾块），并置 `gcf_tail_seen`；此后若再出现 `if` 则放弃接管（中间的语句不属任何块）。
4. **`locals` 数组**：函数 JSON 在 `"effects":[]` 之后按绑定顺序发 `"locals":[{name, ty.kind, range(start,end)}]`，`range` 是**绑定名**的跨度（`word_span_offset` 取 binding token + 名称字节长度），只在有绑定时出现。
5. **`set` 分支**：按名字在 `gcf_names` 里查已有 cell，查不到即放弃接管；命中则写同一个 local 槽位，不新增 `locals` 条目。

两条 instruction 的 `range.start` 都用**语句关键字**（`let`/`set`）的偏移，不是绑定名或 `=` 的偏移——这是第一次跑到 5941 字节处才暴露的差（实际 819 vs oracle 803）。

## 3. 证据（oracle 逐字节）

| 夹具 | 结果 |
|---|---|
| `sico_compiler_lowers_a_guard_chain_with_a_trailing_binding_byte_exactly`（`cg_stream_alias_entry_hex`） | **byte-exact** |
| `sico_compiler_lowers_a_guard_chain_with_trailing_bindings_and_rebinding_byte_exactly`（`cg_run_body_hex_from_ir`） | **byte-exact** |
| STEP-0696 的三条无绑定守卫链夹具 | 仍 **3/3 byte-exact**（无回归） |
| 整文件 pin 族（8 文件 + 7 个 w3b 全等） | **16/16 通过**（`formatter` 仍 byte-exact、`compiler`/`compiler_semantics`/`checker` 仍 `CALL-TARGET`、`codegen` 仍 `EXPRESSION`、`compiler_lexer` 仍 byte-exact） |

## 4. 账本

- `parser.sico` 站点 **511 → 514**（`guard_chain_function_ir` 新增 3 个 `match`），`EXPECTED_SITES` 与固件两处断言同步到 514。
- 脏组干跑：**1 / 129 脏**（只有 `guard_chain_function_ir` 这一组），`SICO_M22_MATCH_PARALLEL=4` 重测 **111.28 s**。
- `--update` → `pending=0`；`--check` = **`LEDGER_CURRENT sites=514 groups=129 epoch=sico-m22-match-harness-v1`**。

## 5. 整文件前沿：形状已不是阻塞点（移交下一片）

`codegen.sico` 整文件**仍是** `ERR:E-SH-IR-EXPRESSION`（pin 未改判），但拒绝点已经不是形状问题：

- 编号实证（150 个 `EXPRESSION` 出口临时加 `-Pnnn`）：整文件命中 `P044` = `control_if_function_ir` 的「条件必须是 `I64`/`U64`」出口；把该出口的消息临时改成带函数名后，命中的是 **`cg_run_body_hex_from_ir`**。
- 但同一个函数的文本：
  - 单独 lower（stub + 函数）→ **byte-exact**；
  - 前置一个无关函数（`spin`，含 `while`）再 lower → **`Output(exit 0)`**，整模块 IR 正常产出。
  ⇒ 剩余阻塞是**上下文相关**的（整模块数百函数的遍历路径），不是缺形状。下一片要在「模��规模」这条线上取证（arena/fuel 记账、按函数前缀二分时的策略切换等）。

**方法记录（两处坑）**：
1. 探针把 guard_chain 的 `return ""` 改成 `ERR:` 会**提前中止**整文件遍历（第一个合法放弃的函数就返回错误），读到的编号属于 `cg_leb_hex`/`cg_hex_byte` 这类本来就不该接管的函数，不能当成前沿证据；要么给探针加函数名闸门，要么只改 `control_if` 这类真正的出口。
2. 用 Python 改写 `selfhost/parser.sico` 时若用默认 `open(..., "w")`，Windows 会把 `\n` 翻成 `\r\n`，整文件变成 CRLF；`tests/selfhost_compiler.rs` 的 `parser_function_text` 按 `"\nend function\n"` 切函数，CRLF 下会 panic（`function type_json ends`）。改写必须 `newline="\n"`，事后用字节计数核 `\r\n == 0`。

## 6. 未做

- 未解决整文件 `codegen.sico` 的上下文拒绝（§5）。
- 未跑 `-Scope core`、未重跑 runner 42 targets 全量。
- 未改冻结语料、未翻门（M22 overall 仍 NO-GO）。
- 证据等级 `internal-fixture`。
