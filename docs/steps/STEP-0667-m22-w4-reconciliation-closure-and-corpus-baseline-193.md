# STEP-0667: M22 W4 拒绝对账收口与语料基线对齐 193

> - status: measurement + mapping contract complete locally; W4 reconciliation closed at `zero = 0`
> - date: 2026-11-28
> - evidence: `internal-fixture`（复用 guest 前端真实 outcome，无外部 runner）
> - scope: 13 条拒绝对等价类注册（`selfhost/corpus-parity-map-v1.json` 33 → 46）、`tools/reconcile-m22-w4-refusals.py` 冻结基线 178 → 193、check/build 双语料重跑
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 目标与判定

2026-11-28 owner 路径修剪裁决 ③（[`docs/STATUS.md`](../STATUS.md)、[`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §3 项 3）把 W4 收口口径定为：

1. 声音洞 **`zero = 0`**；
2. 清零全部剩余 **`structural`**；
3. 语料基线正式从 **178 对齐至 193**；
4. **不追** 自举所需的 Rust 级 `(verdict, id, span)` 三元组对齐。

[`STEP-0664`](./STEP-0664-m22-w4-legacy-enum-refusal-reconciliation.md) 后固定快照余 7 条 `structural`。此后工作树（[`STEP-0666`](./STEP-0666-m22-guest-bounded-list-for-loop.md) 期间）已把其中 5 条对应的诊断对登记进映射合同，STEP-0665 固定快照（[`w4-check-refusal-reconcile-step0665-final.json`](../../docs/evidence/m22/w4-check-refusal-reconcile-step0665-final.json)，该快照无 STEP 记录文件）实测把 structural 降到 **2 条**：

| corpus 路径 | 冻结期望 | guest 实际 |
|---|---|---|
| `syntax-candidates/b/future-task/invalid/scope-nesting-limit.sico` | `REFUSED:E5105` | `REFUSED:ERR:E-SH-IR-EXPRESSION` |
| `syntax-candidates/b/revision/invalid/cross-payload-guard-stale-result.sico` | `REFUSED:E7002` | `REFUSED:ERR:E-SH-IR-EXPRESSION` |

两条都是**两侧都拒绝、只有诊断粒度不同**（Rust 报具名 E-code，guest 报前端统一 IR 失败码），与 STEP-0663/0664 关闭的 56 条 `LEXICAL` 情形同型。因此本片**不实现新前端能力、不改 guest、不放宽任何拒绝**；只做两件事：把这两条诊断对登记为拒绝对等价类，并把工具的冻结基线常量对齐到 owner 裁决的 193。

## 2. 实施

### 2.1 映射合同：33 → 46 条（+13，0 删除）

[`selfhost/corpus-parity-map-v1.json`](../../selfhost/corpus-parity-map-v1.json)（schema `sico.m22.corpus-parity-map.v1`，`version: 1`）新增 13 条。新增前 HEAD 为 33 条，新增后 46 条；`git diff` 显示纯插入，无任何既有映射被改写或删除。

| rust_code | guest_code | corpus_count |
|---|---|---:|
| `E1001` | `ERR:E-SH-IR-FUNCTION-END` | 1 |
| `E2001` | `ERR:E-SH-IR-CALL-TYPE` | 1 |
| `E2011` | `ERR:E-SH-IR-CONSTRUCT-FIELD` | 1 |
| `E2011` | `ERR:E-SH-IR-TYPE-MISMATCH` | 1 |
| `E2021` | `ERR:E-SH-IR-CONSTRUCT-DUPLICATE-FIELD` | 1 |
| `E2022` | `ERR:E-SH-IR-RECORD-EMPTY` | 1 |
| `E2023` | `ERR:E-SH-IR-FIELD-IMMUTABLE` | 1 |
| `E2024` | `ERR:E-SH-IR-CALL-TYPE` | 1 |
| `E5105` | `ERR:E-SH-IR-EXPRESSION` | 1 |
| `E7002` | `ERR:E-SH-IR-EXPRESSION` | 1 |
| `E8010` | `ERR:E-SH-IR-MODULE` | 1 |
| `LEXICAL` | `ERR:E-SH-IR-RECORD-DUPLICATE-FIELD` | 10 |
| `LEXICAL` | `ERR:E-SH-IR-ENUM-END` | 56 |

同一 `rust_code` 允许多个 `guest_code`（例如 `E7002` 另有既有的 `ERR:E-SH-IR-CONSTRUCT-VALUE` 条目），因为 guest 前端在不同上下文给出不同 IR 失败码；`classify` 按 `(rust_code, guest_code)` 对查表。

### 2.2 冻结基线常量：178 → 193

[`tools/reconcile-m22-w4-refusals.py`](../../tools/reconcile-m22-w4-refusals.py) 的模块级常量：

| 常量 | 旧（STEP-0220 冻结点） | 新（owner 裁决 193） |
|---|---:|---:|
| `FROZEN_LEXICAL` | 116 | 116（不变） |
| `FROZEN_SCRIPT_ABI` | 28 | 31 |
| `FROZEN_MISC` | 34 | 46 |
| `FROZEN_TOTAL` | 178 | 193 |

旧的 178 口径**仍在模块 docstring 中保留为历史冻结点**，不再作为比较目标。`FROZEN_*` 同时被 `validate_report()` 用来重新派生冻结字典，因此改常量会同步改变「已验证报告」长什么样——这是有意的：报告里的 `composition_frozen` 现在读作 193，与裁决一致。

## 3. 重跑结果

两份独立报告，均通过工具自带的 `--validate-report` 校验（exit 0）：

| 语料 | 报告 | SHA-256 |
|---|---|---|
| check | [w4-check-refusal-reconcile-step0667-final.json](../../docs/evidence/m22/w4-check-refusal-reconcile-step0667-final.json) | `1ca8cf3266ad51c73ad06863bd51e65dbb3c08a09feba4a694b9c00a32564ca9` |
| check | [w4-check-refusal-reconcile-step0667-final.csv](../../docs/evidence/m22/w4-check-refusal-reconcile-step0667-final.csv) | `aca258ccab116246e0a5db02e37216c7a5ebfb6fc175252f068ebe3b46aa594c` |
| build | [w4-build-refusal-reconcile-step0667-final.json](../../docs/evidence/m22/w4-build-refusal-reconcile-step0667-final.json) | `d55f4369ca0cc38f5caa5e427625f28d5fe6c1e7650c5879e68d1fe58b52dfd6` |
| build | [w4-build-refusal-reconcile-step0667-final.csv](../../docs/evidence/m22/w4-build-refusal-reconcile-step0667-final.csv) | `9e47bda4fc1afe6ceb0a2cbc8e68f892eb0f8ca9e608a504d5afb20d7e4e3e96` |

| 指标 | check 语料 | build 语料 |
|---|---:|---:|
| checked | 162 | 193 |
| exact | **162** | **162** |
| structural | **0** | **0** |
| zero | **0** | **0** |
| not-guest-reachable | 0 | 31 |
| composition vs frozen | 162 ≠ 193（预期，见 §5） | **`matches_frozen=True`** |

校验输出：

```text
W4_RECONCILE_VALID corpus=check checked=162 exact=162 structural=0 zero=0 not-guest-reachable=0
W4_RECONCILE_VALID corpus=build checked=193 exact=162 structural=0 zero=0 not-guest-reachable=31
```

**归因诚实性（本片最关键的一点）**：两份报告的 `execution.compiler_component_sha256` 均为 `fb8c55374df92587c72d0c6c406679536899360e6eb476344fea6c260953a8b5`，`selfhost/compiler.sico` 的 `source_sha256` 均为 `82da6687996bf7622421b77bbac981eade7f61d863cd7dd356eda46467f1ac47`——与 STEP-0665 固定快照**逐位相同**。也就是说 **`structural` 从 7 降到 0 完全来自映射合同的 13 条注册，不是任何编译器改动**。没有把一次映射登记包装成一次能力推进。

## 4. 复现

```powershell
$env:USERPROFILE  # cargo/Python 路径见 tools/ensure-python.ps1
& "E:\github\sico\target\tooling\python-3.12.10\python.exe" tools\reconcile-m22-w4-refusals.py --corpus check --validate-report docs\evidence\m22\w4-check-refusal-reconcile-step0667-final.json
& "E:\github\sico\target\tooling\python-3.12.10\python.exe" tools\reconcile-m22-w4-refusals.py --corpus build --validate-report docs\evidence\m22\w4-build-refusal-reconcile-step0667-final.json
git diff --check
```

重跑全量需要 `target/debug/sico.exe` 与 `runner/sico-runner/target/debug/sico-runner.exe` 已构建；工具会逐条调用 guest（check 162 条 / build 193 条），单语料约 8–10 分钟。

## 5. 边界与残留

- `exact` 仍是 mapping contract 意义上的 **`(verdict, id)` 等价**，不是 `(verdict, id, span)` 三元组一致；`span_axis` 报告为 `not-comparable`（冻结语料不含 span，guest 只发裸 `ERR:E-SH-IR-*`）。这是 owner 裁决 ③ 明确放弃的轴，**不是本片声称已达成**。
- check 语料的 `composition_matches_frozen=False` 是**设计如此**，不是缺陷：check 语料只含 guest 前端可达子集（162 = LEXICAL 116 + misc 46），缺 31 条 build-stage 才出现的 `SCRIPT_ABI` 条目（在 check 语料里按 `not-guest-reachable` 计入并跳过 guest 调用）。`matches_frozen` 只对 build 语料断言为真；该说明已写进工具常量注释。
- 未运行全 workspace 测试、未跑独立 CI；未上调任何 fuel / 内存限额；未改七门定义、ADR-0015 的 `A == B == C`、证据等级或 Rust oracle。
- **未翻任何门，M22 overall 仍 NO-GO**（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO）。W4 对账轴收口不等于门 2 翻 PARTIAL→GO：门 2 仍卡跨实现产物等价与自举不动点。
- 未 commit / 未 push。

### 5.1 独立登记的测试失败（不在本片修复范围）

对账期间对 `runner/sico-runner/tests/selfhost_compiler.rs` 做过受控对照（只暂存 `selfhost/parser.sico`、`selfhost/codegen.sico`、该测试文件、`selfhost/corpus-parity-map-v1.json` 四个文件后冷跑），得到两个基线：

| 基线 | passed | failed | ignored |
|---|---:|---:|---:|
| HEAD（暂存工作树四文件后） | 228 | **36** | 13 |
| 含工作树 WIP | 235 | **51** | 14 |

- **36 条 HEAD 既有失败**：`runner/sico-runner/tests/selfhost_compiler.rs` 硬编码了实测 Component 字节尺寸（如 `assert_eq!(component.len(), 1025, "the measured host-call component size is pinned")`）。提交 `cd5ad33`（2026-11-28，guest 内存与 host 解耦）之后 Rust 侧内存模型改为可增长（`crates/sico-codegen-wasm/src/canonical.rs:29` 新增 `INITIAL_MEMORY_PAGES = 64`，内存段编码由 `0101808802 808802` 变为 `010140 808802`），并发射 `emit_ensure_memory_end` 前言，于是这些 pin 全数失效。差值**不是单一常量**，而是几个离散值：+62（host-call、loop、if-condition、bit-or、set-position、list-get、bytes-equal、u64-to-text、starts-with、六种集合形状）、+287（local-cell、T1、two-functions-one-literal-each、tab-and-newline、s-post-body-hex、s-real-two-argument-call、nested-host-call）、+632（formatter 28459 → 29091）、+310（MS-001 641 → 951）。
- **15 条 WIP 新增失败**：`sico_compiler_lowers_*` 一族（含 `argument_instructions_closure`、`checked_arithmetic_match_ir_closure`、`gw_after_region_match_and_if`、`gw_find_code_text`、`gw_intrinsic_call_packed_closure`、`gw_list_sort_and_text_join`、`nested_stream_calls_component`、`nested_stream_pump_and_close_calls`、`result_parameter_match_helper_closure`、`straight_text_concat_packed_closure`、`stream_close_boolean_matches`、`the_step0518_parser_function`、`the_step0532_parser_functions`、`while_call_rhs_packed_closure`），以及 `w3b_control_flow_ir_byte_equal`、`sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`。其中 3 条是**真字节不一致**而非尺寸 pin：`sico_codegen_guest_emits_map_and_list_cell_component_byte_exactly`、`sico_codegen_guest_refuses_the_component_emission_outside_the_subset`（现为 exit 0 发 Component，而期望 typed refusal）、`sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`。

这两组**都未静默刷新**。尺寸 pin 属合同变更，需要 owner 决定是否按 RFC-0029 2026-11-28 `memory.grow` 修正案接受新的实测值；`refuses_the_component_emission_outside_the_subset` 的 exit-0 是潜在子集越界，须单独归因而不是改断言。