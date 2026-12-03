# STEP-0697: M25 §3 出口门逐门对账与 owner 裁决方案（审计前置片；不代裁、不发布裁决）

> - status: **gate reconciliation + owner decision proposal complete**（2026-12-03；**2 门判 GO、1 门 PARTIAL、4 门具名阻塞**；**未发布 v1.0 release 或 §13 completion 任何裁决**）
> - phase: M25 release v1.0（计划 §2 入口门 / §3 出口门）
> - completed: 2026-12-03
> - contracts: [M25 计划 §2/§3](../plans/M25-release-v1-completion.md)、[M22 计划](../plans/M22-compiler-self-host.md)、[M24 计划 §3 门 5](../plans/M24-vision-closure-gui-application-pilot.md)、[M22–M26 route replan §4/§6](../plans/M22-M26-route-replan-v1.md)、ADR-0015
> - deliverables: 本文 + [`dual-implementation-register-v1`](../reports/dual-implementation-register-v1.md)（门 5 承载制品）
> - evidence: 门文本逐条拆解 + 仓库内文件级核验 + 两处实跑（runner workspace 全量、`bootstrap_bundle` 单测）；等级 `internal-fixture`
> - **纪律**：未改 M22/M24 里程碑状态、未改 `SEMANTICS.md` 标记、未改 `corpus-v0.json` 与任何冻结摘要、未改 M24 门 5 分项、未 bump 版本号、未 commit/push

## 1. 本片做什么、不做什么

owner 指令「M25 先翻门，owner 裁决先出个方案」。本片把它拆成两件互不越界的事：

1. **翻证据面门**：把 M25 §3 的七条门逐条拆成条款、落到文件/测试，凡是**证据已在仓库内、不需要任何裁决**的门，就地判 GO（门 4、门 5）。
2. **出裁决策**：凡是**必须 owner 一句话**才能动的，写成 6 项（M25-O1…O6），每项给推荐选项、依据、授权后动作与不可回退点。

**不做的**：不发布 `v1.0 release GO/NO-GO`，也不发布 `project §13 completion GO/NO-GO`。理由不是保守，而是 §3 门 7 要求两个裁决**各自**发布，且 §2 入口门的 M22 行当前不成立（见 §3.0）。任何"审计做完了"都不等于任何 GO。

## 2. 判定方法

对每条门：读门文本 → 拆成可判定的条款 → 每条落到**具体文件或测试名** → 三类判读之一：

- **GO**：条款要求的证据已存在于仓库且可复现，不依赖任何未决裁决。
- **BLOCKED-OWNER**：缺的是**决定**（口径、例外、供给），不是代码。
- **BLOCKED-EXTERNAL**：缺的是仓库外输入（凭据、runner、设备、干净主机）。

## 3. 七门逐门对账

### 3.0 §2 入口门（先于出口门）

| 条款 | 状态 | 依据 |
|---|---|---|
| M23 exit audit explicit | **GO** | STEP-0500；四项目闭合 |
| M24 native UI library mechanism gate explicit | **GO（explicit 为 NO-GO）** | §3 门 5 已给出分项状态；"explicit" 满足，"GO" 不满足 |
| **M22 dual-implementation row explicit：S7 GO 或 R3 stop-loss NO-GO + Route-B 重基线** | **未成立** | M22 overall NO-GO，但**既非 S7 GO、也非 stop-loss 声明**；且 R3 预注册条件实测未满足（[register §2.1](../reports/dual-implementation-register-v1.md)） |
| M19 CI/release engineering green | GO | `verify.ps1` + CI 工作流在役 |
| Owner inputs provided or declared deferred | **部分** | 已有 §14 五项裁决；新增四条外部门控待一次性确认（O5） |

⇒ **M25 当前连入口门都未满足**。这是本片最重要的判读，也是 M25-O1 存在的原因。

### 3.1 门 1 — §13 逐项审计发布 + 两裁决分离

| 条款 | 状态 | 依据 |
|---|---|---|
| §13 每条链接证据并给 GO / NO-GO / 具名延期 | **GO** | STEP-0668 §4：29 条 bullet 级，**GO 12 / 部分 13 / NO-GO 0 / 外部门控 4**；§15 补 M25 §1 五项映射 |
| 发布**独立**的 `v1.0 release` 与 `§13 completion` 两个裁决 | **未做** | 本片明确不做（§1） |

**判读：PARTIAL**。审计表本身已发布；两个裁决待门 2/3/6 与 O1–O6 收口后一次发布。

### 3.2 门 2 — 语言 v1 冻结

