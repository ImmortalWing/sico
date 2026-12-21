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

M88（STEP-0749）把 `+` 收紧为**仅 `Int` 可执行**（`crates/sico-semantics/src/checker.rs:2528-2577`）：
`I64`/`U64` 得到 `checked_add` 拒绝，其余已知操作数对（`Text`/`Bool`/record/混合操作数，以及
`Number`、`Decimal`、newtype `Money`）在 check 阶段类型化拒绝（`E2001 expected Int, found <T>`）。

| 站点（tip `04ababa` 行号） | 表达式 | 操作数类型 | 处置 |
|---|---|---|---|
| `examples/calculator/candidate-a.sico:83` | `"invalid number: " + value` | `Text + Text` | **迁移** → `sico.text.concat("invalid number: ", value)` |
| `examples/calculator/candidate-a.sico:86` | `"unknown operator: " + value` | `Text + Text` | **迁移** → `sico.text.concat("unknown operator: ", value)` |
| `examples/http-service/candidate-a.sico:56` | `"Hello, " + name + "!"` | `Text + Text` | **迁移** → `sico.text.concat(sico.text.concat("Hello, ", name), "!")` |
| `examples/calculator/candidate-a.sico:50` | `left + right` | `Number + Number` | **保留 + 显式说明**（§4.1）：无受支持构造（`checked_add` 仅限 I64/U64），故保留并记录 |
| `examples/account-transfer/candidate-a.sico:45,46,74` | `change.from.balance + change.to.balance`（:45）、`from.balance + to.balance`（:46）、`to.balance + amount`（:74） | `Money + Money`（`Money = newtype Decimal`） | **保留 + 显式说明**（§4.2）：同上 |

> **行号口径（round-4 更正，review-m93-r4 P2-1）**：本表行号为分支 tip `04ababa` 实测（本片新增的
> 头部注记与加长的拼接行之后）。表中「表达式」列给出**迁移前**拼写；两个迁移站点在 tip 上已是
> `sico.text.concat(...)`（§3），保留站点在 tip 上拼写未变。迁移前的 dev 基线行号仅作历史参照：
> calculator `:75`/`:78`/`:42`、account-transfer `:38,39,67`；account-transfer 的 7 行注记正是把
> `:38,39,67` 与 §2.2 的 `:63` 下移到 `:45,46,74` 与 `:70`。

### 2.2 将被拒绝（M92 已合入 base）：二元 `-`

M92（STEP-0752）把二元 `-` 改为 check 阶段类型化拒绝（E2001）。**base 已含 M92（`7719448`），
故本片已在 tip `04ababa` 上直接观测到该拒绝**（§5.3 探针 14e：`Int - Int`、`Number - Number`、
`Decimal - Decimal`、`Money - Money` 一律 exit 1，`E2001 … expected I64.checked_sub or
U64.checked_sub, found the - operator`）；首轮在 M92 未合入时记录为 exit 0，round-4 已在合并后的
编译器上复核并更正。对每个站点先运行编译器确认**没有受支持构造**（`checked_sub` 仅限 I64/U64），
再决定保留并显式说明。

| 站点（tip `04ababa` 行号） | 表达式 | 操作数类型 | 处置 |
|---|---|---|---|
| `examples/calculator/candidate-a.sico:51` | `ok(left - right)` | `Number - Number` | **保留 + 显式说明**（§4.1） |
| `examples/account-transfer/candidate-a.sico:70` | `balance = from.balance - amount` | `Money - Money`（`Money = newtype Decimal`） | **保留 + 显式说明**（§4.2） |

> **行号口径（round-4 更正，review-m93-r4 P2-1）**：本表行号为分支 tip `04ababa` 实测；迁移前的
> dev 基线行号为 calculator `:43`、account-transfer `:63`（后者由 account-transfer 的 7 行注记
> 下移到 `:70`），仅作历史参照。

### 2.3 站点**未被到达**：`+` 的接受与否只能由等价构造探针核实（无动作）

