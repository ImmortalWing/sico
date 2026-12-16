# STEP-0734 — M22：`selfhost_parser` 预存红测的 FuelExhausted 归因与修复（测试侧燃料预算对齐 script-v0 前端档位）

日期：2026-12-16。分支：`feat/selfhost-parser-fuel-fix-the-pre-existin`（基 `dev`，工作树 `wt-33`）。
任务：`runner/sico-runner/tests/selfhost_parser.rs:82` 的 `sico_lowering_emits_verifier_accepted_scalar_ir_and_refuses_noncanonical_input` 在 dev 上以 `RunOutcome::FuelExhausted` 预存红。两名独立 agent 已在 dev 基 `c215007` 复现，故本片不再复证"预存"，只做归因。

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

**判定证据二：需求超预算曲线**（U64 intrinsic 数 → 精确耗量，fuel=1e12，均与 oracle 逐字节等同）：

| 输入 | 指令数 | IR 字节 | 实测耗量（fuel） | 备注 |
|---|---|---|---|---|
| `u64_n1` | 1 | 570 | 2,406,225 | 通过 |
| `u64_n2` | 2 | 693 | 4,055,716 | 通过 |
| `u64_n3` | 3 | 815 | 5,479,722 | 通过 |
| `u64_n4` | 4 | 933 | 6,821,973 | 通过 |
| `u64_n5`（失败输入） | 5 | 1,063 | **10,492,213** | **> 10,000,000 默认** |
| `i64_n4` | 4 | 945 | 8,860,579 | 通过 |

整测试全部正向输入的实测最大值（逐输入 `run_with_fuel` 取样）= **10,492,213**（即上述 `u64_n5`）。默认预算 `RunnerLimits::default().fuel = 10_000_000` 比它低 **4.9%**。耗量随指令数近似线性且带超线性项（第 5 条指令边际 3.67e6 > 前几步 ~1.4e6）——与 M22 已知的 `text.concat` 左折叠 IR-JSON 装配（STEP-0608/0609，O(n²) 拷贝）一致，属**固有条数驱动**，非回归。

**判定证据三：类别 (b) 而非 (a)**：guest 输出正确（证据一），曲线为固有超线性装配（证据二），且 `selfhost/parser.sico` 本次未改动、失败在 dev 基 c215007 即存在（两名独立 agent 复现，任务说明）。故非 guest 回归。

**类别判定结论：类别 (b)** —— 该测试把 guest 燃料预算取为 `RunnerLimits::default()`（10,000,000），低于 guest 对该形状的实测需求 10,492,213；同一 guest 前端的兄弟自host测试（`selfhost_checker.rs:81`、`selfhost_formatter.rs:136`）均用 `5_000_000_000`，`selfhost_compiler.rs`/`selfhost_module_qualification.rs`/`selfhost_multimodule_probe.rs` 用 `1e12`，`selfhost_formatter_component_measurement.rs` 与 `m22_fuel_profile.rs` 用 ADR-0015 冻结资格上限 `800_000_000_000`。测试假设错误（类别 (c)）是同一事实的测试侧表述：该测试应使用 script-v0 前端档位预算而非裸 `RunnerLimits::default()`。

## 3. 修复（任务 3，限 scope 内）

`runner/sico-runner/tests/selfhost_parser.rs`：新增测试侧常量 `SELFHOST_PARSER_FUEL: u64 = 5_000_000_000`，并把 `assert_ir_matches_rust` 的 guest 运行从 `&RunnerLimits::default()` 改为 `&RunnerLimits { fuel: SELFHOST_PARSER_FUEL, ..RunnerLimits::default() }`。该常量为 script-v0 前端自host档位预算（兄弟测试 `selfhost_checker`/`selfhost_formatter` 同值），是实测需求 10,492,213 的 **477×**，低于 ADR-0015 资格上限 800e9，故**非无证据上调**（见 §2 测量表）。生产默认 `RunnerLimits::default()`（`limits.rs`）**未改动**；`selfhost/parser.sico` 未改动；`selfhost/codegen.sico` 未触碰（单写规则）；冻结语料/账本基线未刷新。

