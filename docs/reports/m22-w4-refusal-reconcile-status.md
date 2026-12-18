# M22 W4 拒绝轴对账现状（进行中）

> 状态：**进行中对账，不翻任何门**。本报告只做只读登记与现状盘点；M22 overall 仍 **NO-GO**，七门不变。
>
> 登记日期：2026-11-19。执行依据：[AGENTS.md §10.11-C](../../AGENTS.md)、[M22 计划 §3.3.7](../plans/M22-compiler-self-host.md)。
> 工具：`tools/reconcile-m22-w4-refusals.py`（新建，只读默认）。

## 1. 语料在哪

W4 的「178 条拒绝语料」在 **`selfhost/script-build-corpus-v0.json`**（schema `sico.m22.script-build-corpus.v0`，
`source_manifest_sha256 = 7ff05ff4…8ad4`）。该文件是 **build 阶段**语料：每条含
`path / source_sha256 / rust_script_build(verdict) / rust_script_build_exit / build_diagnostic_ids /
build_diagnostic_sha256 / component_sha256 / component_reproducible`。

同仓库另有一套 **check 阶段**语料 **`selfhost/corpus-v0.json`**（schema `sico.m22.corpus.v0`），
每条含 `rust_check(verdict) / rust_check_exit / diagnostic_ids / …`。两套语料的 `path` 集合**完全一致**
（各 235 条）。

既有 parity 探针 `tools/probe-m22-corpus-parity.ps1` 与既有冻结工件
`selfhost/corpus-parity-v0.json` / `selfhost/corpus-parity-map-v1.json` 跑的都是 **check 语料**的
`rust_check=refused` 子集（STEP-0561 / STEP-0564）。

### 1.1 两套语料的 W4 相关子集

| 语料 | W4 目标子集 | 当前条数 | 构成 |
|---|---|---|---|
| `script-build-corpus-v0.json`（build） | `rust_script_build = refused` | **193** | LEXICAL 116 / SCRIPT_ABI 31 / E-code 46 |
| `corpus-v0.json`（check） | `rust_check = refused` | **162** | LEXICAL 116 / E-code 46（**无 SCRIPT_ABI**） |

两套语料 162 条 check-refused 全部是 build-refused 的子集；多出的 31 条（SCRIPT_ABI）全部是
**check=accepted / build=refused**。

## 2. 178 条构成是否对上 —— **对不上（语料漂移）**

计划 §3.3.7 与语料行冻结的是 **STEP-0220 时点**：`37 accepted / 178 refused`，
诊断分布 **LEXICAL 116 / SCRIPT_ABI 28 / 散码 34**。当前 `script-build-corpus-v0.json` 已漂移至：

| 类别 | 计划冻结 | 当前 | 差 |
|---|---|---|---|
| LEXICAL | 116 | 116 | **0（对上）** |
| SCRIPT_ABI | 28 | 31 | **+3** |
| 散码（E-code） | 34 | 46 | **+12** |
| 合计 refused | **178** | **193** | **+15** |

**结论：`178 条 / 116 / 28 / 34` 是过期冻结点，当前语料是 `193 / 116 / 31 / 46`。** 逐条对账必须按
当前语料 193 条进行；计划口径 178 与当前文件不一致，如实登记为**语料漂移 gap（G1）**，不臆造、
不回写冻结点。

## 3. 对账脚本

新建 `tools/reconcile-m22-w4-refusals.py`（Python 3，风格参考 `tools/census-m22-match-sites.py`）。

> **2026-11-28 实现订正**：脚本现先把五份 selfhost 源码构建成一个固定 guest Component，记录源码与组件 SHA-256，再用 `sico-runner --fuel 800000000000` 直接执行；不再使用继承 10M 默认燃料的 `sico run`。报告 schema 为 `sico.m22.w4-refusal-reconcile.v1`，校验完整语料覆盖、执行身份与逐条分类。下文 §3 其余契约与 §7 的 2026-11-19 历史结果保留原貌；旧 `sico run` 描述仅适用于订正前实现。

用途：遍历拒绝语料，逐条跑同一固定 guest 前端快照（源走 stdin），产出每条的
`path / 期望(verdict, diag_id, span) / 实际(verdict, diag_id, span) / parity / diff_class`。

