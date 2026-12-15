# STEP-0721 — M22：把「嵌套调用实参的类型化拒绝」从「拼进指令流」改为「向上传播」（fail-closed），整文件 codegen.sico 前沿从 `ERR:E-SH-IR-EXPRESSION` 推进到 `ERR:E-SH-IR-CALL-ARGUMENT`

日期：2026-12-15。承接 [STEP-0719]（定位 codegen.sico 整文件 pin 的 `ERR:E-SH-IR-EXPRESSION` 到 `cg_b_string` 的 `cg_b_not(sico.bytes.is_utf8(...))` if 条件）。本轮落一条 **fail-closed 守卫**：当嵌套调用实参降级为类型化拒绝时，把该拒绝**向上传播**而非拼进调用方指令流。**关键发现：** `sico.bytes.is_utf8` 值表达式臂（STEP-0719 建议方向）**在本轮实测会破坏 parser 自洽的 arena guard**，故**不在本提交内**，已按诚实性原则单独记录为阻塞。

## 1. 失败形状与根因（打点/站点探针，非推断）

最小复现器（`.tmp/m8-frontier/bisect/r2.sico`）：

```sico
function cg_leb_hex(n: U64) returns Text:
  return "x"
end function
function cg_section_hex(a: U64, b: Text) returns Text:
  return b
end function
function probe(entries: List[Text]) returns Text:
  return cg_section_hex(U64.literal(6), sico.text.concat(cg_leb_hex(sico.list.length(entries)), ""))
end function
```

修复前：guest 编译器把该模块降级为含裸 `ERR:E-SH-IR-CALL-ARGUMENT` 元素的 IR JSON（`"instructions":[{"result":1,...},ERR:E-SH-IR-CALL-ARGUMENT,{"result":3,...},...]`），runner 解析 malformed JSON，**exit 0**、诊断文本泄漏进产物（**未类型化**）。

**根因（定位到行）：** `construct_intrinsic_parts`（parser.sico:14917）的嵌套调用实参臂在 `cip_nested_instr = argument_instructions(...)` 后，把返回串直接拼进 `count\nvalue\n<pieces>` 包（parser.sico:15058-15061，修复前）。当 `argument_instructions` 已经返回**整串** `ERR:E-SH-IR-CALL-ARGUMENT`（单行，非包格式）时，该串落在包的第 2 行（`word_at(parts, 2)` 取出 `cip_arg_instr`），随后在 15089 被**作为裸字符串元素拼进** `cip_instr`。既有的 `sico.text.starts_with(cip_arg_pack, "ERR:")`（15072）不触发，因为包以 `count` 开头。**定位方式：** 在 `gw_text_concat_packed`/`while_call_rhs_packed`/`argument_instructions` 的候选拼接点打 `<Mxxx>` 标记重建 guest，`M5274` 唯一命中——即 `argument_instructions` 的 `ai_intr_instr` 拼接点（parser.sico:5274）——其来源 `construct_intrinsic_parts` 的 `cip_arg_instr` 即裸 ERR。

## 2. 修法（fail-closed，一行守卫）

`construct_intrinsic_parts` 在 `cip_nested_instr` 计算出后、拼包前加守卫（parser.sico:15041-15046）：

```sico
if sico.text.starts_with(cip_nested_instr, "ERR:"):
  return cip_nested_instr
end if
```

即：实参降级返回整串拒绝时，**直接返回该拒绝**（保持身份），而不是把它当作 pieces 拼进包。无隐藏回退、无重类型、无守卫放宽。

## 3. Before/After 原始退出码（重建 guest + `sico-runner --fuel 1000000000000`）

| 探针 | 形状 | 修复前 | 修复后 |
|---|---|---|---|
| `r2` | `cg_section_hex(6, concat(cg_leb_hex(list.length(entries)), ""))` | **exit 0**，裸 `ERR:E-SH-IR-CALL-ARGUMENT` 泄漏 | **exit 122** `Domain ERR:E-SH-IR-CALL-ARGUMENT` |
| `s1` | 同上但 `sico.u64.to_text(...)` 接收者 | **exit 0**，裸 `ERR:E-SH-IR-CALL-TARGET` 泄漏 | **exit 122** `Domain ERR:E-SH-IR-CALL-TARGET` |
| `q1` | 同嵌套形状但为**返回表达式**（非调用实参） | exit 0，byte-exact | **exit 0，byte-exact**（不误拒深嵌套） |
| `r1` / `q3` / `s3` / `p2` / `p3` | 对照组 | exit 0 | **exit 0**（无回归） |
| `p1` / `p4` / `p5` / `q2` | 既有类型化拒绝对照组 | exit 122 | **exit 122**（身份不变） |

整文件 `codegen.sico` pin（`sico_compiler_lowers_full_codegen_sico_byte_exactly`，经 `selfhost_module_body(CODEGEN_SOURCE, "codegen")` 的 `run_guest`）：

