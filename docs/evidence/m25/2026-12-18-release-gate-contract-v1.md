# 2026-12-18 — M78 / WP0-B：冻结 v1.0 发布要求为机器可检查契约 + 当前有效决策登记

日期：2026-12-18。任务：M78 release-gate-contract（分支 `feat/release-gate-contract-freeze-the-v1-0-re`，worktree `wt-78`）。承接 WP0-A（已于 dev tip `75dee46` 关闭：`-Scope docs` 5/5 PASS、`-Scope match` `LEDGER_CURRENT sites=549 groups=136`、无权威文档再以「已撤销 M22 stop-loss」为现行）。本轮实现 owner 路由 `docs/plans/strategy-review-replan-v1.md` WP0-B（最小发布合同）：新建发布要求契约、当前有效决策登记与只检查可机械性质的最小校验器。**未取号 STEP**（M25 计划首行声明「no STEP numbers reserved」），故本文件以日期命名，不声明 STEP 编号。

## 1. Owner 指令（WP0-B，逐字）

> 「新建 `release-gate-contract-v1.json`，逐项冻结接受的 RFC、语义规则快照、UI 子门、签名状态、验证 scope、平台与证据等级。它描述“发布要求”，不替代 `tools/release-windows.ps1` 生成的产物级 `release-manifest.json`。」
> 「候选 SHA、实际工具链、命令结果和产物摘要写入每次发布的证据记录及现有 `release-manifest.json`，不写回发布要求本身，避免自引用。」
> 「当前有效决策登记只覆盖 M22/M24/M25/M27/M28、ADR-0020 和发布相关裁决，至少记录 `id`、`status`、`superseded_by`、`release_gate`、`evidence` 和 `revisit_when`。不全量回填历史，不生成重复散文。」
> 「校验器只检查可机械证明的性质：ID 唯一、引用存在、supersession 闭合、发布门引用有效、状态词汇合法。语义正确性仍由运行证据决定。」

退出条件：「release-gate contract 能机械列出每项发布要求及其证据入口，现有产物 manifest 继续承载精确候选身份。」

## 2. 现状盘点（设计前实测存在）

| 项 | 存在 | 位置 / 说明 |
|---|---|---|
| 发布编排脚本 | ✓ | `tools/release-windows.ps1`（629 行）；产物级 `release-manifest.json` 由其在 `dist/v<VERSION>/` 生成（`$manifest = [ordered]@{ schema='sico.toolchain-release.v1' … codeSigning='unsigned' … }`，`release-windows.ps1:520-551`），携带候选 commit/工具链/checksum/资产摘要。 |
| 状态门行 | ✓ | `docs/STATUS.md` 总览表：M22/M24/M25/M27/M28 各行（M25 行第 14 行：「SEMANTICS.md 52 条确认规则冻结（21 条草案延 v1.1）」；「Authenticode 签名（显式延期）」）。 |
| M25 发布范围与出口门 | ✓ | `docs/plans/M25-release-v1-completion.md` §2 入口门（32-58 行）、§3 出口门 1–7（61-94 行）、§6 证据等级（117-122 行）；§3.3 注释（78-81 行）把「native UI library mechanism」收窄为 G1–G6 机制面。 |
| replan 发布范围 | ✓ | `docs/plans/strategy-review-replan-v1.md` WP1（60-64 行）「发布范围只含 … 已接线 batch 4 …」；§9 发布候选命令（215-220 行）；「不成为新增发布门」句（63 行）。 |
| ADR / RFC 索引 | ✓ | `docs/adr/README.md`（ADR-0001…0022 状态登记）、`docs/rfc/README.md`（RFC-0001…0065 状态登记，含 RFC-0057 withdrawn）。 |
| 平台文档 | ✓ | `docs/platforms/README.md`（状态词 `verified/contract-verified/blocked/proposed/not-implemented`）、`docs/development/README.md`（开发状态表：Windows runtime-verified、macOS/Linux contract-verified、Android blocked/deferred、HarmonyOS proposed/deferred、production external-gated）。 |
| 证据等级 | ✓ | `.agents/skills/sico-step-governance/SKILL.md:18`（`internal-fixture`/`clean-room-consumer`/`external-pilot`/`production` 分别登记；合同测试仅 `contract-verified`）、M25 §6。 |
| M24 G1–G6 子门 | ✓ | `docs/plans/M24-vision-closure-gui-application-pilot.md` §3 门 5（64-77 行）与分项状态（84-92、113-122 行）；runner 证据 `runner/sico-runner/tests/ui_{guest_visible,frame_determinism,click_routing,authority,source}.rs`。 |
| M23 双门 / batch3 冻结 | ✓ | `docs/plans/M23-language-v1-batch-3.md`；RFC-0048/0049 状态 `accepted`（owner 2026-09-30）。 |
| 语义快照 | ✓ | `SEMANTICS.md`：`【确认】` 52 条、`【草案】` 21 条（`grep -c` 实测），条目以 `SEM-nnn` 稳定编号。 |

