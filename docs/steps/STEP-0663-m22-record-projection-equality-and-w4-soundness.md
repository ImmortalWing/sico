# STEP-0663: M22 记录投影、if 等值条件与 W4 声音洞收口

> - status: implementation + local verification complete; W3-b/W4 remain open
> - date: 2026-11-28
> - evidence: `internal-fixture`（Windows x64 / Rust 1.100.0 MSVC / wasmparser 0.253.0）
> - scope: `selfhost/parser.sico` 记录投影与 infix equality、runner 差分回归、W3-b 全量重测、W4 固定快照重分类
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 目标

在 STEP-0662 的实测基线上继续收敛 guest 前端，并保持失败关闭：

1. 区分同块 SSA 记录投影与跨块 local 物化，消除记录比较/复制路径的多余 `read_local`；
2. 为通用 CFG 的 `if` 条件实现窄 infix `==` 降级，与 Rust `EqualFixed` 的操作数、类型和 span 逐字节一致；
3. 关闭 W4 中 4 条 guest 未拒绝的声音洞；
4. 重测 W3-b 的组件字节、两侧 validator、冻结漂移和真实 typed outcome 四轴；
5. 用固定五源码 Component 的同一批真实 outcome，按新增证据映射重分类 W4。

本片不修改冻结 manifest、Runtime 限额、WIT、产品 codegen、七门或 ADR-0015。

## 2. 实施

### 2.1 记录投影

修改 [`selfhost/parser.sico`](../../selfhost/parser.sico) 的记录构造/投影路径：只有当前表达式值不是可复用 SSA 结果时才物化 local，再执行字段投影。`locals-only` 从

```text
construct Point(result 3) -> read_local(local 3, result 4) -> project(base 4, result 5)
```

收敛为 Rust oracle 的

```text
construct Point(result 3) -> project(base 3, result 4)
```

跨块 alias 路径仍保留必要的 local 物化，没有用“删除所有 `read_local`”的静默回退掩盖差异。

### 2.2 infix equality

