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

**根因（定位到行）：** `construct_intrinsic_parts`（parser.sico:14870）的嵌套调用实参臂在 `cip_nested_instr = argument_instructions(...)` 后，把返回串直接拼进 `count\nvalue\n<pieces>` 包（parser.sico:15014-15017，`cip_nested_instr` 在 15017 被拼入）。当 `argument_instructions` 已经返回**整串** `ERR:E-SH-IR-CALL-ARGUMENT`（单行，非包格式）时，该串落在包的第 2 行（`word_at(parts, 2)` 取出 `cip_arg_instr`），随后在 15045 被**作为裸字符串元素拼进** `cip_instr`。既有的 `sico.text.starts_with(cip_arg_pack, "ERR:")`（15028）不触发，因为包以 `count` 开头。**定位方式：** 在 `gw_text_concat_packed`/`while_call_rhs_packed`/`argument_instructions` 的候选拼接点打 `<Mxxx>` 标记重建 guest，`M5274` 唯一命中——即 `argument_instructions` 的 `ai_intr_instr` 拼接点（parser.sico:5267）——其来源 `construct_intrinsic_parts` 的 `cip_arg_instr` 即裸 ERR。**以上行号均已按已提交文件（`git show HEAD:selfhost/parser.sico`）重新核对。**

## 2. 修法（fail-closed，一行守卫）

`construct_intrinsic_parts` 在 `cip_nested_instr` 计算出后、拼包前加守卫（parser.sico:15007-15009）：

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
- 修复后：`Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-ARGUMENT" }` —— **前沿从 EXPRESSION 推进到 CALL-ARGUMENT**（pin 断言类型化拒绝类型而非字节相等）。**最先触发 CALL-ARGUMENT 的单元是 `cg_stream_alias_section_hex`（codegen.sico:279）**，不是 `cg_b_string`（10622）：279 是「`sico.list.length(...)` 嵌在调用实参」这一 3 层嵌套形状的**文件序首个出现**，比旧 EXPRESSION 前沿（10622）早得多；旧 EXPRESSION 在守卫之后被 279 的 CALL-ARGUMENT **遮蔽在下游**（第 4 轮 §10 的空白实验已证）。触发 CALL-ARGUMENT 的嵌套形状是下一个前沿（STEP-0722 候选）。

## 4. 关键发现：`sico.bytes.is_utf8` 值表达式臂**破坏** parser 自洽 arena guard

STEP-0719 §3 建议「让条件位的宿主调用先降为值 cell 再喂给 `cg_b_not`」。本轮按此加了 `gw_rhs_packed` 的 `sico.bytes.is_utf8` 值表达式臂（+38 行），并用 `sico_guest_arena_accommodates_full_parser_selfhost_input`（parser 自身 byte-exact 自洽）逐配置归因：

| 配置 | arena guard（`sico_guest_arena_accommodates_full_parser_selfhost_input`） |
|---|---|
| HEAD（无臂、无守卫） | **PASS**（93.05s） |
| + `is_utf8` 臂（无守卫） | **FAIL**：`assert_bytes_equal` 于偏移 3431679，`actual_len=13522469` 相等但 `actual range.start=417087` vs `expected range.start=417496`（guest 源位置**早 409 字节**，函数 id 56） |
| + `is_utf8` 臂 + 守卫 | **FAIL**（同一偏移 3431679、同一 409 字节偏差） |
| + 守卫（无 `is_utf8` 臂） | **PASS**（115.65s） |

**诚实判读：** ① `is_utf8` 臂是破坏者——它把整文件 parser.sico 的源位置算错 409 字节（函数 id 56 的 `range.start`），而守卫本身不破坏（守卫-only 通过，时长 115.65s，仅因守卫改变行走/工作量而略慢）；② parser.sico 自身源码**无** `sico.bytes.is_utf8(...)` 调用（仅 parser.sico:22920 一处 `intrinsic_instruction_json(..., "sico.bytes.is_utf8", ...)` 字符串实参），故 `is_utf8` 臂「按形状不应触发」，其破坏机制是**间接**的（改变 `gw_rhs_packed` 的行走/源光标，需单独归因）；③ 依诚实性红线（源码/后端一致性：不得以破坏 parser 自洽换取前沿推进），**`is_utf8` 臂不在本提交**，等待其源位置根因修复。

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