| 站点 | 表达式 | 分类 | 证据 |
|---|---|---|---|
| `examples/word-count/candidate-a.sico:28,33,34,35` | `bytes/characters/words/lines += …` | **候选 A `+=` 表面**：词法器无 `+=` token（`+` → Plus、`=` → Equal），**不是** `Int + Int` 表达式；文件在 `:3:1`（E1013）未到达 | `+=` 探针（§5.3 探针 15b/15c）：`sico check` 0 / `build --profile script-v0` 2 `unsupported core expression`（check/build 分歧类，M88/M92 意在关闭） |
| `examples/notes-ui/candidate-a.sico:108` | `model.revision + 1` | `Int + Int`（`revision: Int` 已声明，见 :22）；文件未到达（E1013 :6:1） | 等价构造探针（§5.3 探针 15）：`sico check` 0 / `build` 0 |
| `examples/todo-store/candidate-a.sico:59,68` | `todo.revision + 1` | `Int + Int`（`revision: Int`，见 :9）；文件未到达（E1013 :5:1） | 等价构造探针（§5.3 探针 15）：同上 |
| `examples/desktop/hello-desktop.sico:2` | `40 + 2` | `Int + Int`（**文件实际可检查**） | `sico check` 退出 0、component-v0 `build` 退出 0 |

> 三行候选 A 文件（word-count、notes-ui、todo-store）都因语法（E1013）在站点前**未被检查器到达**，
> 故上表对它们的「探针」验证的是**等价受支持构造**（`Int` 字段 + `p.x + 1` / `bytes + 4`），
> **而非站点原位**；站点分类以「等价构造是否受支持 + 站点拼写本身是否受支持」为准。word-count 的
> `+=` 是候选 A 表面：站点拼写本身不受支持（无 `+=` token，`+` → Plus、`=` → Equal），故归为
> 「未被到达的候选 A 表面」，**不是**已核实接受的 `Int` 站点——`Int` 的 `+` 受支持（§5.3 探针
> 15），但那不是 `+=` 拼写，且 `+=` 给出 check 0 / build 2 的 check/build 分歧
> （§5.3 探针 15b/15c）。`Int` 的 `+` 与**非 `Int` 的 `+`（含 `Number`/`Decimal`/`Money`，§2.1，
> §5.3 探针 14）** 的区分不变；calculator:50 与 account-transfer:45,46,74 计入被拒绝类并保留+显式
> 说明。三处「无动作」的处置仍成立（候选 A 样本，非本片可修），但分类已更正。

### 2.4 `sico.text.replace`

对 `examples/**` 全量 grep：**零命中**。M88 的 `sico.text.replace` → `E2031` 拒绝在 examples/ 中
没有站点。

## 3. 迁移前后拼写（逐站点）

| 文件（tip `04ababa` 行号；括号为迁移前 dev 基线行号） | 迁移前 | 迁移后 |
|---|---|---|
| `examples/calculator/candidate-a.sico:83`（迁移前 `:75`） | `return "invalid number: " + value` | `return sico.text.concat("invalid number: ", value)` |
| `examples/calculator/candidate-a.sico:86`（迁移前 `:78`） | `return "unknown operator: " + value` | `return sico.text.concat("unknown operator: ", value)` |
| `examples/http-service/candidate-a.sico:56`（行号未变） | `return ok(Response.json(200, GreetOutput(message: "Hello, " + name + "!")))` | `return ok(Response.json(200, GreetOutput(message: sico.text.concat(sico.text.concat("Hello, ", name), "!"))))` |