- 期望侧：`expected_verdict` 取自语料冻结的 `rust_script_build`（或 `rust_check`）；
  `expected_diagnostic_ids` 取自冻结的 `build_diagnostic_ids`（或 `diagnostic_ids`）；`expected_span` = **不可用**
  （见 §4 G2）。
- 实际侧：guest 运行结果 → `REFUSED:<ERR:E-SH-IR-*>` | `LOWERED` | `FAILED:<…>` | `MISSING-SOURCE`。
- 判定（按 `selfhost/corpus-parity-map-v1.json` 的映射契约）：
  - `exact`：guest 拒绝且 `(rust id → guest code)` 对已登记；
  - `structural`：guest 拒绝但该对未登记（仅 verdict 级一致）；
  - `zero`：guest 未拒（`LOWERED`=声音洞，`FAILED`=燃料墙/其他运行失败）；
  - `not-guest-reachable`：SCRIPT_ABI 排除（build 语料专用，见 §5 G3）。

用法：

```text
python tools/reconcile-m22-w4-refusals.py                       # build 语料全量，stdout
python tools/reconcile-m22-w4-refusals.py --corpus check --limit 40
python tools/reconcile-m22-w4-refusals.py --corpus check --out <csv路径> --json-out <json路径>
python tools/reconcile-m22-w4-refusals.py --corpus check --validate-report <json路径>
python tools/reconcile-m22-w4-refusals.py --update --freeze-out <新文件路径>   # fail-closed：必须显式给路径，拒绝覆盖已有文件/selfhost/
```

纪律落实：默认**只读**，仅当显式给 `--out`/`--json-out` 才写文件（本报告跑批全部写 `target/tmp/`）；
`--update` 是**失败关闭**的冻结动作——要求显式 `--freeze-out`，且**拒绝覆盖已存在文件**、**拒绝写入
`selfhost/`**（冻结语料空间）。本会话**未执行 `--update`**。

## 4. span 轴：结构性不可达（G2）

真实 `(verdict, diagnostic id, span)` **三元组**逐条一致**在当前证据下不可达**：

- Rust oracle `check --json` 能产出完整 span（`range.line:col` / `byte`），但冻结语料的
  `diagnostic_ids` 是粗分类（对 check 文本正则 `E[0-9]{4}`，否则 `LEXICAL`），**不带 span**；
- guest 前端只发一个裸 `ERR:E-SH-IR-*` 码，**无任何 span 输出**。

`selfhost/corpus-parity-map-v1.json` 的 `.span_axis` 已把此登记为
`status=blocked-guest-side`，`consequence` 明确「三元组 parity 不可达，只登记
`(rust_code ↔ guest_code)` 等价类；span parity 记为残余 gap，不断言」。本对账脚本沿用该口径：
`expected_span`/`actual_span` 均记为 `not-comparable`，**不臆造期望 span、不绕过**。

## 5. 发现的结构性 gap（如实登记，不修）

| # | gap | 证据 | 处置 |
|---|---|---|---|
| G1 | 语料漂移：`178 → 193`（SCRIPT_ABI +3、散码 +12），计划 §3.3.7 的 178/116/28/34 是 STEP-0220 过期冻结点 | §2 表 | 按当前 193 条对账；计划口径与现状差异留 owner 裁决，不回写冻结点 |
| G2 | span 轴结构性不可达：guest 无 span、冻结语料无 span | `corpus-parity-map-v1.json .span_axis` | 只做 verdict+id 级对账，span 记为残余 gap |
| G3 | 31 条 SCRIPT_ABI **guest 前端不可达**：全部 check=accepted / build=refused，guest 前端（`sico run compiler.sico`）够不到 ABI 检查 | §1.1 表 + STEP-0561 排除登记 | 这些条目记为 `not-guest-reachable`，**不跑 guest**（跑了会误判成 LOWERED 声音洞）；ABI 轴对账依赖 Rust 侧 `script_build` 冻结期望，无 guest 侧证据 |
| G4 | 期望侧无独立冻结 `(verdict, id, span)` 三元组清单：期望来自语料内嵌的 `diagnostic_ids`（coarse 分类），非独立清单 | 语料字段结构 | 期望侧以语料冻结 `diagnostic_ids` 为准；若 owner 要求独立冻结清单，为后续工作项 |
| G5 | parity map 只覆盖部分 `rust_code → guest_code` 对（**39 个映射对 = 34 个命名等价类**，38 refined + 2 coarse；coarse = `LEXICAL ↔ ERR:E-SH-IR-FUNCTION-COUNT`（98 项语料）与 `LEXICAL ↔ ERR:E-SH-IR-ENUM-END`（56 项语料）；共覆盖 32 个不同 rust 码）；存在 `unmapped`（structural）残余 | `corpus-parity-map-v1.json` + STEP-0664 最终对账 `structural=7` | 逐条对账时 `structural` 单独计数，不并入 exact |

