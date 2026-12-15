# STEP-0726 — M27/M28 合同追认：记录 owner 接受（非翻门）

日期：2026-12-15。owner 指令（verbatim，2026-12-15）：**「两套都接受」**——owner 追认 M27 合同集（ADR-0021 + RFC-0060/0061/0062/0063）与 M28 合同集（ADR-0022 + RFC-0064/RFC-0065）两套合同。本轮是**追认记录**，owner 已作决定，本文件只记录已作出的接受；**任何门值、STEP 前沿编号、WIT 文本、账本计数均未改变，未 push**。

## 1. 八个合同 before / after 状态行

| 文档 | before（状态行） | after（状态行） |
|---|---|---|
| `docs/adr/ADR-0021-...md` | `> - status: **proposed** (owner ratification pending; M27 Phase H0 entry-gate item 5)` | `> - status: **accepted** (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)` |
| `docs/adr/ADR-0022-...md` | `> - status: **proposed** (Phase U0 of M28; owner ratification pending)` | `> - status: **accepted** (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)` |
| `docs/rfc/RFC-0060-...md` | `> - status: proposed (owner ratification pending; M27 Phase H0 entry-gate item 5)` | `> - status: accepted (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)` |
| `docs/rfc/RFC-0061-...md` | `> - status: proposed (owner ratification pending; M27 Phase H0 entry-gate item 5)` | `> - status: accepted (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)` |
| `docs/rfc/RFC-0062-...md` | `> - status: proposed (owner ratification pending; M27 Phase H0 entry-gate item 5)` | `> - status: accepted (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)` |
| `docs/rfc/RFC-0063-...md` | `> - status: proposed (owner ratification pending; M27 Phase H0 entry-gate item 5)` | `> - status: accepted (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)` |
| `docs/rfc/RFC-0064-...md` | `> - status: **proposed** (Phase U0 of M28; owner ratification pending)` | `> - status: **accepted** (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)` |
| `docs/rfc/RFC-0065-...md` | `> - status: **proposed** (Phase U0 of M28; owner ratification pending)` | `> - status: **accepted** (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)` |

仅第 3 行状态元数据变更（7 份合同各 1 个 hunk）；RFC-0064 另带一处裁决状态句的时态限定（第 106 行，第 2 个 hunk，见 §3），决策实质未变。每个文档其余 header 字段（date / owners / supersedes / superseded-by / depends / pairs）与正文章节逐字节未动（RFC-0064 除该时态限定句外同样未动）。粗体标记按各文档原 header 风格保留（ADR-0021/0022、RFC-0064/0065 原为 `**proposed**` → `**accepted**`；RFC-0060–0063 原为 `proposed` → `accepted`）。

## 2. 索引行变更

`docs/adr/README.md`（行 27、29）：

- `| [ADR-0021](...) | proposed（owner 批准待定；M27 Phase H0 入口门第 5 项） | ... |` → `| [ADR-0021](...) | **accepted（owner 2026-12-15「两套都接受」；M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结）** | ... |`
- `| [ADR-0022](...) | proposed（owner ratification pending；M28 U0 合同，Phase U0） | ... |` → `| [ADR-0022](...) | **accepted（owner 2026-12-15「两套都接受」；M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结）** | ... |`

`docs/rfc/README.md`（行 75–78、80–81）：

- RFC-0060/0061/0062/0063 四行：`proposed（owner 批准待定；M27 Phase H0 入口门第 5 项）` → `**accepted（owner 2026-12-15「两套都接受」；M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结）**`
- RFC-0064/0065 两行：`proposed（owner ratification pending；M28 U0，Phase U0；实现另立 STEP）` → `**accepted（owner 2026-12-15「两套都接受」；M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结；实现另立 STEP）**`（保留「实现另立 STEP」事实条款）

升序未乱、未触其他行；`下一可用编号` 保持 `ADR-0023`（`docs/adr/README.md:31`）与 `RFC-0066`（`docs/rfc/README.md:83`）。

## 3. 扫描到的「待追认」语句及处理

- `docs/STATUS.md:15`（M27 行 detail 单元）：追加一子句 `**2026-12-15 合同追认**：M27 合同集 ADR-0021 + RFC-0060/0061/0062/0063 经 owner 追认（「两套都接受」），转 accepted 实现合同（对应 M27 Phase H0 入口门 5 条件，门表行未动）。`（状态列 `planned` 未动）
- `docs/STATUS.md:16`（M28 行 detail 单元）：追加一子句 `**2026-12-15 合同追认**：M28 合同集 ADR-0022 + RFC-0064/0065 经 owner 追认（「两套都接受」），转 accepted 实现合同（对应 M28 Phase U0 入口门 3 条件，门表行未动）。`（状态列 `planned` 未动）
- `docs/plans/M27-harness-ai-script-orchestration.md:33` 入口门第 5 行与 `docs/plans/M28-native-ui-interaction-motion-controls.md:32` 入口门第 3 行——唯一仍在表述「accepted by owner ... **pending** (Phase H0/U0)」的句子，但它们是**门表行/门值**，按本步硬边界**逐字节未动**（门翻转由实现 STEP 记录，不由追认触发）。
- 八个合同正文中无其他「awaiting ratification」断言。**记录在案**：`RFC-0064:106` 载有 2026-12-15 早前 owner 对下拉弹层姿态的裁决原文（「the RFC's status stays `proposed`」）——STEP-0726 按原文接受整份 RFC-0064；随后的复审措辞修订（`7042af1`）把该句限定到裁决当时（at the time of that adjudication...），决策实质未变。

## 4. 未变更清单（显式）

- 无任何门值变更：M22 保持 NO-GO（停止亏损 Route-B）、M25 保持 NO-GO、M27/M28 里程碑状态保持 `planned`、两个计划入口门表行（M27 门 5 / M28 门 3）逐字节未动。
- STEP 前沿编号未推进；STEP-0726 仅为记录编号。
- WIT 文本未动：`wit/script-profile-v1/`、`wit/script-ui-v2/` 全部文件逐字节未动（`git diff --name-only -- wit/` 为空）。
- 八个合同正文未动：除 RFC-0064 第 106 行裁决句的时态限定外，仅各第 3 行状态元数据变更（7 份合同各 1 个 hunk `@@ -3 +3 @@`；RFC-0064 另有第 2 个 hunk `@@ -106 +106 @@`）；WIT 块、拒绝矩阵、限额表、决策文本逐字节未动。
- 无 ledger 计数变更；除本 STEP-0726 提交外无其他提交、无 push。

## 5. 验证

- `.\tools\verify.ps1 -Scope docs` → 3 PASS（见 STEP-0726 提交记录；退出码在完成报告给出）。
- `git status --short` 在提交后干净（source only，无 build 输出）。
