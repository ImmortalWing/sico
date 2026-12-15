# STEP-0722 — M22：裁决 W5 整文件 pin 聚类 C1 是「harness 工件」还是「真实模块集缺口」（= 真实缺口）

日期：2026-12-15。任务：M19（分支 `feat/m22-w5-19-settle-whether-c1-is-a-harness`，worktree `wt-19`）。承接 M15 普查：聚类 C1 占**四个**失败整文件 pin（`compiler.sico:859`、`checker.sico:29`、`compiler_parser.sico:6`、`parser_driver.sico:34`），全部失败于**限定兄弟模块调用**。本轮用静态入口检查 + 新探针测试做出**可证裁决**：**C1 是真实缺口（REAL GAP），不是 harness 工件**。零产品源改动，M22 保持 NO-GO，不翻任何门。

## 1. 问题与两种假设

整文件 pin 各模块**独立**降级：`selfhost_module_body`（`runner/sico-runner/tests/selfhost_compiler.rs:17663`）剥掉 `module X` 头与 `use` 行，故被调模块体从不在编译集内；而 Rust oracle 用 `sico_ir::lower_core_modules`（`selfhost_compiler.rs:222`）在真实 5 模块闭包上解析同一批跨模块调用。于是两种可能：

- **HARNESS-SHAPED**：guest 在被调函数已声明时本就能解析兄弟调用 → 四个 pin 只差一个 harness 改动（把被调模块并入编译集），约零前端工作。
- **REAL GAP**：guest 前端根本无法编译模块集 / 无法解析限定调用 → 大工作量前端工作。

## 2. 静态证据：guest 无模块集入口（非推断，逐点核对）

| 检查点 | 证据 |
|---|---|
| `selfhost/compiler.sico` `main`（:857-981） | 仅分派 `--emit-tokens` / `--emit-ast-metadata` / `--emit-core-hex` / `--emit-component-hex` / `--emit-ir-split` / `--emit-ir-plan` / `--emit-locals-hex` / `--emit-run-instr-hex` / `--emit-run-body-hex`，**全部**只消费 `input.stdin` 单份源码文本；无任何模块集 / 多模块分支。默认路径 `parser.scalar_ir(parser.lex_words(input.stdin), input.stdin)` 也是单文本。 |
| `selfhost/parser.sico:30921` | `function scalar_ir(words: List[Text], src: Bytes)` —— 单一源文本的词表 + 单一源文本，无模块集参数。 |
| `selfhost/parser.sico:32961` | `function lex_words(src: Bytes)` —— 单一源文本。 |
| `selfhost/compiler_parser.sico:377/473/519` | `module `/`use ` 仅作为**源码级诊断**的 top-level kind / recovery declaration（`syntax_declaration_shape_diagnostic` → `E1014`/`E1015`），**不是**模块集编译入口；guest wasm 无任何多模块驱动。 |
| `runner/sico-runner/tests/support/selfhost_common.rs:33` `build_component` | 只有 **Rust CLI**（`sico build`）接受根文件 + 兄弟文件的多文件构建；这被 `cached_component` 用于预编译 guest wasm，但 guest wasm 本身运行期没有模块集路径。 |

**结论：** guest 前端唯一的输入是「一份源码文本（stdin）」，没有任何接受模块集的入口点。

## 3. 实证探针（新文件，非回归性——是负向测量 + 判别器）

新集成测试：`runner/sico-runner/tests/selfhost_multimodule_probe.rs`（独立新文件，不与 M14 的 `selfhost_compiler.rs` / `selfhost/codegen.sico` 冲突）。通过与整文件 pin 完全相同的 `compiler_sources()` 5 模块闭包 + `cached_component` 预编译 guest，用同一 `RunnerLimits`（fuel 1e12，timeout 120s，mem 2560 MiB）驱动。

### 3.1 探针 A：两模块输入 → 精确类型化拒绝（负向测量，按任务强制）

源：`module callee`（含 `function fn(x:I64) returns Text`）+ `module caller`（`use callee.fn` + `main` 体 `sico.text.encode(callee.fn(I64.literal(1)))`），拼接为单 stdin 文本（这是单文本前端唯一能表达「两模块」的方式）。

原始退出码 / 诊断（默认路径与 `--emit-ir-split` 均一致）：

```
Domain { code: "invalid-input", message: "ERR:E-SH-IR-MODULE" }
```

