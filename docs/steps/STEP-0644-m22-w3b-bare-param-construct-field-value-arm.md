# STEP-0644 — M22 W3-b 裸参数 construct 字段值臂（`construct_field_value_ir` 参数 `read_local`）与账本 416→417 重冻结

- date: 2026-11-21
- scope: M22 W3-b 形状前沿闭合轨（CONSTRUCT-VALUE 族）
- status: delivered（本机快照，internal-fixture 证据；未 commit/push；未翻任何门；M22 overall 仍 NO-GO）
- depends: STEP-0642（W3-b 组件级 parity 测量器）、STEP-0643（match-site 账本 416 重冻结）、commit `8208140`（`gw_record_construct_rhs_packed` 嵌套返回 record 构造降级）

## 1. 病灶定位（多轮 bisect + oracle IR 对拍，实测支撑）

STEP-0643 收口后复测 W3-b accepted 语料，**CONSTRUCT-VALUE 5 条全拒**（`capability-state-machine` / `script-file-transform` / `script-fs-escape` / `script-stream-passthrough` / `stream-transform`）。定位结论（每步实测，非读码推断）：

1. **红锚**：`sico build --profile script-v0 tests/end-to-end/script-fs-escape.sico` **oracle 接受**（EXIT=0，built component），guest 经 `run_guest_with_args(--emit-component-hex)` **拒** `guest-domain:invalid-input:ERR:E-SH-IR-CONSTRUCT-VALUE`（parity 测量器 `axis_verdict`）。
2. **bisect 收窄**：构造最小 fixture 逐形状隔离——`ok(ScriptOutput(stdout: sico.text.encode(...)))`（字段值全 intrinsic call，走 `construct_field_call_ir`）**成功发射**；含 `message: message`（**裸函数参数**作 record 字段值）的变体**复现 CONSTRUCT-VALUE**。5 条语料**全部**含 `error(ScriptError(code: ScriptErrorCode.X, message: ...))` 形状。
3. **oracle IR 对拍**（临时 dump 探针，已移除）：oracle 对裸参数字段值 `message: message` 发 `{"result":0,"ty":{"kind":"string"},"op":"read_local","local":0}` —— **参数序号作 local index、kind 来自参数类型**；对 `code: ScriptErrorCode.DomainError` 发 `variant` op（该臂已工作）。
4. **精确病灶**：`selfhost/parser.sico` 的 `construct_field_value_ir`（单 token 臂，`:12081`）只处理 **string / let-binding（`local_binding_index`） / let-cell（`construct_local_index`，只扫 `let`/`set`）**，**缺裸函数参数分支** ⇒ 落 `:12124`（改动前）/`:12142`（改动后）`ERR:E-SH-IR-CONSTRUCT-VALUE`。同文件 `gw_rhs_error_arm`（`:5420`）是硬编码 `ScriptErrorCode.InvalidInput` + string-literal message 的**窄专用臂**，覆盖不了语料的 `DomainError`/`ResourceLimit`/`Cancelled` + param/literal message ⇒ 回落通用 record 臂（`gw_record_construct_rhs_packed`，commit `8208140`）仍拒。

## 2. 实现切片（最小、窄路由、typed refusal 全保留）

`selfhost/parser.sico` `construct_field_value_ir` 单 token 臂，在既有 let-cell 检查**之后**、`ERR:E-SH-IR-CONSTRUCT-VALUE` 兜底**之前**，新增**裸参数分支**（+18 行）：

- `binding_parameter_index(words, name_idx, cfv_first)` `< parameter_count` ⇒ 取 `binding_parameter_kind(...)`；
- kind 以 `ERR:` 开头 ⇒ 原样返回（窄路由 typed refusal 保留）；kind 为空 ⇒ 继续落到兜底 CONSTRUCT-VALUE（越界形状照旧拒）；
- 否则发 `read_local_instruction_json(result_id, kind, param_idx, offset, end)`，`local = 参数序号`（与 oracle `read_local local:0` 逐字节对齐，复用 `construct_expression_kind:11625` 既有参数惯例）。

唯一新增 `U64.checked_add` 是 `cfv_param_end` end-offset 守卫 ⇒ 一个新 match 站（见 §3）。语义上这是补齐 oracle 已有、guest 缺失的**合法形状**，非放宽任何门。

