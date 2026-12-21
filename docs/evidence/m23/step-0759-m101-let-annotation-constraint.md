# STEP-0759 — 证据：M101 编译器一致性 — 带类型注解的 `let` 绑定不再静默降级为 `unknown`

日期：2026-12-21；round-3 rework（review-m101-r2 的 P2-1 + P3-1…P3-6）：2026-12-22。任务：M101（worktree `wt-101`，分支
`feat/letannotation-stop-annotated-let-binding`，base `dev`，rebase 后为 `257a4d2`，M92 已合并）。
本片修复 review-m93-r2 在审计 M93 证据时发现的 **check/build 分歧**（与 M88/M92 同款缺陷类）：
检查器的 `Let` 分支从 `line.tokens[3..]` 推断 RHS（`crates/sico-semantics/src/checker.rs`），对
`let n1: Number = 0` 该切片从注解 token 开始，于是绑定被插入为 `unknown`、注解被静默丢弃。

范围：`crates/sico-semantics/**`、`crates/sico-ir/**`、`tests/language-matrix/**`、
`tests/end-to-end/**`、`docs/evidence/m23/**`（本证据）。

---

## 1. 判决：注解是绑定上的「已验证约束」，不是被丢弃的标记 —— 全部在 `check` 阶段类型化拒绝

| 构造 | 旧行为 | 新行为 | 诊断 |
|---|---|---|---|
| `let x: T = v`（v 不是 T，含注解命名未解析类型） | check 通过（绑定 `unknown`）→ 消费后 build `TypeMismatch`；未消费则两通道通过 | **check 类型化拒绝** | `E2001 TYPE_MISMATCH`「`expected T, found <v>`」，span = 初始化式 range |
| `let x: A = v`（A 非 v0 类型表达式：`(Int, Int)`、`[Int]`、`sico.text.Text`、尾随杂项） | check 通过（`parse_type` 返回 `Unknown`/忽略尾部，`types_compatible` 视为兼容）→ 注解被接受并丢弃 | **check 类型化拒绝** | `E2001 TYPE_MISMATCH`「`expected <注解全文>, found <v>`」，span = 初始化式 range（如 `expected (Int,Int), found Int`、`expected sico.text.Text, found Text`） |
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
  的 lowerer 以 `=` 后的初始化式绑定类型（`stmt.rs:219/:279/:1913` `tokens[equal+1..]`），注解对绑定
  类型零影响。让绑定取注解类型需改 lowerer（新增声明支持、无语料消费者），且对
  `let x: T = unknown_initializer` 仍可能与 build 分歧。本片取最小诚实路径：**绑定仍取初始化式
  类型**（两通道一致），注解仅作为必须满足的约束 —— 对通过的每个程序，注解类型与初始化式类型
  相同，注解「不添加任何东西」（RFC-0049 §3 原话），但**被校验而非被丢弃**。
- **RFC-0049 §3 一致性**：`let x: T = if …`（let-bound 块形 + 注解）在 v0 是 parse 拒绝
  （`runner/sico-runner/tests/language_batch3.rs::annotated_let_bound_form_stays_a_parse_refusal`
  断言 `MismatchedClose`），本片不改；普通形 `let x: T = v` 现为「注解必须与初始化式一致」的
  约束拒绝。二者共同满足「v0 无绑定类型注解」的契约精神，且不再有「注解被接受后丢弃」的
  隐藏回退（AGENTS.md §3 红线）。

## 2. 修复前复现（prebuilt `target/debug/sico.exe`，dev pre-fix 行为；M92 合并后的 `257a4d2`
对本表各行为一致——M92 仅改 `-` 拒绝，不触及 `+` 拒绝、`I64.literal` 与注解消费）

