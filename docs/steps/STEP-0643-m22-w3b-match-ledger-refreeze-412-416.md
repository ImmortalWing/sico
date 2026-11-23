# STEP-0643 — M22 W3-b match-site 账本重冻结（412 → 416，gw_record_construct_rhs_packed）

> - created: 2026-11-21
> - updated: 2026-11-21 (implementation + measurement complete locally：W3-b nested-return record-construct 实现（commit `8208140`）带来的 +4 个 `U64.checked_add` match 站已实测入账并重冻结——census `EXPECTED_SITES` 412→416、两处固件计数断言 412→416、外科式 `SICO_M22_MATCH_GROUPS=gw_record_construct_rhs_packed` 探针实测新组 verdict、`--update` 合并 ⇒ `LEDGER_WRITTEN sites=416 pending=0`、`--check`=`LEDGER_CURRENT sites=416`；红钉 + 4 回归守卫 5/5 绿；**未上调任何限额、未翻任何 gate、未 commit/push**)
> - status: measurement complete locally
> - supersedes: none
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.7 R3/R4（W3-b 语料逐条）
> - depends: STEP-0626（W3-a formatter 组件闭环）、STEP-0636（match-payload 游标化 + 整份 formatter 燃料重测）、W3-b nested-return record-construct 实现（commit `8208140`，本片前置）
> - evidence-level: internal-fixture

> **编号备注**：本片原暂编 STEP-0640，但 0640 已被 M5 桌面线（`.sapp` 双击运行器）占用、M22 线最新到 STEP-0642（W3-b component parity 测量），故按共享序列顺取 **STEP-0643**。

## 1. 目的

上一片（W3-b nested-return record-construct，commit `8208140`）在 `selfhost/parser.sico` 落地了嵌套返回 record 构造的降级路径 `gw_record_construct_rhs_packed`（`gw_rhs_packed` 更名 + 其 `checked_add` count/wrap-end 守卫），但其带来的 **+4 个新 `U64.checked_add` match 站**未纳入冻结的 match-site 组件账本 `selfhost/match-component-coverage-v1.json`——`census-m22-match-sites.py --check` 报 `CENSUS_MISMATCH expected=412 actual=416`。本片只做这一独立收尾：把 4 个新站**实测**入账并重冻结，使账本与冻结 S 重新一致。属 AGENTS §10.11 C 的 W3-b 闭合前置账本片。

## 2. 新站识别（只读对比，未改文件前）

用临时脚本（`target/tmp/step-w3b-ledger/diff_sites.py`，gitignored）导入 census 模块，对比 `enumerate_sites()`（动态扫 `selfhost/*.sico`）与盘上 ledger：

- `enumerate total: 416`、`ledger sites: 412`、`NEW sites: 4`。
- 4 个新站**全部落在同一函数** `parser.sico:gw_record_construct_rhs_packed`（ordinal 0–3，函数起始行 7461）：
  - ordinal 0 · line 7516 · `U64.checked_add(grc_count, U64.literal(1))`
  - ordinal 1 · line 7539 · `U64.checked_add(grc_result, U64.literal(1))`
  - ordinal 2 · line 7546 · `U64.checked_add(grc_wrap_end, U64.literal(1))`
  - ordinal 3 · line 7565 · `U64.checked_add(grc_count, U64.literal(2))`

即实现片的 `grc_*` 计数/回绕守卫，全部是 `ok+error` 双臂 checked_add match 头，符合账本规则（任意参数计数的 `U64.checked_add` match）。

## 3. 账本重冻结步骤

1. **census**（`tools/census-m22-match-sites.py`）：`EXPECTED_SITES` 412→416；`rule` 文档串补第 416 来源（「the 4 added by the W3-b nested-return record-construct route `gw_record_construct_rhs_packed`」）。
2. **固件计数断言**（`runner/sico-runner/tests/selfhost_compiler.rs`）：`sico_compiler_reproduces_the_frozen_match_site_ledger`（:10228）与 `every_match_site_is_measured_on_the_component_axis`（:10378）两处 `412`→`416`，及两处文档串（:10397、:10412）`412`→`416`。
3. **先 `census --update`**（不带 actual 覆盖）⇒ `LEDGER_WRITTEN sites=416 pending=4`（4 新站 pending，旧 412 站保留既有 verdict）。
4. **外科式实测新组**：`SICO_M22_MATCH_GROUPS=gw_record_construct_rhs_packed` 跑只读探针 `sico_compiler_probes_the_match_site_closure_bound`（`--exact --ignored`，冻结 bound `MATCH_CLOSURE_FUNCTION_LIMIT=256`/`MATCH_CLOSURE_BYTE_LIMIT=1048576` 未覆盖、未上调），写独立报告 `actual-probe.json`（不覆盖全量 `actual.json`、不断言、不静移冻结期望）。实测直方图：
   - `MATCH_CLOSURE_PROBE function_limit=256 byte_limit=1048576 groups=1`
   - `1  ir-equal+component-other:FuelExhausted`
   - 报告 digest：`source_sha256=423673ab…`、`ir_sha256=d67b8175…`、`component_sha256=e4e9cbfd…`。