`http-service` 的三段拼接（`"Hello, "`、`name`、`"!"`）需要嵌套两次 `sico.text.concat`：
检查器对 `sico.text.concat` 的签名是二元 `(Text, Text) -> Text`
（`crates/sico-semantics/src/checker.rs:4047`），无变参形式；嵌套是最小、零结构改动的拼写替换。
副作用：该行由 77 字符变为 111 字符（超出该文件既有最长行 100 字符；111 亦为迁移后文件的最长行，
已实测），这是二元 arity 的必然
结果；「引入 `let` 绑定分摊」的替代方案被否决，因为它引入了超出「仅改动拼接拼写」的结构变化。
行为与文档化输出契约逐字不变：`"invalid number: ten"`、`"unknown operator: ^"`、
`"Hello, <name>!"`（见 `examples/calculator/SPEC.md`、`examples/http-service/SPEC.md`）。

## 4. 保留的站点：显式说明（样本头 + 本文）

### 4.1 `examples/calculator/candidate-a.sico`（`calculate` 中 `left + right` 与 `left - right`）

- 操作数是 `Number`：`examples/SEMANTICS-AUDIT.md` AUD-C01 记录 `Number` 是「未决定是 Int、
  Decimal 还是 Float」的抽象占位；`Number` 不是 I64/U64，既无 `checked_add` 也无 `checked_sub`
  构造（`crates/sico-semantics/src/checker.rs:3699-3717` 确认 `checked_add`/`checked_sub` 仅登记在
  I64/U64 标准库上）。
- 因此两处算术表达式**都没有受支持拼写**：`left + right` 已被 M88 拒绝
  （`E2001 expected Int, found Number`，§5.3 探针 14），`left - right` 自 M92 起被拒绝。
- 把 `Number` 改为 `Int` 会改变样本记录的设计意图（SPEC §2「输入约定」：`数字的精确语义尚未确定，
  候选程序暂时使用 Number`，见 `examples/calculator/SPEC.md:27`；§3 自 :31 起），违反「保持样本意图
  不变」。故**保留这两个算术表达式**，并在样本头部
  （STEP-0756 注记）与本文显式说明：它们展示的是「被类型化拒绝构造」。
- 文本拼接（`error_message` 内两处）已迁移为 `sico.text.concat`，与算术表达式处置相互独立。

### 4.2 `examples/account-transfer/candidate-a.sico`（`apply_transfer` 中 `Money + Money` 与 `from.balance - amount`）

- 操作数是 `Money`（`newtype Money = Decimal`）；`Decimal` 既无 `checked_add` 也无 `checked_sub`
  构造（同上，仅 I64/U64）。
- 把 `Money` 换为 I64/U64 会破坏该样本的领域建模意图（「领域类型避免把任意 Text 或 Decimal
  误当作账户和金额」，见样本注释）。故**保留这两个算术表达式**（契约 `ensures` 中的两处 `Money + Money`
  :45,:46 与 `to.balance + amount` :74、以及 `from.balance - amount` :70；tip `04ababa` 行号），并在样本头部
  （STEP-0756 注记）与本文显式说明：`Money + Money` 已被 M88 拒绝
  （`E2001 expected Int, found Money`，§5.3 探针 14c），`Money - Money` 自 M92 起被拒绝。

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

> 本表为**迁移前（dev 基线）**实测：迁移后的文件已不在工作树中，故 round-4 从 base commit
> `5b683e9` 导出迁移前内容（`git show 5b683e9:examples/<f>/candidate-a.sico`）并用合并后二进制
> 复测，1379..1380、1778..1779 与首轮记录一致（失败构造是候选 A 的 `*`/`{` 词法，与 `Text + Text`
> 无关，见 §1）。

### 5.2 迁移后

| # | 命令 | 退出码 | 输出 |
|---|---|---|---|
| 5 | `sico check examples/calculator/candidate-a.sico` | **2** | `UnexpectedCharacter('*') at bytes 2122..2123` |
| 6 | `sico build examples/calculator/candidate-a.sico -o <tmp>.wasm` | **2** | 同上 |
| 7 | `sico check examples/http-service/candidate-a.sico` | **2** | `UnexpectedCharacter('{') at bytes 1812..1813` |
| 8 | `sico build examples/http-service/candidate-a.sico -o <tmp>.wasm` | **2** | 同上 |
| 9 | `sico check examples/account-transfer/candidate-a.sico` | **1** | `E1013 …:14:1 top level accepts declarations only` |
| 10 | `sico build examples/account-transfer/candidate-a.sico -o <tmp>.wasm` | **1** | 同上 |

