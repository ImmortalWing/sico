# STEP-0656 — M22 W3-b 嵌套用户调用单元参数值 ID 修复与账本重冻结

> - created: 2026-11-26
> - status: **implementation + local verification complete；未 commit/push、不翻门**
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.11 B–C
> - depends: STEP-0655
> - evidence-level: internal-fixture / local measurement（MSVC 交叉验证；GNU 仍为 CI 权威）

## 1. 问题

`sico_compiler_lowers_gw_text_length_rhs_byte_exactly` 的守卫形状 `set m = sico.text.length(word_at(words, i))` 在 CFG 体内把局部单元 `i` 作为嵌套用户调用的实参时，guest 发射：

```json
{"op":"call","data":{"function":1,"arguments":[0,0]}}
```

而 Rust oracle 发射：

```json
{"op":"call","data":{"function":1,"arguments":[0,17]}}
```

第二个实参（`i` 的读取结果）在 guest 中是 `0`（单元下标），在 oracle 中是 `17`（`read_local {local:0}` 的结果值 ID）。即 guest 把**单元下标**当作调用实参值 ID，而 oracle 使用 `read_local` 的**结果值 ID**。

## 2. 根因

`environment_call_arguments`（`selfhost/parser.sico:4173`）为局部单元操作数解析调用实参值时使用：

```sico
set eca_value = u64_list_at(local_values, eca_local, first_literal_value)
```

`local_values[eca_local]` 是**单元下标**，不是读取结果值 ID；而配套的 `argument_instructions`（`selfhost/parser.sico:4500`）对同一单元发射 `read_local_instruction_json(seg_base, ...)`，其结果为 `seg_base`（当前运行计数器），并令 `ai_advance = 1`。两个函数对同一单元操作数的值 ID 意见不一致 ⇒ guest 把单元下标写进 `arguments` 数组。

正确模式由同文件的两个参考点确认：

- `argument_values_at`（`selfhost/parser.sico:4381`）：单元操作数 → `av_value = value_base; av_advance = 1`（运行计数器，前进 1）；
- `straight_text_concat_packed`（`selfhost/parser.sico:10829`）：`mode=="cell"` → `read_local_instruction_json(stc_value, ...)` 且 `stc_t_arg_value = stc_value`（读取结果）。

`environment_call_arguments` 是唯一在 CFG 上下文用**单元下标**充当调用实参值 ID 的位置；`argument_values_at` 已是正确模式。

## 3. 修复

`selfhost/parser.sico:4220` 的单元分支改为与 `argument_values_at` 一致：

```sico
if U64.less_than(eca_local, __h79):
  set eca_kind = word_at(local_kinds, eca_local)
  set eca_value = eca_literal_value
  set eca_is_literal = true
  set eca_advance = U64.literal(1)
else:
```

`eca_literal_value` 是运行计数器（初值 `first_literal_value`，每个字面量按 `eca_advance` 前进），与 `argument_values_at` 的 `value_base` 同构。置 `eca_is_literal = true` 使计数器按 `eca_advance = 1` 前进，与 `av_advance = 1` 一致。

## 4. 验证

### 4.1 行为测试

工具链：`1.100.0-x86_64-pc-windows-msvc`。

| 测试 | 结果 |
|---|---|
| `sico_compiler_lowers_gw_text_length_rhs_byte_exactly` | 1 passed；有效形状与嵌套单元实参形状均与 Rust oracle 逐字节相同 |

守卫断言同步更新：原期望 `Domain { invalid-input, ERR:E-SH-IR-CALL-ARGUMENT }`（STEP-0532 的身份）已被修复取代——guest 与 oracle 现均**接受**该形状并逐字节相同；这正是修复意图（单元实参正确降低），而非静默放宽。

### 4.2 账本重冻结

`environment_call_arguments` 的源码变更改变了其闭包源摘要。先用传递调用闭包定点展开（`environment_call_arguments` 的调用方闭包）测得 **41 个账本组**；完整 `selfhost_compiler` 回归的账本测试随后证伪该集合不完整——`argument_instruction_count` / `argument_region_instruction_count` 的闭包也传递包含 `environment_call_arguments`（经 `argument_region_instruction_count` 路由），需一并重测。

