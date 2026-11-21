# STEP-0641 — M22 guest 自举编译器补发 canonical IR 的 `enums` 段（R.7 55 红收口 + 11 回归收口）

- 日期：2026-11-20
- 类别：implementation complete locally（**未翻任何 gate、未上调任何限额、未 commit / push**）
- 关联：RFC-0058 §R.7（commit `028e558` 登记的 HEAD 基线 55 红）；诊断报告 [`m22-enum-emission-regression-diagnosis-2026-11-20.md`](../reports/m22-enum-emission-regression-diagnosis-2026-11-20.md)

## 1. 问题

batch4 给 Rust oracle 的 canonical IR 新增了 `"enums":{...}` 段（例：`,"enums":{"ScriptErrorCode":[{"name":"InvalidInput"}]}`），而 guest `selfhost/parser.sico` 不发射该段 ⇒ 55 个 `selfhost_compiler` 逐字节差分红测（R.7）。工作区中的 WIP 补丁补上了发射路径，但引入 11 个新回归。

## 2. 改动

1. **`selfhost/parser.sico`**
   - 新增 `enums_table_json(words: List[Text]) returns Text`：从词流识别 `enum Name:` / `case Variant` / `end enum`，按名称排序后输出 `"enums":{"Name":[{"name":"Variant"},...]}`。
   - `scalar_ir()` 调用该 helper 并把非空结果以 `,"enums":{...}` 追加到 canonical IR 尾部；`records` / `enums` 均空时不加逗号。
   - 新增/修改 lowering helper：`construct_user_call_parts`、`payload_type_json`、`construct_intrinsic_kind`、`construct_expression_kind`、`argument_region_instruction_count`、`straight_environment_operand_pack`、`straight_environment_fixed_operands_packed`、`fixed_operation_operand_width`（intrinsic 开括号偏移 4→5 层 `next_index`）等。
   - **收口修复**：删除补丁引入的 32 行 `//` 注释（guest 前端降级对注释敏感，实测为 6 个 `E-SH-IR-STATEMENT` 的根因）；`construct_user_call_parts` 末尾补兜底 `return "ERR:E-SH-IR-CALL-SHAPE"`（修 `E-SH-IR-RETURN-COUNT`）。

2. **`runner/sico-runner/tests/selfhost_compiler.rs`**
   - 所有受影响的 size pin / expected IR 长度 +54（enums 段字节数）；拒绝面测试改用 bare Bool literal shape 以保留 typed refusal。
   - 4 个 `*_closure_byte_exactly` 的手工 base 清单补入传递闭包缺失函数（+2 / +22 / +19 / +12），修 4 个 E2031。
   - 账本站点数断言与文案 406→412；删除所有临时诊断测试。

3. **`tools/census-m22-match-sites.py` / `selfhost/match-component-coverage-v1.json`**
   - `EXPECTED_SITES = 412`（原 406 + 本批 6 个新 `match U64.checked_add` 站点）；rule 文本登记新增来源。
   - 账本重算为 412 站点，6 个新站点先写 `pending`，再由固件实测报告合并 verdict / digest。

## 3. 验证

- 全量 `selfhost_compiler` **排除账本固件测试**（`--test-threads=1 --skip sico_compiler_reproduces_the_frozen_match_site_ledger`）：**189 passed / 1 failed / 8 ignored**（1 filtered out）。唯一 failed 为 `every_match_site_is_measured_on_the_component_axis`，原因是 6 个新站点尚无 compared-source digest（`MS-064 / MS-221 / MS-342 / MS-343 / MS-344 / MS-345`），属待合并实测数据，不是前端/字节差分回归。
- R.7 的两条铁证测试转绿（见诊断报告 §1）；此前 11 个回归中 4 个 E2031、6 个 STATEMENT、RETURN-COUNT 残余均转绿。
- `python tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=412`。
- 账本固件全量实测（`--exact sico_compiler_reproduces_the_frozen_match_site_ledger`，100 组，4670.71 s）：首轮按预期因旧 digest 失败（`MS-023 ... fixed_operation_operand_width`），但完整写出 `actual.json`；随后 `python tools/census-m22-match-sites.py --update` ⇒ `LEDGER_WRITTEN sites=412 pending=0`，`--check` ⇒ `LEDGER_CURRENT sites=412`。6 个新站点 verdict：`argument_instruction_count` = `ir-equal+component-equal`；其余 5 个 = `ir-equal+component-other:FuelExhausted`（燃料墙，非前端/IR 不等价）。
- 合并后 `every_match_site_is_measured_on_the_component_axis` 单独复跑 **1/1 绿**。
- **完整全量 `selfhost_compiler` 复跑（含账本）= `test result: ok. 191 passed; 0 failed; 8 ignored; 0 measured; 0 filtered out; finished in 4639.84 s`**（`--test-threads=1`，本机 MSVC + repo-local msys2 binutils，`exit=0`）。R.7 的 55 红与本批 11 个回归全部转绿。

## 4. 未做 / 留后续

- 新增的 6 个 `checked_add` match 站点按账本固件实测收口；不改任何门判据。
- 未 commit / push；M22 overall 仍 NO-GO。
- 未触碰并发的 M5 / Desktop Host / STEP-0640 改动面。

## 5. 证据等级

internal-fixture / 本机快照（MSVC + repo-local msys2 binutils）。**未翻任何 M22 出口门。**
