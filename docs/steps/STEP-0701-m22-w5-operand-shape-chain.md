# STEP-0701 — 操作数形状的四连缺口（`codegen` 前沿移到 `bytes.slice` match 主体）

> status: implementation + four oracle byte-exact fixtures（2026-12-03；不翻门；未 commit/push）
> milestone: M22 W5-8（`codegen.sico` 整文件前沿）
> 关联: [STEP-0700](./STEP-0700-m22-w5-interleaved-guard-chain-bindings.md)、[STEP-0695](./STEP-0695-m22-w5-intrinsic-argument-positions.md)、账本 `selfhost/match-component-coverage-v1.json`

## 1. 前沿是链，不是清单

STEP-0700 §5 把下一刀写成「宿主调用作固定运算的左操作数」（`cg_core_module_hex` 的 `U64.shr(sico.text.length(cgmh_data), U64.literal(1))`）。修完这一处，整文件**并没有**走到底：每次都只前进到**下一个**操作数形状，然后以另一个 `ERR:` 停在同一个函数序列的稍后位置。

本片按「修一个 → 定位下一个」跑了四轮，每轮都只加最小分支，不做「顺手把相邻形状一起放开」：

| 轮 | 卡点（真实降级路径） | 形状 | 出口 |
|---|---|---|---|
| 1 | `cg_core_module_hex` | 宿主调用作**固定运算左操作数** | `EXPRESSION`（`gwf_l_operand`） |
| 2 | `cg_byte_eq` | `I64.equal` 作**值**（`return I64.equal(b, code)`） | `EXPRESSION`（`gw_rhs_packed` 只分派 `U64.*`） |
| 3 | `cgj_ident_text` / `cgj_member` | 宿主 intrinsic 占满**用户调用实参位**（`cg_byte_eq(sico.bytes.at(...), …)`） | `CALL-ARGUMENT`（`argument_values_at`） |
| 4 | `cgj_ident_text` | `let x = sico.text.encode("")` 在**守卫块内**（字符串字面量实参） | `CALL-ARGUMENT`（`gw_intrinsic_call_packed`） |

## 2. 修法（`selfhost/parser.sico`）

| 轮 | 改动 | 说明 |
|---|---|---|
| 1 | 新增 `gw_fixed_call_operand_packed`，`gwf_l_operand`/`gwf_r_operand` 在嵌套固定运算之后调用它 | 只对**根 `sico`** 的调用形状生效：在操作数区间内扫到第一个 `(`（遇 `,`/`)` 停止）→ `matching_close` → 用**子区间**的 `expr_start`/`line_end`/`line_end_offset` 委托 `gw_rhs_packed`，外层固定运算消费它打包出的结果 cell。非 `sico` 根一律返回 `""`，落回原路径 |
| 2 | 新增 `gw_compare_value_dispatch`，`gw_rhs_packed` 用它替换内联的 `U64` 分支 | 该 dispatch 同时接受 `U64`/`I64` 接收者；`gw_u64_compare_value_packed` 本就按接收者词决定 `equal_fixed`/`less_fixed` 的宽度（`glv_fixed_kind`），缺的只是分派门 |
| 3 | `construct_intrinsic_kind` 增 `bytes.at → "i64"`；`construct_intrinsic_parts` 增 `bytes.at` 元数 = 3 | `argument_values_at` / `argument_instructions` / `construct_intrinsic_parts` 三处共用这两个判据；元数不补会落 `CALL-ARITY`，kind 不补会落 `CALL-ARGUMENT` |
| 4 | `gw_intrinsic_call_packed` 的实参臂增**字符串字面量**分支（仅 `sico.text.encode` / `sico.text.length`） | 发射 `const_string`（`base`）+ intrinsic（`base+1`，实参 `[base]`），打包成 `2\n<base+1>\n<ret_kind>\n<const>,<intr>`，与既有 `read_local`+intrinsic 的 cell 臂同形 |

## 3. 证据（oracle 逐字节）

四条新夹具，全部 `assert_bytes_equal`：