权威方式：完整账本测试（无子集）一次性实测 **110 组**，`tools/census-m22-match-sites.py --update` 合并全部实测摘要。`--check` 全绿：

```text
LEDGER_CURRENT sites=463
```

判定分布（重冻结后）：**334 `ir-equal+component-other:FuelExhausted` / 104 `ir-equal+component-equal` / 25 `closure-too-large`（pin 支撑）/ 0 pending**。相对重冻结前（335/103/25）**一个站点翻转：MS-069/070（`argument_instruction_count`）/MS-082（`argument_region_instruction_count`）由 `FuelExhausted` 转 `component-equal`**——`environment_call_arguments` 现把正确的 `local_values` 传给 `argument_instruction_count`，这些闭包在组件轴上与 Rust oracle 逐字节一致。修复使 guest 更正确，未引入任何回退。

### 4.3 账本测试

| 测试 | 结果 |
|---|---|
| `sico_compiler_reproduces_the_frozen_match_site_ledger`（41 组子集，3266.79 s） | 1 passed |
| `every_match_site_is_measured_on_the_component_axis` | 1 passed |
| **全量 `selfhost_compiler` 回归** | **232 passed / 1 failed / 11 ignored / 0 filtered（5585.64 s）**；唯一失败 = 账本源摘要待重冻结 |
| **账本全量实测 110 组 + `--update` 重冻结后**：`sico_compiler_reproduces_the_frozen_match_site_ledger`（无子集，全 463 站） | **1 passed（5570.65 s）** |
| 重冻结后 `census --check` | `LEDGER_CURRENT sites=463` |
| `sico_compiler_lowers_gw_text_length_rhs_byte_exactly`（重冻结后复跑） | 1 passed（5.84 s） |


### 4.4 W3-b 严格实测（STEP-0655 遗留下一 action）

`w3b_measure_accepted_corpus_component_parity`（`--ignored --exact`，15.24 s，42 条全测）：

```text
axis component-equal-frozen-drift: 9
axis guest-domain: 32
axis rust-refused: 1
digest frozen-drift: 42
W3B_NOT_CLOSED
```

`component-equal` 由 STEP-0654 记录的 **4** 增至 **9**（`bit-ops-bitboard`、`checked-mul-div`、`control-flow-counter`、`list-i64-family`、`list-i64-sort`、`prng-xorshift`、`script-args-echo`、`script-echo`、`script-reject`）。该增幅是 **STEP-0655 + STEP-0656 合起来**的效果（parser.sico 两次改动同期），非本片单独归因。**严格口径仍 0/42**：42 条冻结摘要全部 drift（manifest 未重基线，留 owner 裁决），故验证器返回 exit 2 `W3B_NOT_CLOSED`，未改冻结 manifest。

## 5. 快照与残余

- 本片只修 CFG 嵌套用户调用单元实参的值 ID；整份 parser 的 guest Component 轴仍由 STEP-0655 之后的后续片证明。
- W3-b 严格口径仍为 **0/42**（42 条冻结摘要全部 drift，manifest 未重基线，留 owner 裁决）。
- **下一刀候选（42 条 guest-domain 分布，2026-11-26 实测）**：`CALL-TARGET` 7 / `EXPRESSION` 6 / `STATEMENT` 5 / `CALL-ARGUMENT` 5 / `CONSTRUCT-VALUE` 3 / `CALL-TYPE` 3 / `RETURN-TYPE` / `GWPACK-OTHER` / `CALL-SHAPE` 各 1。`ERR:E-SH-IR-CALL-ARGUMENT` 族 5 条经本片修复后**未减少**，已确认是本片 bug 之外的独立闸门：以 `script-stream-read-once.sico`（最小者，rust=2261 B）为例，其失败形状是 **record 构造字段值内的嵌套 intrinsic**（`exit_code: I64.literal(0)`、`stderr: sico.text.encode("")` 作 `ScriptOutput(...)` 字段实参），而非单元实参值 ID；属 STEP-0650 §「下一个阻塞」记录的 record-construct 字段值二级嵌套 intrinsic 同一族，尚未在本片处理。
- 门状态不变：**M22 overall NO-GO；门 2 PARTIAL；门 3/6/7 NO-GO**。
- **未 commit/push。**
