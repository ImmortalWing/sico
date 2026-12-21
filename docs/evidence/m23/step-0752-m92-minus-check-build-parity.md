# STEP-0752 — 证据：M92 二元/一元减号的 check/build/run 判决对齐

日期：2026-12-21。任务：M92（worktree `wt-92`，分支 `feat/minusoperator-binary-and-unary-minus-che`，
base `dev`）。本片修复 M88（STEP-0749）在 `docs/evidence/m23/step-0749-m88-text-concat-and-replace-parity.md`
§3.1 登记的**同类分歧**：二元 `-` 与一元 `-` 通过 `sico check`（exit 0）却失败 `sico build`（exit 2，
`unsupported core expression`）。检查器未建模二元/一元 `-`，一律返回 `unknown` 放行；lowerer 再以
`unsupported core expression` 拒绝。两处都违反 AGENTS.md §3 的「分别验证 check/build/run、优先类型化拒绝、
禁止隐藏回退或语义漂移」与「没有构造可通过 check 却失败 build」。

**独立审查（`review-feat-minusoperator-binary-and-unary-minus-che-review-m92-r1-r1.md`，round 1，
`p1-2items` / fix-then-merge）在本片上发现两类残留分歧（§2.1），已一并闭合：`-N` 常量规范化与越界拒绝
（P1-1）、二元减号拒绝无条件化（P1-2）；证据 P2-1/P2-2/P2-3/P2-4 已按审查修正或登记。核心判决
（`-` 在 check 拒绝、`-N` 保持可执行）经审查确认，未反转。

范围：`crates/sico-semantics/**`、`crates/sico-ir/**`、`crates/sico-codegen-wasm/**`、
`tests/end-to-end/**`、`tests/language-matrix/**`、`docs/evidence/m23/**`（本证据）。

---

## 1. 判决：每个构造选最小诚实结果 —— 除 `-N` 字面量外均在 `check` 阶段类型化拒绝

| 构造 | 旧行为（pre-fix 二进制） | 新行为 | 诊断 |
|---|---|---|---|
| `"a" - "b"`（Text − Text） | check exit 0 → build exit 2（`unsupported core expression at bytes 39..48`） | **check 类型化拒绝** | `E2001 TYPE_MISMATCH`「`expected I64.checked_sub or U64.checked_sub, found the - operator`」，span 存在 |
| `5 - 3`（Int − Int） | check exit 0 → build exit 2（`… bytes 38..43`） | **check 类型化拒绝** | 同上 |
| `true - false`（Bool − Bool） | check exit 0 → build exit 2（`… bytes 39..51`） | **check 类型化拒绝** | 同上 |
| `5 - "a"`（混合操作数） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 同上 |
| `Point(x:1,y:2) - Point(x:3,y:4)`（record） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 同上 |
| `I64.literal(5) - I64.literal(3)`（同宽 I64） | check exit 0 → build exit 2（`unsupported call target I64.literal(5)-I64.literal at bytes 38..69`） | **check 类型化拒绝** | `E2001`「`expected I64.checked_sub, found unchecked -`」（RFC-0003，与 M88 `+` 的 `checked_add` 判决同构） |
| `U64.literal(5) - U64.literal(3)`（同宽 U64） | check exit 0 → build exit 2（`unsupported call target U64.literal(5)-U64.literal at bytes 38..69`） | **check 类型化拒绝** | `E2001`「`expected U64.checked_sub, found unchecked -`」 |
| `-"a"`（一元 − Text） | check exit 0 → build exit 2（`… bytes 39..43`） | **check 类型化拒绝** | 同二元减号（`… found the - operator`） |
| `-a`（一元 − Int 变量） | check exit 0 → build exit 2（`… bytes 50..52`） | **check 类型化拒绝** | 同上 |
| `-true`（一元 − Bool） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 同上 |
| `-I64.literal(3)`（一元 − 固定宽字面量调用） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 同上 |
| `a - b - c`（链式二元 −） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | **2 条** `E2001`（每个顶层 `-` 各一条，见 §3.1） |
| `a - undefinedName`、`undefinedName - 3`（含 `unknown` 操作数） | check exit 0 → build exit 2（`unsupported core expression`） | **check 类型化拒绝** | 同二元减号（审查 P1-2：拒绝不再以「两操作数类型已知」为前提） |
| `-5`（一元 − Int 字面量） | check exit 0 → build exit 2（`… bytes 38..40`） | **保持可执行（build 通道修复）** | — |
| `-0`、`-00`、`-01`、`-007`、`-0005`（带前导零的负字面量） | check exit 0 → build exit 2（IR verifier `InvalidConstant`，编译器输出路径） | **保持可执行（build 通道修复 + 规范化）** | — |
| `-9223372036854775808`（`i64::MIN`） | check exit 0 → build exit 2（同类） | **保持可执行（build 通道修复）** | — |
| `-9223372036854775809`（幅值超出 i64） | check exit 0 → build exit 2（`Int is outside the proven i64 probe`） | **check 类型化拒绝** | `E2001 TYPE_MISMATCH`「`integer literal -9223372036854775809 is outside the i64 range`」，span 存在（审查 P1-1） |
| `I64.literal(-9223372036854775809)`（固定宽字面量参数的越界负值） | check exit 1 → build exit 1（既有冻结诊断） | 不变（仍由 `infer_fixed_width_call` 拒绝） | `E2001`「`expected I64 literal in range, found -9223372036854775809`」（冻结属性测试保留，审查 P1-1 要求不减损） |
| `-5 + 3` | check exit 0 → build exit 2（`… bytes 38..40`） | **保持可执行（build 通道修复）** | — |
| `I64.checked_sub(I64.literal(5), I64.literal(-8))`（对照） | check exit 0 → build exit 0 | 不变（仍支持） | — |

