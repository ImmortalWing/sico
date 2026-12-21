# STEP-0751 — M22：M88 合入后重测九源整文件 pin —— 判决集逐位未动（3 byte-exact / 6 拒绝）

**日期**：2026-12-21。**任务**：M91（分支 `feat/m22pinremeasure-whole-file-pin-re-measur`，worktree `wt-91`，base tip `32287db` = M88 合入）。**性质**：证据维护（2026-12-18 WP4 冻结允许），零产品源改动、零门值改动。

**结论摘要**：

- **M88 对九源整文件 pin 无任何影响**：九源整文件 pin 判决集在新 tip `32287db` 上重测为 **3 byte-exact / 6 拒绝**，与 STEP-0735（`f6475f8` 定格）的权威基线**逐位相同**——没有任何一条**所测**判决移动（没有 `byte-exact → 拒绝`、没有 `拒绝 → byte-exact`；所测的 6 条拒绝身份逐位相同）。span/首拒位置不变是**结构性论证**而非实测（§3）。**pin 既未收窄也未拓宽**（§3）。
- **根因判定（关键发现）**：M88 只改了检查器里两个构造——非 `Int` 操作数的 `+`（`E2001 TYPE_MISMATCH`）与 `sico.text.replace`（`E2031 UNRESOLVED_CALL_TARGET`）。**九个 selfhost 源里，代码层面（去掉注释与字符串字面量后）`+` 运算符出现 0 次，`sico.text.replace` 调用 0 次**（§2）。故 M88 的判决变更对这九个源**惰性**：没有任何一个源因 M88 改变了 `sico check` 结果。
- **两条 pin 命令全绿**：`sico_compiler_lowers_full_`（8 条整文件 pin）**exit 0**、`8 passed; 0 failed`（15.18s）；`sico_guest_arena_accommodates_full_parser_selfhost_input`（parser.sico arena guard）**exit 0**、`1 passed; 0 failed`（127.11s）（§4）。
- **未翻任何门**：M22 overall 仍 NO-GO；门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO；未动门值、账本、冻结语料、`selfhost/parser.sico`、`selfhost/codegen.sico`、fuel/内存限额。

## 1. 口径与方法（写在运行任何测量之前）

**为什么这九个源要重测**：M88 修的两个缺陷正是 M27 dogfooding 里发现的**真实编译器不一致**——`+` 对 `Text` 通过 `sico check` 却 `sico build` 报 IR `TypeMismatch`；`sico.text.replace` 通过类型检查但脚本 codegen 不发射。selfhost 源是大型 Sico 文件，理论上可能用到任一构造，故九源整文件 pin 的判决**可能**移动。M88 的证据见 `docs/evidence/m23/step-0749-m88-text-concat-and-replace-parity.md`。

**九源整文件 pin 的构成**（与 STEP-0735 §4 一致，两条命令共 9 条）：

- 8 条 `sico_compiler_lowers_full_*`（前缀过滤）：`formatter`、`compiler_sico`、`codegen_sico`、`compiler_lexer_sico`、`compiler_parser_sico`、`compiler_semantics_sico`、`checker_sico`、`parser_driver_sico`。
- 1 条 parser.sico arena guard：`sico_guest_arena_accommodates_full_parser_selfhost_input`（整文件走查，字节精确对 Rust oracle，**非**类型化拒绝）。

`3 byte-exact / 6 拒绝` 的拆分：byte-exact = `compiler_lexer` / `formatter` / `parser`（arena guard）；拒绝 = `compiler` / `compiler_parser` / `compiler_semantics` / `checker` / `parser_driver` / `codegen`。

**方法沿用**：guest 编译器与 runner workspace 完全沿用 STEP-0745 的做法——`runner/sico-runner` 是独立 Cargo workspace，在 GNU 工具链下全量构建失败（`ring v0.17.14` 需要 `gcc.exe`），故按 STEP-0745 以 **MSVC** 工具链构建。pin 命令本身沿用 STEP-0735 §4（`cargo test --test selfhost_compiler`，`--test-threads=1`）。

