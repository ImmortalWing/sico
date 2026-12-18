# 2026-12-18 — M78 / WP0-B：冻结 v1.0 发布要求为机器可检查契约 + 当前有效决策登记（含 r1 返工）

日期：2026-12-18。任务：M78 release-gate-contract（分支 `feat/release-gate-contract-freeze-the-v1-0-re`，worktree `wt-78`）。承接 WP0-A（已于 dev tip `75dee46` 关闭）。本轮实现 owner 路由 `docs/plans/strategy-review-replan-v1.md` WP0-B（最小发布合同），并按 **review-m78-r1（seq 165，p1-2items，fix-then-merge）** 返工。**未取号 STEP**（M25 计划首行「no STEP numbers reserved」），以日期命名。

> **r1 返工记录**：评审确认设计（契约/登记拆分、闭合词汇、确定性排序、五项校验性质、登记六字段、revert-red 矩阵全部可复现）成立，保留。返工内容：① 11 处 source 行号订正；② G2/G3 证据定位订正；③ 契约新增 5 项要求（RFC-0045/0047/0059、可复现 bundle、双实现登记）、登记新增 1 条裁决（签名延期）、契约新增 `source_clause`（4 项）；④ 校验器新增 3 项机械检查并修正行数统计方法；⑤ `tools/README.md` 登记脚本；⑥ 证据记录补齐 batch-4 冲突说明与门覆盖说明。

## 1. Owner 指令（WP0-B，逐字）

> 「新建 `release-gate-contract-v1.json`，逐项冻结接受的 RFC、语义规则快照、UI 子门、签名状态、验证 scope、平台与证据等级。它描述“发布要求”，不替代 `tools/release-windows.ps1` 生成的产物级 `release-manifest.json`。」
> 「候选 SHA、实际工具链、命令结果和产物摘要写入每次发布的证据记录及现有 `release-manifest.json`，不写回发布要求本身，避免自引用。」
> 「当前有效决策登记只覆盖 M22/M24/M25/M27/M28、ADR-0020 和发布相关裁决，至少记录 `id`、`status`、`superseded_by`、`release_gate`、`evidence` 和 `revisit_when`。不全量回填历史，不生成重复散文。」
> 「校验器只检查可机械证明的性质：ID 唯一、引用存在、supersession 闭合、发布门引用有效、状态词汇合法。语义正确性仍由运行证据决定。」

退出条件：「release-gate contract 能机械列出每项发布要求及其证据入口，现有产物 manifest 继续承载精确候选身份。」

## 2. 现状盘点（设计前实测存在）

| 项 | 存在 | 位置 / 说明 |
|---|---|---|
| 发布编排脚本 | ✓ | `tools/release-windows.ps1`（629 行）；产物级 `release-manifest.json` 由其在 `dist/v<VERSION>/` 生成（`release-windows.ps1:520-551`）。 |
| 状态门行 | ✓ | `docs/STATUS.md` 总览表：M22/M24/M25/M27/M28 各行（M25 行：「SEMANTICS.md 52 条确认规则冻结（21 条草案延 v1.1）」；「Authenticode 签名（显式延期）」）。 |
| M25 发布范围与出口门 | ✓ | `docs/plans/M25-release-v1-completion.md` §2 入口门（32-58）、§3 出口门 1–7（61-94）、§6 证据等级（117-122）、§3.3 注释（78-81）。 |
| replan 发布范围 | ✓ | `docs/plans/strategy-review-replan-v1.md` WP1（60-64）、§9 发布候选命令（215-220）、「不成为新增发布门」句（63）。 |
| ADR / RFC 索引 | ✓ | `docs/adr/README.md`（33 行；ADR-0020 行为 26 行）、`docs/rfc/README.md`（85 行）。 |
| 平台文档 | ✓ | `docs/platforms/README.md`、`docs/development/README.md`（Windows runtime-verified、macOS/Linux contract-verified、Android blocked/deferred、HarmonyOS proposed/deferred、production external-gated）。 |
| 证据等级 | ✓ | `.agents/skills/sico-step-governance/SKILL.md:18`（29 行文件）、M25 §6。 |
| M24 G1–G6 子门 | ✓ | `docs/plans/M24-vision-closure-gui-application-pilot.md` §3 门 5（**69-82** 行；原登记「64-77」有误，已按 r1 订正）与分项状态（84-122）；runner 证据 `ui_{guest_visible,frame_determinism,click_routing,authority,source}.rs`。 |
| M23 双门 / batch3 冻结 | ✓ | `docs/plans/M23-language-v1-batch-3.md`；RFC-0048/0049 状态 `accepted`。 |
| 语义快照 | ✓ | `SEMANTICS.md`（588 行）：`【确认】` 52 条、`【草案】` 21 条（grep 实测）。 |

