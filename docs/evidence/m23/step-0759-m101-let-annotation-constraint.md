# STEP-0759 — 证据：M101 编译器一致性 — 带类型注解的 `let` 绑定不再静默降级为 `unknown`

日期：2026-12-21。任务：M101（worktree `wt-101`，分支
`feat/letannotation-stop-annotated-let-binding`，base `dev`）。本片修复 review-m93-r2 在审计
M93 证据时发现的 **check/build 分歧**（与 M88/M92 同款缺陷类）：检查器的 `Let` 分支从
`line.tokens[3..]` 推断 RHS（`crates/sico-semantics/src/checker.rs:239-262`），对
`let n1: Number = 0` 该切片从注解 token 开始，于是绑定被插入为 `unknown`、注解被静默丢弃。

范围：`crates/sico-semantics/**`、`crates/sico-ir/**`、`tests/language-matrix/**`、
`tests/end-to-end/**`、`docs/evidence/m23/**`（本证据）。

---

## 1. 判决：注解是绑定上的「已验证约束」，不是被丢弃的标记 —— 全部在 `check` 阶段类型化拒绝

| 构造 | 旧行为 | 新行为 | 诊断 |
|---|---|---|---|
| `let x: T = v`（v 不是 T，含注解命名未解析类型） | check 通过（绑定 `unknown`）→ 消费后 build `TypeMismatch`；未消费则两通道通过 | **check 类型化拒绝** | `E2001 TYPE_MISMATCH`「`expected T, found <v>`」，span = 初始化式 range |
| `let x: T = v`（v : T，注解匹配） | check 通过、build 通过（注解被丢弃但初始化式驱动绑定类型，二者巧合一致） | check 通过、build 通过（注解被校验且与初始化式一致） | — |
| 无注解 `let x = v`（对照） | check 通过、build 通过 | 不变 | — |

### 1.1 为什么「校验约束」而非「一律拒绝」或「实现注解」

- **「一律拒绝」需要新诊断码**。诊断协议（`diagnostics/README.md` 变更规则）规定新码必须先登记
  `diagnostics/catalog.json` 并配最小 compile-fail case，而 `diagnostics/**` 不在本 mission 范围
  （范围仅 `crates/sico-semantics`、`crates/sico-ir`、`tests/language-matrix`、`tests/end-to-end`、
  `docs/evidence/m23`）。复用既有 `E2001 TYPE_MISMATCH`（`expected {expected}, found {found}`，
  已登记、参数集一致）与 `E2002 IMPLICIT_NUMERIC_CONVERSION`（Int→I64/U64/Float）是范围内、符合
  协议的做法：二者正是「注解声明期望类型、初始化式给出实际类型」这一不匹配的既有通道。
- **「实现注解」超出本片**：结构化 AST 已建模注解（`Stmt::Let.type_annotation`），但 `sico-ir`
  的 lowerer 以 `=` 后的初始化式绑定类型（`stmt.rs:203/1908` `tokens[equal+1..]`），注解对绑定
  类型零影响。让绑定取注解类型需改 lowerer（新增声明支持、无语料消费者），且对
  `let x: T = unknown_initializer` 仍可能与 build 分歧。本片取最小诚实路径：**绑定仍取初始化式
  类型**（两通道一致），注解仅作为必须满足的约束 —— 对通过的每个程序，注解类型与初始化式类型
  相同，注解「不添加任何东西」（RFC-0049 §3 原话），但**被校验而非被丢弃**。
- **RFC-0049 §3 一致性**：`let x: T = if …`（let-bound 块形 + 注解）在 v0 是 parse 拒绝
  （`runner/sico-runner/tests/language_batch3.rs::annotated_let_bound_form_stays_a_parse_refusal`
  断言 `MismatchedClose`），本片不改；普通形 `let x: T = v` 现为「注解必须与初始化式一致」的
  约束拒绝。二者共同满足「v0 无绑定类型注解」的契约精神，且不再有「注解被接受后丢弃」的
  隐藏回退（AGENTS.md §3 红线）。

## 2. 修复前复现（prebuilt `target/debug/sico.exe`，dev 17eab4a 行为）

