# STEP-0705 — M22 W5-13：`sico.u64.from_i64` 与 U64/I64 实参委托

日期：2026-12-03。承接 [STEP-0704](./STEP-0704-m22-w5-bool-match-subject-and-value-position-intrinsics.md) §6 的移交：整文件 `codegen.sico` 的 typed 拒绝前沿停在 #268 `cg_b_parse_u64` 的 `CALL-TARGET`。本轮关闭该出口，前沿推进到 `EXPRESSION`。

## 1. 靶点实证

前缀探针（`SICO_M22_PROBE_PREFIX=268`，`limit` 表示前 N 个函数为真体）复现 `CALL-TARGET`。把 parser.sico 中 54 个 `ERR:E-SH-IR-CALL-TARGET` 出口临时编号后重跑，唯一出口为 **parser.sico:19645**（`gw_call_chain_packed` 的 intrinsic 白名单尾部），探针文件已删除、源码按备份逐字还原。

Rust oracle 对嵌套片段给出三条指令：

```text
const_i64 → intrinsic sico.bytes.at(i64) → intrinsic sico.u64.from_i64(u64)
```

guest 编译器此前**完全没有** `from_i64` 支持（`grep from_i64 selfhost/parser.sico` 为空）。

## 2. 修法（产品源仅 `selfhost/parser.sico`）

1. `construct_intrinsic_kind`：`sico.u64.from_i64` 返回 kind `u64`。
2. `gw_intrinsic_call_packed`：嵌套实参的期望 kind 增加 `sico.u64.from_i64 → i64`。
3. 同一函数的「实参不是单 token」分支对 `from_i64` **不**回退到 `gw_ut_chain_packed`——该回退会再次进入 `gw_call_chain_packed`，形成互递归直到 `StackLimit`（实测，见 §5）。
4. `gw_rhs_packed` 与 `gw_call_chain_packed`：新增 `u64/from_i64` 分派，复用既有单实参 intrinsic 打包器。
5. `straight_cell_function_ir`：U64/I64 点分调用作实参时，把 `scl_ud_receiver` 的门从「仅固定位运算」放宽到「任意 U64/I64 点分调用」；具体形状仍由 `gw_rhs_packed` 逐个判定并保留原有类型化拒绝。`cg_b_uleb` 的 `cg_b_not(U64.less_than(...))` 与 `cg_list_at(pair, U64.literal(0))` 由此通过。
6. 为不给 `gw_intrinsic_call_packed` 增加 locals（该函数的兄弟路径已逼近 verifier 的 256-local 上限），第 3 条绕过分支复用既有的 `gic_single_ok` cell 而非新声明变量；定点夹具仍逐字节相等。

未改 Rust oracle、冻结语料、fuel/内存限额或 IR schema。

## 3. 前沿逐段实证

| 时刻 | 整文件首个拒绝 | 出口 |
|---|---|---|
| 修前 | `cg_b_parse_u64`（#268） | `CALL-TARGET`（parser.sico:19645） |
| 加 `from_i64` 后（未绕过回退） | `cg_b_parse_u64` | `StackLimit`（`gw_ut_chain_packed` ↔ `gw_call_chain_packed` 互递归） |
| 绕过回退后 | `cg_b_uleb`（#269） | `CALL-ARGUMENT`（parser.sico:3001） |
| 放宽 U64/I64 实参委托后 | 后续函数 | **`EXPRESSION`** |

剩余的 `EXPRESSION` 来自 `straight_cell_function_ir` 的 `sef` 值位置：`let b_u = sico.u64.from_i64(sico.bytes.at(...))` 在直接 `return` 位置已与 oracle 逐字节相等，但在 `let` 位置仍拒绝（`nested_text_call_packed` 不接 `bytes.at` 的 i64 结果），移交 W5-14。编号出的 `EXPRESSION` 出口为 parser.sico:26292（`sef` 的点/括号形状门），下一片应先编号整文件出口再选 lowering。

## 4. 新增夹具

`sico_compiler_lowers_u64_from_i64_with_a_nested_bytes_at_byte_exactly`：单条 `return sico.u64.from_i64(sico.bytes.at(s, i, I64.literal(0)))`，与 Rust oracle **逐字节相等**；`let` 位置的形状按 §3 登记为 W5-14，未伪造通过。

整文件 pin `sico_compiler_lowers_full_codegen_sico_byte_exactly` 的断言由 `CALL-TARGET` 更新为 `EXPRESSION`，并在注释中记录四段前沿。

## 5. 验证

- 定向：`u64_from_i64_with_a_nested_bytes_at` **1 passed / 0 failed**。
- 全量 `selfhost_compiler`（跳过账本全量测量、组件轴全量、arena 三个重型）：结果见 §7 回填。
- 账本：站点数不变（本轮新增的均为 `if`，无新 `match`）；闭包摘要变化以脏组增量重冻结处理，见 §7。
- 反向验证：去掉 §2 第 4 条的早期分派后，嵌套片段回到 `CALL-TARGET`；去掉第 3 条的绕过则 `StackLimit`——修法归因实证。

## 6. 未做与风险

- `let` 位置的 `from_i64(bytes.at(...))` 仍 `EXPRESSION`，整文件尚未 byte-exact；M22 overall 仍 NO-GO，未翻任何门。
- 账本固件非增量全量验证按先例推迟；本轮只做增量测量与离线新鲜度检查（`measurement_epoch` 未变）。
- 未改冻结语料、未 commit/push。

## 7. 收口数据

- 定向夹具：`u64_from_i64_with_a_nested_bytes_at` **1 passed / 0 failed**。
- 全量 `selfhost_compiler`（跳过账本全量测量、组件轴全量、arena 三个重型）：**312 passed / 0 failed / 17 ignored / 3 filtered，132.94 s**。上一片为 311 passed，本片净增 1 条夹具。
- 账本干跑 **75 / 135 组脏**（3.83 s）；`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_PARALLEL=4` 脏组并行测量已完成（resume 复核 `0 groups remain`），`census --update` = **`LEDGER_WRITTEN sites=542 pending=0 measured=75 adopted_legacy=0`**，`census --check` = **`LEDGER_CURRENT sites=542 groups=135 epoch=sico-m22-match-harness-v1`**；重复干跑 **0 / 135 脏**。
- 验证器：`verify.ps1 -Scope match` 与 `-Scope docs` 均 `VERIFY_OK`。
- 非增量账本全量（135 组）按 STEP-0643/0646/0649 先例推迟；`measurement_epoch` 未变，116 组继承证据由闭包摘要证明仍然有效。
