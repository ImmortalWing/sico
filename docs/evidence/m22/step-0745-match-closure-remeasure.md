# STEP-0745 — M22 match 账本：以真实固件重测 354 个陈旧闭包摘要（54 组 / 357 站），`-Scope match` 恢复绿

**日期**：2026-12-18。**任务**：M74（分支 `feat/match-closure-remeasure-measure-the-354`，worktree `wt-74`，dev base `29145d0` = M72 合并）。承接 M72（STEP-0743）：STEP-0740（`3cee1b8`）在账本冻结点 `d65e828` 之后编辑了 `selfhost/parser.sico`，使 54 个 parser.sico 组的闭包摘要陈旧。M72 只定位并进入 pending（未运行自举编译器）；本步以**真实固件测试**（`sico_compiler_reproduces_the_frozen_match_site_ledger`）对受影响集重测，并经 `census --update` 折入账本，使 `-Scope match` 恢复绿。

**结论摘要**：

- **受影响集 = 54 组 / 357 站（全部 `parser.sico`），非全量 136 组**（§1）：329 站闭包摘要陈旧（53 组）+ 25 站 `bound-reason`（1 组，`scalar_ir`，其闭包尺寸界由 `191fn/1066590B` 移到 `191fn/1071038B`）+ 3 个 `pending` 新站（`stc_call_operand_packed:3`/`:4`、`straight_environment_operand_pack:5`）。
- **全部 54 组实测**：3 批（baseline 3 组 + B 26 组 + C 25 组），**每批 exit 0**，**0 个 `Timeout`**（确定性，`MATCH_MEASUREMENT_TIMEOUT=Duration::MAX`）。verdict 谱系：**53 组 `ir-equal+component-other:FuelExhausted` + 1 组 `closure-too-large:191fn/1071038B`**（`scalar_ir`，新尺寸界）。**verdict 移动判读（按站分类）**：**329 站**（53 组闭包摘要刷新）的 verdict **未移动**，仅 digest 随新闭包源刷新——STEP-0740 改变了这些组的闭包文本，未改变判定；**25 站** `parser.sico:scalar_ir` 的 verdict **尺寸界移动**（`closure-too-large:191fn/1066590B` → `191fn/1071038B`）；**3 个原 `pending` 站**（MS-244/MS-245/MS-446）**取得实测 verdict**（`pending` → `ir-equal+component-other:FuelExhausted`）。合计 **28 站 verdict 移动**、329 站未移动。
- **折入账本**：`python tools/census-m22-match-sites.py --update` 只（无任何手写 digest/verdict）→ `LEDGER_WRITTEN sites=549 pending=0 measured=54 adopted_legacy=0`。账本现 **0 pending / 0 陈旧**（549 站 / 136 组，`epoch=sico-m22-match-harness-v1`）；3 个 `pending` 新站已取得实测 verdict（`FuelExhausted`）。
- **`-Scope match` 绿**：`LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`，exit 0。**revert-red 证明**：篡改 MS-244 的 `source_sha256` → `LEDGER_STALE reasons=1`（`parser.sico:stc_call_operand_packed:3:closure-digest 6e7e7475cb05`，exit 1）；恢复 → 绿，sha256 `ae2113df…` 逐字节一致（与 HEAD blob `a91cc27…` 恒等）。
- **未验证 / 诚实判读**：§7。

## 1. 受影响集口径（task 1，写在运行任何测量之前）

**判据**：账本在 `d65e828` 冻结为 **STEP-0729 §5.3 的全量 136 组确定性重冻结**（0 `Timeout`，0 坏采样）。STEP-0740 之后**唯一**源改动是它对 `parser.sico` 的编辑；闭包按文件计算（`sico_closure` 只在本文件内闭包）。故：

- 82 组 / 192 站的闭包**逐字节未动**（与 STEP-0729 确定性实测的闭包相同）→ 重测**可证冗余**（确定性 harness，同闭包源 → 同 verdict）。**不需要全量 136 组**。
- 受影响集 = 闭包文本或 bound reason **改变**的组 = **54 组 / 357 站**（全部 `parser.sico`）。

**STEP-0729 §5.1.1 的教训为何不要求全量**：该节说「digest 过期判据不足以发现『主体源未动但冻结 verdict 是坏采样』的组」——但那是针对**冻结前**（确定性 harness 之前 / M21 之前）的坏采样。本账本在 `d65e828` 已是 STEP-0729 全量确定性重冻结的产物，无坏采样；STEP-0740 后唯一变化是 parser.sico 闭包文本。**验证**：M14 §9.2（STEP-0721 §9.2）的 **15 个 `parser.sico` 组**（`argument_instructions`、`argument_values_at`、`construct_field_value_ir`、`construct_intrinsic_parts`、`construct_lowering`、`direct_bytes_equal_encode_ir`、`direct_host_call_let_ir`、`environment_call_arguments`、`fixed_guard_condition_json`、`gw_bytes_equal_encode_first_packed`、`list_get_match_ir`、`record_construct_function_ir`、`user_call_expression_json`、`while_bytes_at_rhs_packed`、`scalar_ir`）中，仅 `scalar_ir` 在 54 组内（STEP-0740 改变了其闭包 → bound reason 移动）；其余 **14 组**均在 82 个新鲜组内——已被 STEP-0729 确定性重测且闭包未动，重测冗余（同节另有 **4 个 `codegen.sico` 组**，同样在 82 个新鲜组内）。

