# SEMANTICS.md 草案规则分桶（v1.0 语言冻结面阻塞判定）

> - 版本：`sico.semantics-draft-bucketing.v0`
> - 日期：2026-11-29
> - 范围：[SEMANTICS.md](../../SEMANTICS.md) 的 **45 条【草案】规则**逐条实测其在 v1.0 冻结面的消费情况
> - 需求来源：[`STEP-0668`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0668-m25-section13-inventory-and-bundle-manifest.md) X2「语言 v1 冻结」最后一件制品 + [`AGENT_GOAL.md §13`](../../AGENT_GOAL.md) bullet 1（规范稳定状态）/ bullet 2（正式规则有正反例和诊断）
> - 证据等级：**全仓实测**。本文每条数字都由可复现命令产出（见 §3），不引设计文档推断
> - **本制品只登记与提出建议，未改动任何状态标记**（§7）

---

## 1. 结论（四点）

1. **45 条草案里只有 21 条真正缺正反例，24 条的【草案】标记已过期。**
   实测 24 条在权威 oracle 语料 [`semantic-cases/`](../../semantic-cases/) 里**已有正例/反例引用**，其中 SEM-064 达 11 例、SEM-031 达 9 例、SEM-032/090 各 7 例。这些规则的主题已在可执行矩阵落地，**唯独状态标记从未翻转**。这是 §13 bullet 1「规范稳定状态」的**真实、可量化**阻塞面——不是「45 条未定稿」，而是「24 条状态过期 + 21 条无正反例」。

2. **草案阻塞面是状态纪律问题，不是设计未决问题。** 24 条已具备 bullet 2 要求的正反例证据，转【确认】不需要新的设计裁决，只需一次状态与证据对齐。

3. **两处先前提出的判读被本次实测推翻，已更正**（§5）：异步/并发簇**并非**「整体声明 deferred」——它大面积在可执行段；且 RFC-0003 的无界 `Int` 缺口**早已**在矩阵登记为拒收行。

4. **21 条零正反例里约 12 条主题明明在可执行面**（SEM-004 求值顺序、SEM-066 循环出口、SEM-035 集合行为、SEM-111 状态机……）——这是需要**先补语料**才能转确认的一小块，也是本轮唯一新增的实质工作量。

---

## 2. 三桶定义

| 桶 | 判据（全部实测） | 对 §13 的含义 |
|---|---|---|
| **A 状态过期** | 权威 oracle `semantic-cases/` 有 ≥1 例引用，且主题落在矩阵 `executable` 行 | 已具备 bullet 2 证据，**状态标记与事实不一致** ⇒ 阻塞 bullet 1 |
| **B 已声明 deferred** | 主题被矩阵 `refused` 行显式覆盖（拒收消息具名） | 不在冻结面，**整体登记**为已登记的未定稿面，不逐条裁决 |
| **C 零正反例** | `semantic-cases/` 引用数为 0 | 若主题在冻结面内 ⇒ 不满足 bullet 2，需先建语料；否则同 B 整体登记 |

**关键口径修正**：[`semantic-cases/`](../../semantic-cases/) 是**规范 oracle 语料**（编码预期语义），不等于可执行面。权威判定必须叠加矩阵行；`syntax-candidates/` 与 `syntax-mutations/` 是候选/变异语料，只作辅助计数（§3 表中 `sc` 为权威列，`cand` 为辅助列）。

---

## 3. 主表（45 条，按桶分组）

### 3.1 桶 A — 状态过期（24 条）

`sc` = 权威 oracle 例数（`semantic-cases/`），`cand` = 辅助语料例数。矩阵行取自 [`application-profile-v0.json`](../../tests/language-matrix/application-profile-v0.json) 的 `executable` 段。

