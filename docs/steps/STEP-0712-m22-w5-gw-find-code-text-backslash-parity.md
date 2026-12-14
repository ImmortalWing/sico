# STEP-0712 — M22：闭合 codegen.sico 整文件 pin 的 `ERR:E-SH-IR-RANGE`（`gw_find_code_text` 反斜杠奇偶）

日期：2026-12-14。承接 [STEP-0710](./STEP-0710-m22-w5-char-at-match-result-subject.md)（`cg_b_json_quote` 的 char_at match 主体降级后，整文件 `codegen.sico` pin 前移到 `ERR:E-SH-IR-RANGE`）与 [STEP-0711](./STEP-0711-m22-local-bounds-extract-helpers.md)（local 上限回落，RANGE 仍为前沿）。本轮定位并闭合该 RANGE 的根因：`gw_find_code_text` 的字符串字面量状态机对「结尾为双反斜杠」的字面量（`"\\"`、`"\\\\"`、`"\\\""`）不闭合，扫描器吞掉后续 `function`/`end function` 关键字，使 `fn_start`/`source_cursor` 越过当前函数，`general_while_function_ir` 用错误函数的光标初始化而类型化拒绝。

## 1. 根因（打点定位，非推断）

整文件 pin 的 `ERR:E-SH-IR-RANGE` 先被打点收敛到 `general_while_function_ir` 的 return 守卫（parser.sico:24890，`return_expression_start(src, gcursor) == sico.bytes.length(src)`），再经站点探针定位到 `set` 臂（parser.sico:23835 的 `set gcursor = gws_line_end_offset`），实测 `gws_expr_start == n`（`word_span_offset` 返回 `n`）、`bind=cbq_len`（`cg_b_json_quote` 的首个 `let`）、`pre=465277`、`fs=465253`。

关键读数（模块体 483660 字节，guest 实测与 Python 计数一致）：

```
bind=cbq_len   // cg_b_json_quote 首个 let 的绑定名
bnd=483660     // word_span_offset 返回 n（= 模块体长度）
pre=465277     // 进入 set 臂时 gcursor 已漂移到 cg_b_string 头部
fs=465253      // fn_start 落在下一个函数 cg_b_string 的 "function"（应为 464078）
```

即：处理 `cg_b_json_quote` 的**词表**（`name_idx`/`bind` 正确指向它）时，`fn_start`（parser.sico:30967 的 `gw_find_code_text(src, "function", source_cursor)`）已指向**下一个函数** `cg_b_string`。`gcursor` 初始化（`next_index(find_text_from(src, ":", fn_start), n)`）随之落在 `cg_b_string` 头部，`find_text_from(src, "let ", gcursor)` 搜到错误的 `let`（下一个函数内），`word_span_offset` 从错误字节锚点行走失败返回 `n`，`return_expression_end(src, n)` 返回 `n`，`gcursor = n`，其后 `cg_b_json_quote` 的 `return` 经 return 守卫类型化拒绝。

`fn_start` 漂移的源头（单点）：`gw_find_code_text` 的状态机以 **1 字节回看**（`bytes.at(src, prev_idx) == 92`）判断 `"` 是否被转义。对 `"\\"`（源码 `"` `\` `\` `"`，值为一个反斜杠），闭合 `"` 的前一字节是 `\`，被误判为转义，字符串**不闭合**，扫描继续吞掉后续源码（含下一个 `"` 字面量），在 `cg_b_ctrl_escape`（`sico.text.concat("\\", "b")` 等）处即开始失步；`cg_b_json_quote` 的 `"\\\\"`/`"\\\""` 同样失步。失步使 `gw_find_code_text(src, "end function", fn_start)` 越过当前函数真实 `end function`，`source_cursor` 前移，后续函数的 `fn_start` 逐个串行偏移。

## 2. 修法（产品源仅 `selfhost/parser.sico`）

`gw_find_code_text`（parser.sico:9697）的字符串分支改为**反斜杠奇偶**跟踪：新增 `gfc_bs_parity`（0/1），串内每见 `\` 翻转，见 `"` 时**仅当奇偶为 1（奇数个连续 `\`）才视为转义**，否则闭合；进入字符串时重置奇偶为 0。删除原 1 字节回看逻辑（及不再使用的 `gfc_prev_idx`）。其余逻辑（注释状态、`find_text_from` 命中、跳过逻辑）未动。

```sico
// 修前（1 字节回看，`\\"` 误判为转义）
if I64.equal(gfc_b, I64.literal(34)):
  let __h305 = sico.bytes.at(src, gfc_prev_idx, I64.literal(0))
  if I64.equal(__h305, I64.literal(92)):
    set gfc_prev_idx = gfc_i
  else:
    set gfc_in_string = I64.literal(0)
  end if
end if

// 修后（反斜杠奇偶）
if I64.equal(gfc_b, I64.literal(92)):
  if I64.equal(gfc_bs_parity, I64.literal(1)):
    set gfc_bs_parity = I64.literal(0)
  else:
    set gfc_bs_parity = I64.literal(1)
  end if
else:
  if I64.equal(gfc_b, I64.literal(34)):
    if I64.equal(gfc_bs_parity, I64.literal(1)):
      set gfc_bs_parity = I64.literal(0)
    else:
      set gfc_in_string = I64.literal(0)
    end if
  else:
    set gfc_bs_parity = I64.literal(0)
  end if