**构成核对**（`census --check` 理由分解）：`TOTAL_REASONS=354` = **329 条 `closure-digest`（53 组）+ 25 条 `bound-reason closure-too-large:191fn/1071038B`（1 组 `scalar_ir`）**；另 3 站 `pending`。54 组 = 53 + 1；357 站 = 329 + 25 + 3。

## 2. 固件测试前置（task 内第一子任务）

`runner/sico-runner/tests/selfhost_compiler.rs` 硬编码 546 并拒绝空 `source_sha256`/`pending` verdict，无法测量 549 站账本。已更新（**546 → 549**）：

- `:12135`/`:12137`/`:12138`（`sico_compiler_reproduces_the_frozen_match_site_ledger` 内 `assert_eq!(ledger.sites.len(), 549, "the ledger registers the 549 candidate sites")`）；
- `:12388`/`:12390`/`:12391`（`every_match_site_is_measured_on_the_component_axis` 内同断言）；
- 三条消息（`:12409`、`:12424`、`:12435`）的「of the 546 sites」→「of the 549 sites」。

**`unmeasured` / `unnamed` / `silent_skips` 断言保持真实**（未删除）：它们仍会对「未测源 digest 且非 pin-backed」站、`pending`/空 verdict 站、无 pin 的 `closure-too-large` 站点名失败。修正后账本全测，故断言空集通过；若账本被降级（清空/置 pending），断言即红。census 脚本**未改**（M72 已修身份错配 + 降级守卫 + 基线守卫）。

## 3. 测量批次（task 3，每批记录命令 / exit / 日志 / 墙钟）

工具链 `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`；`runner/sico-runner` 独立 workspace；`SICO_M22_MATCH_DIRTY_ONLY=1`（只测脏组、写报告、不断言）；`SICO_M22_MATCH_PARALLEL=4`；`SICO_M22_MATCH_PROFILE=1`；燃料墙 **1e12（1T）确定性燃料** 未动；`MATCH_MEASUREMENT_TIMEOUT=Duration::MAX`（STEP-0729，无墙钟竞态）。

| 批次 | 命令（cwd=runner/sico-runner） | 组数 | 墙钟 | exit | 日志 |
|---|---|---|---|---|---|
| baseline | `SICO_M22_MATCH_GROUPS="gw_intrinsic_call_packed,chain_condition_packed,general_while_function_ir" SICO_M22_MATCH_PARALLEL=4 SICO_M22_MATCH_PROFILE=1 SICO_M22_MATCH_ACTUAL_SEED=m74-b0-seed.json SICO_M22_MATCH_REPORT=m74-baseline.json cargo test --test selfhost_compiler -- sico_compiler_reproduces_the_frozen_match_site_ledger --exact --nocapture` | 3 | 187s | 0 | `docs/evidence/m22/step-0745-baseline.log` |
| B | 同前，`SICO_M22_MATCH_GROUPS="<26 组>" SICO_M22_MATCH_ACTUAL_SEED=m74-baseline.json SICO_M22_MATCH_REPORT=m74-batchb.json` | 26 | 1066s（r2 985s） | 0 | `step-0745-batch-b-r2.log`（r1 `step-0745-batch-b.log`） |
| C | 同前，`SICO_M22_MATCH_GROUPS="<25 组>" SICO_M22_MATCH_ACTUAL_SEED=m74-full.json SICO_M22_MATCH_REPORT=m74-full.json` | 25 | 877s | 0 | `step-0745-batch-c.log` |

> **批处理缺陷与修复（如实记录）**：r1 的 batch B 与 batch C 都用 `SICO_M22_MATCH_GROUPS` 限定子集，而 dirty-only 的 resume 逻辑只在「种子组同时落在 GROUPS 过滤集内」时才把种子写入报告；GROUPS 过滤排除了种子组 → 每批报告只含该批实测组，**前批种子不进入报告**。batch C 因此把 `m74-full.json` 覆盖为仅 25 组，丢失 batch B 的 26 组 digest（日志只有 verdict/时序，无 digest）。修复：batch B 重测入独立报告 `m74-batchb.json`（985s，exit 0，26 组全 `FuelExhausted`）；将 baseline(3)+batchb(26)+batchc(25)=**54 组** 合并为 `m74-merged.json`（全部条目来自固件实测，0 手写 digest；合并只是文件拼接，非 digest 计算）。**教训**：`SICO_M22_MATCH_GROUPS` 与 seed 不能同用于累积报告；若要跨批累积，须无 GROUPS 或用手动拼接。

