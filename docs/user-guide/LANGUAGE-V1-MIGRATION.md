> [English](./LANGUAGE-V1-MIGRATION.en.md) · [中文](./LANGUAGE-V1-MIGRATION.md)

# Language v1 迁移说明（batch 1–4）

> - 版本：`sico.language-v1-migration.v0`
> - 日期：2026-11-29
> - 覆盖：language v1 **batch 1–4** = [`RFC-0044`](../rfc/RFC-0044-language-v1-batch1.md)、[`RFC-0046`](../rfc/RFC-0046-language-v1-batch2-for-loops-error-propagation-list-elements-v0.md)、[`RFC-0048`](../rfc/RFC-0048-language-v1-batch3-infix-comparison-logical-and.md)、[`RFC-0049`](../rfc/RFC-0049-language-v1-batch3-let-bound-if-match.md)、[`RFC-0056`](../rfc/RFC-0056-language-v1-batch4-enum-payload-match-option.md)
> - 证据等级：本页所有行为结论均引自已接受 RFC 的 Compatibility 段与仓库内 live 制品；诊断码已在 [`diagnostics/catalog.json`](../../diagnostics/catalog.json) 实测核实

本页是 **v1.0 语言冻结的迁移历史制品**。它回答一个问题：**从 batch 1 之前的源码迁到 v1，哪些程序会改变行为、哪些会开始失败、哪些需要改写法。**

---

## 1. 一页结论

**唯一会破坏在役程序的变更是两条保留字引入**（`for`/`in` 与 `some`/`none`）。其余变更全部是把「原先 typed 拒绝」放宽为「接受」，或对从未进合同的内部面做回收。

| 变更 | 破坏性 | 迁移动作 |
|---|---|---|
| `for` / `in` 成为保留字（RFC-0046） | **是** | 重命名用作标识符的 `for`/`in` |
| `some` / `none` 成为保留字（RFC-0056） | **是** | 重命名用作标识符的 `some`/`none` |
| 比较条件操作数类型消息文本改名（RFC-0048） | 仅影响按消息文本匹配的自动化 | 改匹配渠道码，别匹配文本 |
| `end if`/`end match` 闭合错配探针消息消失（RFC-0049） | 仅影响按该消息匹配的自动化 | 同上 |
| 原 check 绿 / build 拒的 `<=` 程序转为接受（RFC-0048） | 行为新增，非静默 | 无需动作；确认期望输出 |
| Text 解码面退役（RFC-0056） | guest 可见面 breaking，但**从未进任何已接受合同** | 无需动作 |
| 格式化器对新操作符的双空格规范（RFC-0048） | 冻结语料 re-baseline | 跑一次 `sico format` |

**RFC-0044（batch 1）不破坏任何东西**：其接受裁决原文即「additive lowering, previously-refused programs remain refused elsewhere, **no working program changes behavior**」。

**破坏性断言的实现侧核实**（不止引 RFC，已在词法器实测）：四个新保留字全部已在 [`crates/sico-lexer/src/lib.rs`](../../crates/sico-lexer/src/lib.rs) 落地——`:383` `"none" => TokenKind::None`、`:391` `"some" => TokenKind::SomeKeyword`、`:395` `"for" => TokenKind::For`、`:396` `"in" => TokenKind::In`；[`sico-language-server`](../../crates/sico-language-server/src/lib.rs) 的关键字表同列 `for`/`in`/`some`/`none`。消息文本改名亦已落地于 [`crates/sico-ir/src/lower/stmt.rs:842`](../../crates/sico-ir/src/lower/stmt.rs) 与 `:1382`。

---

## 2. 逐 RFC 迁移说明

### 2.1 RFC-0044 — language v1 batch 1（infix `==`）

- **性质**：纯加法降低。
- **在役程序**：零行为变化。
- **迁移动作**：无。
- **诊断**：无新增码。

### 2.2 RFC-0046 — batch 2（for 循环、`?` 错误传播、`List[I64|U64]`）

**破坏点 1：`for` 与 `in` 成为保留字。**

RFC-0046 §5 原文：单模块、从不写 `for`/`in` 的程序**逐字节相同地编译**；把 `for`/`in` 当**标识符**用的源码会得到带 span 的 typed 诊断（**E1xxx 族**）。

```
迁移前：let for = 3;          # for 作标识符
迁移后：# 重命名，例如 let for_each = 3;
```

**破坏点 2：`expr?` 只在返回 `Result[T, NumericError]` 的函数里合法。** 否则 **E3101**。`try expr` 仍只是 check 期形态。

**新增语法（都是原先拒绝的形状）**：

| 形状 | 降低方式 |
|---|---|
| `for x in expr`（`List[Text\|I64\|U64]`、`Map[Text,V]` 键、`Set[Text]` 首插序） | 泛型 CFG 上的 `while` + 索引 + `list.get`；**无新 codegen 机制** |
| `break` / `continue` | 经 increment 块路由 |
| `let x = expr?` | 既有 `match` 形状（`ok` 绑定 `x`，`error` 原样返回源 `Result`）；**无新 IR 操作** |

**冻结降低快照 = 仅追加**（RFC-0046 §5）。

**矩阵行**：`for-loops-iterables`、`error-propagation-question-mark`、`list-numeric-elements` 均 `check/build/run` 三绿（由 [`validate-step-0131.ps1`](../../tools/validate-step-0131.ps1) 强制）。

### 2.3 RFC-0048 — batch 3 项 1（infix `<` `<=` `>` `>=` `!=` `&&`）

**破坏点 3：拒绝消息文本改名。**

RFC-0048 §7 预告、实现已落地——[`crates/sico-ir/src/lower/stmt.rs:842`](../../crates/sico-ir/src/lower/stmt.rs) 与 `:1382` 均为：

