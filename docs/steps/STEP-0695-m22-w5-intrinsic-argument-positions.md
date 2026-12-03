# STEP-0695 — M22 W5-2e：内建调用占据整个实参位置

> status: implementation + non-ledger suite green + incremental ledger re-freeze（不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-02 · evidence: `internal-fixture`

## 1. Objective

让「内建调用占满一个实参位置」这种形状不再被 `ERR:E-SH-IR-CALL-ARGUMENT` 拒绝，而由该内建已有的降级通道原样发射。目标形状三类：

- `f(sico.text.concat(a, b))` —— 内建 concat 作为用户调用实参；
- `sico.text.concat(a, sico.text.join(xs, ""))` —— join 作为 concat 实参；
- `f(sico.list.length(xs))` —— 列表长度内建作为用户调用实参。

这是 `codegen.sico` 整文件 pin 的真实前沿（`cg_transport_core_hex:103-108` 与 `cg_section_hex` 的三处调用）。

## 2. Context and evidence

- STEP-0694 之后 `codegen.sico` 整文件 pin 的身份是 `CALL-ARGUMENT`，注释指向 `cg_transport_core_hex` 的嵌套 `sico.text.concat`。
- 编号实证（临时把 `selfhost/parser.sico` 全部 **100** 处 `ERR:E-SH-IR-CALL-ARGUMENT` 编号为 `…-P001…P100`，跑整文件 pin 后完整恢复）：
  - 首轮报告 **`P057`**，位于 `stc_call_operand_packed`（`parser.sico:12700`）的兜底出口；
  - 原子探针（在出口临时拼入实参首两词）显示实参为 `sico` + `.`，即 `sico.text.concat(...)`。
- 补上 concat 委托后再次编号：出口前移到 **`Q058`**（同一函数的 else 分支），探针显示新的实参是 `sico.list.length(...)`（`cg_leb_hex(sico.list.length(entries))`，`codegen.sico:279/283/291`）。
- 补上 list.length 委托后，`CALL-ARGUMENT` 全部让位，前沿前移到 **`EXPRESSION`**。

## 3. Scope

只改 `selfhost/parser.sico`（新增 1 个辅助函数 + 2 处委托 + 1 处 if 链 return 委托 + 1 处 id 推进修正）与 `runner/sico-runner/tests/selfhost_compiler.rs`（1 处 pin 身份与注释）。不改 Rust oracle、语言规范、冻结语料、fuel/内存限额、七门或 ADR-0015。

## 4. Options and decision

- 选项 A：为每个内建在 `stc_call_operand_packed` 里各写一段内联分支（STEP-0694 做法）——**不采用**：`text.concat` 一段就有 30 行，join / list.length 再各一段会让该函数继续膨胀，且第二处调用点（concat 的实参分派）需要重复同样代码。
- 选项 B：把实参整体交给 `straight_environment_expression_pack` ——**不采用**：它只覆盖 param/local/用户调用/`text.length`/`text.concat`，对 `list.length`、`join` 会退化成 `CALL-ARGUMENT`，等于把问题挪走。
- 选项 C（采用）：抽一个 `stc_intrinsic_argument_packed`，把「实参位置上的内建调用」统一降级成调用方需要的 `advance\nvalue\ninstr` 三元组，内部按名字分派到各自既有的降级函数（`straight_text_concat_packed` / `straight_intrinsic_call_packed` / `gw_intrinsic_call_packed`）。两个调用点都只做一次委托，未识别的内建仍返回空串让调用方保留原拒绝。

## 5. Changes

- `selfhost/parser.sico` 新增 `stc_intrinsic_argument_packed(words, src, name_idx, expr_start, receiver_idx, arg_idx, arg_end, mode, local_names, local_kinds, local_values, parameter_count, base)`：
  - 只在「实参首词后紧跟 `.`」且「五词之后是 `(`」且「配对右括号正好落在实参末尾」时接管，否则返回 `""`；
  - `text.concat` → `straight_text_concat_packed`（把 `parts[3]` 的内层指令与 `parts[4]` 的调用按需用 `,` 拼成一段）；
  - `text.join` → `straight_intrinsic_call_packed`（实参 kind 表 `List[Text]`、`Text`）；
  - `list.length` → `gw_intrinsic_call_packed`（未标注元素类型的普通形式，名字保持 `sico.list.length`）。