## 6. 账本与冻结（第三轮纠正：verdict 轴移动，`--update` 被停止条件拦下）

**上一轮判读的纠正**：第 2 轮把「站点集未变（546）」推成「本轮不该重冻结」，在 digest 轴不成立——固件测试逐字段断言 `verdict`/`source_sha256`/`ir_sha256`/`component_sha256`（`selfhost_compiler.rs:12292-12311`），产品改动真实移动测量值时 `--update` 是必需动作。STEP-0719 零产品差故不适用；本步不是。

**保留的两层判读**：`source_sha256` 是纯函数（census `expected_evidence` 169-181，镜像 Rust `match_sico_closure` + 两个 harness 常量）；`ir_sha256`（11729-11730）/`component_sha256`（11753）是测量产物。无参重写保留三个 digest（444-447）、仅 `--update` 用实测替换（450-454），故只刷 `source_sha256` 会 `--check` 过而固件红（半刷新，不诚实）。本轮**不走**无参重写。

**固件实测（第 3 轮，`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`）**：
`cargo test --offline -p sico-runner --test selfhost_compiler sico_compiler_reproduces_the_frozen_match_site_ledger -- --exact --nocapture`（`SICO_M22_MATCH_PARALLEL=4`，仅并行度、不改 verdict/digest，`selfhost_compiler.rs:11871-11875`）→ **FAILED**（exit 101，3258.96s）。断言原文：
```
thread 'sico_compiler_reproduces_the_frozen_match_site_ledger' panicked at tests\selfhost_compiler.rs:12292:13:
assertion `left == right` failed: MS-003: the verdict of codegen.sico:cg_b_uleb moved
  left: "guest-refused:ERR:E-SH-IR-EXPRESSION"
 right: "ir-equal+component-refused-guest:unsupported codegen source shape"
```
**19/136 组 verdict 文本移动**（逐组实测 `%TEMP%/sico-m22-match-coverage/actual.json` 与账本逐站点对账）：
- **4 组 codegen.sico 二进制 IR 守卫**（`cg_b_const_bytes`/`cg_b_sleb`/`cg_b_u16`/`cg_b_uleb`）：`guest-refused:ERR:E-SH-IR-EXPRESSION` → `ir-equal+component-refused-guest:unsupported codegen source shape`。
- **15 组 parser.sico**：`Timeout ↔ FuelExhausted`、`component-equal ↔ Timeout/FuelExhausted` **双向**翻转（`argument_instructions`、`argument_values_at`、`construct_field_value_ir`、`construct_intrinsic_parts`、`construct_lowering`、`direct_bytes_equal_encode_ir`、`direct_host_call_let_ir`、`environment_call_arguments`、`fixed_guard_condition_json`、`gw_bytes_equal_encode_first_packed`、`list_get_match_ir`、`record_construct_function_ir`、`user_call_expression_json`、`while_bytes_at_rhs_packed`、`scalar_ir`[closure-too-large 字节数 1065083→1065192，+109]）。

**判读（因果）**：`git diff --stat 77d8ef6 83bcf0c -- selfhost/` **为空** → 本守卫（c175172）是自账本冻结（`77d8ef6`，STEP-0712）以来唯一的 selfhost 源增量；账本冻结时 codegen.sico 最后改动（`313a827`，STEP-0674）已包含。但 dirty-only 复测（`SICO_M22_MATCH_GROUPS=argument_instructions,construct_intrinsic_parts,fixed_guard_condition_json,direct_bytes_equal_encode_ir`，`SICO_M22_MATCH_DIRTY_ONLY=1`）显示 **2/4 组非 dirty**（`fixed_guard_condition_json`、`direct_bytes_equal_encode_ir` 的 closure digest 未动，即本守卫**不在其闭包**），而其 verdict 仍翻转 → **测量边界非确定性**（非本守卫的确定性效应）。双向翻转 + 非 dirty 组翻转 ⇒ 这 15 组的账本冻结值本身是一次运行的采样，非稳定真值。

