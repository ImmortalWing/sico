# M22 plan 历史流水账（当前主干延续）

> **归档说明**：本文件是 `docs/plans/M22-compiler-self-host.md` 审计流水账在当前主干（dev）的延续记录。2026-11-28 冷/热分层瘦身及更早的完整历史（原 §3.1 Historical slice baseline、§3.2 Execution queue、§3.3 S5/S6 闭合阶梯、§8 v1 batch 3 candidates，以及计划头部历史 addenda 与旧状态行，另含 STEP-0389 至 STEP-0672 交接流水账）已随提交 `518f9bc`（"archive historical baggage to dev0.0.2"）逐字归档至分支 `dev0.0.2` 的 `docs/ledger/`。本文件自当前主干起**只追加、不删除、不改写**。

---

## 2026-12-15 — owner 状态/证据修正：主线恢复推进、工具链事实更正（非翻门）

**决策**（owner 指令 2026-12-15）：M22 主线在永久 stop-loss（owner O1–O6，STEP-0706）下**恢复主动推进**——活动性变化，**非门状态变化**。完成合同重申为：

1. **(2) 接入 `sico-ir::binary` 紧凑二进制 IR 传输**（消除 8 MiB 通道墙与序列化燃料开销）；
2. **(3) W5 最小自编译子集**（只补 `selfhost/` 9 文件自身编译必需的前端/codegen 能力）；
3. **(4) R5 自举闭环**（`B == C` 不动点 + `.sapp` 信任链 + 门 4 `B(S)` 预算实测）；
4. **(5) R6 出口审计**（最终回归 + 独立 CI + 七门复审）。