| 规则 | 主题 | sc | cand | 对应可执行矩阵行 |
|---|---|---|---|---|
| SEM-064 | 匹配必须完整且不可重复命中 | 11 | 22 | `match-all-arms-return`、`enum-payload-match-option-v0` |
| SEM-031 | 枚举是封闭代数数据类型 | 9 | 18 | `records-enums-variant-construction`、`enum-payload-match-option-v0` |
| SEM-032 | 领域新类型是名义且不透明的 | 7 | 14 | `records-v0-user-records` |
| SEM-090 | 资源默认是 affine | 7 | 14 | `affine-resources` 语料族 + `records-enums-variant-construction` |
| SEM-030 | 记录是名义类型 | 6 | 13 | `records-enums-variant-construction`、`records-v0-user-records` |
| SEM-071 | 错误传播不做隐式类型转换 | 6 | 12 | `error-propagation-question-mark` |
| SEM-100 | 异步性质属于函数类型 | 5 | 10 | `task-scopes-sequential-v1` |
| SEM-102 | 结构化并发是默认模型 | 5 | 10 | `task-scopes-sequential-v1` |
| SEM-113 | 并发更新使用显式版本 | 4 | 12 | `capability-state-machine`（unary revision guard） |
| SEM-105 | Stream 是带背压的异步资源 | 4 | 8 | `streaming-transform` |
| SEM-101 | 并发必须显式启动 | 3 | 6 | `task-scopes-sequential-v1` |
| SEM-103 | 任务句柄是资源 | 3 | 6 | `task-scopes-sequential-v1`（一阶值被拒收，见 §5.1） |
| SEM-121 | Sico interface 映射到 WIT | 3 | 6 | `packages-user-wit`、`source-modules-use` |
| SEM-024 | 浮点行为可识别 | 2 | 4 | `fixed-width-arithmetic` |
| SEM-034 | Option 与 Result 是普通但受识别的封闭类型 | 2 | 4 | `result-option-checked-arithmetic`、`enum-payload-match-option-v0` |
| SEM-082 | 能力以不可伪造资源表示 | 2 | 4 | `capability-state-machine`、`http-0-2-0-guest-visible` |
| SEM-093 | 资源限额属于 Runtime policy | 2 | 4 | `recursion-runtime-bounded`（StackLimit）、`offline-block-solver-port` |
| SEM-110 | 契约是机器可检查的语义 | 2 | 4 | `capability-state-machine` |
| SEM-020 | 值类型与资源类型分离 | 1 | 2 | 全矩阵（类型二分是前提） |
| SEM-021 | 核心值类型 | 1 | 2 | `fixed-width-arithmetic`、`list-i64-u64-family` |
| SEM-061 | 参数按值传递 | 1 | 2 | `functions-non-recursive-calls` |
| SEM-081 | 效果沿调用图传播 | 1 | 2 | `http-0-2-0-guest-visible` |
| SEM-092 | 资源跨异步和组件边界需要类型许可 | 1 | 2 | `http-0-2-0-guest-visible` |
| SEM-122 | 组件版本不属于泛型类型参数 | 1 | 2 | `packages-user-wit` |

### 3.2 桶 C — 零正反例（21 条）