## 3. 发布要求契约 `release-gate-contract-v1.json`

schema `sico.release-gate-contract.v1`，`contract_version=v1`，`target_release=v1.0`，`frozen_at=2026-12-18`。**33 项要求**、**11 门**、**7 类 kind**。契约只描述「发布必须满足什么」；候选 SHA、工具链版本、命令结果与产物摘要一律不出现（`purpose`/`authority` 字段与每项要求的字段集合均无此类值；`frozen_at`/`target_release` 是契约身份，非命令结果）。

### 3.1 按 kind 计数

| kind | 数 |
|---|---|
| accepted-rfc | 5 |
| evidence-level | 4 |
| platform | 6 |
| semantic-rule-snapshot | 2 |
| signature-status | 2 |
| ui-sub-gate | 7 |
| verification-scope | 7 |
| **合计** | **33** |

状态分布：`frozen` 13、`accepted` 5、`green` 4、`partial` 3、`deferred` 3、`contract-verified` 2、`red` 1、`blocked` 1、`proposed` 1。`status` 只取闭合词汇（见 §5），不编码任何命令结果（避免自引用）。

### 3.2 每项要求的授权来源（`source` file:line）

| id | kind | status | gate | source |
|---|---|---|---|---|
| REQ-EVID-CLEAN-ROOM-CONSUMER | evidence-level | frozen | m25-exit-1 | docs/plans/M25-release-v1-completion.md:119 |
| REQ-EVID-EXTERNAL-PILLOT-OWNER-GATED | evidence-level | frozen | m25-exit-1 | docs/plans/M25-release-v1-completion.md:18 |
| REQ-EVID-INTERNAL-FIXTURE | evidence-level | frozen | m25-exit-6 | docs/plans/M25-release-v1-completion.md:119 |
| REQ-EVID-PRODUCTION-OUT-OF-SCOPE | evidence-level | deferred | m25-exit-7 | docs/plans/M25-release-v1-completion.md:120 |
| REQ-PLAT-ANDROID-DEFERRED | platform | blocked | m25-exit-4 | docs/plans/M25-release-v1-completion.md:26 |
| REQ-PLAT-HARMONYOS-DEFERRED | platform | proposed | m25-exit-4 | docs/plans/M25-release-v1-completion.md:101 |
| REQ-PLAT-LINUX-CONTRACT-VERIFIED | platform | contract-verified | m25-exit-4 | docs/plans/M25-release-v1-completion.md:83 |
| REQ-PLAT-MACOS-CONTRACT-VERIFIED | platform | contract-verified | m25-exit-4 | docs/plans/M25-release-v1-completion.md:24 |
| REQ-PLAT-NO-LABEL-LAUNDERING | platform | frozen | m25-exit-4 | docs/plans/M25-release-v1-completion.md:84 |
| REQ-PLAT-WINDOWS-NATIVE | platform | green | m25-exit-3 | docs/plans/M25-release-v1-completion.md:74 |
| REQ-RFC-0044-V1-BATCH1 | accepted-rfc | accepted | m25-exit-2 | docs/plans/M25-release-v1-completion.md:12 |
| REQ-RFC-0046-V1-BATCH2 | accepted-rfc | accepted | m25-exit-2 | docs/plans/M25-release-v1-completion.md:12 |
| REQ-RFC-0048-V1-BATCH3-COMPARE | accepted-rfc | accepted | m25-exit-2 | docs/plans/M25-release-v1-completion.md:67 |
| REQ-RFC-0049-V1-BATCH3-LET | accepted-rfc | accepted | m25-exit-2 | docs/plans/M25-release-v1-completion.md:67 |
| REQ-RFC-0056-V1-BATCH4-MATCH-OPTION | accepted-rfc | accepted | m25-exit-2 | docs/plans/strategy-review-replan-v1.md:60 |
| REQ-SEM-CONFIRMED-SNAPSHOT-FROZEN | semantic-rule-snapshot | frozen | m25-exit-2 | docs/STATUS.md:14 |
| REQ-SEM-DRAFT-DEFERRED-V1-1 | semantic-rule-snapshot | deferred | m25-exit-2 | docs/STATUS.md:14 |
| REQ-SIG-AUTHENTICODE-DEFERRED | signature-status | deferred | m25-exit-3 | docs/STATUS.md:14 |
| REQ-SIG-UNSIGNED-LABELLED | signature-status | frozen | m25-exit-1 | docs/development/RELEASING.md:16 |
| REQ-UI-G1-REAL-OS-WINDOW | ui-sub-gate | green | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:66 |
| REQ-UI-G2-FRAME-BYTE-IDENTICAL | ui-sub-gate | partial | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:66 |
| REQ-UI-G3-CLOSED-EVENT | ui-sub-gate | partial | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:66 |
| REQ-UI-G4-CLICK-ROUTED-TO-NODE | ui-sub-gate | partial | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:66 |
| REQ-UI-G5-FRAME-DETERMINISM | ui-sub-gate | green | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:67 |
| REQ-UI-G6-CLEAN-ROOM-CONSUMER | ui-sub-gate | green | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:67 |
| REQ-UI-M24-GATE5-NOT-FLIPPED | ui-sub-gate | red | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:88 |
| REQ-VERIFY-SCOPE-CORE | verification-scope | frozen | m25-exit-6 | docs/plans/strategy-review-replan-v1.md:218 |
| REQ-VERIFY-SCOPE-DOCS | verification-scope | frozen | m25-exit-6 | docs/plans/strategy-review-replan-v1.md:215 |
| REQ-VERIFY-SCOPE-INDEPENDENT-RESULTS | verification-scope | frozen | m25-entry | docs/plans/strategy-review-replan-v1.md:61 |
| REQ-VERIFY-SCOPE-MATCH | verification-scope | frozen | m25-exit-5 | docs/plans/strategy-review-replan-v1.md:216 |
| REQ-VERIFY-SCOPE-RELEASE-WINDOWS | verification-scope | frozen | m19-release | docs/plans/strategy-review-replan-v1.md:223 |
| REQ-VERIFY-SCOPE-RUNNER | verification-scope | frozen | m25-exit-6 | docs/plans/strategy-review-replan-v1.md:217 |
| REQ-VERIFY-SCOPE-UI | verification-scope | frozen | m24-gate-5 | docs/plans/strategy-review-replan-v1.md:217 |