**停止条件（owner 明令）**：verdict 文本移动 → **未运行 `--update`**，账本保持在 HEAD 不变（未提交）。`--update` 会把 19 组新 verdict 写进账本（掩盖移动），按停止条件禁止。

**待 owner 裁决（已被 §9 实验回答，结论见 §9.3/§9.4）**：① 4 组 codegen.sico 移动是「前沿推进（EXPRESSION→component 拒绝）」还是测量非确定性；② 15 组边界翻转是否需在 `--update` 前做稳定性复测（逐组多次实测确认非 flaky），还是接受边界本身非确定、账本只记录采样；③ 是否批准 `--update`（记录新 verdict + 刷新三个 digest）——仅当 owner 判定这些移动非语义漂移时。

**账本现状**：`selfhost/match-component-coverage-v1.json` 未改动（HEAD）；`--check` 仍 STALE（digest 移动）；固件测试 `sico_compiler_reproduces_the_frozen_match_site_ledger` 当前红（verdict 移动）。

## 7. 未做与诚实判读

- **`sico.bytes.is_utf8` 值表达式臂未提交**（§4：破坏 arena guard，源位置偏差 409 字节）。STEP-0719 的「推进到 CALL-ARGUMENT」目标**由本守卫达成**（§3），非由该臂。
- **`ERR:E-SH-IR-CALL-ARGUMENT` 的第一个门（第 4 轮 §10 空白实验定案）**：整文件 walk **最先抛 CALL-ARGUMENT 的单元是 `cg_stream_alias_section_hex`（codegen.sico:278-280，语句在 279）**，形状是 `cg_section_hex(U64.literal(6), sico.text.concat(cg_leb_hex(sico.list.length(entries)), ...))`——`sico.list.length(entries)` 作为 `cg_leb_hex` 的实参、后者作为 `sico.text.concat` 的实参、再作为 `cg_section_hex` 的实参（3 层 call-in-call-argument）。第二个出现是同形状的 `cg_canonical_section_hex`（codegen.sico:283）。**`cg_stream_lowered_exports_hex`（codegen.sico:291）虽有同样的 `cg_leb_hex(sico.list.length(entries))` 子形状，但只 2 层（`let` 初始化器、非调用实参），实测不触发。** 归 STEP-0722 的更深层形状 = 旧 EXPRESSION 前沿 `cg_b_not(sico.bytes.is_utf8(cgbs_slice))`（codegen.sico:10622，`cg_b_string`）。§7 初稿只写了「`sico.list.length` 臂（parser.sico:9486 附近）」而未点名单元/行号，已按 §10 实测更正。
- **未动**：`docs/STATUS.md`、`docs/plans/M22-*`、`docs/handoff-m22.md`、`docs/ledger/**`（其它 mission 占有）；未抬 256 局部上限；未给 `control_while_function_ir` 加局部；未 push、未合并 `dev`。
- **残余阻塞**：账本 `--check` 为 STALE（digest 移动）、固件测试 `sico_compiler_reproduces_the_frozen_match_site_ledger` 红（**19/136 组 verdict 文本移动**）→ `--update` 被 owner 停止条件拦下、未运行，账本未提交；判读与待裁决项见 §6。`is_utf8` 臂的源位置根因（函数 id 56，`range.start` 早 409 字节）。

## 8. 收口数据

