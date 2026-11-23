# M22 W3-b 下一片计划：CONSTRUCT-VALUE 族缺口定位（`gw_record_construct_rhs_packed` 既有臂为何未降语料 5 条）

> - created: 2026-11-21
> - owner: M22（W3-b 形状前沿闭合轨）
> - depends: STEP-0643（账本 416 重冻结收口，pending=0）、W3-b nested-return record-construct 实现（commit `8208140`）
> - status: **closed（2026-11-21，STEP-0644 交付，CONSTRUCT-VALUE 族清零）**——本文件订正 5 的 enum-case 假设被实测**证伪**，真病灶 = 裸参数字段值，见下方订正 6 与 [`STEP-0644`](../steps/STEP-0644-m22-w3b-bare-param-construct-field-value-arm.md)

## 1. 形状边界（2026-11-21 W3-b parity 复测诊断 —— **含一次订正**）

STEP-0643 收口后复测 W3-b accepted 语料（42 条，循 STEP-0642 测量器 `w3b_measure_accepted_corpus_component_parity`），分布与基线逐族一致：`component-equal` 2 / guest 形状拒绝 39 / Rust 拒绝 1；**CONSTRUCT-VALUE 仍 5 条全拒**（`capability-state-machine` / `script-file-transform` / `script-fs-escape` / `script-stream-passthrough` / `stream-transform`）。

> **时序确认（2026-11-21，git log）**：实现 `8208140`（2026-11-21 14:20，给 `gw_rhs_packed` 加通用 record-construct 臂 + `construct_lowering` 字段 kind 兼容检查）**晚于**语料冻结 `550059a`（2026-09-24）。本复测跑的是含该 arm 的**新建** guest 组件 ⇒ **arm 对这 5 条语料确定不达**（仍拒 CONSTRUCT-VALUE），非"arm 新加、语料未复测"的陈旧假象。故本片任务 = 定位该 arm 为何对这些形状不达/内部拒，而非重新接线。

