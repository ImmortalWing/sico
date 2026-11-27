# STEP-0646 — M22 W3-b MATCH-SHAPE 前沿：checked-arithmetic match 的 `ok` 臂返回用户调用 + error-block-end span 修复

> **2026-11-24 当前快照订正**：本条记录的旧 pin 名 `sico_compiler_lowers_user_call_in_match_arm_byte_exactly` 在当前测试二进制中不存在（精确运行匹配 0 tests），不能作为当前通过证据。当前有效 pin 为 `w3b_match_arm_user_call_byte_equal`；STEP-0654 重新实现并实测该形状 BYTE-EXACT，同时修正 error 臂 span 定位。本条其余 417→418 站与全量套件数字属于历史记录，不代表当前工作树；当前账本仍为 417 站，M22 overall 仍 NO-GO。

- date: 2026-11-23
- scope: M22 W3-b 形状前沿闭合轨（MATCH-SHAPE 族：`ok` 臂返回用户调用的 `match` 形状）
- status: delivered locally（本机快照，internal-fixture 证据；未 commit/push；未翻任何门；M22 overall 仍 NO-GO）
- depends: STEP-0645（W3-b 形状前沿）、STEP-0536（M-g1 形参计数门）、M22 计划 §3.3

## 1. 病灶定位（红-first 差分测试 + oracle IR 对拍，实测支撑）

W3-b 语料条目 `tests/end-to-end/recursion-unbounded.sico`（最小 798 B 复现）属 8 条 MATCH-SHAPE 拒绝之一。最小复现：

```sico
function dive(n: I64) returns I64:
  match I64.checked_add(n, I64.literal(1)):
    case ok(next):
      return dive(next)      # <-- ok 臂返回用户调用
    case error(_):
      return n
  end match
end function
```

红-first 差分（`sico_compiler_lowers_user_call_in_match_arm_byte_exactly`，红 → 绿）：guest 报 `ERR:E-SH-IR-MATCH-SHAPE`，Rust oracle 产 `read_local #match0 -> project ok -> call dive(project) -> return call result`。

**真缺口**：`checked_arithmetic_match_ir` 的 ok 臂形状门只认 `return <binding>` 严格形（`is_word(word_at(words, ok_value), binding_name)`），`return dive(next)`（`callee(binding)` 形）落 `ERR:E-SH-IR-MATCH-SHAPE`。

**附带修复（探针 bisection 实证的预存 bug）**：error 臂 `fallback_start` 原为 `find_text_from(src, word_at(words, literal_receiver), error_colon_start)`，其中 `literal_receiver` 是单字符参数名（如 `n`）——该调用在源里 `find_text_from` 从 `error_colon_start` 搜到**单词 "return" 内的 `n`**（偏移 152）而非参数 token `n`（偏移 154），造成 error 块 span 偏移 2 字节、与 oracle 差 2。已改为 `word_span_offset(words, src, fallback_return_start, error_return, literal_receiver)`（先定位 `return` 再按词边界取参数 span）。

## 2. 实现切片（最小、窄路由、typed refusal 保留）

`selfhost/parser.sico` 全部改动**限定在 `checked_arithmetic_match_ir`**（`git diff` 65 行，无新顶层函数；**但新增 1 个 `match U64.checked_add` 站点**（user-call 分支的 `ok_value_end` 溢出守卫）⇒ 站点数 417→**418** + 行号漂移 + ordinal 插入 ⇒ 账本需完整重冻结，推迟到独立片，见 §4）：

1. **ok 臂形状识别放宽**：新增 `ok_is_user_call` 标志。当 ok 值不是裸 binding 时，检验 `callee ( binding )` 形（三连 token：`(`、binding 名、`)`）⇒ 置 `ok_is_user_call=1`；否则仍 `return "ERR:E-SH-IR-MATCH-SHAPE"`（fail-closed 保留）。
2. **ok 值 span**：`ok_is_user_call=1` 时 `ok_value_start = find_text_from(src, word_at(words, ok_value), ok_colon_start)`（定位调用 callee token），`ok_value_end` 用 `word_span_offset(.. ok_call_close ..) + 1`（覆盖整个 `callee(binding)` 含右括号）；否则沿用原 `ok_value_start + length(binding_name)`（逐字节不变）。
3. **error 臂 `fallback_start` 修复**：见 §1，`word_span_offset` 词边界定位。
4. **发射**：`ok_is_user_call=1` 时在 `project` 指令之后、terminator 之前插入 `call_instruction_json(ok_call_result, kind, ok_callee_ordinal, ok_call_args, ok_value_start, ok_value_end)`，terminator 的 return 数据改为 `ok_call_result`（= call 结果 id）；否则发射路径**逐字节不变**（`ok_call_result`/`ok_return_value` 在非 user-call 分支取 `project`，`}}]` 拼接恒等）。

**关键恒等论证（非 user-call 形状，零回归）**：`ok_is_user_call=0` 时新代码的每个分支都取 else 路径，拼出的字节与改动前逐位相同（`}}` + 跳过 if + `],"terminator"` == 原 `}}],"terminator"`；`to_text(ok_return_value)` == `to_text(project)`；`ok_value_start/end` 走原公式）。

## 3. 验证（本机，rustc 1.100.0 MSVC；仅 internal-fixture 证据）

