# STEP-0711 — M22：scalar_ir / general_while_function_ir 可变局部单元上限回落到 ≤245

日期：2026-12-09。承接 [STEP-0249](./STEP-0249-m22-local-limit-repair-and-frontier-repin.md) 的提助函数模式（修复 `control_while_function_ir` 256-local 溢出）：`selfhost_local_bounds` 守卫（`busiest + 8 <= MAX_LOCALS_PER_FUNCTION`，即 busiest ≤ 248）在 HEAD 上红——`parser.scalar_ir` 与 `parser.general_while_function_ir` 并列最忙各 **252** locals。本轮把两者降到 ≤248（实得 **245 / 245**），不改编译器行为、不动任何 `MAX_*`/guard、不放宽断言。

## 1. 靶点实证

`runner/sico-runner/tests/selfhost_local_bounds.rs::selfhost_link_unit_stays_inside_ir_verifier_limits` 直跑（HEAD）：

```
busiest function: parser.scalar_ir at 252 locals (limit 256), headroom 4
  parser.general_while_function_ir: 252 locals
  parser.scalar_ir: 252 locals
  parser.control_while_function_ir: 248 locals
```

断言 `busiest + 8 <= 256` 失败（252 + 8 > 256）。两函数都是长直排 while/if/match 串行扫描器（scalar_ir ~1230 行、general_while ~1690 行），无天然小闭环子块可整体搬走。

**模型事实（实证修正）**：`function.locals` 在本仓库的 general-CFG 降级（`lower_general`）下并非「仅 set 重赋值名」——`crates/sico-ir/src/lower/stmt.rs:243-268` 把 general-CFG 函数里的**每个非 `#` 前缀 `let` 都登记为可变 cell**（IR 值按 block 作用域，跨 block/loop 读取必须落 cell）。因此「把 `let x = ... ; set x = ...` 搬进 helper、调用方留 `let x = helper(...)`」**不减少** cell 数——调用方的 `let` 本身仍是一个 cell。**正确做法**：helper 调用必须**内联到消费点**（`if` 条件 / `set` 右值），使调用方不再有中间 `let`。

**Guest 约束（实证修正）**：`selfhost_compiler` 的 `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly` 以字节比对 guest 与 Rust oracle 各自降级整份 `parser.sico` 的模块 IR。guest 前端**拒绝**从 `scalar_ir` 发出的、携带裸 `Text` 实参的用户函数调用（`ERR:E-SH-IR-CALL-TYPE`），使 guest/Rust IR 分叉而该测试转红；`U64` 返回、无裸 `Text` 实参的 helper 调用则被接受。故本轮**不引入**任何 `Text` 形参/返回的新 helper（`scalar_document_json`、`scalar_function_json`、`gw_function_document_json` 均已实证失败后移除）。

## 2. 修法（产品源仅 `selfhost/parser.sico` + 测试注释）

**A. 提助函数 + 内联消费点（scalar_ir）**：新增顶层 `scalar_general_route_count(words, body_from, body_end_word, if_count, match_count) returns U64`（parser.sico:30890，5 参数，纯函数，无裸 `Text` 实参）——整体搬出 `scalar_ir` 的 general-route 扫描（原 `count_until_end_function` while/for、`if_count`/`match_count`、`function_has_boolean_match`/`function_has_list_empty` 六段）。`scalar_ir` 两处消费点改为**内联调用**（无中间 `let`）：

- `if U64.less_than(U64.literal(0), scalar_general_route_count(words, body_from, body_end_word, if_count, match_count)):`（原 31166 块整体替换）
- `if U64.equal(scalar_general_route_count(words, body_from, body_end_word, if_count, match_count), U64.literal(0)):`（原 31346 消费点）

`general_route_count` 的 `let` cell 消失（-1）。helper 纯、被调用两次，结果不变。

**B. 内联单次使用绑定（scalar_ir）**：6 处 `let <X>_end_offset = gw_find_code_text(src, "end function", fn_start)`（record_construct、record_variant、direct_intrinsic、direct_host、direct_list_empty、direct_host_let）均为单次使用，把 `gw_find_code_text(...)` 内联进其唯一使用点（`U64.checked_add(...)` 或 `find_text_from(src, "\n", ...)`），删除该 `let`（各 -1）。