### 3.3 门登记（`release_gate` 引用值）

`m19-release`（M25:54）、`m23-exit`（M25:34）、`m24-gate-5`（M24:64）、`m25-entry`（M25:32）、`m25-exit-1`…`m25-exit-7`（M25:62/67/72/82/85/88/91）。每项要求的 `release_gate` 必须落在此集，或为 `null`（解耦 / 非发布门）。

## 4. 当前有效决策登记 `docs/ledger/decision-register-v1.json`

schema `sico.decision-register.v1`，**9 条当前裁决**（8 条 `current` + 1 条被取代的紧邻前身 `DEC-M22-STOPLOSS-2026-12-03`，仅为其被当前裁决 `DEC-M22-STOPLOSS-REVOKED` 以名引用而保留，以保证 supersession 图闭合，属「非回填」边界内的最小例外）。只记录 `id`/`status`/`superseded_by`/`release_gate`/`evidence`/`revisit_when` 六字段 + 文档引用，不重复散文。

| id | status | superseded_by | release_gate | source |
|---|---|---|---|---|
| DEC-ADR-0020-PRISM-TOKENS | current | — | m24-gate-5 | docs/adr/README.md:34 |
| DEC-M22-STOPLOSS-2026-12-03 | superseded | DEC-M22-STOPLOSS-REVOKED | — | docs/plans/M25-release-v1-completion.md:47 |
| DEC-M22-STOPLOSS-REVOKED | current | — | — | docs/plans/M25-release-v1-completion.md:48 |
| DEC-M24-GATE5-RESIDUAL-HANDOFF | current | — | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:119 |
| DEC-M24-GATE5-SCOPE | current | — | m24-gate-5 | docs/plans/M24-vision-closure-gui-application-pilot.md:113 |
| DEC-M25-RELEASE-SCOPE | current | — | m25-entry | docs/plans/strategy-review-replan-v1.md:60 |
| DEC-M25-TWO-VERDICTS | current | — | m25-exit-1 | docs/plans/M25-release-v1-completion.md:63 |
| DEC-M27-NON-INTERFERENCE | current | — | — | docs/plans/M27-harness-ai-script-orchestration.md:34 |
| DEC-M28-NON-INTERFERENCE | current | — | — | docs/plans/M28-native-ui-interaction-motion-controls.md:33 |

