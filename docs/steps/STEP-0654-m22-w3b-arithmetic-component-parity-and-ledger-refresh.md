# STEP-0654 — M22 W3-b checked 算术组件全等、前端通配降级与 417 站账本刷新

> - created: 2026-11-24
> - updated: 2026-11-24（本轮）
> - status: **implementation + measurement complete locally；W3-b 未关闭**——`checked-mul-div.sico` canonical IR 与 7,253 B Component 均逐字节等同；42 条 accepted 中 4 条 guest↔Rust 组件全等且 validator 接受，但冻结摘要全部 drift，严格口径仍为 0/42。**未 commit/push；未翻任何门；M22 overall 仍 NO-GO**。
> - supersedes: STEP-0653 §3「通配-ok transient 路径未实施」；订正 STEP-0652 §3 的字节分歧归因
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §3.3.6 / §10.11 C
> - depends: STEP-0650–0653
> - evidence-level: internal-fixture / local measurement（MSVC 交叉验证；GNU 仍为门禁权威）

## 1. 交付范围

本片完成 W3-b 中由 `checked-mul-div.sico` 暴露的有限前端与发射器缺口，不以整族完成或里程碑完成代替证据：

1. `case ok(_)` 通配结果改为 transient 值，不再分配 `#matchN` 与 payload cell；具名 `case ok(p)` 保持 cell 路径。
2. 两臂均返回且位于函数尾部的 `if/else` 在 join 处发射 `unreachable`。
3. `construct_intrinsic_kind` 登记 `sico.i64.to_text`，允许其作为 record 构造字段内的嵌套 intrinsic。
4. 裸 Bool `if` 条件不再无条件追加逗号；裸 Bool `while` 新增逐字节回归，实测现有实现已正确，**未修改其工作代码**。
5. 嵌套 intrinsic / `sico.bytes.at` 的实参物化按既有 canonical 形状修复，拒绝边界保持 typed fail-closed。
6. guest 组件发射器补齐 I64/U64 `checked_mul`、`checked_div`、`sico.i64.to_text`、共享十六进制转换与长常量/SLEB 边界。
7. `const_u64(-1)` 的红测先复现非法发射，再在 `cgs_const_hex` 按 `signed` 门控负值路径；无符号负常量返回 `ERR:E-SH-CG-IR-EMIT`。
8. 417 站 match 账本按稳定身份 `(path, function, ordinal)` 刷新机械行号，并重测唯一改变源指纹的 `general_while_function_ir` 闭包。

## 2. 关键实现与回归

### 2.1 前端

- `selfhost/parser.sico:18666` 起按 `gm_wild` 分支：通配-ok 不注册结果/payload cell，subject 值直接进入 match terminator；named-ok 保留原 cell 布局。
- `selfhost/parser.sico:18321` 起在 `end if` 的 else-region 仅当两臂均终结且位于函数尾部时追加 `unreachable`，不改变其它 CFG 形状。
- `selfhost/parser.sico:18116` 起按条件 JSON 非空决定是否追加逗号。
- `selfhost/parser.sico:11468` 的 intrinsic 叶子识别补 `i64.to_text → string`。

对应逐字节回归见 `runner/sico-runner/tests/selfhost_compiler.rs`：

- `w3b_wildcard_ok_match_byte_equal`
- `w3b_named_ok_match_byte_equal`
- `w3b_end_if_both_arms_return_byte_equal`
- `w3b_i64_to_text_byte_equal`
- `w3b_checked_mul_div_full_file_byte_equal`
- `sico_compiler_lowers_u64_to_text_in_while_body_byte_exactly`（含裸 Bool while）

### 2.2 组件发射器

`selfhost/codegen.sico` 的关键落点：

- `cgs_const_hex`（`:3136`）与 `cgs_const_i64_neg_hex`（`:3168`）：固定宽度常量的正负号、十进制上界与 SLEB 边界；
- `cg_i64_to_text_helper_body_hex`（`:253`）：`sico.i64.to_text` core helper；
- `cgs_checked_mul_hex`（`:6139`）：I64/U64 有/无符号乘法及溢出分支；
- `cgs_checked_div_hex`（`:6264`）：I64/U64 有/无符号除法、除零与有符号最小值边界；
- `cgs_to_text_hex`（`:6821`）：共享 I64/U64 文本转换发射。