| 源 | `sico check` | `sico build` | 说明 |
|---|---|---|---|
| `let n1: Number = 0; let n2: Number = 0; let s = n1 + n2` | **exit 0** | **exit 0** | 注解丢弃 → 操作数 `unknown` → `+` 拒绝被 `!is_unknown` 守卫跳过（checker.rs:2644） |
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
| `let x: I64 = I64.literal(1)`（匹配，经 helper 返回 I64；`main` 入口点限制其返回为 Unit/Bool/Int，与注解无关） | exit 0 | exit 0 | ✅（不再 E2031 伪影） |
| `let x: Frobnitz = 0`（未解析类型） | exit 1 `E2001 expected Frobnitz, found Int` | exit 1 同诊断 | ✅ |
| `let x: (Int, Int) = 0`（非标识符注解；注解取**源文精确切片**，空格原样保留） | exit 1 `E2001 expected (Int, Int), found Int` | exit 1 同诊断 | ✅ 不再被接受并丢弃 |
| `let x: Int Int = 0`（尾随杂项） | exit 1 `E2001 expected Int Int, found Int` | exit 1 同诊断 | ✅ 不再被接受并丢弃（round-3 P3-1 前为 `expected IntInt`） |
| `let x: [Int] = 0`（非标识符注解） | exit 1 `E2001 expected [Int], found Int` | exit 1 同诊断 | ✅ 不再被接受并丢弃 |
| `let x: sico.text.Text = "ok"`（限定名注解） | exit 1 `E2001 expected sico.text.Text, found Text` | exit 1 同诊断 | ✅ 不再报 `expected sico, found Text` |
| `let x: Int = 2 - 1`（喂给 `-`，M92） | exit 1 `E2001 expected I64.checked_sub or U64.checked_sub, found the - operator` | exit 1 同诊断 | ✅ 注解修复不绕过 M92 `-` 拒绝 |
| `let x: List[Int] = 0`（泛型注解，初始化式为标量） | exit 1 `E2001 expected List[Int], found Int` | exit 1 同诊断 | ✅ 良构检查不过度拒绝 `Ident[…]` |
| `let x: List[(Int, Int)] = 0`（内层非良构，round-3 P3-2） | exit 1 `E2001 expected List[(Int, Int)], found Int` | exit 1 同诊断 | ✅ 递归良构检查拒绝内层丢弃 |
| `let x: List[Int[Int]] = 0`（嵌套良构） | exit 1 `E2001 expected List[Int[Int]], found Int` | exit 1 同诊断 | ✅ 递归检查不过度拒绝嵌套泛型 |
| `let x: Result[I64, NumericError] = I64.checked_add(I64.literal(1), I64.literal(2))`（真错误类型） | exit 0 | exit 0 | ✅ 误解析伪影（E2031）被纠正后通过，**非**新增语言支持，round-3 P2-1 |
| `let x: Result[I64, Text] = I64.checked_add(...)`（错误类型） | exit 1 `E2001 expected Result[I64, Text], found Result[I64, NumericError]` | exit 1 同诊断 | ✅ 仍拒绝，但拒绝原因已由 E2031 伪影换为正确的 E2001 注解/初始化式不匹配，round-3 P2-1 |