本片范围内的最终不变式：**没有一个减号构造能通过 `sico check` 却失败 `sico build`**。上表 10 个
形态在 check 类型化拒绝（check 与 build 同诊断），4 类形态保持可执行（check/build 均 exit 0），
另有 `*`/`/` 仍为词法器拒绝（check/build 均 exit 2，本片未触碰）。

### 1.1 为什么拒绝而非实现

- **`-` 没有 IR 操作**：`sico-ir` 的 `Operation` 只有 `AddInt`（`+` 的 Int 形式）与固定宽
  `CheckedSub`（`I64/U64.checked_sub` intrinsic）；二元 `-` 的 lowerer 路径不存在
  （`crates/sico-ir/src/lower/expr.rs` 只处理 `top_level_position(tokens, TokenKind::Plus)`），
  所以下一层一律落入 `unsupported core expression`。
- **没有任何文档、矩阵行或 RFC 声称 `-` 是二元/一元运算符**：`docs/user-guide/LANGUAGE-BASICS.md`
  的最小可运行示例只有 `40 + 2`（`+`）；`tests/language-matrix/application-profile-v0.json` 没有
  减号行，其 `fixed-width-arithmetic` 行明确以**方法**形式承载减法（`I64/U64 checked_add/checked_sub/…`）；
  `docs/plans`、`docs/rfc`、`docs/adr` 全库检索无「arithmetic operator / subtraction / minus operator」
  表述。
- **冻结语料只用 `-` 作负字面量参数；examples 有两处二元 `-` 但均不可构建**：全库 `.sico` 检索，
  `-` 在冻结语料中只作为 `I64.literal(-N)`/`U64.literal(-N)` 的**参数形式**
  （`checked-mul-div.sico`、`list-i64-sort.sico`、`m27-*.sico` 等）；没有作用于表达式的一元 `-`。
  另外 `examples/account-transfer/candidate-a.sico:63`（`balance = from.balance - amount`）与
  `examples/calculator/candidate-a.sico:43`（`Operator.Subtract => return ok(left - right)`）使用二元 `-`，
  但两者在 `dev` 上已因**其他**原因不可构建（前者 `E1013` top-level 声明、后者
  `UnexpectedCharacter('*')`；均已实测 check/build 拒绝），因此**不存在可执行的二元 `-` 消费者**。
  （审查 P2-1 纠正：原句「全库无二元 `-`」不准确；判决不变。）
- 因此**没有证据支持实现**：新增 `SubInt`/`NegInt` 会是「没有语料、没有文档、没有 RFC 消费者」的
  新可执行面，与「保持支持矩阵真实」冲突。与 M88 对不支持形态的处理一致：**把拒绝从 build 通道移到
  check 通道**，而不是静默降级或原生逃生门。
