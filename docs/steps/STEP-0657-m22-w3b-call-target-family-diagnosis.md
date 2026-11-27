# STEP-0657 — M22 W3-b `ERR:E-SH-IR-CALL-TARGET` 家族定位与 D1/D2 修复

> - created: 2026-11-26
> - status: **D1'/D2' 已实现；差分验证与后续 pack 闭环见 STEP-0658**
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §3.3.5 / §10.11 C（W3-b）
> - depends: STEP-0656
> - evidence-level: internal-fixture / local measurement（MSVC 交叉验证；GNU 仍为 CI 权威）

## 1. 范围

本片只对 W3-b 账本中最大的 guest 拒绝家族 `ERR:E-SH-IR-CALL-TARGET`（7 条语料条目）做**形状定位**，不改产品代码、不改账本、不刷数字。目标是给下一片一个有界的实现目标。

## 2. 最小复现与二分结论

基线条目 `tests/end-to-end/recursion-unbounded.sico`（W3-b `axis_verdict=guest-domain:invalid-input:ERR:E-SH-IR-CALL-TARGET`，guest=0 B / rust=1238 B）。

临时诊断测试（已删除，未进任何候选提交）以「`prelude` + `dive` + `main`」逐形状二分，`rust_ir` 与 guest 对拍：

| 形状（`main` 体） | guest | 诊断码 |
|---|---|---|
| 无 `let`，直接 `return ok(ScriptOutput(...))` | 通过，逐字节相同（2450 B） | — |
| `let d = I64.literal(0)` | 拒绝 | `ERR:E-SH-IR-EXPRESSION` |
| `let d = sico.text.length("xy")` | 拒绝 | **`ERR:E-SH-IR-CALL-TARGET`** |
| `let d = sico.text.concat("a","b")` | 通过，逐字节相同（2830 B） | — |
| `let d = dive(I64.literal(0))` | 拒绝 | **`ERR:E-SH-IR-CALL-TARGET`** |
| `let d = U64.literal(0)` | 拒绝 | `ERR:E-SH-IR-EXPRESSION` |

关键判据：**同一模块体里 `let` 的有无决定走哪条发射路径**；`let` 一出现，`return ok(...)` 即便形状完全不变也由「通过」变为「拒绝」。

## 3. 病灶定位

路由在 `selfhost/parser.sico:26487` 起的 `scalar_ir` 形状分派：`body_statement_count>0` 且 `set_count==0` 且 `if_count==0` 时进入 `straight_environment_function_ir`（`selfhost/parser.sico:22025`）。

该函数的 `let` 臂（`:22062` 起）只有三类 RHS 被处理：

1. `sef_is_call` → 用户调用；
2. 裸原子（参数/局部/字面量/字符串）；
3. `is_intrinsic_path` 的 `text.length`（`:22153`）、`list.length`（`:22168`）、`text.concat`（`:22183`）。

命中后立刻 `sef_host_done=1`；未命中则 `sef_host_done` 仍为 0，落入 `:22199` 起的通用「`.` + `fixed_op_name`」分支：

- `I64.literal` / `U64.literal`：`fixed_op_name("literal")` 为空 ⇒ `:22213` 返回 **`ERR:E-SH-IR-EXPRESSION`**；
- `sico.text.length`：`text.length` 已在 `:22153` 命中，但**其后未置 `sef_host_done`**（`:22166` 置 1，见下条）——实际命中 `:22153` 的分支走 `straight_text_length_packed`，其 RHS 是字面量字符串时仍落通用分支 ⇒ 被当作用户调用，`function_declaration_index` 解析不到 `length` ⇒ `:21330` 返回 **`ERR:E-SH-IR-CALL-TARGET`**；
- `dive(...)`：`sef_is_call` 为真本应走 `:22072` 用户调用臂，但 `dive` 的解析依赖 `function_declaration_index`（`:2122`），其 `is_declaration_start`（`:2091`）**对前导 token 为 `end` 一律拒绝**；模块内第二条函数声明的前导 token 正是上一条的 `end` ⇒ 解析失败 ⇒ `:22079` 返回 **`ERR:E-SH-IR-CALL-TARGET`**。

## 4. 两个具名缺陷

**D1（`function_declaration_index` 跨函数边界失明）** — `selfhost/parser.sico:2091` 的 `is_declaration_start` 把 `end` 判为「非声明起点」。这是为了排除 `end function` / `end if` / `end match` 中的同名 token，但**同时排除了所有第二条及以后的函数声明**。`function_declaration_ordinal`（`:2097`）复制了同一逻辑，故 ordinal 与 index 两处都要改。正确判据应是「前导 token 不是 `if`/`match`/`while`/`function`/`function` 的结束关键字与 `end` **本身**的组合」，即排除 `end function`/`end if`/`end match`/`end while`/`end enum`/`end record` 的 `function` 词，而不是排除一切 `end`。

