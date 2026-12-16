# STEP-0734 — M22：`selfhost_parser` 预存红测的 FuelExhausted 归因与修复（测试侧燃料预算对齐 script-v0 前端档位）

日期：2026-12-16。分支：`feat/selfhost-parser-fuel-fix-the-pre-existin`（基 `dev`，工作树 `wt-33`）。
任务：`runner/sico-runner/tests/selfhost_parser.rs` 的 `sico_lowering_emits_verifier_accepted_scalar_ir_and_refuses_noncanonical_input` 在 dev 上以 `RunOutcome::FuelExhausted` 预存红。两名独立 agent 已在 dev 基 `c215007` 复现，故本片不再复证"预存"，只做归因。

**三因三判**：① 燃料（类别 b，测试限额低于实测需求）—— **已闭合（CLOSED）**；② T2-g3 裸整数字面量实参（能力缺口，`ERR:E-SH-IR-CALL-ARGUMENT`）—— **已钉住（PINNED）**，关闭归 M39/STEP-0740；③ 陈旧 `MATCH-SHAPE` 期望（类别 c，测试假设过时）—— **已纠正（CORRECTED）**（STEP-0536 拆门依据 + 幸存覆盖 `runner/sico-runner/tests/selfhost_compiler.rs:3103/:3105`）。

## 1. 复现（任务 1）

工具链：`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`（GNU 不能构建 runner 套件）。`runner/sico-runner` 为独立 Cargo workspace，命令以其为 cwd。

```bash
cd runner/sico-runner
$HOME/.cargo/bin/cargo.exe test --test selfhost_parser sico_lowering_emits_verifier_accepted_scalar_ir_and_refuses_noncanonical_input -- --exact --nocapture
```

结果（修复前，HEAD）：`test result: FAILED`，exit 1，panic 于 `tests\selfhost_parser.rs:93`：

```
expected canonical IR output for "function pipeline(a: U64, b: U64) returns U64:\n  let first = U64.shl(a, b)\n  let second = U64.bit_or(first, a)\n  let third = U64.bit_xor(second, first)\n  let fourth = U64.shr(third, b)\n  let fifth = U64.bit_and(fourth, second)\n  return a\nend function\n", got FuelExhausted
```

即失败输入 = 5 条 `U64.*` intrinsic 的 `pipeline` 函数（5 个 `let` 绑定）。与任务描述一致。

## 2. 归因（任务 2）：类别 (b) — 测试燃料限额低于 guest 实测需求

方法：用 runner 侧生产燃料钩 `PreparedProgram::run_with_fuel`（返回 `(RunOutcome, FuelTrace)`，`FuelTrace::consumed` 为精确耗量读数；不抬高任何生产限额）在 `fuel = 1_000_000_000_000` 预算下逐输入测量，并同时把 guest 输出与 Rust oracle（`lower_core` + `canonical_json`）做逐字节比对。

**判定证据一：guest 输出在充足预算下与 Rust oracle 逐字节等同**（排除类别 (a) guest 回归）。所有被测输入（含失败输入）在 `fuel = 1e12` 下均 `exit 0` 且 IR JSON **逐字节等于** `lower_core` + `canonical_json`（差异仅 `source_name` 字段，guest 恒为 `"selfhost-input.sico"`，oracle 侧同字符串即完全一致）。即 guest 前端**正确**，只是耗量超过默认预算。

**判定证据二：需求超预算曲线**（U64 intrinsic 数 → 精确耗量，fuel=1e12，均与 oracle 逐字节等同）。下表是**该输入族的取样**，非全测试最大值（见修正）：

| 输入 | 指令数 | IR 字节 | 实测耗量（fuel） | 备注 |
|---|---|---|---|---|
| `u64_n1` | 1 | 570 | 2,406,225 | 通过 |
| `u64_n2` | 2 | 693 | 4,055,716 | 通过 |
| `u64_n3` | 3 | 815 | 5,479,722 | 通过 |
| `u64_n4` | 4 | 933 | 6,821,973 | 通过 |
| `u64_n5`（复现输入） | 5 | 1,063 | **10,492,213** | **> 10,000,000 默认** |
| `i64_n4` | 4 | 945 | 8,860,579 | 通过 |

**修正（R2 / P2-1）：整测试全部正向输入的实测最大值不是 10,492,213。** `u64_n5` 的 10,492,213 是该输入的**真实需求**（数值正确，已复核：`consumed=10,492,213`，IR 1,063 B，与 oracle 逐字节等同，`exit 0`），但它**不是全测试最大值**——测试更靠后的 `work(a: I64)` `while`/`continue` 输入（`selfhost_parser.rs:522`）实测需求更高：

