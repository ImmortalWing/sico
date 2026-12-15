# STEP-0724 — M22：C1 限定兄弟模块调用目标解析（前端修复，非翻门）

日期：2026-12-15。任务：M21（分支 `feat/m22-qualify-sibling-module-call-targets`，worktree `wt-21`，dev base `c215007`）。承接 M19 STEP-0722 C1 裁决（REAL GAP）与 M20 路线成本裁决（C1 为主导残余拒绝形状，107 站）。本轮把 C1 缺口从「不可解析」**收窄为一个类型化拒绝**：guest 前端的声明索引模块限定化（裸名键 + `模块.成员` 键）与调用目标解析把 `callee.fn(...)` 解析到限定键，未解析者保持 `ERR:E-SH-IR-CALL-TARGET`。**没有关闭任何门，M22 overall 仍 NO-GO；STEP 前沿编号不推进（仍为 STEP-0722，合并 `8c1a6b2`）**。

## 1. 修复面（Phase 1）

### 1.1 改动前（M19 静态结论 + STEP-0722 探针复现）

- `selfhost/parser.sico:2416` `function_declaration_index(words, target)` 只按**裸名**索引：`if is_word(word_at(words, find_name_idx), target)`，因此 `callee.fn` 的调用点 `word_at(words, expr_first)` = `callee`，永远查不到名为 `callee` 的函数。
- `selfhost/parser.sico:14721` `construct_user_call_parts`：`cuc_callee_idx = function_declaration_index(words, word_at(words, expr_first))` → 未命中 → `return "ERR:E-SH-IR-CALL-TARGET"`。
- `cuc_open = next_index(expr_first, expr_end)` 假定 `(` 紧跟调用名之后；限定形态 `callee.fn(...)` 的 `(` 在**成员名之后**，即使目标解析成功，形态门也会落到 `ERR:E-SH-IR-CALL-SHAPE`。

### 1.2 改动后（两处，均在 parser.sico）

**(a) 新增 `module_qualified_declaration_index`（`selfhost/parser.sico:2438`，紧随 `function_declaration_index`）。**
模块限定键的解析入口，只做两件事：

1. **导入门（typed gate，非静默回退）**：扫描源码级 `use Q . m` 导入行（`use`、`Q`、`.`、`m` 四个词），要求 qualifier 与 member 逐词相等；找不到即 `return words_len`（未解析），使 `callee.fn` 与 `nosuchmodule.fn` 都保持 `ERR:E-SH-IR-CALL-TARGET`。
2. **成员裸键回落**：门通过后 `return function_declaration_index(words, word_at(words, member_idx))` —— 复用既有裸名索引（递归深度恰为 1：成员名不含 `.`）。门通过而成员未声明时 `function_declaration_index` 返回 `words_len` → 仍 `CALL-TARGET`（不是静默解析到别的 `fn`）。

`(a)` 只使用 `function_declaration_index` 原本就用的构造（`while` / `if is_word` / `if U64.less_than` / `U64.equal` / `set` / `return` / `next_index` / `word_at` / `sico.list.length`），并**复用**已证明可降级的裸名索引，避免新增任何新构造。

**(b) `construct_user_call_parts`（`selfhost/parser.sico:14752`）：限定形态检测与目标解析。**

