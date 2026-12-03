# STEP-0703 — 调用形状四连：intrinsic 比较右侧、固定二元右侧、直线 cell 宿主调用

> status: implementation + 3 regression fixtures（2026-12-03；不翻门；未 commit/push）
> milestone: M22 W5-10（`codegen.sico` 整文件前沿）
> 关联: [STEP-0702](./STEP-0702-m22-w5-bytes-equal-mirror-and-slice-call-offset.md)、账本 `selfhost/match-component-coverage-v1.json`

## 1. 靶点订正：STEP-0702 §6 的 W5-10 已经不是前沿

STEP-0702 把下一刀写成「match arm 体为守卫（`cgj_member`，`codegen.sico:1223`），出口 `CALL-TARGET`」。本轮先用前缀探针复核（`SICO_M22_PROBE_PREFIX`）：

| 前缀（真实函数数） | 裁决 |
|---|---|
| 80 / 116 | `output(exit=0)` |
| 132 / 200 | `ERR:E-SH-IR-EXPRESSION` |

即守卫链形状已被上一段**已在工作树但未单独登记**的改动闭合；当前真正的前沿已经越过 `cgj_member`，落在 `cgs_project_hex`（第 132 个函数）。该未登记片段还包含 `while_bytes_at_rhs_packed` 的字面量游标路径与 `gw_condition_at_pack` 包装器（把 `bytes.at` 的参数/单元两种来源统一给 `gw_condition_call_packed` 使用），本片把它一并登记，不单独翻门。

本轮按「每修一处只前进到下一个操作数形状」的既有规律连推四次，全部由前缀探针逐段实证。

## 2. 四处缺口与最小修法（`selfhost/parser.sico`）

| # | 缺口 | 形状 / 位置 | 出口 | 修法 |
|---|---|---|---|---|
| A | intrinsic 作左操作数的比较，右侧不接受用户调用 | `codegen.sico:3050` `U64.equal(sico.text.length(cph_result_flat), cgs_mul(cph_count, U64.literal(4)))` | `EXPRESSION`（`chain_condition_packed` 的 `operand_nonparam_kind` 空 kind 出口） | 在 `chain_condition_packed` 的右操作数非 `bytes.at` 分支里先查 `function_declaration_index`，命中则复用 `while_call_rhs_packed` + `call_instruction_json`；未命中保持原路径 |
| B | 固定二元运算的右操作数不接受用户调用 | `codegen.sico:4053` `U64.bit_or(cbi_mask, cgs_instruction_intrinsic_bit(...))` | `GWPACK-OTHER`（`general_while_function_ir` 对 `gw_rhs_packed` 的 `EXPRESSION` 的再解释） | `gwf_r_operand` 增加用户调用打包（同一 `while_call_rhs_packed` 武器）；调用方 `gw_rhs_packed` 的 `gwf_close_idx` 宽度改用调用括号闭合处，否则固定运算的 `)` 校验仍失败 |
| C | 直线 cell 函数（`straight_cell_function_ir`）没有 `sico.text.split_lines` / `sico.list.append` 分支 | `codegen.sico:9101` `cg_b_empty` / `cg_b_pair` | `EXPRESSION`（`fixed_op_name("text")` / `fixed_op_name("list")` 为空） | 两个宿主调用各加一条分支，复用已有的 `gw_single_argument_packed` / `gw_text_list_binary_packed`，写入 `scc_rhs_*` 并置 `scc_host_done` |
| D | 本轮新写的两条调用打包路径把 `emit` 前缀拼成了自身两遍 | 自测发现：`{"result":5,...},,{"result":7,...}`（重复 result id + 空片段），IR 非法 | — | 引入独立的 `*_call_json` 变量，拼接改为 `emit + "," + call_json`；夹具加 `assert!(!ir.contains(",,"))` 钉住这一类错误 |

A 的关键判据：`gw_compare_packed`（非 intrinsic 左操作数）早已有完整的「右侧用户调用」打包；A 只是把它移植到 `chain_condition_packed` 的 intrinsic 左侧路径，**旧参数 / cell / 字面量路径一行未动**。B 同理复用 `gwf_*` 已有的固定二元框架。C 的两个 packer 在 `gw_rhs_packed` 里早已存在，只是直线 cell 路径没有接入。

## 3. 证据