即 guest 在首个 `module` 头即类型化拒绝（与 STEP-0669 给独立 `module parser` 头钉的同一门：匹配 Rust CLI E8010「CLI 入口文件是程序根、不声明 module」）。**这证明了「无模块集路径」这一事实，而非在散文里断言它。**

### 3.2 探针 B：被调函数已声明 + `use` 行在场时，限定兄弟调用仍被拒（判别器，裁决核心）

| 变体 | 内容（受控变量：`use callee.fn` 导入行、`callee.` 调用前缀） | 结果 |
|---|---|---|
| 对照 | 无 `use` 行 + `function fn(x:I64) returns Text`（已声明）+ `main` 体 `sico.text.encode(fn(I64.literal(1)))`（**非限定**） | **exit 0**（stdout 为有效 `sico.ir.v0` IR）—— guest 可降级「宿主调用实参 = 已声明用户调用」 |
| 仅导入 | `use callee.fn` 行 + 同上**非限定** `fn(...)`（调用形态不变，只加导入行） | **exit 0**（stdout 非空 IR）—— **`use` 导入行单独存在不造成拒绝** |
| 限定 | `use callee.fn` 行 + `sico.text.encode(callee.fn(I64.literal(1)))`（**限定**） | **`Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-TARGET" }`** |

**判别结论（受控变量法，2×2 分解）：** 「仅导入」相对「对照」只加 `use` 行 → 仍 **exit 0**；「限定」相对「仅导入」只把调用由 `fn(...)` 改为 `callee.fn(...)`（**唯一差异 = `callee.` 前缀**）→ 由 exit 0 变为 `ERR:E-SH-IR-CALL-TARGET`。故拒绝**归因于 `callee.` 前缀**，而非 `use` 导入行；guest 的 `function_declaration_index` 从不绑定「模块限定前缀」，`construct_user_call_parts`（`selfhost/parser.sico:14721`，grep 核实）将其类型化拒绝为 `CALL-TARGET`。**即使把被调函数体并入编译集（对照/仅导入已证明该函数可降级），并把 `use` 导入行留在场内（限定变体保留它），限定调用依然被拒** —— 所以把被调模块并入编译集**不能**翻转这些 pin。

### 3.3 四个 C1 站的既有 pin 门（作为旁证，来自 `selfhost_compiler.rs`）

| 文件:行 | C1 调用形态 | 既有 pin 断言门 | 该 pin 是否剥 `use` 行 |
|---|---|---|---|
| `compiler.sico:859` | `sico.text.encode(compiler_parser.lossless_tokens(input.stdin))`（宿主调用实参） | `ERR:E-SH-IR-CALL-TARGET` | 否（raw 源） |
| `checker.sico:29` | `if compiler_lexer.has_error(input.stdin):`（if 条件） | `ERR:E-SH-IR-CALL-TARGET` | 否（raw 源） |
| `compiler_parser.sico:6` | `return compiler_lexer.lex(src)`（裸 return 位） | `ERR:E-SH-IR-EXPRESSION` | 是（`selfhost_module_body`） |
| `parser_driver.sico:34` | `let words = parser.lex_words(input.stdin)`（let RHS） | `ERR:E-SH-IR-GWPACK-OTHER` | 否（raw 源） |

注意：`compiler.sico` / `checker.sico` / `parser_driver.sico` 三个 pin 用 **raw 全源**（`use` 行在场），仍失败于限定调用；`compiler_parser.sico` 是唯一剥掉 `use` 行的（因它是模块文件），失败于 `EXPRESSION`。门因调用**位置**而异（STEP-0719 已证解析器条件/位置分派上下文相关），但**四个位置全部拒绝限定兄弟调用**。

## 4. 裁决

**C1 = 真实缺口（REAL GAP），不是 harness 工件。** 证据链：

1. **无模块集入口**（§2 + 探针 A）：guest 前端只能消费单份源码文本；任何带 `module` 头的输入（包括两模块输入）都是 `ERR:E-SH-IR-MODULE` 类型化拒绝。harness 无法通过「并入被调模块」绕过——那需要 guest 有模块集驱动，而它没有。
2. **限定调用不可解析**（探针 B）：被调函数**已声明**、`use` 导入**在场**，`callee.fn(...)` 仍 `ERR:E-SH-IR-CALL-TARGET`。被调模块并入编译集**不改变**结果。
3. **四个 C1 站全部拒绝**（§3.3），且其中三个的 pin 本就保留 `use` 行——「剥 `use` 行导致失败」这一 harness 假设被直接证伪。