## 4. Revert-red 证据（任务 4）

同一命令，三态：

| 状态 | 结果 | 首个失败点 |
|---|---|---|
| 修复前（默认 10M） | FAILED，`got FuelExhausted` | `tests\selfhost_parser.rs:93`（5-U64 `pipeline`） |
| 撤修复（`git checkout` 该文件） | FAILED，`got FuelExhausted`（同修复前） | 同上 |
| 修复后（5e9） | FAILED，`got Domain { invalid-input, "ERR:E-SH-IR-CALL-ARGUMENT" }` | `tests\selfhost_parser.rs:96`（choose-chain） |

即：删除修复 → 测试回到**原红**（FuelExhausted）；恢复修复 → **FuelExhausted 消失**，但测试推进到下一个独立红因（见 §5）。`sico_parser_emits_recursive_return_expression_trees` 两态均绿（不受影响；整文件 `cargo test --test selfhost_parser` 修复后：`1 passed; 1 failed`，失败仅剩 §5 的 T2-g3）。

## 5. 后续红因（独立、已知 M22 前端缺口 T2-g3）—— 超出本片 scope，已升级

修复燃料后测试推进，暴露**第二个、燃料无关的预存红因**：两个正向输入在 5e9 下仍被 guest 以 `Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-ARGUMENT" }` 拒绝，而 Rust oracle 接受（已实测 `lower_core` = Ok，1640 B IR）：

1. `choose` 链：`let second = choose(value, true, first)`；`let third = choose(7, ready, second)` —— 用户调用实参含裸整数字面量 `7` / `true`。
2. `add(base, 35)`：`let total = add(base, 35)` —— 用户调用实参含裸整数字面量 `35`。

二者共同点：**用户函数调用的实参是裸整数字面量**（非形参/局部/字符串/`U64.literal(n)`）。这是文档记载的 **T2-g3** 缺口（`docs/reports/m22-support-surface-t2-text-length.md`：`stc_call_operand_packed` 的实参分类只认形参/局部/字符串字面量/`U64.literal(n)`，否则 `ERR:E-SH-IR-CALL-ARGUMENT`）。该缺口已登记进冻结语义奇偶基线 `selfhost/w3b-semantic-parity-v1.json`（5 个语料文件记为 `guest-domain:invalid-input:ERR:E-SH-IR-CALL-ARGUMENT`，如 `tests/end-to-end/block-solver.sico`）。关闭它需改 `selfhost/parser.sico` 的实参分类器且**必然使该冻结奇偶基线失效**，而任务明令"不得刷新冻结语料/账本基线"且本片为燃料归因片 —— 故按任务 3"真因在 scope 外则停、保留诊断并升级"，该缺口已 `tower.send` 升级，不在此片内动工。

## 6. 测试命令清单

```bash
# 构建（首次 ~4m29s，warm；工具链 msvc）
cd runner/sico-runner && RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc $HOME/.cargo/bin/cargo.exe test --test selfhost_parser --no-run

# 复现 / 修复态（单测试）
$HOME/.cargo/bin/cargo.exe test --test selfhost_parser sico_lowering_emits_verifier_accepted_scalar_ir_and_refuses_noncanonical_input -- --exact --nocapture

# 整文件（两测试）
$HOME/.cargo/bin/cargo.exe test --test selfhost_parser
```

## 7. 残留阻塞

- 本片只解除 FuelExhausted（燃料档位）；`selfhost_parser` 红测仍红于 T2-g3（§5），已升级待裁决。
- 未跑 `.\tools\verify.ps1`（其 repoRoot 硬编码主检出，会测错树）；未跑根 workspace 全量。