| 输入 | IR 字节 | 实测耗量（fuel） | 备注 |
|---|---|---|---|
| `pipeline(a: U64, b: U64)` 5-`U64.*`（`u64_n5`） | 1,063 | 10,492,213 | 复现红点；**非最大值** |
| `work(a: I64)` `while`/`continue` | 3,318 | **11,454,068** | **全测试正向输入实测最大值** |

⇒ **默认预算 `RunnerLimits::default().fuel = 10_000_000` 比真实最大值低 1,454,068，即低 12.7%**（原文"低 4.9%"是按 `u64_n5` 的 10,492,213 算的，已订正）。**边界确认（常量法，本 tip 实测）**：`SELFHOST_PARSER_FUEL=10_492_213` → oracle 测试 **FAILED**，`got FuelExhausted`，失败输入即上述 `work`/`continue`（证 10,492,213 不足以覆盖全测试）；`=12_000_000` → **3 passed; 0 failed**。⇒ 真实最大值落在 **(11.0M, 12.0M]**，与该输入实测 11,454,068 一致。耗量随指令数近似线性且带超线性项（第 5 条指令边际 3.67e6 > 前几步 ~1.4e6）——与 M22 已知的 `text.concat` 左折叠 IR-JSON 装配（STEP-0608/0609，O(n²) 拷贝）一致，属**固有条数驱动**，非回归。

**判定证据三：类别 (b) 而非 (a)**：guest 输出正确（证据一），曲线为固有超线性装配（证据二），且 `selfhost/parser.sico` 本次未改动、失败在 dev 基 c215007 即存在（两名独立 agent 复现，任务说明）。故非 guest 回归。

**类别判定结论：类别 (b)** —— 该测试把 guest 燃料预算取为 `RunnerLimits::default()`（10,000,000），低于 guest 对全测试正向输入的最大实测需求 11,454,068（`u64_n5` 一族为 10,492,213，见 §2 修正）；同一 guest 前端的兄弟自host测试（`selfhost_checker.rs:81`、`selfhost_formatter.rs:136`）均用 `5_000_000_000`，`selfhost_compiler.rs`/`selfhost_module_qualification.rs`/`selfhost_multimodule_probe.rs` 用 `1e12`，`selfhost_formatter_component_measurement.rs` 与 `m22_fuel_profile.rs` 用 ADR-0015 冻结资格上限 `800_000_000_000`。测试假设错误（类别 (c)）是同一事实的测试侧表述：该测试应使用 script-v0 前端档位预算而非裸 `RunnerLimits::default()`。

## 3. 修复（任务 3，限 scope 内）

`runner/sico-runner/tests/selfhost_parser.rs`：新增测试侧常量 `SELFHOST_PARSER_FUEL: u64 = 5_000_000_000`，并把 `assert_ir_matches_rust` 的 guest 运行从 `&RunnerLimits::default()` 改为 `&RunnerLimits { fuel: SELFHOST_PARSER_FUEL, ..RunnerLimits::default() }`。该常量为 script-v0 前端自host档位预算（兄弟测试 `selfhost_checker`/`selfhost_formatter` 同值），是**真实最大实测需求 11,454,068** 的 **≈436×**（按 (11.0M,12.0M] 括号保守为 **≥416×**），低于 ADR-0015 资格上限 800e9，故**非无证据上调**（见 §2 测量表与修正）。生产默认 `RunnerLimits::default()`（`limits.rs`）**未改动**；`selfhost/parser.sico` 未改动；`selfhost/codegen.sico` 未触碰（单写规则）；冻结语料/账本基线未刷新。

## 4. Revert-red 证据（任务 4，燃料半边）

同一命令，三态（T2-g3 两输入已按裁决移出 oracle 测试，见 §5；故 revert-red 只针对燃料）：

| 状态 | 结果 | 首个失败点 |
|---|---|---|
| 修复前（默认 10M） | FAILED，`got FuelExhausted` | `tests\selfhost_parser.rs:93`（5-U64 `pipeline`） |
| 撤修复（`SELFHOST_PARSER_FUEL = 10_000_000` 临时） | FAILED，`got FuelExhausted` | `tests\selfhost_parser.rs:96`（5-U64 `pipeline`） |
| 修复后（5e9） | FuelExhausted **消失** | 推进到 §5 的独立红因 |