> **订正 2（2026-11-21，读 `construct_lowering`/`construct_field_value_ir` 后，实测支撑的病灶收窄）**：`ERR:E-SH-IR-CONSTRUCT-VALUE` **只产自 `construct_field_value_ir`**（`selfhost/parser.sico:12124`/`:12170`/后续 literal 臂）——即某条 record 的**某个字段值**既非可识别 call、也非 string/let/local/param-field/literal 时。而 `construct_lowering`（`:12233`）对每个字段值**先做 call-count 分流**（`construct_field_call_count`:12260 > 0 ⇒ 走 `construct_field_call_ir`:12262 处理 intrinsic 调用字段；否则才走 `construct_field_value_ir`:12283）。⇒ **病灶从"臂缺失"收窄为"某 record 的某字段值形状未被任一臂覆盖"**。仍开放两条（需实测区分）：
> - **(b′) 通用 record 臂内部**：`construct_field_value_ir` 对某字段值返回 `ERR:E-SH-IR-CONSTRUCT-VALUE`，经 `construct_lowering:12284-12285` 上抛、再经 `gw_record_construct_rhs_packed:7499-7500` 上抛 ⇒ 落到前端拒。字段值候选形状：bare 未解析标识符 / 未覆盖的字段值种类。
> - **(a′) 专用 ok/error arm 抢先**：`gw_rhs_packed:7074-7096` 的 `gw_rhs_ok_arm`/`gw_rhs_error_arm`（只降特定 ScriptOutput/ScriptError 字段模式）先跑，对不匹配形状返回 `ERR:` 存入 `grc_err`，而 `:7380-7382` 在通用 record 臂（`:7372`）**之后**才 return `grc_err` ⇒ 专用 arm 的 `ERR:` 可能掩盖通用臂结果。需确认这两 arm 对语料形状返回 `""` 还是 `ERR:`。
>
> **订正 3（2026-11-21，读 `gw_rhs_ok_arm` 后）**：`gw_rhs_ok_arm`（`:5290`）是 `gw_ok_wrap_rhs_packed` 的**薄委派**——`ERR:` 原样返回、空串返回 `""`（`:5292-5298`），**自身不产 `ERR:E-SH-IR-CONSTRUCT-VALUE`**（该码全仓只产自 `construct_field_value_ir`）。⇒ 候选 **(a′) 排除**，**(b′) 是唯一活路径**：CONSTRUCT-VALUE 来自**通用 record 臂内部**——`construct_lowering` 对某条 record 的**某个字段值**走 `construct_field_value_ir`（非 call 字段）却无法降级 ⇒ 返回该码、经 `:7499-7500` 上抛到前端拒。
>
> **订正 5（2026-11-21，读真实最小语料 —— 病灶精确到 record+field）**：读 `script-fs-escape.sico` / `script-file-transform.sico`（最小两条 CONSTRUCT-VALUE）证实：它们的 `ok(ScriptOutput(stdout: sico.text.encode(...), ...))` **正是 bisect 探针里成功发射 2016 B 的形状** ⇒ `ScriptOutput` 不是病灶。真病灶 = 同文件的 **`return error(ScriptError(code: ScriptErrorCode.DomainError, message: message))`**（`script-fs-escape.sico:25`）——`ScriptError` 的字段值：
> - `code: ScriptErrorCode.DomainError` = **qualified enum case 引用**（4 token `ScriptErrorCode` `.` `DomainError`）。`construct_field_value_ir` 四token臂 `:12128` → `cfv_first`=`ScriptErrorCode` 非参数 ⇒ 走 `construct_enum_case_ir`（`:12163`）⇒ 该函数（`:548`）要求 `enum_case_declared(cei_key)`（`:559`，key=`"ScriptErrorCode.DomainError"`）才产 instruction，否则返回 `""` ⇒ `:12170` CONSTRUCT-VALUE。**候选**：`enum_case_declared` 对该 qualified key 未命中（enum 表未收录 / key 拼装不匹配），或 `ScriptError` 走 record 臂时 payload 门/字段处理有前置问题。
> - `message: message` = 裸参数名（应走单token 参数 cell 臂，通常非病灶）。
>
> **下一会话开工项（可立即红-first）**：①`script-fs-escape.sico:25` 的 `error(ScriptError(code: ScriptErrorCode.DomainError, message: message))` 与 Rust oracle 对拍（`sico build --profile script-v0`）确认 oracle 接受、guest 拒 ⇒ 红锚；②查 `enum_case_declared` 对 `ScriptErrorCode.DomainError` 是否命中（读 enum 声明表构建 + 该 key 拼装）；③若 enum case 臂 OK 则回到 `ScriptError` 走 record 臂的 payload/字段门。**订正**：本文件订正 4 的 `sico.bytes.literal` 探针 case 是**臆造 intrinsic**（grep 证 parser.sico 无此名），其 CONSTRUCT-VALUE 是"未知名"信号、非真病灶；真锚 = 本条的 `ScriptError.code` enum case 字段。

> **订正 6（2026-11-21，STEP-0644 结案 —— 订正 5 的 enum-case 假设被实测证伪）**：红-first 对拍证实 oracle **接受** `script-fs-escape.sico`、guest 拒 CONSTRUCT-VALUE。多轮最小 fixture bisect + oracle `rust_ir` dump 实测定位真病灶：**不是** `code: ScriptErrorCode.DomainError` 的 enum-case 臂（`construct_enum_case_ir`/`enum_case_declared` 对同文件声明的 enum **正常命中**、正常发 `variant` op），而是 **`message: message` 裸函数参数作 record 字段值**——`construct_field_value_ir` 单 token 臂只处理 string / let-binding / let-cell（`construct_local_index` 只扫 `let`/`set`），**缺裸参数分支** ⇒ 落 CONSTRUCT-VALUE。oracle 对该形状发 `{"op":"read_local","local":<参数序号>,"ty":<参数类型>}`。**修复（STEP-0644）**：单 token 臂补裸参数分支（`binding_parameter_index`<param_count ⇒ 发 `read_local`，local=参数序号、kind=`binding_parameter_kind`），窄路由 typed refusal 全保留。**结果**：CONSTRUCT-VALUE 5 条语料全部推进到下一形状前沿（GWPACK-OTHER / MATCH-SHAPE×2 / CALL-TARGET / EXPRESSION），族清零；账本 416→417 重冻结（新站 verdict `ir-equal+component-equal`）。**遗留（正交）**：`sico_compiler_lowers_error_return_variant_construct_byte_exactly` pin 仍红（预存红，stash@HEAD `8208140` 验证同样失败）——其 `wrong_case` 用未声明 case `ResourceLimit` 期望 CALL-TYPE，实发 CONSTRUCT-VALUE（fail-closed typed refusal，正确）；改 pinned 诊断需 owner 授权，未擅动。