**实测 verdict 谱系**（54 组，全 `parser.sico`）：53 组 `ir-equal+component-other:FuelExhausted` + 1 组 `closure-too-large:191fn/1071038B`（`scalar_ir`，新尺寸界；其 `source_sha256` 按设计为空，IR 由整文件 pin `sico_guest_arena_accommodates_full_parser_selfhost_input` 见证）。**0 `Timeout`**。**per-group 时序**（baseline）：`guest_ir` 26.3–53.2s、`guest_component` 120.9–127.3s；并行 4 有效速率 ≈ 62s/组（187s/3 组）。两个 pending 组（`stc_call_operand_packed`、`straight_environment_operand_pack`）均实测 `FuelExhausted` → 3 个 pending 新站取得真实 verdict。

**合并报告校验**（`m74-merged.json`，54 条目）：每条 `source_sha256` 与 `expected_evidence` 当前值一致，`closure-too-large` 条目不带任何 digest → **0 问题**。

## 4. 折入账本（task 5，`--update` 只）

```bash
SICO_M22_MATCH_ACTUAL=m74-merged.json py -3 tools/census-m22-match-sites.py --update
# LEDGER_WRITTEN sites=549 pending=0 measured=54 adopted_legacy=0
```

exit 0。无任何 digest/verdict 手写；`--update` 按组合并并把 54 组实测写入账本。账本：**549 站 / 136 组，0 pending，0 陈旧**（`--check` → `LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`，exit 0）。逐站核对：3 个原 pending 站（MS-244 `stc_call_operand_packed:3`、MS-245 `:4`、MS-446 `straight_environment_operand_pack:5`）现为 `ir-equal+component-other:FuelExhausted` + 真实 `source_sha256` + `measurement_epoch=sico-m22-match-harness-v1`；`scalar_ir` 25 站现为 `closure-too-large:191fn/1071038B` + pin note。

## 5. `-Scope match` 绿 + revert-red（task 6）

```powershell
.\tools\verify.ps1 -Scope match
# [PASS] match ledger freshness (offline) (5.5s)
#   LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1
# VERIFY_OK scope=match log=…\verify-match-20261218-114416.log   (exit 0)
```

**revert-red 矩阵**（在提交后 TIP `02ac9da` 上，HEAD == 绿账本）：

| 状态 | 操作 | `--check` 结果 | exit |
|---|---|---|---|
| 绿 | 账本 549 站全测（基线） | `LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`，sha256 `ae2113df64d4555e7e6f4b73334561349fdcdf65ccde71c72058b187864ca07f` | 0 |
| **红** | MS-244 `source_sha256` → `deadbeef…`（手写伪造） | `LEDGER_STALE sites=549 reasons=1`，恰 1 条 `parser.sico:stc_call_operand_packed:3:closure-digest 6e7e7475cb05` | 1 |
| **恢复** | `git checkout HEAD -- selfhost/match-component-coverage-v1.json` | `LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`，sha256 `ae2113df…` 逐字节一致（与 HEAD blob `a91cc274c20567fb39edbadc74a9b03788357043` 恒等） | 0 |

即：篡改**已测站**的 digest 立即被 `closure-digest` 点名（红），恢复后回到与 HEAD 逐字节一致的绿。**gate 真实**，非「改期望数字掩盖差异」。

## 6. 固件验证重测（确定性证明，task 6 深化）

在提交后 TIP 上以**验证模式**（非 dirty-only，重测并逐站断言账本）跑受影响 54 组：

```bash
SICO_M22_MATCH_GROUPS="<54 组>" SICO_M22_MATCH_PARALLEL=4 SICO_M22_MATCH_REPORT=m74-verify.json \
cargo test --test selfhost_compiler -- sico_compiler_reproduces_the_frozen_match_site_ledger --exact --nocapture
```

**结果**：`test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 334 filtered out; finished in 1896.76s`，`VERIFY54_WALL=1899s EXIT=0`（日志 `docs/evidence/m22/step-0745-verify.log`）。逐站断言（verdict / `source_sha256` / `ir_sha256` / `component_sha256`）全部与账本一致，**0 `Timeout`** → **账本在确定性 harness 下如实复现**，非仅离线 digest 匹配。

> 这一跑与 §3 的测量跑（`DIRTY_ONLY`，写报告、不断言）互补：测量跑产出 verdict 证据，验证跑证明账本与**重新测量**逐站相等。两者皆 exit 0。

## 7. 未做与诚实判读