因此 W5 计划修正：两个 `compiler.sico` / `compiler_parser.sico` 在自举闭包内，其 C1 缺口是**一个前端能力缺口**（模块集驱动 + 模块限定名解析），**不是**「一个 harness 改动即可翻绿」。后续 W5 规划应把 C1 视为**单一大前端工作项**，而不是「harness 小修 + 另一个能力缺口」两段式。

## 5. 后续任务在两裁决下的行动（任务要求的交付）

- **若 HARNESS-SHAPED（已证伪，仅记录以完整覆盖）**：改 `selfhost_compiler.rs` 的 `selfhost_module_body` / 整文件 pin，把被调模块体并入编译集（例如新增 `lower_module_closure` 驱动、把 5 文件闭包经 `lower_core_modules` 送入 guest 的模块集入口）——本轮**未做**，按任务约束留给后续任务；并复跑四个整文件 pin 期望转绿。
- **若 REAL GAP（实际裁决）**：后续任务应（a）在 guest 前端新增**模块集驱动入口**（可经 `--module-*` 参数或新 `main` 分支接收多模块文本/列表）；（b）在 `parser.sico` 的 `function_declaration_index` / `construct_user_call_parts` 新增**模块限定前缀 → 声明索引**的绑定（把 `module X` 声明的函数按 `X.name` 索引，`callee.fn` 解析为 `callee` 模块的 `fn`），且不放松任何 guards；（c）以真实 5 模块闭包（`compiler.sico` + 4 兄弟）做 byte-exact 回归：期望四个 C1 整文件 pin 从「类型化拒绝」转为「byte-exact 匹配 Rust oracle」（对齐 `compiler_lexer.sico` 现有成功 pin）；(d) 同时确认同形状后续站点（如 codegen.sico 的其它限定调用）一并转绿。

## 6. 验证（本轮全部实证）

- 新探针测试（MSVC 工具链 `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`，`$HOME/.cargo/bin` 在 PATH，`runner/sico-runner/` 独立 workspace）：
  `cargo test --test selfhost_multimodule_probe -- --nocapture --test-threads=1` → **2 passed; 0 failed**（探针 A + 探针 B；探针 B 现为**三变体受控设计**：对照 / 仅导入 / 限定，见 §3.2）。
  冷构建 3m19s + 运行 7.66s；修类型后热构建 4.29s + 运行 7.66s；三变体后热构建 8.74s + 运行 7.29s。
- **CLI 层原始退出码（T5 要求）**：本探针在**进程内**测量（`run_guest` → `RunOutcome::Domain`），而 `RunOutcome::Domain` **本身不带数值退出码**（仅 `code`/`message` 两字段）；`122` 是 **CLI 层映射**——`sico-runner.exe` 把类型化域拒绝序列化为 `{"class":"domain-error",...,"exit":122}`（STEP-0719/0720 已确立 `ERR:E-SH-IR-*` 域拒绝 → exit 122）。本轮以缓存的 guest 组件（`%TEMP%/sico-selfhost-component-cache-v1/8c76aa99f84e7b771977d6f60771646a5d1b4378f1d2a087d398807a14c10d9d`）+ 本 worktree 内 MSVC 构建的 `runner/sico-runner/target/debug/sico-runner.exe` 实测三个变体（`--fuel 1000000000000`）：
  - 两模块输入 → `{"class":"domain-error","detail":"Domain { code: \"invalid-input\", message: \"ERR:E-SH-IR-MODULE\" }","exit":122}` → **exit 122**
  - 限定变体 → `{"class":"domain-error","detail":"Domain { code: \"invalid-input\", message: \"ERR:E-SH-IR-CALL-TARGET\" }","exit":122}` → **exit 122**
  - 对照 → `{"schema":"sico.ir.v0","source_name":"selfhost-input.sico",...}`（有效 IR 输出）→ **exit 0**
- `tools/verify.ps1 -Scope docs`（实跑输出，2026-12-15，本 worktree 内）：
  ```
  [PASS] validate-step-0124 (0.7s)
    STEP_0124_OK milestones=M14-M26 steps=unreserved layers=language,web-ui,native-automation,external-vision-model,external-applications,production-engineering,platform-breadth-language-v1,compiler-self-host,language-v1-batch-3,native-ui-mechanism,release-v1-completion,external-pdf-document-processing
  [PASS] validate-v1-version-single-source (0.5s)
    V1_VERSION_SINGLE_SOURCE_OK version=0.1.0 source=Cargo.toml cli=env!CARGO_PKG_VERSION docs=2 installer_gate=preserved binary=not-required
  [PASS] git diff --check (0.4s)
  VERIFY_OK scope=docs log=D:\SorftWare\sico\.tower\worktrees\wt-19\target\verify-logs\verify-docs-20261215-140438.log
  ```