新增/保持的组件级回归：

- `guest_u64_checked_mul_component_byte_equal`
- `guest_i64_checked_mul_component_byte_equal`
- `guest_u64_checked_div_component_byte_equal`
- `guest_i64_checked_div_component_byte_equal`
- `the_emitter_vocabulary_covers_the_i64_to_text_helper_shape`
- `guest_positive_fixed_width_extreme_constants_component_byte_equal`
- `guest_fixed_width_constant_boundaries_fail_closed`
- `w3b_checked_mul_div_component_byte_equal`

上述组件测试均以 Rust 生产输出为期望、逐字节比较，并对 oracle Component 运行真实 `wasmparser::Validator`。常量拒绝测试覆盖 I64 上界外、U64 溢出、超长十进制、负 U64、负幅值越界、`-0`、前导零、非数字与带引号数字。

## 3. W3-b 严格测量

测量器：`tools/measure-m22-w3b-components.py` / `w3b_measure_accepted_corpus_component_parity`；工件：`selfhost/w3b-component-parity-v1.json`。

```text
W3B_DONE accepted=42 measured=42
W3B_PROBE_EXIT 0
axis component-equal-frozen-drift: 4
axis guest-domain: 37
axis rust-refused: 1
digest frozen-drift: 42
W3B_NOT_CLOSED
```

| 条目 | guest/Rust Component | validator | 冻结摘要 | 结论 |
|---|---|---|---|---|
| `tests/end-to-end/checked-mul-div.sico` | 7,253 B，SHA `74d879d265cc6a37aa9efe857deeefd1c5096f22446de370567ecef985d515e5` | accepted | drift | guest↔Rust 全等，非严格全等 |
| `tests/end-to-end/script-args-echo.sico` | 1,236 B，全等 | accepted | drift | 同上 |
| `tests/end-to-end/script-echo.sico` | 981 B，全等 | accepted | drift | 同上 |
| `tests/end-to-end/script-reject.sico` | 943 B，全等 | accepted | drift | 同上 |

37 条 guest-domain 拒绝分布：

| 身份 | 条数 |
|---|---:|
| `ERR:E-SH-IR-CALL-TARGET` | 11 |
| `ERR:E-SH-IR-MATCH-SHAPE` | 8 |
| `ERR:E-SH-IR-CALL-TYPE` | 5 |
| `ERR:E-SH-IR-EXPRESSION` | 4 |
| `unsupported codegen source shape` | 4 |
| `ERR:E-SH-IR-GWPACK-OTHER` | 2 |
| `ERR:E-SH-IR-CALL-ARITY` | 1 |
| `ERR:E-SH-IR-RETURN-TYPE` | 1 |
| `ERR:E-SH-IR-CALL-SHAPE` | 1 |

唯一 Rust 拒绝为 `tests/end-to-end/for-loop-collections.sico` 的 E2029：循环变量 `k` 在循环结束后离开作用域。

**严格判定**：非空字节 + guest==Rust + validator 只完成轴间全等；W3-b 每条还必须等于冻结 `component_sha256`。42 条冻结摘要均 drift，验证器按合同返回 exit 2 / `W3B_NOT_CLOSED`，没有改写 `selfhost/script-build-corpus-v0.json`。

## 4. 417 站 match 账本

刷新前逐项核对：417 个稳定身份与语义字段均与当前枚举一致，失配仅为行号/函数行号元数据；`general_while_function_ir` 因本片前端改动产生 7 个真实源指纹变化，不能按纯机械漂移跳过。

- 使用 `tools/measure-m22-match-sites-parallel.ps1 -OnlyFunctions general_while_function_ir` 在冻结 bound（256 functions / 1,048,576 bytes）下重测；
- 实测仍为 `guest-refused:FuelExhausted`，没有能力回退；
- 新闭包源 SHA-256：`6663a6bd0cb62a90bf54392555fae4b30df32735fe0d8d025b9834297c49d9ea`；
- `tools/census-m22-match-sites.py --update`：`LEDGER_WRITTEN sites=417 pending=0`；随后 `--check`：`LEDGER_CURRENT sites=417`；
- 所有站点 id/path/function/形参/匹配头/标签/case 形状/verdict/IR SHA/Component SHA/note 零变化；仅 MS-334–MS-340 的源指纹与机械行号变化。