| 条款 | 状态 | 依据 |
|---|---|---|
| M23 batch 3 GO | **GO** | STEP-0500 |
| 版本化 spec/corpus/diagnostics 快照 | **待口径** | matrix 34 executable / 31 refused（append-only `superseded_by`）；诊断 `catalog_version=0` / 51 码；**`SEMANTICS.md` = 52【确认】/ 21【草案】** |
| formatter 幂等 | **GO** | `selfhost_formatter.rs:69` 对 118 条 `rust_format=accepted` 全覆盖断言"与 Rust 逐字节相同 + 幂等" |
| 冻结语料 byte-exact 重跑 | **GO** | `bootstrap_bundle.rs` 对 235 条逐条校验 `bytes` / `source_sha256` / `formatted_sha256` / `format_idempotent` |
| 矩阵行一致 | **GO** | 34/31 行数不变（STEP-0668 §14.3 #3） |
| batch 1–4 迁移说明 | **GO** | [`LANGUAGE-V1-MIGRATION.md`](../user-guide/LANGUAGE-V1-MIGRATION.md) |

**判读：NO-GO（唯一缺口 = 21 条【草案】是否算入"冻结 spec"）** ⇒ M25-O2。技术面 5/6 条款已达成，缺口是**口径**而非实现。

### 3.3 门 3 — M24 机制 + bundle 可复现 + 干净主机 + 演练

| 条款 | 状态 | 依据 |
|---|---|---|
| M24 原生 UI 库机制 GO | **NO-GO（G4 部分）** | G1/G2/G3/G5/G6 达成；G4 `click` ✓、`select` 为合同缺口（STEP-0599 + A3 草案） ⇒ O3 |
| 两次独立 clean 构建 byte-identical | **未做** | 本片未跑；可在本轨自推（每次 ~10 min，`debug=0` 后） |
| bundle 在干净 Windows 主机安装并运行 | **未做** | §14.5 用 temp 目录 + 当前用户，非干净主机 ⇒ O4 |
| 升级/卸载演练 signed and recorded | **GO（口径需确认）** | §14.5 D1–D3：退出码 0、marker、PATH 逐字节回滚、残留 0；"signed" 指**演练记录签署**，非 Authenticode（后者已 §14.3 #5 延期） |

**判读：NO-GO**，四个子项中一个 GO、一个可实现、两个待裁决/供给。

### 3.4 门 4 — 平台矩阵诚实

| 平台 | v1.0 声明 | 证据 | 等级 |
|---|---|---|---|
| Windows x64 | **唯一原生支持平台** | install/upgrade/uninstall D1–D3；5 个 UI e2e；runner 全量 | `internal-fixture`（真二进制/真窗口） |
| Linux x86_64 | runner/HTTP provider 层有原生执行；**Desktop Host 与安装器不存在** | STEP-0126（WSL2 Ubuntu-24.04 全绿） | runner-verified |
| macOS | **不声明**（owner 2026-11-29 排除出本阶段） | `desktop-platform-parity-v0` 仅 contract-verified | deferred-by-owner |
| Android | **不声明**（M20 两路径出口未走） | — | deferred |
| HarmonyOS | **不声明**（M6 外部门） | — | deferred |

**判读：GO**。每一行要么有原生/运行时证据，要么具名延期；无标签洗白（Linux Desktop Host 明写不存在，未用 runner 绿灯上溢）。

### 3.5 门 5 — 双实装登记 current

本片新建 [`dual-implementation-register-v1.md`](../reports/dual-implementation-register-v1.md)：Rust oracle 行（冻结语料 215 / build 语料 235 / 矩阵 34+31 / 诊断 51 / 语义 52+21）、self-host 行（8 文件逐文件状态 + 511 站/129 组账本）、M22 门状态、AI workflow 协议行。

**判读：GO**。register 已 current 且**显式**写明 M22 overall NO-GO、2/8 byte-exact 不构成不动点、Rust oracle 不可退役。

### 3.6 门 6 — 回归绿 + 文档审计 + STATUS/ROADMAP 一致

| 条款 | 状态 |
|---|---|
| M0–M24 回归从一条命令绿 | **未绿**：runner workspace 两条红项 —— `bootstrap_bundle` 本片已修绿（§4.1）；`m22_scale_probe` 属 **M22 线固定结论被现源推翻**，移交 M22 轨（§4.2）。根 workspace `-Scope core` 本片未跑 |
| 文档审计（docs vs 可执行行为） | 部分：本片修正了 1 处**测试面**与 M25 文档面不一致（§4.1） |
| STATUS/ROADMAP 与本裁决一致 | 本片已同步 STATUS §0 的 M25 行与 `docs/steps` 索引 |

