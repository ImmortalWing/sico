# STEP-0760 — 证据：M102 加号在 `unknown` 操作数上的 check/build 分歧闭合

日期：2026-12-22。任务：M102（worktree `wt-102`，分支
`feat/plusguard-close-the-is-unknown-hole-in-t`，base `dev`）。

本片闭合 M92（STEP-0752，见
`docs/evidence/m23/step-0752-m92-minus-check-build-parity.md`）在**减号面**修掉的**同类分歧**在
**加号面**的残留：M88（STEP-0749）已让 `+` 对每个非 Int 操作数对类型化拒绝，但该拒绝仍被
`if !left.ty.is_unknown() && !right.ty.is_unknown()` 守卫挡住，因此 `"a" + undefinedName`
通过 `sico check`（exit 0）却在 `sico build` 失败（exit 2）。两处都违反 AGENTS.md §3 的
「分别验证 check/build/run、优先类型化拒绝、禁止隐藏回退或语义漂移」与「没有构造可通过 check
却失败 build」。

**基线（所有退出码与诊断均在此基线上实测）**：`dev` 尖端 **`7d984dd`**
（`7d984dd7c550e284694eeed6a0e67822ea762157`），已含 M92（STEP-0752）与 M101（STEP-0759）。
开工时本分支 HEAD = merge-base = `7d984dd`（无本片提交）。下文所有 git 事实均标明测得时的尖端。

---

## 1. 判决：加号拒绝无条件化 —— 一个 `unknown` 操作数也不能让非 Int 的 `+` 通过 check

| 构造 | 旧行为（pre-fix，基线 `7d984dd`） | 新行为 | 诊断 |
|---|---|---|---|
| `"a" + undefinedName`（Text + unknown） | check exit 0 → build exit 2（`unsupported unresolved value undefinedName at bytes 45..58`） | **check 类型化拒绝** | `E2001 TYPE_MISMATCH`「`expected Int, found Text`」，span 存在 |
| `undefinedName + "a"`（unknown + Text） | check exit 0 → build exit 2（`… bytes 39..52`） | **check 类型化拒绝** | `E2001`「`expected Int, found <unknown>`」 |
| `true + undefinedName`（Bool + unknown） | check exit 0 → build exit 2（`… bytes 46..59`） | **check 类型化拒绝** | `E2001`「`expected Int, found Bool`」 |
| `Point(x:1,y:2) + undefinedName`（record + unknown） | check exit 0 → build exit 2（`… bytes 115..128`） | **check 类型化拒绝** | `E2001`「`expected Int, found Point`」 |
| `a + undefinedName`（`let a = 1`，Int + unknown） | check exit 0 → build exit 2（`… bytes 54..67`） | **check 类型化拒绝** | `E2001`「`expected Int, found <unknown>`」 |
| `I64.literal(1) + undefinedName`（I64 + unknown） | check exit 0 → build exit 2（`… bytes 55..68`） | **check 类型化拒绝** | `E2001`「`expected Int, found I64`」 |
| `1 + undefinedName + 2`（链式） | check exit 0 → build exit 2（`… bytes 42..55`） | **check 类型化拒绝** | **2 条** `E2001`（每个顶层 `+` 各一条，见 §3） |
| `(1 + undefinedName)`（括号） | check exit 0 → build exit 2（`… bytes 43..56`） | **check 类型化拒绝** | `E2001`「`expected Int, found <unknown>`」 |

本片范围内的最终不变式：**没有一个含 `unknown` 操作数的非 Int 加号构造能通过 `sico check`
却失败 `sico build`**。上表 8 个形态在 check 类型化拒绝（check 与 build 同诊断），
4 个对照形态不变（见 §2.1）。

### 1.1 为什么只去守卫、不改消息

- **`+` 的可执行面只有 `Int`**（IR `AddInt`）：lowerer 对任意操作数类型一律发 `AddInt`，
  IR verifier 再以 `TypeMismatch` 拒绝（M88 的分歧根源）。`unknown` 操作数不改变这一点——
  lowerer 甚至在更早就以 `unsupported unresolved value` 失败，同样是「check 放行、build 失败」。
- **已知操作数的消息不改**：M88 的既有规则是「报告非 Int 的一侧」（`left` 为 Int 时报 `right`，
  否则报 `left`）。本片只删除 `is_unknown()` 守卫，`operand_ty` 的选择逻辑逐字不变，故
  `"a" + "b"` 仍是 `expected Int, found Text`、`true + true` 仍是 `expected Int, found Bool`、
  record 仍是 `expected Int, found Point`（§2.1 对照表实测一致）。