M27/M28 的 `release_gate=null` 有显式来源：M27 计划行 34 与 M28 计划行 33 的「Non-interference invariant … does not delay or alter M25 v1.0 release gates」，以及 replan 行 63「M27 和 M28 的 `ui@2`/动效扩展均不成为新增发布门」。

## 5. 校验器 `tools/validate-release-gate-contract.ps1`

只检查**可机械证明**的性质，每项失败为「类型 + 违规 id + 属性」的一行消息，非零退出：

1. 两文件存在且 JSON 可解析、schema 匹配；
2. **ID 唯一**（跨契约 + 登记的 requirement/gate/decision id 全并集唯一）；
3. **引用存在**（`evidence.path`、`source.path` 均存在）；
4. **证据定位符可解析**（`L<n>` / `L<a>-L<b>` 在文件行数内，或 `#<text>` 在文件中逐字出现——UTF-8 显式读取）；
5. **supersession 闭合**（`superseded_by` 为空或指向已存在 decision id，且沿链无环）；
6. **发布门引用有效**（`null` 或契约门登记中的 id）；
7. **状态词汇合法**（闭合词汇 = `accepted, blocked, contract-verified, current, deferred, frozen, green, partial, proposed, red, superseded`）；
8. **kind 词汇合法**（7 类闭合）；
9. **确定性**：requirement/gate/decision id 均严格升序。

**不做**语义正确性证明：某项要求是否在发布时真被满足，由运行证据与发布 verdict 决定，校验器不得替代。

## 6. 确定性论证（重跑 / 重排零churn）

- 数组按 id **严格升序**（校验器第 9 项强制）；对象键序固定（`id,kind,status,title,requirement,release_gate,evidence,source`；决策 `id,status,superseded_by,title,decision,release_gate,evidence,revisit_when,source`）。
- LF 行尾、无 BOM、尾部单换行；`git diff --check` 通过。
- 无生成器脚本（WP0-B 未要求），契约与登记为手写但按固定键序；校验器以「id 严格升序」作为机器可查的防churn性质；若未来增加生成器，其输出必须满足同一排序与键序，本校验器即作为回归门。
- 本轮实测：5 轮 revert-red 后两文件 sha256 与 HEAD 逐字节相同（见 §7）。

## 7. Revert-red 矩阵（每次一项性质，校验器须以具体消息与违规 id 失败）

