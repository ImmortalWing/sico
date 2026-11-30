# STEP-0673: M22 剩余 7 条 selfhost_compiler 失败的精确定位（定向标记实证）

> - status: diagnosis complete；根因已用定向标记实证（非推断）；无代码落地，无门翻转
> - date: 2026-11-29
> - evidence: `internal-fixture`（Windows x64 / 真实 runner / 定向标记实证，`selfhost/parser.sico` 已还原至 HEAD，零改动）
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 背景

STEP-0672 收口 CALL-SHAPE ×3 后套件 **280 passed / 7 failed / 14 ignored**。7 条失败按族分组，本步用**定向标记**（临时在 `selfhost/parser.sico` 插入唯一错误后缀，重建组件复跑，读回错误串定位发射点；事后 `git checkout` 全量还原）实证每条的确切失败点。**重点：先前的「gw_for_frame 是 split/arena 阻塞者」与「stream 构造缺 intrinsic 臂」两条假设被实证推翻或精确化**。

## 2. 实证结果（每族的真失败点）

| 族 | 测试 | 实证结论 |
|---|---|---|
| C | `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`、`sico_guest_arena_accommodates_full_parser_selfhost_input` | **真阻塞者 = `gw_equality_operand_shape`**（`selfhost/parser.sico:20686`），**不是**先前假设的 `gw_for_frame`（`:21751`，在 20686 之后）。错误串实证 `ERR:E-SH-IR-EXPRESSION:FUNC:gw_equality_operand_shape`。函数经 `scalar_ir` 路由（`body_statement_count>0`、有 `set`/`if`、无 `match`）落入 `general_while_function_ir`（`:21755`），其返回 `ERR:E-SH-IR-EXPRESSION`。**修掉它后下一个阻塞者为 `gw_for_frame`**（`:21751`，`return sico.text.join(fields,"\n")`，走 `nested_intrinsic_return_ir` → `scalar_ir` 大回退），属「机器自宿主层前沿」战役（STEP-0349 已登记该层） |
| A | `sico_compiler_lowers_nested_stream_calls_component_byte_exactly`、`sico_compiler_lowers_nested_stream_pump_and_close_calls_byte_exactly` | 真失败点 = `finish` 函数（`script-stream-passthrough.sico`）的 `return close_input_and_finish(sico.stream.close_input(input), output)`：`construct_field_value_ir`（`:14503`）末路 `:14682` 以 `value_first=close_input_and_finish` 实证触发，错误串 `ERR:E-SH-IR-CONSTRUCT-VALUE:finish/close_input_and_finish`。**即 match 臂返回的「用户调用」被误路由进 record 构造的字段值路径**。先前「`construct_field_value_ir` 缺 intrinsic 臂（`sico.text.encode("")` 字段值）」假设**被证伪**——`construct_intrinsic_parts`（`:14128`）+ `construct_intrinsic_kind`（`:13558`，`sico.text.encode`→`bytes`）已覆盖 intrinsic 字段值，`ScriptOutput(stdout: sico.text.encode(""),…)` 本身不触发；真问题在**调用 vs 构造的路由** |
| B | `sico_compiler_lowers_stream_close_boolean_matches_byte_exactly` | 该测试**成功降低**但 guest IR ≠ oracle canonical IR：guest 发 **4 块**（多一个 `id 3` 空指令 + `unreachable` terminator，range 57..94），oracle 仅 **3 块**；且 guest block0 range `{0,188}` vs oracle `{57,94}`、block1 terminator end 109 vs 127。发射点**未在本步定位**（需下一刀）。已证非「拒收」而是「块结构与 range 双漂移」 |
| D | `the_t2_g3_operator_operand_gap_is_measured_and_attributed` | 失败在 `let x = <intrinsic>` 的 operand 位置（非裸 return 位）。STEP-0671 已把 `straight_intrinsic_call_packed`（`:12120`）接入 sef let/return，STEP-0672 修 scc 调用段检测；本步未再下钻，**待下一刀**（怀疑 let 绑定形状检查在 intrinsic 臂前拦截，类似 0672 的 `sccall_call_segment` 缺点分豁免） |
| MS-001 | `sico_compiler_reproduces_the_frozen_match_site_ledger` | 冻结函数行漂移 641 → 957（`MATCH_COVERAGE_LEDGER`，`selfhost_compiler.rs:11254`）：STEP-0670/0671/0672 给 `parser.sico` 净增约 316 行 ⇒ 记账行号过期。**须 census `--update` 重冻结流程**（机械但需重跑 473 站点测量），非编译器缺陷 |

## 3. 关键判读

- **C 族的真阻塞者是 `gw_equality_operand_shape` 而非 `gw_for_frame`**：此为本步最重要的修正——STEP-0670 §3 的「return 位 join 字面量 / gw_for_frame 挡住」定位方向正确但函数名偏了（`gw_for_frame` 在文件更后，走查先撞 `gw_equality_operand_shape`）。修正后 C 族 = 前沿函数链：`gw_equality_operand_shape` → `gw_for_frame` → 其后若干，属**机器自宿主层拓宽战役**（STEP-0349 前沿层），非单一形状缺口。
- **A 族不是「intrinsic 字段值缺臂」**：`sico.text.encode("")` 作为 `ScriptOutput` 字段值已有完整路径（`construct_field_call_count`/`construct_field_call_ir` → `construct_intrinsic_parts`，且 `construct_intrinsic_kind` 识别 encode/join/concat/length/split_lines/stream.* 等）。真缺口 = **match 臂返回的用户调用被当记录构造降**；下一刀定向：`finish` 的 `case ok(done): return close_input_and_finish(...)` 臂路由。
- **B/D 未在本步定位**；B 已排除「拒收」、锁定「块结构 + range 双漂移」。
- **MS-001** 属记账刷新（census 工具），独立于机器拓宽，可先行或并行处理，但**必须在 parser.sico 行数稳定后**做，否则又漂。

## 4. 边界

- `selfhost/parser.sico` 已 `git checkout` 还原至 HEAD，**零改动、零未跟踪**；未改 Rust oracle、冻结语料、Runtime 限额、七门定义或任何测试断言；
- 未跑全 workspace / 独立 CI；W4 快照（STEP-0672 `b581c4fc…`）不受影响（本步零源码改动）；
- **未翻任何门，M22 overall 仍 NO-GO。**
- 本步为诊断归属 STEP，不产生可提交代码；下一切片按 §2 的 A/C 定向推进。

## 5. 复现

```powershell
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- --test-threads=1 --exact sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- --test-threads=1 --exact sico_compiler_lowers_nested_stream_calls_component_byte_exactly
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- --test-threads=1 --exact sico_compiler_lowers_stream_close_boolean_matches_byte_exactly
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- --test-threads=1 --exact the_t2_g3_operator_operand_gap_is_measured_and_attributed
```