- **`Int + Int` 与 I64/U64 不受影响**：这两条早退分支在守卫之前，`Int + Int` 仍折叠为
  `checked_add` 常量并可执行，同宽 `I64`/`U64` 仍走 RFC-0003 的
  `expected <T>.checked_add, found unchecked +` 拒绝（§2.1 实测 check 1 / build 1 不变）。
- **`unknown` 侧打印 `<unknown>`**：`Type::Unknown` 的 `Display` 是 `<unknown>`
  （`crates/sico-semantics/src/types.rs`），故 `undefinedName + "a"`（unknown 在左）报
  `found <unknown>`，而 `"a" + undefinedName`（Text 在左，被既有选择规则报出）仍报
  `found Text`。这是**既有选择规则的既有语义**，本片不改动它；若 owner 希望 unknown 侧总是报出
  另一侧的已知类型，是诊断文案的独立取舍。

## 2. 修复前复现（pre-fix 二进制，基线 `7d984dd` 上于本片改动**前**构建）

| 源 | `sico check` | `sico build` |
|---|---|---|
| `return "a" + undefinedName` | exit 0 | exit 2：`unsupported unresolved value undefinedName at bytes 45..58` |
| `return undefinedName + "a"` | exit 0 | exit 2：`… bytes 39..52` |
| `return true + undefinedName` | exit 0 | exit 2：`… bytes 46..59` |
| `Point(x:1,y:2) + undefinedName` | exit 0 | exit 2：`… bytes 115..128` |
| `let a = 1 / return a + undefinedName` | exit 0 | exit 2：`… bytes 54..67` |
| `return I64.literal(1) + undefinedName` | exit 0 | exit 2：`… bytes 55..68` |
| `return 1 + undefinedName + 2` | exit 0 | exit 2：`… bytes 42..55` |
| `return (1 + undefinedName)` | exit 0 | exit 2：`… bytes 43..56` |

**与任务描述的一处偏差（如实记录）**：任务背景把 build 失败文案写为 `unsupported core
expression`。实测 build 失败文案是 **`cannot lower <file>: unsupported unresolved value
undefinedName at bytes N..M`**，退出码 2 一致。分歧类（check 0 / build 2）与结论不变，
但文案是 lowerer 对**未解析值**的路径，不是 `unsupported core expression`。

### 2.1 对照形态（pre-fix 与 post-fix 必须一致；均已实测 post-fix）

| 源 | pre-fix check / build | post-fix check / build | 一致 |
|---|---|---|---|
| `return 40 + 2`（Int + Int 字面量） | 0 / 0 | 0 / 0 | ✅ 保持可执行 |
| `let a = 1 / return a + 2`（Int + Int 变量） | 0 / 0 | 0 / 0 | ✅ 保持可执行 |
| `return "a" + "b"`（Text + Text） | 1 / 1：`E2001 expected Int, found Text` | 1 / 1：同 | ✅ 文案不变 |
| `return true + true`（Bool + Bool） | 1 / 1：`E2001 expected Int, found Bool` | 1 / 1：同 | ✅ 文案不变 |
| `return I64.literal(1) + I64.literal(2)` | 1 / 1：`E2001 expected I64.checked_add, found unchecked +` | 1 / 1：同 | ✅ 文案不变 |
| `return U64.literal(1) + U64.literal(2)` | 1 / 1：`E2001 expected U64.checked_add, found unchecked +` | 1 / 1：同 | ✅ 文案不变 |

即：`Int + Int` 与 I64/U64 `checked_add` 判决未被本片触碰，已知操作数的拒绝文案逐字不变。

## 3. 链式加号的诊断密度

`return 1 + undefinedName + 2` 报 **2 条 `E2001`**，span 分别在 `…:2:10` 与 `…:2:14`
（外层 `1 + (undefinedName + 2)` 与内层 `undefinedName + 2` 各一条），两条消息均为
`expected Int, found <unknown>`。

**与 M92 对齐**：M92 把二元减号拒绝无条件化后，`a - b - c` 报 2 条 `E2001`（每个顶层 `-`
各一条）。本片使加号得到**完全相同的密度**——每个顶层 `+` 各一条。任务要求「匹配或解释差异」，
此处是**匹配**，无差异。代价与收益同 M92 §3.1 的判断：不削弱不变式（构造仍通过不了 check），
且更准确（每个加号都被点名）。

