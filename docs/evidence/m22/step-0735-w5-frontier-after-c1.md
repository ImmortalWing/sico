# STEP-0735 — M22：W5 前沿复探（C1 合并后）——前沿判据表对账 + 九源整文件 pin + 下一有界目标

日期：2026-12-16。任务：M34（分支 `feat/w5-frontier-reprobe-m22-w5-frontier-afte`，worktree `wt-34`，复探基础 `f6475f8`）。承接 M21 STEP-0724（C1 限定兄弟模块调用目标解析）与 M19 STEP-0722（C1 = REAL GAP 裁决）。本轮为**测量步**：以 MSVC 重建 `sico-cli` + `sico-runner`，重跑 `tools/probe-m22-frontend-frontier.ps1`（71 例）并把其记录表（STEP-0536 定格）对账到实测；重跑覆盖九源的整文件 pin；记录当前前沿阻塞器与下一有界攻击切片。**未翻任何门，M22 overall 仍 NO-GO；未动门值、账本、冻结语料，未攻击任何新形状。**

## 1. 探针运行（命令与退出码）

工具链：`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`（VS 18 Community / MSVC 14.52.37025），根 workspace 与 `runner/sico-runner/` 独立 workspace 均按此构建。

```
# 重建两个探针二进制（均在本 worktree 的 target/ 下）
cargo build -p sico-cli                                # root workspace，exit 0，1m19s
cargo build --manifest-path runner/sico-runner/Cargo.toml --bins   # runner workspace，exit 0，4m35s

# 前沿探针（powershell 5.1；本机无 pwsh）
powershell -NoProfile -ExecutionPolicy Bypass -File tools/probe-m22-frontend-frontier.ps1
```

**首次运行（run 1）**：`FRONTIER_MOVED count=6`，**exit 1**（71 例：`lowered` 61 / `refused` 10 / `failed` 0）。6 例较记录表（STEP-0536）前移，全部为**前端拓宽**方向（5 例由「类型化拒绝」→ `lowered`，1 例由 `CONSTRUCT-VALUE` → `CONSTRUCT-FIELD`）。判定表见 §2。

**对账后二次运行（run 2，记录表已更新为实测）**：`FRONTIER_UNCHANGED`，**exit 0**（见 §7）。

## 2. 判定表（71 例，本轮实测；「变化」= 较 STEP-0536 记录表）