- **`-N` 是唯一保留的减号形态**：`-5` 是 Int 常量取负（`checker.rs` 的 `[minus, integer]` 分支折叠为
  负 `Int`，与冻结语料的 `literal(-N)` 同源）。它此前**也**通过 check 却失败 build，属同一分歧类。
  本片在 lowerer 侧补一条最小规则（`-N` → `ConstInt(规范化)`，与既有固定宽字面量取负路径同构），使
  build 通道落地；不需要新 IR 操作（`ConstInt` 已按 `i64` 解析，见
  `crates/sico-codegen-wasm/src/script_emit.rs` 的 `ConstInt` 分支）。
  **审查 P1-1 收紧**：规范化从解析值出发（`parse::<i128>()` + `checked_neg` + `to_string`），使 `-0`
  → `"0"`、`-007` → `"-7"`（`canonical_integer` 拒绝前导零）；幅值超出 i64 在 check 阶段以 `E2001`
  拒绝（否则 lowerer 会产出 IR verifier 的 `InvalidConstant` / `outside the proven i64 probe`
  编译器缺陷路径）。故 `-N` 形态**不是笼统「全部闭合」**，而是「可执行形态（幅值在 i64 内的规范化
  字面量）与拒绝形态（超出 i64）分别对齐」——见 §1 表。
  注意：`-N` 不能改为在 check 一律拒绝 —— 检查器对**所有**调用参数统一走 `infer_expression`
  （`checker.rs` 的 `infer_call` 分支），若在表达式层拒绝 `-N`，冻结语料的 `I64.literal(-8)` 会连带
  失败。

## 2. 修复前复现（pre-fix 二进制，`wt-92/target/debug/sico.exe` 在改动前构建）

| 源 | `sico check` | `sico build` |
|---|---|---|
| `function main() returns Text: return "a" - "b"` | exit 0 | exit 2：`unsupported core expression at bytes 39..48` |
| `function main() returns Int: return 5 - 3` | exit 0 | exit 2：`unsupported core expression at bytes 38..43` |
| `function main() returns Bool: return true - false` | exit 0 | exit 2：`unsupported core expression at bytes 39..51` |
| `function main() returns Text: return -"a"` | exit 0 | exit 2：`unsupported core expression at bytes 39..43` |
| `function main() returns Int: return -5` | exit 0 | exit 2：`unsupported core expression at bytes 38..40` |
| `function main() returns Int: let a = 5 / return -a` | exit 0 | exit 2：`unsupported core expression at bytes 50..52` |
| `function main() returns Int: return -5 + 3` | exit 0 | exit 2：`unsupported core expression at bytes 38..40` |
| `function main() returns I64: return I64.literal(5) - I64.literal(3)` | exit 0 | exit 2：`unsupported call target I64.literal(5)-I64.literal at bytes 38..69` |
| `function main() returns U64: return U64.literal(5) - U64.literal(3)` | exit 0 | exit 2：`unsupported call target U64.literal(5)-U64.literal at bytes 38..69` |
| `function main() returns Int: return 40 + 2`（M88 对照） | exit 0 | exit 0 |

即 M88 §3.1 的四个探针全部复现，且操作数矩阵内**所有**二元/一元减号形态（除 `-N` 字面量）都是
「check 通过、build 失败」。

### 2.1 审查第一轮（P1-1/P1-2）在已修复二进制（`91b92c4`）上复现的两类残留分歧

第一轮实现关闭了上表，但审查用重建的二进制又发现两类**同类分歧**，本片第二轮一并闭合：

| 源 | `sico check` | `sico build` | 分歧性质 |
|---|---|---|---|
| `return -0`、`-00`、`-01`、`-007`、`-0005` | exit 0 | exit 2：`IR verifier rejected compiler output with 1 error(s): … InvalidConstant` | lowerer 用**原始数字文本**拼 `ConstInt`，`canonical_integer` 拒绝前导零（除字面 `"0"`） |
| `return -9223372036854775809` | exit 0 | exit 2：`Int is outside the proven i64 probe` | 幅值超 i64 时检查器不拒绝、lowerer 产出越界常量 |
| `let a = 1 / return a - undefinedName`、`return undefinedName - 3` | exit 0 | exit 2：`unsupported core expression` | 二元减号拒绝被 `!is_unknown()` 守卫挡住（未解析标识符推断为 `unknown`） |

第二类更糟：`-N` 从 clean 的 `unsupported core expression` 被引入 **IR verifier 的编译器缺陷路径**，
比它本要闭合的分歧更严重。第二轮把这两类都移到 check 通道（§3）。

## 3. 修复后行为（同一批源，同一 `wt-92` 二进制重建后）