## 4. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `crates/sico-semantics/src/checker.rs` | 修改 | 删除 `infer_expression` 加号分支中 `+` 拒绝的 `if !left.ty.is_unknown() && !right.ty.is_unknown()` 守卫（基线 `7d984dd` 下为 2642 行），并补 M102 注释说明与 M92 减号同一理由。`operand_ty` 选择与 `E2001 TYPE_MISMATCH` 文案逐字不变 |
| `crates/sico-codegen-wasm/tests/check_build_parity.rs` | 修改 | 新增 **3 个测试函数**：`plus_with_an_unknown_operand_is_refused_at_check_and_build_agrees`（6 个 unknown 形态，断言精确消息与 span，并断言 build 通道以同一 `E2001` 拒绝）、`chained_plus_with_an_unknown_operand_reports_the_refusal_on_each_plus`（链式 2 条，密度对齐 M92）、`parenthesised_plus_with_an_unknown_operand_is_refused_at_check_and_build_agrees`；文件头 doc comment 同步 M102 |
| `tests/language-matrix/application-profile-v0.json` | 修改 | `refused` 新增 `unchecked-plus-unknown-operand`（`check:false/build:false/run:false`，`refusal` 记录 `E2001` 与两种消息，`step` 为 STEP-0760，`notes` 记录已知操作数文案不变、`Int + Int` 与 I64/U64 `checked_add` 不受影响，以及裸未解析值仍是独立缺口） |
| `docs/evidence/m23/step-0760-m102-plus-unknown-operand.md` | 新增 | 本证据 |

未改：`diagnostics/catalog.json`（复用既有 `E2001`，未新增诊断码）；`crates/sico-ir/**`
（未新增 IR 操作）；`tests/end-to-end/**`（**本片未新增任何 `.sico` 夹具**，故不涉及
bootstrap_bundle post-freeze 语料登记）；`runner/**`；PowerShell 守卫与 `tools/verify.ps1`。

**范围说明（供审查裁决）**：任务的附加指令明确点名
`crates/sico-codegen-wasm/tests/check_build_parity.rs`（「check/build parity tests」），
而自动生成的范围行只列 `crates/sico-semantics/**`、`tests/language-matrix/**`、
`docs/evidence/m23/**`。本片按附加指令的**明确点名**落 parity 测试（与 M92 同一文件、同一样式，
追加在文件尾），并在本报告与 final summary 显式标记此范围偏差。若审查要求测试移入
`crates/sico-semantics/`（范围内），是单文件 follow-up；本片已按指令执行。

## 5. 验证命令与结果

运行环境：Windows 主机；根 workspace 工具链 **MSVC `1.100.0-x86_64-pc-windows-msvc`**
（`rustup toolchain list` 显示该工具链为 active；显式传 `RUSTUP_TOOLCHAIN`）。
`cargo` = `%USERPROFILE%\.cargo\bin\cargo.exe`。
`CARGO_TARGET_DIR=C:/sico-build/plusguard`（**C: 盘**；D: 已用 74%）。
CLI 探针数据由 `C:/sico-build/plusguard/debug/sico.exe`（`cargo build -p sico-cli`，
同 `CARGO_TARGET_DIR`）逐条驱动。

| # | 命令 | 结果 |
|---|---|---|
| A | `cargo test -p sico-codegen-wasm --test check_build_parity` | **EXIT 0**：**19/19 通过**（M88 的 7 个 + M92 的 9 个 + M102 新增 3 个），0.95s |
| B | `cargo test -p sico-semantics` | **EXIT 0**：**16/16 通过**（含 `large_local_scope_and_deep_expression_remain_deterministic`、`deterministic_semantic_inputs_are_bounded_and_repeatable`），doc-tests 0/0 |
| C | `tools/validate-step-0131.ps1` | 见 §5.1（**基线与改动后均 EXIT 0**） |
| D | `cd runner/sico-runner && cargo test --test bootstrap_bundle frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle` | 见 §5.1（MSVC，独立 `CARGO_TARGET_DIR=C:/sico-build/plusguard-runner`） |
| E | `tools/verify.ps1 -Scope docs` | 见 §5.1 |
| F | `tools/verify.ps1 -Scope core` | 见 §5.1 |

### 5.1 实跑记录

- **C**：`tools/validate-step-0131.ps1`（**矩阵改动落地后**重跑）→ **EXIT 0**，末行
  `validate-step-0131: OK (matrix fixture, corpus paths, registry surface)`；其内的 sico-ir
  registry probe `1 passed; 0 failed`（`canonical_map_set_instantiations_resolve`）。矩阵新增行只落在
  `refused` 段，不触及脚本断言的 `schema`/`step`/`rfc`/`matrix.executable.*`/
  `matrix.refused.<既有成员>` 中任何一项。
- **D**：`cd runner/sico-runner && cargo test --test bootstrap_bundle
  frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle` → **EXIT 0**：**1/1 通过**
  （0 失败，3 filtered out；test 0.69s，runner workspace 冷构建 11m58s）。MSVC 工具链、
  `CARGO_TARGET_DIR=C:/sico-build/plusguard-runner`（C: 盘）。确认本片未在 `tests/end-to-end/**`
  下新增任何未登记 `.sico` 夹具，冻结语料清单完整、构成规范 bundle（M101 曾因未登记而被此门
  拦截，本片无此问题）。