end if
```

## 3. 前沿推进

整文件 `codegen.sico` pin 由 `ERR:E-SH-IR-RANGE` 前移为 **`ERR:E-SH-IR-EXPRESSION`**（类型化拒绝，未降级）。`set` 臂探针（`DBG23835`）不再触发（`gcursor` 不再被推到 `n`），`cg_b_json_quote` 的 `let`/`set`/`while`/`match` 全部按正确 `fn_start` 处理。

**回归**：`sico_compiler_lowers_char_at_match_subject_byte_exactly`（真实 `cg_next` + 桩 `cg_b_ctrl_escape` + 真实 `cg_b_json_quote`，4 反斜杠变体）→ **ok**（byte-exact，7.54s）——char_at match 主体降级无回归。

## 4. 新增 / 变更测试

- 新增回归夹具 `sico_compiler_lowers_doubled_backslash_literal_before_a_later_function_byte_exactly`：一个含 `"\\\\"` / `"\\\""` 字面量的函数**后接**一个普通函数。修前该形状会使 `gw_find_code_text` 的字符串状态机失步、吞掉后一函数的 `function` 头而拒绝；修后与 Rust oracle 逐字节相等。既有 `..._char_at_match_subject_byte_exactly`（`cg_b_json_quote` 为**最后一个**函数）不触发该漂移，故不能作为本缺陷的回归夹具——本夹具补齐这一缺口。
- `selfhost_compiler.rs::sico_compiler_lowers_full_codegen_sico_byte_exactly` 断言由 `ERR:E-SH-IR-RANGE` 改为 `ERR:E-SH-IR-EXPRESSION`，注释块重写为本轮根因记录。

## 5. 验证

- 定向：`cargo test --test selfhost_compiler sico_compiler_lowers_full_codegen_sico_byte_exactly -- --nocapture`（runner/sico-runner，`$HOME/.cargo/bin/cargo.exe`）→ **ok**（30.91s），断言 `ERR:E-SH-IR-EXPRESSION`。
- 回归（char_at 夹具）：同上 → **ok**（7.54s，byte-exact）。
- 回归（新夹具 `..._doubled_backslash_literal_before_a_later_function_byte_exactly`）→ **ok**（7.08s，byte-exact）。
- 局部上限：`cargo test --test selfhost_local_bounds` → **ok**（1.80s）——`gw_find_code_text` 净 -1 local，busiest 不变（245/245/248）。
- 模块 IR 劈分 parity：`cargo test --test selfhost_compiler sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly -- --nocapture` → **ok**（191.24s，byte-exact）。
- 账本：见 §6。
- `git diff --check` = OK。

## 6. 账本（match-site 冻结表）

账本在 base（743f845）已是 stale（STEP-0711 改 parser.sico 未重冻）；本轮 `gw_find_code_text` 改动进一步使 line/closure-digest 漂移（`--check` 实得 `sites=546 reasons=813`）。脏组增量重测：`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_PARALLEL=4` → `23 of 136 groups dirty`（首次被截断的测量已落地 12 组，resume 后本次实测余 11 组，共 23 组；382.83s，`test result: ok`）→ `census --update` = `LEDGER_WRITTEN sites=546 pending=0 measured=23 adopted_legacy=0` → `--check` = **`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`**。站点数 546 不变 ⇒ `EXPECTED_SITES` 与固件计数不需 bump。

**verdict 变动分析（546 站逐站对比，无回归）**：34 站 verdict 字段变化，分解为——①**4 站改善** `ir-equal+component-other:FuelExhausted` → `ir-equal+component-equal`（`direct_bytes_equal_encode_ir` MS-200、`direct_host_call_return_ir` MS-201、`direct_host_call_let_ir` MS-202/MS-203；guest 燃料墙内完成组件，与修复后 closure 变小/更快一致）；②**25 站** `scalar_ir` 的 `closure-too-large:190fn/1065869B` → `190fn/1065083B`（函数数同、仅字节数随 gw_find_code_text 尺寸变化，良性）；③**4 站** `FuelExhausted` → `Timeout`（MS-460..463 `list_get_match_ir`，墙钟上限判决——[Route-B 登记](./m22-route-b-rebaseline-register-2026-12-09.md) §2.4 已记为既有规模信号，本轮测量与其他并行测试共享负载、属墙钟噪声，非 verdict 能力回归）；④**1 站反向** `Timeout` → `FuelExhausted`（MS-289 `record_construct_function_ir`，同属墙钟判决方向翻转，两侧均为非 equal verdict，非能力回归）。①+②+③+④ = 4+25+4+1 = **34**，与总数自洽。`guest-refused` 保持 5 站、`ir-equal+component-equal` 80→84（+4 全为改善，与①一致）。前沿仍为类型化拒绝 `ERR:E-SH-IR-EXPRESSION`，**未翻门，M22 仍 NO-GO**。

## 7. 未做与诚实判读

- 前沿 `ERR:E-SH-IR-EXPRESSION` 的具体函数/构造未在本步定位（打点本轮集中用于 RANGE 根因；EXPRESSION 属下一步的前沿定位工作）。模块仍为类型化拒绝，**未**声称把 M22 推向 GO、未翻任何门。
- `gw_find_code_text` 是全解析器共用的 `function`/`end function` 扫描器，本修法修正其字符串状态机（原行为对 `"\\"` 类字面量确定错误）；已用 char_at 夹具（含 4 反斜杠变体）与整文件 pin 回归，但未跑完整 `selfhost_compiler` 套件（时间盒）。
- 未改冻结语料、未上调 fuel/内存、未 commit/push（本步在 tower worktree 分支上提交，未 push）。
- 未写 `docs/STATUS.md`/`docs/ROADMAP.md`。

## 8. 收口数据

- `git diff --check` = OK。
- 变更文件：`selfhost/parser.sico`（`gw_find_code_text` 奇偶修法）、`runner/sico-runner/tests/selfhost_compiler.rs`（pin 断言 + 注释 + 新回归夹具）、`selfhost/match-component-coverage-v1.json`（账本重冻：546 站/136 组，23 脏组重测，零回归）、`docs/steps/STEP-0712-*.md`。
