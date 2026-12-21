# STEP-0749 — 证据：M88 编译器一致性 — Text `+` 与 `sico.text.replace` 的 check/build 判决对齐

日期：2026-12-21。任务：M88（worktree `wt-88`，分支 `feat/compilerconsistency-text-concat-and-repl`，
base `dev`）。本片修复 M87（STEP-0748）在把 PowerShell 守卫移植为纯 Sico 时发现的两个**真实编译器
不一致**：`+` 对 `Text` 通过 `sico check` 但 `sico build` 报 IR 校验器 `TypeMismatch`；`sico.text.replace`
通过类型检查但脚本 codegen 不发射（`unsupported stdlib intrinsic`）。两处都违反 AGENTS.md §3 的
「分别验证 check/build/run、保持稳定诊断与 span、优先类型化拒绝、禁止隐藏回退」与「没有构造可
通过 check 却失败 build」。

范围：`crates/sico-semantics/**`、`crates/sico-codegen-wasm/**`、`tests/end-to-end/**`、
`docs/evidence/m23/**`（本证据）。

---

## 1. 判决：每个构造选最小诚实结果 —— 均在 `check` 阶段类型化拒绝

| 构造 | 旧行为 | 新行为 | 诊断 |
|---|---|---|---|
| `Text + Text`（及 `Bool`/record/混合操作数 `+`） | check 通过 → build `InvalidIr(TypeMismatch)` | **check 类型化拒绝** | `E2001 TYPE_MISMATCH`「`expected Int, found <T>`」，span 存在 |
| `sico.text.replace(a, b, c)` | check 通过 → codegen 不发射 | **check 类型化拒绝** | `E2031 UNRESOLVED_CALL_TARGET`「`unresolved call target sico.text.replace`」，span 存在 |
| `Int + Int`（对照） | check 通过 → build 通过 | 不变（仍支持） | — |
| `sico.text.concat(a, b)`（对照） | check 通过 → build 通过 | 不变（仍支持） | — |

### 1.1 为什么拒绝而非实现

- **`+` 只在 `Int` 上可执行**（IR `Operation::AddInt`）。检查器原先对「同型且非 I64/U64」的 `+`
  一律返回操作数类型，导致 `Text`/`Bool`/record/混合类型都通过 check，而 lowerer 无条件发射
  `AddInt`（见 `crates/sico-ir/src/lower/expr.rs:208-218`），IR 校验器随即以 `TypeMismatch` 拒绝。
  STEP-0748 §3 第 1 条已更正「`+` 可用于 Text」的结论（此前只验证过 check），语言契约是文本拼接
  用 `sico.text.concat`。实现 `Text + Text → concat` 会改变语言语义并推翻该已更正记录，故本片取
  最小诚实路径：把非 `Int` 的 `+` 移到 check 阶段类型化拒绝。`I64`/`U64` 的既有
  「`expected <T>.checked_add, found unchecked +`」（E2001，RFC-0003）**逐字不变**。
- **`sico.text.replace` 是 STEP-0203 已登记的有意延迟缺口**：`tests/language-matrix/application-profile-v0.json`
  明确记录 `check:true/build:false/run:false` 与「typed build refusal: unsupported stdlib intrinsic；
  semantics/IR signature exists but codegen has no sico.text.replace implementation」，`docs/user-guide/TROUBLESHOOTING.md`
  亦列为代表性 build 拒绝缺口。实现需要新写 Wasm 字节级、全部不重叠、ordinal 的 replace helper
  （独立特性任务）；本片取最小诚实闭包：把拒绝从 build 通道移到 check 通道（从检查器 stdlib 签名表
  删除，`infer_stdlib_call` 落空 → 既有 `E2031 UNRESOLVED_CALL_TARGET`，与 checker.rs:3840-3841
  记录的「未知可执行面 → unknown-callee 诊断而非未声明的 check/build 缺口」同款）。语义/IR 的
  `intrinsic_signature` 登记保留（build 通道仍以 `Unsupported{feature:"stdlib intrinsic"}` 明确拒绝，
  只是现在从源码不可达，check 先拦截）。

## 2. 修复前复现（probe，`crates/sico-ir/tests/probe_check_build.rs`，已删除）

| 源 | `analyze`（check） | `lower_core`（build 前段） |
|---|---|---|
| `function main() returns Text: return "a" + "b"` | **OK**（无诊断） | **REFUSE** `InvalidIr([VerifyError{kind: TypeMismatch} ×3])` |
| `… sico.text.replace("a","a","b")` | **OK**（无诊断） | **OK**（IR 良型；codegen 阶段才拒绝） |
| `… return 40 + 2` | OK | OK |
| `… sico.text.concat("a","b")` | OK | OK |