关键事实（同 M88 §3）：`lower_core`（build 通道入口，`crates/sico-ir/src/lower.rs:209`）先跑
语义检查（`analyze_with_interfaces`），失败即返回 `CoreLowerError::Semantic(…)`
（`lower.rs:293-296`），不到达 IR 校验或 codegen。
因此修复后，注解与初始化式不匹配的 `let` 在 check 与 build 两通道以**同一 typed 诊断**一致拒绝；
`let x: T = v`（匹配）两通道一致接受。**注解诱导的分歧已消除**：任何「带注解的 let 通过 check 却
失败 build」均源自注解被丢弃（初始化式类型驱动绑定），修复后注解要么与初始化式一致（两通道通过），
要么被类型化拒绝（两通道拒绝），不存在注解引入的新分歧。仍存在且与本片无关的后端限制（如标量
profile 的 `unsupported non-scalar local`、`unsupported operation`、`unsupported unknown record
field`）对带注解与无注解 `let` 一视同仁，见 §7。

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
| `crates/sico-semantics/src/checker.rs` | 修改 | `Let` 分支：RHS = `=` 后的切片（`try`/`propagates` 逻辑作用于该切片；`infer_expression` 第 5 参数 `in_fixed_width_literal_argument` 取 `false`，M92 review P1-1）；注解取 `tokens[3..=eq_pos)`，**先做递归 v0 类型表达式良构性检查**（单个标识符，或 `Ident[ … ]` 且其匹配右括号为末 token、且每个泛型实参自身良构——round-3 P3-2），良构则 `parse_type` + `require_type` 校验（不匹配 → E2001/E2002，span = 初始化式），非良构则以**注解源文精确切片**（`source_text[start..end]`，round-3 P3-1，token range 取自首末注解 token）为 `expected` 发 E2001 拒绝；绑定仍取 `value.ty`（初始化式类型，与 lowerer 一致）。`analyze_function` 新增 `source_text: &str` 形参（唯一调用点 `resolver.rs::analyze_with_interfaces` 传 `source.text()`） |
| `crates/sico-ir/tests/let_annotation_parity.rs` | 新增 | 14 个 check/build 对齐测试（check 走 `analyze`、build 走 `lower_core`，两通道均断言 E2001 的 `key` 与真实 span）：不匹配、消费不再触达 IR 校验器、匹配、未解析类型、`+` 喂养（shape A）、Text 函数返回（shape B）、无注解对照、语料形 fixture、非标识符注解 `(Int,Int)`/`(Int, Int)`/`[Int]`（round-3 P3-1：`(Int, Int)` 验证空格原样保留）、限定名注解 `sico.text.Text`、喂给 `-`（M92，round-3 P3-6 起同时断言 span 起点第 2 行第 16 列）、泛型注解 `List[Int]`、递归内层 `List[(Int, Int)]`/`Result[(Int, Int), Text]`（round-3 P3-2 拒绝）、嵌套 `List[Int[Int]]`（round-3 P3-2 不过度拒绝） |
| `crates/sico-ir/tests/fixtures/let-annotation-mismatch.sico` | 新增 | 语料形拒绝 fixture（被 parity 测试实读、实断言）。**放在本 crate 的 `tests/fixtures`**：`tests/end-to-end` 是 M22 frozen corpus 的根（`selfhost/corpus-v0.json`），其下每个 `.sico` 都必须登记于 frozen manifest 或 runner 的 post-freeze allow-list，本片不修改那两个文件 |
| `tests/language-matrix/application-profile-v0.json` | 修改 | `executable.let-binding-type-annotation-matching`（check/build true，不声称 run——无语料消费者；明确说明本行为可执行行，且承认误解析伪影类程序由 check 失败转为通过，round-3 P2-1 起以 `Result[I64, NumericError]` 为例并说明 `Result[I64, Text]` 仍以正确的 E2001 拒绝）+ `refused.let-binding-type-annotation-mismatch`（E2001 拒绝，覆盖非标识符/限定名/递归内层注解形状，注解源文精确切片） |
| `docs/evidence/m23/step-0759-m101-*.md` | 新增 | 本证据 |

未改：`crates/sico-ir/src/**`（lowerer 已以 `=` 后切片绑定，无需改）；`runner/**`、
`diagnostics/**`、`docs/user-guide/**`、`docs/STATUS.md`、`tools/verify.ps1`。

## 6. 验证命令与结果

运行环境：Windows 主机；根 workspace 工具链 `1.100.0-x86_64-pc-windows-msvc`（active）；
`cargo` = `%USERPROFILE%\.cargo\bin\cargo.exe`；`CARGO_TARGET_DIR` 复用主 checkout `target/`。

