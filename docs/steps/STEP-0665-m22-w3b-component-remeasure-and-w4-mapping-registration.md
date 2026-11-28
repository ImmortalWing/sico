# STEP-0665: M22 W3-b 组件面当前源快照复测与 W4 拒绝映射注册

> - status: measurement + mapping contract complete locally; W4 未收口（由 STEP-0667 收口）
> - date: 2026-11-28
> - evidence: `internal-fixture`（Windows x64 / Rust 1.100.0 MSVC / wasmparser 0.253.0）
> - scope: W3-b 组件面 42 条 accepted 复测（当前源快照）+ W4 新固定五源码快照全量重测 + 7 条拒绝对映射注册
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 目标与判定

STEP-0664 后遗留两个事实：① W3-b 组件面冻结报告 `selfhost/w3b-component-parity-v1.json`（13 component-equal / 29 guest-domain）绑定旧源快照，parser/codegen 推进后需要当前源快照的复测；② W4 剩余 7 条 structural 未归因。本片回答：当前源快照下 42 条 accepted 的组件面现状如何，7 条 structural 在新快照下的实测 guest 诊断码是否可与 Rust 冻结期望登记为拒绝对等价类。

## 2. 实施

### 2.1 W3-b 组件面复测

[`tools/measure-m22-w3b-components.py`](../../tools/measure-m22-w3b-components.py) 新增 `--allow-source-drift`（默认 fail-closed 不变；语料冻结源摘要移动时必须显式允许才能测量，报告逐条记录 `source_drift`）。复测走既有 ignored 探针 `w3b_measure_accepted_corpus_component_parity`（真实 runner 执行 guest `--emit-component-hex`，Rust 侧 `sico build --profile script-v0`）：

- `W3B_DONE accepted=42 measured=42`；
- **17 条 `component-equal-frozen-drift`**：guest 字节 == Rust 字节、两侧 `wasmparser::Validator` 接受、相对 v0 冻结摘要为 frozen-drift；
- **25 条 `guest-domain` typed 拒绝**（CALL-ARGUMENT 5、EXPRESSION 5、STATEMENT 4、CALL-TYPE 3、CONSTRUCT-VALUE 3、CALL-SHAPE 2、GWPACK-OTHER 1、CALL-TARGET 2）；
- 42 条 digest 均为 frozen-drift；2 条 source drift；
- 探针自判 `W3B_NOT_CLOSED`；
- 冻结报告 `selfhost/w3b-component-parity-v1.json`（旧快照 13/29）**未改写**；本次证据存 [`w3b-component-measure-step0665.json`](../../docs/evidence/m22/w3b-component-measure-step0665.json) 与同名 `.log`。

### 2.2 W4 新固定快照重测与映射注册

STEP-0663/0664 的固定快照绑定旧 parser；本片按当前五源码（`compiler.sico` / `compiler_lexer.sico` / `compiler_parser.sico` / `parser.sico` `d7c4fa8a…` / `codegen.sico`）重建 guest Component（`651eb4e6…`），对 check-refused 162 条全量重测，保存时点结果 **160 exact / 2 structural / 0 zero**（[`w4-check-refusal-reconcile-step0665-final.json`](../../docs/evidence/m22/w4-check-refusal-reconcile-step0665-final.json)；当时 driver 注册 timeout 为 10 s 口径）。

STEP-0664 列名的 7 条 structural 在新快照下的实测 guest 诊断码为：

| Rust 冻结期望 | guest 实测 | 语料路径（代表） |
|---|---|---|
| `E2011` | `ERR:E-SH-IR-CONSTRUCT-FIELD` | `record-refusal-unknown-field` 族（unknown-field.sico） |
| `E2011` | `ERR:E-SH-IR-TYPE-MISMATCH` | `record-refusal-unknown-access.sico` |
| `E2001` | `ERR:E-SH-IR-CALL-TYPE` | `record-refusal-nominal.sico` |
| `E2024` | `ERR:E-SH-IR-CALL-TYPE` | `record-refusal-equality.sico` |
| `E2023` | `ERR:E-SH-IR-FIELD-IMMUTABLE` | `record-refusal-field-set.sico` |
| `E5105` | `ERR:E-SH-IR-EXPRESSION` | `scope-nesting-limit.sico` |
| `E7002` | `ERR:E-SH-IR-EXPRESSION` | `cross-payload-guard-stale-result.sico` |

7 对全部为**双侧拒绝**（Rust 冻结 verdict = REFUSED，guest = typed 拒绝），只注册映射、不实现旧语法也不改写诊断。[`selfhost/corpus-parity-map-v1.json`](../../selfhost/corpus-parity-map-v1.json) 新增 7 条 `grain=refined` 条目，source 均引用本片固定快照实测。其中前 5 对注册后即按 exact 计入保存报告；`E5105`/`E7002` 两对的映射注册发生在报告保存之后（证据为同一批实测 outcome），保存的 `final.json` 保留注册前分类、**不回写**。

注意：`E2023` 在 0663 旧快照观察为 `TYPE-MISMATCH`，新快照实测为 `FIELD-IMMUTABLE`；映射按新快照实测注册，不沿用旧快照观察。

## 3. 重分类复算

按当前 `corpus-parity-map-v1.json` 对 0665 保存的同一批 outcome 调用 [`tools/reconcile-m22-w4-refusals.py`](../../tools/reconcile-m22-w4-refusals.py) 的同一 `classify` 函数复算（不重跑 guest）：**162 exact / 0 structural / 0 zero**。该复算可由保存的 `step0665-final.json` + 当前映射文件直接重放；不产出单独 artifact，其当前源快照的独立证实由 STEP-0667 全量复测承担（162/162 exact，校验 exit 0）。

driver timeout 在本片保存后由 10 s 口径改为 runner 默认 150 s（fuel 800e9 / 2560 MiB / 128 MiB hostcall 不变）；按 fail-closed 设计，对 0665 旧报告重跑 `--validate-report` 会拒绝预算口径不匹配，属预期行为而非证据失效。

## 4. 复现

```powershell
python tools/measure-m22-w3b-components.py --allow-source-drift
python tools/reconcile-m22-w4-refusals.py --corpus check --out <csv> --json-out <json>
```

（0665 时点 W4 校验在其保存口径下执行；映射注册与 timeout 变更见 §2.2/§3。）

## 5. 边界

- W3-b 仍 **未收口**：42 条 digest 均为 frozen-drift，逐字节等价不作为验收口径（2026-11-28 修正案以 v1 语料 + 语义等价 + `wasmparser` + `B == C` 为准）；17/42 只登记为测量值；
- W4 span 轴仍 `not-comparable`；31 条 SCRIPT_ABI 仍 `not-guest-reachable`；语料基线 193/178 漂移仍待正式对齐登记；
- 未改 parser/codegen、冻结语料、Runtime 限额或七门定义；未 commit/push；
- **M22 overall 仍 NO-GO。**
