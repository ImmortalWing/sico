# STEP-0661: M22 W3-b 独立组件、validator、冻结漂移与语义执行报告

> - status: implementation + local verification complete; W3-b remains open
> - date: 2026-11-28
> - evidence: `internal-fixture`（Windows x64 / Rust 1.100.0 MSVC / wasmparser 0.253.0）
> - scope: 只改测量工具、runner 测试与版本化报告；不改 selfhost 热文件、冻结 manifest、Runtime 限额、WIT、产品 codegen 或 CI

## 1. 目标

执行 Core contract optimization Phase 2 的验收轴拆分，并补上 STEP-0660 明确遗留的“42 条 guest Component parity 未对修复后的 Rust oracle 重测”边界。

同一批 42 条 accepted 记录必须独立回答：

1. guest 与 Rust 当前生产组件是否字节相同；
2. Rust 当前组件相对 v0 冻结摘要是否漂移；
3. guest 与 Rust 组件是否分别通过 `wasmparser::Validator`；
4. 在同一有界 `ScriptInput` 上，两侧真实 runner 的 typed `RunOutcome` 是否一致。

本片不把开发期语义探针当作完整 E2E，也不改变历史 ADR-0015 或严格冻结门。

## 2. 实施

### 2.1 独立探针

在 [`runner/sico-runner/tests/selfhost_compiler.rs`](../../runner/sico-runner/tests/selfhost_compiler.rs) 新增 ignored 测量测试 `w3b_measure_accepted_corpus_semantic_parity`：

- Rust 轴仍从原始源码路径运行 `sico build --profile script-v0`，保留同目录 `use` 解析；
- guest 轴运行 `--emit-component-hex`；
- 两侧非空组件分别送 validator，不再以字节相等作为 validator 的前置条件；
- 三个固定有界输入：`empty`、`text`、`binary`；
- 两侧使用相同 `RunnerLimits::default()`、`FsGrants::default()`、`NetGrants::default()` 与独立 Store；
- 记录完整 typed outcome：输出字节 hex、exit code、domain code/message、trap/launch/limit 等；
- 每条记录后原子刷新报告，中断时保留已测记录；
- `SICO_M22_W3B_FILTER` 只用于局部复跑；完整报告要求 42 条且 `complete=true`。

源码身份同时记录 v0 对应的 LF canonical SHA-256 和 worktree 原始字节 SHA-256。Windows checkout 的 CRLF 差异不再误报为语义源漂移；canonical 摘要仍必须与 v0 完全一致，否则探针 fail-closed。

### 2.2 版本化报告与验证器

新增 [`selfhost/w3b-semantic-parity-v1.json`](../../selfhost/w3b-semantic-parity-v1.json)，schema 为 `sico.m22.w3b-semantic-parity.v1`，绑定：

- v0 manifest SHA-256：`dd0104978e955673b3b5f29210961320b48e79428999ea84ab03b6059bbb87c9`；
- 42 条 accepted 路径、source canonical/worktree 摘要与 v0 组件摘要；
- guest compiler 组件摘要和 5 个源文件摘要；
- 三个语义输入及其 canonical SHA-256；
- 实际 runner 限额与 default-deny 授权范围；
- 六组独立汇总轴。

新增 [`tools/measure-m22-w3b-semantics.py`](../../tools/measure-m22-w3b-semantics.py)：

- 运行完整 ignored probe；
- 严格校验顶层、记录、case、summary schema 与未知字段；
- 重算 manifest/source/input 摘要、轴判定和汇总计数；
- `--report-only` 只验证既有报告；
- `--write-artifact` 只在完整报告验证通过后复制版本化工件；
- 不重写 `script-build-corpus-v0.json` 或旧 `w3b-component-parity-v1.json`。

旧测试 `w3b_artifact_component_equal_requires_frozen_digest` 保持不变并继续通过。

## 3. 实测结果

完整 42 条测量（2026-11-28，HEAD `bf086148f0fc50085369082de2a222f1e62d399b`，工作树仅含本片与并行会话改动）：

| 轴 | 结果 |
|---|---:|
| Rust 组件 validator | **42/42 accepted** |
| guest 组件可发射且 validator accepted | **13/42** |
| guest/Rust 当前组件字节相等 | **13/42** |
| guest 组件不可用 | **29/42** |
| Rust 相对 v0 冻结摘要 drift | **42/42** |
| 已执行语义 case | **39/39 equal** |
| 语义 case not-run | **87**（29 条 guest 无组件 × 3 输入） |
| v0 严格组件相等 | **0/42，保持不变** |

29 条 guest 拒绝家族：

| 诊断 | 条数 |
|---|---:|
| `ERR:E-SH-IR-EXPRESSION` | 6 |
| `ERR:E-SH-IR-CALL-ARGUMENT` | 5 |
| `ERR:E-SH-IR-STATEMENT` | 5 |
| `ERR:E-SH-IR-CALL-TYPE` | 3 |
| `ERR:E-SH-IR-CONSTRUCT-VALUE` | 3 |
| `ERR:E-SH-IR-CALL-SHAPE` | 2 |
| `ERR:E-SH-IR-CALL-TARGET` | 2 |
| `ERR:E-SH-IR-GWPACK-OTHER` | 1 |
| `ERR:E-SH-IR-RETURN-COUNT` | 1 |
| `ERR:E-SH-IR-CALL-TARGET`（附 IR 上下文） | 1 |

这不是完整 E2E：三个输入均为通用有界探针，fs/HTTP 使用 default-deny；获授权的文件系统、回环 HTTP/TLS、stream/task 专属语料仍需逐条补测。39/39 只证明这 13 条可发射组件在已执行输入上的观察一致。

## 4. 验证

```powershell
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-msvc'
$env:CARGO_TARGET_DIR = 'E:/github/sico/target/ct2-msvc'
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_measure_accepted_corpus_semantic_parity -- --ignored --exact --nocapture
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_semantic_report_keeps_component_validator_drift_and_execution_axes_independent -- --exact
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_artifact_component_equal_requires_frozen_digest -- --exact
cargo clippy --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- -D warnings
cargo fmt --all -- --check
python tools/measure-m22-w3b-semantics.py --report-only selfhost/w3b-semantic-parity-v1.json
python -m py_compile tools/measure-m22-w3b-semantics.py
git diff --check
```

结果：

- 完整 probe：PASS，42 条全部记录；
- 新报告契约测试：PASS；
- 旧冻结摘要门测试：PASS；
- clippy `-D warnings`：PASS；
- `cargo fmt --all -- --check`：PASS；
- Python 语法与 `git diff --check`：PASS；
- 报告验证器正确汇总，但按设计返回 exit 2 / `W3B_SEMANTIC_NOT_CLOSED`，因为 29 条 guest 无组件；
- 额外变异测试确认：未知字段、无组件却声称 validator accepted、语义结果与 verdict 不一致均被拒绝；组件字节不同但两侧 validator accepted 的独立轴可合法表示。

未运行全 workspace、独立 CI 或完整授权 E2E；未 commit/push。

## 5. 门状态与后续

- 严格 v0 W3-b 仍为 **0/42**；
- Phase 2 的“三轴拆分 + 真实 typed outcome 对照”已落地；
- ADR-0015 的 `B == C` / 跨实现语义等价修订仍未完成；
- 下一步按报告中的 29 条拒绝家族推进 guest 前端能力，再补授权 E2E 与 W5/W6；
- **M22 overall 仍 NO-GO；门 2 PARTIAL；门 3/6/7 NO-GO。**