```
let cuc_second = next_index(expr_first, expr_end)
let cuc_open   = next_index(expr_first, expr_end)      # 裸形态默认
if is_word(word_at(words, cuc_second), "."):
  let cuc_member_idx = next_index(cuc_second, expr_end)
  set cuc_callee_idx = module_qualified_declaration_index(words, expr_first, cuc_member_idx)
  set cuc_open       = next_index(cuc_member_idx, expr_end)   # `(` 在成员名之后
end if
```

- **裸形态行为不变**：`cuc_second` 指向 `(`，`is_word(..., ".")` 为假，跳过限定分支；`cuc_open`、`cuc_callee_idx` 与改动前逐字相同，`CALL-TARGET` 门、`CALL-SHAPE` 门、实参序与类型一律不动。
- **限定形态**：`cuc_callee_idx` 改为限定键解析结果；`cuc_open` 指向成员名之后的 `(`；`cuc_name_offset = word_span_offset(..., expr_first)` 仍从 qualifier `callee` 起算，`cuc_range_end = cuc_close_offset + 1` 到 `)` 之后 —— 与 Rust oracle 的 `token_range(tokens)`（`crates/sico-ir/src/lower/expr.rs:487`，`callee = join_path(&tokens[..open])`，span 覆盖整个调用）同一起止。
- 参数重排：无。`argument_instructions` / `argument_values_at` / `declared_return_kind` / `function_declaration_ordinal` 全部继续吃 `cuc_callee_idx`（现指向成员的 `function` 名索引）。

### 1.3 为什么不给 `function_declaration_index` 本身加限定分支

首次尝试在 `function_declaration_index` 内直接处理 `目标.成员` 字符串键，需要使用 `sico.text.contains` / `sico.text.char_at` 这两个构造做「是否含 `.`」与「切分成员」。实测 arena guard 的 55 函数组合立刻类型化拒绝：

```
the 55-function composition must lower without exhausting the arena:
Domain { code: "invalid-input", message: "ERR:E-SH-IR-SCICOND" }
```

`sico.text.contains` 在 `selfhost/parser.sico` 全库**只被这处使用**（`grep -c` = 1），且 `sico.text.char_at` 全库只作为嵌套实参构造出现（`:22242`），**从未**作为 `match` 主体降级过；`gw_condition_packed`（`:22882`，SCICOND 出处）不识别这两个条件形态。故改为**新增只吃已证明构造的辅助函数**（见 1.2(a)），`function_declaration_index` 逐字还原（`git diff` 确认该函数零 diff）。

## 2. Phase 0 — 局部余量测量（改码前，命令与数字）

测量命令（MSVC `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`，`runner/sico-runner/` 独立 workspace，与 M22 证据一贯使用的 `selfhost_local_bounds` 同一测量）：

```
cargo test --test selfhost_local_bounds -- --nocapture --test-threads=1
```

实测输出：

```
test selfhost_link_unit_stays_inside_ir_verifier_limits ... busiest function: parser.control_while_function_ir at 248 locals (limit 256), headroom 8
  parser.control_while_function_ir: 248 locals
  parser.general_while_function_ir: 244 locals
  parser.scalar_ir: 245 locals
  parser.straight_cell_function_ir: 235 locals
  parser.checked_arithmetic_set_match_ir: 218 locals
ok
```

| 函数 | 改码前 | 改码后 | 备注 |
|---|---|---|---|
| `control_while_function_ir` | **248/256** | **248/256** | 硬约束目标；本轮**未触碰**该函数 |
| `function_declaration_index` | 5 | 5 | 逐字未改（§1.3） |
| `construct_user_call_parts` | 24 | 26 | +2（`cuc_second`、`cuc_member_idx`；`cuc_open` 原本就是局部） |
| `module_qualified_declaration_index` | — | 6 | 新增 |

**结论：C1 修复可在 `control_while_function_ir` 零新增局部的情况下完成。** 该函数不是调用目标解析的路径（解析在 `construct_user_call_parts` 与其调用的辅助函数里），248 未变。

## 3. 硬约束核算（三条，逐条给出证据）

1. **`control_while_function_ir` 零新增局部**：改码前后同为 **248/256**，headroom 8 未变（§2 表格 + 新增测试 `c1_frontend_busiest_function_stays_under_local_ceiling` 断言 `busiest_name == "parser.control_while_function_ir"` 且 `busiest_locals == 248`）。256 上限未上调。
2. **parser.sico 字节精确**：arena guard `sico_guest_arena_accommodates_full_parser_selfhost_input` —— 见 §4。
3. **未触碰 M26/M14 范围**：`runner/sico-runner/tests/selfhost_compiler.rs`、`docs/ledger/**`、任何 match 账本文件零 diff（`git status --short` 确认）。

## 4. Phase 3 测试与 Phase 4 整文件 pin

### 4.1 Phase 3 测试（新文件 `runner/sico-runner/tests/selfhost_module_qualification.rs`）

命令（MSVC）：

```
cargo test --test selfhost_module_qualification -- --nocapture --test-threads=1
```

结果：**4 passed; 0 failed**（`c1_qualified_sibling_module_call_lowers`、`c1_unqualified_declared_call_still_lowers`、`c1_unresolvable_qualifier_is_stable_typed_refusal`、`c1_frontend_busiest_function_stays_under_local_ceiling`），9.26s。

- **(a) 限定兄弟模块调用现在可降级**：`use callee.fn` + `function fn` + `callee.fn(I64.literal(1))` → exit 0，非空 IR。此前（STEP-0722）同输入为 `ERR:E-SH-IR-CALL-TARGET`。
- **(b) 非限定声明调用仍可降级**：同输入 `fn(I64.literal(1))` → exit 0，非空 IR（回归守卫，STEP-0722 对照不变）。
- **(c) 未解析限定符仍是稳定类型化拒绝**：两个变体（`nosuchmodule.fn` 无导入行；`callee.fn` 有导入行但成员未声明）都断言 `RunOutcome::Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-TARGET" }` —— 门不变、无静默裸名回退。注：`RunOutcome::Domain` 在 harness 内是 `code`/`message` 两字段，无独立 span 字段；「带 span」体现在调用点的 `range.start/end`（见 §4.3 的 IR 输出，`callee` 起始 579 / `)` 后 604），而门消息字符串本身不含 span（与既有 pin 契约一致，门是稳定契约，行号/偏移不是）。

### 4.2 Phase 4 整文件 pin（只读复跑，不改 `selfhost_compiler.rs`）

命令（MSVC，`selfhost_compiler` 整文件 pin 集）：

```
cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --nocapture --test-threads=1
```

结果：**8 passed; 0 failed**，9.20s。每个文件的退出码与首个残余拒绝单元：

| 文件（pin 源） | 断言门（`selfhost_compiler.rs`） | 实测 | 首个残余拒绝单元 |
|---|---|---|---|
| `compiler.sico`（raw 全源） | `ERR:E-SH-IR-CALL-TARGET` | **同断言，pass** | 限定兄弟调用 `compiler_parser.lossless_tokens(...)`（成员不在编译集内）→ 门通过但成员裸查失败 → `CALL-TARGET` |
| `compiler_parser.sico`（`selfhost_module_body` 剥头剥 `use`） | `ERR:E-SH-IR-EXPRESSION` | **同断言，pass** | `lossless_tokens` 位（:6）返回位门，`EXPRESSION`（在我的改动上游，未触及） |
| `compiler_semantics.sico`（剥头剥 `use`） | `ERR:E-SH-IR-CALL-TARGET` | **同断言，pass** | `has_field_label`（:208-224）`compiler_parser.*` 限定调用 → 无 `use` 行 → `CALL-TARGET` |
| `checker.sico`（raw 全源） | `ERR:E-SH-IR-CALL-TARGET` | **同断言，pass** | `compiler_lexer.has_error(...)`（:29）成员不在编译集 → `CALL-TARGET` |
| `parser.sico`（arena guard） | byte-exact（exit 0） | **同断言，pass** | 无残余拒绝（100.67s 全模块走查） |
| `codegen.sico`（剥头剥 `use`） | `ERR:E-SH-IR-CALL-ARGUMENT` | **同断言，pass** | `cg_stream_alias_section_hex`（:279，触发集 {279,283}）—— 前沿修正后（M14 合并）首个单元 |
| `compiler_lexer.sico`（剥头剥 `use`） | byte-exact（exit 0） | **同断言，pass** | 无残余拒绝 |
| `formatter.sico` | byte-exact（exit 0） | **同断言，pass** | 无残余拒绝 |

**结论：所有整文件 pin 的门与退出码逐字未变**（8/8 pass）。C1 修复不翻转任何整文件 pin —— 这符合 STEP-0722 裁决：独立模块 pin 的被调模块体不在编译集内，限定调用成员本就查不到，我的修复只改变「成员在编译集内且有导入行」的输入（§4.1(a)），对 pin 输入是惰性的。

### 4.3 M19 探针的判别器 delta（预期翻转变更，如实报告）

`runner/sico-runner/tests/selfhost_multimodule_probe.rs`（**不在本轮范围，未编辑**）：

- `c1_two_module_input_is_a_typed_refusal_not_a_module_set`：**仍 pass**（两模块输入 → `ERR:E-SH-IR-MODULE`）。
- `c1_qualified_sibling_call_is_refused_even_when_callee_is_declared`：**现 FAIL** —— 限定变体由 `ERR:E-SH-IR-CALL-TARGET`（STEP-0722 断言）变为 **exit 0 + 有效 IR**（实测 `Output(ScriptOutput { stdout: <sico.ir.v0>，exit_code: 0 })`）。这是本修复的**预期行为**：该探针的判别器断言「限定调用被拒」，而修复正是让这种调用降级。探针文件不在本轮 scope（未改），其断言已过期，需其 owner 更新（将限定变体断言改为 exit 0 + 非空 IR）。

IR 输出证实 span 与 Rust oracle 同一起止：`callee.fn(I64.literal(1))` 降级为 `{"op":"call","data":{"function":1,"arguments":[1]}}`，`range":{"start":579,"end":604}` —— start 为 `callee` 词偏移（579），end 为 `)` 之后（604），与 `token_range(tokens)`（`crates/sico-ir/src/lower/expr.rs:487`）一致。

## 5. 验证（2026-12-15，本 worktree）

- 新测试：`cargo test --test selfhost_module_qualification -- --nocapture --test-threads=1` → **4 passed; 0 failed**（MSVC，9.26s）。
- 整文件 pin：`cargo test --test selfhost_compiler sico_compiler_lowers_full_` → **8 passed; 0 failed**（9.20s）。
- arena guard：`cargo test --test selfhost_compiler sico_guest_arena_accommodates_full_parser_selfhost_input` → **ok**（100.67s；55 函数组合 + 全 parser.sico 走查 byte-exact）。
- 局部界限：`cargo test --test selfhost_local_bounds selfhost_link_unit_stays_inside_ir_verifier_limits` → **ok**（busiest = `parser.control_while_function_ir` 248/256）。
- 工具链：MSVC `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`（VS 18 Community / MSVC 14.52.37025），`runner/sico-runner/` 独立 workspace。

## 6. 未做与诚实判读

- **Phase 2（模块集驱动）未做**：`ERR:E-SH-IR-MODULE` 仍挡两模块输入（探针 A 仍 pass）。guest 前端无模块集入口（`compiler.sico:main` 只分派单 stdin 文本，`parser.scalar_ir(words, src)` 单源）；新增模块集驱动需在 `compiler.sico` main 加多模块分支 + `parser.sico` 加模块感知声明索引与多源 `scalar_ir` —— 这是 STEP-0722 §5(c) 已判定的**单一大前端工作项**，超出本轮「一次一扇门」的边界，且会实质触碰 `parser.sico`（有 `control_while_function_ir` 零局部与 arena guard byte-exact 两条硬约束，风险高于本轮窄收窄）。**保留单模块限定调用修复**，不塞假入口。
- **M19 探针判别器断言已过期**（§4.3），未编辑（不在 scope），报给 owner。
- **匹配账本非稳定 oracle**（mission note 已知）：Phase 5 `--check` 打印 `LEDGER_STALE sites=546 reasons=1429`（§7 原文）。未修账本、未重冻结（M26 拥有）。
- **未翻任何门**：M22 overall 仍 NO-GO；未把任何 C1 pin 从「类型化拒绝」改为「通过」（8/8 门与退出码逐字未变）。
- **未触碰**：`runner/sico-runner/tests/selfhost_compiler.rs`、`docs/ledger/**`、任何 match 账本、`selfhost/corpus-v0.json`、`selfhost/corpus-w1/`、`docs/STATUS.md`/`docs/ROADMAP.md`/`docs/plans/M22-compiler-self-host.md`（`git status --short` 确认仅 3 个文件有 diff：`selfhost/parser.sico`、`runner/sico-runner/tests/selfhost_module_qualification.rs`、`docs/evidence/m22/step-0724-*.md`）。
- **STEP-0724 已保留，前沿号不变**：本文件为记录号 STEP-0724；**前沿仍为 STEP-0722**（合并 `8c1a6b2`），未推进（推进前沿属 M26/owner；owner 另有指示则照办）。`validate-step-0124` 的「no STEP numbers reserved」契约不受影响（本轮未在 plan 文件登记任何 STEP 号）。

## 7. 收口数据

- 变更文件（仅提交物）：
  - `selfhost/parser.sico`（+38/-1：新增 `module_qualified_declaration_index`（:2438-2468），`construct_user_call_parts` 限定形态检测（:14752-14767））。
  - `runner/sico-runner/tests/selfhost_module_qualification.rs`（新增测试文件）。
  - `docs/evidence/m22/step-0724-c1-qualified-module-call.md`（本记录）。
- Phase 5 原始输出（match harness `--check`，`tools/verify.ps1 -Scope match`，exit 1）：
  ```
  [FAIL] match ledger freshness (offline) (exit=1, 5.6s)
  LEDGER_STALE sites=546 reasons=1429
    parser.sico:gw_intrinsic_call_packed:0:closure-digest d8c2ddf18e98
    parser.sico:gw_intrinsic_call_packed:1:closure-digest d8c2ddf18e98
    parser.sico:gw_intrinsic_call_packed:2:closure-digest d8c2ddf18e98
    parser.sico:while_call_rhs_packed:0:line
    parser.sico:while_call_rhs_packed:0:function_line
    parser.sico:while_call_rhs_packed:0:closure-digest d8c2ddf18e98
    parser.sico:while_call_rhs_packed:1:line
    parser.sico:while_call_rhs_packed:1:function_line
    parser.sico:while_call_rhs_packed:1:closure-digest d8c2ddf18e98
    parser.sico:while_call_rhs_packed:2:line
    parser.sico:while_call_rhs_packed:2:function_line
    parser.sico:while_call_rhs_packed:2:closure-digest d8c2ddf18e98
  ```
  账本计数 `sites=546`（`groups=136` 未变）；`reasons=1429` 含 `line`/`function_line`/`closure-digest`，因 parser.sico 行号与闭包摘要随本轮改动而移。**账本未移动至新冻结**，未重冻结（M26 拥有）。
- 日志/中间产物在 `%TEMP%`（组件缓存 `sico-selfhost-component-cache-v1`）与 `target/verify-logs/`，均不入库。
- 分支：`feat/m22-qualify-sibling-module-call-targets`（worktree `wt-21`，base `dev` `c215007`），未 push。