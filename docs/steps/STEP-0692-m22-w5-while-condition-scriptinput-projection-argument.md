# STEP-0692 — M22 W5-2d：while 条件中用户调用的 ScriptInput 字段投影实参

> status: implementation + local verification + incremental ledger re-freeze complete（不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-02 · evidence: `internal-fixture`

## 1. Objective

让 `ScriptInput` 参数的字段投影（`input.arguments` / `input.stdin`）作为**while 条件内用户调用**的实参时，不再被 `ERR:E-SH-IR-CALL-TYPE` 拒绝，而是发出 `project` 指令并把实参 kind 改为字段类型。这是 STEP-0688 直线环境路由修法之后，`compiler.sico` 整文件 pin 的真实下一前沿。

## 2. Context and evidence

- STEP-0688 关闭了 `straight_environment_call_arguments_packed` 的同类缺口，但整文件 `compiler.sico` pin 仍为 `CALL-TYPE`。STEP-0688 §8 已预告 `while_call_rhs_packed` 路由未覆盖；本步把它从预告变为实测。
- 编号实证（临时把 `selfhost/parser.sico` 全部 **203** 处 `ERR:E-SH-IR-CALL-TYPE` 编号为 `…CALL-TYPE-P001…P203`，跑整文件 pin 后完整恢复，sha256 一致、grep 残留 0）：
  - `compiler.sico` 报告 **`CALL-TYPE-P009`**；
  - `P009` 位于 `parser.sico:3058` 的 **`while_call_rhs_packed`** 实参 kind 比对，正是 STEP-0686 注释曾写过、STEP-0688 对*小夹具*证伪过的位置。两次结论并不冲突：小夹具走直线环境路由（P172），整文件走到 while 路由（P009）。本步按整文件为准更正归属。
- 根因：`while_call_rhs_packed` 在取到实参首词 `input` 后走 `binding_parameter_index` 分支，回传 `{"kind":"named","data":"ScriptInput"}`，没有识别后续 `.` 字段投影，因而与形参 `List[Text]` / `Bytes` 不符。
- 修法后再次编号实证（临时编号全部 **53** 处 `ERR:E-SH-IR-CALL-TARGET`，跑整文件 pin 后完整恢复）：`compiler.sico` 报告 **`CALL-TARGET-P012`**，位于 `construct_user_call_parts`（`parser.sico:14158`）的 `function_declaration_index` 失败，即限定名模块调用的新前沿（属 G1 跨模块链接单元，另开 STEP）。

## 3. Scope

只改 `selfhost/parser.sico`（1 处插入 19 行）与 `runner/sico-runner/tests/selfhost_compiler.rs`（1 条新测试 + 1 处 pin 身份/注释更正）。不改 Rust oracle、语言规范、冻结语料、fuel/内存限额、七门或 ADR-0015。

## 4. Options and decision

- 选项 A：只在 `straight_environment_call_arguments_packed` 补投影（STEP-0688 已做）——**不采用**：整文件前沿不走该路由。
- 选项 B：把 `binding_parameter_kind` 对 `ScriptInput` 一律改成字段类型——**不采用**：会污染所有普通参数读取路径，且无法知道读的是哪个字段。
- 选项 C（采用）：在 `while_call_rhs_packed` 实参分派结束、kind 比对之前，插入受约束委托臂：只在「实参首词后紧跟 `.`」且「首词是 `ScriptInput` 形参」时调用既有 `gw_chain_field_argument_packed`，把 4 行 pack 拆回 `scl_arg_value / scl_arg_kind / scl_arg_instr / scl_advance`，并按投影跨度设置 `scl_width_override`。其它形状完全走原路径。

## 5. Changes

- `selfhost/parser.sico`（`while_call_rhs_packed`，插入在实参分派与 `let scl_seg_width` 之间）：
  - 以 `scl_seg_offset`（实参 token 的源码偏移，而非调用接收者偏移）调用 `gw_chain_field_argument_packed`；
  - helper 返回 `ERR:` 原样透传，不静默回退；
  - `scl_width_override = scl_seg_end - scl_seg_start`，使 `input . arguments` 的 3-token 跨度通过后续 `scl_after_value == scl_seg_end` 检查。
- `runner/sico-runner/tests/selfhost_compiler.rs`：
  - 新增 `while_condition_scriptinput_projection_argument_lowers_to_project`：while 条件里的 `count_words(input.arguments)`，断言 guest `Output`、IR 含 `"op":"project"` 与 `"field":"arguments"`、Rust `verify` 无错、`canonical_json` 重序列化逐字节相等；反例换成 `input.stdin` 仍为 `CALL-TYPE`。
  - `sico_compiler_lowers_full_compiler_sico_byte_exactly` 的 pin 身份由 `CALL-TYPE` 前移到 `CALL-TARGET`，注释写入编号实证与 `construct_user_call_parts:14158` 新前沿。

## 6. Validation

- 新测试修法前：`1 failed`，实际 `ERR:E-SH-IR-CALL-TYPE`（归因实证）；修法后：**1 passed / 0 failed**。
- `cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1` → **8 passed / 0 failed / 305 filtered**（7 个原 pin + `formatter.sico` 回归守卫；`compiler.sico` 新身份 `CALL-TARGET` 已纳入）。
- `cargo test --test selfhost_compiler projection_argument_lowers_to_project -- --test-threads=1` → **3 passed / 0 failed / 310 filtered**（STEP-0686/0688 两条旧测试无回归）。
- 账本：中部插入 19 行且调用图变化，`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_DIRTY_DRY_RUN=1` 实测 **46/126 组脏（4.00 s）**；`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_PARALLEL=4` 测量 **1 passed / 0 failed / 312 filtered，1,379.15 s**（整条 23 m 1 s），`census --update` = `LEDGER_WRITTEN sites=503 pending=0 measured=46 adopted_legacy=0`，`census --check` = `LEDGER_CURRENT sites=503 groups=126 epoch=sico-m22-match-harness-v1`，`tools/verify.ps1 -Scope match` = `VERIFY_OK`。未跑权威全量（epoch 未变，按 STEP-0690 继承判据）。
- `git diff --check` 净；两个编号探针均已完整恢复（sha256 与备份一致，`CALL-TYPE-P` / `CALL-TARGET-P` 残留 0）。

## 7. Metrics

`parser.sico` 中部 +19 行；新测试 +84 行；匹配站点集合仍为 503，站点行号与 46 组闭包 digest 因插入和调用图变化而漂移，按 STEP-0690 增量路径重冻结，不跑权威全量。无性能面改动（委托臂只在已判定为 `ScriptInput` 字段投影的 while 实参上执行）。

## 8. Risks and follow-ups

- 新前沿是 `construct_user_call_parts:14158` 的限定名模块调用解析失败，属 G1 跨模块链接单元；本步不越界处理，另开 STEP。
- 仍无 Rust oracle 字节差分（`lower_core` 不支持 `main` 字段投影），证据级别 `internal-fixture`；升级为 `external-fixture` 属 oracle 能力缺口。
- 未翻任何门（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO 不变），M22 overall 仍 NO-GO；未改冻结语料/七门/ADR-0015，未 commit/push。