- 提交（分支 `feat/m22-w5-18b-attack-the-cg-b-not-of-a-host`，未 push；分支 tip = **本文档提交**，SHA 由提交自身决定，读者可用 `git log -1 --format=%H` 取到）：
  - `c175172` — `fix(m22): STEP-0721 propagate a nested call argument's typed refusal instead of splicing it`（`selfhost/parser.sico` +3、`runner/sico-runner/tests/selfhost_compiler.rs` +103/-2）。
  - `8df0443` — 本文档首次提交（`docs/evidence/m22/step-0721-m22-w5-nested-call-arg-refusal-propagation.md`）。
  - `0addd5d` — `docs(m22)`：账本判读（closure digest 是纯函数、ir/component digest 是测量产物；站点集未变，不重冻结）。
  - `58fa39b` — `docs(m22)`：第 3 轮 verdict 轴停止记录（19/136 组 verdict 文本移动；`--update` 被停止条件拦下）。
  - `d244b13` — `docs(m22)`：第 4 轮因果判定实验（§9）。
  - `4544f16` — `docs(m22)`：复审 r1 修复（重排过期 parser.sico 行号、更正提交/tip 记录、加宽单采样计数、以空白实验定位首个 CALL-ARGUMENT 单元 = §10）。
  - 本文档提交 — `docs(m22)`：复审 r3 修复（tip/提交记录读者安全化、§10 穷举正则更正为实际可复现形式、sweep 行号/计数复核）。
  - ⚠️ `cedd736` 是 `d244b13` **amend 前的旧提交**，仅在 reflog `@{1}`，**不在分支上**（不可达）。账本文件本身**未提交**（按 HEAD 回退，第 3 轮 verdict 轴移动后仍未改）。
- 探针/中间产物在 `.tmp/m8-frontier/`（gitignore 覆盖，不入库）；账本文件已回退 HEAD（未随提交）。

## 9. 因果判定实验（第 4 轮：守卫效应 vs 测量边界不确定性）

**目的**：把「19 组 verdict 文本移动」一刀切为两类因果——① 本守卫（`c175172`，parser.sico:15007-15009 三行 `if sico.text.starts_with(cip_nested_instr,"ERR:"): return ... end if`）的**确定性效应**；② **测量边界的不确定性**（含负载敏感与同配置翻转，账本冻结值本身不可复现）。

**实验设计**（串行/并行 = 负载分离）：

| 运行 | 基线 | 配置 | 遍数 | 报告 |
|---|---|---|---|---|
| A | 干净 `dev` = `cc30a82`（**无守卫**），临时 worktree `.tower/worktrees/wt-dev-exp` | `SICO_M22_MATCH_PARALLEL=1` | 2（A1、A2） | `expA1.json`、`expA2.json` |
| B | 本分支 tip `58fa39b`（**含守卫**） | `SICO_M22_MATCH_PARALLEL=1` | 2（B1、B2） | `expB1.json`、`expB2.json` |
| C | 干净 `dev` = `cc30a82`（**无守卫**） | `SICO_M22_MATCH_PARALLEL=4` | 1 | `expC.json` |

**为何实验是干净的**：`git diff --stat cc30a82 83bcf0c -- selfhost/` 与 `git diff --stat 77d8ef6 83bcf0c -- selfhost/` 均为空 → `dev`（`cc30a82`）与账本冻结点（`77d8ef6`，STEP-0712）及分支基（`83bcf0c`）的 `selfhost/` **逐字节相同**。故 `dev` 与分支之间唯一的 selfhost 源增量就是本守卫；A 与 B 的 verdict 差异**只能**由守卫产生，C 用于剥离负载因素。

**命令**（每个运行独立报告 `%TEMP%/sico-m22-match-coverage/<name>.json`，**不碰权威 `actual.json`**；`GROUPS` 受限运行会在断言循环对未选组 panic（`selfhost_compiler.rs:12274`），exit 101 **预期**，报告已含全部 19 组实测值）：

```bash
# A（dev cc30a82，串行 ×2）：cd /d/SorftWare/sico/.tower/worktrees/wt-dev-exp/runner/sico-runner
# B（分支 58fa39b，串行 ×2）：cd /d/SorftWare/sico/.tower/worktrees/wt-14/runner/sico-runner
# C（dev cc30a82，并行 ×1）：同 A 目录
export PATH="$HOME/.cargo/bin:$PATH" RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc
export SICO_M22_MATCH_PARALLEL=<1|4> SICO_M22_MATCH_GROUPS="<19 组>" SICO_M22_MATCH_REPORT=<expX.json>
cargo test --offline -p sico-runner --test selfhost_compiler \
  sico_compiler_reproduces_the_frozen_match_site_ledger -- --exact --nocapture
```