**判读：PARTIAL**。门 6 要求"一条命令跑完 M0–M24 全绿"，当前有一条非 M25 归属的红项（§4.2）与未跑的 core 面。

### 3.7 门 7 — 两个裁决发布

**BLOCKED**：依赖门 1/2/3/6 收口与 O1–O6 拍板。本片不发布。

### 3.8 汇总

| 门 | 判读 | 缺口类型 |
|---|---|---|
| 入口（§2 M22 行） | **未成立** | OWNER（O1） |
| 1 §13 审计发布 | PARTIAL | 待门 2/3/6 |
| 2 语言 v1 冻结 | NO-GO | OWNER（O2，口径） |
| 3 M24 机制 + bundle + 干净主机 | NO-GO | OWNER（O3/O4）+ 可实现 1 项 |
| 4 平台矩阵诚实 | **GO** | — |
| 5 双实装登记 | **GO** | — |
| 6 回归 + 文档 | PARTIAL | 可实现（core 未跑）+ 移交 M22（`m22_scale_probe`） |
| 7 两裁决 | BLOCKED | 依赖上述 |

## 4. 本片就地执行的两件事

### 4.1 修掉 `bootstrap_bundle` 红项（门 6 前置）

`verify.ps1 -Scope runner` 首轮 **exit 101**，唯一红项：
`bootstrap_bundle::frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle`
（`tests/bootstrap_bundle.rs:188`，"every source must be in the frozen manifest or the post-freeze batch corpus"）。

**根因**（集合差实测，非推断）：磁盘上三根目录共 **31 个 `.sico`** 不在 `corpus-v0.json` 的 235 条内，也不在测试硬编码的 2 条白名单内：

| 来源 | 数量 | 归属 |
|---|---:|---|
| `semantic-cases/` 16 组（12 组 2 文件 + 4 组 1 文件） | 28 | **M25 STEP-0679 桶 C oracle 语料**（`manifest.json` 独立键 `draft_bucket_c_groups`，刻意未并入 `entries`） |
| `tests/end-to-end/enum-payload-match.sico` | 1 | language v1 batch 4（STEP-0630） |
| `tests/end-to-end/script-picker-open.sico`、`script-ui-window.sico` | 2 | M24 UI e2e 源（STEP-0577/0581） |

⇒ 这不是"无关源静默扩散"，而是**三批有归属的源**在冻结后落地、测试白名单只登记了 batch 3 两文件。**修法**：在 `expected_discovered` 中按批次**显式**登记 31 条（新增 `POST_FREEZE_BUCKET_C_SOURCES` 常量），注释逐批写来源 STEP 与"为何不并入冻结 bundle"（并入需 56 个 B/C 镜像 + 放宽 `validate-m2-exit.ps1` 的 `case_count==58`，属 O2 口径）。

**证据**：单测 `4 passed / 0 failed`；`corpus-v0.json` **零改动**（235 条不变）。

### 4.2 移交 M22 轨的一条红项（本片不改）

`verify.ps1 -Scope runner` 的第二条红项（修完 §4.1 后暴露）：
`m22_scale_probe::the_one_megabyte_emission_scale_is_measured`（`tests/m22_scale_probe.rs:529`）。

**断言**（STEP-0516 的 W1 固定结论）：`S1-concat` 必须存在至少一个 `verdict == "arena-exhausted"` 的点，且全部点 < 1 MiB —— 即"增量 concat 是二次策略，必然撞 arena 上限"。

**本片实测**（同一测试的测量输出，`target/verify-logs/verify-runner-20261203-081704.log`）：

```
S1-concat reps=65536 bytes=1048576 wall_ms=21 growth=0.91x verdict=ok min_fuel=38935638
== S1-concat: growth(256KiB->1MiB)=Some(1.05) tier=feasible
```

即从 4 KiB 到 1 MiB **全部 ok**、增长比 **1.05×**、1 MiB 燃料 **38,935,638**、墙钟 21 ms ⇒ **当前源码下增量 concat 已呈线性，不再撞 arena 天花板**。

**判读**：这是**能力进步**（不是退化），但它推翻了 STEP-0516 的固定结论，而该结论被 M22 W1 的 verdict 表引用。**改它属 M22 轨**（其代理/owner 需重钉探针或在新证据下改判 W1），本片**不改断言、不 `#[ignore]`、不删测试**，只登记与移交。

### 4.3 门 5 制品

[`dual-implementation-register-v1`](../reports/dual-implementation-register-v1.md) — 见 §3.5。

## 5. owner 裁决方案（M25-O1…O6，6 句话可拍板）

> 每项都只需一句话。**O1 不解决，M25 §2 入口门不成立；O2/O3 不解决，v1.0 release 不可能 GO。**