**C. 内联单次使用绑定（general_while_function_ir）**：7 处 `let <A> = next_index(<X>, body_end)`（gein_after、gei_after、gem_after、gew_after、gbc_line、gr_after_line、gce_after）均为「紧随其后作为另一 `let <B> = <A>` 的初值」，把 `next_index(<X>, body_end)` 内联进 `let <B> = ...`，删除该 `let`（各 -1）。

未改 Rust oracle、冻结语料、fuel/内存限额、IR schema、任何 `MAX_*`/guard；`selfhost/codegen.sico` 零改动（单写约束）；断言 `busiest + 8 <= 256` 未放宽。

## 3. 前后 locals 对比

| 函数 | 修前 | 修后 |
|---|---|---|
| `parser.scalar_ir` | 252 | **245** |
| `parser.general_while_function_ir` | 252 | **245** |
| `parser.control_while_function_ir` | 248 | 248（未动，HEAD 即 248） |

`selfhost_local_bounds` 直跑（修后）：

```
busiest function: parser.control_while_function_ir at 248 locals (limit 256), headroom 8
  parser.control_while_function_ir: 248 locals
  parser.general_while_function_ir: 245 locals
  parser.scalar_ir: 245 locals
  parser.straight_cell_function_ir: 235 locals
  parser.checked_arithmetic_set_match_ir: 218 locals
```

busiest 由 252 降到 248（= HEAD 基线 `control_while_function_ir`），`busiest + 8 == 256` 恰好成立，guard 未放宽、余量未透支。

## 4. 新增 / 变更测试

无新增 lowering 夹具（产物为局部单元上限回落，非语言特性）。`selfhost_local_bounds.rs` 注释块新增 STEP-0711 记录（模型事实：general-CFG 下每个非 `#` `let` 都是 cell，故 helper 调用必须内联；guest 拒绝裸 `Text` 实参用户调用）。

## 5. 验证

- 定向：`cargo test --test selfhost_local_bounds`（runner/sico-runner，`$HOME/.cargo/bin/cargo.exe`）→ **1 passed / 0 failed**，busiest 248，headroom 8。
- 回归（行为奇偶）：`cargo test --test selfhost_compiler sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly -- --nocapture` → **ok**（~106s；guest 与 Rust oracle 对整份 `parser.sico` 的模块 IR 字节一致——行为未变）。
- 回归（内存）：`cargo test --test selfhost_compiler sico_guest_arena_accommodates_full_parser_selfhost_input -- --nocapture`（见 §6）。
- `git diff --check` = OK。
- `tools/verify.ps1 -Scope docs` = `VERIFY_OK`（若 `python` 不在 PATH 则直跑 `git diff --check` 替代）。
- `git diff --stat -- selfhost/codegen.sico` = 空（零改动）。

## 6. 未做与诚实判读

- 本轮净减全部来自「消除 `let`」（提助函数内联消费点 + 单次使用绑定内联）。`scalar_general_route_count` 保留了 STEP-0249 提助函数模式（干净、无副作用、无裸 `Text` 实参），但其 cell 减除靠的是消费点内联而非搬移本身。
- 未继续压：`control_while_function_ir` 恰在 248（`busiest + 8 == 256` 边界），后续任何新增 `let` 都会立刻破坏守卫；进一步削减应沿「把 body-scan 内更大闭包整体提出 helper」方向，而非继续加 cell。
- 裸 `Text` 实参/返回的用户 helper 从 `scalar_ir` 调用会被 guest 拒绝（`ERR:E-SH-IR-CALL-TYPE`），这是本轮未采用 Text 型提助函数的原因；`scalar_general_route_count` 之外如需再提函数，应保持 `U64`/`List`/`Bytes` 形参、无裸 `Text`。
- 整文件 `codegen.sico` 尚未 byte-exact（预存 `RANGE` 前沿，见 [STEP-0710](./STEP-0710-m22-w5-char-at-match-result-subject.md) §6）；M22 overall 仍 NO-GO，未翻任何门。
- 未改冻结语料、未上调 fuel/内存、未 commit/push。

## 7. 收口数据

- `git diff --check` = OK；`verify.ps1 -Scope docs` = `VERIFY_OK`（或 `git diff --check` 直跑替代）。
- 变更文件：`selfhost/parser.sico`、`runner/sico-runner/tests/selfhost_local_bounds.rs`（注释）、`docs/steps/STEP-0711-*.md`；`selfhost/codegen.sico` 零 diff。
