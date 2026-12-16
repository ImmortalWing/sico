# STEP-0739 — 证据：env@1.2.0 源绑定与 M10 process-* 事件的 tower 裁决记录

日期：2026-12-16。任务：记录 owner 委托给 tower 的两项合同裁决（2026-12-16「你来裁决」），
转录进权威文档（RFC-0062、M27 计划、batch-4 计划、本文档）。**纯文档任务，零产品代码、
零 WIT 语义改动、零 gate 值变更。**

> 裁决由 tower 作出，本 STEP 只做忠实转录，不改写、不软化、不重新解释。若发现条款有误，
> 应上报 tower 而非编辑裁决。本文件同时记录**原始裁决**与 **2026-12-16 的更正**，以保留
> 完整审计轨迹（原始前提有误，更正说明其误因与修正）。

---

## 0. 裁决委托与日期

- **委托**：owner 于 **2026-12-16** 将两项合同裁决委托给 tower（「你来裁决」）。
- **受托**：tower 裁决（记录于 M38，`feat/env-source-binding-ruling-record-the-del`）。
- **性质**：裁决记录，不实现。转录目标：RFC-0062（append-only 实现状态条款）、
  `docs/plans/M27-harness-ai-script-orchestration.md`（§7 裁决节）、
  `docs/plans/language-v1-batch4-option-variant-match.md`（依赖注记 + §2 表格行作废标记）。

---

## 1. RULING 1（更正后终版）— env@1.2.0 源绑定：不平化，原生绑定 `get`

**被拒选项**：把 `option<string>` 表示为 `Text`，`""` = `none`（RFC-0055 picker 先例）。
两条理由：

- **(a)** `wit/script-env-v0/env.wit:67-96` 明确区分 `none`（已授权键当前未设置）与值；
  空串是合法环境值，故 `""`-as-`none` 把两个不同状态混同——语义漂移，AGENTS.md §3 禁止
  （禁止隐藏回退、语义漂移降级）。`env-error` 枚举注释使同一区分规范化：`denied` 是能力缺口，
  `none` 是「该主机上未设置」。
- **(b)** RFC-0056（accepted，owner 指令 2026-11-19）已就这条路径作出裁决：`Option[T]` +
  `some`/`none` + 宿主侧枚举源声明形状 **今日已是源构造**（D4/D5，STEP-0632 实现）。平化会
  为语言已能表达的构造制造第二个相互矛盾的表示。

**采纳**：`get` 原生绑定为 `Result[Option[Text], EnvError]`，`env-error` 枚举在源内按
钉死形状声明——完全照 RFC-0056 D5 先例（`runner/sico-runner/tests/ui_source.rs`）。
未引入新值表示，故 RFC-0062 §「AST and IR」（`docs/rfc/RFC-0062-script-env-v1.md:151-154`）
与 §「Syntax candidates」（`:122-127`）仍为真；无需 RFC-0062 语义修正案。
`wit/script-env-v0/env.wit` **不是**源绑定条款的归宿——它在 `:12-20` 自述「不是实现声明」。

**后果**：无函数「被 RFC-0056 阻塞」。RFC-0062 增 **append-only 实现状态条款**（无语义变更），
逐函数记录源绑定形态与切片顺序。

**切片顺序（S1–S4，每片一个编译自源的端到端有界出口测试）**：

| 片 | 函数 | 源绑定形态 | 有界出口测试（compiled-from-source） |
|---|---|---|---|
| S1 | `now-monotonic-ms` + `elapsed-ms` | `U64`（u64，最小） | 单调、`elapsed-ms` 首调为 0；S1 同时建立后续切片复用的规范 `env_instance()` + import 接线模式 |
| S2 | `list-keys` | `List[Text]` | 排序授权集；空授权表 `[]`；绝不含未授权键 |
| S3 | `get` | `Result[Option[Text], EnvError]`（钉形状 `env-error` 枚举，RFC-0056 D5） | `denied`（未授权 / 密钥注册表）/ `none`（已授权未设置、非 UTF-8 值）/ `some(value)` 语料——最高价值函数 |
| S4 | `platform` | 枚举记录（`os` / `cpu`） | 实现者须先钉死枚举型记录字段的源声明形状；标签每次运行冻结且匹配编译目标 |