## 3. 发布要求契约 `release-gate-contract-v1.json`

schema `sico.release-gate-contract.v1`，`frozen_at=2026-12-18`。**38 项要求**、**11 门**、**7 类 kind**。契约只描述「发布必须满足什么」；候选 SHA、工具链版本、命令结果与产物摘要一律不出现。

### 3.1 按 kind 计数

| kind | 数 |
|---|---|
| accepted-rfc | 8 |
| evidence-level | 4 |
| platform | 6 |
| semantic-rule-snapshot | 2 |
| signature-status | 2 |
| ui-sub-gate | 7 |
| verification-scope | 9 |
| **合计** | **38** |

状态分布：`frozen` 15、`accepted` 8、`green` 4、`partial` 3、`deferred` 3、`contract-verified` 2、`red` 1、`blocked` 1、`proposed` 1。`status` 只取闭合词汇，不编码任何命令结果。

### 3.2 每项要求的授权来源（`source` file:line；★ = r1 订正行，✓ = r1 新增）

| id | kind | status | gate | source |
|---|---|---|---|---|
| REQ-EVID-CLEAN-ROOM-CONSUMER | evidence-level | frozen | m25-exit-1 | docs/plans/M25-release-v1-completion.md:119 |
| REQ-EVID-EXTERNAL-PILLOT-OWNER-GATED | evidence-level | frozen | m25-exit-1 | M25:18（clause SKILL.md:18） |
| REQ-EVID-INTERNAL-FIXTURE | evidence-level | frozen | m25-exit-6 | M25:119（clause SKILL.md:18） |
| REQ-EVID-PRODUCTION-OUT-OF-SCOPE | evidence-level | deferred | m25-exit-7 | M25:120 |
| REQ-M25-DUAL-IMPL-REGISTER-CURRENT | verification-scope | frozen | m25-exit-5 | M25:85 ✓ |
| REQ-M25-REPRODUCIBLE-BUNDLE | verification-scope | frozen | m25-exit-3 | M25:73 ✓ |
| REQ-PLAT-ANDROID-DEFERRED | platform | blocked | m25-exit-4 | M25:26 |
| REQ-PLAT-HARMONYOS-DEFERRED | platform | proposed | m25-exit-4 | M25:101 |
| REQ-PLAT-LINUX-CONTRACT-VERIFIED | platform | contract-verified | m25-exit-4 | M25:83 |
| REQ-PLAT-MACOS-CONTRACT-VERIFIED | platform | contract-verified | m25-exit-4 | M25:24 |
| REQ-PLAT-NO-LABEL-LAUNDERING | platform | frozen | m25-exit-4 | M25:84 |
| REQ-PLAT-WINDOWS-NATIVE | platform | green | m25-exit-3 | M25:74 |
| REQ-RFC-0044-V1-BATCH1 | accepted-rfc | accepted | m25-exit-2 | M25:12 |
| REQ-RFC-0045-STDLIB-BATCH2 | accepted-rfc | accepted | m25-exit-2 | docs/rfc/README.md:54 ✓ |
| REQ-RFC-0046-V1-BATCH2 | accepted-rfc | accepted | m25-exit-2 | M25:12 |
| REQ-RFC-0047-RECORD-TYPES | accepted-rfc | accepted | m25-exit-2 | docs/rfc/README.md:56 ✓ |
| REQ-RFC-0048-V1-BATCH3-COMPARE | accepted-rfc | accepted | m25-exit-2 | M25:67 |
| REQ-RFC-0049-V1-BATCH3-LET | accepted-rfc | accepted | m25-exit-2 | M25:67 |
| REQ-RFC-0056-V1-BATCH4-MATCH-OPTION | accepted-rfc | accepted | m25-exit-2 | docs/plans/strategy-review-replan-v1.md:60 |
| REQ-RFC-0059-SCOPE-EXIT-BINDING | accepted-rfc | accepted | m25-exit-2 | docs/rfc/README.md:73 ✓ |
| REQ-SEM-CONFIRMED-SNAPSHOT-FROZEN | semantic-rule-snapshot | frozen | m25-exit-2 | docs/STATUS.md:14（clause M25:113） |
| REQ-SEM-DRAFT-DEFERRED-V1-1 | semantic-rule-snapshot | deferred | m25-exit-2 | docs/STATUS.md:14 |
| REQ-SIG-AUTHENTICODE-DEFERRED | signature-status | deferred | m25-exit-3 | docs/STATUS.md:14（clause replan:62） |
| REQ-SIG-UNSIGNED-LABELLED | signature-status | frozen | m25-exit-1 | docs/development/RELEASING.md:16 |
| REQ-UI-G1-REAL-OS-WINDOW | ui-sub-gate | green | m24-gate-5 | M24:73 ★ |
| REQ-UI-G2-FRAME-BYTE-IDENTICAL | ui-sub-gate | partial | m24-gate-5 | M24:73 ★ |
| REQ-UI-G3-CLOSED-EVENT | ui-sub-gate | partial | m24-gate-5 | M24:74 ★ |
| REQ-UI-G4-CLICK-ROUTED-TO-NODE | ui-sub-gate | partial | m24-gate-5 | M24:75 ★ |
| REQ-UI-G5-FRAME-DETERMINISM | ui-sub-gate | green | m24-gate-5 | M24:76 ★ |
| REQ-UI-G6-CLEAN-ROOM-CONSUMER | ui-sub-gate | green | m24-gate-5 | M24:77 ★ |
| REQ-UI-M24-GATE5-NOT-FLIPPED | ui-sub-gate | red | m24-gate-5 | M24:111 ★ |
| REQ-VERIFY-SCOPE-CORE | verification-scope | frozen | m25-exit-6 | replan:219 ★ |
| REQ-VERIFY-SCOPE-DOCS | verification-scope | frozen | m25-exit-6 | replan:215 |
| REQ-VERIFY-SCOPE-INDEPENDENT-RESULTS | verification-scope | frozen | m25-entry | replan:61 |
| REQ-VERIFY-SCOPE-MATCH | verification-scope | frozen | m25-exit-5 | replan:216 |
| REQ-VERIFY-SCOPE-RELEASE-WINDOWS | verification-scope | frozen | m19-release | replan:223 |
| REQ-VERIFY-SCOPE-RUNNER | verification-scope | frozen | m25-exit-6 | replan:218 ★ |
| REQ-VERIFY-SCOPE-UI | verification-scope | frozen | m24-gate-5 | replan:217 |