## 6. 既有 parity 工件（参考基线）

`selfhost/corpus-parity-v0.json`（schema `sico.m22.corpus-parity.v0`，STEP-0561 冻结 / STEP-0564 扩展）
当前登记：`checked=162 / exact=151 / structural=7 / zero=4`（3×`scope-nesting-limit.sico` 燃料墙
+ 1×`syntax-candidates/b/nominal-invariants/invalid/missing-field.sico` 真实声音洞）。

本报告的 `tools/reconcile-m22-w4-refusals.py` 是**独立重跑对账**，不覆盖该冻结工件；两者应互相印证。

## 7. 首批评测（check 语料前 40 条，已验证复现）

2026-11-19 实跑：`python tools/reconcile-m22-w4-refusals.py --corpus check --limit 40`
（输出 `target/tmp/w4-reconcile-check-40.{log,csv}`，仅写入 scratch，未写冻结文件）。

**结果：`checked=40 exact=39 structural=0 zero=1`** —— 与先前会话抽查
（`checked=40 exact=39 structural=0 zero=1`）**逐项一致，复现成立**。

- 39 条 exact：guest 均拒绝且 `(LEXICAL → ERR:E-SH-IR-*)` 对已登记。其中
  `FUNCTION-COUNT`（coarse 主桶，98 项类）为主，另有 `RECORD-END` / `RECORD-TYPE`
  （refined 类）。
- 1 条 zero：`semantic-cases/future-task/invalid/scope-nesting-limit.sico` →
  `FAILED:{"class":"resource-limit.fuel","detail":"FuelExhausted","exit":125,…}`，
  分类 `zero-fuel`（**燃料墙，非声音洞**，与 verdict 正交）。不属本次对账的可修缺口，
  原样登记、不上调限额。
- structural = 0：前 40 条无未映射对。

> **2026-11-28 历史判读订正**：上述 `zero-fuel` 是旧驱动继承 10M 默认燃料造成的伪分类。STEP-0600 已在 800B 燃料下实测三条 `scope-nesting-limit.sico` 均在毫秒级返回 typed `E-SH-IR-FUNCTION-COUNT` 或 `E-SH-IR-EXPRESSION`，提高燃料不改变结果；它们不是燃料墙。2026-11-19 的原始输出作为历史事实保留，但不得再作为当前 W4 基线。

**扩大批次**：全量 check 语料 162 条对账的**独立复跑**已启动
（`target/tmp/w4-reconcile-check-full.*`），本报告登记时**未跑完即收尾**（避免长时间等待；
后台任务已停止，无部分产物）。162 条的**参考基线**以既有冻结 parity 工件
`selfhost/corpus-parity-v0.json`（STEP-0561/0564 冻结）为准：**`checked=162 / exact=151 /
structural=7 / zero=4`**（3×`scope-nesting-limit.sico` 燃料墙 + 1×
`syntax-candidates/b/nominal-invariants/invalid/missing-field.sico` 真实声音洞）。本脚本的前
40 条独立结果与该冻结工件对应条目**逐项一致**，作为一致性旁证。全量独立复跑为后续工作项。

## 8. 2026-11-28 固定快照全量结果

按订正后的 schema v1 驱动，对 check-refused 162 条完成固定五源码 Component 快照全量对账：

