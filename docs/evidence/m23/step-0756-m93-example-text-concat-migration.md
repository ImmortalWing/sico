# STEP-0756 — 证据：M93 示例样本迁移 — examples/ 中 Text `+`、二元 `-` 与 `sico.text.replace` 站点清单与处置

日期：2026-12-21。任务：M93（worktree `wt-93`，分支 `feat/exampletextconcat-migrate-example-sample`，
base `dev`）。本片把 examples/ 下已被/将被检查器类型化拒绝的构造（M88 的 `Text + Text`、
M92 的二元 `-`、以及 `sico.text.replace`）逐站点清查并处置：能迁移到受支持构造的就迁移
（`sico.text.concat`），没有受支持构造的就保留并**在样本头与本文中显式说明**。M88 评审
（M88 review）发现 calculator 与 http-service 的 candidate-a 使用 `Text + Text`；M92 评审
（review-m92-r1，finding P2-1）补充了 examples/ 下另两处二元 `-` 站点。

范围：`examples/**`、`docs/evidence/m23/**`（本证据）。未触碰 `crates/**`、`tests/**`、
语言矩阵、`docs/STATUS.md` 与任何 gate 状态。

---

## 1. 前提修正：这些样本在 dev 上**从来不是**「因 Text `+` 而无法检查」

M88 评审的原始表述是「这两个样本使用 `Text + Text`，现在 `sico check` 以 E2001 失败」。这在
**完整文件**上并不成立：两个样本在到达语义检查之前就已在**词法/语法阶段**失败，且该失败与
`Text + Text` 无关、先于 M88 存在。M92 评审的 addendum 也独立确认了这一点（「both files are
already unbuildable on dev for other reasons」）。

**全部 11 个示例文件在 dev 上的基线**（`sico` = `C:\sico-target-wt93\debug\sico.exe`，
由 `cargo build --locked -p sico-cli` 构建，工具链 `1.100.0-x86_64-pc-windows-msvc`
（`rust-toolchain.toml` 覆盖），`CARGO_TARGET_DIR=C:\sico-target-wt93`）：

| 文件 | `check` | `build`(script-v0) | 首个诊断 |
|---|---|---|---|
| `examples/account-transfer/candidate-a.sico` | 1 | 1 | `E1013 …:7:1 top level accepts declarations only` |
| `examples/calculator/candidate-a.sico` | 2 | 2 | `unregistered lexical error UnexpectedCharacter('*') at bytes 1379..1380` |
| `examples/component-plugin/candidate-a.sico` | 1 | 1 | `E1013 …:4:1` |
| `examples/concurrent-fetch/candidate-a.sico` | 1 | 1 | `E1013 …:4:1` |
| `examples/desktop/hello-desktop.sico` | **0** | 2 | `check ok`；script-v0 build：`script profile requires an explicit record ScriptInput declaration`；**component-v0 build：0（`built …`）** |
| `examples/hello.sico` | 1 | 1 | `E1013 …:3:1` |
| `examples/http-service/candidate-a.sico` | 2 | 2 | `unregistered lexical error UnexpectedCharacter('{') at bytes 1778..1779` |
| `examples/notes-ui/candidate-a.sico` | 1 | 1 | `E1013 …:6:1` |
| `examples/order-state/candidate-a.sico` | 1 | 1 | `E1013 …:2:1` |
| `examples/todo-store/candidate-a.sico` | 1 | 1 | `E1013 …:5:1` |
| `examples/word-count/candidate-a.sico` | 1 | 1 | `E1013 …:3:1` |

即：**除 hello-desktop 外，所有示例在 dev 上都无法 `sico check`**，原因是候选 A 语法
（`->` 返回类型、`newtype`、`contract`、`transaction`、`with … end`、`var`、`for … in`、
`record … end` 等）与词法（`*`、`/`、`{` 记录字面量）尚未被编译器接受。`examples/SEMANTICS-AUDIT.md`
头部已明示「审计结论不把候选 A 当作可编译规范」。因此 `Text + Text` 站点在这些文件上**从未被
检查器触达**（词法/语法先行失败），不存在「M88 让样本从检查通过变为失败」这一变化。本片据此
如实记录：**迁移不改变、也不可能改变这些样本的 check/build 结果**（§5）。

