# STEP-0686 — M22 W5-2b：`gw_call_chain_packed` 尾部字段投影实参

> status: implementation + local verification complete（不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-01 · evidence: `internal-fixture`

## 1. Objective

隔离 `STEP-0685` 遗留的 `parser.sico:18576` 拒绝形状，并让它跑通：`ScriptInput` 参数的字段投影（`input.stdin` / `input.arguments`）作为 chain intrinsic 的唯一实参时，不再以 `ERR:E-SH-IR-CALL-ARGUMENT` 拒绝，而是发出 `project` 指令。

## 2. Context and evidence

- `STEP-0685` 把 `compiler.sico` 整文件 pin 从 `SCICOND` 前移到 `CALL-ARGUMENT`，并用临时唯一标签把该拒绝定位到 `gw_call_chain_packed` 尾部（`parser.sico:18576`），但**当时未隔离出触发它的最小源码形状**。
- 本步隔离方法（零猜测）：
  1. 把该尾行临时改为 `ERR:E-SH-IR-PROBE18576`，用 `let a = sico.list.length(input.arguments)` 夹具复现 ⇒ 精确命中该行；对照夹具 `sico.bytes.length(input.stdin)` 返回**未标记**的 `CALL-ARGUMENT`（另一处），`sico.text.length(sico.text.concat(...))` 返回 `EXPRESSION`（另一处）。
  2. 对 `compiler.sico` 的 35 个函数做前缀二分（header + 前 N 个函数 + 合成 `main`）：**前 34 个函数全部 `Output`**，拒绝只出现在真实 `main` 中。
- 形状语义：该尾部只有在前面的 `if is_word(word_at(words, gcc_open), "(")` 失败时到达，即「实参区域没有 `(` 可下降」。对 `input.stdin` / `input.arguments`，递归进入该函数后 `expr_idx` 是参数名、其后再无 `(`，于是无条件拒绝——这正是缺口。
- 既有先例（同一 `project` JSON schema，本步逐字复用）：
  - `gw_condition_packed` 的 `sico.bytes.is_utf8(input.stdin)` 条件臂（`parser.sico:21317-21396`，STEP-0610）。
  - `gw_rhs_utf8_decode_arm` 的 `sico.bytes.utf8_decode(<param>.stdin)` 臂（`parser.sico:6342-6385`）。
- Rust oracle 无法降低「`main` 内做记录字段投影」的脚本（`lower_core` 直接拒绝），因此本片**没有**字节级 oracle 差分；证据级别与 `STEP-0685` 一致：guest 降低 + 永久 Rust verifier + canonical 重序列化。

## 3. Scope

只改 `selfhost/parser.sico`（1 行替换 + 文件末尾新增 1 个函数）与 `runner/sico-runner/tests/selfhost_compiler.rs`（1 条新测试 + 1 条 pin 身份更正）。不改 `codegen.sico`、语言规范、Rust oracle、fuel/内存限额、冻结语料、七门或 ADR-0015。

行数纪律：新增函数追加在文件末尾 ⇒ 既有站点行号零漂移；被替换的尾行是**单行等行替换** ⇒ 站点行号与站点枚举不变（但新函数进入调用图后闭包 digest 会变，账本仍须重冻结，见 [STEP-0687](./STEP-0687-m22-match-site-ledger-refreeze-closure-digest.md)）。

## 4. Options and decision

- 选项 A：在 `while_call_rhs_packed` 的实参分段分类里直接加投影分支 —— **不采用**。该分支需要插入多行（`scl_arg_kind` / `scl_arg_instr` / `scl_arg_value` / `scl_advance` / `scl_width_override` 五处状态），会平移 `parser.sico` 全文件行号，连带触发 503 站账本重冻结（STEP-0675 方法：126 组全量固件测量 ×2，上一轮实测 7,483 s + 7,422 s）。
- 选项 B（采用）：只替换 `parser.sico:18576` 的尾行，把「无 `(` 的实参区域」解析委托给文件末尾新增的 `gw_chain_field_argument_packed`。形状不匹配时该函数**返回同一 `ERR:E-SH-IR-CALL-ARGUMENT`**，因此非投影形状的拒绝身份不变。

## 5. Changes