关键事实：`lower_core` 先跑语义检查，失败即返回 `CoreLowerError::Semantic(...)`
（`crates/sico-ir/src/lower.rs`），不到达 IR 校验或 codegen。因此修复后，**本片范围内的减号构造**
在 check 与 build 两通道**以同一 `E2001` 诊断一致拒绝**，不再出现「check 通过、build 失败」。

| 源 | `sico check` | `sico build` | 一致 |
|---|---|---|---|
| `"a" - "b"`（Text） | exit 1：`E2001 …:2:10 expected I64.checked_sub or U64.checked_sub, found the - operator` | exit 1：同一诊断 | ✅ 同诊断 |
| `5 - 3`（Int） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `true - false`（Bool） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `5 - "a"`（混合） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `Point(x:1,y:2) - Point(x:3,y:4)`（record） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `I64.literal(5) - I64.literal(3)` | exit 1：`E2001 …:2:10 expected I64.checked_sub, found unchecked -` | exit 1：同上 | ✅ 同诊断 |
| `U64.literal(5) - U64.literal(3)` | exit 1：`E2001 …:2:10 expected U64.checked_sub, found unchecked -` | exit 1：同上 | ✅ 同诊断 |
| `-"a"`（一元 Text） | exit 1：`E2001 …:2:10 …found the - operator` | exit 1：同上 | ✅ 同诊断 |
| `-a`（一元 Int 变量） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `-true`（一元 Bool） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `-I64.literal(3)` | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `a - b - c`（链式） | exit 1：`E2001 …:5:10 …found the - operator` **与** `…:5:14`（每个顶层 `-` 各一条，共 2 条） | exit 1：同上 | ✅ 同诊断 |
| `a - undefinedName`、`undefinedName - 3`（unknown 操作数） | exit 1：`E2001 …found the - operator`（span 存在） | exit 1：同上 | ✅ 同诊断 |
| `-5`（一元 Int 字面量） | **exit 0** | **exit 0**（产出 `.wasm`） | ✅ |
| `-0`、`-00`、`-01`、`-007`、`-0005` | **exit 0** | **exit 0**（产出 `.wasm`） | ✅ |
| `-9223372036854775808`（`i64::MIN`） | **exit 0** | **exit 0**（产出 `.wasm`） | ✅ |
| `-9223372036854775809`（超 i64） | exit 1：`E2001 …:2:10 integer literal -9223372036854775809 is outside the i64 range` | exit 1：同一诊断 | ✅ 同诊断 |
| `I64.literal(-9223372036854775809)`（固定宽字面量参数） | exit 1：`E2001 …:2:22 expected I64 literal in range, found -9223372036854775809` | exit 1：同一诊断 | ✅ 冻结诊断保持 |
| `-5 + 3` | **exit 0** | **exit 0**（产出 `.wasm`） | ✅ |
| `I64.checked_sub(I64.literal(5), I64.literal(-8))`（对照） | exit 0 | exit 0 | ✅ |

### 3.1 链式减号的诊断取舍（审查 P1-2 后更新）

`a - b - c` 报 **2 条 `E2001`**，span 分别在 `…:5:10` 与 `…:5:14`（外层 `a - (b - c)` 与内层 `b - c`
各一条）。第一轮实现沿用 M88 `+` 的「未知操作数不重复产出诊断」形状（内层拒绝 → 外层 `unknown` →
外层不再补发），只报 1 条；审查 P1-2 判定该守卫正是 `a - undefinedName` 分歧的根源，要求二元减号
拒绝**无条件**。作为代价，链式现在每个顶层 `-` 各报一条 —— 这不削弱不变式（构造仍通过不了 check），
且更准确（每个减号都被点名）。若需要「链式只报最内层一条」，是诊断密度的独立取舍，不在本片范围。