## 2. 完整站点清单（examples/）

### 2.1 当前即被拒绝（M88 已合入 dev）：非 `Int` 的 `+`

M88（STEP-0749）把非 `Int` 的 `+`（`Text`/`Bool`/record/混合操作数）在 check 阶段类型化拒绝
（`E2001 expected Int, found <T>`）。

| 站点（迁移前行号） | 表达式 | 操作数类型 | 处置 |
|---|---|---|---|
| `examples/calculator/candidate-a.sico:75` | `"invalid number: " + value` | `Text + Text` | **迁移** → `sico.text.concat("invalid number: ", value)` |
| `examples/calculator/candidate-a.sico:78` | `"unknown operator: " + value` | `Text + Text` | **迁移** → `sico.text.concat("unknown operator: ", value)` |
| `examples/http-service/candidate-a.sico:56` | `"Hello, " + name + "!"` | `Text + Text` | **迁移** → `sico.text.concat(sico.text.concat("Hello, ", name), "!")` |

### 2.2 将被拒绝（M92 未合入本分支）：二元 `-`

M92（STEP-0752）把二元 `-` 改为 check 阶段类型化拒绝（E2001）。本分支 base 是 dev，不含 M92，
故本片**未能在本分支上直接观测到该拒绝**；下述诊断结论来自 addendum 的裁决与
STEP-0749 §3.1 的既有记录（`-` 在 M88 二进制上 check 通过、build 以 `unsupported core
expression` 拒绝）。对每个站点先运行编译器确认**没有受支持构造**（`checked_sub` 仅限 I64/U64），
再决定保留并显式说明。

| 站点（迁移前行号） | 表达式 | 操作数类型 | 处置 |
|---|---|---|---|
| `examples/calculator/candidate-a.sico:43` | `ok(left - right)` | `Number - Number` | **保留 + 显式说明**（§4.1） |
| `examples/account-transfer/candidate-a.sico:63` | `balance = from.balance - amount` | `Money - Money`（`Money = newtype Decimal`） | **保留 + 显式说明**（§4.2） |

### 2.3 已核实**不被拒绝**（无需动作）

| 站点 | 表达式 | 类型 | 证据 |
|---|---|---|---|
| `examples/calculator/candidate-a.sico:42` | `left + right` | `Number + Number` | 隔离探针 `sico check` 退出 0（§5.3） |
| `examples/account-transfer/candidate-a.sico:38,39,67` | `balance + balance`、`balance + amount` | `Money + Money` | 隔离探针 `sico check` 退出 0（§5.3） |
| `examples/word-count/candidate-a.sico:28,33,34,35` | `bytes/characters/words/lines += …` | `Int` 计数器 | `Int + Int` 探针 `sico check` 退出 0（§5.3） |
| `examples/notes-ui/candidate-a.sico:108` | `model.revision + 1` | `Int + Int`（`revision: Int` 已声明） | 同上 |
| `examples/todo-store/candidate-a.sico:59,68` | `todo.revision + 1` | `Int + Int` | 同上 |
| `examples/desktop/hello-desktop.sico:2` | `40 + 2` | `Int + Int` | `sico check` 退出 0、component-v0 `build` 退出 0 |

### 2.4 `sico.text.replace`

对 `examples/**` 全量 grep：**零命中**。M88 的 `sico.text.replace` → `E2031` 拒绝在 examples/ 中
没有站点。

## 3. 迁移前后拼写（逐站点）

| 文件 | 迁移前 | 迁移后 |
|---|---|---|
| `examples/calculator/candidate-a.sico:75` | `return "invalid number: " + value` | `return sico.text.concat("invalid number: ", value)` |
| `examples/calculator/candidate-a.sico:78` | `return "unknown operator: " + value` | `return sico.text.concat("unknown operator: ", value)` |
| `examples/http-service/candidate-a.sico:56` | `return ok(Response.json(200, GreetOutput(message: "Hello, " + name + "!")))` | `return ok(Response.json(200, GreetOutput(message: sico.text.concat(sico.text.concat("Hello, ", name), "!"))))` |

