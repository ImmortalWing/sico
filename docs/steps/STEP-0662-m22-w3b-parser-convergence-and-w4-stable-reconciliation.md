# STEP-0662: M22 W3-b 解析器收敛与 W4 固定快照对账

> - status: implementation + local verification complete; W3-b/W4 remain open
> - date: 2026-11-28
> - evidence: `internal-fixture`（Windows x64 / Rust 1.100.0 MSVC / wasmparser 0.253.0）
> - scope: `selfhost/parser.sico` 三处有界解析修复、runner 差分回归、W3-b 全量重测、W4 固定源码快照对账与文档登记
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 目标

在 STEP-0661 的独立验收轴基础上，继续收敛 guest 前端，并消除 W4 对账中因驱动默认燃料和源码快照漂移造成的伪分类：

1. 修复 checked 算术左侧嵌套用户调用操作数；
2. 修复嵌套 `if` 两臂返回时的尾部闭合传播；
3. 让窄 `control_if` 路由对嵌套 Result-variant `if` 主动 decline，由已支持的通用路由接管；
4. 用固定五源码 guest Component 直接执行 `sico-runner`，全量重测 check-refused 162 条；
5. 重测 42 条 accepted W3-b 语料的组件字节、validator、冻结漂移和真实 typed outcome 四轴。

本片不修改冻结 manifest、Runtime 限额、WIT、产品 codegen、七门或 ADR-0015。

## 2. 实施

### 2.1 guest 解析器

修改 [`selfhost/parser.sico`](../../selfhost/parser.sico)：

- `gw_checked_add_subject_packed` 增加左侧嵌套调用操作数路径，与既有右侧路径对称：识别声明用户函数和已接受 intrinsic，调用 `gw_call_chain_packed`，校验返回 kind，并填充左侧值、JSON、指令数和完成标记；
- `gw_tail_close_probe` 在探测到 `case` / `else` / `end` 时返回闭合，避免嵌套 `if` 的两臂返回被误判为尾部未闭合；
- `control_if_function_ir` 对窄路由不支持的嵌套 `if` 返回 `SKIP:CONTROL-IF-DECLINED`，由 `general_while_function_ir` 接管，而不是直接拒绝。

三处修复均在既有子集内，不新增语言表面。

### 2.2 runner 差分回归

在 [`runner/sico-runner/tests/selfhost_compiler.rs`](../../runner/sico-runner/tests/selfhost_compiler.rs) 新增：

- `w3b_checked_arithmetic_nested_user_operands_byte_equal`
- `w3b_nested_if_both_arms_return_byte_equal`
- `w3b_recursion_depth_full_file_byte_equal`

三项均要求 guest 与 Rust canonical IR 逐字节相同；嵌套算术用例还要求 Component 逐字节相同并通过 `wasmparser::Validator`。

### 2.3 W4 固定快照驱动

修改 [`tools/reconcile-m22-w4-refusals.py`](../../tools/reconcile-m22-w4-refusals.py)：

- 先把 `compiler.sico`、`compiler_lexer.sico`、`compiler_parser.sico`、`parser.sico`、`codegen.sico` 构建为一个固定 guest Component；
- 记录五源码 SHA-256、Component SHA-256、语料 SHA-256 和实际 runner 限额；
- 通过 `sico-runner --fuel 800000000000` 直接执行，源码走 stdin；
- 报告 schema 为 `sico.m22.w4-refusal-reconcile.v1`；
- 校验完整语料覆盖、执行身份、逐条分类和汇总计数，拒绝未知字段与摘要漂移；
- 默认只读；`--update` 仍需显式 `--freeze-out`，拒绝覆盖既有文件和写入 `selfhost/` 冻结语料空间。

本片未执行 `--update`。

## 3. 实测结果

### 3.1 定向回归

| 测试 | 结果 |
|---|---|
| `w3b_checked_arithmetic_nested_user_operands_byte_equal` | PASS（5.15 s） |
| `w3b_nested_if_both_arms_return_byte_equal` | PASS（4.71 s） |
| `w3b_recursion_depth_full_file_byte_equal` | PASS（4.87 s） |
| runner `cargo clippy --test selfhost_compiler -- -D warnings` | PASS |
| runner `cargo fmt --all -- --check` | PASS |
| `git diff --check` | PASS |

完整 W3-b 过滤回归为 **34 passed / 1 failed / 2 ignored**。唯一失败是既有 `w3b_record_comparison_projection_full_file_byte_equal`，不是本片三处修复引入。

### 3.2 记录投影既有缺陷的独立基线

失败用例 `locals-only` 的 guest IR 在 `project` 前多发一个 `read_local named Point`：

```text
guest: construct Point(result 3) -> read_local(local 3, result 4) -> project(base 4, result 5)
Rust:  construct Point(result 3) -> project(base 3, result 4)
```

为排除本片修改污染，使用 `git show HEAD:selfhost/<name>` 建立隔离的 HEAD2 五源码快照，并分别构建：

| 快照 | compiler Component SHA-256 | `locals-only` IR SHA-256 |
|---|---|---|
| HEAD2 parser `0b9f6d58…` | `248b42989176ce921eaac06eab46d66595cfeb13568c11d98ce68fa9a89f96b2` | `9471e8a70cbbeb6b20c2b9a0d953bd7b2c0a6e32574562d840fc090bcfbf9e69` |
| 当前 parser `90526b3c…` | `47a24f6ac1bd1900675de1ee20c74035c7440d8613fcf0646a683de533ff0052` | `9471e8a70cbbeb6b20c2b9a0d953bd7b2c0a6e32574562d840fc090bcfbf9e69` |

