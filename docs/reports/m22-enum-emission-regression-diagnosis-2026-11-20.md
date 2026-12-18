# M22 selfhost enum 发射改动：回归诊断与收口（2026-11-20）

> - 性质：只读诊断 + 字节级实证 + 本地收口；**未提交、未 push、未翻任何门**
> - 关联根因：RFC-0058 §R.7（commit `028e558`）—— HEAD 基线 55 个 `selfhost_compiler` 红 = guest 不发射 batch4 `"enums"` IR 段
> - 原始诊断备份：`target/tmp/m22-enum-backup/`（4 个 M22 核心文件的改动前副本）

## 1. 结论先行

1. 这批改动**成功修复了 R.7 的 55 个 enum 红**：全量 `selfhost_compiler` 由 HEAD 的 55 failed 变为 **180 passed / 11 failed / 8 ignored**。两条铁证测试逐字节转绿（`sico_compiler_lowers_the_scan_ident_region_byte_exactly`、`sico_compiler_lowers_the_host_call_in_a_straight_line_body_byte_exactly`）。
2. 它同时引入 **11 个新回归**（均不在 R.7 的 55 红名单内；R.7 报告明确 HEAD 恰好 55 红且名单不含它们，故高置信度为本次引入）。
3. 11 个回归已全部收口。根因并非最初的「新函数体形状降不下」，而是**三个互相独立的成因**：
   - **4 个 E2031**：4 个 `*_closure_byte_exactly` 测试手工维护的传递闭包 base 清单漏补新增 helper；
   - **6 个 E-SH-IR-STATEMENT**：补丁新增的 **32 行 `//` 注释**让 guest 前端降级失败（反引号/特殊文本尤其敏感）——这是缩小法实证后的真正根因，不是嵌套 match；
   - **1 个 E-SH-IR-RETURN-COUNT**：`construct_user_call_parts` 末尾缺独立兜底 `return`；同时账本因新增 6 个 `match U64.checked_add` 站点而漂移。
4. 最终修复：**删除全部 32 行新增注释 + 补兜底 return + 补 4 份闭包清单 + 账本 406→412 重冻结**。未改任何 M22 门状态。

## 2. 11 个回归的分类（实测）

| 类别 | 数量 | 测试 | 根因 / 处置 |
|---|---|---|---|
| E2031 unresolved | 4 | `argument_instruction_count` / `argument_instructions` / `checked_arithmetic_match_ir` / `while_call_rhs_packed` 的 `*_closure_byte_exactly` | 手工 base 清单漏补；`target/tmp/m22_closure_check.py` 算出精确缺失集 2/22/19/12 个函数，逐一补入 |
| E-SH-IR-STATEMENT | 6 | `gw_find_code_text` / `gw_text_length_rhs` / `parser_rearranged_function_subsets` / `step0532_parser_functions` / `emits_the_module_ir_split_across_both_channels` / `guest_arena_accommodates_full_parser_selfhost_input` | 新增 32 行 `//` 注释触发；删除后 6 个全部消失 |
| E-SH-IR-RETURN-COUNT | 与上面 6 个共用测试 | 同一组大闭包测试 | 删注释后残余 8 个函数报此错，`construct_user_call_parts` 末尾补 `return "ERR:E-SH-IR-CALL-SHAPE"` 后转绿 |
| 账本漂移 | 1 | `sico_compiler_reproduces_the_frozen_match_site_ledger` | `parser.sico` 行数变化 + 新增 6 个 checked_add 站点 → census 重算 412、站点数断言 406→412 |

## 3. 根因缩小法实证

### 3.1 最初假设（已推翻）：`construct_user_call_parts` 函数体形状

用临时诊断测试 `zz_diagnose_enum_patch_functions`（对 8 个新/改动函数逐个跑 `parser_closure_source(fn)` → `run_guest`）：