5. **合并**：`SICO_M22_MATCH_ACTUAL=actual-probe.json census --update`（只刷新探针覆盖到的组，旧组 verdict 保留）⇒ `LEDGER_WRITTEN sites=416 pending=0`；`--check` ⇒ `LEDGER_CURRENT sites=416`。

### 3.1 verdict 口径（诚实）

新组 `gw_record_construct_rhs_packed` verdict = **`ir-equal+component-other:FuelExhausted`**：

- **IR 轴**：`ir-equal`——该函数的 guest canonical IR 与 Rust oracle 逐字节等同（嵌套返回 record 构造降级正确）。
- **组件轴**：`component-other:FuelExhausted`——guest 发射器在标准燃料预算（800e9，**未上调**）下烧尽，未产可比组件字节。该 closure 未越 1 MiB closure bound（`function_limit=256`/`byte_limit=1048576`），故**不是** `closure-too-large`，无需整文件 IR pin 背书；它是与账本既有 335+ FuelExhausted 站同源的**发射端燃料墙**（STEP-0606/0611 归因的 match 重扫 + `text_concat` 装配超线性；STEP-0636 实测部分小组件解放但大函数仍超墙）。按既有口径诚实记 `FuelExhausted`，**不上调限额买回**（owner D-B 裁决）。

## 4. 验证

| 检查 | 命令 | 结果 |
|---|---|---|
| census 期望一致 | `census-m22-match-sites.py --check` | `LEDGER_CURRENT sites=416`（exit 0） |
| 新站实测 | `SICO_M22_MATCH_GROUPS=gw_record_construct_rhs_packed … sico_compiler_probes_the_match_site_closure_bound --exact --ignored` | exit 0，1 组 `ir-equal+component-other:FuelExhausted` |
| 账本写入 | `SICO_M22_MATCH_ACTUAL=actual-probe.json census --update` | `LEDGER_WRITTEN sites=416 pending=0` |
| 红钉（实现） | `sico_compiler_lowers_the_result_match_bound_ok_payload_byte_exactly` | 绿 |
| 回归守卫 | `sico_compiler_lowers_ok_return_construct_byte_exactly` / `sico_compiler_lowers_the_call_in_a_construct_field_byte_exactly` / `sico_compiler_lowers_the_step0519_codegen_functions_byte_exactly` / `sico_compiler_lowers_the_step0520_codegen_functions_byte_exactly` | 绿 |
| 合计 | 上 5 项 `--exact --test-threads=1` 一批 | **5 passed / 0 failed** |

## 5. 诚实收窄

- **未跑** `sico_compiler_reproduces_the_frozen_match_site_ledger` 全量整轮（它默认测全部 416 组、约 130 min 燃料重型闭包，且 `SICO_M22_MATCH_GROUPS` 过滤下其校验循环 `:10313` 会因「未测组无 outcome」panic——该测试不支持外科式部分校验）。新组 verdict 由只读探针实测、旧 412 组 verdict 未动，故全量整轮**预期**不位移（除已知 scalar_ir 25 站 `closure-too-large`，经 STEP-0639 option-B pin 背书被接受）；但**未取得全量整轮的执行证据**，这是本片的诚实边界。
- **未跑** `every_match_site_is_measured_on_the_component_axis` 全量（同上，约 130 min；其 416 计数断言已同步，门 7 option-B 判据语义未变）。
- 新组组件轴为 `FuelExhausted`，非 `equal`——4 个新站的组件面**未逐字节可比**（发射端燃料墙），IR 轴已等同。这不翻转任何门。
- 全量 `selfhost_compiler` 套件、出口整轮电池、独立 Windows GNU CI **均未跑**。
- 单机快照、非独立 CI；仅 internal-fixture 证据。
- 未触碰 owner 并发的 `AGENTS.md` / `docs/reports/m22-agents-addenda-archive.md` dirty 文件；未 commit/push。

## 6. Gate 影响

**未翻任何门**：本片是账本一致性收尾（+4 站实测入账），非能力提升；新站组件轴仍 `FuelExhausted`。M22 overall 仍 **NO-GO**——门 2（冻结语料全等）/门 3（固定点）/门 6（全量回归+独立 CI）/门 7（七门审计）均未闭合，W3-b/W4/W5、ADR-0015 固定点、`.sapp` 信任链、B(S) 完整预算仍开放（AGENTS §10.11 C/D）。

## 7. 证据存证

- census/对比脚本与日志：`target/tmp/step-w3b-ledger/`（`diff_sites.py`、`diff.log`、`surgical.log`、`probe2.log`；gitignored，按 §10.2 不入候选提交）。
- 新组实测报告：`%TEMP%/sico-m22-match-coverage/actual-probe.json`；全量报告备份 `actual.pre-w3b.json`（412 组）。
- 冻结账本：`selfhost/match-component-coverage-v1.json`（416 站）。