两份 IR 均为 3,194 B 且逐字节相同，证明该差异在 HEAD 已存在。后续修复必须区分同块 SSA 值复用与跨块 local 物化，不能简单删除所有 `read_local`。

### 3.3 W3-b 全量重测

版本化报告：[`selfhost/w3b-semantic-parity-v1.json`](../../selfhost/w3b-semantic-parity-v1.json)，SHA-256 `669eaba907699a2a6af71f2ce632f920d6063db6bcbf0fef8fcb924fd06fa2a0`。

| 轴 | 结果 |
|---|---:|
| Rust 组件 validator | **42/42 accepted** |
| guest 组件可发射且 validator accepted | **15/42** |
| guest/Rust 当前组件字节相等 | **15/42** |
| guest 组件不可用 | **27/42** |
| Rust 相对 v0 冻结摘要 drift | **42/42** |
| 已执行语义 case | **45/45 equal** |
| 语义 case not-run | **81** |
| v0 严格组件相等 | **0/42，保持不变** |

相对 STEP-0661，guest 可发射组件增加 2 条，已执行语义 case 增加 6 条。剩余 27 条按诊断族登记，未把 typed 拒或未执行输入计作通过。

### 3.4 W4 check-refused 全量对账

固定快照身份：

- 五源码中的 parser SHA-256：`90526b3ccc137c2607d7e3d441e7e601e0d9e9ab3c742eae7b0d3ede47f31229`；
- guest Component SHA-256：`47a24f6ac1bd1900675de1ee20c74035c7440d8613fcf0646a683de533ff0052`；
- check corpus SHA-256：`7ff05ff4eace76537021bbcb7fd3e1fffbb0857db5c790fce355a07819cb8ad4`；
- runner：fuel `800000000000`、内部 timeout `10000 ms`、memory `2684354560 B`、hostcall fuel `134217728`。

| 分类 | 条数 |
|---|---:|
| exact | **95** |
| structural-unmapped | **63** |
| zero-lowered | **4** |
| 合计 | **162** |

63 条 structural 的实际诊断分布：

| guest 诊断 | 条数 |
|---|---:|
| `ERR:E-SH-IR-ENUM-END` | 56 |
| `ERR:E-SH-IR-CALL-TARGET` | 2 |
| `ERR:E-SH-IR-TYPE-MISMATCH` | 2 |
| `ERR:E-SH-IR-EXPRESSION` | 1 |
| `ERR:E-SH-IR-CONSTRUCT-FIELD` | 1 |
| `ERR:E-SH-IR-CALL-TYPE` | 1 |

4 条 `zero-lowered` 为：

- `syntax-candidates/b/indentation/invalid/zero-indent-recovery-declaration.sico`（Rust E1001）
- `tests/end-to-end/modules-report/math_util.sico`（Rust E8010）
- `tests/end-to-end/record-refusal-duplicate-field.sico`（Rust E2021）
- `tests/end-to-end/record-refusal-empty.sico`（Rust E2022）

全量命令按设计返回 exit 1，因为存在 4 条 zero；产物写完后独立执行 `--validate-report` 返回 exit 0：

```text
W4_RECONCILE_VALID corpus=check checked=162 exact=95 structural=63 zero=4 not-guest-reachable=0
```

STEP-0600 已证明三条 `scope-nesting-limit.sico` 在 800B 燃料下会快速返回 typed 拒；本次固定 800B 驱动下它们均为 exact，不再是历史 `sico run` 默认 10M 燃料造成的伪 zero-fuel。

W4 仍未闭：63 条映射 structural、4 条声音洞、span 轴不可比、31 条 SCRIPT_ABI 无 guest 侧证据，且当前 build-refused 193 条与历史冻结 178 条存在语料漂移。

## 4. 复现

```powershell
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-msvc'
$env:CARGO_TARGET_DIR = 'E:/github/sico/target/ct2-msvc'
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_checked_arithmetic_nested_user_operands_byte_equal -- --exact
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_nested_if_both_arms_return_byte_equal -- --exact
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_recursion_depth_full_file_byte_equal -- --exact
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_record_comparison_projection_full_file_byte_equal -- --exact
cargo clippy --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- -D warnings
cargo fmt --manifest-path runner/sico-runner/Cargo.toml --all -- --check
python tools/measure-m22-w3b-semantics.py --report-only selfhost/w3b-semantic-parity-v1.json
python -m py_compile tools/reconcile-m22-w4-refusals.py
$env:SICO_CLI = 'E:/github/sico/target/ct2-msvc/debug/sico.exe'
$env:SICO_RUNNER = 'E:/github/sico/runner/sico-runner/target/debug/sico-runner.exe'
python tools/reconcile-m22-w4-refusals.py --corpus check --out target/tmp/step0662-w4-stable.csv --json-out target/tmp/step0662-w4-stable.json
python tools/reconcile-m22-w4-refusals.py --corpus check --validate-report target/tmp/step0662-w4-stable.json
git diff --check
```

W3-b 报告验证器按设计返回 exit 2 / `W3B_SEMANTIC_NOT_CLOSED`，因为仍有 27 条 guest 无组件；W4 全量命令按设计返回 exit 1，因为存在 4 条 zero。两者都不是验证器损坏。

## 5. 门状态与后续

- 门 1/5 GO；门 2 PARTIAL；门 3/6/7 NO-GO；门 4 不沿用 GO；
- 严格 v0 W3-b 仍 **0/42**；
- W4 仍 **未闭**；
- 下一步优先修复同块 SSA 记录投影，再逐族关闭剩余 27 条 W3-b 拒绝和 W4 structural/zero；
- 未运行全 workspace、独立 CI 或完整授权 E2E；未 commit/push；
- **M22 overall 仍 NO-GO。**