即：两个缺陷均「check 通过、build 失败」；且 `sico.text.replace` 的失败点在 codegen（`lower_core`
良型），`+` on Text 的失败点在 IR 校验器。此复现与 STEP-0748 §3 第 1/6 条一致。

## 3. 修复后行为（同一批源，经 `lower_core` 即 build 通道入口）

关键事实：`lower_core` 先跑语义检查，失败即返回 `CoreLowerError::Semantic(...)`（`sico-ir/src/lower.rs:36`），
不到达 IR 校验或 codegen。因此修复后，**本 mission 范围内的两个构造**（`+` 的非 `Int` 操作数类与
`sico.text.replace`）在 check 与 build 两通道**以同一 typed 诊断一致拒绝**，不再出现「check 通过、
build 失败」。该断言只覆盖本片范围内的构造；范围外的二元/一元 `-` 仍存在同类分歧，见 §3.1。

| 源 | check | build（`lower_core`） | 一致 |
|---|---|---|---|
| `"a" + "b"`（Text） | `E2001 expected Int, found Text` + span | `Err(Semantic([E2001 …]))` | ✅ 同诊断 |
| `sico.text.replace("a","a","b")` | `E2031 unresolved call target` + span | `Err(Semantic([E2031 …]))` | ✅ 同诊断 |
| `40 + 2`（Int） | OK | OK（`compile` 产出合法 Wasm） | ✅ |
| `sico.text.concat("a","b")` | OK | OK（`compile_script_program` 产出合法 Wasm） | ✅ |

### 3.1 范围外：二元/一元 `-` 仍有 check/build 分歧（本片不修）

同一 post-fix 二进制（`wt-88/target/debug/sico.exe`）上，下列四个探针均 `sico check` 退出 0、
`sico build` 退出 2（`unsupported core expression`）：

| 源 | check | build |
|---|---|---|
| `function main() returns Text: return "a" - "b"` | exit 0 | exit 2（`unsupported core expression at bytes 39..48`） |
| `function main() returns Int: return 5 - 3` | exit 0 | exit 2 |
| `function main() returns Bool: return true - false` | exit 0 | exit 2 |
| `function main() returns Text: return -"a"` | exit 0 | exit 2 |

检查器未建模二元/一元 `-`，因此返回 unknown 放行；lowerer 再以 `unsupported core expression` 拒绝。
这是与 `+` 同类的分歧，但不在本 mission 的声明范围（`+` 与 `sico.text.replace`）内；二元/一元 `-`
的 check/build 对齐由后续独立 mission 负责。`*` 与 `/` 被词法器直接拒绝（`UnexpectedCharacter`），
不属于该类。

## 4. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `crates/sico-semantics/src/checker.rs` | 修改 | `+` 分支：仅 `Int` 可执行；非 `Int`/非 I64/U64 → `E2001` 类型化拒绝；I64/U64 逐字不变。移除 `sico.text.replace` stdlib 签名 → `E2031` |
| `crates/sico-codegen-wasm/Cargo.toml` | 修改 | `[dev-dependencies]` 增 `sico-semantics`（仅测试用；无环：codegen→ir→semantics） |
| `crates/sico-codegen-wasm/tests/check_build_parity.rs` | 新增 | 7 个 check/build 对齐矩阵测试（正/负 + M27 端口回归守卫） |
| `tests/end-to-end/m27-step-0124-contract.sico` | 修改 | 更新「`sico.text.replace` 类型检查通过但不发射」注释为「`sico check` 拒绝（E2031）且无 codegen 实现」 |
| `tests/end-to-end/m27-v1-version-single-source.sico` | 修改 | 同上 |
| `docs/evidence/m23/step-0749-m88-*.md` | 新增 | 本证据 |

未改：`crates/sico-ir/**`（`intrinsic_signature` 保留 replace 登记；`AddInt` lowerer 对 `Int` 不变）；
`runner/**`（端口文件仅注释变更，行为不变）；PowerShell 守卫与 `tools/verify.ps1` 未动。

## 5. 验证命令与结果

运行环境：Windows 主机；根 workspace 工具链 GNU `1.100.0-x86_64-pc-windows-gnu`；
`cargo` = `%USERPROFILE%\.cargo\bin\cargo.exe`。