> 行/字节号的变化（1379→2122、1778→1812、:7→:14）全部由本片新增的头部注记或加长的拼接行
> 造成，**失败构造本身不变**（calculator 仍止步于 `*`、http-service 仍止步于 `{`、
> account-transfer 仍止步于 E1013）。round-4 已在分支 tip `04ababa` 上以合并后二进制复测本表
> 全部四行：`2122..2123`、`1812..1813`、`E1013 …:14:1` 与首轮记录一致（首轮为返工 tip
> `427e74c`；更早首轮 tip `3cbd042` 时 calculator 为 `2065..2066`（`1379→2065`），头部注记返工后
> 文件再增 57 字节，故为 `2122..2123`（`1379→2122`））。**本片没有、也不可能使任何样本变成可检查
> 或可构建。**

### 5.3 隔离探针（有效 script-v0 语法，工作树内 `.tmp-m93-*.sico`，验证后已删除）

迁移拼写本身是否被编译器支持，用与样本**语义相同**的最小程序验证（不依赖样本的 `->`/`*`/`{`
等未支持拼写）：

| # | 探针内容要点 | 命令 | 退出码 |
|---|---|---|---|
| 11 | 恰好两条迁移拼写：`sico.text.concat("invalid number: ", value)`、`sico.text.concat("unknown operator: ", value)`、嵌套三段 `sico.text.concat(sico.text.concat("Hello, ", name), "!")` | `sico check .tmp-m93-probe.sico` | **0**（`check ok … (syntax + semantics)`） |
| 12 | 同上 | `sico build .tmp-m93-probe.sico --profile script-v0 -o <tmp>.wasm` | **0**（`built …`） |
| 13 | 对照：把 11 的 `+` 拼写恢复 | `sico check .tmp-m93-probe-plus.sico` | **1**：`E2001 …:26:11 expected Int, found Text`；`E2001 …:27:11 …`；`E2001 …:28:23 …` |
| 14 | `function add(l: Number, r: Number) returns Number: return l + r` | `sico check .tmp-repro.sico` | **1**：`E2001 …:2:10 expected Int, found Number` |
| 14b | 同上，`Decimal` | `sico check .tmp-repro.sico` | **1**：`E2001 …:2:10 expected Int, found Decimal` |
| 14c | `newtype Money = Decimal`，`Money + Money` | `sico check .tmp-repro.sico` | **1**：`E2001 …:3:10 expected Int, found Money` |
| 14d | `function add(l: Int, r: Int) returns Int: return l + r`（对照） | `sico check .tmp-repro.sico` | **0**（`check ok`） |
| 14e | `Int - Int`、`Number - Number`、`Decimal - Decimal`、`Money - Money` | `sico check` | **1**：`E2001 …:2:10/3:10 expected I64.checked_sub or U64.checked_sub, found the - operator` |
| 15 | `let bytes = 0; let s = bytes + 4`（`Int` 受支持的 `+`，**非**站点 `+=` 拼写） | `sico check` / `sico build --profile script-v0` | **0** / **0** |
| 15b | `let bytes = 0; bytes += 4`（站点真实拼写） | `sico check` / `sico build --profile script-v0` | **0** / **2**（`unsupported core expression at bytes 478..481`） |
| 15c | `var bytes = 0; bytes += 4`（`var` 亦非词法关键字） | `sico check` / `sico build --profile script-v0` | **0** / **2**（`unsupported core expression at bytes 455..468`） |
| 16 | `I64.checked_add`/`I64.checked_sub`（受支持，0/0）；`Int - Int`（被拒，见 14e） | `sico check .tmp-m93-types.sico` / `.tmp-m93-minus.sico` | **0**（checked_add/checked_sub 双通道 0；`Int - Int` 为 **1**，`E2001 expected I64.checked_sub or U64.checked_sub, found the - operator`） |
| 17 | 最小 E2001 对照 | `sico check`（`let m = "invalid number: " + v`） | **1**：`E2001 <file>:3:11 expected Int, found Text` |