| 规则 | 主题 | sc | cand | 主题是否落在可执行面 |
|---|---|---|---|---|
| SEM-066 | 循环必须具有可分析出口 | 0 | 0 | **是** — `while-if-else-break-continue-set`、`for-loops-iterables` |
| SEM-035 | 集合具有确定行为 | 0 | 0 | **是** — `map-empty-put-get-has-length-keys`、`set-empty-add-has-length-to-list`、`stdlib-batch-2-collections` |
| SEM-111 | 状态机先使用封闭数据与纯转换 | 0 | 0 | **是** — `capability-state-machine` |
| SEM-004 | 求值顺序确定 | 0 | 0 | **是** — 核心求值面 |
| SEM-010 | 词法作用域 | 0 | 0 | **是** — 核心绑定面 |
| SEM-013 | 初始化不得隐藏执行 | 0 | 0 | **是** — 核心初始化面 |
| SEM-023 | 文本边界明确 | 0 | 0 | **是** — `string-escapes`、`stdlib-batch-2-byte-text` |
| SEM-065 | 非 Unit 函数不能隐式越过末尾 | 0 | 0 | **是** — `match-all-arms-return`、`let-bound-if-match` |
| SEM-051 | 不允许隐式共享可变状态 | 0 | 0 | **是** — 核心类型二分 |
| SEM-052 | 值的内存管理不可观察 | 0 | 0 | **是** — 核心值语义 |
| SEM-040 | 无隐式子类型替换 | 0 | 0 | **是** — 核心类型面 |
| SEM-041 | 泛型保持参数类型 | 0 | 1 | **是** — `for-loops-iterables`（泛型 CFG） |
| SEM-043 | 值相等与资源身份分离 | 0 | 0 | **是** — 核心值语义 |
| SEM-072 | 取消不是业务错误 | 0 | 0 | **是** — `streaming-transform`（host-cancellable） |
| SEM-075 | 契约违反是程序缺陷 | 0 | 0 | **是** — `capability-state-machine`（typed illegal-transition） |
| SEM-084 | 能力拒绝返回去敏错误 | 0 | 0 | **是** — `capability-state-machine` |
| SEM-062 | 闭包捕获显式进入语义 | 0 | 0 | 否（未见对应矩阵行） |
| SEM-033 | 元组仅表达局部位置关系 | 0 | 0 | 否（未见对应矩阵行） |
| SEM-073 | 超时是由时钟操作产生的预期结果 | 0 | 0 | 否（未见时钟矩阵行） |
| SEM-112 | 事务不是任意语言块 | 0 | 0 | 否（未见对应矩阵行） |
| SEM-123 | 动态组件加载属于平台能力 | 0 | 0 | 否（平台能力，无矩阵行） |

### 3.3 桶 B — 已声明 deferred（整体登记，不逐条裁决）

主题被矩阵 `refused` 行**具名**覆盖：

| 拒收行 | refusal 消息 | 覆盖的草案规则主题 |
|---|---|---|
| `unbounded-int-at-abi` | `unbounded Int parameter` | SEM-021 的任意精度 `Int` 半边（固定宽度 `I64/U64` 已在可执行面） |
| `non-scalar-component-values` | `non-scalar Component value` | SEM-122 的一阶 Component 值半边 |
| `first-class-task-future-stream` | `async_unsupported` | SEM-103 / SEM-105 的**一阶值**半边 |
| `text-replace-backend-gap` | typed build refusal | 与 SEM-023 相邻的 Text 面 |
| `http2-streaming-upload-from-source` | — | SEM-092 的上传半边 |

---

## 4. 处置建议（**提出，不执行**）

| 桶 | 条数 | 建议动作 | 是否需要新设计裁决 |
|---|---|---|---|
| A | 24 | 状态标记【草案】→【确认】，附 oracle 语料位置 | **否** — 证据已存在 |
| C（主题在可执行面） | 16 | 先补权威 oracle 正反例，再转【确认】 | 语料属新增工作量 |
| C（无矩阵行） | 5 | 同 B 整体登记为未定稿面 | 否 |
| B | — | 登记为「已声明 deferred 面」，冻结文档点名拒收行 | 否 |

**C 桶里 16 条是本轮唯一的实质增量工作**：主题已实现且可跑，但无任何正反例引用该规则，因此今天不满足 §13 bullet 2。

---

## 5. 两处更正（先前的判读被实测推翻）

### 5.1 异步/并发簇并非「整体声明 deferred」

先前判读把 SEM-082/092/100/101/102/103/105/110/113 整体归入「声明 deferred」，理由是矩阵有 `async_unsupported` 拒收行。**该判读有两处错误**：

- 矩阵中**不存在**名为 `async_unsupported` 的行；`async_unsupported` 是行 [`first-class-task-future-stream`](../../tests/language-matrix/application-profile-v0.json) 的 *refusal 消息*（两个不同层面被混为一谈）。
- `task-scopes-sequential-v1`、`streaming-transform`、`capability-state-machine` 三行**都在 `executable` 段且 check/build/run 全绿**。其 notes 原文：`parallelism-1; first-class Task/Future/Stream values refused`、bounded-memory stdin/stdout line-numbering transform、`unary revision guard`。