| 用例 | 变异 | 期望失败消息 | 校验器退出 | 恢复后同 HEAD |
|---|---|---|---|---|
| 重复 id | `REQ-SEM-CONFIRMED-SNAPSHOT-FROZEN` → `REQ-EVID-CLEAN-ROOM-CONSUMER` | `DUPLICATE_ID id=REQ-EVID-CLEAN-ROOM-CONSUMER` | 1 | ✓ sha256 相同 |
| 证据路径指向缺失文件 | `SEMANTICS.md` → `SEMANTICS-MISSING.md` | `PATH_MISSING id=REQ-SEM-CONFIRMED-SNAPSHOT-FROZEN path=SEMANTICS-MISSING.md` | 1 | ✓ |
| `superseded_by` 悬空 | `DEC-M22-STOPLOSS-REVOKED` → `DEC-NONE` | `SUPERSEDED_BY_DANGLING id=DEC-M22-STOPLOSS-2026-12-03 superseded_by=DEC-NONE` | 1 | ✓ |
| 引用不存在的发布门 | `m25-exit-2` → `m99-bogus` | `RELEASE_GATE_INVALID id=REQ-SEM-CONFIRMED-SNAPSHOT-FROZEN release_gate=m99-bogus` | 1 | ✓ |
| 非法状态词 | `frozen` → `bogus-lexicon`（仅首处） | `STATUS_ILLEGAL id=REQ-EVID-CLEAN-ROOM-CONSUMER status=bogus-lexicon` | 1 | ✓ |

每轮变异后 `tools/validate-release-gate-contract.ps1` 退出码 1，消息含具体 id 与属性；恢复后两文件 sha256 与 HEAD 完全一致（`4127c6cc…` / `5865556e…`），`git status --short` 无输出。

## 8. 命令与退出码（2026-12-18，本 worktree）

| 命令 | 结果 |
|---|---|
| `powershell -NoProfile -ExecutionPolicy Bypass -File tools/validate-release-gate-contract.ps1` | exit 0，`VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=33 gates=11 decisions=9` |
| revert-red 矩阵 5 例 | 每例 exit 1，消息见 §7 |
| `tools/verify.ps1 -Scope docs` | exit 0（步骤见 §10） |

## 9. 有意未冻结（诚实边界）

- **候选 SHA / 工具链版本 / 命令结果 / 产物摘要**：按 WP0-B 逐字排除，属每次发布的证据记录与产物级 `release-manifest.json`（`tools/release-windows.ps1` 生成），契约与登记均未承载。
- **M22 自举内容与门值**：M22 不是 v1.0 发布门（replan:63 / M25:41-53），契约不冻结其门值，仅登记「解耦」裁决。
- **M23 之外的 language v1 冻结细节**：语料 / 诊断 / formatter 的逐字节快照属 M25 §3.2 冻结执行，不在本契约静态描述（契约记录「必须冻结」这一要求及其证据入口，不替代冻结产物）。
- **UI `select` / `ui@2` 动效 / WP2 之外控件**：均为 v1.1 / 后续或 M28 非门面，未冻结为 v1.0 要求（M24:78-81 / M28:33 / replan:76）。
- **外部 GUI 转换器与 M26 PDF**：`PRJ-xxxx` 外部项目，非 v1.0 发布门（M25:4 / replan:63），未冻结。
- **M19 发布工程内部细节**（registry 部署排练、公共 rollout）：owner 门控，未冻结为 v1.0 发布要求，仅冻结「M19 CI/发布工程 green and current」入口（M25:54）。

## 10. `tools/verify.ps1 -Scope docs` 结果

- exit 0；步骤与摘要见最终报告（`target/verify-logs/verify-docs-*.log`）。

## 11. 未验证项（明示）

- 未运行 `-Scope core`（本机 >90 分钟悬挂，M76 记录，禁止）；未运行 `-Scope ui`/`runner`/`match`（WP0-B 只要求契约与校验器，发布候选才跑全量）。
- 未改动 `tools/verify.ps1`（M79 单独接线本校验器到 verify scope）——本契约校验器暂未接入任何 `verify` scope。
- 未跑任何 cargo 构建/测试（零 Rust 改动）。