> **round-4 复测口径**：本表行/列/字节号（探针 13/17 的行列、15b/15c 的字节区间）为探针文件内容
> 相关的**实测**值，round-4 以合并后二进制、重建的等价探针文件复测并更新（首轮 15b 记为
> `474..477`、15c 记为 `451..464`、17 记为 `:6:11`；这些随探针文件的空白/注释变化而变化，非语义
> 结论）。14e/16 的 `Int - Int` 在 M92 合入前（round-1~3）记录为 exit 0，round-4 在合并后编译器上
> 已更新为 exit 1（E2001），**与 §2.2 的「M92 合入后被拒绝」预测一致**。探针 14/14b/14c 的
> `:2:10`/`:3:10` 与首轮一致。

> **评审返工更正（review-m93-r1 P2-1，round-2 复核修订 P2-2）**：本证据首版把 `Number + Number`
> 与 `Money + Money` 记为「已核实不被拒绝」，**结论错误**，已由 14/14b/14c 更正为「被拒绝（exit 1，
> `E2001 expected Int, found <T>`）」。首版探针 `.tmp-m93-arith.sico` 用的是 `let n1: Number = 0`
> + `n1 + n2`。机制是：检查器对带注解的 `let` 从 `line.tokens[3..]` 推断 RHS
> （`crates/sico-semantics/src/checker.rs:246-271`），`let n1: Number = 0` 的推断起点落在注解
> token 上，绑定被记为 **`unknown`**；`+` 的拒绝被
> `!left.ty.is_unknown() && !right.ty.is_unknown()` 守卫跳过（`checker.rs:2560`），于是该
> 探针实际在测 **`unknown + unknown`**，check 与 build 都通过（复现：同探针 `check` 0 / `build` 0）
> ——不是 `Int + Int`，也不是 `Number + Number`。改用**类型化参数**
> （`function add(l: Number, r: Number) returns Number: return l + r`）后真实诊断即现（14/14b/14c），
> **14/14b/14c 的结论不受影响**。独立复核（review-m93-r1/r2）用同一二进制与本二进制分别复现了
> 同一 `E2001`，多路一致。
> 结论：**迁移目标拼写（`sico.text.concat`，含嵌套三段）是真实受支持构造**（11/12 双通道退出 0），
> 旧拼写（`Text + Text`）在同语义程序上以 `E2001 expected Int, found Text` 类型化拒绝（13/17）；
> **非 `Int` 的 `+`（含 `Number`/`Decimal`/`Money`）同样被类型化拒绝**（14/14b/14c）。这与
> STEP-0749 §3 的记录一致。
>
> **带注解 `let` 的 check/build 分歧（范围外，review-m93-r2 已 filing，由 M101 关闭）**：上段
> 机制有独立后果——注解 `let` 静默退化为 `unknown`，绕过 `+` 拒绝并可能产生 check/build 分歧：
> `let m: Text = 0` + `sico.text.encode(m)` → `check` 0 / `build --profile script-v0` 2
> `IR verifier rejected compiler output … TypeMismatch`；`function f() returns Text: let n1: Number = 0;
> return n1` → check 0（返回 `unknown`），去注解后 → `E2001 expected Text, found Int`。该缺陷属
> 编译器（`checker.rs:246-271`），不在本片范围（本片不触碰 `crates/**`）；review-m93-r2 已作为
> tower.finding 上报，编译器任务 **M101** 负责关闭——本证据只记录并交叉引用，**不声明已修复**。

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
| `examples/calculator/candidate-a.sico` | 修改 | 2 处 `Text + Text` → `sico.text.concat`；头部新增 STEP-0756 注记（保留 `Number + Number`/`Number - Number` 的显式说明） |
| `examples/http-service/candidate-a.sico` | 修改 | 1 处三段 `Text + Text` → 嵌套 `sico.text.concat` |
| `examples/account-transfer/candidate-a.sico` | 修改 | 头部新增 STEP-0756 注记（保留 `Money + Money`/`Money - Money` 的显式说明）；无其他改动 |
| `docs/evidence/m23/step-0756-m93-example-text-concat-migration.md` | 新增 | 本证据 |