`http-service` 的三段拼接（`"Hello, "`、`name`、`"!"`）需要嵌套两次 `sico.text.concat`：
检查器对 `sico.text.concat` 的签名是二元 `(Text, Text) -> Text`
（`crates/sico-semantics/src/checker.rs:3910`），无变参形式；嵌套是最小、零结构改动的拼写替换。
副作用：该行由 81 字符变为 115 字符（超出该文件既有最长行 100 字符），这是二元 arity 的必然
结果；「引入 `let` 绑定分摊」的替代方案被否决，因为它引入了超出「仅改动拼接拼写」的结构变化。
行为与文档化输出契约逐字不变：`"invalid number: ten"`、`"unknown operator: ^"`、
`"Hello, <name>!"`（见 `examples/calculator/SPEC.md`、`examples/http-service/SPEC.md`）。

## 4. 保留的站点：显式说明（样本头 + 本文）

### 4.1 `examples/calculator/candidate-a.sico`（`calculate` 中 `left - right`）

- 操作数是 `Number`：`examples/SEMANTICS-AUDIT.md` AUD-C01 记录 `Number` 是「未决定是 Int、
  Decimal 还是 Float」的抽象占位；`Number` 不是 I64/U64，不存在 `checked_sub` 构造
  （`crates/sico-semantics/src/checker.rs:3566-3567` 确认 `checked_add`/`checked_sub` 仅登记在
  I64/U64 标准库上）。
- 把 `Number` 改为 `Int` 会改变样本记录的设计意图（SPEC §3：`数字的精确语义尚未确定，候选程序
  暂时使用 Number`），违反「保持样本意图不变」。故**保留该减法**，并在样本头部（STEP-0756 注记）
  与本文显式说明：该减法展示的是「被类型化拒绝构造」——检查器自 M92 起对二元减法给出 E2001。
- 文本拼接（`error_message` 内两处）已迁移为 `sico.text.concat`，与减法处置相互独立。

### 4.2 `examples/account-transfer/candidate-a.sico`（`apply_transfer` 中 `from.balance - amount`）

- 操作数是 `Money`（`newtype Money = Decimal`）；`Decimal` 无 `checked_sub` 构造（同上，仅 I64/U64）。
- 把 `Money` 换为 I64/U64 会破坏该样本的领域建模意图（「领域类型避免把任意 Text 或 Decimal
  误当作账户和金额」，见样本注释）。故**保留该减法**，并在样本头部（STEP-0756 注记）与本文
  显式说明。其余 `Money + Money`（:38,:39,:67）经隔离探针核实**不被拒绝**（§2.3），无动作。

## 5. 验证命令与退出码

运行环境：Windows 主机；`sico` = `C:\sico-target-wt93\debug\sico.exe`；工具链
`1.100.0-x86_64-pc-windows-msvc`（`rust-toolchain.toml` 覆盖）；`cargo` =
`%USERPROFILE%\.cargo\bin\cargo.exe`；`CARGO_TARGET_DIR=C:\sico-target-wt93`（C: 空闲约 260 GB，
D: 约 19 GB）。

### 5.1 迁移前（`Text + Text` 仍在文件内）

| # | 命令 | 退出码 | 输出 |
|---|---|---|---|
| 1 | `sico check examples/calculator/candidate-a.sico` | **2** | `unregistered lexical error UnexpectedCharacter('*') at bytes 1379..1380` |
| 2 | `sico build examples/calculator/candidate-a.sico -o <tmp>.wasm` | **2** | 同上 |
| 3 | `sico check examples/http-service/candidate-a.sico` | **2** | `unregistered lexical error UnexpectedCharacter('{') at bytes 1778..1779` |
| 4 | `sico build examples/http-service/candidate-a.sico -o <tmp>.wasm` | **2** | 同上 |