**工具链事实更正**：本机 `1.100.0-x86_64-pc-windows-gnu` 无法构建 runner 测试套件（`gcc`/`cc`/`clang` 均不在 PATH，`/usr/bin/link.exe` 为 Unix link）；MSVC 工具链可用（Visual Studio 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`），M22 oracle 可在本机以 MSVC 重建。STEP-0719 记录中的「主机无 C 编译器 / `BLOCKED-EXTERNAL`」结论**作废**（记录于 [`docs/evidence/m22/step-0723-m22-status-refresh-toolchain-corrected.md`](../evidence/m22/step-0723-m22-status-refresh-toolchain-corrected.md)）。

**本轮未改变**：门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO；M22 overall 仍 **NO-GO**。账本基线未变：`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`。冻结语料（`selfhost/corpus-v0.json` + `selfhost/corpus-w1/`）未触碰。

**当前前沿**：STEP-0719（合并 `5087654`，2026-12-15）—— `codegen.sico` 整文件 pin 的 `ERR:E-SH-IR-EXPRESSION` 定位至 `cg_b_string`（`selfhost/codegen.sico:10612-10635`）的 `cg_b_not(host_call)` if 条件；W5-18a 已合并（STEP-0720 复检确认 STEP-0719 定位并修正 GNU 失败机制）、W5-18b 在飞。

---

## 2026-12-15 — STEP-0722 前沿 + M20 路线成本裁决 + M21 下一有界尝试（记录步，非翻门）

**当前前沿推进**：STEP-0719（合并 `5087654`）与 STEP-0720（M13，W5-18a MSVC 复检）之后，**M19（STEP-0722，合并 `8c1a6b2`）** 将 W5 整文件 pin 聚类 **C1** 裁决为**真实模块集缺口（REAL GAP）**——guest 前端无模块集入口（两模块输入即 `ERR:E-SH-IR-MODULE`），被调函数已声明且 `use` 导入行在场时限定调用 `callee.fn(...)` 仍 `ERR:E-SH-IR-CALL-TARGET`（非限定声明调用 exit 0），`use` 导入行单独存在不造成拒绝；故把被调模块并入编译集**不能**翻转四个 C1 pin（`compiler.sico:859`/`checker.sico:29`/`compiler_parser.sico:6`/`parser_driver.sico:34`）。证据见 [`docs/evidence/m22/step-0722-m22-w5-c1-module-set-gap-verdict.md`](../evidence/m22/step-0722-m22-w5-c1-module-set-gap-verdict.md)。

**M20 路线成本裁决**（零 diff 调查，勿重推导）：**A（前端拓宽）/ B（源改写）/ D（紧凑 IR 传输）均不能在当前 stop-loss 内闭合 M22**——A 需逐门拓宽并撞 `control_while_function_ir` 248/256 零 headroom 墙，B 牺牲整文件 pin 的证据含义（ADR/RFC 口径：禁止静默改写证据语义），D 只拆 8 MiB 通道墙而不解任何语义门；**C（经 ADR 重定义/收缩 5 文件闭包）是唯一有界闭合器，但属 owner 决策且改变里程碑合同**。C1（限定兄弟模块调用）为主导残余拒绝形状，实测 **107 个调用站点**；整文件 pin 现状 **3 byte-exact / 6 拒绝**（闭包 5 文件内：`compiler_lexer` 与 `parser` byte-exact，`compiler` + `compiler_parser` + `codegen` 仍拒绝）。

**M21 下一有界尝试**：分支 `feat/m22-qualify-sibling-module-call-targets`（worktree `wt-21`，planned）——把声明索引**模块限定化**（裸名与 `模块.名字` 双键），并让调用目标解析把 `callee.fn(...)` 解析到限定键，未解析者**稳定类型化拒绝**（非静默回退）；若 `ERR:E-SH-IR-MODULE` 仍挡两模块输入，再驱动 guest 模块集（`compiler.sico`/`compiler_parser.sico`）。**stop-loss**：`control_while_function_ir` **零新增 local**（保持 248/256，不得上调 256 上限）；`parser.sico` 整文件 byte-exact（arena guard `sico_guest_arena_accommodates_full_parser_selfhost_input`）不得破坏；若需新 local 或破坏 parser.sico byte-exact，则 **STOP、回退并报告实测阻塞器**，不交付跑步机。STEP 号顺取（M21 证据 = step-0724-*）；**前沿 STEP 编号不推进**，除非 owner 另有裁决。

---

## 2026-12-15 — owner 取消永久 stop-loss，M22 重开为普通里程碑（合同状态修正，非翻门）

**决策**（owner 指令 2026-12-15，原文「取消永久no-go」）：取消 M22 的**永久 NO-GO / stop-loss 指定**（owner O1–O6 / STEP-0706、Route-B 指定）。这是**合同状态**修正，非门翻转：STEP-0706 与 O1–O6 裁决仍作为已接受历史保留；M20 路线成本裁决照原文保留（作为关于 stop-loss 窗口的陈述仍为真），仅补注一句——该窗口已不复存在。

**后果**：

1. **R3 四步 stop-loss 窗口规则不再适用**：停滞的实施 STEP 不再计入四步窗口，实施 STEP 不再配给（「仅文档/测量 STEP 不计数」口径随窗口一并失效）。
2. **路线 A / B / C / D 重新进入范围**：M20 裁决「当前 stop-loss 内无路线可闭合 M22」的前提（stop-loss 窗口存在）消失；**路线 A（前端拓宽，一次一扇门）重新可用**，已计划的 **M21（C1 限定兄弟模块调用，实测 107 站）是路线 A 的第一扇门**。
3. **M22 回到普通里程碑**：经七门 + R6 出口审计即可达 GO。

**本轮未改变**：门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO；M22 overall 仍 **NO-GO**。STEP 前沿编号不推进（前沿仍为 STEP-0722，合并 `8c1a6b2`；STEP-0728 为记录号）。5 文件闭包定义按冻结原文不变。账本基线未变：`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`。冻结语料（`selfhost/corpus-v0.json` + `selfhost/corpus-w1/`）未触碰；产品源（`selfhost/`、`runner/`、`crates/`）零改动；未 push。

**M22 是否阻塞 v1.0 发布是独立决策**：维持现状不变，本记录不隐含任一答案。

**证据**：[`docs/evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md`](../evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md)。

---

## 2026-12-16 — STEP-0735 W5 前沿复探（C1 合并后，测量步，非翻门）

**复探结论**：以 MSVC 重建 `sico-cli` + `sico-runner` 后，在 `f6475f8` 上重跑 `tools/probe-m22-frontend-frontier.ps1`（71 例）→ 首次运行 **`FRONTIER_MOVED count=6`（exit 1）**；6 例全部为**前端拓宽**（`named-record-return-type-statements`、`record-construct-unsupported-value`、`text-length-as-an-operator-operand`、`text-length-as-an-operator-operand-in-a-match-head`、`text-length-as-a-match-head-operand-in-a-one-parameter-function`、`match-bytes-slice`），由 STEP-0537~0723 的 W5 前端片推进（**非** STEP-0724/0719，两者对这批形状惰性），记录表已对账并二次运行确认；九源整文件 pin 为 **3 byte-exact（`compiler_lexer` / `formatter` / `parser`）/ 6 拒绝**，前沿阻塞器仍为 `codegen.sico` 的 `ERR:E-SH-IR-CALL-ARGUMENT`（`cg_stream_alias_section_hex:279`）；门值未变、账本与冻结语料未触碰。证据见 [`docs/evidence/m22/step-0735-w5-frontier-after-c1.md`](../evidence/m22/step-0735-w5-frontier-after-c1.md)。

---

## 2026-12-16 — 归档分支更名记录（记录步，非翻门）

**事实**：归档分支 `dev0.0.2` 已更名为 `archive-v0.0.2-history`（gitcode / atomgit / github 三远端，`git ls-remote` 实测均 @ `5f6cabb`）；`codex/archive-v0.0.1-development-history` 已更名为 `archive-v0.0.1-history`（三远端均 @ `dd5df41`），旧名已删除。

**对本文的影响**：第 3 行归档说明中的分支名 `dev0.0.2` 与提交 `518f9bc` 的标题引用 `"archive historical baggage to dev0.0.2"` 均为 2026-11-28 归档时的原文，按本文件「只追加、不删除、不改写」保持逐字不变；读取该行时以本记录为准——归档内容现位于 `archive-v0.0.2-history` 的 `docs/ledger/`。