- 修复前（HEAD）：`Domain { code: "invalid-input", message: "ERR:E-SH-IR-EXPRESSION" }`（STEP-0719 前沿）。
- 修复后：`Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-ARGUMENT" }` —— **前沿从 EXPRESSION 推进到 CALL-ARGUMENT**。整文件**尚未** byte-exact：触发 CALL-ARGUMENT 的「`sico.list.length(...)` 嵌在调用实参」形状是下一个前沿（STEP-0722 候选）。pin 断言类型化拒绝类型而非字节相等。

## 4. 关键发现：`sico.bytes.is_utf8` 值表达式臂**破坏** parser 自洽 arena guard

STEP-0719 §3 建议「让条件位的宿主调用先降为值 cell 再喂给 `cg_b_not`」。本轮按此加了 `gw_rhs_packed` 的 `sico.bytes.is_utf8` 值表达式臂（+38 行），并用 `sico_guest_arena_accommodates_full_parser_selfhost_input`（parser 自身 byte-exact 自洽）逐配置归因：

| 配置 | arena guard（`sico_guest_arena_accommodates_full_parser_selfhost_input`） |
|---|---|
| HEAD（无臂、无守卫） | **PASS**（93.05s） |
| + `is_utf8` 臂（无守卫） | **FAIL**：`assert_bytes_equal` 于偏移 3431679，`actual_len=13522469` 相等但 `actual range.start=417087` vs `expected range.start=417496`（guest 源位置**早 409 字节**，函数 id 56） |
| + `is_utf8` 臂 + 守卫 | **FAIL**（同一偏移 3431679、同一 409 字节偏差） |
| + 守卫（无 `is_utf8` 臂） | **PASS**（115.65s） |

**诚实判读：** ① `is_utf8` 臂是破坏者——它把整文件 parser.sico 的源位置算错 409 字节（函数 id 56 的 `range.start`），而守卫本身不破坏（守卫-only 通过，时长 115.65s，仅因守卫改变行走/工作量而略慢）；② parser.sico 自身源码**无** `sico.bytes.is_utf8(...)` 调用（仅 parser.sico:22955 一处 `intrinsic_instruction_json(..., "sico.bytes.is_utf8", ...)` 字符串实参），故 `is_utf8` 臂「按形状不应触发」，其破坏机制是**间接**的（改变 `gw_rhs_packed` 的行走/源光标，需单独归因）；③ 依诚实性红线（源码/后端一致性：不得以破坏 parser 自洽换取前沿推进），**`is_utf8` 臂不在本提交**，等待其源位置根因修复。

## 5. 验证（本轮，全部经重建）

- 回归测试 `sico_compiler_nested_call_arg_refusal_propagates_instead_of_splicing`（3 断言：r2→CALL-ARGUMENT、s1→CALL-TARGET、q1→exit 0 byte-exact 且产物无裸 `ERR:E-SH-IR-`）：**PASS**（9.72s）。
- 整文件 codegen.sico pin（CALL-ARGUMENT 断言）：**PASS**（7.71s）。
- `sico_guest_arena_accommodates_full_parser_selfhost_input`（守卫-only）：**PASS**（115.65s）。
- `selfhost_local_bounds`（`selfhost_link_unit_stays_inside_ir_verifier_limits`）：**PASS**；busiest 仍为 `control_while_function_ir` 248 局部（未改，守卫为 `if ... return ... end if`、无新增局部）。
- 探针套件（r2/s1/q1/r1/q3/s3/p1-p5/q2/q3）：见 §3。
- 命令（在 `runner/sico-runner/`，`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`，`cargo` 显式路径 `$HOME/.cargo/bin/cargo.exe`）：
  - `cargo test --test selfhost_compiler sico_compiler_nested_call_arg_refusal_propagates_instead_of_splicing -- --nocapture`
  - `cargo test --test selfhost_compiler sico_compiler_lowers_full_codegen_sico_byte_exactly -- --nocapture`
  - `cargo test --test selfhost_compiler sico_guest_arena_accommodates_full_parser_selfhost_input -- --nocapture`
  - `cargo test --test selfhost_local_bounds`
  - `bash .tmp/m8-frontier/probe.sh .tmp/m8-frontier/bisect/r2.sico`（及探针套件）
- `git diff --check` = OK。

## 6. 账本与冻结（判读修订：digest 是纯函数，但账本重冻结仍需测量）

**运行记录（本步，原始输出）**：

- 守卫-only（HEAD）`py -3 tools/census-m22-match-sites.py --check` → **`LEDGER_STALE sites=546 reasons=950`**，exit 1（全部为 `closure-digest`）。
- 无参重写（保留 verdict）`py -3 tools/census-m22-match-sites.py` → **`LEDGER_WRITTEN sites=546 pending=0 measured=23 adopted_legacy=0`**，exit 0。
- 重写后 `--check` → **`LEDGER_STALE sites=546 reasons=403`**，exit 1（仍为 `closure-digest`；reasons 从 950 降到 403，仅固定了行号/字段排序差异，**未清除 digest 差异**）。

