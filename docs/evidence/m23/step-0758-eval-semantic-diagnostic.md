# STEP-0758 — 证据：CLI 渲染语义门拒绝的真实诊断而非「gate failed unexpectedly」fallback

日期：2026-12-21。任务：M100（worktree `wt-100`，分支 `feat/evalsemantic-render-the-semantic-diagnos`，
base `dev`）。本片修复 review-m92-r1 审计（P2-4）发现的**隐藏拒绝**：`crates/sico-cli/src/lib.rs`
的 `lower_error` 在 `CoreLowerError::Semantic` 分支打印
`semantic gate failed unexpectedly with N diagnostic(s)` 并**丢弃诊断本身**——用户看不到稳定码、
看不到消息、看不到 span。一个被 CLI 隐藏的 typed 拒绝与静默 fallback 同属不诚实：拒绝存在但不可读。

范围：`crates/sico-cli/**`、`docs/evidence/m23/**`（本证据）。

---

## 1. 判决：有诊断即渲染真实诊断；fallback 留给「无诊断」的防御守卫

`lower_error` 的 `Semantic` 分支改为：非空时把每个 `SemanticDiagnostic` 渲染成与 `sico check`
文本通道**同形**的 `{code} {file}:{line}:{col} {message}`（`lib.rs:838-842`，经
`render_semantic_diagnostic`，`lib.rs:864`），多个诊断以 `; ` 连接；空向量保留
`semantic gate failed unexpectedly`（`lib.rs:835-837`，与 `Frontend(_)` 分支的
`frontend gate failed unexpectedly` 同型）。`render_semantic_diagnostic` 在 `line_col` 无法解析时
回退到字节区间 `{code} {message} at bytes {start}..{end}`，而不是丢弃诊断。

**空向量回退是防御守卫、当前 lower 路径不可达**：`CoreLowerError::Semantic` 只在
`crates/sico-ir/src/lower.rs:296` 构造，且位于 `if !analysis.is_success()` 之后（`lower.rs:295`）；
而 `Analysis::is_success()` 就是 `self.diagnostics.is_empty()`
（`crates/sico-semantics/src/diagnostics.rs:19-21`），因此「有拒绝却零诊断」的 `Semantic` 错误
**不可能**由当前 lower 路径产生。该分支保留为防御守卫：若未来新增的构造点绕过
`is_success()` 直接构建零诊断 `Semantic`，CLI 不会静默打印空串；同时它保持
「真意外」契约并与 `Frontend(_)` 分支同型。本片不主张它现在可达。

**不改什么**：语义门拒绝的构造集合不变（不改 checker/IR）；任何诊断的 `code`/`message`/`range`
逐字保留；`Unsupported`、`Frontend`、`InvalidIr` 分支输出逐字不变；退出码机制不变
（拒绝仍走 `EXIT_COMPILE_DIAGNOSTIC = 120`）。

## 2. 修复前复现（dev base，二进制 `cargo build -p sico-cli`，debug）

| `sico eval` | 修复前输出（stderr） | 退出码 | 到达分支 |
|---|---|---|---|
| `"hello"` | `sico: eval expression is not valid: semantic gate failed unexpectedly with 1 diagnostic(s)` | 120 | **Semantic（缺陷）** |
| `true` | `… semantic gate failed unexpectedly with 1 diagnostic(s)` | 120 | **Semantic（缺陷）** |
| `none` | `… semantic gate failed unexpectedly with 1 diagnostic(s)` | 120 | **Semantic（缺陷）** |
| `1 < true` | `… semantic gate failed unexpectedly with 1 diagnostic(s)` | 120 | **Semantic（缺陷）** |
| `5 - 3` | `… unsupported core expression at bytes 38..43` | 120 | `Unsupported`（不变） |
| `unknown` | `… unsupported unresolved value unknown at bytes 38..45` | 120 | `Unsupported`（不变） |
| `1 / 0` | `… frontend gate failed unexpectedly` | 120 | `Frontend`（不变） |
| `40 + 2` | 编译通过，随后 `sico-runner executable not found …`（本机无 runner） | 127 | —（干净对照） |

`lower_error` 的全部调用点：`lib.rs:451`（`lower_core_modules` build 前段）、`lib.rs:526`
（`prepare_source_bytes`）、`run.rs:666`（`eval_constant`，`sico eval`/REPL 的编译入口）。
其中 `eval_constant` 是**用户可达**触发：它直接调 `lower_core`（`sico-ir/src/lower.rs:209`），
`lower_core` 先跑语义门（`lower.rs:296` 失败即 `CoreLowerError::Semantic(...)`），因此语义拒绝
不经 `sico check` 前置拦截即可到达 `lower_error`。

## 3. 修复后行为（同一二进制重建）