## 3. 账本 416→417 重冻结（循 STEP-0643 纪律）

新分支的 `checked_add` 落在 `construct_field_value_ir` ⇒ 一个新 `match U64.checked_add` 站。重冻结：

1. `tools/census-m22-match-sites.py` `EXPECTED_SITES` 416→417 + rule 补第 417 来源（bare-parameter construct-field route）；
2. 固件两处计数断言（`:10228` / `:10378`）+ 两处文档串（`:10397` / `:10412`）416→417；
3. `census --update` ⇒ `LEDGER_WRITTEN sites=417 pending=1`；
4. **外科式实测新组**：`SICO_M22_MATCH_GROUPS=construct_field_value_ir` 跑只读探针 `sico_compiler_probes_the_match_site_closure_bound`（`--exact --ignored`，写独立 `actual-probe.json`）⇒ 新组 verdict = **`ir-equal+component-equal`**（**完全闭合**，非 FuelExhausted）；
5. `SICO_M22_MATCH_ACTUAL=actual-probe.json census --update` ⇒ **`LEDGER_WRITTEN sites=417 pending=0`**、`--check` = **`LEDGER_CURRENT sites=417`**。

## 4. 验证（本机，仅 internal-fixture 证据）

- **账本守卫** `every_match_site_is_measured_on_the_component_axis`（断言 417）**绿**。
- **construct 族 byte-exact pin**：`record_construct` / `ok_return_construct` / `call_in_a_construct_field` / `refuses_unresolved_record_constructs` / `match_construct_truth` / `result_match_bound_ok_payload` **全绿**；`step05xx` 一批（含 `step0519`/`step0520`）**全绿**。
- **W3-b parity 复测**（`w3b_measure_accepted_corpus_component_parity`，过滤 5 条 CONSTRUCT-VALUE 语料）：**5/5 全部推进到下一形状前沿** —— `capability-state-machine`→`GWPACK-OTHER`、`script-file-transform`→`MATCH-SHAPE`、`script-fs-escape`→`MATCH-SHAPE`、`script-stream-passthrough`→`CALL-TARGET`、`stream-transform`→`EXPRESSION`。**CONSTRUCT-VALUE 族清零**，残余拒全是账本已登记的 W3-b **其他族**（本片不预支其解锁）。

## 5. 诚实收窄

- **`sico_compiler_lowers_error_return_variant_construct_byte_exactly` 仍红（预存红，非本片引入）**：该 pin 的 `wrong_case` 用 `ScriptErrorCode.ResourceLimit` 但 enum 只声明 `InvalidInput`，期望 guest 发 `CALL-TYPE`；而 `gw_rhs_error_arm` 硬编码 `InvalidInput` ⇒ `ResourceLimit` 回落通用 record 臂 ⇒ 发 `CONSTRUCT-VALUE`。**已用 `git stash` 在 HEAD `8208140`（无本片改动）验证同样失败**（CONSTRUCT-VALUE vs CALL-TYPE）⇒ 既有缺口、与裸参数臂正交，留下一片处置。
- 本片只清零 CONSTRUCT-VALUE 族；GWPACK-OTHER / MATCH-SHAPE / CALL-TARGET / EXPRESSION 等 W3-b 其他族仍开放。
- 未跑全量 `selfhost_compiler` 套件 / 出口整轮电池 / 独立 CI；账本只外科式实测 1 个新组，未重跑整轮 417 组（~130 min 燃料重型）。
- 临时 bisect fixture（`selfhost/fixtures/w3b-*.sico`）与 dump/探针测试**已全部移除**，不留痕。
- 单机快照；未触碰 owner 并发 dirty 文件（`AGENTS.md` / `m22-agents-addenda-archive.md`）；未 commit/push。

## 6. 门状态

未翻任何门。门 2 仍 PARTIAL（语料覆盖仍以 guest 形状前沿为主体缺口）、门 3/6/7 仍 NO-GO、**M22 overall 仍 NO-GO**。本片闭合 W3-b 39 条形状前沿中的**一族**（CONSTRUCT-VALUE），不等于 W3-b 闭合。