| 探针用例 | 本轮判定 | 变化 |
|---|---|---|
| `scalar-identity` | lowered | — |
| `record-declaration` | lowered | — |
| `record-parameter-projection` | lowered | — |
| `record-parameter-projection-missing-record` | refused:ERR:E-SH-IR-EXPRESSION | — |
| `record-parameter-projection-unknown-field` | refused:ERR:E-SH-IR-EXPRESSION | — |
| `record-parameter-projection-generic-record` | lowered | — |
| `named-record-return-type` | lowered | — |
| `named-record-return-type-undeclared` | refused:ERR:E-SH-IR-PARAMETER-TYPE | — |
| `named-record-return-type-statements` | lowered | MOVED（原 `refused:ERR:E-SH-IR-RETURN-TYPE`） |
| `record-construct` | lowered | — |
| `record-construct-unknown-field` | refused:ERR:E-SH-IR-CONSTRUCT-FIELD | — |
| `record-construct-unsupported-value` | refused:ERR:E-SH-IR-CONSTRUCT-FIELD | MOVED（原 `refused:ERR:E-SH-IR-CONSTRUCT-VALUE`） |
| `result-variant-return` | lowered | — |
| `result-variant-payload-type-mismatch` | refused:ERR:E-SH-IR-VARIANT-TYPE | — |
| `result-variant-unsupported-payload` | refused:ERR:E-SH-IR-VARIANT-PAYLOAD | — |
| `result-variant-undeclared-result-type` | refused:ERR:E-SH-IR-CALL-TARGET | — |
| `option-variant-return` | refused:ERR:E-SH-IR-CALL-TARGET | — |
| `user-call-in-return-position` | lowered | — |
| `user-call-in-let-binding` | lowered | — |
| `host-call-in-return-position` | lowered | — |
| `host-call-in-straight-line-body` | lowered | — |
| `host-call-in-let-binding` | lowered | — |
| `text-concat-in-let-binding` | lowered | — |
| `text-concat-in-return-position` | lowered | — |
| `text-concat-with-literal-operands` | lowered | — |
| `text-concat-with-a-mixed-operand-pair` | lowered | — |
| `text-concat-with-a-user-call-operand` | lowered | — |
| `text-concat-with-a-user-call-operand-first` | lowered | — |
| `text-concat-with-a-nested-user-call-operand` | lowered | — |
| `text-concat-with-a-two-argument-user-call-operand` | lowered | — |
| `text-concat-with-a-u64-literal-argument-call-operand` | lowered | — |
| `text-concat-with-a-nested-call-argument-operand` | lowered | — |
| `text-concat-with-a-zero-argument-nested-call-operand` | lowered | — |
| `text-concat-inside-an-if-block` | lowered | — |
| `text-concat-with-a-mixed-operand-pair-and-a-statement` | lowered | — |
| `text-concat-with-a-nested-host-call-and-a-statement` | lowered | — |
| `text-concat-with-an-escaped-literal-operand` | lowered | — |
| `text-concat-with-a-nul-escaped-literal-operand` | lowered | — |
| `text-concat-with-an-empty-literal-operand` | lowered | — |
| `text-concat-in-return-position-with-a-statement` | lowered | — |
| `text-length-in-an-if-condition` | lowered | — |
| `text-length-in-a-while-condition` | lowered | — |
| `text-length-inside-an-if-block` | lowered | — |
| `text-length-in-a-let-binding` | lowered | — |
| `text-length-in-a-set-position` | lowered | — |
| `text-length-in-a-return-position` | lowered | — |
| `text-length-with-a-literal-argument` | lowered | — |
| `text-length-over-a-local-binding` | lowered | — |
| `text-length-over-a-nested-call-argument` | lowered | — |
| `text-length-over-a-nested-call-argument-in-a-return-position` | lowered | — |
| `text-length-over-a-nested-user-call-argument` | lowered | — |
| `text-length-over-a-nested-host-call-argument-in-a-let-binding` | lowered | — |
| `text-length-over-a-nested-call-argument-in-a-set-position` | lowered | — |
| `text-length-over-a-local-binding-in-a-set-position` | lowered | — |
| `text-length-over-a-local-binding-in-an-if-condition` | lowered | — |
| `text-length-over-a-local-binding-in-an-if-condition-in-a-cell-function` | lowered | — |
| `text-length-on-the-right-of-a-less-than-condition` | lowered | — |
| `text-length-on-the-right-of-an-equal-condition` | lowered | — |
| `text-length-over-a-local-binding-in-a-return-position` | lowered | — |
| `text-length-over-a-local-binding-in-a-return-position-in-a-cell-function` | lowered | — |
| `text-length-in-a-real-s-function` | lowered | — |
| `text-length-as-an-operator-operand` | lowered | MOVED（原 `refused:ERR:E-SH-IR-CALL-ARITY`） |
| `text-length-as-an-operator-operand-in-a-match-head` | lowered | MOVED（原 `refused:ERR:E-SH-IR-CALL-ARGUMENT`） |
| `text-length-as-a-match-head-operand-in-a-one-parameter-function` | lowered | MOVED（原 `refused:ERR:E-SH-IR-CALL-ARGUMENT`） |
| `match-checked-add-in-a-two-parameter-function` | lowered | — |
| `match-checked-add-in-a-one-parameter-function` | lowered | — |
| `match-list-get-generic` | lowered | — |
| `match-checked-add-in-a-three-parameter-function` | lowered | — |
| `match-checked-sub` | refused:ERR:E-SH-IR-CALL-TARGET | — |
| `match-bytes-slice` | lowered | MOVED（原 `refused:ERR:E-SH-IR-STATEMENT`） |
| `script-profile-run` | lowered | — |