19 组 = 4 组 codegen.sico（`cg_b_const_bytes`、`cg_b_sleb`、`cg_b_u16`、`cg_b_uleb`）+ 15 组 parser.sico（`argument_instructions`、`argument_values_at`、`construct_field_value_ir`、`construct_intrinsic_parts`、`construct_lowering`、`direct_bytes_equal_encode_ir`、`direct_host_call_let_ir`、`environment_call_arguments`、`fixed_guard_condition_json`、`gw_bytes_equal_encode_first_packed`、`list_get_match_ir`、`record_construct_function_ir`、`user_call_expression_json`、`while_bytes_at_rhs_packed`、`scalar_ir`）。

### 9.1 原始 verdict 表（19 组 × 5 运行 + 账本冻结值）

verdict 缩写：`R` = `ir-equal+component-refused-guest:unsupported codegen source shape`；`EQ` = `ir-equal+component-equal`；`FE` = `ir-equal+component-other:FuelExhausted`；`TO` = `ir-equal+component-other:Timeout`；`CT(5083)` = `closure-too-large:190fn/1065083B`；`CT(5192)` = `closure-too-large:190fn/1065192B`。账本冻结值列用全称。

| 组 | A1 dev串 | A2 dev串 | C dev并 | B1 分支串 | B2 分支串 | 账本冻结值 |
|---|---|---|---|---|---|---|
| codegen.sico:cg_b_const_bytes | R | R | R | R | R | `guest-refused:ERR:E-SH-IR-EXPRESSION` |
| codegen.sico:cg_b_sleb | R | R | R | R | R | `guest-refused:ERR:E-SH-IR-EXPRESSION` |
| codegen.sico:cg_b_u16 | R | R | R | R | R | `guest-refused:ERR:E-SH-IR-EXPRESSION` |
| codegen.sico:cg_b_uleb | R | R | R | R | R | `guest-refused:ERR:E-SH-IR-EXPRESSION` |
| parser.sico:argument_instructions | TO | TO | FE | FE | FE | `ir-equal+component-other:Timeout` |
| parser.sico:argument_values_at | TO | TO | FE | FE | FE | `ir-equal+component-other:Timeout` |
| parser.sico:construct_field_value_ir | FE | FE | TO | TO | FE | `ir-equal+component-other:FuelExhausted` |
| parser.sico:construct_intrinsic_parts | FE | FE | FE | FE | FE | `ir-equal+component-other:Timeout` |
| parser.sico:construct_lowering | FE | FE | FE | TO | FE | `ir-equal+component-other:Timeout` |
| parser.sico:direct_bytes_equal_encode_ir | EQ | EQ | EQ | TO | EQ | `ir-equal+component-equal` |
| parser.sico:direct_host_call_let_ir | EQ | EQ | EQ | EQ | EQ | `ir-equal+component-equal` |
| parser.sico:environment_call_arguments | FE | TO | FE | TO | TO | `ir-equal+component-other:Timeout` |
| parser.sico:fixed_guard_condition_json | EQ | EQ | EQ | EQ | EQ | `ir-equal+component-other:FuelExhausted` |
| parser.sico:gw_bytes_equal_encode_first_packed | EQ | EQ | EQ | EQ | EQ | `ir-equal+component-other:FuelExhausted` |
| parser.sico:list_get_match_ir | FE | FE | FE | FE | FE | `ir-equal+component-other:Timeout` |
| parser.sico:record_construct_function_ir | FE | FE | FE | FE | FE | `ir-equal+component-other:FuelExhausted` |
| parser.sico:user_call_expression_json | TO | TO | FE | TO | FE | `ir-equal+component-other:Timeout` |
| parser.sico:while_bytes_at_rhs_packed | FE | TO | FE | FE | FE | `ir-equal+component-other:Timeout` |
| parser.sico:scalar_ir | CT(5083) | CT(5083) | CT(5083) | CT(5192) | CT(5192) | `closure-too-large:190fn/1065083B` |