**未动的判据**：`MATCH_CLOSURE_FUNCTION_LIMIT=256`、`MATCH_CLOSURE_BYTE_LIMIT=1 MiB`、燃料 1T、`memory_bytes=2560*1024*1024`、`hostcall_fuel=8<<30`、`fuel=1_000_000_000_000` 全部逐字未改（`runner/sico-runner/tests/selfhost_compiler.rs:393-402`）；冻结语料 `selfhost/corpus-v0.json`（235 条）+ `selfhost/corpus-w1/`（DIVERGENCE_WAIVER = 0）未触碰。

## 2. 构造面静态扫描（关键发现，写在运行测量之前）

**目的**：M88 只可能通过「源里真的用了它」这条路径移动 pin 判决，故先静态核对两个构造在九源里的出现次数，再运行测量。

**扫描方法（可复现）**：扫描器已随本步提交为 `docs/evidence/m22/step-0751-scan-selfhost-constructs.py`，在仓库根运行 `python docs/evidence/m22/step-0751-scan-selfhost-constructs.py`（stdlib only，确定性）即可复现下述清单。它逐字符遍历每个 `selfhost/*.sico`，**跳过 `//` 行注释与 `"…"` 字符串字面量**（含 `\` 转义），只统计真正进入词法流的 `+`；`sico.text.replace` 用精确标识符匹配；另附注释内 ` + ` 与 `I64.literal(-1)` 的计数供核对（§6）。

| 构造（M88 改动的面） | 九源代码层面出现次数 |
|---|---|
| `+`（二元加法运算符，进入词法流的） | **0** |
| `sico.text.replace` | **0** |

**注释/字符串内的命中（非代码，核对用）**：代码层面 `+` 为 0，但 ` + ` 在注释内出现 **19 次 / 12 行**（`codegen.sico` 10 行 / 17 次，`parser.sico` 2 行 / 2 次），注释内 `+` 字符合计 **29** 个；`I64.literal(-1)`（负字面量符号，非二元 `-`）合计 **37** 个（`compiler_lexer` 9、`formatter` 7、`compiler_parser` 4、`compiler_semantics` 15、`parser` 2）。**唯一进入词法流的 `+` 形似命中**是 `selfhost/parser.sico:31745` 的 `if is_word(word_at(words, infix_operator_idx), "+"):`——它是**字符串字面量** `"+"`（作词法分类表被比较的操作数），不是二元加法表达式。故九源**不含任何 `+` 运算**。

**判读**：M88 的 `+` 分支只在「两个操作数都非 unknown 且至少一个不是 `Int`」时新增 `E2001`；`sico.text.replace` 只在检查器 stdlib 签名表删除后落 `E2031`。两个触发条件在九源里**都不成立**，故 `analyze_with_interfaces`（`lower_core` 的前置语义分析，`crates/sico-ir/src/lower.rs:293-296`）对这九个源**不产生任何新增诊断**，oracle 侧与 guest 侧都不变。这一静态判定与 §4 的实测结果一致。

## 3. 判决移动判读：无任何移动

| 源 | pin 测试 | STEP-0735 基线（`f6475f8`） | 本步重测（`32287db`） | 移动 |
|---|---|---|---|---|
| `compiler_lexer.sico` | `sico_compiler_lowers_full_compiler_lexer_sico_byte_exactly` | byte-exact | **byte-exact**（exit 0） | 无 |
| `formatter.sico` | `sico_compiler_lowers_full_formatter_byte_exactly` | byte-exact | **byte-exact**（exit 0） | 无 |
| `parser.sico` | `sico_guest_arena_accommodates_full_parser_selfhost_input` | byte-exact（arena guard） | **byte-exact**（exit 0） | 无 |
| `compiler.sico` | `sico_compiler_lowers_full_compiler_sico_byte_exactly` | `ERR:E-SH-IR-CALL-TARGET` | **`ERR:E-SH-IR-CALL-TARGET`**（exit 0） | 无 |
| `compiler_parser.sico` | `sico_compiler_lowers_full_compiler_parser_sico_byte_exactly` | `ERR:E-SH-IR-EXPRESSION` | **`ERR:E-SH-IR-EXPRESSION`**（exit 0） | 无 |
| `compiler_semantics.sico` | `sico_compiler_lowers_full_compiler_semantics_sico_byte_exactly` | `ERR:E-SH-IR-CALL-TARGET` | **`ERR:E-SH-IR-CALL-TARGET`**（exit 0） | 无 |
| `checker.sico` | `sico_compiler_lowers_full_checker_sico_byte_exactly` | `ERR:E-SH-IR-CALL-TARGET` | **`ERR:E-SH-IR-CALL-TARGET`**（exit 0） | 无 |
| `parser_driver.sico` | `sico_compiler_lowers_full_parser_driver_sico_byte_exactly` | `ERR:E-SH-IR-GWPACK-OTHER` | **`ERR:E-SH-IR-GWPACK-OTHER`**（exit 0） | 无 |
| `codegen.sico` | `sico_compiler_lowers_full_codegen_sico_byte_exactly` | `ERR:E-SH-IR-CALL-ARGUMENT` | **`ERR:E-SH-IR-CALL-ARGUMENT`**（exit 0） | 无 |

**合计 3 byte-exact / 6 拒绝**，与基线逐位相同。**所测的 6 条拒绝身份逐位未动**（每条 `RunOutcome::Domain { code: "invalid-input", message: "ERR:E-SH-IR-<X>" }` 与其 STEP-0735 基线相同）；pin **既未收窄也未拓宽**。

> **测量口径与不变量的区分**：本步**实测**的是拒绝**身份**（拒绝码），不是 span 或首拒单元位置。六条拒绝型 pin 只断言身份（`RunOutcome::Domain` message），不测行号——codegen pin 明确写「refusal type (not its line) is what this pin asserts, since the source-length-fragile byte offsets shift with the parser's own size」（`runner/sico-runner/tests/selfhost_compiler.rs:17830-17831`）。且 **`f6475f8`→`32287db` 间 selfhost 源确实变了**（`parser.sico` 197 行、`codegen.sico` 14 行，`git diff --numstat` 实测），首拒单元位置**未被重导出**。因此「span/首拒位置不变」是**结构性论证**而非实测：M88 只改了检查器的非 `Int` `+` 与 `sico.text.replace`；guest 拒绝路径（Sico 源）未被触碰；两个构造在九源里零出现（§2）——故九源在 M88 前后的拒绝行为逐位相同。上表的拒绝码取自 `runner/sico-runner/tests/selfhost_compiler.rs` 的断言本体（`:17742`、`:17852`、`:17974`、`:17990`、`:18005`、`:18020`），与 STEP-0735 §4 表一致。

## 4. 测量（命令、退出码、墙钟）

工具链：`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`（cargo 1.100.0）；`runner/sico-runner` 独立 workspace；本 worktree 无既有 `target/`，为**冷构建**。

**冷构建**（`docs/evidence/m22/step-0751-build.log`）：

```
cd runner/sico-runner
RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc cargo test --test selfhost_compiler --no-run
# Finished `test` profile [unoptimized] target(s) in 4m 35s
# Executable tests\selfhost_compiler.rs (target\debug\build\sico-runner/fc974d2bc8548b05\out\selfhost_compiler-fc974d2bc8548b05.exe)
```

exit 0；`ring v0.17.14`、`wasmtime v47.0.2`、`cranelift-*` 全部在 MSVC 下编译通过（GNU 工具链下会因缺 `gcc.exe` 失败，正是 STEP-0745 记录的原因）。

**两条 pin 命令**（`docs/evidence/m22/step-0751-pins.log`，逐字记录）：

| 命令（cwd=`runner/sico-runner`） | 组数 | 墙钟 | 退出码 | 结果 |
|---|---|---|---|---|
| `cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1` | 8 | 21s | **0** | `test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 327 filtered out; finished in 15.18s` |
| `cargo test --test selfhost_compiler sico_guest_arena_accommodates_full_parser_selfhost_input -- --exact --test-threads=1` | 1 | 129s | **0** | `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 334 filtered out; finished in 127.11s` |

逐步 `ok` 行（CMD1，8 条）：`checker_sico`、`codegen_sico`、`compiler_lexer_sico`、`compiler_parser_sico`、`compiler_semantics_sico`、`compiler_sico`、`formatter`、`parser_driver_sico`；CMD2：`sico_guest_arena_accommodates_full_parser_selfhost_input`。

**确定性核对**：两次运行 `cargo test` 均先做增量检查（`Finished … in 4.60s` / `1.63s`，无重编译），即同一 test binary（`selfhost_compiler-fc974d2bc8548b05.exe`）驱动两次测量，判决可复现。

## 5. 验证清单（本机 Windows；worktree `wt-91`）

| 命令 | 结果 |
|---|---|
| 构造面静态扫描（§2，`docs/evidence/m22/step-0751-scan-selfhost-constructs.py`） | 代码层面 `+` = 0、`sico.text.replace` = 0；注释内 ` + ` = 19 次 / 12 行、注释 `+` 字符 = 29、`I64.literal(-1)` = 37 |
| 冷构建 `cargo test --test selfhost_compiler --no-run`（MSVC） | `Finished … in 4m 35s`，exit 0 |
| CMD1（8 条整文件 pin） | `8 passed; 0 failed`，15.18s，**exit 0** |
| CMD2（parser.sico arena guard） | `1 passed; 0 failed`，127.11s，**exit 0** |
| `tools/verify.ps1 -Scope match` | **exit 0**：`LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`（细节见 §7） |
| `tools/verify.ps1 -Scope docs` | **exit 0**：6 步全 `[PASS]`，`VERIFY_OK scope=docs`（细节见 §7） |
| `git diff --check` | 干净 |

## 6. 未做与诚实判读

- **未做 M88 前后同机双跑**：未把 pin 在 M88 的父提交 `0b2891b` 上重测一遍。理由：§2 的静态判定已证明两个构造在九源里零出现，`analyze_with_interfaces` 对这九个源不可能新增诊断，前后判决必同；且 `32287db..9dc4fbb` 在 `crates/`、`runner/`、`selfhost/` 三处 **diff 为空**（已核对），tip 与主检出代码逐字节一致。若仍需可复现的前后差分证据，是一条单命令 follow-up（约 5 分钟冷构建 + 150s 测量）。
- **未跑 `-Scope core`**：本步只改 `docs/evidence/m22/**` 与 `docs/handoff-m22.md`，零 Rust 源码改动；`cargo test` 在本机环境曾被记录挂起 >90min（STEP-0745 §7），不机械复跑。
- **未跑 `-Scope runner` 全量**：本步未改 runner 源码（`selfhost_compiler.rs` 与 `selfhost/` 全部未动）；只**运行**了其中的两条 pin 命令（§4）。
- **未跑 `tools/validate-m22-s5-dev.ps1`**：单实例验证脚本按 SKILL 纪律不在本轮运行（禁止并发跑多实例，且 dev-tier 绿灯不代替出口证据）。
- **九源整文件 pin 仍不构成自举不动点**：3 byte-exact / 6 拒绝与前轮一致；`parser.sico` arena guard 本轮**已复测**（待复测项关闭）。前沿阻塞器仍是 `codegen.sico` 的 `ERR:E-SH-IR-CALL-ARGUMENT`（STEP-0735 §4），本轮零移动。
- **`-` 的 check/build 分歧（范围外）**：M88 未修二元/一元 `-`（STEP-0749 §3.1 已登记为独立 follow-up）。九源无**二元/一元 `-` 运算**；`-` 在九源里只以 `I64.literal(-1)` 负字面量符号出现（37 处：`compiler_lexer` 9、`formatter` 7、`compiler_parser` 4、`compiler_semantics` 15、`parser` 2），非减法，故对本 pin 无影响。

## 7. 验证入口结果（2026-12-21，worktree `wt-91`，`repoRoot` 由 `$PSScriptRoot` 解析到本 worktree）

| 命令（cwd=worktree 根） | 结果 |
|---|---|
| `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope match` | **exit 0**；`[PASS] match ledger freshness (offline) (8.2s)` + `LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`；log `target\verify-logs\verify-match-20261221-185534.log` |
| `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs` | **exit 0**；6 步全 `[PASS]`：`validate-step-0124`（`STEP_0124_OK`，milestones=M14-M28）、`validate-v1-version-single-source`（`V1_VERSION_SINGLE_SOURCE_OK version=0.1.0`）、`user-guide switcher`（28 files / 14 pairs）、`status-truth guard`（`STATUS_TRUTH_OK`）、`git diff --check`、`validate-release-gate-contract`（`requirements=38 gates=11 decisions=10`）；log `target\verify-logs\verify-docs-20261221-185549.log` |