- parser SHA-256：`90526b3ccc137c2607d7e3d441e7e601e0d9e9ab3c742eae7b0d3ede47f31229`；
- guest Component SHA-256：`47a24f6ac1bd1900675de1ee20c74035c7440d8613fcf0646a683de533ff0052`；
- 执行：`sico-runner --fuel 800000000000`，内部 timeout 10 s，memory 2560 MiB，hostcall fuel 128 MiB；
- 结果：**checked=162 / exact=95 / structural=63 / zero=4 / not-guest-reachable=0**；
- 63 条 structural 中，56 条实际诊断为 `ERR:E-SH-IR-ENUM-END`，其余为 CALL-TARGET 2、TYPE-MISMATCH 2、EXPRESSION 1、CONSTRUCT-FIELD 1、CALL-TYPE 1；
- 4 条 zero-lowered：`zero-indent-recovery-declaration.sico`、`modules-report/math_util.sico`、`record-refusal-duplicate-field.sico`、`record-refusal-empty.sico`。

全量命令因存在 4 条 zero 按设计返回 exit 1；产物写完后独立执行：

```text
python tools/reconcile-m22-w4-refusals.py --corpus check --validate-report target/tmp/step0662-w4-stable.json
W4_RECONCILE_VALID corpus=check checked=162 exact=95 structural=63 zero=4 not-guest-reachable=0
```

返回 exit 0。该次校验绑定上述 parser/Component 快照；后续记录投影修复会改变 parser SHA，此时对旧报告重跑 `--validate-report` 必须拒绝 source snapshot mismatch，不能把旧快照冒充当前源码证据。旧混合快照的 `93 exact / 62 structural / 7 zero` 不作为当前证据；其中 3 条 `scope-nesting-limit.sico` 的 zero-fuel 已由 STEP-0600 证伪，本次 800B 固定驱动下均为 exact。完整记录见 [`STEP-0662`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0662-m22-w3b-parser-convergence-and-w4-stable-reconciliation.md)。

## 8.1 2026-11-28 STEP-0663 声音洞清零与映射重分类

记录投影、缺函数尾、module、重复/空 record 修复后，同一固定五源码快照（parser `a7bc92ae…`、Component `32ccfce7…`）的 162 条真实 outcome 在新增映射前为 **85 exact / 77 structural / 0 zero**，中间产物见 [`w4-check-refusal-reconcile-step0663-post-equality.json`](../evidence/m22/w4-check-refusal-reconcile-step0663-post-equality.json)。

随后只为实测支持的 5 个诊断对新增映射（覆盖 14 条语料），调用同一 `classify` 函数确定性重分类；没有重跑 guest、没有改写 `actual_verdict`。最终产物见 [`w4-check-refusal-reconcile-step0663-final.json`](../evidence/m22/w4-check-refusal-reconcile-step0663-final.json)，独立校验通过：

```text
W4_RECONCILE_VALID corpus=check checked=162 exact=99 structural=63 zero=0 not-guest-reachable=0
```

63 条 structural 中 56 条仍为 `ERR:E-SH-IR-ENUM-END`，其余 7 条为未注册诊断对。历史 4 条 zero-lowered 已全部转为 typed 拒绝；本节不把 structural 或 span 缺口计作 exact。完整实现与复现见 [`STEP-0663`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0663-m22-record-projection-equality-and-w4-soundness.md)。

## 8.2 2026-11-28 STEP-0664 enum 主族归因

56 条 `LEXICAL -> ERR:E-SH-IR-ENUM-END` 已逐条核验：28 条旧式 `enum Name … end`、28 条 syntax-C 花括号 enum，Rust 冻结期望均为 `LEXICAL`，guest 均拒绝。它们不是漏降级，本片不实现旧语法，只注册 `frontend-lexical-check-rejected:unsupported-enum-syntax` 粗粒度等价类。

复用同一固定快照 outcome 重分类后，W4 check-refused 为 **155 exact / 7 structural / 0 zero**；最终报告见 [`w4-check-refusal-reconcile-step0664-final.json`](../evidence/m22/w4-check-refusal-reconcile-step0664-final.json)，独立校验通过。剩余 7 条 structural 已在 [`STEP-0664`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0664-m22-w4-legacy-enum-refusal-reconciliation.md) 逐条列名；本节不把 span 或 SCRIPT_ABI 缺口计作通过。

## 8.3 2026-11-28 STEP-0665 新快照复测与 7 条映射注册