```
"infix comparison condition operand types"
```

替代原 `unsupported: infix equality condition operand types`。**同一拒绝渠道、条件集收窄**——按消息**文本**匹配的自动化会失配，改按渠道/码匹配。

**行为新增（非静默）**：`<=` 今日**已能词法分析**，所以今天的「check 绿 / build 拒」程序，若形状符合 §3 则**转接受**，若不符合则转**更窄且具名**的拒绝（§7）——**永不转静默**。

**其余新形式原本都是词法错误**（`<`、`>`、`!`、`&`），放宽为接受纯加法。

**格式器**：本 RFC 每个操作符两侧**恰好一个空格**（`a < b`、`a != b`、`c1 && c2`）；这些操作符引入的条件内**不换行**；幂等（格式化两次 = 一次）。`crates/sico-format` 与 guest `formatter.sico` 的 re-baseline 切片须在冻结语料上**逐字节一致**。

**新增诊断**：**`E2025 INFIX_SWAP_OPERAND_NOT_ATOM`** —— `>`/`<=`（swap 形态）条件下非原子操作数；消息指名改写形态（`b < a`），span 指向出错操作数。

**无新增标识符/关键字**；`in`/`not`/`and`/`or` 仍是**非关键字**。

### 2.4 RFC-0049 — batch 3 项 2（`let` 绑定 `if`/`match`）

**破坏点 4：`end if`/`end match` 闭合错配的探针消息消失。**

RFC-0049 §4 原文：两种形式今日均 parse-refused，放宽为接受纯加法；**无新 token、无新关键字、无诊断码重编号**；`end if`/`end match` 闭合 token 复用——let 头绑定块，**闭合错配探针消息消失，由真实降低接管**。

**新增诊断**（append-only，无重编号）：

| 码 | key | 触发 |
|---|---|---|
| `E2026` | `LET_BIND_ARM_NOT_EXPRESSION` | 臂内不止一个表达式；span = 出错语句 |
| `E2027` | `LET_BIND_MISSING_ELSE` | `let x = if` 缺 `else:`；span = let 头 |
| （复用）`E2001` | `TYPE_MISMATCH` | 臂类型不匹配，**无新码** |

**与 RFC-0048 独立可组合**：`let x = if a < b:` 成立，且互不依赖对方接受。

**格式器**：头 `let x = if cond:`（或 `let x = match subject:`），臂缩进一级，`else:`/`case …:` 与头同深度，闭合 `end if`/`end match` 与头同深度；**每臂恰好一个表达式、独占一行**。

### 2.5 RFC-0056 — batch 4（enum payload match + `Option`）

**破坏点 5：`some`/`none` 成为新关键字 token。**

RFC-0056 Compatibility 原文：全部改动 = 把现有 typed 拒绝放宽为接受（additive），无在役程序行为变化；冻结序列化字节不变（D2 serde default）；`some`/`none` 与新标识符冲突时**按既有关键字纪律处理**（参照 `from` 保留字先例）。

```
迁移前：let none = 1;            # none 作标识符
迁移后：# 重命名，例如 let none_items = 1;
```

**文本解码接口迁移**。旧版实验性 UI 事件解码接口已移除，请使用 [RFC-0056](../rfc/RFC-0056-language-v1-batch4-enum-payload-match-option.md) 定义的类型化事件。

**新增诊断**：**`E2028 HOST_ENUM_SHAPE_MISMATCH`**。

**安全面**：无新 authority、无新 host 能力；事件 payload 为进程内数据；ui@1 的 default-deny 授权面与限额检查不变。

---

## 3. 诊断码账目（已在 live catalog 核实）

[diagnostics/catalog.json](../../diagnostics/catalog.json) 实测 `catalog_version: 0`、共 **51** 码。batch 1–4 新增的五码全部在位，且 key 与 RFC 预告**逐字一致**：

| 码 | key | 来源 |
|---|---|---|
| `E2025` | `INFIX_SWAP_OPERAND_NOT_ATOM` | RFC-0048 |
| `E2026` | `LET_BIND_ARM_NOT_EXPRESSION` | RFC-0049 |
| `E2027` | `LET_BIND_MISSING_ELSE` | RFC-0049 |
| `E2028` | `HOST_ENUM_SHAPE_MISMATCH` | RFC-0056 |
| `E2029` | `UNRESOLVED_NAME` | 顺序同名 `for` 重绑定遮蔽栈修正 |

`E2025` 的 `message_template` 实测：`non-atom operand in a swap-form {operator} condition; evaluate the operand into a binding first or rewrite as {rewrite}`，`required_arguments = [operator, rewrite]`。

**纪律保持**：全部为 append-only，**无重编号**，E8xxx 保留分区与 E1014–E1016 登记边界不变。

---

## 4. 如何核对你的代码库能干净迁移

1. **搜保留字冲突**（两处）：

   ```bash
   grep -rnE '\b(for|in)\b' --include='*.sico' .
   grep -rnE '\b(some|none)\b' --include='*.sico' .
   ```

   只关心**用作标识符**的命中（`let for = …`、`fn in(…)`），不是新语法用法。
2. **搜按消息文本匹配的自动化**：`infix equality condition operand types`、以及 `end if`/`end match` 闭合错配消息——改按码/渠道匹配。
3. **重跑格式化**：`sico format`（幂等，格式化两次 = 一次）。
4. **跑冻结语料**：batch 1–4 的 exit corpus 已在矩阵 `exit-corpus` 段登记，`for-loop-words.sico`、`for-loop-collections.sico`、`error-propagation.sico` 等经真实 runner **byte-exact**。
