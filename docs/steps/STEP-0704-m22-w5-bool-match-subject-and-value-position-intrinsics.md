# STEP-0704 — M22 W5-12：Bool match 主体与值位置 intrinsic

日期：2026-12-03。承接 STEP-0703 §6 的移交：整文件 `codegen.sico` 的 typed 拒绝前沿停在 **#263 `cg_b_not:9109` 的 `match b:`（Bool 参数主体）`CALL-TYPE`**。本轮继续沿前沿修四处形状，前沿推到 **#268 `cg_b_parse_u64:9156` `CALL-TARGET`**。

## 1. 靶点订正与最小复现

前缀探针（`SICO_M22_PROBE_PREFIX`）确认 STEP-0703 的移交准确：#262 之前全绿，#263 的 `match b:` 是首个拒绝。带编号出口探针（`ERR:E-SH-IR-CALL-TYPE` → `ERR:E-SH-IR-CT-<行号>`）给出唯一出口 `gca_subject_kind`（`parser.sico:19313`）：

```sico
function f(b: Bool) returns Bool:
  match b:
    case true:
      return false
    case false:
      return true
  end match
end function
```

根因不是 match arm，而是**主体分派**：`gw_match_open_pack` 只认比较调用与记录 Bool 字段，`match b:` 掉进 `gw_checked_add_subject_packed`，其 `gca_subject_kind` 只接受 `I64` / `U64`。Rust oracle 对该片段给出完整 `match` 终止子 + 两个 `const_bool` 臂，故可逐字节对齐。

## 2. 四处修法（产品源仅 `selfhost/parser.sico`）

1. **Bool 值作 match 主体**：新增 `match_subject_is_bool_value`（单 token 主体、参数为 `Bool` 或 cell 为 `bool`），在 `gw_match_open_pack` 中先于 `match_subject_is_boolean` 分派到既有的 `gw_bool_match_open_pack`。`gw_condition_packed` 早已支持裸 Bool 参数/局部变量，无需新 IR 构造。注意源码类型词是 `Bool`，需直接比较；`parameter_type_word` 返回源 token 而非小写 kind。
2. **值位置 `sico.text.starts_with`**：`gw_rhs_multi_pack` 在 `fixed_op_name` 为空时新增分支，复用 `gw_starts_with_condition_packed` 的三行记录，重排为值位置的四行 `<count>\n<value>\n<bool>\n<instrs>` 并**直接返回**（该函数的旧结构在 `if` 之后无条件继续走固定运算闭合括号，不 return 会二次失败）。
3. **值位置 `sico.bytes.equal`**：同一位置新增分支，复用 `gw_condition_early_arm_packed` 的三条既有打包器（encode-first、atom-pair、condition），同样重排并直接返回。
4. **`gw_bytes_equal_condition_packed` 的左操作数与 encode 实参**：左操作数除 `Bytes` 参数外接受 `Bytes` cell（`read_local` 先于 encode 发射）；`sico.text.encode` 的实参接受字符串字面量（`const_string`）。用 `gbe_left_count` / `gbe_nested_base` 统一右移后续 result id，使指令顺序与 oracle 一致。变量名不得在分支间复用（sico 视作同一 cell 重声明）。

## 3. 前沿逐段实证

用 `SICO_M22_PROBE_PREFIX` 实测（0-based：`limit=N` 表示前 N 个函数为真体）：

| 时刻 | 首个拒绝函数 | 出口 |
|---|---|---|
| 修前 | `cg_b_not`（#263） | `CALL-TYPE` |
| A 后 | `cg_b_is_err`（#265） | `EXPRESSION` |
| B 后 | `cg_b_is_binary`（#266） | `EXPRESSION` |
| C 后 | `cg_b_is_binary`（#266） | `CALL-ARGUMENT` |
| D 后 | `cg_b_parse_u64`（#268） | `CALL-TARGET` |

其中 B/C 两步是同一函数内的形状链：先把值位置 `bytes.equal` 接上，再补其左 cell 与字面量 encode 实参。

## 4. 整文件前沿与下一片

新卡点 `codegen.sico:9156`：

```sico
function cg_b_parse_u64(text: Text) returns U64:
  let s = sico.text.encode(text)
  let len = sico.bytes.length(s)
  ...
    let b_u = sico.u64.from_i64(sico.bytes.at(s, i, I64.literal(0)))
  ...
end function
```

整文件出口为 `CALL-TARGET`。孤立的 `from_i64(bytes.at(...))` 片段出口是 `EXPRESSION`（`.tmp/fromi64.sico`），所以 W5-13 应先用编号出口探针确认整文件路径上的真实拒绝点，再选 lowering；不要直接照片段形状动手。

## 5. 回归与账本

- 新增 3 条夹具：`sico_compiler_lowers_a_bool_value_as_a_match_subject_byte_exactly`（Bool 参数 / 反序分支 / Bool 局部变量三个样本）、`sico_compiler_lowers_text_starts_with_as_a_value_byte_exactly`、`sico_compiler_lowers_bytes_equal_with_a_cell_left_operand_as_a_value_byte_exactly`，全部与 Rust oracle 逐字节相等；3/3 绿。
- 整文件 pin `sico_compiler_lowers_full_codegen_sico_byte_exactly` 的断言由 `CALL-TYPE` 改为 `CALL-TARGET`，并在注释中记录四段前沿与 W5-13 的待办。
- 首次全量（跳过账本/组件轴/arena 三个重型）为 **310 passed / 1 failed**：唯一失败 `…emits_the_module_ir_split_across_both_channels_byte_exactly` 报 `FuelExhausted`，因为 `parser.sico` 新增四个分支与 Bool 主体谓词后，整模块体遍历超过原 800B 预算。把测试夹具的 `run_guest_with_args` fuel 提到 **1T**（超时仍 120 s，仅测试夹具预算，不动产品源）后该夹具 101.98 s 通过。
- 复跑全量 `selfhost_compiler`（同样跳过三个重型）：**311 passed / 0 failed / 17 ignored（122.04 s）**。
- 账本站点 **537 → 542**（组 **135**）：先同步 `EXPECTED_SITES` 与固件五处断言，`census`（无参数）重写结构 = `LEDGER_WRITTEN sites=542 pending=5 measured=55`；随后 `SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_PARALLEL=4` 实测 **54 / 135 组脏**、固件 `1 passed / 0 failed（1,709.05 s）`，`--update` = `measured=54 pending=0 adopted_legacy=0`，`--check` = **`LEDGER_CURRENT sites=542 groups=135 epoch=sico-m22-match-harness-v1`**；`verify.ps1 -Scope docs` 与 `-Scope match` 均 `VERIFY_OK`。
- 未改冻结语料、未翻门（M22 overall 仍 NO-GO）、未 commit/push。

## 6. 遗留与下一片

- 账本固件的非增量全量验证按 STEP-0643/0646/0649 先例显式推迟；本轮只做增量测量。
- W5-13 靶点：`cg_b_parse_u64:9156`（`codegen.sico` 整文件 `CALL-TARGET`），先定位出口再修。
- 未翻任何门：M22 overall 仍 NO-GO；整文件 byte-exact 全集门尚未闭合，本轮推进的是「typed 拒绝向后再退一步」。
- 未改冻结语料、未 commit/push。
