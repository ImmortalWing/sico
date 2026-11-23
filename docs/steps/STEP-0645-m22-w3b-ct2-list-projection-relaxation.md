# STEP-0645 — M22 W3-b CT2 收尾：List 字段投影放宽 + join intrinsic 识别（CT2 闭合）

- date: 2026-11-23
- scope: M22 W3-b 形状前沿闭合轨（CT2 差分测试）
- status: delivered locally（本机快照，internal-fixture 证据；未 commit/push；未翻任何门；M22 overall 仍 NO-GO）
- depends: STEP-0642（W3-b 组件级 parity 测量器）、STEP-0644（裸参数 construct 字段值臂）、owner 2026-11-23「放宽边界」裁决

## 1. 病灶定位（红-first CT2 差分测试 + oracle IR 对拍，实测支撑）

CT2 红钉形状（`runner/sico-runner/tests/selfhost_compiler.rs:sico_compiler_lowers_nested_intrinsic_construct_field_byte_exactly`）：`ok(ScriptOutput(stdout: sico.text.encode(sico.text.join(input.arguments," ")), exit_code:0))`。目标 = guest canonical IR 与 Rust oracle **逐字节等同**，内层 `frobnicate` 用户函数仍须 `CALL-TARGET`（窄路由不放宽的对照）。

定位结论（每步实测，非读码推断）：

1. **方案 A 前提被证伪**：CT2 病灶**不在** `construct_expression_parts` 的嵌套展平机制——嵌套降级本就正确。红-first 探针实证：改动前 guest 对 CT2 报 **`ERR:E-SH-IR-CONSTRUCT-VALUE`**（非 objective 预估的 `CALL-TARGET`），且内层 `encode(join(input.arguments," "))` 早已转 lowered。
2. **真缺口 = 两个**：①`input.arguments` 是 **`List[Text]` 字段投影**作 join 的内层参数——`construct_field_value_ir` 无对应分支 ⇒ `join(input.arguments," ")` 落 `ERR:E-SH-IR-CONSTRUCT-VALUE`；②`join` 未被识别为 intrinsic（`construct_intrinsic_kind`/`construct_intrinsic_parts` arity 表缺 join 臂）。
3. **oracle IR 对拍**（临时 dump 探针，已移除）：oracle 对 `input.arguments`（List 字段投影）发 `{"kind":"list","data":{...}}` ty 的 `project` op，非扁平 kind。

## 2. owner 裁决（2026-11-23）：放宽边界

原 objective 把「非 intrinsic 嵌套照旧 ERR: typed refusal」列为硬边界。CT2 实证缺口是 **List 字段投影 + join intrinsic 识别**（非嵌套展平）。owner 裁决「放宽边界」⇒ 授权把 List 字段投影（`input.arguments` 类）纳入 construct 表达式投影的合法形状；**named-type 字段 / 更深嵌套 / 本地 cell 字段投影仍 fail-closed**（见 §4）。

## 3. 实现切片（最小、窄路由、typed refusal 保留）

`selfhost/parser.sico` 三处改动，全部限定在 **construct 表达式投影路径**：

1. **新增 3 个 helper**（`construct_project_instruction_json` 之前）：
   - `record_field_projection_ty_json(words, record_name, field_name)`：scalar 走既有 `record_field_kind` 扁平 kind；`List[<scalar>]` 产 `{"kind":"list","data":{"kind":...}}`；named-type / 更深嵌套返回 `""` fail-closed；
   - `record_field_list_inner_scalar_kind(words, record_name, field_name)`：读 `List [ inner ]` 内层标量 kind；
   - `construct_field_projection_instruction_json(result_id, ty_json, base_idx, field_name, dot_offset, field_end)`：吃**完整 ty JSON** 的 project 构造器（区别于只吃扁平 kind 字符串的 `construct_project_instruction_json`）。
2. **投影点替换**：仅 `construct_expression_parts` 内 `record_field_kind`→`record_field_projection_ty_json`、`construct_project_instruction_json`→`construct_field_projection_instruction_json`。`construct_expression_parts` 唯一调用者 = `construct_intrinsic_parts`；`let`/`set`/主函数体不经过它 ⇒ **不波及本地 cell**（STEP-0613g 本地 cell 边界仍绿佐证）。
3. **join intrinsic 识别**：`construct_intrinsic_kind` join→`"string"`；`construct_intrinsic_parts` arity 表 join→2。