## 4. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `crates/sico-semantics/src/checker.rs` | 修改 | `infer_expression` 新增二元 `-` 分支（`top_level_kind(Minus)` 且 index > 0，**无条件拒绝**，同宽 I64/U64 走 `expected <T>.checked_sub, found unchecked -`，其余走 `expected I64.checked_sub or U64.checked_sub, found the - operator`）与一元 `-` 分支（非 `[minus, integer]` 形态）；`[minus, integer]` 分支新增「幅值超出 i64 时以 `E2001` 拒绝」（审查 P1-1）。新增参数 `in_fixed_width_literal_argument`：为真时（`I64.literal`/`U64.literal` 的直接参数）`-N` 越界**让位**给 `infer_fixed_width_call` 的固定宽字面量范围诊断，保证冻结属性测试的诊断文案不减损 |
| `crates/sico-ir/src/lower/expr.rs` | 修改 | `expression` 新增 `-N` 规则：二元组 `[Minus, Integer]` → `Operation::ConstInt(规范化)`，与既有固定宽字面量取负路径同构；规范化从 `parse::<i128>()` + `checked_neg` + `to_string` 出发（`-0` → `"0"`、`-007` → `"-7"`，`canonical_integer` 需要），闭合 `-N` 的 build 分歧 |
| `crates/sico-codegen-wasm/tests/check_build_parity.rs` | 修改 | M92 侧 **9 个测试函数**（5 个原有：二元减号拒绝、同宽 checked_sub 拒绝、一元减号拒绝、`-N` 常量仍可 check+build（扩展至 `-0`/`-00`/`-01`/`-007`/`-0005`/`i64::MIN`）、`literal(-8)` 参数形态仍可 check+build；4 个新增：超 i64 幅值拒绝、**固定宽字面量参数越界保持自身诊断**、unknown 操作数拒绝、链式每个顶层 `-` 各报一条），共用 `assert_minus_refusal` 断言 helper；文件头 doc comment 同步 M92（含审查 P1-1/P1-2） |
| `tests/language-matrix/application-profile-v0.json` | 修改 | `refused` 新增 `unchecked-minus-operator`（`check:false/build:false/run:false`，`refusal` 记录 `E2001` 与两种消息，`step` 为 STEP-0752，`notes` 记录 `-N` 常量形态仍可执行与 `*`/`/` 属词法器类） |
| `docs/evidence/m23/step-0752-m92-minus-check-build-parity.md` | 新增 | 本证据（含审查 P1-1/P1-2/P2-1/P2-2/P2-3 的修正） |

未改：`crates/sico-semantics` 的 `[minus, integer]` 分支（`-N` 折叠语义不变）；`I64/U64.literal`
的固定宽字面量取负路径（`lower/expr.rs` 的 `call` 分支）；`sico-ir` 的 `Operation` 枚举
（**不新增** `SubInt`/`NegInt`，见 §1.1）；`diagnostics/catalog.json`（复用既有 `E2001`）；
`runner/**`；`tests/end-to-end/**` 的既有夹具（本片未新增 e2e 夹具，见 §7）；PowerShell 守卫与
`tools/verify.ps1` 未动。

## 5. 验证命令与结果

运行环境：Windows 主机；根 workspace 工具链 **MSVC `1.100.0-x86_64-pc-windows-msvc`**
（`rust-toolchain.toml` 只 pin `channel = "1.100.0"`，不指定 host，故解析到默认 host 工具链；
`rustup show` 报 `1.100.0-x86_64-pc-windows-msvc`，`tools/verify.ps1` 未传 `-Toolchain`）。
（审查 P2-2 纠正：本段原误记为 GNU `1.100.0-x86_64-pc-windows-gnu`。）
`cargo` = `%USERPROFILE%\.cargo\bin\cargo.exe`。

| # | 命令 | 结果 |
|---|---|---|
| A | `cargo test -p sico-codegen-wasm --test check_build_parity` | **EXIT 0**：**16/16 通过**（M88 的 7 个 + M92 的 9 个：二元减号拒绝、同宽 checked_sub 拒绝、一元减号拒绝、`-N` 常量仍可 check+build（含 `-0`/`-00`/`-01`/`-007`/`-0005`/`i64::MIN`）、`literal(-8)` 参数形态、超 i64 幅值拒绝、**固定宽字面量参数越界保持自身诊断**、unknown 操作数拒绝、链式每减号各报一条） |
| B | `cargo test -p sico-codegen-wasm -p sico-semantics -p sico-ir` | 见 §5.1（实跑记录） |
| C | `tools/validate-step-0131.ps1` | **OK**（矩阵新增行通过 schema/step/rfc 与既有断言） |
| D | `tools/verify.ps1 -Scope core` | 见 §5.1（实跑记录） |

探针数据均由 `wt-92/target/debug/sico.exe`（本片改动后重建，`cargo build -p sico-cli`）逐条驱动，
退出码与诊断文案见 §2/§2.1/§3。

### 5.1 实跑记录