| 夹具 | 覆盖 |
|---|---|
| `sico_compiler_lowers_host_call_as_fixed_operand_byte_exactly` | 第 1 轮，左操作数 + 右操作数两种位置 |
| `sico_compiler_lowers_i64_compare_as_a_value_byte_exactly` | 第 2 轮，`I64.equal` / `I64.less_than` 作值 |
| `sico_compiler_lowers_intrinsic_call_as_a_user_call_argument_byte_exactly` | 第 3 轮，`cg_byte_eq(sico.bytes.at(bytes, 0, I64.literal(0)), I64.literal(58))` |
| `sico_compiler_lowers_string_literal_argument_inside_a_guard_chain_byte_exactly` | 第 4 轮，守卫块内 `sico.text.encode("x")` |

第 4 轮特别记一笔：**同一形状在顶层直落函数里本来就能编译**（走 straight 路径），只有落在守卫块里才走 `gw_intrinsic_call_packed`。所以「顶层试一下能过」不能当成已支持。

## 4. 整文件前沿

| 时刻 | 首个拒绝函数 | 出口 |
|---|---|---|
| 修前（STEP-0700） | `cg_byte_eq`（第 68 个函数） | `EXPRESSION` |
| 第 1 轮后 | 同左 | `EXPRESSION` |
| 第 2 轮后 | `cgj_ident_text`（第 79 个） | `CALL-ARGUMENT` |
| 第 4 轮后 | 同左 | `CALL-SHAPE` |

定位方法：新增忽略态探针 `sico_compiler_probes_module_function_prefix_verdict`（`SICO_M22_PROBE_PREFIX=<n>` 保留前 n 个函数真实体、其余按签名替换为桩，`SICO_M22_PROBE_MODULE` 选文件）。前缀二分比「给 `ERR:` 逐个加编号」快一个数量级，且不需要改产品源。

新卡点（`codegen.sico:1183`）：

```sico
match sico.bytes.slice(bytes, cg_next(off), cgjit_content_len):
```

oracle 对它的类型是 `result<bytes, NumericError>`，并在 `locals` 里分配 `#matchN` 与 ok 载荷 cell。这是 match **主体**的 intrinsic 形状，不属于本片的操作数族，留给下一片（W5-10）。

## 5. 回归与账本

- 全量 `selfhost_compiler`（跳过三个重型测试：账本全量测量、组件轴全量、arena）：**303 passed / 0 failed / 17 ignored（112.04 s）**。
- 新增 2 个 `match U64.checked_add` 站（`gw_fixed_call_operand_packed` 的区间回绕、`gw_intrinsic_call_packed` 的字符串实参臂），站点数 **514 → 516**，组数 **129 → 130**；`tools/census-m22-match-sites.py` 的 `EXPECTED_SITES` 与固件四处断言同步。
- 脏组 **73 / 130**（parser.sico 增函数 ⇒ 闭包摘要大面积变化），`SICO_M22_MATCH_PARALLEL=4` 增量重测 **1,496.01 s**（中途被打断后按 STEP-0690 断点续测），`census --update` = `measured=73 pending=0`，`--check` = **`LEDGER_CURRENT sites=516 groups=130 epoch=sico-m22-match-harness-v1`**。
- 未改冻结语料、未翻门（M22 overall 仍 NO-GO，2/8 整文件 byte-exact）。

## 6. 方法记录

1. **前缀探针胜过编号探针**：给 `ERR:` 逐个加编号要改产品源、跑一次只能读一个出口；「前 n 个函数真实体 + 其余按签名换桩」的模块前缀探针一次只跑一次 guest，二分即可把 313 个函数收敛到 1 个（9 轮 ≈ 90 s）。前提是桩保持签名与返回类型，否则类型门会先响。
2. **桩替换会掩盖下游卡点**：本片先用前缀探针定位到 `cgj_member`（语句级 `bytes.slice`），但整文件真实判决是 `cgj_ident_text` 的 `CALL-ARGUMENT`——因为整文件里 `cgj_ident_text` 排在 `cgj_member` **之前**；两个函数都要看，不能只信一次二分。
3. **「顶层能跑」≠「已支持」**：第 4 轮的 `sico.text.encode("")` 在直线函数里一直是绿的，只有落进守卫块才走 `gw_intrinsic_call_packed`。验证必须落在**真实出现该形状的上下文**里。
4. **回退未验证的放宽**：中途为了让「用户调用实参里放 intrinsic」通过，改过 `straight_environment_*` 三条路径；实测该形状根本不走那条路（真实路径是 `argument_values_at`），于是全部回退，只留下真正被走到的四处。