函数未实现时前端给出 **类型化拒绝**——绝不静默不导入，绝不用文本别名。

---

## 2. RULING 2（不变）— M10 process-* 执行事件：DEFER，带触发条件与义务

- **触发**：事件工作与「首次使 `process@1.2.0` 从编译 Sico 源可达」的切片同时落地
  （ruling 1 的 S1 的 process 类比），因为那是事件可被端到端证明的第一个点。
- **届时义务**：新 `ExecutionEvent.kind` 值以 append-only 声明 + 版本说明（RFC-0052 A2
  先例；届时需 owner 接受，而非现在）；payload 保持有界且每字段过 redactor；
  `argv` 内容、`cwd` 与环境值**永不发射**——只发 alias、`argv` 槽计数、process-error 码、
  退出码、信号、`wall_ms`、stdout/stderr 字节数与 `timed_out`；对手工编码夹具的断言标注为
  **fixture 级证据**，绝不冒充端到端。
- **明示**：今日零事件状态是 **fail-closed，且不是缺陷**——后续轮次不得将其报为 bug。

---

## 3. 原始前提与更正（审计轨迹）

### 3.1 原始裁决前提（已被 3.2 更正，仅留存）

原始 RULING 1 的前提是：`Option` 源面不可构造（`crates/sico-ir/src/lib.rs:78`
`Type::Option` 存在；STEP-0629 p5 实测 `E2031 unresolved call target some`，与
STEP-0494 fact-fix 一致），因此 `get` 被「RFC-0056 batch 4 源级 Option 构造」阻塞，
并据此把 RFC-0062 的 S0 表述为「需 owner 门的 RFC-0062 修正案」。

**该前提有误，已被更正，不得再据此判断。**

### 3.2 更正（2026-12-16，tower 消息「corrected ruling 1」）

**误因**：陈旧文档——`docs/plans/language-v1-batch4-option-variant-match.md` §2 表格仍称
「`Option[T]` 类型 ⚠️ IR 有、源面无构造」并引用 STEP-0629 E2031 探针；该行已被 STEP-0632
取代（本 STEP 已在该表格标记作废并指向本节）。

**事实更正证据**（Option + `some`/`none` 今日已是源构造，RFC-0056 D4/D5、STEP-0632 实现）：

- `tests/end-to-end/script-ui-window.sico:121-132`：`case some(ev)` / `case none` on
  `sico.ui.poll_event()`。
- `crates/sico-semantics/src/checker.rs:3546-3561`：`some(x) -> Option[payload]`。
- `crates/sico-codegen-wasm/src/script_emit.rs:1544-1571`（`apply_option_fields`）与
  `:2337-2360`（Option 局部布局）。
- `runner/sico-runner/tests/ui_source.rs:1-30`：compiled-from-source 端到端，记录
  RFC-0056 D5/D7 钉形状枚举先例。

**更正后的 RULING 1** 见 §1（`get` 原生绑定，不平化，无 RFC-0062 修正案；
切片顺序改为 S1 时钟、S2 `list-keys`、S3 `get`、S4 `platform`）。RULING 2 不变（§2）。

---

## 4. 诚实边界与收口数据

- **零产品代码**：本轮只改 `docs/rfc/RFC-0062-script-env-v1.md`（append-only 条款）、
  `docs/plans/M27-harness-ai-script-orchestration.md`（§7）、
  `docs/plans/language-v1-batch4-option-variant-match.md`（依赖注记 + §2 行作废标记）、
  本文档。无 `crates/**`、`runner/**`、`wit/**` 改动。
- **零 gate 值变更**：M27 入口/出口门、RFC-0062 accepted 状态（owner 指令 2026-12-15）、
  能力名 `env.read`、WIT 契约字节均未动。
- **未跑 cargo**：纯文档任务；无需构建。未从 worktree 运行 `tools/verify.ps1`
  （其 repoRoot 指向主 checkout）。
- **相关报告**：`docs/reports/m27-host-reachability-audit.md`（pending merge，tip `12a1e62`）
  的 S0–S5 路线与本裁决的 S1–S4 切片不同构但方向一致；本 STEP 不复制其未验证论断为自身发现。