- `selfhost/parser.sico:18576`：`return "ERR:E-SH-IR-CALL-ARGUMENT"` → `return gw_chain_field_argument_packed(...)`（单行等行替换，行号零漂移）。
- `selfhost/parser.sico:31583`：新增 `gw_chain_field_argument_packed`（文件 31,575 → 31,640 行，+65）。约束：
  - 区域必须恰为 `<word> . <word>` 且第二个 word 后即 `bound_idx`，否则 `CALL-ARGUMENT`；
  - 基词必须是**已声明参数**（`binding_parameter_index < parameter_count`），否则 `CALL-ARGUMENT`；
  - 参数类型必须是 `ScriptInput`，字段只接受 `stdin`（`bytes`）与 `arguments`（`{"kind":"list","data":{"kind":"string"}}`），其它一律 `CALL-TYPE`；
  - 发出 `project` 指令（`base` 为参数序号，`range` 为 `.字段` 的精确字节区间），按既有 4 行 pack 布局（`count\nvalue\nkind\npieces`）返回。
- `runner/sico-runner/tests/selfhost_compiler.rs:16743`：`compiler.sico` 整文件 pin 由 `ERR:E-SH-IR-CALL-ARGUMENT` 更正为 `ERR:E-SH-IR-CALL-TYPE`（新前沿在 `while_call_rhs_packed:3058` 的实参 kind 比对）。
- `runner/sico-runner/tests/selfhost_compiler.rs:16949`：新增 `chain_field_projection_argument_lowers_to_project` —— 正例断言 guest `Output`、IR 含 `"op":"project"` 与 `"field":"arguments"`、Rust `verify` 无错、`canonical_json` 重序列化与 guest 输出逐字节相等；反例断言非 `ScriptInput` 参数的字段投影仍为 `CALL-TYPE`。

## 6. Validation

- `cargo test --test selfhost_compiler chain_field_projection_argument_lowers_to_project -- --test-threads=1`（`D:\SorftWare\sico\runner\sico-runner`，`$USERPROFILE/.cargo/bin/cargo.exe`）→ **1 passed / 0 failed**。
- 归因对照：把 `parser.sico:18576` 临时还原为字面量 `CALL-ARGUMENT` 后同一测试**失败**（`panicked at ... must lower as a chain argument`），证明该测试确实由本片改动转绿；随后恢复修法。
- `cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1` → **8 passed / 0 failed / 303 filtered**（7 个整文件 pin 身份不变 + `compiler.sico` pin 前移到 `CALL-TYPE`）。
- `python tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=503`，exit 0（新增函数不含 `match`，且尾行是等行替换）。
  - **更正（[STEP-0687](./STEP-0687-m22-match-site-ledger-refreeze-closure-digest.md)）**：此处「本片无需重冻结账本」的结论是**错的**。`--check` 不重测、只看行号与站点枚举，无法发现 closure digest 失效；`gw_chain_field_argument_packed` 接入调用图后 45 组的 `source_sha256` 已变，全量套件在 `MS-025` 实测失败。账本已由 STEP-0687 重冻结（`scalar_ir` 闭包 +1 fn / +2,932 B，类别仍 `closure-too-large`）。
- `git diff --check` → 净。
- 全量 `selfhost_compiler` 套件在后台单实例运行；未完成前不冒称通过，完成后在本 STEP 追加实测计数。

## 7. Metrics

`parser.sico` 31,575 → 31,640 行（+65，全部为文件末尾新增函数）；匹配账本站点数不变（503）；`compiler.sico` 整文件 pin 身份前进一格（`CALL-ARGUMENT` → `CALL-TYPE`）；无性能面改动（新函数只在原本就要拒绝的路径上被调用）。

## 8. Risks and follow-ups

- 新前沿：`while_call_rhs_packed:3058` 的实参 kind 比对把字段投影的实参 kind 归类为参数类型（`ScriptInput`），与形参声明的 `{"kind":"list",...}` 不匹配 ⇒ `CALL-TYPE`。修它需要在 `scl_uc_*` 分支前加独立投影臂（选项 A），代价是 503 站账本重冻结。
  - **函数归属更正（[STEP-0688](./STEP-0688-m22-w5-user-call-scriptinput-projection-argument.md)）**：编号标记实证显示 `CALL-TYPE` 实际来自 **`straight_environment_call_arguments_packed`** 的 kind 比对，不是 `while_call_rhs_packed`；拒绝身份 `CALL-TYPE` 本身没变。按旧归属加的委托臂反而使整文件 pin 迁到 `CALL-TARGET`，已撤回。
- 本片只覆盖 `ScriptInput` 的两个已知字段；其它记录类型 / 其它字段仍是 `CALL-TYPE`（typed 拒绝，非静默回退）。
- 无 oracle 字节差分：Rust `lower_core` 拒绝「`main` 内字段投影」的脚本形状。若要拿到字节级证据，需要先在 oracle 侧支持该入口形状（属 `crates/*` 范围，本片不做）。
- 未翻任何 M22 门（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO 不变）；未 commit/push。