即：撤燃料修复 → oracle 测试回到**原红**（FuelExhausted）；恢复 5e9 → **FuelExhausted 消失**。`sico_parser_emits_recursive_return_expression_trees` 与新增的 `t2_g3_bare_int_literal_call_arguments_are_refused_by_the_guest` 均不受燃料影响（见 §6 实测）。

## 5. 双因分离与第三红因（裁决后）

### 5.1 燃料半边（已闭合）
§2-§4。类别 (b)，测试侧燃料档位已对齐 5e9，production `limits.rs` 未动。**闭合**。

### 5.2 T2-g3 半边（已钉住，非闭合）
修复燃料后测试推进，暴露**第二个、燃料无关的预存红因**：两个正向输入在 5e9 下仍被 guest 以 `Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-ARGUMENT" }` 拒绝，而 Rust oracle 接受（已实测 `lower_core` = Ok，1640 B IR）：

1. `choose` 链：`let second = choose(value, true, first)`；`let third = choose(7, ready, second)` —— 用户调用实参含裸整数字面量 `7`。
2. `add(base, 35)`：`let total = add(base, 35)` —— 用户调用实参含裸整数字面量 `35`。

二者共同点：**用户函数调用的实参是裸整数字面量**（非形参/局部/字符串/`U64.literal(n)`）。这是 **T2-g3** 缺口——名称为 **tower 裁决所给**（真实关闭归 **M39/STEP-0740**）；`docs/reports/m22-support-surface-t2-text-length.md` 记载的是**同类** length-as-operator-operand 形状（该文档的实参分类只认形参/局部/字符串字面量/`U64.literal(n)`，否则 `ERR:E-SH-IR-CALL-ARGUMENT`），**本**裸整数字面量用户调用实参形状**不在**该报告内（见 `selfhost_parser.rs` 的 pin 注释）。该缺口已登记进冻结语义奇偶基线 `selfhost/w3b-semantic-parity-v1.json`（5 个语料文件记为 `guest-domain:invalid-input:ERR:E-SH-IR-CALL-ARGUMENT`，如 `tests/end-to-end/block-solver.sico`）。

**裁决执行**：按 tower 2026-12-16 裁决（M33），**不**把两输入改判为"预期拒绝"；改为从 oracle 测试中移出，放入**独立钉住测试** `t2_g3_bare_int_literal_call_arguments_are_refused_by_the_guest`，断言当前 typed 拒绝身份 `Domain{invalid-input, ERR:E-SH-IR-CALL-ARGUMENT}`，携带：T2-g3 标记、`docs/reports/m22-support-surface-t2-text-length.md` 指针（该报告记载**同类** length-as-operand 形状，见 §5.2）、以及"`lower_core` 接受同一源码、**T2-g3 关闭（M39, STEP-0740）时必须删除本钉**"的注释。T2-g3 关闭归 M39（STEP-0740），本片**不动** `parser.sico`、不动冻结奇偶基线。**钉住（pinned），未闭合。**

### 5.3 第三红因：`unsupported_match_shape` 陈旧拒绝期望（已纠正）
燃料+T2-g3 之后 oracle 测试推进，暴露**第三个独立预存红因**：`unsupported_match_shape` 断言（`assert_eq!(unsupported_match_shape, Domain{invalid-input, ERR:E-SH-IR-MATCH-SHAPE})`）失败——guest **接受** `case error(_): return I64.literal(1)` 并产出 1856 B IR（exit 0），而非以 `ERR:E-SH-IR-MATCH-SHAPE` 拒绝。

**实测归因（临时诊断，已还原）**：`oracle_accepts=true guest_accepts=true byte_equal=true oracle_len=1856 guest_len=1856` —— Rust oracle（`lower_core`+`canonical_json`）**同样接受**该输入且 guest 输出**逐字节等同**（1856 B）。⇒ **guest 正确，测试期望陈旧**（类别 (c)，同燃料半边性质：测试假设过时，非 guest 回归、非能力缺口）。

**因果链（教训，tower 条件 3）**：该断言在测试红期间**从未被求值**——FuelExhausted panic 在到达它之前就中止了测试（复现红点 @:93/:96 的 5-U64 `pipeline` 位于本断言**之前**）。**这正是陈旧期望躲在红测之后的机制**：前面任一红因一出现，后续断言一律不执行、永不暴露。本次燃料与 T2-g3 两个前置红因依序清掉后，它才第一次被求值并现形。