| 源 | `sico check` | `sico build` | 说明 |
|---|---|---|---|
| `let n1: Number = 0; let n2: Number = 0; let s = n1 + n2` | **exit 0** | **exit 0** | 注解丢弃 → 操作数 `unknown` → `+` 拒绝被 `!is_unknown` 守卫跳过（checker.rs:2519-2521） |
| `function main() returns Text: let n1: Number = 0; return n1` | **exit 0** | **exit 2**（`IR verifier … TypeMismatch`） | 绑定 `unknown` → build 以 `0`（Int）绑定 → 返回 Text 处不匹配 |
| 同上（无注解对照） | exit 1 `E2001 expected Text, found Int` | exit 1 同诊断 | 对照：无注解时拒绝正确 |
| `let m: Text = 0` + `sico.text.concat(m, "x")` | **exit 0** | **exit 2**（`IR verifier … TypeMismatch`） | 任务原文 shape C |
| `let m: Text = 0`（未消费） | **exit 0** | **exit 0** | 注解被静默接受（绑定 `unknown`，m 未用） |
| `let x: I64 = I64.literal(1)` | exit 1 `E2031 unresolved call target I64=I64.literal` | exit 1 同诊断 | 注解 token 被误并入调用名（`I64 = .literal`） |

即：两个缺陷构造「check 通过、build 失败」（或「check 通过、本应拒绝却放行」），与
STEP-0748 §3 的同类；`let x: I64 = I64.literal(1)` 则是误解析伪影（注解 token 污染调用名）。

## 3. 修复后行为（同一批源，post-fix 二进制）

| 源 | `sico check` | `sico build` | 一致 |
|---|---|---|---|
| `let n1: Number = 0; let n2: Number = 0; let s = n1 + n2` | exit 1（2× `E2001 expected Number, found Int`） | exit 1 同诊断（同 line:col） | ✅ |
| `function main() returns Text: let n1: Number = 0; return n1` | exit 1（`expected Number, found Int` + `expected Text, found Int`） | exit 1 同诊断 | ✅ |
| 无注解对照 | exit 1 `E2001 expected Text, found Int` | exit 1 同诊断 | ✅（行为不变） |
| `let m: Text = 0` + concat | exit 1（`expected Text, found Int`） | exit 1 同诊断 | ✅ 不再触达 IR 校验器 |
| `let x: Int = 0; return x`（匹配） | exit 0 | exit 0 | ✅ |
| `let x: I64 = I64.literal(1)`（匹配） | exit 0 | exit 0 | ✅（不再 E2031 伪影） |
| `let x: Frobnitz = 0`（未解析类型） | exit 1 `E2001 expected Frobnitz, found Int` | exit 1 同诊断 | ✅ |

关键事实（同 M88 §3）：`lower_core`（build 通道入口，`crates/sico-ir/src/lower.rs:209`）先跑
语义检查（`analyze_with_interfaces`），失败即返回 `CoreLowerError::Semantic(…)`
（`lower.rs:293-296`），不到达 IR 校验或 codegen。
因此修复后，注解与初始化式不匹配的 `let` 在 check 与 build 两通道以**同一 typed 诊断**一致拒绝；
`let x: T = v`（匹配）两通道一致接受。不再有「带注解的 let 通过 check 却失败 build」。

## 4. 语料枚举（改动前，先于任何修改）

- **全仓 `.sico`（worktree + 主 checkout，478 个文件）**：以正则
  `^[[:space:]]*let[[:space:]]+NAME[[:space:]]*:[[:space:]]*TYPE[[:space:]]*=` 检索，
  **0 个**带类型注解的 `let` 站点。frozen 语料（`semantic-cases/`、`diagnostics/implementation-cases/`、
  `tests/end-to-end/`、`examples/`、`selfhost/`、`pilots/`、`guests/`、`ai-eval/`）**不依赖**注解形。
- **唯一消费方（均在本片范围外、且不受影响）**：
  - `crates/sico-hir/src/ast.rs:1215`：HIR 单元测试，`let x: I64 = I64.literal(1)` 断言降级为
    `Stmt::Let`；不运行检查器，本片 checker-only 改动不影响。
  - `runner/sico-runner/tests/language_batch3.rs:366`：`let x: I64 = if …`（注解 + let-bound 块形），
    断言为 **parse 拒绝**（`MismatchedClose`，RFC-0049 §3），本片不改 parse 通道。
- **结论**：修复不破坏 frozen 语料（语料根本不含注解形）；唯一「匹配」消费方是 HIR 测试，它在
  修复后仍为 `Stmt::Let`（且 `let x: I64 = I64.literal(1)` 现在真正通过 check/build，不再 E2031）。