- **B**：`cargo test -p sico-codegen-wasm -p sico-semantics -p sico-ir` → **EXIT 0**
  （codegen-wasm 全量含 Wasm 快照确定性、semantics lib + 集成、ir lowering/快照；含冻结属性测试
  `fixed_width_implicit_and_unchecked_operations_are_rejected`，确认 `I64.literal(-9223372036854775809)`
  的固定宽字面量范围诊断未被减损）。
- **D**：`tools/verify.ps1 -Scope core` → **VERIFY_OK**（exit 0）。
  `cargo fmt --all -- --check` ✓、`cargo clippy --workspace --all-targets --all-features -- -D warnings` ✓、
  `cargo test`（workspace，per-binary bounded）**115 通过 / 0 失败 / 0 超时，of 115 二进制**（450.8s）、
  `tools/validate-module-boundaries.ps1` → `MODULE_BOUNDARIES_OK`（31 packages，4 exceptions）。
  `target/verify-logs/verify-core-20261221-204804.log`（第二轮；第一轮为
  `verify-core-20261221-194114.log`，见下方环境性失败记录）。

  **审查后第二轮实现过程中，两次运行被本片自身的非语义问题挡下，均已修复后通过：**
  1. **`cargo fmt --check`**：新增的 `infer_expression(..., false)` 调用点首版为单行，超出 rustfmt
     宽度 → 跑 `cargo fmt` 规范化后通过。
  2. **clippy `cast_lossless`**：`i64::MIN as i128` 被 `-D warnings` 拒绝 → 改为 `i128::from(i64::MIN)`。

  **第一轮 VERIFY_OK（`verify-core-20261221-194114.log`，287.5s）前，曾经历两次环境性失败，
  均与源码无关，如实记录：**
  1. **pre-flight 无网络**：`ensure-wasmtime.ps1` 尝试下载 wasmtime 失败（主机无外网）。解决：从主检出
     `target/tooling/` 复制 `wasmtime-v46.0.1-x86_64-mingw/` 到本 worktree 的 `target/tooling/`（gitignored，
     不提交）。
  2. **首次 `cargo test` 构建 exit=101（磁盘满）**：D: 盘在链接 sico-cli/sico-ecosystem/
     sico-ui-renderer-d2d/sico-third-party-pilot 测试二进制时剩余 9.8 MB，多个与减号**无关**的 crate
     「could not compile」（纯磁盘满，非源码错误）。解决：删除**已合并任务** M88 的 worktree 构建缓存
     （`wt-88/target/`，gitignored，释放约 13 GB；未触碰其源码、证据或已提交状态），随后重跑
     **VERIFY_OK**。D: 全程在 86% 使用率下完成。
  3. **clippy `doc-markdown`**（本片测试文件内）：`-D warnings` 对
     `check_build_parity.rs` 的 `E2001 TYPE_MISMATCH`（未加反引号）报错，已改为反引号形式并复跑通过。
  4. **runner 二进制 stand-in**：`runner/sico-runner/` 为独立 workspace，其 `target/debug/sico-runner.exe`
     由主检出复制（gitignored），以满足 `crates/sico-cli` 的 6 个 runner 测试二进制；验证期间未重建
     runner（本片不改 `runner/**`）。

  这些均为环境适配（gitignored 产物），不进入提交；源码/证据未因此降级。

## 6. 诚实性核对与证据标签

- **`internal-fixture`**：A/B 在 crate 内用真实 `analyze`/`lower_core`/`compile`/
  `compile_script_program` 驱动最小源与既有端口，判决由可复现测试证明。
- **无隐藏回退 / 无语义漂移**：§1 表 19 个探针形态中，**14 个是类型化拒绝**（`E2001`，含审查 P1-1/P1-2
  补上的超 i64 幅值与 unknown 操作数），**5 个保持可执行**（`-N` 常量形态：`-5`、带前导零的负字面量、
  `i64::MIN`、`-5 + 3`，以及 `checked_sub(literal(-8))` 对照）。没有静默降级或原生逃生门；拒绝的构造
  在 check 通道即被拦截，build 通道以同一诊断拒绝（`Semantic`）。`-N` 是 build 通道修复（不是拒绝）；
  需要说明的是，**可执行面只到「幅值在 i64 内的规范化 `-N` 字面量」**——超出 i64 的幅值改为在 check
  拒绝，而非笼统称「所有减号形态已闭合」（见 §1.1 的审查 P1-1 收紧）。