- `stc_call_operand_packed`（`parser.sico:12699` 附近）：原 `CALL-ARGUMENT` 兜底改为委托上述 helper；空串仍映射为原错误码。
- `straight_text_concat_packed` 的实参兜底（`parser.sico:11661` 附近）：同样委托，使 concat 内嵌 join 可行。
- `control_if_function_ir` 的多词 return（`swr_multi`）：由「只当定长字面量」改为委托 `fixed_literal_or_delegated_packed`，从而支持 `return sico.u64.to_text(x)` 这类 return 位置的表达式；同时把 `sif_next` 的推进从固定的 `+1` 改为按 `swr_count` 推进，避免多指令返回时 value id 不连续（单指令情形与旧行为等价）。

## 6. Validation

- 整文件 pin：8/8 通过。`codegen.sico` 身份由 `CALL-ARGUMENT` 前移到 `EXPRESSION`。
- 除账本用例外的全套 `selfhost_compiler`：**297 passed / 0 failed / 15 ignored（378.21 s，1 filtered = 账本用例）**。
- 账本：`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_DIRTY_DRY_RUN=1` → **49 of 126 groups dirty（3.47 s）**；脏组并行测量与 `census --update` / `--check` / `-Scope match` / `-Scope docs` 结果见 §7。
- 探针全部移除：`parser.sico` 无 `-P###` / `-Q###` / `-S###` / `-T###` / `SITE-` / `FN:` 残留，`git diff --check` 干净。

## 7. Ledger and guards

- 脏组干跑：**49 of 126 groups dirty（3.47 s）**；并行测量 `SICO_M22_MATCH_PARALLEL=4` → **1 passed，1,326.07 s（整条命令 1,329 s）**。
- `census --update` 首次报告 `expected=505 actual=507`：新增两站全部来自本次改动，按函数聚合确认只有 `control_if_function_ir` 12→13（新增 `match U64.checked_add(sif_next, swr_count)`）与 `stc_intrinsic_argument_packed` 0→1（新函数内的 `match U64.checked_add(sia_close_off, 1)`）。同步 `EXPECTED_SITES` 到 507 后重冻结。
- 首轮更新后 `--check` 报 `LEDGER_STALE`：新函数自成一组，未在上一轮脏集内。再干跑 **1 of 127 groups dirty**，测量 **98.33 s**，`--update` = `measured=1 pending=0`。
- `census --check` = **`LEDGER_CURRENT sites=507 groups=127 epoch=sico-m22-match-harness-v1`**；重复干跑 **0 of 127 groups dirty（nothing to measure）**。
- `verify.ps1 -Scope match` = `VERIFY_OK`（`LEDGER_CURRENT sites=507 groups=127`）。

## 8. Next frontier

下一个前沿是 `cg_hex_digit`（`codegen.sico:16-42`）**自身的形状**：`control_if_function_ir` 只支持「if/else 两支都 return」的表达式形式，遇到无 `else` 的守卫式早退（`if cond: return ...; end if`）会在 `parser.sico:16480` 处返回普通 `EXPRESSION`。

这一条不是单点缺口：`codegen.sico` 的 313 个函数里绝大多数都用守卫早退写，所以早退 if 的降级（需要块 + 跳转或等价的控制流形状）是整文件推进的前置条件，应单独开 STEP。

## 9. Method notes (recorded so the next STEP does not repeat them)

- **截断式二分对内建降级不成立**：把 `codegen.sico` 按 `function` 前缀截断后再跑，前 10–12 个函数会整体通过、第 13 个回到 `CALL-ARGUMENT`，与整文件跑出的 `EXPRESSION@cg_hex_digit` 不一致。原因是函数级降级按 `let`/`set`/`if`/`match` 计数选策略（`parser.sico:29873-29960`），截断改变了整文件的策略选择。**结论：定位前沿仍以整文件 + 出口编号为准，截断只能用于粗筛。**
- **不要在 `parser.sico` 里改辅助函数签名做探针**：`selfhost` 是一个链接单元，`compiler.sico` 等模块按旧实参数调用，改签名会让宿主 `sico build` 直接报 `unsupported call arity`，测不到 guest 行为。改错误文案（仍以 `ERR:` 开头）是安全的探针手段。