- **未跑全量 136 组验证重测**：82 组 / 192 站闭包逐字节未动（STEP-0729 §5.3 全量确定性重冻结产物），重测冗余；本步只对受影响 54 组验证重测（§6）。这与 STEP-0729 §6.2 的「串行全量外推不做」同理（外推 ~4h，超单轮墙钟）。
- **未跑 `-Scope core`**（AGENTS.md / tower 红线：cargo test 在此环境挂 >90min，已测两次）。
- **未跑 `-Scope runner` / `-Scope ui`**（本步只改账本 + 测试计数断言 + STATUS + 证据；`runner` 全量与 `ui` 属 M24/独立轨，非本步）。**但**：更新后的 `selfhost_compiler.rs` 只改计数字面与消息文本，未改任何测量/断言逻辑；测量本身已在本步实跑 4 次（baseline/B/C + 验证重测）且全绿。
- **账本 note 的既有不一致（发现，非本步引入）**：账本有 **195 站**带「IR witness: the whole-file differential pin…」note 但 verdict 为 `FuelExhausted`（非 `closure-too-large`）——HEAD 与 TIP 同数（195），**既有**（STEP-0729 前某次 `--update` 的 note 保留逻辑 `elif not note` 未清旧 pin note），`--check` 不受影响（note 在账本与派生间一致）。本步未修（范围外、与测量正交、不影响 gate）；已按发现归档。
- **未改任何门值 / 闭包定义 / 燃料墙**：`MATCH_CLOSURE_FUNCTION_LIMIT=256`、`MATCH_CLOSURE_BYTE_LIMIT=1MiB`、燃料 1T、`MATCH_MEASUREMENT_EPOCH=sico-m22-match-harness-v1` 均未动；门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO；M22 overall 仍 NO-GO。
- **未改 `docs/plans/strategy-review-replan-v1.md` / `docs/plans/README.md`**（owner 路线只读引用；`docs` 验证绿见 §8）。

## 8. 验证清单（本机，Windows；python = `tools/ensure-python.ps1` 解析为 `py.exe`）

| 命令 | 结果 |
|---|---|
| `py tools/census-m22-match-sites.py --check`（测量前） | `LEDGER_STALE sites=549 reasons=354`（329 closure-digest + 25 bound-reason），exit 1 |
| 脏组 dry-run（`SICO_M22_MATCH_DIRTY_DRY_RUN=1`） | `SICO_M22_MATCH_DIRTY_ONLY: 54 of 136 groups dirty`，exit 0（与 python 分析一致） |
| 冷构建 `cargo test --test selfhost_compiler --no-run` | `Finished … in 4m 44s`，exit 0 |
| baseline（3 组） | `test result: ok. 1 passed … finished in 184.95s`，`BASELINE_WALL=187s EXIT=0` |
| batch B r1（26 组） | `finished in 1063.64s`，`BATCH_B_WALL=1066s EXIT=0`，26 组全 `FuelExhausted` |
| batch C（25 组） | `finished in 875.22s`，`BATCH_C_WALL=877s EXIT=0`，24 FE + 1 `closure-too-large:191fn/1071038B` |
| batch B r2（26 组，重测入独立报告） | `finished in 982.91s`，`BATCH_B2_WALL=985s EXIT=0`，26 组全 `FuelExhausted` |
| 合并报告校验 | 54 条目，0 问题（每条 digest 匹配当前 S） |
| `--update`（m74-merged.json） | `LEDGER_WRITTEN sites=549 pending=0 measured=54 adopted_legacy=0`，exit 0 |
| `--check`（更新后） | `LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`，exit 0 |
| `tools/verify.ps1 -Scope match` | `[PASS] … (5.5s)` + `LEDGER_CURRENT …` + `VERIFY_OK scope=match`，exit 0 |
| revert-red 矩阵（§5） | 绿→红（`closure-digest`，exit 1）→绿（sha256 `ae2113df…` 逐字节一致） |
| 固件验证重测 54 组（§6，提交后 TIP `02ac9da`） | `test result: ok. 1 passed … finished in 1896.76s`，`VERIFY54_WALL=1899s EXIT=0`（`step-0745-verify.log`） |
| `py -m py_compile tools/census-m22-match-sites.py` | 通过 |
| `git diff --check`（提交前） | 干净 |
| `tools/verify.ps1 -Scope docs` | **exit 0**，5 步全 `[PASS]`：`validate-step-0124`（`STEP_0124_OK`，milestones=M14-M28）、`validate-v1-version-single-source`（`V1_VERSION_SINGLE_SOURCE_OK version=0.1.0`）、`user-guide switcher`（28 files / 14 pairs OK）、`status-truth guard`（`STATUS_TRUTH_OK`）、`git diff --check`；`VERIFY_OK scope=docs`，log `target\verify-logs\verify-docs-20261218-114844.log` |