- **诊断与 span 稳定**：全部复用既有 `E2001 TYPE_MISMATCH`（消息模板
  `expected {expected}, found {found}`，已在 `diagnostics/catalog.json` 登记；本片未新增诊断码，
  因本片范围不含 `diagnostics/**`）。span 来自表达式 range，测试断言 `source.span(range)` 存在。
  未注册 `sico-diagnostics::action_hint`（`sico explain E2001` 返回「no action hint registered」，
  与既有 `E2001` 用法一致；hint 表为增量登记）。
- **确定性**：检查器分支无目录序/哈希依赖；同输入同输出（A 断言 `compile` 两次字节一致）。
- **红线核对**：`runner/**`、PowerShell 守卫与 `tools/verify.ps1` 未改。`examples/**` 全程未触碰
  （其 `+` 迁移由 M93 负责，不在本片范围）。`tests/end-to-end/**` 未新增/未修改夹具（见 §7 说明）。

## 7. 未运行项 / 范围外 follow-up（如实陈述）

- **任务 3 要求 check/build/run；本片对 `-N` 的 run 通道按偏差记录**（审查 P2-3）：in-scope 测试
  覆盖 check + build（`analyze`/`lower_core`/`compile`/`compile_script_program`）与 Wasm 校验，
  **未**新执行 host runner（与 M88 §5/§7 一致）。`sico run` 需要 script-v0 的 `record ScriptInput`
  显式声明，裸 `main() returns Int` 不能直接跑；且本片不修改 `tests/end-to-end/**` 或 runner 语料。
  保留形态（`-5` 常量、`literal(-N)` 参数形态）的 **run 语义由既有 e2e/runner 语料背书**（两者
  lower 到同一 `ConstInt("-N")`，如 `checked-mul-div.sico`、`m27-*.sico` 使用 `literal(-N)`），
  故不新增独立 run 测试即为诚实偏差；若 owner 要求 `-5` 的专用 run 测试（ScriptInput 形状），
  是独立 follow-up。
- **`tests/end-to-end/**` 未新增夹具**：本片的拒绝形态以 crate 内最小源 + `assert_minus_refusal`
  固化，`-N`/`literal(-N)` 的可执行面由既有 e2e 语料与矩阵行背书。若后续需要「减号拒绝面」的
  e2e 负例夹具（类似 `record-refusal-*.sico` 的形状），是独立 follow-up。
- **`docs/user-guide/TROUBLESHOOTING.{md,en.md}`**：M88 曾把 `sico.text.replace` 的 build 拒绝措辞
  同步为 check 拒绝。本片未改该文件（不在本片范围，且其未记载减号拒绝面）；若 owner 希望把减号
  拒绝纳入用户指南排错表，是单行 follow-up。
- **`docs/reports/m23-exit-audit-2026-10-21.md`** 等历史审计：按 M88 §7 的历史快照原则保留原措辞，
  不做 post-dated 改写。
- **链式 `a - b - c` 的诊断密度**：见 §3.1，**每个顶层 `-` 各报一条**（审查 P1-2 使二元减号拒绝
  无条件）。若需要「链式只报最内层一条」，是独立取舍。
- **未解析标识符根因（审查 P1-2 的 follow-up）**：裸 `undefinedName` 在 check 静默推断为 `unknown`，
  不产出诊断；`a + undefinedName` 在 `dev` 上同样通过 check 却失败 build（本片已实测，同类但属 M88
  的 `+` 面）。修复应在检查器对未解析标识符产出诊断，是独立任务，不在本片范围（本片只去掉二元
  `-` 的 `is_unknown` 守卫）。
- **`sico eval "5 - 3"`（审查 P2-4）**：`sico-cli` 的 `lower_error`（`Semantic` 分支）以
  「semantic gate failed unexpectedly with 1 diagnostic(s)」兜底，隐藏 `E2001` 文案。`sico-cli`
  不在 M92 声明范围，属独立 follow-up：在那里渲染语义诊断文本。
- **若 owner 决定实现 `-`**（新增 `SubInt`/`NegInt`）：需同时改 `sico-ir`（`Operation` 枚举、
  binary 编解码、类型检查）、lowerer、codegen（`script_emit.rs` 的 `I64Sub` 路径）、检查器与矩阵，
  并补语料消费者；本片按 §1.1 的证据判定取最小诚实路径（拒绝），故不实现。