### 9.2 分类表（每组恰为 stable-new / stable-old / flaky 之一）

判定规则：**stable-new** = dev 串行两遍稳定且 = 账本，**且** dev 并行（C）= 账本（负载不改变），**且** 分支串行两遍稳定且 ≠ 账本；**stable-old** = 全部 5 运行 = 账本；**flaky** = 其余（含同配置逐遍翻转、负载敏感、稳定但账本值错）。flaky 再按成因细分标注。

| 组 | 分类 | 成因标注 |
|---|---|---|
| codegen.sico:cg_b_const_bytes | flaky | 稳定真值错：5/5 = R，dev 与分支一致 → **账本冻结时坏采样，非守卫所致** |
| codegen.sico:cg_b_sleb | flaky | 稳定真值错：5/5 = R |
| codegen.sico:cg_b_u16 | flaky | 稳定真值错：5/5 = R |
| codegen.sico:cg_b_uleb | flaky | 稳定真值错：5/5 = R |
| parser.sico:argument_instructions | flaky | 并行相关未确证：dev 串行两遍 = 账本 Timeout；dev 并行在两独立运行间翻转（本轮 FE、复审 Timeout）→ 分支新值由 dev 并行复现**未确证**，**不归因于守卫** |
| parser.sico:argument_values_at | flaky | 并行相关未确证：dev 串行两遍 = 账本 Timeout；dev 并行 = FE = 分支新值（本轮与复审两独立运行均 FE）→ 并行复现 2/2，但仅 2 样本，归因仍弱，**不归因于守卫** |
| parser.sico:construct_field_value_ir | flaky | 同配置翻转：分支 B1=TO/B2=FE；且 dev 并行 C=TO ≠ dev 串行 FE |
| parser.sico:construct_intrinsic_parts | flaky | 稳定真值错：5/5 = FE ≠ 账本 TO，dev 与分支一致 → 非守卫所致 |
| parser.sico:construct_lowering | flaky | 同配置翻转：分支 B1=TO/B2=FE；且 dev 串行稳定 FE ≠ 账本 TO |
| parser.sico:direct_bytes_equal_encode_ir | flaky | 同配置翻转：分支 B1=TO/B2=EQ |
| parser.sico:direct_host_call_let_ir | **stable-old** | 5/5 = 账本 → 第 3 轮「移动」是采样错误 |
| parser.sico:environment_call_arguments | flaky | 同配置翻转：dev A1=FE/A2=TO |
| parser.sico:fixed_guard_condition_json | flaky | 稳定真值错：5/5 = EQ ≠ 账本 FE，dev 与分支一致 → 非守卫所致 |
| parser.sico:gw_bytes_equal_encode_first_packed | flaky | 稳定真值错：5/5 = EQ ≠ 账本 FE |
| parser.sico:list_get_match_ir | flaky | 稳定真值错：5/5 = FE ≠ 账本 TO |
| parser.sico:record_construct_function_ir | **stable-old** | 5/5 = 账本 |
| parser.sico:user_call_expression_json | flaky | 同配置翻转：分支 B1=TO/B2=FE |
| parser.sico:while_bytes_at_rhs_packed | flaky | 同配置翻转：dev A1=FE/A2=TO |
| parser.sico:scalar_ir | **stable-new** | **守卫确定性效应**：dev 串行×2 + dev 并行 = 账本 1065083B，分支串行×2 = 1065192B（+109，稳定）→ 唯一负载无关、可归因于守卫的移动 |

**计数**：stable-new **1**、stable-old **2**、flaky **16**。flaky 细分：稳定真值错 **8**（4 codegen + `construct_intrinsic_parts` + `fixed_guard_condition_json` + `gw_bytes_equal_encode_first_packed` + `list_get_match_ir`）、并行相关未确证 **2**（`argument_instructions`、`argument_values_at`）、同配置逐遍翻转 **6**（`construct_field_value_ir`、`construct_lowering`、`direct_bytes_equal_encode_ir`、`environment_call_arguments`、`user_call_expression_json`、`while_bytes_at_rhs_packed`）。