| # | 命令 | 结果 |
|---|---|---|
| A | `cargo test -p sico-ir --test let_annotation_parity` | **EXIT 0**：14/14（含语料形 fixture 断言、非标识符/限定名/泛型注解、喂给 `-`） |
| B | `cargo test -p sico-semantics -p sico-ir` | **EXIT 0**：semantics lib 12 + semantic_properties 16；ir lib 12 + contract 10 + core_lowering 26 + dump_oracle_ir 1 + flow_lowering 5 + modules_lowering 3 + let_annotation_parity 14 |
| C | `tools/validate-step-0131.ps1` | **OK**（矩阵 fixture、语料路径、registry 探针 1/1） |
| D | `tools/verify.ps1 -Scope docs` | **VERIFY_OK**（validate-step-0124、validate-v1-version-single-source、user-guide switcher 28 文件/14 对、status-truth、git diff --check、validate-release-gate-contract 全绿；日志 `target/verify-logs/verify-docs-20261222-005427.log`） |
| E | `tools/verify.ps1 -Scope core` | **VERIFY_OK**（fmt ✓、clippy ✓、**117/117 测试二进制通过**、validate-module-boundaries ✓；日志 `target/verify-logs/verify-core-20261222-004602.log`）。本轮按 review 结论重跑；MSVC 工具链（默认，`rust-toolchain.toml`）、`CARGO_TARGET_DIR=C:/sico-build/review-m101-r2-core` 复用 warm 缓存 |
| F | `cd runner/sico-runner && cargo test --test bootstrap_bundle frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle` | **EXIT 0**：1/1（**round-1 P1-1 失败项**，round-2 由 fixture 迁出 `tests/end-to-end` 修复；round-3 重跑确认 1/1）。MSVC 工具链、`CARGO_TARGET_DIR=C:/sico-build/m101-runner`（复用 review 构建缓存） |
| G | `tools/verify.ps1 -Scope runner -RunnerPartition fast` | **runner suite 全绿**：74/74 测试二进制（`selfhost_compiler` 除外，见下）。首轮跑出的 3 个失败（`process_corpus`/`process_source`/`sico_runner`）是**本片验证环境的 `CARGO_TARGET_DIR` 覆盖伪影**——fixture bin（`argv_probe`/`process_helper`）被 `cargo build -p sico-process-provider --bins` 建到了 `C:/sico-build/m101-runner/debug`，而 `process_corpus.rs::fixture_bin` 按 `CARGO_MANIFEST_DIR` 解析到 **worktree 的** `target/debug`；将两个 bin 复制到该处后三个二进制重跑全绿（24/24、4/4、67/67）。**非代码回归**（本片未改 `runner/**`）。`-RunnerPartition fast` 输出 `VERIFY_OK scope=runner partition=fast`，**不是**完整 `scope=runner` 声明（未含 ~75 分钟 M22 `selfhost_compiler` 差分） |
| H | CLI 探针（`/c/sico-build/review-m101-r2-root/debug/sico.exe` check+build，§3 表全部行） | §3 表各行的 `sico check`/`sico build` 退出码与诊断均实探确认（`match`/`literal2`/`Result[I64, NumericError]`/`let x: = 0` 为 0/0；A/B/C、`Frobnitz`、`(Int,Int)`、`(Int, Int)`、`Int Int`、`[Int]`、`sico.text.Text`、`2 - 1`、`List[Int]`、`List[(Int, Int)]`、`Result[(Int, Int), Text]`、`List[Int[Int]]`、`Result[I64, Text]` 为 1/1 同诊断（`Result[I64, Text]` 的诊断为 E2001 注解/初始化式不匹配，round-3 P2-1）；`Text` 局部消费为 0/2 `unsupported non-scalar local`——既有后端限制，见 §7） |

## 7. 未运行项 / 范围外 follow-up（如实陈述）

- **二元/一元 `-`**：M92（二进制/一元减的类型化拒绝）**已合并**（rebase 后 dev `257a4d2`），故本片的
  `infer_expression` 注解路径与 `-` 拒绝现在可以共同断言。已新增 parity 测试
  `annotated_let_feeding_minus_is_refused_at_check_and_build_agrees`：`let x: Int = 2 - 1` 的 RHS
  被 M92 的 `E2001`（`expected I64.checked_sub or U64.checked_sub, found the - operator`）拒绝，
  两通道一致；注解为单个标识符（良构）时 `require_type(Int, Unknown)` 判 `types_compatible` 为真，
  不叠加第二次诊断。即**带注解的 let 喂给 `+` 与 `-` 都在 check 被拒绝**，注解修复不会绕过 M92 的
  `-` 拒绝。`-` 拒绝逻辑本身由 M92 负责，本片未修改。