STEP-0663/0664 的固定快照绑定旧 parser；本片按当前五源码（parser `d7c4fa8a…`、Component `651eb4e6…`）重建快照全量重测，保存时点结果为 **160 exact / 2 structural / 0 zero**（[`w4-check-refusal-reconcile-step0665-final.json`](../evidence/m22/w4-check-refusal-reconcile-step0665-final.json)；当时 driver 注册 timeout 为 10 s 口径，其后对齐 runner 默认 150 s，对旧报告重跑校验会按 fail-closed 拒绝预算口径不匹配，属预期）。

STEP-0664 列名的 7 条 structural 全部归因为**双侧拒绝**，在 [`selfhost/corpus-parity-map-v1.json`](../../selfhost/corpus-parity-map-v1.json) 注册 7 条 `grain=refined` 映射（E2011→CONSTRUCT-FIELD、E2011→TYPE-MISMATCH、E2001→CALL-TYPE、E2024→CALL-TYPE、E2023→FIELD-IMMUTABLE、E5105→EXPRESSION、E7002→EXPRESSION；source 引用本片快照实测）。注意 `E2023` 在 0663 旧快照观察为 `TYPE-MISMATCH`，新快照实测为 `FIELD-IMMUTABLE`，映射按新快照实测注册。保存的 `final.json` 中 E5105/E7002 仍记 structural（映射注册发生在报告保存之后，不回写）；按当前映射对同一批 outcome 复算为 **162 exact / 0 structural / 0 zero**，其当前快照的独立证实由 STEP-0667 承担。同片完成 W3-b 组件面复测（42 条 = 17 component-equal-frozen-drift + 25 guest-domain typed 拒，冻结报告 13/29 未改写）。完整记录见 [`STEP-0665`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0665-m22-w3b-component-remeasure-and-w4-mapping-registration.md)。

## 8.4 2026-11-28 STEP-0667 双语料收口与基线对齐 193

STEP-0666 for-loop 改动 parser 后重建当前源码固定快照（parser `05b5ff54…`、Component `fb8c5537…`，`compiler.sico` SHA 与 0665 逐位相同——收口全部来自映射合同而非编译器改动）。工具冻结基线按 owner 裁决由 178 对齐至 **193**（116/31/46；178 保留于模块 docstring 作历史冻结点）。双语料全量复测均通过独立校验（exit 0）：

- check：**162 = 162 exact / 0 structural / 0 zero**（[`w4-check-refusal-reconcile-step0667-final.json`](../evidence/m22/w4-check-refusal-reconcile-step0667-final.json)，SHA `1ca8cf32…`）；
- build：**193 = 162 exact / 31 not-guest-reachable / 0 structural / 0 zero** 且 `composition_matches_frozen=True`（[`w4-build-refusal-reconcile-step0667-final.json`](../evidence/m22/w4-build-refusal-reconcile-step0667-final.json)）；
- parity map 33 → 46 条（+13 纯插入：0663 5 条、0664 1 条、0665 7 条），等价类 30 → 37。

**W4 拒绝对账在 mapping-contract 口径下收口**。完整记录见 [`STEP-0667`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md)。

## 9. 结论

- **W4 拒绝对账已在 mapping-contract 口径下收口（STEP-0667，2026-11-28）**：双语料 `structural = 0`、`zero = 0`，基线正式对齐 193；STEP-0663 清零声音洞、STEP-0664/0665 将 56 条 enum 主族与 7 条 E-code 余量全部归因为双侧拒绝对并注册映射（parity map 33 → 46 条）。
- 按裁决保留的残余轴：span 轴 `not-comparable`（不追三元组）；31 条 SCRIPT_ABI `not-guest-reachable`（无 guest 侧证据）；计划原文 178 冻结点未回写（以工具 docstring 与本报告登记为准）。
- 本报告与对账脚本**不翻任何门**，M22 overall 保持 NO-GO。
- 下一步（主线）：紧凑二进制 IR 传输（`sico-ir::binary`）→ W5 最小自编译子集 → `B == C` 不动点 / `.sapp` 信任链 / 门 4 预算实测；另须收口 `selfhost_compiler.rs` 的 51 条测试失败（尺寸 pin 刷新属合同变更，见 STEP-0667 §5.1）。