### 9.3 首要结论（owner 预判成立）

**`dev`（无守卫）本来就是红的**：串行（A）每遍实测值 ≠ 账本冻结值的组数为 **A2=9/19、A1=11/19**（并集 11/19）；按账本测试的真实配置（并行=4）为 **本轮 expC=15/19、复审独立运行=12/19**。→ 这些计数都是**单采样**，观测区间：**串行 9–11/19、并行 12–15/19**。无论取哪个值，**dev 上都有一半以上组红** → **账本在任何分支上都不是稳定 oracle**：红组的冻结值在 `dev` 上不可复现，与守卫无关（首要结论不变）。

关键证据在**8 组「稳定真值错」**：它们在 dev（无守卫）与分支（含守卫）上 5/5 次都稳定于**同一** ≠ 账本的值 → 其冻结值错是**冻结时的坏采样**，且与本守卫**无关**（dev/分支一致）。**唯一**归因于守卫的确定性移动是 `scalar_ir`（+109 字节，dev 在串行与并行下均回到账本值）。`argument_instructions`/`argument_values_at` 的「分支新值」在 `dev` 并行下**只部分复现**（`argument_values_at` 2/2 独立并行运行 = FE = 分支值；`argument_instructions` 1/2，复审并行得 Timeout）→ **归因于守卫未建立**，属测量边界（并行相关未确证，见 §9.2）。

### 9.4 重冻结建议（按 §9.2 分类）

- **账本能安全重冻结 9 组**：8 组「稳定真值错」→ 冻结其稳定真值（修正冻结时坏采样，非守卫所致）；1 组 `scalar_ir` → 冻结分支稳定真值 `closure-too-large:190fn/1065192B`（守卫真效应，诚实记录，非掩盖）。
- **8 组不可靠冻结（需稳定性处理，或接受单采样并标注非确定）**：6 组同配置翻转 + 2 组并行相关未确证（`argument_instructions`、`argument_values_at`）。
- **2 组无需改动**：`direct_host_call_let_ir`、`record_construct_function_ir`（账本本已对）。

**诚实性注记**：① `scalar_ir` 的 +109 字节是本守卫的**真确定性效应**，重冻结它属如实记录；② 8 组「稳定真值错」是**修正冻结坏采样**，与本守卫无关；③ 6 组翻转 + 2 组并行相关未确证才是测量边界**非确定性**。三者的因果必须分开报告，不得混为「守卫导致 19 组移动」。

### 9.5 本轮未做

本轮**未运行 `--update`**、未改账本文件（`selfhost/match-component-coverage-v1.json` 仍在 HEAD）、只跑上述 19 组（未跑 136 组全量）、只测只分类只写证据。产品代码零改动（`parser.sico` 最后改动仍 `c175172`、`selfhost_compiler.rs` 未动）；§9 由提交 `d244b13` 首次记录（仅证据文档），该节及全文档后经 `4544f16` 与本文档提交复审修订，以 HEAD 为准。

## 10. 前沿单元顺序检查（第 5 轮：P2-4 定位，空白实验）

**目的**：确认整文件 codegen.sico 的 walk **最先**抛 `ERR:E-SH-IR-CALL-ARGUMENT` 的单元。§7 初稿只点了形状（`sico.list.length` 嵌在调用实参）没点单元；复审指出同形状在 codegen.sico:279（`cg_stream_alias_section_hex`）就出现，远早于 `cg_b_string`（10622）——新 CALL-ARGUMENT 可能在更早单元触发，旧 EXPRESSION 是下游遮蔽。

**方法**：**不用截断法**（codegen.sico 有大量前向引用，截断会因被引用函数未定义而混淆——如 `cg_transport_core_hex` 调 `cgs_i32_const_hex`（2461）、`cg_stream_import_name` 调 `cg_is_word`（939），截到它们之前就成 CALL-ARGUMENT 伪信号）。改用**空白实验**：在**完整**文件上把候选触发行的语句替换为无害形式（`return "00"` / `let X = "00"`），保留函数签名（后向调用仍解析），逐组合并空白，经 `run_guest(selfhost_module_body(变体, "codegen"))`（同一 harness，`RunnerLimits` 同 §5）观察 pin 结果。