### 5.2 迁移后

| # | 命令 | 退出码 | 输出 |
|---|---|---|---|
| 5 | `sico check examples/calculator/candidate-a.sico` | **2** | `UnexpectedCharacter('*') at bytes 2065..2066` |
| 6 | `sico build examples/calculator/candidate-a.sico -o <tmp>.wasm` | **2** | 同上 |
| 7 | `sico check examples/http-service/candidate-a.sico` | **2** | `UnexpectedCharacter('{') at bytes 1812..1813` |
| 8 | `sico build examples/http-service/candidate-a.sico -o <tmp>.wasm` | **2** | 同上 |
| 9 | `sico check examples/account-transfer/candidate-a.sico` | **1** | `E1013 …:14:1 top level accepts declarations only` |
| 10 | `sico build examples/account-transfer/candidate-a.sico -o <tmp>.wasm` | **1** | 同上 |

> 行/字节号的变化（1379→2065、1778→1812、:7→:14）全部由本片新增的头部注记或加长的拼接行
> 造成，**失败构造本身不变**（calculator 仍止步于 `*`、http-service 仍止步于 `{`、
> account-transfer 仍止步于 E1013）。**本片没有、也不可能使任何样本变成可检查或可构建。**

### 5.3 隔离探针（有效 script-v0 语法，工作树内 `.tmp-m93-*.sico`，验证后已删除）

迁移拼写本身是否被编译器支持，用与样本**语义相同**的最小程序验证（不依赖样本的 `->`/`*`/`{`
等未支持拼写）：

| # | 探针内容要点 | 命令 | 退出码 |
|---|---|---|---|
| 11 | 恰好两条迁移拼写：`sico.text.concat("invalid number: ", value)`、`sico.text.concat("unknown operator: ", value)`、嵌套三段 `sico.text.concat(sico.text.concat("Hello, ", name), "!")` | `sico check .tmp-m93-probe.sico` | **0**（`check ok … (syntax + semantics)`） |
| 12 | 同上 | `sico build .tmp-m93-probe.sico --profile script-v0 -o <tmp>.wasm` | **0**（`built …`） |
| 13 | 对照：把 11 的 `+` 拼写恢复 | `sico check .tmp-m93-probe-plus.sico` | **1**：`E2001 …:26:25 expected Int, found Text`；`E2001 …:28:30 expected Int, found Text` |
| 14 | `Number + Number`、`Number - Number`、`Decimal + Decimal`、`Decimal - Decimal` | `sico check .tmp-m93-arith.sico` | **0**（本分支未合入 M92，二元 `-` 尚未 check 拒绝；`Number`/`Decimal` 算术不被 M88 拒绝） |
| 15 | `Int + Int`、Int 计数器 `bytes + 4`、`rev + 1` | `sico check .tmp-m93-int.sico` | **0** |
| 16 | `I64.checked_add`/`I64.checked_sub`、`Int - Int` | `sico check .tmp-m93-types.sico` / `.tmp-m93-minus.sico` | **0**（checked_add/checked_sub 受支持；`Int - Int` 因 M92 未合入暂未拒绝） |
| 17 | 最小 E2001 对照 | `sico check`（`let m = "invalid number: " + v`） | **1**：`E2001 <file>:6:11 expected Int, found Text` |

> 结论：**迁移目标拼写（`sico.text.concat`，含嵌套三段）是真实受支持构造**（11/12 双通道退出 0），
> 而旧拼写（`Text + Text`）在同语义程序上以 `E2001 expected Int, found Text` 类型化拒绝（13/17）。
> 这与 STEP-0749 §3 的记录一致。

## 6. 引用或依赖这些样本的文档行

