# STEP-0675: M22 match-site 账本重冻结 473 → 503（诚实全量重测 + census 对账）

> - status: implementation + local verification complete；**未翻任何门，M22 overall 仍 NO-GO**
> - date: 2026-11-30
> - evidence: `internal-fixture`（Windows x64 / 真实 runner / 真实组件校验器；全量固件测量 ×2）
> - gates: 未翻任何门；M22 门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO 不变

## 1. 背景

STEP-0674 §5.1 登记的 MS-001 账本重冻结阻塞项：STEP-0674 新增 `cg_b_*` 转码器（`codegen.sico`，5 个 `match U64.checked_add` 候选站），使 `tools/census-m22-match-sites.py` 的源站数由 HEAD 的 **473** 增至 **503**；其中 **18 站漂移在 `parser.sico`**（STEP-0674 未改该文件 ⇒ 账本在 HEAD 即已漂移，属 STEP-0669/0673 已登记待办），STEP-0674 只贡献 5 站。

本步收口该重冻结：**re-derive 503 站表 + 诚实全量重测 + census 对账**。

## 2. 落地内容

| 面 | 改动 | 规模 |
|---|---|---|
| `tools/census-m22-match-sites.py` | `EXPECTED_SITES` 498 → **503**；修正「checked-arithmetic compare helper rename 移走两站」的说法（实测该 rename **重写 helper 的 match heads**，两旧站被 **4 个新 compare guard** 取代，非「move」——旧站 head 均不存活，见 §3）；rule 字符串计数同步 498 → **503** 并补 STEP-0674 `cg_b_*` +5 描述 | +9 / -6 |
| `selfhost/match-component-coverage-v1.json` | 473 → **503 站**；**全量重测对账**（§3）：`pending=0`，分布 **402 `FuelExhausted` / 71 `component-equal` / 25 `closure-too-large` / 5 `guest-refused`**；29 站 verdict 修正（`component-equal` → `FuelExhausted`），且全表 digest 校正为当前源 + 当前 harness 的实测值 | 重写 |
| `runner/sico-runner/tests/selfhost_compiler.rs` | 两处计数断言 473 → **503**（`:11237`、`:11411`）+ 三处消息串 `"of the 473 sites"` → `"of the 503 sites"` | +7 / -7 |

**单写方纪律**：本步只写 `tools/` + `selfhost/match-component-coverage-v1.json` + `runner/sico-runner/tests/selfhost_compiler.rs`（计数断言/消息串，非 harness 逻辑）；未动 `selfhost/parser.sico`、`selfhost/codegen.sico`、冻结语料、Rust oracle（`crates/*`）、七门定义、ADR-0015、任何限额。

## 3. 诚实发现：继承 verdict 陈旧（重冻结必须全量重测，不能继承）

### 3.1 初始重冻结（继承 + 外科式探针）被证不可靠

STEP-0674 后的重冻结尝试采用「继承 HEAD verdict + 仅探针新站」的路径（STEP-0643/0649 先例）。本步复核发现该路径**不可靠**：

- 直接探针（`sico_compiler_probes_the_match_site_closure_bound`，`SICO_M22_MATCH_GROUPS` 定向）测得 `while_bytes_at_rhs_packed`（×2）、`while_bytes_at_local_src_packed`（×4）、`argument_values_at`（×3）共 **9 站**实际为 `ir-equal+component-other:FuelExhausted`，而账本继承记录为 `component-equal`；
- 且账本继承的 `source_sha256`（`6b3a56e0c958`）**不等于**当前 harness 实测的 digest（`e29aca2b9278`）。`selfhost/parser.sico`、`selfhost/codegen.sico`、测试 harness（`selfhost_compiler.rs` 相对 HEAD 仅计数断言改动）均**逐字节等于 HEAD** ⇒ 继承记录**从未在当前源 + 当前 harness 上实测过**（HEAD 账本即已陈旧，非本步引入）。

### 3.2 全量重测 + census 对账（本步采用的诚实路径）

按 STEP-0647「不得静默冻结退化 verdict」纪律，放弃继承，改为**全量固件测量**：