**穷举**：codegen.sico 中「用户调用(宿主调用)」形状（`cg[a-z0-9_]*\(sico\.`）**18 处**、「宿主调用(宿主调用)」形状（`sico\.[\w.]+\(sico\.`）**7 处**；文件序首个 `cgXXX(sico.)` 是 279。（初稿写的 `sico\.\w+\(sico\.` 在已提交 `selfhost/codegen.sico` 上命中 **0 行**——selfhost 函数名本身含点，如 `sico.text.concat`，故按实际可复现形式更正。）

**结果**（每行一个变体，`run_guest` 返回的 Domain 消息）：

| 变体 | 结果 |
|---|---|
| 完整文件（基线） | `ERR:E-SH-IR-CALL-ARGUMENT` |
| 空白 279（`cg_stream_alias_section_hex`） | `ERR:E-SH-IR-CALL-ARGUMENT`（→ 283 仍是下一触发） |
| 空白 283+291，**保留 279** | `ERR:E-SH-IR-CALL-ARGUMENT`（→ **279 单独即可触发**） |
| 空白 279+283（保留 291） | `ERR:E-SH-IR-EXPRESSION` |
| 空白 279+283+291 | `ERR:E-SH-IR-EXPRESSION` |
| `sico.list.length(entries)` → `U64.literal(0)`（全局替换） | `ERR:E-SH-IR-EXPRESSION` |

**结论**：

- **最先抛 `ERR:E-SH-IR-CALL-ARGUMENT` 的单元 = `cg_stream_alias_section_hex`，codegen.sico:278-280（语句 279）**。第二个同形状触发 = `cg_canonical_section_hex`（283）。**`cg_stream_lowered_exports_hex`（291）不触发**：虽有同样的 `cg_leb_hex(sico.list.length(entries))` 子形状，但只在 `let` 初始化器（2 层），非调用实参（3 层）。
- 279 的触发形状是 **3 层 call-in-call-argument**：`cg_section_hex(U64.literal(6), sico.text.concat(cg_leb_hex(sico.list.length(entries)), sico.text.join(entries, "")))`——`sico.list.length(entries)`（宿主调用）是 `cg_leb_hex` 的实参，后者是 `sico.text.concat` 的实参，再是 `cg_section_hex` 的实参。
- 空白 279+283 后 walk 推进到 `ERR:E-SH-IR-EXPRESSION`——即**旧 STEP-0719 前沿** `cg_b_string` 的 `cg_b_not(sico.bytes.is_utf8(cgbs_slice))`（codegen.sico:10622）。→ 旧 EXPRESSION 在守卫之后被 279 的 CALL-ARGUMENT **遮蔽在下游**（守卫前 walk 到 10622 才类型化拒绝，279 的 malformed 拼接只是被带过）。
- **对前沿口径的更正**：pin 断言的类型（EXPRESSION→CALL-ARGUMENT）不变，但「最先触发单元」从 `cg_b_string`（10622）更正为 `cg_stream_alias_section_hex`（279）——**文件序上更早**。§3/§7 已按此更正；STEP-0722 的更深形状仍是 `cg_b_string`（10622）的 EXPRESSION（is_utf8-in-`cg_b_not`）。

**守卫无缺陷**：守卫正确地把 279 的嵌套实参拒绝向上传播为类型化拒绝（不再泄漏 malformed），本轮**不改产品代码**。

**命令**（`runner/sico-runner/`，msvc 工具链）：临时 `zz_trunc_probe` 测试（`cargo test --offline --test selfhost_compiler zz_trunc_probe -- --exact --nocapture`）已运行并**还原删除**（未提交）；每次 `run_guest` 约 45-74s；scratch 在 `.tmp/m8-frontier/patch2.py`（gitignore）。