- `enums_table_json` → OK（36071 B）；`payload_type_json` → OK（98489 B）
- `construct_user_call_parts` / `straight_environment_operand_pack` / `straight_environment_fixed_operands_packed` / `construct_intrinsic_parts` / `construct_expression_parts` / `argument_region_instruction_count` → E-SH-IR-STATEMENT

把 `construct_user_call_parts` 换成同签名极简 stub 后，它和 `construct_intrinsic_parts` / `construct_expression_parts` 三者转绿 ⇒ 曾据此判定「函数体形状」是根因，并在 `target/tmp/gen_variant*.py` 中做了 stub / front / outer_match / nested_const / flat_nested_matches 五个变体。

**但扁平化嵌套 match 仍失败**，说明这条线索不完整。

### 3.2 真正根因 A：32 行新增注释

对照实验：

- 恢复 HEAD 版 `fixed_operation_operand_width`（4 层 `next_index` + **无注释**）→ 绿；
- 改为 5 层 `next_index` + **无注释** → 绿；
- 5 层 + **保留注释** → E-SH-IR-STATEMENT。

⇒ 5 层代码本身正确，**新增注释**才是 STATEMENT 的根因。删除补丁新加的 32 行 `//` 注释后，6 个 STATEMENT 红全部消失。

### 3.3 真正根因 B：缺兜底 return

删注释后仍有 8 个函数报 `E-SH-IR-RETURN-COUNT`。给 `construct_user_call_parts` 末尾补：

```sico
  end match
  return "ERR:E-SH-IR-CALL-SHAPE"
end function
```

⇒ 所有 16 个此前失败函数转绿。`scalar_ir` 仅余 `Trap("malformed result: stdout exceeds 8 MiB")`，属大闭包注入通道限制，非前端降级失败。

## 4. 收口改动清单

| 文件 | 改动 |
|---|---|
| `selfhost/parser.sico` | 删除 32 行新增注释；`construct_user_call_parts` 末尾补兜底 return |
| `runner/sico-runner/tests/selfhost_compiler.rs` | 删除所有 `zz_diag` 临时诊断测试；4 个 base 清单补入缺失函数（+2/+22/+19/+12）；账本站点数断言与文案 406→412 |
| `tools/census-m22-match-sites.py` | `EXPECTED_SITES = 412`；rule 文本补「+6 2026-11-20 enum-emission routes」；历史注释保留 STEP-0627 = 406 |
| `selfhost/match-component-coverage-v1.json` | census 重算 412 站点，新增 6 个 pending 站点待实测合并 |

新增 6 个 pending 站点（功能归属）：

- `argument_instruction_count`（1）
- `construct_user_call_parts`（1）
- `straight_environment_operand_pack`（2）
- `straight_environment_fixed_operands_packed`（2）

## 5. 验证结果

- 排除账本固件的全量 `selfhost_compiler`：**189 passed / 1 failed / 8 ignored**（唯一 failed = 6 个 pending digest，非回归）。
- 账本固件全量实测 100 组（4670.71 s）→ `census --update` ⇒ `LEDGER_WRITTEN sites=412 pending=0`；`--check` ⇒ `LEDGER_CURRENT sites=412`。
- `every_match_site_is_measured_on_the_component_axis` 合并后单独复跑 **1/1 绿**。
- **含账本的完整 `selfhost_compiler` 复跑：`191 passed; 0 failed; 8 ignored`，`exit=0`（4639.84 s）** ⇒ R.7 的 55 红与本批 11 个回归全部转绿。结论以 [`STEP-0641`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0641-m22-guest-enum-ir-emission.md) 为准。

## 6. 诚实收窄

- 本片只收口**这 11 个回归**，不触碰 R.7 之外的 M22 门判据；**M22 overall 仍 NO-GO**。
- 新增 6 个站点中 5 个 verdict 为 `FuelExhausted`（组件轴仍受燃料墙，非 IR 不等价）；未上调任何限额、未翻门。
- 未 commit / push；未改任何 M5/Desktop Host / STEP-0640 并发文件。