| `sico eval` | 修复后输出（stderr） | 退出码 |
|---|---|---|
| `"hello"` | `… E2001 eval.sico:2:10 expected Int, found Text` | 120 |
| `true` | `… E2001 eval.sico:2:10 expected Int, found Bool` | 120 |
| `none` | `… E2001 eval.sico:2:10 expected Int, found Option[<unknown>]` | 120 |
| `1 < true` | `… E2001 eval.sico:2:10 expected Int, found Bool` | 120 |
| `5 - 3` | `… unsupported core expression at bytes 38..43`（逐字不变） | 120 |
| `unknown` | `… unsupported unresolved value unknown at bytes 38..45`（逐字不变） | 120 |
| `1 / 0` | `… frontend gate failed unexpectedly`（逐字不变） | 120 |
| `40 + 2` | 编译通过（对照不变） | — |

`E2001 eval.sico:2:10` 与 `sico check` 对同源（`function main() returns Int: return "hello"`）的文本输出
**完全一致**：`E2001 {file}:2:10 expected Int, found Text`，稳定码、消息、span 三者齐备。

## 4. 可达性说明（M92 未合并的约束）

base `dev` 上 M92 的二元 `-` 拒绝（E2001）**尚未合并**，故 `sico eval "5 - 3"` 在 dev 仍走
`Unsupported` 路径（旧 `unsupported core expression`），**不经过** `Semantic` 分支。因此本片
**端到端**用类型不匹配拒绝证明 `Semantic` 分支的渲染：`"hello"`/`true`/`none`/`1 < true` 在
`eval` 合成的 Int 返回函数里都是语义门拒绝（`E2001 TYPE_MISMATCH`），修复前打到 fallback、
修复后渲染真实诊断。**M92 合并后** `sico eval "5 - 3"` 会经 `Semantic` 分支携带 E2001
（二元 `-`）到达同一渲染代码——本修复不特判 `-`，渲染路径逐字相同，属同一代码路径、只是诊断载荷不同。
即：本片在 dev 上端到端证明的是「`Semantic` 分支渲染真实诊断」，`5 - 3` 的 minus 特定拒绝是
同一分支、待 M92 合并后自然获得同样渲染（无额外代码改动）。

## 5. 回归测试（CLI 级，非仅非零退出）

`crates/sico-cli/tests/cli.rs::eval_renders_semantic_gate_diagnostic_instead_of_fallback`：

- `sico eval "\"hello\""`：断言退出码 `120`，且 stderr 含 `E2001`、`expected Int, found Text`、
  `eval.sico:2:10`（span），**不含** `gate failed unexpectedly`——修复前该断言失败（打到 fallback）。
- 对照 `sico eval "40 + 2"`：stderr 不含 `eval expression is not valid`（干净表达式通过语义门；
  runner 可有可无，断言与 runner 存在性无关，稳健）。

## 6. 验证

| 检查 | 结果 |
|---|---|
| `cargo test -p sico-cli`（msvc 1.100.0，`CARGO_TARGET_DIR=/c/sico-target-wt100`） | 全绿：lib 8、checked_result_seam 1、cli 13（含新测试）、harness_profile 5、modules_command 14、packages_command 1、packages_resolve 3、test_command 2、tetris_vision_chain 2；generate_* 3 项 ignored |
| `cargo clippy -p sico-cli --all-targets -- -D warnings` | 无警告 |
| `cargo fmt -p sico-cli -- --check` | 干净 |
| `tools/verify.ps1 -Scope docs` | **PASS**（`VERIFY_OK`）：validate-step-0124、validate-v1-version-single-source、user-guide switcher、status-truth guard、git diff --check、validate-release-gate-contract 全过 |

runner 依赖说明：`checked_result_seam`、`test_command` 需要 `sico-runner` 二进制。本 worktree 的
`runner/sico-runner` 源码与主 checkout **逐字节相同**（`diff -rq` 无差异），故验证使用主 checkout
当日（2026-12-21）构建的 debug runner（`D:\SorftWare\sico\runner\sico-runner\target\debug\sico-runner.exe`），
复制到本 worktree 的 `runner/sico-runner/target/debug/`（gitignored，不提交）。runner 源码不在本片
范围、未改动。

## 7. 残余与声明

- 本片不改 `sico check` 的 `emit_semantic_result`（该通道本就渲染诊断），仅对齐 `lower_error`
  的 `Semantic` 分支到同形；`Unsupported`/`Frontend`/`InvalidIr` 输出逐字不变。
- 多诊断（`Vec<SemanticDiagnostic>`）以 `; ` 单行连接，稳定码与消息逐个保留；与 `sico check`
  每诊断一行的风格不同，但 `lower_error` 是内联到 `sico: cannot lower …:` 前缀的单字符串，
  单行更可读，且不丢弃任何诊断。
- 空 `Semantic` 向量保留 `semantic gate failed unexpectedly`，与 `Frontend` 分支同型；它是
  **防御守卫**——当前 lower 路径构造 `CoreLowerError::Semantic` 时必先过
  `if !analysis.is_success()`（`crates/sico-ir/src/lower.rs:295-296`），而
  `is_success()` 即 `diagnostics.is_empty()`（`crates/sico-semantics/src/diagnostics.rs:19-21`），
  故零诊断 `Semantic` 今天不可达；守卫仅为防止未来构造点静默打印空串。