未改：`crates/**`、`tests/**`、语言矩阵、`docs/STATUS.md`、任何 gate 状态、`examples/*/SPEC.md`、
`examples/README.md`、`examples/PLAN.md`、`examples/SEMANTICS-AUDIT.md`。

## 8. 诚实性核对与证据标签

- **internal-fixture**：全部结论由真实 `sico check`/`sico build`（§5）在最小/隔离探针与样本上
  复现；未凭设计文档推断编译器支持。
- **无隐藏回退 / 无语义漂移**：迁移是纯拼写替换（`+` → `sico.text.concat`），输出契约逐字不变
  （§6）。保留的非 `Int` `+` 与 `-` 站点以类型化拒绝（E2001）为展示对象，未静默降级。
- **没有样本「恢复为可检查/可构建」**：§1/§5 如实记录全部候选样本在 dev 上因候选 A 语法/词法
  而不可检查/构建，且本次改动不改变这一点。**不声称任何样本现在可构建。**
- **文档改动最小化**：SPEC/README/PLAN/SEMANTICS-AUDIT 未改（§6），理由逐条给出。
- **评审返工已复核**：P2-1（`Number`/`Money` 的 `+` 被拒绝）与 P2-2（§3 行数、§10 悬空引用）
  均已按 review-m93-r1 更正，见 §5.3 更正说明与 §3/§10。round-2 评审（review-m93-r2）的
  P1-1（word-count `+=` 候选 A 表面重分类）、P2-1（calculator 偏移 2122..2123）、
  P2-2（首版探针机制为 `unknown`，非 `Int`）与 P2-3（SPEC §2 引用、account-transfer 表达式简写）
  也已更正，见 §2.3/§5.2/§5.3/§4.1。
- **round-4 评审（review-m93-r4，P2-1/P2-2）已处理**：P2-1（account-transfer 行号用 dev 基线而非
  分支 tip）与 P2-2（`is_unknown` 守卫在 `checker.rs:2560`，非 `2519-2521`）均已按分支 tip
  `04ababa` 的实测行号更正（§2.1/§2.2/§3/§4.2/§5.3/§9）。因分支已重定基于含 M92+M96 的 dev，
  所有 `file:line` 与 `bytes N..M` 声明均在 tip `04ababa` 上复测（§5.1/§5.2/§5.3/§10），并对
  合并后的 M92 复核了两处样本头注记（仍准确，未改）；`Int - Int` 等二元 `-` 探针已在合并后
  编译器上直接观测为 E2001（§2.2/§5.3 探针 14e/16）。

## 9. 范围外 follow-up（如实陈述）

- **候选样本整体不可检查/构建**：`examples/` 下 10 个 `candidate-a.sico` + `hello.sico` 因候选 A
  语法（`->`、`newtype`、`contract`、`transaction`、`with…end`、`var`、`for…in`、`record…end`）
  与词法（`*`、`/`、`{`）在 dev 上不可 `sico check`。让它们可检查需要改动
  `crates/sico-lexer`/`crates/sico-parser`/`crates/sico-semantics` 与语言矩阵，属 M88/M92 同类
  编译器一致性工作的后续，**不在本片范围**。已作为 tower.finding 上报。