最小锚（最小 CONSTRUCT-VALUE 条目，57 行 / 1725 B）：[`tests/end-to-end/script-file-transform.sico`](../../tests/end-to-end/script-file-transform.sico)
- `:25` `return error(ScriptError(code: ..., message: message))` — record 作 `error` intrinsic 实参（**该臂应已覆盖、却仍拒 ⇒ 病灶在门/深度/路由**）
- `:31` `return ok(ScriptOutput(stdout: ..., stderr: ..., exit_code: ...))` — record 作 `ok` intrinsic 实参，且字段值含 `sico.text.encode`/`I64.literal` intrinsic 调用

## 2. 开工前置（按 AGENTS §10.2 单写入方 + §7 纪律）

1. 取 STEP 号前先核对 [`docs/steps/README.md`](../steps/README.md) 与 [`docs/ledger/status-log.md`](../ledger/status-log.md) 最新号（当前 M22 线到 STEP-0643）。
2. `selfhost/parser.sico` 单写入方：开工/收尾记录 HEAD、worktree diff、文件 SHA；并发改动后重验证最新快照。
3. **先做定位（本片第一步，勿跳过）**：在最小锚 `script-file-transform.sico` 上加**临时诊断**（或用 runner 内 in-process `run_guest_with_args` 复现并打 `--emit-ir-plan`/前端 trace），确定 5 条拒的是 **(a)/(b)/(c)** 哪一条。**读码不足以定论**（本文件初稿即因只读推断而误判），必须实测拒绝身份。
4. **会失败-先行**：定位后写最小差分测试，断言最小锚的 `ok(...)`/`error(...)` 实参 record 构造与 Rust oracle canonical IR **逐字节等同**（改前 guest 报 `ERR:E-SH-IR-CONSTRUCT-VALUE`，改后转 lowered）。红钉落 `runner/sico-runner/tests/selfhost_compiler.rs`。
5. 读 oracle 侧对应形状的降级（`sico-semantics` / `sico-codegen-wasm`），确认 record 实参 + 字段值如何展平为 construct 指令 + result/variant 包装。

## 3. 实现切片（预估，**以定位结果为准**）

1. 依定位 (a)/(b)/(c) 修对应点：payload 门放宽（若确为合法 payload 形状）/ `construct_lowering` 增补字段值形状臂 / RHS 路由补委派。
2. 保持窄路由 typed refusal 全保留（越界形状照旧 `ERR:E-SH-IR-CONSTRUCT-VALUE`）。
3. 字节等同闸门：红钉转绿 + 既有 construct 族 byte-exact pin（`ok_return_construct` / `call_in_a_construct_field` / step0519 / step0520 / result_match_bound）全不回归。

## 4. 账本影响（必做收尾，循 STEP-0643 纪律）

新增降级臂会带新的 `U64.checked_add` 守卫 ⇒ 账本 416→417+。收尾须：
- census `EXPECTED_SITES` + rule 更新；两处固件计数断言同步；
- `census --update`（新站 pending）→ 外科式 `SICO_M22_MATCH_GROUPS=<新函数>` 跑只读探针 `sico_compiler_probes_the_match_site_closure_bound`（`--exact --ignored`，冻结 bound 未覆盖）实测新组 verdict → `SICO_M22_MATCH_ACTUAL=<report> --update` ⇒ `pending=0`、`--check` = `LEDGER_CURRENT`；
- 组件轴若 `FuelExhausted` 按既有口径诚实记、不上调限额（owner D-B）。

## 5. 解锁面（预估，需实测确认）

此臂有望解锁 5 条 CONSTRUCT-VALUE 中的部分（`ok`/`error` 实参 record 形状）。若某条仍拒，其拒绝身份会精确落到下一形状前沿（如 record 字段值本身含嵌套调用 / 多层 record），据实测身份再定后续片。**不预支解锁数**，以复测 `component-parity` 分布的实测位移为准。

## 6. 诚实边界

- 本片是 W3-b 39 条形状前沿中的**一族一刀**，闭合它不等于 W3-b 闭合（CALL-TARGET 12 / MATCH-SHAPE 8 / CALL-TYPE 5 等族仍开放）。
- 全量 `selfhost_compiler` 套件 / 出口整轮电池 / 独立 CI 另计。
- 未翻任何门；M22 overall 仍 NO-GO 直至门 2/3/6/7 全闭合。