| 夹具 | 覆盖 | 证据级别 |
|---|---|---|
| `sico_compiler_lowers_a_user_call_right_operand_of_an_intrinsic_compare` | A：`text.length(cell)` 右侧用户调用；另断言原参数形态仍走旧路 | internal-fixture（Rust oracle 拒收 Text 参数调用者，无法字节对拍）；断言 `equal_fixed` + `call` + 无 `,,` |
| `sico_compiler_lowers_a_user_call_as_a_fixed_binary_operand_byte_exactly` | B：`while` 内 `U64.bit_or(m, inner(a))` | oracle 逐字节相等（`bytes_equal=true`） |
| `sico_compiler_lowers_straight_cell_split_lines_and_list_append_byte_exactly` | C：`let out = sico.text.split_lines("")` + `set out = sico.list.append(out, a)` | oracle 逐字节相等（`bytes_equal=true`） |

前缀探针的逐段推进：

| 时刻 | 首个拒绝函数 | 出口 |
|---|---|---|
| 修前 | `cgs_project_hex`（#132） | `EXPRESSION` |
| A 后 | `cgs_block_intrinsic_bits`（#158） | `GWPACK-OTHER` |
| B 后 | `cg_b_pair`（#262） | `EXPRESSION` |
| C 后 | `cg_b_not`（#263） | `CALL-TYPE` |

## 4. 整文件前沿与下一片

新卡点 `codegen.sico:9109`：

```sico
function cg_b_not(b: Bool) returns Bool:
  match b:
    case true:
      return false
    case false:
      return true
  end match
end function
```

22 行等价最小片段（`.tmp/boolm.sico`）已实测 `CALL-TYPE`。这是**Bool 参数作 match 主体**的形状，与操作数族无关；W5-11 应从 match 主体分派（而不是从操作数打包器）入手。

另有一处旧 pin 被前段未登记改动推动：`sico_compiler_lowers_nested_slice_match_subject_byte_exactly` 的「给 `sico.bytes.slice` 多塞一个实参」样本，出口从 `CALL-TARGET` 变为 `EXPRESSION`。用前一段源码（本轮改动之前）回放同一夹具仍得到 `EXPRESSION`，故漂移不属于本轮；两处都是类型化拒绝、无降级，断言已就地更正并写明原因。

整文件 `codegen.sico` 的 pin 断言同步改为 `ERR:E-SH-IR-CALL-TYPE`（此前已从 `CALL-SHAPE`→`CALL-TARGET`→`EXPRESSION` 连续漂移，本轮一次性对齐实测）。

## 5. 回归与账本

- 全量 `selfhost_compiler`（跳过账本全量测量、组件轴全量、arena 三个重型测试）：**308 passed / 0 failed / 17 ignored（157.33 s）**。另先跑过一轮 307 passed / 1 failed，唯一失败即被推动的旧 pin；更正断言后复跑全绿。
- 定向复跑 5 条（三条新夹具 + 整文件 pin + 被推动的旧 pin）：**5 passed / 0 failed（34.78 s）**。
- 账本站点 **524 → 537**（组 **134**）：`python tools/census-m22-match-sites.py --check` 由 `CENSUS_MISMATCH expected=524 actual=537` 起，先同步 `EXPECTED_SITES` 与固件五处断言，再以 `census`（无参数）重写结构 = `LEDGER_WRITTEN sites=537 pending=13 measured=33`；随后 `SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_PARALLEL=4` 实测 **55 / 134 组脏**、固件 `1 passed / 0 failed（1,711.66 s）`，`--update` = `measured=55 pending=0 adopted_legacy=0`，`--check` = **`LEDGER_CURRENT sites=537 groups=134 epoch=sico-m22-match-harness-v1`**；`verify.ps1 -Scope docs` 与 `-Scope match` 均 `VERIFY_OK`。
- 未改冻结语料、未翻门（M22 overall 仍 NO-GO）。

## 6. 遗留与下一片

- 账本固件的非增量全量验证（537 组）按 STEP-0643/0646/0649 先例显式推迟；本轮只做增量测量，其自身断言（`SICO_M22_MATCH_DIRTY_ONLY` + 断点续测）通过。
- W5-11 靶点：`match b:` 的 Bool 参数主体（`cg_b_not`，`codegen.sico:9109`），出口 `CALL-TYPE`。
- 未翻任何门：M22 overall 仍 NO-GO；整文件 byte-exact 全集门尚未闭合，本轮推进的是「typed 拒绝向后再退一步」。