最终分布：95 `ir-equal+component-equal`、290 `ir-equal+component-other:FuelExhausted`、7 `guest-refused:FuelExhausted`、25 `closure-too-large:165fn/1051254B`。

固件新增显式子集模式，与并行探针共用 `SICO_M22_MATCH_GROUPS` 语义；空集和未知组名在测量前 fail-closed，防止零组假绿。最终格式化后重建测试二进制，`general_while_function_ir` 子集固件 1/1 通过（89.48 s）；`every_match_site_is_measured_on_the_component_axis` 通过。未把子集通过表述为 101 组全量串行固件通过。

## 5. 全量回归与残余失败

完整 `selfhost_compiler` 首轮：219 tests，204 passed / 5 failed / 10 ignored（191.43 s）。其中账本失败为机械行号漂移，已由 §4 修复并单独验证。账本刷新后，用 `--skip sico_compiler_reproduces_the_frozen_match_site_ledger` 重跑其余测试：**204 passed / 4 failed / 10 ignored / 1 filtered（75.84 s）**；被跳过的账本固件由 §4 的受改闭包 1/1 与全表结构测试单独覆盖。四项残余失败，不得洗绿：

1. `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`：`ERR:E-SH-IR-RECORD-TYPE`；
2. `sico_compiler_lowers_error_return_variant_construct_byte_exactly`：实际 `ERR:E-SH-IR-CONSTRUCT-VALUE`，期望 `ERR:E-SH-IR-CALL-TYPE`；
3. `sico_compiler_refuses_invalid_set_arm_match_shapes_with_typed_identity`：`wrong-return-kind` **实际被接受并输出 canonical IR**（exit 0），并非 typed 拒绝；这是 fail-closed 缺口，不能用“错误码不同”弱化；
4. `sico_guest_arena_accommodates_full_parser_selfhost_input`：`ERR:E-SH-IR-RECORD-TYPE`。

本机 GNU 链接仍因缺少 `dlltool.exe` / os error 1006 不可用；以上为 `1.100.0-x86_64-pc-windows-msvc`、独立 `target/ct2-msvc` 的内部证据，不替代 GNU CI。未跑出口整轮或独立 CI。

最终检查：`cargo fmt --manifest-path runner/sico-runner/Cargo.toml --package sico-runner -- --check`、`git diff --check`、两个 Python 工具 `py_compile`、`tools/validate-step-0124.ps1` 均通过。根 workspace `cargo fmt --all -- --check` 未通过，差异位于本片未修改的 `sico-app-cli`、`sico-desktop-host`、`sico-language-server`、`sico-runtime` 及临时 `sico-ir` example；没有为消除预存噪声改写这些文件。格式化后 W3-b 定向回归 8 passed / 1 ignored，常量边界 1/1，账本子集固件 1/1。

## 6. 快照与下一步

- HEAD：`2e2c4d48eebb47556aa6b7717a19fbb0ac1b0b59`；
- `selfhost/parser.sico` SHA-256：`e334635682bf9714b8f4cc5212ecd282d21710343bf5985f3c96a55a47efe9a6`；
- `selfhost/codegen.sico` SHA-256：`286368af6580f5d72a3bdd20bd8622c8a8e0dc497969cf3b42d806b0d9265495`；
- match ledger SHA-256：`cce37860da955a6354f0b74f7cca52b81ec4937c159d8853c344750db0712a7d`；
- W3-b artifact SHA-256：`d517e2a768b320523914c6298390a3998bc7ddb3ecb72481db012ec6727eb7d6`。

下一 concrete action：按 37 条 guest-domain 的逐条诊断继续收敛 W3-b，优先处理数量最大的 `CALL-TARGET`（11）与 `MATCH-SHAPE`（8），每条以 canonical IR / Component 逐字节证据推进；冻结摘要 drift 单独留 owner 裁决。四项残余回归与完整 parser 自举输入仍是独立阻塞，不能由本片 4/42 轴间全等替代。

**门禁结论不变：M22 overall NO-GO；门 2 PARTIAL，门 3/6/7 NO-GO。持久目标「持续推进 Sico 项目完成」尚未完成。**