## 5. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `crates/sico-semantics/src/checker.rs` | 修改 | `Let` 分支：RHS = `=` 后的切片（`try`/`propagates` 逻辑作用于该切片）；注解取 `tokens[3..=eq_pos)`，经 `parse_type` + `require_type` 校验（不匹配 → E2001/E2002，span = 初始化式）；绑定仍取 `value.ty`（初始化式类型，与 lowerer 一致） |
| `crates/sico-ir/tests/let_annotation_parity.rs` | 新增 | 8 个 check/build 对齐测试（check 走 `analyze`、build 走 `lower_core`）：不匹配、消费不再触达 IR 校验器、匹配、未解析类型、`+` 喂养（shape A）、Text 函数返回（shape B）、无注解对照、语料形 fixture |
| `tests/end-to-end/let-annotation-mismatch.sico` | 新增 | 语料形拒绝 fixture（被 parity 测试实读、实断言） |
| `tests/language-matrix/application-profile-v0.json` | 修改 | `executable.let-binding-type-annotation-matching`（check/build true，不声称 run——无语料消费者）+ `refused.let-binding-type-annotation-mismatch`（E2001 拒绝，覆盖未解析类型与 `+` 喂养） |
| `docs/evidence/m23/step-0759-m101-*.md` | 新增 | 本证据 |

未改：`crates/sico-ir/src/**`（lowerer 已以 `=` 后切片绑定，无需改）；`runner/**`、
`diagnostics/**`、`docs/user-guide/**`、`docs/STATUS.md`、`tools/verify.ps1`。

## 6. 验证命令与结果

运行环境：Windows 主机；根 workspace 工具链 `1.100.0-x86_64-pc-windows-msvc`（active）；
`cargo` = `%USERPROFILE%\.cargo\bin\cargo.exe`；`CARGO_TARGET_DIR` 复用主 checkout `target/`。

| # | 命令 | 结果 |
|---|---|---|
| A | `cargo test -p sico-ir --test let_annotation_parity` | **EXIT 0**：8/8（含语料形 fixture 断言） |
| B | `cargo test -p sico-semantics -p sico-ir` | **EXIT 0**：semantics lib 12 + semantic_properties 16；ir lib 12 + contract 10 + core_lowering 26 + dump_oracle_ir 1 + flow_lowering 5 + modules_lowering 3 + let_annotation_parity 8 |
| C | `tools/validate-step-0131.ps1` | **OK**（矩阵 fixture、语料路径、registry 探针 1/1） |
| D | `tools/verify.ps1 -Scope docs` | **VERIFY_OK**（validate-step-0124、validate-v1-version-single-source、user-guide switcher 28 文件/14 对、status-truth、git diff --check、validate-release-gate-contract 全绿；日志 `target/verify-logs/verify-docs-20261221-213059.log`） |
| E | `tools/verify.ps1 -Scope core` | **VERIFY_OK**（fmt ✓、clippy ✓、**116/116 测试二进制通过**、validate-module-boundaries ✓；日志 `target/verify-logs/verify-core-20261221-213750.log`）。首轮因 `ensure-wasmtime.ps1` 无法联网下载 wasmtime（环境问题，非本片改动）中断，从主 checkout `target/tooling` 复用 `wasmtime-v46.0.1` 并复用 runner 二进制后重跑通过；fmt/clippy 两轮修正是本片测试文件的格式/内联参数问题 |

## 7. 未运行项 / 范围外 follow-up（如实陈述）

- **二元/一元 `-` 的 `+` 同类分歧**：M92（二进制/一元减拒绝）尚在返工、不在 dev base。本片按
  任务指示覆盖 `+` 表面；实测 `let n1: Number = 0; let n2: Number = 0; let s = n1 - n2` 现为
  **check exit 1**（2× `E2001 expected Number, found Int`）、build exit 1 同诊断 —— 即**带注解的
  let 因注解不匹配在 check 拒绝，无论喂给 `+` 还是 `-`**，因此不存在「带注解的 let 喂给 `-` 通过
  check」的形态。`-` 自身在 dev 上仍不拒绝（M92 未合并），故本片不构建断言 `-` 拒绝的测试；
  `-` 的独立拒绝由 M92 合并后负责，本片不修改 `-`/`+` 拒绝逻辑本身。
- **标量 profile 的 `unsupported non-scalar local`**：`function main() returns Unit: let a = "ok"` 在
  标量 profile 下 `sico build` 报 `unsupported non-scalar local`（check 通过）。经无注解对照
  （`let a = "ok"` 同诊断）确认是**既有后端限制**、与注解无关，非本片引入；本片未改 codegen。
- **注解 + let-bound 块形（`let x: T = if …`）**：仍为 parse 拒绝（RFC-0049 §3），本片未触碰。
- **`tools/verify.ps1 -Scope match / ui / runner`**：未运行。本片未动 M22 账本、M24 UI、
  `runner/**`（`sico-ir/tests` 与 `tests/**` 为新增测试/语料，不属 runner workspace）。
- **诊断码**：复用 `E2001 TYPE_MISMATCH` 与 `E2002 IMPLICIT_NUMERIC_CONVERSION`（均已登记、
  参数集一致），未新增码（见 §1.1）；未触碰 `diagnostics/catalog.json`。