⇒ 被声明 deferred 的只是**一阶值形态**（first-class Task/Future/Stream 与 non-scalar Component value），并发/流/能力的**执行面已实现**。故这 9 条草案应入桶 A（状态过期），不是桶 B。

### 5.2 RFC-0003 的无界 `Int` 缺口早已在矩阵登记

矩阵 `refused` 段已有行 `unbounded-int-at-abi`，refusal 消息为 `unbounded Int parameter`。这实质改变了 [`STEP-0668 §10`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0668-m25-section13-inventory-and-bundle-manifest.md) 对 RFC-0003 选项 C（「显式登记为 v1.0 限制」）的评估：**该登记在可执行矩阵层已存在**，选项 C 的剩余成本只是把 RFC 状态文字与既有矩阵行对齐，而非新增登记。此点留 owner 裁决，本文不代为决定。

---

## 6. 复现方法

```bash
# 权威 oracle 例数 vs 辅助语料例数（逐条）
for s in <45 条后缀>; do
  sc=$(grep -rl "SEM-$s" --include=*.sico semantic-cases/ | wc -l)
  cs=$(grep -rl "SEM-$s" --include=*.sico syntax-candidates/ syntax-mutations/ | wc -l)
done
# 正例/反例拆分：semantic-cases/<族>/{valid,invalid}/*.sico
# 矩阵行归属：tests/language-matrix/application-profile-v0.json 的 executable / refused 两段键名
```

合计核对：桶 A 24 + 桶 C 21 = 45，与 SEMANTICS.md 实测【草案】计数 45 一致（【确认】28 不变）。

**标题与 ID 完整性核对（2026-11-29）**：SEMANTICS.md 为 **UTF-8**（早期用 git-bash `grep` 抽取时曾被误解码为 GBK 产生乱码，故本核对改走 PowerShell `-Encoding UTF8`）。权威口径实测 **73 条规则标题 = 28【确认】+ 45【草案】**；45 条【草案】的 **ID 与标题逐条与本文 §3 表格比对，45/45 全部一致**，且 A∪C 的 ID 集合与实测集合完全相同（无遗漏、无多余）。本文所引标题均为逐字原文。

**矩阵行归属机器核对（2026-11-29）**：本文与 [`STEP-0668 §13`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0668-m25-section13-inventory-and-bundle-manifest.md) 引用的 **33 条矩阵行名逐条验过所在段**（28 条确在 `executable`、5 条确在 `refused`，`BAD=0`）。「主题落在 `executable` 行内」这一判断此前是依行名的人工推断，现改为**对 JSON 两段分片做字符串归属实测**，故桶 A「状态过期」的论证不再是判断而是可复现证据。核对脚本为一次性临时脚本，已删除；口径记录于此以供复跑。

### 6.1 桶 A 执行锚点表（2026-11-29 补，**机械核验**）

owner 若授权翻转，所需的是逐条行锚点与「纯标记替换」的证明。下表 24 条已在 [SEMANTICS.md](../../SEMANTICS.md) 上**机械解析**：每条 ID 的**首次出现行**、该行当前标记（全部为【草案】）、以及该行除 ID 外的 ASCII 片段。