**合计**：71 例 = `lowered` 61 + `refused` 10；较 STEP-0536 记录表前移 6 例，回退 0 例。判定分布与「记录表对账后二次运行 exit 0」一致（§7）。

## 3. 对账：6 例前移逐条判读（是否预期）

**前提**：STEP-0719 是**零产品源改动**的测量步（定位 `cg_b_string`），不可能改变任何探针判定；STEP-0724 只改 `selfhost/parser.sico` 的 `module_qualified_declaration_index` + `construct_user_call_parts` 限定分支，而 6 例的源码**均不含限定调用**（`callee.fn(...)`），其解析路径不经限定分支 → **STEP-0724 对 6 例惰性**。故 6 例前移**不是** STEP-0724/STEP-0719 所致，而是 STEP-0537~0723 之间合并的 **W5 前端片**（一次一扇门）对相应形状的闭合——方向全部为「前端拓宽」（更少拒绝），与 W5 最小自编译的推进方向一致，**非回归、非静默回退**。逐条：

| 用例 | 旧判定 → 新判定 | 闭合步证据（可执行 pin） |
|---|---|---|
| `named-record-return-type-statements` | `RETURN-TYPE` → `lowered` | `sico_compiler_lowers_named_record_return_with_supported_statements_byte_exactly`（`selfhost_compiler.rs`，随 W3-b CFG 投影工作落地，`6f944ec`）——同测试 `sico_compiler_refuses_named_record_return_types_with_a_typed_identity` 仍钉住类型不匹配形状的 `RETURN-TYPE` 拒绝，故拒绝身份未消失、只对「受支持语句」形状放宽 |
| `record-construct-unsupported-value` | `CONSTRUCT-VALUE` → `CONSTRUCT-FIELD` | 构造字段值支持拓宽（`sico.text.encode("x")` 现可在构造字段降级；STEP-0619 `84060c1` 闭合构造字段-值缺口）。同用例现仅提供 `stdout` 字段、缺 `stderr`/`exit_code` → 落到与 `record-construct-unknown-field` 相同的 `CONSTRUCT-FIELD`。`sico_compiler_refuses_unresolved_record_constructs_with_a_typed_identity` 注释确认 `sico.text.encode("x")` 已不再作为值窄化见证 |
| `text-length-as-an-operator-operand` | `CALL-ARITY` → `lowered` | `the_t2_g3_operator_operand_gap_is_measured_and_attributed`（`selfhost_compiler.rs`，`6801dfd` STEP-0640~0642 批）——`U64.shr(sico.text.length(x), …)` let/return/match-head 三形字节精确对 oracle |
| `text-length-as-an-operator-operand-in-a-match-head` | `CALL-ARGUMENT` → `lowered` | 同上（match-head 形，`3860` B pin）；`the_t2_match_head_sites_keep_their_measured_refusal_identities` 现断言 `hex_text_bytes`/`positive_sleb_length` 降级 + 字节精确 |
| `text-length-as-a-match-head-operand-in-a-one-parameter-function` | `CALL-ARGUMENT` → `lowered` | 同上（一参数形 = 真实 S 站 `hex_text_bytes`，STEP-0536 M-g1 拆门后同形） |
| `match-bytes-slice` | `STATEMENT` → `lowered` | `the_match_construct_truth_is_measured_and_pinned` 的 `bytes-slice` 条目（`selfhost_compiler.rs`，`4609` B pin）——`match sico.bytes.slice(...)` + `set` 臂降级 + 字节精确 |

**诚实判读**：6 例全部是「已钉字节精确的降级」或「拒绝身份细化（仍为类型化拒绝）」，无任何一例是「静默解析到错误目标」或「拒绝消失为 malformed 输出」。记录表（`tools/probe-m22-frontend-frontier.ps1` 的 `Expected`）已按本轮实测对账（含逐条 `# STEP-0735` 注释），二次运行确认 `FRONTIER_UNCHANGED`。

## 4. 九源整文件 pin（覆盖 `selfhost/` 全部 9 源）+ 前沿阻塞器

