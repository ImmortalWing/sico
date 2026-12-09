# STEP-0710 — M22 W5-15：`sico.text.char_at` 返回 `Result` 的 match 主体

日期：2026-12-09。承接 [STEP-0709](./STEP-0709-m22-w5-infix-less-than-and-match-sico-subject.md) §6 的移交：整文件 `codegen.sico` 的 typed 拒绝前沿停在 `cg_b_json_quote`（#305，`CALL-TYPE`，parser.sico:19350 `gca_subject_kind`）。本轮关闭该出口，前沿推进到 `general_while_function_ir` 的 `return_expression_start` 守卫（`RANGE`）。

## 1. 靶点实证

STEP-0709 §6 登记的下一个前沿是 `match sico.text.char_at(text, cbq_index):`（codegen.sico:10586）。本轮沿用编号探针：把 `ERR:E-SH-IR-CALL-TYPE` 的 214 处返回逐点编号 `#N` 后重跑整文件探针，唯一出口为 **parser.sico:19350**（`gca_subject_kind`），与 STEP-0709 §3 的移交单一致。

**根因**：`gw_match_open_pack`（21675）只识别标量 `checked_*` 主体与布尔主体（`match_subject_is_bool_value`，[STEP-0704](./STEP-0704-m22-w5-bool-match-subject-and-value-position-intrinsics.md)）；`sico.text.char_at` 返回 `Result[char]`，不属任何已支持主体，落入 `gw_checked_add_subject_packed`（19788），`gca_subject_kind`（19343）以主体 `sico` 拒绝（非 `I64`/`U64`）。

## 2. 修法（产品源仅 `selfhost/parser.sico`）

1. `gw_match_open_pack` 增加 `let gmo_is_char_at = is_intrinsic_path(words, gmo_subject, "text", "char_at")`（21700 行）。
2. 检测链在 `list_get` 与 `checked` 分支之间插入 `if gmo_is_char_at: let gmo_char_at_ok = ... else: ... end if`（21756 行；补了缺失的 `end if` 使 if/end if 平衡）。
3. packer 分派增加优先分支 `if gmo_is_char_at: set gmo_pack = gw_char_at_subject_packed(...)`（21829 行）。
4. `gmo_ok_ty` 增加 `if gmo_is_char_at: set gmo_ok_ty = "string"`（21937 行）。
5. 新增函数 `gw_char_at_subject_packed`（22048–22197，插在 `gw_match_open_pack` 与 `gw_starts_with_condition_packed` 之间）：解析 `sico.text.char_at(text, idx)`，operand 支持参数（直接寄存器）/cell（`read_local`）/`u64` 字面量（`const`），result 类型 `{"kind":"result","data":{"ok":{"kind":"string"},"error":{"kind":"named","data":"NumericError"}}}`，返回 `value\ncount\npieces`，尾部以 `checked_add(base, count) - 1` 计算 value。

未改 Rust oracle、冻结语料、fuel/内存限额或 IR schema；`selfhost/codegen.sico` 本轮零改动（单写约束）。

## 3. 前沿逐段实证

| 时刻 | 整文件首个拒绝 | 出口 |
|---|---|---|
| 修前 | `cg_b_json_quote`（#305） | `CALL-TYPE`（parser.sico:19350，`gca_subject_kind`） |
| 修后 | `general_while_function_ir` | **`RANGE`**（parser.sico:24893 的 `return_expression_start` 守卫，RANGE 返回在 24895） |

触发形状：`cg_b_json_quote`（codegen.sico:10581）的 `match sico.text.char_at(text, cbq_index):`（codegen.sico:10586）。

**诚实判读**：修后前沿是 **预存潜在 bug，被 char_at CALL-TYPE 掩盖**——`cg_b_json_quote` 有 `while`，走 `general_while_function_ir`，其 match 主体先失败（CALL-TYPE），故 return 处理从未到达；char_at 修好后继续走到 return 处触发 `RANGE`。**非本轮引入**；且该出口对源码长度脆弱（编号改动 `source_len` 后出口在 24895↔31881 间漂移），但错误**类型**稳定。证据：char_at 夹具逐字节相等证明 char_at match 本身已完全 LOWERED；`RANGE` 来自未改动的 `general_while_function_ir`。

## 4. 新增夹具

新增 `sico_compiler_lowers_char_at_match_subject_byte_exactly`：真实 `cg_next` + 桩 `cg_b_ctrl_escape`（`return "\u0000"`）+ `cg_b_json_quote`（含 `match sico.text.char_at(text, cbq_index)`，concat 用 4 反斜杠变体）。**定向跑 = ok**，`bytes_equal=true`（12521 字节）。注：用真实 `cg_b_ctrl_escape` 体或真实 `"\\\\\\\\"`（8 反斜杠）会使 oracle 拒绝该隔离夹具，故夹具用 4 反斜杠变体——不影响 char_at match 覆盖。

整文件 pin `sico_compiler_lowers_full_codegen_sico_byte_exactly` 的断言由 `CALL-TYPE` 更新为 `ERR:E-SH-IR-RANGE`，注释记录两段前沿与 RANGE 脆弱性。

## 5. 验证

- 定向 pin：`sico_compiler_lowers_full_codegen_sico_byte_exactly` **1 passed / 0 failed**（断言整文件为 `RANGE`）。
- 定向夹具：`char_at_match_subject_byte_exactly` **1 passed / 0 failed**（`bytes_equal=true`）。
- 回归：`map_get_match_subject_in_while_body`、`a_slice_subject_with_a_user_call_offset`、`gw_list_get_match_subjects` **3 passed / 0 failed**。
- 全量 `selfhost_compiler`（跳过账本全量测量、组件轴全量、arena 三个重型）：**313 passed / 0 failed / 17 ignored / 3 filtered**（重测后同数）。

## 6. 未做与风险

- 整文件 `codegen.sico` 尚未 byte-exact；下一前沿为 `general_while_function_ir` 的 `return_expression_start` 守卫（`RANGE`），属预存缺陷，需另开 STEP 处理。
- `scalar_ir` 252 locals 预存红项（`selfhost_local_bounds` 守卫 ≤248）**未放宽、未修**（[STEP-0707](./STEP-0707-m25-gate3-gate6-verification.md) §5 已登记为 HEAD 即存在的未闭合债务）。
- 未改冻结语料、未上调 fuel/内存、未翻门（M22 overall 仍 NO-GO）、未 commit/push。

## 7. 收口数据

- 账本：542 → **546 站**、组 135 → **136**；`EXPECTED_SITES` 与固件两处计数断言同步 542→546。脏组 **3/136**（`gw_match_open_pack`、`gw_char_at_subject_packed`、`general_while_function_ir`——后两者分别因新增函数与闭包含新函数而脏），`DIRTY_ONLY=1 PARALLEL=4` 测量 **191.01 s**，`--update` = `measured=3 pending=0`、`--check` = **`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`**；`every_match_site_is_measured_on_the_component_axis` **1 passed / 0 failed**。
- `git diff --check` = OK；`verify.ps1 -Scope docs` = `VERIFY_OK`；`census --check` 直跑 = `LEDGER_CURRENT`（`verify.ps1 -Scope match` 因 `python` 不在 PATH 报错，底层直跑替代）。