**裁决执行（option a，tower 2026-12-16）**：把该输入**转为 oracle-equality 案例**（`assert_ir_matches_rust`），**非删除**；保留注释说明该形状原按 `MATCH-SHAPE` 期望及变更原因。依据：`docs/reports/m22-support-surface-match.md:55` 记载 `ERR:E-SH-IR-MATCH-SHAPE` 是 checked-arithmetic 路由的**形参计数门**且 **STEP-0536 已拆**（"该身份不再出现在 `checked_add` 头上"）；`:25` 记载幸存门为 "恰好 1 或 2 个形参"（3/12 形参触发），本输入恰好 2 形参 ⇒ **`MATCH-SHAPE` 是错误期望**。同测试内 `error(_): return I64.literal(0)` 已是逐字节等同的 oracle-equality 案例，仅字面量 0→1。

**幸存覆盖（tower 条件 2）**：`MATCH-SHAPE` 身份**仍钉在** `runner/sico-runner/tests/selfhost_compiler.rs:3103`（`set-other-cell` @:3082）与 `:3105`（`wildcard-binding` @:3090）的变异语料。索引映射（R2 订正）：`mutations: [(&str, String); 11]` @:3042 按序 zip 到 `expected_codes` @:3094-:3106，故 `:3103` = `expected_codes[8]` 对应 **`set-other-cell`**，`:3105` = `expected_codes[10]` 对应 `wildcard-binding`（`wrong-return-kind` @:3086 映射到 `:3104` = `ERR:E-SH-IR-TYPE-MISMATCH`，**非** `MATCH-SHAPE`）。已实测该测试 `sico_compiler_refuses_invalid_set_arm_match_shapes_with_typed_identity` 在**本 tip** 下 **1 passed; 0 failed**（334 filtered）⇒ 两处变异**确为真实门命中**，非同类陈旧期望。**判定：已纠正（CORRECTED），非删覆盖。**

### 5.4 测试文件当前状态（绿）
`selfhost_parser` 二进制（燃料修复 + T2-g3 钉 + §5.3 纠正后）：**3 passed; 0 failed**（`sico_parser_emits_recursive_return_expression_trees`、`t2_g3_bare_int_literal_call_arguments_are_refused_by_the_guest`、`sico_lowering_emits_verifier_accepted_scalar_ir_and_refuses_noncanonical_input` 全绿）。oracle 测试在 5e9 下无红点。**guest 尚不能对"裸整数字面量实参"匹配 oracle（T2-g3，§5.2，已钉待 M39）；除此之外测试文件整体绿。**

## 6. 测试命令清单（纠正后实测）

```bash
# 构建（首次 ~4m29s，warm；工具链 msvc）
cd runner/sico-runner && RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc $HOME/.cargo/bin/cargo.exe test --test selfhost_parser --no-run

# 整文件（三测试，纠正后）：3 passed; 0 failed
$HOME/.cargo/bin/cargo.exe test --test selfhost_parser

# oracle 测试（exact）：1 passed; 0 failed
$HOME/.cargo/bin/cargo.exe test --test selfhost_parser sico_lowering_emits_verifier_accepted_scalar_ir_and_refuses_noncanonical_input -- --exact --nocapture

# T2-g3 钉住测试（exact）：1 passed; 0 failed
$HOME/.cargo/bin/cargo.exe test --test selfhost_parser t2_g3_bare_int_literal_call_arguments_are_refused_by_the_guest -- --exact --nocapture

# 幸存 MATCH-SHAPE 覆盖（条件 2）：1 passed; 0 failed（334 filtered）
$HOME/.cargo/bin/cargo.exe test --test selfhost_compiler sico_compiler_refuses_invalid_set_arm_match_shapes_with_typed_identity -- --exact --nocapture

# 燃料 revert-red（条件 4）：临时 SELFHOST_PARSER_FUEL=10_000_000 → FAILED @ :96 got FuelExhausted；恢复 5e9 → 3 passed; 0 failed
```

## 7. 残留阻塞

- **T2-g3**（§5.2）：已钉住，关闭归 **M39（STEP-0740）**（`parser.sico` 实参分类器臂 + 冻结奇偶基线 `selfhost/w3b-semantic-parity-v1.json` 的 5 语料 re-freeze）。本片不动 `parser.sico`、不动基线。
- **第三红因**（§5.3）：已纠正（CORRECTED），无残留；`MATCH-SHAPE` 身份覆盖转移至 `selfhost_compiler.rs:3103/:3105`（本 tip 实测绿）。
- 未跑 `.\tools\verify.ps1`（其 repoRoot 硬编码主检出，会测错树）；未跑根 workspace 全量。