- **E**：`tools/verify.ps1 -Scope docs` → **VERIFY_OK**（exit 0）。全部通过：
  `validate-step-0124`（STEP_0124_OK milestones=M14-M28）、`validate-v1-version-single-source`
  （V1_VERSION_SINGLE_SOURCE_OK version=0.1.0）、`user-guide switcher`（28 files / 14 pairs）、
  `status-truth guard`（STATUS_TRUTH_OK）、`git diff --check`、
  `validate-release-gate-contract`（requirements=38 gates=11 decisions=10）。
  `target/verify-logs/verify-docs-20261222-014005.log`。
- **F**：`tools/verify.ps1 -Scope core` → **VERIFY_OK**（exit 0）。
  `runner prerequisite` ✓、`cargo fmt --check`（3.8s）✓、`cargo clippy --workspace
  --all-targets --all-features -- -D warnings`（46.9s）✓、
  `cargo test`（workspace，per-binary bounded）（440.6s）**117 通过 / 0 失败 / 0 超时，of 117 二进制**✓、
  `validate-module-boundaries` → `MODULE_BOUNDARIES_OK model=openjdk-style packages=31
  exceptions=4`✓。`target/verify-logs/verify-core-20261222-014117.log`。
  **环境适配（gitignored 产物，不进入提交）**：本 worktree 的 `target/tooling/` 原无 wasmtime，
  verify pre-flight 在线拉取 `wasmtime-v46.0.1-x86_64-mingw.zip`（约 9 分钟，成功）并解压，
  这是 pre-flight 慢的唯一原因，与本片源码无关。

## 6. 诚实性核对与证据标签

- **`internal-fixture`**：3 个新测试在 crate 内用真实 `analyze`/`lower_core` 驱动最小源，
  判决由可复现测试证明；CLI 探针退出码为真机实跑。
- **无隐藏回退 / 无语义漂移**：本片只**删除一个守卫**，不新增分支、不新增 IR 操作、不改文案。
  §2 表 8 个形态全部从「check 0 / build 2」变为「check 1 / build 1，同诊断」；§2.1 表 6 个
  对照形态逐字不变。
- **诊断与 span 稳定**：全部复用既有 `E2001 TYPE_MISMATCH`（消息模板
  `expected {expected}, found {found}`，已在 `diagnostics/catalog.json` 登记）；span 来自表达式
  range，测试断言 `source.span(range)` 存在。未新增诊断码。
- **确定性**：检查器分支无目录序/哈希依赖；既有 `deterministic_semantic_inputs_are_bounded_and_repeatable`
  与 `large_local_scope_and_deep_expression_remain_deterministic` 均通过（B）。

## 7. 未运行项 / 范围外 follow-up（如实陈述）

- **`return nope` 与 `let x = nope`（裸未解析值）在基线 `7d984dd` 上仍是
  check exit 0 / build exit 2**（build 文案 `cannot lower …: unsupported unresolved value nope
  at bytes 38..42` / `… bytes 39..43`）。这是**检查阶段对未解析值不做诊断**的更深缺口：
  加号拒绝再无条件，也只覆盖「未解析值出现在加号操作数位置」这一形态；`return nope` 单独、
  `let x = nope` 单独均无 `+`，因此本片**无法**覆盖它们。**本片未修、也不声称已修**；
  修复应在检查器对未解析标识符产出诊断（M92 §7 已将其登记为独立 follow-up）。
- **`run` 通道未新测**：本片不改可执行面（`Int + Int` 仍走既有 `AddInt`，由既有 parity 测试
  `int_plus_still_checks_and_builds` 背书）。新增形态全部是拒绝，无 run 语义。
- **`tests/end-to-end/**` 未新增夹具**：拒绝形态以 crate 内最小源固化。若 owner 需要加号拒绝面的
  e2e 负例夹具（类似 `record-refusal-*.sico` 的形状），是独立 follow-up。
- **`docs/user-guide/TROUBLESHOOTING.{md,en.md}`**：不在本片范围（本片不新增用户可见的可执行面，
  也未新增用户指南排错条目）。
- **runner workspace**：`runner/sico-runner/` 为独立 workspace，本片未改其源码；§5 表 D 的
  冻结语料门在此 workspace 单独实跑（MSVC，独立 `CARGO_TARGET_DIR`），见 §5.1。
  **环境适配（gitignored 产物，不进入提交）**：`runner/sico-runner/target/debug/sico-runner.exe`
  由主检出复制，供 `crates/sico-cli` 的 runner 测试二进制定位（M92 同一做法）；本片验证期间未重建
  runner（其源码在 `7d984dd` 与本基线一致）。