| # | 决策项 | 推荐 | 一句话 | 不裁决的后果 |
|---|---|---|---|---|
| **O1** | M22 行以什么形式进入 M25 审计 | **A：owner 例外宣布 R3 stop-loss + Route-B 重基线登记（同页写明预注册条件未满足）** | 「M22 按例外转 stop-loss，Route-B 重基线」 | 入口门不成立，M25 只能停在预备审计 |
| **O2** | 语言 v1 冻结口径 | **A：冻结 52 条【确认】，21 条【草案】列 v1.1 候选** | 「v1.0 只冻结已确认 52 条」 | 门 2 永远 NO-GO |
| **O3** | M24 门 5 的 G4（`select`） | **A：按门文本 click 口径判 G4 达成，`select` 走 A3 延到 v1.1** | 「G4 按 click 口径，select 延 v1.1」 | M24 门 5 / M25 门 3 永久 NO-GO |
| **O4** | 干净 Windows 主机怎么取 | **A：启用 Windows Sandbox（本机 Win11 专业版，功能现为 Disabled）** | 「启用 Sandbox 取干净主机」 | 门 3 后半无证据，v1.0 release NO-GO |
| **O5** | §13 四条外部门控 + 平台矩阵 | **A：四条全部具名延期，矩阵按 §3.4 六行声明** | 「四条外部门全部具名延期」 | 门 1/4 无法收口 |
| **O6** | 发布版本号 | **A：仅在 v1.0 release GO 时 bump `1.0.0`** | 「版本号随裁决 bump」 | 发布物版本与裁决错位 |

### O1 — M22 行（最关键）

- **事实**：M22 overall NO-GO；`selfhost/` 8 文件中 **2 个 byte-exact**（`formatter.sico`、`compiler_lexer.sico`）、5 个 typed refusal、`parser.sico` 由 511 站账本覆盖。R3 预注册条件 = **连续 4 STEP 零 canary 增长且前沿不动**；实测 STEP-0692→0696 每片都前移了整文件前沿（`CALL-TYPE`→`CALL-TARGET`、`CALL-ARGUMENT`→`EXPRESSION`、新增守卫链形态） ⇒ **条件未满足**。
- **选项**：
  - **A（推荐）**：owner 以**例外**宣布 stop-loss，register 同页登记"预注册条件未满足，属 owner override"；Route-B 重基线 = M22 在 M23 表面上重启为独立尝试（S1/S2 差分重跑，ADR-0015 合同不变，本次 NO-GO 永久留在 register）。M25 §2 因此形式上满足。
  - **B**：不改 M22，改 M25 §2 入口门文本（新增第三类"M22 in-progress NO-GO"）——需计划修订，成本更高。
  - **C**：等 M22 真达 S7 或真触发 R3 —— 5 个文件仍是 typed refusal，时间不可预估。
- **授权后本轨做什么**：更新 register §2.1 的 R3 段、M25 计划 §2 的 M22 行注记、STATUS 一行；随后即可发布门 1 的 §13 审计与准备门 7 两裁决。
- **不可回退点**：一旦写"stop-loss declared"，M22 的历史结论即固定为"未闭合"，不得再被描述为 self-host GO。

### O2 — 语言 v1 冻结口径

- **事实**：`SEMANTICS.md` 73 标题 = 52【确认】/ 21【草案】；16 条已有 oracle 语料（STEP-0679：16 正 + 12 反 = 28 case，`check` 28/28 符合预期），5 条无语料；4 组无反例（SEM-065/052/072/084）。
- **选项**：
  - **A（推荐）**：v1.0 冻结 = 52 条确认；21 条草案在 release notes + [`LIMITATIONS.md`](../user-guide/LIMITATIONS.md) 具名列为 v1.1 冻结候选，16 组语料保留在 `draft_bucket_c_groups` 独立键。
  - **B**：把 16 组并入正式 `groups`（补 56 个 B/C 镜像 + 放宽 `validate-m2-exit.ps1:50` 的 `case_count==58` + 翻 16 条状态），冻结 = 68 条确认。
  - **C**：连剩余 5 条语料一起补，翻全 21 条再冻结。
- **推荐依据**：v1.0 的定位是"冻结既有能力"（M25 §4 non-goal：no new language surface）。B/C 都是**扩大**冻结面、需要新的语料工程，且会把发布拖到不可预估。
- **授权后**：写 release notes 的"冻结范围"段 + LIMITATIONS 一条 + 门 2 判 GO。

### O3 — M24 门 5 的 G4（`select`）