- `git diff --check` = OK（本轮新增 `selfhost_multimodule_probe.rs` + 本文档；无产品源 diff）。

## 7. 未做与诚实判读

- **零产品源改动**：未改 `selfhost/codegen.sico`、`selfhost/parser.sico`、`selfhost/compiler.sico`、`runner/sico-runner/tests/selfhost_compiler.rs`（M14 写者约束），未触碰冻结语料（`selfhost/corpus-v0.json`、`corpus-w1`），未上调 fuel/内存/本地守卫，未写 `docs/STATUS.md`/`docs/ROADMAP.md`。
- **未翻任何门**：M22 overall 保持 NO-GO；未把任何 C1 pin 从「类型化拒绝」改为「通过」——本轮是测量步。
- **探针 B 的对照**只断言 exit 0 + 非空 stdout（证明该形状可降级），未做 byte-exact oracle 差分（判别器只需「可降级 vs 类型化拒绝」的二分，不需要字节级比对）。
- **门值上下文相关**：限定调用的精确门随位置而异（`CALL-TARGET` / `EXPRESSION` / `GWPACK-OTHER`），故探针 B 钉的是**主 C1 站 `compiler.sico:859` 形态**的规范门 `ERR:E-SH-IR-CALL-TARGET`；若未来解析器改动改变该门，需同步更新该断言（门类型是稳定契约，行号/字节偏移不是）。
- **工具链前提修正（STEP-0719 的 `BLOCKED-EXTERNAL` 判读已失效，不再沿承）**：STEP-0719 §5 曾以「主机无 C 编译器（`gcc.exe`/`as.exe` 均缺，`BLOCKED-EXTERNAL`）」为由，判明 Rust 测试套件（含 byte-exact 夹具与 `rust_ir` oracle）无法在本机重建。该前提已被 **M13 / STEP-0720**（`docs/evidence/m22/step-0720-m22-w5-18a-msvc-recheck-step-0719.md`，dev `252dd2f`）**推翻（OVERTURNED）**，工具链事实修正亦由 **M17**（`docs/evidence/m22/step-0723-*.md`）记录。实况：
  - 主机**有**可用 MSVC C 工具链（Visual Studio 18 Community，`cl.exe` `19.52.37029`，`link.exe` MSVC `14.52.37025`），`rustc 1.100.0-x86_64-pc-windows-msvc` 可完整重建并运行本套件——**本轮探针本身即在 MSVC 下构建并通过，即是该工具链在场的直接证据**。
  - **GNU** 工具链 `1.100.0-x86_64-pc-windows-gnu` 才是无法构建本套件的一方（首错 cc-rs/`ring` `failed to find tool "gcc.exe": program not found`，次错 `windows-sys` `error calling dlltool 'dlltool.exe': program not found`，exit 101；二进制在 `self-contained/` 下存在但**未上 PATH**，裸名解析失败）。
  - **byte-exact 夹具实况**：`selfhost_compiler` 的 byte-exact 夹具在 MSVC 下**可以**重建运行——STEP-0720 已重建全套件并复确认整文件 `codegen.sico` pin 仍为 `ERR:E-SH-IR-EXPRESSION`（exit 122）。本轮**未**重跑该 byte-exact 整文件套件，原因是：①本任务把探针限定在**新增**集成测试文件内；②M14 持 `runner/sico-runner/tests/selfhost_compiler.rs` 与 `selfhost/codegen.sico` 的写者锁（争用规则），重跑会与其在途编辑交叠。本裁决只依赖**类型化拒绝**裁决（`ERR:E-SH-IR-MODULE` / `ERR:E-SH-IR-CALL-TARGET`），与 byte-exact oracle 无关，故不受上述两条影响。

## 8. 收口数据

- 变更文件（唯一提交物）：`runner/sico-runner/tests/selfhost_multimodule_probe.rs`（新增探针）、`docs/evidence/m22/step-0722-m22-w5-c1-module-set-gap-verdict.md`（本记录）。
- 日志/中间产物在 `%TEMP%`（`m19-probe.log`、`m19-probe2.log`）与组件缓存目录，均不入库。
- 分支：`feat/m22-w5-19-settle-whether-c1-is-a-harness`（worktree `wt-19`），未 push。