## 4. 精确放宽范围（保留的 fail-closed 边界）

- **本地 cell 字段投影**：`construct_expression_parts` 不在本地 cell 路径 ⇒ STEP-0613g `refuses_local_cell_field_projection` 仍绿；
- **named-type 字段**：`record_field_projection_ty_json` 对 named-type 返回 `""` ⇒ 照旧拒；
- **更深嵌套**（`List[List[...]]` 等）：只处理一层 `List[<scalar>]` ⇒ 更深返回 `""` 拒；
- **内层非 call**：CT2 的 `frobnicate` 用户函数内层仍 `CALL-TARGET`（对照保留）。

## 5. 两次自伤事故（诚实记录，均已修复）

1. **CRLF 行尾事故**：用 Python **文本模式**写 `parser.sico` 把整文件转 CRLF ⇒ `parser_function_text` 搜 `\nend function\n` 抓到（CRLF 文件里是 `\r\nend function\r\n`）⇒ 7 个 step05 parser 测试 panic。**已二进制模式转回 LF**（收尾复核 `CRLF count: 0`）。教训：全程二进制模式写。
2. **误删 bare-param hunk**：误跑 `git checkout -- selfhost/parser.sico` 删掉 STEP-0644 在途的**未提交** bare-param hunk（不在 HEAD 也不在 stash）⇒ 已从早前捕获的 git diff 逐字重建（`construct_field_value_ir` 单 token 臂 `cfv_param_idx` 块，18 行）。

## 6. 验证（本机，rustc 1.100.0 MSVC；仅 internal-fixture 证据）

- **CT2 pin 绿（BYTE-EXACT）**：`encode(join(input.arguments," "))` 与 `rust_ir` 逐字节等同；内层 `frobnicate` 仍 `CALL-TARGET`。
- **construct 族**：**6 绿 / 1 红**（唯一红 `error_return_variant_construct` = STEP-0644 §5 预存红，正交、本片未修）。
- **step05xx**：**16 绿**（含 STEP-0613g 本地 cell 边界仍绿 ⇒ 放宽未碰本地 cell）。
- **账本**：**`LEDGER_CURRENT sites=417 pending=0`**（本片无新 `match U64.checked_add` 站 ⇒ 无需 417→418 重冻结）；refreeze diff 验证 386 处行号变化 / **0 处非行号变化**（`match-component-coverage-v1.json` 仅行号 refreeze）。
- 工具链：workspace crate 要求 rustc 1.100 ⇒ `RUSTUP_TOOLCHAIN='1.100.0-x86_64-pc-windows-msvc'` + `CARGO_TARGET_DIR=target/ct2-msvc`。

## 7. W3-b parity 实测（诚实收窄，不预支）

`w3b_measure_accepted_corpus_component_parity --ignored --exact`（写 tempdir，不碰 frozen 报告）：accepted=42，**component-equal=3**（`script-args-echo`/`script-echo`/`script-reject`，本就过、非本片解锁），**CALL-TARGET 仍 11**（bit-ops-bitboard/control-flow-counter/modules-report/record-copy-on-write/record-list-field/record-nested/script-http-request/script-json-filter/script-stream-passthrough/script-task-pair/script-word-count）。

⇒ **本片 corpus 解锁数 = 0（诚实）**。剩余 11 条 CALL-TARGET 病因各异（user-call / record / 其它 intrinsic），**不走 List 投影路径**，须逐条另开实现片。

## 8. 门状态

未翻任何门。门 2 仍 PARTIAL、门 3/6/7 仍 NO-GO、**M22 overall 仍 NO-GO**。CT2 闭合 ≠ W3-b 闭合：W3-b 39 条形状前沿仍开放（CALL-TARGET 11 / MATCH-SHAPE 8 / CALL-TYPE 6 / 其余）。

## 9. 诚实收窄

- 未跑全量 `selfhost_compiler` 套件 / 出口整轮电池 / 独立 CI。
- GNU 构建本机仍坏（os error 1006，机器级需 admin）⇒ 本片全程 MSVC 交叉验证；**权威仍以 GNU CI 为准**，未据 MSVC 单独翻转任何门。
- `error_return_variant_construct` 预存红未修（正交，STEP-0644 §5 登记）。
- 临时 CT2 探针 / dump 测试 / `zz_*` 临时测试**已全部移除**，不留痕。
- 未触碰 owner 并发 dirty 文件；未 commit/push。