**D2（`I64.literal`/`U64.literal` 不在 `let` 臂词汇表）** — `straight_environment_function_ir` 的 `let` 臂不认识 `<Type>.literal`。这是 W3-b 语料最常见的 `let` 形态（`recursion-unbounded.sico`、`script-word-count.sico`、`script-json-filter.sico` 均含）。

## 4a. 实际病灶（2026-11-26 修正）

上一版 §3/§4 的 `is_declaration_start` 假设**被实证否决**：`bare-ret-call`（无 `let`，2579 B）与 `let-call` 的对照表明——`let` 一出现即走 `straight_environment_function_ir`（`body_statement_count>0`），而该函数的 **return 臂**把 `ok`/`error` Result 构造子当作用户函数，`function_declaration_index(words,"ok")` 返回 `words_len` ⇒ `ERR:E-SH-IR-CALL-TARGET`。真实病灶是两个具名缺陷：

- **D1'（return 臂缺 `ok`/`error` 分派）** — `straight_environment_function_ir` return 臂（`:22329`）没有 `general_while_function_ir` 已有的 `gw_rhs_ok_arm`/`gw_rhs_error_arm` 分派（`:7900`/`:7913`），故 `ok(...)` 被误判为用户调用。修复：在 return 臂用户调用路径前插入 `ok`/`error` 分派，复用 `gw_rhs_ok_arm`/`gw_rhs_error_arm`，置 `sef_return_host_done=1` 短路用户调用路径。
- **D2'（let 臂缺 `<Type>.literal`）** — let 臂通用分支调 `fixed_op_name("literal")` 返回 `""` ⇒ `ERR:E-SH-IR-EXPRESSION`。修复：在通用分支前插入 `<Type>.literal` 臂（复用 `fixed_literal_const_instruction`），并在通用分支加 `sico.text.length(sef_instruction)==0` 守卫。

另有一处**语法缺陷**：D1/D2 首次实现时 return/let 臂的 `if`/`end if` 嵌套失衡，导致 `MissingBlockClose(If)`（oracle `sico check` 检出）；已补 `end if` 修正。oracle `check`/`outline` 均只报告 benign 模块根消息 `E8010`，进程 **EXIT=1**（不是语法/静态语义通过）。

## 5. 验证与诚实收窄

- **oracle `sico check selfhost/parser.sico`：EXIT=1**，唯一输出为 benign 模块根消息 `E8010`（入口文件是程序根、未声明 module）；`sico outline` 同为 EXIT=1 + E8010。该检查只说明未报告语法/静态语义错误，**不是 exit 0 的完整通过**；oracle 为 Rust 前端（永久 oracle），与 guest 发射路径无关。
- **未跑差分测试**：重建被磁盘 100% 满（D: 91 MB 空闲，根 `target/` 67 GB gitignored）阻塞（LNK1318/LNK1201 PDB 链接失败）。修复语义正确性需重建后跑 `sico_compiler_lowers_second_function_call_across_end_function_byte_exactly` / `sico_compiler_lowers_literal_let_binding_byte_exactly` / `sico_compiler_lowers_recursion_unbounded_corpus_entry_byte_exactly`。
- **本片没有把 `CALL-TARGET` 家族的 7 条翻绿**，也没有改 W3-b 严格口径（仍 0/42）。
- **D1' 的修复会改变含 `ok`/`error` return 的函数发射** ⇒ 任何实现片必须先跑完整账本重冻结，否则 `sico_compiler_reproduces_the_frozen_match_site_ledger` 与 `every_match_site_is_measured_on_the_component_axis` 会先于行为变化而红（STEP-0646/0656 已有两例先例）。

## 6. 快照

- HEAD：`2e2c4d48eebb47556aa6b7717a19fbb0ac1b0b59`；
- `selfhost/parser.sico` SHA-256：`e3760126ea1be7b251e21796ed7e7f1ceed0dec6f0e051616bfdf7eee2f5a932`（本片已改：D1' + D2' + 语法修正）；
- `selfhost/codegen.sico` SHA-256：`2db4fc83bc2427e92577682e5eb16b7ec610233fdfa9750b2305803d3b9b5a2e`（本片未改）。

下一 concrete action：**先解决磁盘**（根 `target/` 67 GB gitignored 可删，待 owner 决定），再重建 runner 并跑三条差分测试转绿，然后重冻结 463 站账本（`python tools/census-m22-match-sites.py --update`）。**未 commit/push。**

## 7. 后续验证订正（2026-11-27，STEP-0658）

磁盘阻塞已由 owner 授权删除根 `target/` 解除；三条差分及后续零参数 pack 回归已跑通，完整 parser 逐字节通过。117 个真实闭包组全量实测后，账本已从旧快照重冻结为 **473 站 / pending=0**。W3-b 最新全量仍为严格 **0/42**。本节旧“待跑”表述是当时状态，当前验证以 STEP-0658 为准；历史源码哈希不改写。