| 位置 | 内容 | 处置 |
|---|---|---|
| `examples/calculator/SPEC.md:54,62,140,141` | 输出契约 `stderr: "invalid number: ten"`、`"unknown operator: ^"` | **不改**：迁移后输出逐字不变，契约仍准确 |
| `examples/http-service/SPEC.md:12` | `POST /greet → 200 { "message": "Hello, <name>!" }` | **不改**：同上 |
| `examples/README.md:55-97`、`examples/PLAN.md:11` | 仅链接引用 `candidate-a.sico`，未引用 `+` 拼写 | **不改** |
| `examples/SEMANTICS-AUDIT.md:172`（AUD-C04） | 「Text 使用 `+` 拼接是否允许、是否只接受同类型尚未定义」 | **不改**：该文档是点状审计快照，头部明示「不把候选 A 当作可编译规范」；AUD-C04 记录的是审计时点的语言缺口问题，非样本当前拼写。按 STEP-0749 §7 对 `semantics-draft-bucketing-v0.md` 的同一历史快照原则保留原措辞 |
| examples/ 下引用 `sico.text.replace` 的行 | — | **零命中** |

## 7. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `examples/calculator/candidate-a.sico` | 修改 | 2 处 `Text + Text` → `sico.text.concat`；头部新增 STEP-0756 注记（保留 `Number - Number` 的显式说明） |
| `examples/http-service/candidate-a.sico` | 修改 | 1 处三段 `Text + Text` → 嵌套 `sico.text.concat` |
| `examples/account-transfer/candidate-a.sico` | 修改 | 头部新增 STEP-0756 注记（保留 `Money - Money` 的显式说明）；无其他改动 |
| `docs/evidence/m23/step-0756-m93-example-text-concat-migration.md` | 新增 | 本证据 |

未改：`crates/**`、`tests/**`、语言矩阵、`docs/STATUS.md`、任何 gate 状态、`examples/*/SPEC.md`、
`examples/README.md`、`examples/PLAN.md`、`examples/SEMANTICS-AUDIT.md`。

## 8. 诚实性核对与证据标签

- **internal-fixture**：全部结论由真实 `sico check`/`sico build`（§5）在最小/隔离探针与样本上
  复现；未凭设计文档推断编译器支持。
- **无隐藏回退 / 无语义漂移**：迁移是纯拼写替换（`+` → `sico.text.concat`），输出契约逐字不变
  （§6）。保留的 `-` 站点以类型化拒绝（E2001）为展示对象，未静默降级。
- **没有样本「恢复为可检查/可构建」**：§1/§5 如实记录全部候选样本在 dev 上因候选 A 语法/词法
  而不可检查/构建，且本次改动不改变这一点。**不声称任何样本现在可构建。**
- **文档改动最小化**：SPEC/README/PLAN/SEMANTICS-AUDIT 未改（§6），理由逐条给出。

## 9. 范围外 follow-up（如实陈述）

- **候选样本整体不可检查/构建**：`examples/` 下 10 个 `candidate-a.sico` + `hello.sico` 因候选 A
  语法（`->`、`newtype`、`contract`、`transaction`、`with…end`、`var`、`for…in`、`record…end`）
  与词法（`*`、`/`、`{`）在 dev 上不可 `sico check`。让它们可检查需要改动
  `crates/sico-lexer`/`crates/sico-parser`/`crates/sico-semantics` 与语言矩阵，属 M88/M92 同类
  编译器一致性工作的后续，**不在本片范围**。已作为 tower.finding 上报。
- **M92 的二元 `-` 拒绝在本分支不可观测**：base `dev` 未含 M92（gate 显示 M92 未合并）。本片
  对该拒绝的处置按 addendum 裁决 + STEP-0749 §3.1 记录执行，未在本分支直接观测；合并顺序保证
  M92 先于本片落盘。
- **`tools/verify.ps1 -Scope docs`**：本片新增/修改了 `docs/evidence/m23/**`，按要求运行
  `verify.ps1 -Scope docs`（见 §10）。
- **`tools/verify.ps1 -Scope core`**：未运行。本片未改任何 Rust 源码或 `crates/**`；`-Scope core`
  覆盖的 `fmt`/`clippy`/`test`/模块边界均不受影响。