- **事实**：门 5 原文（M24 计划 §3 第 5 条）对 G4 的措辞是 **"receives a click routed to a node handle"**，未提 `select`。`select` 是 STEP-0590 引入的内部子项，STEP-0599 判定为**合同/模型缺口**（无选中态、无逐选项命中几何、无下拉 OS 消息），已起草 `RFC-0052 Amendment A3 (PROPOSED)`。当前登记为"G4 部分"。
- **选项**：
  - **A（推荐）**：owner 明示 ① 门 5 的 G4 以原文 **click 口径**为准（已达成）；② M25 §3 门 3 的"native UI library mechanism"指 G1–G6 的**机制面**，不受 M24 整体（门 3 roster / 门 6-7）NO-GO 牵连；③ `select` 作为 v1.1 合同扩展，A3 草案保留。
  - **B**：保持"G4 部分" ⇒ M24 门 5 NO-GO ⇒ v1.0 release NO-GO，直到 `select` 实现（需 A3 冻结 + 布局命中 + 事件 + 测试，多片）。
  - **C**：从 `ui@1` 删 `select`（破坏性，需 `ui@2`）。
- **推荐依据**：A 与门文本一致，不篡改既有登记（"G4 部分"作为 STEP-0599 的历史结论保留），只是把**门条款口径**与**子项状态**解耦。
- **不可回退点**：若选 A，release notes 必须写明"`ui@1` 的 `select` 事件在 v1.0 不产生"，不得让读者以为已交付。

### O4 — 干净 Windows 主机

- **事实**：本机 `Windows 11 专业版`，`Containers-DisposableClientVM`（Windows Sandbox）**存在但 Disabled**；启用需系统变更 + 重启（AGENTS.md 要求单独授权）。§14.5 的 D1–D3 是 temp 目录 + 当前用户，不是干净主机。
- **选项**：
  - **A（推荐）**：启用 Windows Sandbox，在沙箱内跑 D1–D3（沙箱每次全新，满足"clean host"字面）。
  - **B**：新建本地用户账户 + 清空 PATH（较弱，只能称"clean profile"）。
  - **C**：第二台机器 / VM（owner 供给）。
  - **D**：具名延期 ⇒ v1.0 release 判 NO-GO。
- **授权后**：`DISM /Enable-Feature /FeatureName:Containers-DisposableClientVM`（或可选功能 UI）→ 重启 → 沙箱内搭建 bundle → D1–D3 → 记录证据。**重启会中断本会话**，需 owner 安排时点。

### O5 — 四条外部门控与平台矩阵

四条 = owner 凭据（live-model）、公开身份（发布者身份）、平台 runner（macOS）、授权设备（Android）。推荐一次性**全部具名延期**，并采纳 §3.4 的六行矩阵（Windows 原生 / Linux runner 层 / macOS·Android·Harmony 不声明）。

### O6 — 版本号

`[workspace.package] version = "0.1.0"`，`tools/validate-v1-version-single-source.ps1` 已在役（STEP-0683）。推荐：**v1.0 release GO 的同一次改动**里 bump 到 `1.0.0` 并重跑守卫；现在不 bump（避免"版本先于裁决"）。

## 6. 授权后的执行顺序

```
O1 ──> 入口门成立 ──┐
O2 ──> 门 2 GO ─────┤
O3 ──> 门 3 机制项 ──┼──> 门 6（core+runner 双绿）──> 门 7 发布两裁决
O4 ──> 门 3 干净主机 ┘                              （release GO/NO-GO 与 §13 分开）
O5 ──> 门 1/4 收口
O6 ──> 仅随 release GO
```

可自推、不需裁决的剩余工作：两次 clean 构建 byte-identical 比对（门 3）、`-Scope core` 全量（门 6）。

## 7. 未做与诚实收窄

- **未发布**任何 `v1.0 release` 或 `§13 completion` 裁决；未翻 M25 里程碑状态。
- **未跑** `verify.ps1 -Scope core`（根 workspace fmt/clippy/test/模块边界）——门 6 因此只能 PARTIAL；已知唯一预存红项是 `frame_corpus` 的 evidence-host-local 摘要差异（STEP-0678，已授权）。
- **未做**两次独立 clean 构建、未启用 Sandbox、未做干净主机演练。
- **未改**：`corpus-v0.json`、`SEMANTICS.md`、矩阵 JSON、M22/M24 状态、版本号。
- **改了**：`runner/sico-runner/tests/bootstrap_bundle.rs`（仅 post-freeze 白名单 + 注释，31 条逐批登记）；新增 register 与本文。
- 证据等级 `internal-fixture`；本片任何判读都不构成 `clean-room-consumer` 或 `production` 证据。