- **空 RHS 的畸形 `let`（既有分歧，随本片记录、未修）**：`let x: Int =` 与 `let x =` 在 dev 与本片
  均为 check rc 0 / build rc 2（`unsupported core expression at bytes 0..0`）。RHS 切片为空，
  `infer_expression` 返回 `unknown`，`require_type(Int, Unknown)` 判兼容，故不拦截；且该分歧对
  无注解 `let x =` 同样存在，**与注解无关**。列为后续项。
- **空注解的畸形 `let`（既有接受边界不一致，随本片记录、未修）**：`let x: = 0` 在本 tip 为
  **check rc 0 / build rc 0**（实探，round-3；未消费与消费两形均 0/0）。原因：checker 的注解探测
  要求 `=` 位于 token index ≥ 4（`crates/sico-semantics/src/checker.rs:262-273`，`let x: = 0`
  的 `=` 恰在 index 3），故注解取 `None`、按无注解 `let` 处理、RHS = `0`；而 HIR 一侧 `eq_pos > 2`
  即取 `Some(tokens[3..eq_pos])`（`crates/sico-hir/src/ast.rs:619-629`），该处为 `Some([])`
  （空向量）。即 checker 与 HIR 对「空注解」的接受边界不一致，但二者本例都**接受**、且绑定都取
  初始化式类型，故不产生 check/build 分歧；本片不改 HIR、不改 parse 通道，列为后续项。
- **标量 profile 的 `unsupported non-scalar local`**：`function main() returns Unit: let a = "ok"` 在
  标量 profile 下 `sico build` 报 `unsupported non-scalar local`（check 通过）。经无注解对照
  （`let a = "ok"` 同诊断）确认是**既有后端限制**、与注解无关，非本片引入；本片未改 codegen。同类
  还有 `let x: I64 = try I64.checked_add(...)`（`unsupported operation`）与
  `let x: I64 = ...?`（`unsupported unknown record field in local layout`），均对带/无注解一致。
- **注解 + let-bound 块形（`let x: T = if …`）**：仍为 parse 拒绝（RFC-0049 §3），本片未触碰。
- **误解析伪影的承认**：§2 表中 `let x: I64 = I64.literal(1)` 在 dev 上 exit 1（`E2031`），本片后
  check 0 / build 0；`let x: Bool = I64.equal(...)`、`let x: Result[I64, NumericError] =
  I64.checked_add(...)` 与 `try` 形同类（均实探 0/0）。这是**注解 token 被误并入调用名/操作数导致的
  伪解析**被纠正，不是新增语言支持——对应语言矩阵已如实说明。注意
  `let x: Result[I64, Text] = I64.checked_add(...)` **不属于此类**：它本片后仍是 **check 1 / build 1**，
  但拒绝原因已由 `E2031` 伪影换为**正确的 E2001 注解/初始化式不匹配**
  （`expected Result[I64, Text], found Result[I64, NumericError]`），**不是**「误解析纠正后通过」
  （round-3 P2-1）。
- **`tools/verify.ps1 -Scope match / ui`**：未运行。本片未动 M22 匹配账本、M24 UI。
  `-Scope runner -RunnerPartition fast` 本轮按 review 结论运行（§6 行 G），runner suite 74/74 全绿；
  **未含** `selfhost_compiler` 差分（`-RunnerPartition selfhost`，~75 分钟，M22 专用、与本片注解改动无关）。
- **诊断码**：复用 `E2001 TYPE_MISMATCH` 与 `E2002 IMPLICIT_NUMERIC_CONVERSION`（均已登记、
  参数集一致），未新增码（见 §1.1）；未触碰 `diagnostics/catalog.json`。