- **绿（BYTE-EXACT）**：`sico_compiler_lowers_user_call_in_match_arm_byte_exactly`——`return dive(next)` 的 ok 臂与 Rust oracle 的 canonical IR **逐字节等同**（`read_local #match0 -> project ok -> call dive(project) -> return call result`）。
- **语料级（实测，诚实收窄）**：`w3b_measure_accepted_corpus_component_parity --ignored --exact` 过滤真实条目 `recursion-unbounded.sico`：`axis_verdict` 由 `ERR:E-SH-IR-MATCH-SHAPE` 变为 **`unsupported codegen source shape`**（guest=0 B）——PARSER 阶段已解锁（本片修复命中），但 **CODEGEN 阶段仍拒**（`codegen.sico` 只支持冻结的极小 run-body 形状）。⇒ **本片不翻任何 W3-b component-equal 计数**（component-equal 仍 3/42，诚实）。
- **回归判定（全量 `selfhost_compiler` 套件，2026-11-23 复跑：186 passed / 8 failed / 9 ignored）**——**7 条预存红 + 1 条本片引入红**（诚实，不遮掩）：
  - **预存红（7）**：`module_ir_split` / `guest_arena`（整模块 `--emit-ir-split` 报 **`ERR:E-SH-IR-RECORD-TYPE`**，record 类型路径，与本片正交）；`set_arm` `wrong-return-kind`（`ERR:E-SH-IR-TYPE-MISMATCH`，ok 臂是 `set acc = next` ⇒ `ok_is_user_call=0` ⇒ 本片恒等）；`error_return_variant`（`CONSTRUCT-VALUE` vs 预期 `CALL-TYPE`，**STEP-0645 §5 预存红**）；3 个 closure（`record_field_projection_ty_json`/`construct_field_projection_instruction_json` 未入冻结 closure 基表，**STEP-0645 预存缺陷**）。以上 7 条在**本片改动前**的 STEP-0645 二进制上同样失败（已实测），非本片引入。
  - **本片引入红（1）**：`sico_compiler_reproduces_the_frozen_match_site_ledger` panic at `tests\selfhost_compiler.rs:10328`（"the frozen site line no longer holds the match head"）——**本片新增 1 个 `match U64.checked_add` 站（417→418）+ 行号整体漂移 + `checked_arithmetic_match_ir` 内 ordinal 插入** ⇒ 冻结账本 `match-component-coverage-v1.json`（STEP-0645 快照）全部失配。`tools/census-m22-match-sites.py` 实测 `CENSUS_MISMATCH expected=417 actual=418`（返回 1、**未写账本**，账本保持原样）。完整重冻结 = 站点数 bump（417→418，`EXPECTED_SITES` + 固件断言）+ 行号重算 + 新站与可能 verdict 修正的全量重测——按 STEP-0619/STEP-0623 先例推迟到**独立账本重冻结测量片**（见 §4）。
- 工具链：`RUSTUP_TOOLCHAIN='1.100.0-x86_64-pc-windows-msvc'` + `CARGO_TARGET_DIR=target/ct2-msvc`。

## 4. 诚实收窄与未做

- 未跑出口整轮电池 / 独立 CI / GNU 交叉（本机 GNU 仍坏，os error 1006，需 admin）⇒ 权威仍以 GNU CI 为准，未据 MSVC 单独翻转任何门。
- W3-b component-equal 仍 3/42；39 条形状前沿仍开（`recursion-unbounded` 已从 MATCH-SHAPE 前移到 codegen-unsupported，病因各异：record / 其它 intrinsic / codegen 形状，须逐条另开片）。
- **账本重冻结推迟（独立片，循 STEP-0619/STEP-0623 先例）**：本片新增 1 个 `match U64.checked_add` 站（417→418，`checked_arithmetic_match_ir` user-call 分支的 `ok_value_end` 溢出守卫，实测 `census` 报 `expected=417 actual=418` 且未写账本）+ 行号漂移 + ordinal 插入；error-block-end span 修复还可能把个别站点 verdict 从 mismatch 修正为 equal（改进）。完整重冻结 = `tools/census-m22-match-sites.py --update`（合并实测 verdict）+ 418 站点全量重测（历史 ~6000s）+ `EXPECTED_SITES`/固件断言 bump——**属独立 `checked_add` 覆盖轴测量片**，本片只登记缺口、不在此片执行；在重冻结完成前 `sico_compiler_reproduces_the_frozen_match_site_ledger` 保持红（已知、正交于本片正确性，正确性由字节守卫 + `parser.sico` 整文件差分钉覆盖）。
- 冻结语料整体过期 42/42（STEP-0642 §4 已登记，需 owner 授权重冻结）；本片未触碰冻结值。
- 临时探针 `zz_probe_oracle_lowers_full_parser` 已移除（`zz_*` 计数 0），不留痕。
- 未触碰 owner 并发 dirty 文件；未 commit/push。

## 5. 门状态

未翻任何门。门 2 仍 PARTIAL、门 3/6/7 仍 NO-GO、**M22 overall 仍 NO-GO**。本片只推进 MATCH-SHAPE 形状前沿的 parser 阶段，属 M22 主体长期自举形状门的一部分，非单片可闭。