命令（MSVC，`runner/sico-runner/` 独立 workspace）：

```
# 8 条整文件 pin（按名过滤；8 passed; 0 failed，14.02s）
cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1
# parser.sico 的 arena guard（整文件走查 byte-exact；1 passed，103.43s）
cargo test --test selfhost_compiler sico_guest_arena_accommodates_full_parser_selfhost_input -- --exact --test-threads=1
```

| 源 | pin 门 / 结果 | 首个残余拒绝单元（`selfhost_compiler.rs` 注释 + STEP-0724 §4.2 记录） |
|---|---|---|
| `compiler_lexer.sico` | **byte-exact（exit 0）** | 无 |
| `formatter.sico` | **byte-exact（exit 0）** | 无 |
| `parser.sico` | **byte-exact（arena guard，exit 0）** | 无 |
| `compiler.sico` | `ERR:E-SH-IR-CALL-TARGET` | 限定兄弟调用 `compiler_parser.lossless_tokens(...)`（成员不在编译集内）→ `CALL-TARGET` |
| `compiler_parser.sico` | `ERR:E-SH-IR-EXPRESSION` | `lossless_tokens`（:5-8）返回位门 |
| `compiler_semantics.sico` | `ERR:E-SH-IR-CALL-TARGET` | `count_byte`（:195-206）/ `has_field_label`（:208-224）`compiler_parser.*` 限定调用 |
| `checker.sico` | `ERR:E-SH-IR-CALL-TARGET` | `main`（:28-42）`compiler_lexer.has_error(...)` |
| `parser_driver.sico` | `ERR:E-SH-IR-GWPACK-OTHER` | `main`（:33-49） |
| `codegen.sico` | `ERR:E-SH-IR-CALL-ARGUMENT` | **`cg_stream_alias_section_hex`（`selfhost/codegen.sico:279`，触发集 {279,283}）——嵌套 `sico.list.length(entries)` 在调用实参位** |

**前沿阻塞器**：`codegen.sico` 整文件 pin 的 `ERR:E-SH-IR-CALL-ARGUMENT`，首触发单元 = `selfhost/codegen.sico:279`（`cg_stream_alias_section_hex` 的 `cg_section_hex(U64.literal(6), sico.text.concat(cg_leb_hex(sico.list.length(entries)), sico.text.join(entries, "")))`）。精确身份：**`ERR:E-SH-IR-CALL-ARGUMENT`**；形状 = 宿主调用（`sico.list.length`）作为用户调用（`cg_leb_hex`）实参、再作外层宿主调用（`sico.text.concat`）实参——即 STEP-0721 的 fail-closed 守卫「嵌套实参降级失败则传播拒绝」命中的形状。注：pin 断言的是**拒绝类型**（`RUN 断言 message == "ERR:E-SH-IR-CALL-ARGUMENT"`），非行号；行号 `:279` 来自 STEP-0724 §4.2 对 M14 合并后走查的记录（本轮 grep 复核 `:279`/`:283` 为源顺序上最先的两个同形嵌套实参位）。

**模块集驱动（Phase 2）是闭包级阻塞器**：STEP-0724 §6 已明确未做；两模块输入仍 `ERR:E-SH-IR-MODULE`（STEP-0722 探针 A 仍成立），故四个 C1 pin（`compiler.sico`/`checker.sico`/`compiler_parser.sico`/`parser_driver.sico`）不因 C1 修复而转绿——它们的拒绝是「被调成员不在单文件编译集内」的 harness 形态，需 Phase 2（模块集驱动）正面处理，**不是**单形状切片能闭合的。STEP-0724 §4.2 结论不变：8 条整文件 pin 门与退出码逐字未变（本轮 8/8 pass 复证）。

## 5. 下一有界攻击切片（含出口测试）