新增 [`word_end_offset`](../../selfhost/parser.sico#L1037) 计算 token 的排他结束偏移；[`gw_infix_equality_packed`](../../selfhost/parser.sico#L20436) 只接受通用 CFG `if` 条件中的一个顶层 `==`：

- 两侧必须同为 `I64` 或同为 `U64`，否则 typed 拒绝；
- 空操作数、链式 `==`、`===`、`== =`、`= ==`、括号不平衡均 typed 拒绝；
- 值位置 `==` 不在本片支持范围内，仍拒绝；
- 外层 range 使用 Rust 的整条 `if` 行 range，从 `if` token 本身开始；
- 调用操作数 range 结束于最后一个 token 的排他结束位置，不吞入尾部空白；
- 只发射 canonical `equal_fixed`，不引入隐藏回退。

### 2.3 runner 差分回归

在 [`runner/sico-runner/tests/selfhost_compiler.rs`](../../runner/sico-runner/tests/selfhost_compiler.rs) 新增或更新：

- `w3b_record_comparison_projection_full_file_byte_equal`（:15355）：8 种记录投影/alias 形态的 canonical IR 全等，真实 corpus Component 全等且 validator 接受；
- `w3b_record_comparison_projection_malformations_are_refused`（:15413）：缺字段、链式投影、错误字段类型继续拒绝；
- `w3b_infix_equality_full_file_byte_equal`（:15240）：原始与括号条件 canonical IR 全等，3 个精确 range，Component 全等且两侧 validator 接受；
- `w3b_infix_equality_malformations_are_refused`（:15291）：10 个条件畸形与值位置误用均拒绝；
- `w4_structural_and_record_refusals_are_not_lowered`（:15198）：缺 `end function`、module 声明、重复 record 字段、空 record、重复 record 声明均 domain-refused。

### 2.4 W4 映射契约

[`selfhost/corpus-parity-map-v1.json`](../../selfhost/corpus-parity-map-v1.json) 只新增实测支持的 5 个映射对，覆盖 14 条语料：

- `E1001 -> ERR:E-SH-IR-FUNCTION-END`；
- `E2021 -> ERR:E-SH-IR-CONSTRUCT-DUPLICATE-FIELD`；
- `E2022 -> ERR:E-SH-IR-RECORD-EMPTY`；
- `E8010 -> ERR:E-SH-IR-MODULE`；
- `LEXICAL -> ERR:E-SH-IR-RECORD-DUPLICATE-FIELD`（10 条重复 record 声明）。

未把剩余 structural 对或 span 轴包装为 exact。

## 3. 实测结果

### 3.1 定向与过滤回归

| 验证 | 结果 |
|---|---|
| `w3b_` 过滤回归 | **37 passed / 0 failed / 2 ignored** |
| `w4_structural_and_record_refusals_are_not_lowered` | **1 passed** |
| runner `cargo fmt --all -- --check` | PASS |
| runner `cargo clippy --test selfhost_compiler -- -D warnings` | PASS |
| 根 workspace `cargo fmt --all -- --check` | PASS |
| 两个 Python 测量工具 `py_compile` | PASS |
| `git diff --check` | PASS |

### 3.2 W3-b 独立四轴

版本化报告：[`selfhost/w3b-semantic-parity-v1.json`](../../selfhost/w3b-semantic-parity-v1.json)，SHA-256 `e02c239c4b7d982144f0d4dcd2ba228e10cea1fc0a2db9dcf15225925b6d576b`。

| 轴 | 结果 |
|---|---:|
| Rust 组件 validator | **42/42 accepted** |
| guest 组件可发射且两侧 validator accepted | **16/42** |
| guest/Rust 当前 Component 字节相等 | **16/42** |
| guest 组件不可用 | **26/42** |
| Rust 相对 v0 frozen digest drift | **42/42** |
| 已执行语义 case | **48/48 equal** |
| 语义 case not-run | **78** |
| 严格 v0 Component 相等 | **0/42** |

剩余 26 条按实际诊断分族保留，未把 typed 拒或未执行输入计作通过。验证器按设计返回 exit 2 / `W3B_SEMANTIC_NOT_CLOSED`。

### 3.3 W4 固定快照

固定执行身份：

- parser SHA-256：`a7bc92ae084ef326159ce70e6e9759226f3e918d4ecbceced3ee6069aeeac062`；
- guest Component SHA-256：`32ccfce742e2bfb564e2958479e23a7aea354f1923edf94bd3aa3a169b8b8005`；
- check corpus SHA-256：`7ff05ff4eace76537021bbcb7fd3e1fffbb0857db5c790fce355a07819cb8ad4`；
- runner：fuel `800000000000`、内部 timeout `10000 ms`、memory `2684354560 B`、hostcall fuel `134217728`。

同一固定快照的 162 条真实 outcome 先在新增映射前测得 **85 exact / 77 structural / 0 zero**，中间快照保存为 [`w4-check-refusal-reconcile-step0663-post-equality.json`](../../docs/evidence/m22/w4-check-refusal-reconcile-step0663-post-equality.json)。随后仅调用对账工具同一 `classify` 函数按新映射确定性重分类，没有重跑或改写 guest outcome。

最终报告：[`w4-check-refusal-reconcile-step0663-final.json`](../../docs/evidence/m22/w4-check-refusal-reconcile-step0663-final.json)，SHA-256 `026697dca9792546b2f132faed4a1093b2aefdae0b57aa9e013e451ef27194fc`。

| 分类 | 条数 |
|---|---:|
| exact | **99** |
| structural-unmapped | **63** |
| zero-lowered / zero-failed | **0** |
| 合计 | **162** |

63 条 structural 中 56 条仍为 `ERR:E-SH-IR-ENUM-END`，其余 7 条为其他未注册诊断对。独立校验返回 exit 0：

```text
W4_RECONCILE_VALID corpus=check checked=162 exact=99 structural=63 zero=0 not-guest-reachable=0
```

W4 仍未闭：span 轴不可比、31 条 SCRIPT_ABI 无 guest 侧证据、193/178 语料漂移仍待 owner 裁决。

## 4. 复现

```powershell
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-msvc'
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_ -- --test-threads=1
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w4_structural_and_record_refusals_are_not_lowered -- --exact
cargo clippy --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- -D warnings
cargo fmt --manifest-path runner/sico-runner/Cargo.toml --all -- --check
python tools/measure-m22-w3b-semantics.py --report-only selfhost/w3b-semantic-parity-v1.json
python tools/reconcile-m22-w4-refusals.py --corpus check --validate-report docs/evidence/m22/w4-check-refusal-reconcile-step0663-final.json
git diff --check
```

## 5. 门状态与后续

- 门 1/5 GO；门 2 PARTIAL；门 3/6/7 NO-GO；门 4 不沿用 GO；
- 严格 v0 W3-b 仍 **0/42**；
- W4 声音洞已清零，但 structural/span/SCRIPT_ABI/语料漂移未闭；
- 下一步优先收敛 56 条 `ENUM-END`，再处理 W3-b 剩余 26 条与 W5/W6；
- `validate-step-0660.ps1` 未在本片重跑；v1 绑定旧 compiler SHA `2dc3921…`，当前 `sico.exe` SHA 已变为 `4c5b9bf3…`，不得把旧 v1 验证器冒充当前通过；
- 未运行全 workspace、独立 CI 或完整授权 E2E；未 commit/push；
- **M22 overall 仍 NO-GO。**