> M24 = `docs/plans/M24-vision-closure-gui-application-pilot.md`，M25 = `docs/plans/M25-release-v1-completion.md`，replan = `docs/plans/strategy-review-replan-v1.md`。

**r1 订正行逐条核验（新行原文，均含授权文本）**：
`M24:69`「5. Native UI library mechanism (re-designated 2026-11-19; was the GUI」；`M24:73`「window (G1), presents a frame it observes byte-identically (G2),」；`M24:74`「receives the `closed` event (G3), receives a click routed to a node」；`M24:75`「handle (G4), renders the same tree to N byte-identical frames across」；`M24:76`「processes (G5), and a clean-room-consumer guest UI capability builds and」；`M24:77`「runs against a real window (G6). No silent fallback, no native escape,」；`M24:111`「⇒ 本门仍 NO-GO（owner 2026-11-29 裁决：只登记、不翻转），未翻转。**」；`replan:219`「.\tools\verify.ps1 -Scope core」；`replan:218`「.\tools\verify.ps1 -Scope runner」；`docs/adr/README.md:26`「| [ADR-0020] … accepted by tower sign-off … 取代 ADR-0018 §2 令牌表 |」（原 :34 越界，文件 33 行）。

### 3.3 门登记（`release_gate` 引用值）

`m19-release`（M25:54）、`m23-exit`（M25:34）、`m24-gate-5`（**M24:69** ★）、`m25-entry`（M25:32）、`m25-exit-1`…`m25-exit-7`（M25:62/67/72/82/85/88/91）。每项要求的 `release_gate` 必须落在此集；要求不得为 `null`（校验器第 11 项），登记裁决可为 `null`（解耦）。

### 3.4 r1 证据定位订正（P1-2）

| id | 原 evidence | r1 evidence |
|---|---|---|
| REQ-UI-G2-FRAME-BYTE-IDENTICAL | runner/sico-runner/tests/ui_frame_determinism.rs L1-L5（该文件头为「formal G5专测」） | **runner/sico-runner/tests/ui_guest_visible.rs L1022**（`guest_run_presents_a_real_frame_byte_identical_to_offscreen_oracle`，注释「G2: …」） |
| REQ-UI-G3-CLOSED-EVENT | runner/sico-runner/tests/ui_source.rs L1-L5（该文件头为源侧发射，G6） | **runner/sico-runner/tests/ui_guest_visible.rs L1072**（`guest_poll_event_delivers_closed_after_host_close`，注释「G3: …」） |

（`ui_frame_determinism.rs` 保留为 REQ-UI-G5 的证据、`ui_source.rs` 保留为 REQ-UI-G6 的证据——分别与其门相符。）

## 4. 当前有效决策登记 `docs/ledger/decision-register-v1.json`

schema `sico.decision-register.v1`，**10 条**（9 条 `current` + 1 条被取代的紧邻前身 `DEC-M22-STOPLOSS-2026-12-03`）。只记录六字段 + 文档引用，不重复散文。

| id | status | superseded_by | release_gate | source |
|---|---|---|---|---|
| DEC-ADR-0020-PRISM-TOKENS | current | — | m24-gate-5 | docs/adr/README.md:26 ★ |
| DEC-M22-STOPLOSS-2026-12-03 | superseded | DEC-M22-STOPLOSS-REVOKED | — | M25:47 |
| DEC-M22-STOPLOSS-REVOKED | current | — | — | M25:48 |
| DEC-M24-GATE5-RESIDUAL-HANDOFF | current | — | m24-gate-5 | M24:119 |
| DEC-M24-GATE5-SCOPE | current | — | m24-gate-5 | M24:113 |
| DEC-M25-RELEASE-SCOPE | current | — | m25-entry | replan:60 |
| DEC-M25-SIGNING-DEFERRAL | current | — | m25-exit-3 | replan:62 ✓ |
| DEC-M25-TWO-VERDICTS | current | — | m25-exit-1 | M25:63 |
| DEC-M27-NON-INTERFERENCE | current | — | — | M27:34 |
| DEC-M28-NON-INTERFERENCE | current | — | — | M28:33 |

M27/M28 的 `release_gate=null` 有显式来源（M27:34 / M28:33 Non-interference invariant；replan:63）。`DEC-M25-SIGNING-DEFERRAL` 记录 Authenticode 延期裁决：先出明确未签名 release-candidate 证据包，正式 v1.0 GO 等签名演练；RC 只是证据通道/候选标签，不提前建 `v1.0` 标签或 bump `1.0.0`（replan:62）。

## 5. 校验器 `tools/validate-release-gate-contract.ps1`

只检查可机械证明性质，每项失败为「类型 + 违规 id + 属性」一行消息，非零退出：

1. 两文件存在且 JSON 可解析、schema 匹配；
2. **ID 唯一**（契约 + 登记全并集）；
3. **引用存在**（`evidence.path`、`source.path`、`source_clause.path` 均存在）；
4. **证据定位符可解析**（`L<n>` / `L<a>-L<b>` 在文件行数内，或 `#<text>` 逐字出现——UTF-8 显式读取）；
5. **supersession 闭合**（`superseded_by` 为空或指向已存在 decision id，且沿链无环）；
6. **发布门引用有效**（`null` 或契约门登记中的 id）；
7. **状态词汇合法**（11 词闭合：`accepted, blocked, contract-verified, current, deferred, frozen, green, partial, proposed, red, superseded`）；
8. **kind 词汇合法**（7 类闭合）；
9. **确定性**：requirement/gate/decision id 均严格升序；
10. **`source.line` / `source_clause.line` 在引用文件行数内**（r1 新增；此检查本可提前捕获 P1-1）；
11. **每条发布要求必带 `release_gate`**（r1 新增；仅登记裁决可解耦）。

**r1 修复的方法缺陷**：原行数统计用 `Get-Content | Measure-Object -Line`，对数组输入计数错误（M25 实测 108 vs 真实 129；replan 113 vs 229），导致越界 `source.line` 漏检。已改为 `[IO.File]::ReadAllLines($path).Length`，与 `grep -c ""` 完全一致（M25=129、replan=229、SKILL=29、STATUS=27、SEMANTICS=588、ui_guest_visible.rs=1146、adr README=33）。

**不做**语义正确性证明。

## 6. 确定性论证

数组按 id 严格升序（校验器第 9 项强制）；对象键序固定（要求 `id,kind,status,title,requirement,release_gate,evidence,source[,source_clause]`；裁决 `id,status,superseded_by,title,decision,release_gate,evidence,revisit_when,source`）；LF 行尾、无 BOM、尾部单换行；`git diff --check` 通过。无生成器脚本（WP0-B 未要求）；未来生成器必须满足同一排序与键序，本校验器作回归门。

## 7. Revert-red 矩阵（r1 扩展至 8 例；每次一项性质）

| 用例 | 变异 | 期望失败消息 | 退出 | 恢复后同前态 |
|---|---|---|---|---|
| 重复 id | `REQ-RFC-0045-STDLIB-BATCH2` → `REQ-RFC-0044-V1-BATCH1` | `DUPLICATE_ID id=REQ-RFC-0044-V1-BATCH1` | 1 | ✓ |
| 证据路径指向缺失文件 | `SEMANTICS.md` → `SEMANTICS-MISSING.md` | `PATH_MISSING id=REQ-SEM-CONFIRMED-SNAPSHOT-FROZEN path=SEMANTICS-MISSING.md` | 1 | ✓ |
| `superseded_by` 悬空 | `DEC-M22-STOPLOSS-REVOKED` → `DEC-NONE` | `SUPERSEDED_BY_DANGLING id=DEC-M22-STOPLOSS-2026-12-03 superseded_by=DEC-NONE` | 1 | ✓ |
| 引用不存在的发布门 | `m25-exit-2` → `m99-bogus` | `RELEASE_GATE_INVALID id=REQ-RFC-0044-V1-BATCH1 release_gate=m99-bogus` | 1 | ✓ |
| 非法状态词 | `frozen` → `bogus-lexicon`（仅首处） | `STATUS_ILLEGAL id=REQ-EVID-CLEAN-ROOM-CONSUMER status=bogus-lexicon` | 1 | ✓ |
| **越界 `source.line`**（r1 新增） | `"line": 73` → `"line": 99999` | `SOURCE_LINE_OUT_OF_RANGE id=REQ-UI-G1-REAL-OS-WINDOW … line=99999 file_lines=525` | 1 | ✓ |
| **要求缺 `release_gate`**（r1 新增） | `m25-entry` → `""` | `RELEASE_GATE_MISSING id=REQ-VERIFY-SCOPE-INDEPENDENT-RESULTS` | 1 | ✓ |
| **越界定位符**（r1 新增） | `L1022` → `L1147` | `LOCATOR_UNRESOLVED id=REQ-UI-G2-FRAME-BYTE-IDENTICAL … reason=line 1147 out of 1..1146` | 1 | ✓ |

每轮变异后退出码 1、消息含具体 id 与属性；恢复后契约/登记 sha256 与前态逐字节相同（`6e72a5cc…` / `d96eb8ab…`），`git status` 无本次改动残留。干净重跑：`VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10`（exit 0）。

## 8. 命令与退出码（2026-12-18，本 worktree）

| 命令 | 结果 |
|---|---|
| `tools/validate-release-gate-contract.ps1` | exit 0，`requirements=38 gates=11 decisions=10` |
| revert-red 矩阵 8 例 | 每例 exit 1，消息见 §7 |
| `tools/verify.ps1 -Scope docs` | exit 0（§10） |

## 9. 有意未冻结 / 明确排除（诚实边界）

- **候选 SHA / 工具链版本 / 命令结果 / 产物摘要**：按 WP0-B 逐字排除，属每次发布的证据记录与产物级 `release-manifest.json`。
- **M22 自举内容与门值**：非 v1.0 发布门（replan:63 / M25:41-53），仅登记「解耦」裁决。
- **batch 1–3 之外的逐字节冻结产物**（语料 / 诊断 / formatter 快照）：属 M25 §3.2 冻结执行，不在契约静态描述。
- **UI `select` / `ui@2` 动效 / WP2 之外控件**：v1.1 / 后续或 M28 非门面（M24:78-81 / M28:33 / replan:76）。
- **外部 GUI 转换器与 M26 PDF**：`PRJ-xxxx` 外部项目，非 v1.0 发布门（M25:4 / replan:63）。
- **M19 发布工程内部细节**（registry 部署排练、公共 rollout）：owner 门控；仅冻结「M19 CI/release engineering green and current」入口（M25:54）。
- **`m23-exit` 门判据**：M23 出口审计 = M23 batch 3 GO + 冻结，其静态内容已由 `REQ-RFC-0048` / `REQ-RFC-0049` + 语义快照两行承载（M25:34/67），无需独立要求行。
- **batch 4 与 batch 1–3 的冲突（P2-2，明示）**：M25 §1.1 只点名 batches 1–3；replan WP1:60 把「已接线 batch 4」纳入发布范围。**后出的 owner 登记 replan 优先**，故 RFC-0056 冻结；契约以 replan:60 为授权来源，M25 §1.1 的「batches 1–3」表述保留为更早的冻结范围声明。
- **RFC-0045/0047/0059 的覆盖（P2-5）**：三条已接受、属已交付语言面，已作为 `accepted-rfc` 行冻结（§3.2），由语义快照 + 冻结语料覆盖，非 batch-freeze 项。

## 10. `tools/verify.ps1 -Scope docs` 结果

两次运行均 **exit 0，5/5 PASS**：validate-step-0124（`STEP_0124_OK`）、validate-v1-version-single-source（`V1_VERSION_SINGLE_SOURCE_OK version=0.1.0`）、user-guide switcher（28 文件 / 14 对）、status-truth guard（`STATUS_TRUTH_OK`）、git diff --check。日志：`target/verify-logs/verify-docs-20261218-135943.log`（r1 前）、`verify-docs-20261218-143920.log`（r1 后，含 `tools/README.md` 登记）。

## 11. 未验证项（明示）

- 未运行 `-Scope core`（本机 >90 分钟悬挂，M76 记录，禁止）；未运行 `-Scope ui`/`runner`/`match`（发布候选才跑全量）。
- 未改动 `tools/verify.ps1`（M79 单独接线本校验器到 verify scope）；本校验器尚未接入任何 verify scope。
- 未跑任何 cargo 构建/测试（零 Rust 改动）。