1. `sico_compiler_reproduces_the_frozen_match_site_ledger`（`--exact --nocapture`，权威冻结 bound 256fn/1 MiB，**先测完全部组再比对**）→ 写出完整 `actual.json`（**126 组全覆盖**，无缺失/多余）；
2. `tools/census-m22-match-sites.py --update`（合并 `actual.json`）→ `LEDGER_WRITTEN sites=503 pending=0`；
3. 复跑同一固件测试（**重新测量**以确认确定性）→ 全量通过。

**实测结果（站点分布）**：`pending=0`；**402 `FuelExhausted` / 71 `component-equal` / 25 `closure-too-large` / 5 `guest-refused`**。相对继承版（373/100/25/5）：**29 站 `component-equal` → `FuelExhausted`**（含 §3.1 的 9 站 + 全量测量揭示的另外 20 站），且全表 digest 校正为当前实测值（如 `cg_next` `MS-001` 的 component digest `3e07e5e7…` → `7e2bbccf…`）。

**25 `closure-too-large`**：全在 `parser.sico`（174 fn / 1,057,238 B > 1 MiB 冻结 bound），凭 `sico_guest_arena_accommodates_full_parser_selfhost_input` whole-file IR pin 见证 IR（与 STEP-0639 裁决口径一致）；其 digest 字段按 census 规则置空（从未被比较），note 记录 pin。

**census 注释修正**：原「checked-arithmetic compare helper rename 移走两站」与证据不符——该 rename（`gw_u64_less_than_value_packed` → `gw_u64_compare_value_packed`）重写了 helper 的 match heads，两旧站 head（`checked_add(glv_l_off/r_off, bytes.length(…))`）**不存活**，被 **4 个新 compare guard**（`checked_add(glv_depth/base/glv_l_count/glv_r_count…)`）取代；`moved_by_head` 转移对它们不生效（head 无匹配），故这 4 站由探针/全量实测得 `FuelExhausted`（真实，非退化粉饰）。

## 4. 验证证据

| 证据 | 实测值 |
|---|---|
| census 对账 | `--check` ⇒ `LEDGER_CURRENT sites=503`（exit 0） |
| 全量固件测量 #1（取真值） | `actual.json` 126 组全覆盖；比对在 MS-001 `cg_next` component digest 处断言失败（继承值 `3e07e5e7…` vs 实测 `7e2bbccf…`）——**预期**，证继承陈旧 |
| 全量固件测量 #2（复跑确认） | 全部组重新测量，账本 verdict + digest 逐字段一致 ⇒ **全绿** |
| 外科式探针（定向，§3.1） | `gw_u64_compare_value_packed` → `FuelExhausted`（4 站）；`while_bytes_at_*`/`argument_values_at` → `FuelExhausted`（9 站）；`cg_b_*` → `guest-refused:ERR:E-SH-IR-EXPRESSION`（5 站） |
| 账本字段一致性（复跑增量比对） | 复跑 33 组/65 站时点，账本 vs 实测 **0 差异** |

## 5. 诚实收窄

- **未翻任何门**：本步只重冻结账本（测试面），不改变编译器/Runtime 行为，七门状态不变（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO）；
- **`scalar_ir` 超大档**仍为 `closure-too-large`（174 fn / 1,057,238 B > 1 MiB bound），凭 whole-file IR pin 见证，**不冒称组件轴已测**（与 STEP-0639 裁决一致）；
- **未跑** 全 workspace、出口电池（`tools/validate-m22-s5.ps1`）、独立 CI、根 workspace fmt/clippy；`selfhost_compiler` 全量套件（286/1/15 之外）未在本步复跑——本步只复跑账本固件测试（`--exact`）；
- **既有脏改动**（M24/M25 轨，~22 处）保留不动；
- 仅 `internal-fixture` 证据；**M22 overall 仍 NO-GO**。

## 6. 复现

```powershell
# 1) 账本对账（应 LEDGER_CURRENT sites=503）
python tools/census-m22-match-sites.py --check

# 2) 全量固件测量（权威 gate，~66 min；重测全部组并逐字段对账）
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml `
  --test selfhost_compiler sico_compiler_reproduces_the_frozen_match_site_ledger `
  -- --exact --nocapture
# 期望: test result: ok（账本与重测全字段一致）
```