| # | 命令 | 结果 |
|---|---|---|
| A | `cargo test -p sico-codegen-wasm --test check_build_parity` | **EXIT 0**：7/7 通过（`Text +` 拒绝并 build 一致、`Bool`/`record`/混合 `+` 拒绝、I64/U64 `checked_add` 回归、`Int +` 通过并编译、`sico.text.replace` 拒绝并 build 一致、`sico.text.concat` 通过并编译、M27 两端口仍 check+lower 通过） |
| B | `cargo test -p sico-codegen-wasm`（全量） | **EXIT 0**：backend 10+13、script_abi、ui_error_table_parity、intrinsic_probe、package_compile 全绿（含 Wasm 快照确定性，未因 checker 改动漂移） |
| C | `cargo test -p sico-semantics -p sico-ir` | **EXIT 0**：semantics 12 lib + 16 集成；ir 26+1+5+3 全绿（含语义 oracle 与 lowering 快照） |
| D | `tools/verify.ps1 -Scope core` | **VERIFY_OK**（评审第 1 轮重跑）。首轮 fmt+clippy 通过、test 阶段 6 个 `sico-cli` 二进制因 runner 二进制尚未构建而失败（环境原因，见 §7）；runner 就绪后重跑并再次复现：fmt ✓、clippy ✓、**115/115 测试二进制通过**、validate-module-boundaries ✓。最终日志 `target/verify-logs/verify-core-20261221-181108.log`（前一次绿色重跑 `...-172416.log`） |

**评审第 1 轮返工的来源与复核**：上表之后的返工 diff（支持矩阵条目、
`TROUBLESHOOTING.{md,en.md}`、本证据 §3/§7 与 parity 测试的 record 用例）是在一次**误路由的
tower resume** 中起草的，并非本 mission worker 直接产出。本 worker 对其**逐条复核后再采纳或更正**：
支持矩阵条目经 `tools/validate-step-0131.ps1`（**OK**）与 JSON 解析核对；四个 `-` 探针与 `*`/`/`
探针在 post-fix 二进制（`target/debug/sico.exe`）上逐条复跑，check/build 退出码与错误文案
（`unsupported core expression at bytes 39..48`）与 §3.1 逐字一致；`sico.text.replace` 复跑确认
check 退出 1 并报 `E2031 unresolved call target sico.text.replace`；§7 的 6 个 `sico-cli` 测试计数
经 `#[test]`/`#[tokio::test]` 静态计数核对（1/3/2/5/2/14）；record 用例经 A 的实际断言
（`expected Int, found Point`）确认。`docs/reports/semantics-draft-bucketing-v0.md` 的改动
**未采纳**，理由见 §7。上表 A–D 四条命令在评审第 1 轮**全部重跑**并复现：A 7/7、B EXIT 0
（lib 10、backend 13+1 ignored、parity 7、intrinsic_probe 1、package_compile 4、script_abi 8、
ui_error_table_parity 2）、C EXIT 0（semantics lib 12 + semantic_properties 16；ir core_lowering 26
+ dump_oracle_ir 1 + flow_lowering 5 + modules_lowering 3 + lib 12）、D 见上行（**VERIFY_OK**）。

## 6. 诚实性核对与证据标签

- **`internal-fixture`**：A/C 在 crate 内用真实 `analyze`/`lower_core`/`compile`/`compile_script_program`
  驱动最小源与既有端口，判决由可复现测试证明。
- **无隐藏回退 / 无语义漂移**：两处都是**类型化拒绝**（E2001 / E2031），没有静默降级或原生逃生门；
  拒绝的构造现在在 check 通道即被拦截，build 通道以同一诊断拒绝（`Semantic`），不再出现
  「check 通过、build 失败」。
- **诊断与 span 稳定**：复用既有 `E2001 TYPE_MISMATCH`（消息模板 `expected {expected}, found {found}`
  与既有 I64/U64 用法同构）与 `E2031 UNRESOLVED_CALL_TARGET`（既有 unknown-callee 诊断），二者已在
  `diagnostics/catalog.json` 登记；span 来自表达式/调用 range，测试断言 `source.span(range)` 存在。
- **确定性**：检查器分支无目录序/哈希依赖；同输入同输出（A/C 断言 `compile` 两次字节一致）。
- **红线核对**：`runner/**`、PowerShell 守卫与 `tools/verify.ps1` 未改。`tests/language-matrix/**`
  与 `docs/user-guide/**` 的 `sico.text.replace` 措辞在评审第 1 轮（tower 扩展 scope 后）已同步为
  check 拒绝（见 §7）；`docs/reports/semantics-draft-bucketing-v0.md` 按历史快照原则保留原措辞
  （见 §7）。`examples/**` 全程未触碰。

## 7. 未运行项 / 范围外 follow-up（如实陈述）