- **M92 的二元 `-` 拒绝已在 base 上直接观测（round-4 更正）**：首轮记录本拒绝「在本分支不可观测」
  （base `dev` 当时未含 M92），本片对该拒绝的处置按 addendum 裁决 + STEP-0749 §3.1 记录执行。分支
  重定基于含 M92（`7719448`）的 dev 后，round-4 已在 tip `04ababa` 上**直接观测**该拒绝：
  `Int - Int`/`Number - Number`/`Decimal - Decimal`/`Money - Money` 一律 exit 1、`E2001 … expected
  I64.checked_sub or U64.checked_sub, found the - operator`（§5.3 探针 14e/16）。§2.2 与两处样本头
  注记对 `-` 的表述因此由「预测」变为「已观测」，处置结论（保留 + 显式说明）不变。
- **`tools/verify.ps1 -Scope docs`**：本片新增/修改了 `docs/evidence/m23/**`，按要求运行
  `verify.ps1 -Scope docs`，结果记录于 §10。
- **`tools/verify.ps1 -Scope core`**：未运行。本片未改任何 Rust 源码或 `crates/**`；`-Scope core`
  覆盖的 `fmt`/`clippy`/`test`/模块边界均不受影响。
- **M92 诊断措辞已在合并后复核（round-4 关闭）**：两处样本头注记与 §4 对二元 `-` 引用的是
  「check 阶段类型化拒绝（E2001）」的**已发布行为**，未逐字引用 M92 的精确消息文本。M92 已合入
  base（`7719448`），round-4 已用合并后二进制实测其诊断码与措辞（`E2001 expected
  I64.checked_sub or U64.checked_sub, found the - operator`，§5.3 探针 14e），与注记表述一致——
  **注记无需改动**，该复核项关闭。
- **带注解 `let` 的 `unknown` 退化（范围外，review-m93-r2 已 filing）**：注解 `let` 的绑定被
  记为 `unknown`（`checker.rs:246-271`），绕过 `+` 拒绝并可能产生 check/build 分歧
  （`let m: Text = 0` → check 0 / build 2 `IR TypeMismatch`）。编译器任务 **M101** 负责关闭；
  本片仅记录与交叉引用（§5.3），不声明已修复，也未触碰 `crates/**`。

## 10. `tools/verify.ps1 -Scope docs` 结果（证据内记录）

本片改动涉及 `docs/evidence/m23/**`，按要求在 worktree `wt-93` 运行（评审第 1 轮，
tip `3cbd042`；返工 diff 后在本分支重跑，见下）。round-4 起分支已由 tower 重定基于
**含 M92（`7719448`）+ M96（`5b683e9`）的 dev**，tip 为 `04ababa`；本证据全部 `file:line` 与
`bytes N..M` 均以该 tip 为准（§5.1/§5.2/§5.3），并在 round-4 的 docs 验证中一并复跑。

| 检查 | 结果 |
|---|---|
| `validate-step-0124` | PASS（`STEP_0124_OK`，milestones=M14-M28） |
| `validate-v1-version-single-source` | PASS（`V1_VERSION_SINGLE_SOURCE_OK`，version=0.1.0） |
| user-guide switcher | PASS（28 files / 14 pairs） |
| status-truth guard | PASS（`STATUS_TRUTH_OK`） |
| `git diff --check` | PASS |
| `validate-release-gate-contract` | PASS（requirements=38 gates=11 decisions=10） |

**VERIFY_OK**，退出码 0，全部六项 PASS。日志（按轮次）：
- 首轮 tip `3cbd042`：`target/verify-logs/verify-docs-20261221-201540.log`
- round-2 返工 diff 后：`verify-docs-20261221-203631.log`
- round-3 返工 diff 后（§2.3/§4.1/§5.2/§5.3/§8/§9/§10 定稿）：`verify-docs-20261221-211021.log`；
  本清单定稿后于同树再跑一次：`verify-docs-20261221-211204.log`（两次均 VERIFY_OK、退出码 0、六项 PASS）
- round-4 重定基后（tip `04ababa`，P2-1/P2-2 + 全量行号/字节复测后）：`verify-docs-20261221-224414.log`；
  §10 本轮记录写入后于同树复跑：`verify-docs-20261221-224505.log`（两次均 VERIFY_OK、退出码 0、六项 PASS）