**切片（路线 A，一次一扇门）**：W5-18b 续——闭合 `codegen.sico:279` 的**嵌套实参值表达式**形状：让 `sico.list.length(entries)`（宿主调用）作为 `cg_leb_hex(...)` 的实参先降为值 cell 再喂给外层构造，使 `cg_stream_alias_section_hex`（与同形 `cg_canonical_section_hex:283`）降级。前置：STEP-0721 已把该形状的失败传播为类型化拒绝（fail-closed），其被搁置的「值表达式臂」因**破坏 parser arena guard** 而未落地——本切片须先定位该破坏的**源范围根因**（STEP-0721 注释：需自有 source-range 根因，非最小模块可复现）。

**出口测试**：
- `cargo test --test selfhost_compiler sico_compiler_lowers_full_codegen_sico_byte_exactly -- --exact --nocapture`（MSVC）——codegen.sico 整文件走查越过 `cg_stream_alias_section_hex`（pin 断言随新前沿更新，或整文件 byte-exact）。
- 硬约束（同时满足）：`sico_guest_arena_accommodates_full_parser_selfhost_input` **ok**（parser.sico 整文件 byte-exact，不得破坏）；`selfhost_local_bounds`：`parser.control_while_function_ir` **≤ 256**（当前 248/256，零新增 local）。
- 同形状后续站点：`codegen.sico:283`（`cg_canonical_section_hex` 同形）须一并转绿，否则整文件 pin 消息不变。

**闭包级阻塞器（非本切片）**：Phase 2 模块集驱动（`ERR:E-SH-IR-MODULE`，STEP-0722 §5(c) 单一大前端工作项）——需在 `compiler.sico` main 加多模块分支 + `parser.sico` 模块感知声明索引与多源 `scalar_ir`，属大工作项，本轮不攻击。

## 6. 未跑与诚实判读

- **未跑**：`tools/verify.ps1`（-Scope docs/match）——其 `repoRoot` 硬编码主检出，在 worktree 内会测错树（tower 轮纪律）；文档契约验证改由 `git diff --check` + 本证据 + 二次探针 exit 0 承担（见 §7）。
- **未跑**：M22 全量出口电池与独立 CI（dev-tier 绿灯≠出口证据；出口证据须独立 CI 裁决 + 门复审）。
- **未跑**：`sico_compiler_reproduces_the_frozen_match_site_ledger`（M26 拥有的账本新鲜度；STEP-0724 §6 已载 `LEDGER_STALE sites=546 reasons=1429`，本轮零账本 diff 不改变其状态）。
- **未触碰**：门值（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO；overall NO-GO）、账本基线（546 站 / 136 组，`epoch=sico-m22-match-harness-v1`）、冻结语料（`selfhost/corpus-v0.json` + `selfhost/corpus-w1/`，DIVERGENCE_WAIVER = 0）、`selfhost/` 产品源、`docs/ledger/**`（仅追加一行流水账，不重冻结）。
- **记录表对账范围**：仅更新 `tools/probe-m22-frontend-frontier.ps1` 的 6 例 `Expected`（+ 逐条 `# STEP-0735` 注释 + 头注），无其他探针语义改动；探针退出码语义不变（0 = 前沿未变 / 1 = 前沿移动）。

## 7. 验证（2026-12-16，本 worktree，全部实证）

| 命令 | 结果 |
|---|---|
| `cargo build -p sico-cli`（root，MSVC） | exit 0（1m19s） |
| `cargo build --manifest-path runner/sico-runner/Cargo.toml --bins` | exit 0（4m35s） |
| 探针 run 1（记录表未对账） | `FRONTIER_MOVED count=6`，exit 1 |
| 探针 run 2（记录表已对账） | `FRONTIER_UNCHANGED`，exit 0 |
| `cargo test --test selfhost_compiler sico_compiler_lowers_full_` | **8 passed; 0 failed**（14.02s） |
| `cargo test --test selfhost_compiler sico_guest_arena_accommodates_full_parser_selfhost_input` | **1 passed**（103.43s） |
| `git diff --check` | OK |
| 探针脚本 PowerShell 语法解析 | PARSE_OK |

分支：`feat/w5-frontier-reprobe-m22-w5-frontier-afte`（worktree `wt-34`，base `dev` `f6475f8`），未 push。