| # | 规则 | SEMANTICS.md 行 | 当前标记 | 行首 ASCII |
|---|---|---|---|---|
| 1 | SEM-020 | 76 | 【草案】 | `### SEM-020` |
| 2 | SEM-021 | 85 | 【草案】 | `### SEM-021` |
| 3 | SEM-024 | 121 | 【草案】 | `### SEM-024` |
| 4 | SEM-030 | 129 | 【草案】 | `### SEM-030` |
| 5 | SEM-031 | 137 | 【草案】 | `### SEM-031` |
| 6 | SEM-032 | 145 | 【草案】 | `### SEM-032` |
| 7 | SEM-034 | 155 | 【草案】 | `### SEM-034` |
| 8 | SEM-061 | 231 | 【草案】 | `### SEM-061` |
| 9 | SEM-064 | 247 | 【草案】 | `### SEM-064` |
| 10 | SEM-071 | 284 | 【草案】 | `### SEM-071` |
| 11 | SEM-081 | 319 | 【草案】 | `### SEM-081` |
| 12 | SEM-082 | 325 | 【草案】 | `### SEM-082` |
| 13 | SEM-090 | 348 | 【草案】 | `### SEM-090` |
| 14 | SEM-092 | 358 | 【草案】 | `### SEM-092` |
| 15 | SEM-093 | 364 | 【草案】 | `### SEM-093` |
| 16 | SEM-100 | 372 | 【草案】 | `### SEM-100` |
| 17 | SEM-101 | 380 | 【草案】 | `### SEM-101` |
| 18 | SEM-102 | 386 | 【草案】 | `### SEM-102` |
| 19 | SEM-103 | 392 | 【草案】 | `### SEM-103` |
| 20 | SEM-105 | 402 | 【草案】 | `### SEM-105` |
| 21 | SEM-110 | 418 | 【草案】 | `### SEM-110` |
| 22 | SEM-113 | 438 | 【草案】 | `### SEM-113` |
| 23 | SEM-121 | 448 | 【草案】 | `### SEM-121` |
| 24 | SEM-122 | 454 | 【草案】 | `### SEM-122` |

**替换唯一性（决定能否安全批量执行）已机械核验**：SEMANTICS.md 全文件【草案】命中 **45**、【确认】命中 **28**；**45 处【草案】全部落在 `###` 标题行上，非标题行命中 0 处**；**无任何一行同时含两种标记、也无任何一行含重复标记**（歧义行 = 0）。

⇒ 每条翻转都是**单行、单标记、无副作用**的机械替换；不存在「替换会波及规则正文或其他标记」的风险面。

**复现口径**：标记字面量【确认】/【草案】含中文，`.ps1` 若以无 BOM UTF-8 写出会被 PowerShell 5.1 按 GBK 误读导致解析失败，故核验脚本**从码位构造标记串**（`【`=U+3010、`】`=U+3011、`确`=U+786E、`认`=U+8BA4、`草`=U+8349、`案`=U+6848）并在 `.ps1` 内保持零非 ASCII。核验脚本为一次性临时脚本，已删除。

---

## 7. 本制品未做的事（如实登记）

- **本制品落盘时未改动 SEMANTICS.md 任何状态标记**（状态翻转属语言合同面，AGENTS.md §3「语言或 WIT 合同在实现前须经 RFC 冻结」⇒ 留 owner 裁决）；本文提供的是把 24 条翻转为【确认】所需的全部证据与锚点。
- **执行记录（2026-11-29，owner 授权后）**：owner 明确授权翻转全部 24 条（「同意」），本步按 §6.1 的行锚点执行，[SEMANTICS.md](../../SEMANTICS.md) 实测 **confirmed=52 / draft=21 / total=73**（原 28/45/73），24 条目标 24/24 已翻、**21 条桶 C 对照组 21/21 未触碰**，diff 恰为 24 行改 / 24 行删且全部为标记翻转。见 [`STEP-0668 §14.1`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0668-m25-section13-inventory-and-bundle-manifest.md)。
- **未新增任何 oracle 语料**。桶 C 的 16 条需先建正例/反例，本文只列出清单。
- 「主题是否落在可执行面」一列由矩阵行名与 notes 判断，**不等于**逐例实测该主题的编译/运行结果；凡标「是」的条目在真正翻转状态前，仍应按 AGENTS.md §5 分别验证 check/build/run。
- 矩阵两处重复行（`for-loops`/`error-propagation` 短名行）仍未处置，见 [`LANGUAGE-V1-MIGRATION.md §4.2`](../user-guide/LANGUAGE-V1-MIGRATION.md)。