**为什么无参重写无法刷新 digest（工具源码判读）**：`census-m22-match-sites.py:444-447` 的重写路径从旧记录**保留** `source_sha256`/`ir_sha256`/`component_sha256`，只有 `--update`（450-454）用实测值替换。因此无参重写只是「重序列化」，不重算任何 digest。

**为什么「verdict 未漂移 + digest 刷新」不能靠保留 verdict 达成**：`source_sha256` 确为纯函数（`expected_evidence`，census 169-181，镜像 Rust `match_sico_closure` + 两个 harness 常量），但 `ir_sha256` = sha256(经 Rust oracle 降级的 canonical IR)（`selfhost_compiler.rs:11729-11730`）、`component_sha256` = sha256(oracle Component 字节)（11753）——两者都是**降级程序的测量产物**。本守卫改写了 `construct_intrinsic_parts` 的文本 → 含其闭包的 403 组 IR/Component 实际改变 → 只刷新 `source_sha256` 会让 `--check` 过但**固件测试**（比较 `ir_sha256`/`component_sha256`，12298-12308）红，即「半刷新」的不诚实账本。

**结论（诚实状态）**：站点集**未变（546，未新增/删除 `match`）**；按 M14 mission 账本纪律（「only re-freeze if you add or remove match/function sites」）**本轮不应重冻结**，账本保持在 HEAD 不变，task-7 的 otherwise 分支（「--check run，ledger unchanged」）适用。`--check` 为 STALE 是前沿推进的**预期中间态**（STEP-0719 亦是零产品差前沿记录、未重冻结）；真正刷新需 `--update` + 固件测量，仅在站点集变化时才有必要。账本文件已 `git checkout` 回退 HEAD、未提交。digest 移动规模：403 组闭包含 `construct_intrinsic_parts`；站点数 546 不变。

**verdict 未漂移证明（最终提交形态，重冻结尝试后重跑）**：回归测试 `sico_compiler_nested_call_arg_refusal_propagates_instead_of_splicing` **PASS 7.51s**；整文件 codegen pin `sico_compiler_lowers_full_codegen_sico_byte_exactly` **PASS 7.31s**（断言前沿 `ERR:E-SH-IR-CALL-ARGUMENT`）。守卫是纯错误路径（对已类型化拒绝提前返回），不触碰任何 `checked_add` match 的接受/拒绝决策，故站点 verdict 按构造不变；前沿由两 pin 实证未漂移。**注意**：两 pin 覆盖前沿与嵌套实参行为，非 546 站点逐点复测；后者需固件测量（按 mission 纪律仅在站点集变化时进行）。

## 7. 未做与诚实判读

- **`sico.bytes.is_utf8` 值表达式臂未提交**（§4：破坏 arena guard，源位置偏差 409 字节）。STEP-0719 的「推进到 CALL-ARGUMENT」目标**由本守卫达成**（§3），非由该臂。
- **未追 `ERR:E-SH-IR-CALL-ARGUMENT` 的下一个门**：`sico.list.length` 臂（parser.sico:9486 附近，gw_rhs_multi_pack）本会话未改（已验证其对该形状不达）。整文件 codegen.sico 的 CALL-ARGUMENT 是下一个前沿，归 STEP-0722。
- **未动**：`docs/STATUS.md`、`docs/plans/M22-*`、`docs/handoff-m22.md`、`docs/ledger/**`（其它 mission 占有）；未抬 256 局部上限；未给 `control_while_function_ir` 加局部；未 push、未合并 `dev`。
- **残余阻塞**：账本 `--check` 为 STALE（digest 移动、站点集未变 → 按 mission 纪律不重冻结，见 §6）；`is_utf8` 臂的源位置根因（函数 id 56，`range.start` 早 409 字节）。

## 8. 收口数据

- 提交（分支 `feat/m22-w5-18b-attack-the-cg-b-not-of-a-host`，未 push）：
  - `c175172` — `fix(m22): STEP-0721 propagate a nested call argument's typed refusal instead of splicing it`（`selfhost/parser.sico` +3、`runner/sico-runner/tests/selfhost_compiler.rs` +103/-2）。
  - `8df0443` — 本文档首次提交（`docs/evidence/m22/step-0721-m22-w5-nested-call-arg-refusal-propagation.md`）。
  - §6 的账本判读修订（digest 纯函数 vs `ir_sha256`/`component_sha256` 为测量产物）随本文档另起一个 `docs(m22)` 提交；账本文件本身**未提交**（按 HEAD 回退）。
- 探针/中间产物在 `.tmp/m8-frontier/`（gitignore 覆盖，不入库）；账本文件已回退 HEAD（未随提交）。