- **评审第 1 轮已闭合同步缺口（tower 扩展 scope 后）**：`tests/language-matrix/application-profile-v0.json`
  的 `text-replace-backend-gap` 已改为 check 拒绝形状（`check:false`/`build:false`/`run:false`，
  `refusal` 记录 `E2031 UNRESOLVED_CALL_TARGET`，`step` 更新为 STEP-0749，`tools/validate-step-0131.ps1`
  实测 **OK**）；`docs/user-guide/TROUBLESHOOTING.{md,en.md}` 的「build 拒绝，STEP-0203」措辞已同步为
  「check 拒绝，E2031，STEP-0203 登记、STEP-0749 前移至 check」（中英并行，句余部分未动）。
- **`docs/reports/semantics-draft-bucketing-v0.md:105` 保留原措辞（历史快照，未采纳返工稿）**：
  该文档是 2026-11-29 的**点状审计快照**（§6/§6.1/§7 全部锚点与测量均标注当日），其 §3.3 表格
  `text-replace-backend-gap` 行的 refusal 列是**当日矩阵措辞的引文**。把该行改为 post-dated 事实
  （STEP-0749/E2031）会伪造文档自述的测量日期，构成「静默改写历史」（AGENTS.md 禁止）。本片据此
  未采纳返工稿对该文件的改动；当前状态以矩阵与 `TROUBLESHOOTING` 为准。若 owner 裁定更新该引文，
  是单行 follow-up（并可在文中标注「2026-12-21 引文更新，桶判定不变」）。
- **二元/一元 `-` 的 check/build 分歧（范围外，见 §3.1）**：`"a" - "b"`、`5 - 3`、`true - false`、
  `-"a"` 仍 check 通过、build 失败。由后续独立 mission 负责对齐，本片不修。
- **`docs/reports/m0-m24-omission-audit-2026-11-20.md`**：历史审计记录 M8-1「check:true/build:false/run:false」，
  为历史事实记录，不更新（已由 STEP-0203 修正登记，本片把拒绝通道前移是进一步修正；后续若更新矩阵，
  可同步加 addendum）。
- **`tools/verify.ps1 -Scope runner`（实跑）**：本片对 `runner/**` 无源码改动（M27 端口文件仅注释
  变更、行为不变），仍实跑 runner 独立 workspace 的文档契约与自举捆绑测试——
  `cargo test --test doc_contract_parity --test bootstrap_bundle --offline`（MSVC
  `1.100.0-x86_64-pc-windows-msvc`，从零编译 wasmtime，网络不可用故 `--offline`）：
  **EXIT 0**，`doc_contract_parity` 4/4、`bootstrap_bundle` 4/4 全绿。runner 二进制由该构建产出
  （`runner/sico-runner/target/debug/sico-runner.exe`，gitignored）。
- **`tools/verify.ps1 -Scope docs / match / ui`**：未运行。本片未改文档契约断言相关文件、
  未动 M22 账本、未动 M24 UI；`m23` 证据为新增（`-Scope docs` 的 status-truth 守卫由
  `-Scope core` 的 `cargo test` 子集间接覆盖，且本片对 `docs/STATUS.md` 无改动）。
- **`sico-cli` 端到端测试的 runner 前置（环境说明）**：`verify.ps1 -Scope core` 首轮（见 §5 D）
  的 6 个 `sico-cli` 测试二进制（`checked_result_seam`/`packages_resolve`/`tetris_vision_chain`/
  `harness_profile`/`test_command`/`modules_command`）失败，根因**与本片改动无关**：这些测试
  需要 `runner/sico-runner/target/debug/sico-runner.exe`（见 `crates/sico-cli/tests/*.rs` 的
  `../../runner/...` 定位逻辑），而首轮 gate 的 test 阶段在 runner 二进制构建完成**之前**运行，
  故报「sico-runner executable not found」。runner 二进制就绪后逐一重跑：6 个二进制全绿
  （`checked_result_seam` 1、`packages_resolve` 3、`tetris_vision_chain` 2、`harness_profile` 5、
  `test_command` 2、`modules_command` 14 用例通过）。
- **`run` 通道**：拒绝的构造无 run 语义（check 拦截）。支持的构造（`Int + Int`、`sico.text.concat`）
  的 run 由既有 e2e/runner 语料覆盖（`tests/end-to-end/answer.sico` 标量路径、M27 端口经
  `sico run --profile script-v0`）；本片 in-scope 测试验证 check + build（`lower_core`/`compile`/
  `compile_script_program`）与 Wasm 校验，未新执行 host runner（与 §7 说明一致）。
