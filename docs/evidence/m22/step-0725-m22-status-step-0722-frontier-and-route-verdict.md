# STEP-0725 — M22：状态记录推进前沿至 STEP-0722 + M20 路线成本裁决（记录步，非翻门）

日期：2026-12-15。任务：M22（分支 `feat/m22-record-the-step-0722-frontier-and-th`，worktree `wt-22`）。承接 M17 状态刷新（STEP-0723，合并 `5857923`）、M19 STEP-0722 C1 裁决（合并 `8c1a6b2`）与 M20 路线成本调查（零 diff）。本轮为**状态/证据记录步**，不是门翻转：把 STATUS / plan / handoff / ledger 的前沿描述推进到 STEP-0722，并入 M20 路线成本裁决，登记 M21 下一有界尝试，并折叠 M17 r3 审阅的两条非阻塞备注。**任何门值、STEP 前沿编号、账本计数与冻结语料均未改变**。

## 1. 状态行 before / after（`docs/STATUS.md` M22 行，字符精确）

**before**（M17 合并 `5857923` 快照）：

```
| **M22（编译器自举）** | **NO-GO（已止损，Route-B）** | 依 owner 裁决 O1–O6（STEP-0706）转 stop-loss + Route-B，不再阻塞 v1.0 发布；`selfhost/` 账本当前为 546 站 / 136 组（`epoch=sico-m22-match-harness-v1`），前沿为 STEP-0719（合并 `5087654`）定位的 `codegen.sico` 整文件类型化拒绝 `ERR:E-SH-IR-EXPRESSION`（`cg_b_string`，`selfhost/codegen.sico:10612-10635`，`cg_b_not(host_call)` if 条件），W5-18a 已合并（STEP-0720 复检确认 STEP-0719 定位并修正 GNU 失败机制）、W5-18b 在飞；**工具链修正（2026-12-15）**：本机 MSVC 可用（VS 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`），GNU `1.100.0-x86_64-pc-windows-gnu` 不可构建 runner 套件，STEP-0719「无 C 编译器 / BLOCKED-EXTERNAL」声明已作废；主线在永久 stop-loss 下**恢复主动推进**（(2) 紧凑 IR 传输 → (3) W5 最小自编译 → (4) R5 自举闭环 → (5) R6 出口审计），**门值未变**（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO），overall 仍 NO-GO。 |
```

**after**（2026-12-15，本记录）：

```
| **M22（编译器自举）** | **NO-GO（已止损，Route-B）** | 依 owner 裁决 O1–O6（STEP-0706）转 stop-loss + Route-B，不再阻塞 v1.0 发布；`selfhost/` 账本当前为 546 站 / 136 组（`epoch=sico-m22-match-harness-v1`），前沿为 **STEP-0722**（M19，合并 `8c1a6b2`）：W5 整文件 pin 聚类 **C1 裁决为真实模块集缺口**（REAL GAP）——guest 前端无模块集入口（`ERR:E-SH-IR-MODULE`）、限定兄弟调用 `callee.fn(...)` 不可解析（`ERR:E-SH-IR-CALL-TARGET`）、四个 C1 pin（`compiler.sico:859`/`checker.sico:29`/`compiler_parser.sico:6`/`parser_driver.sico:34`）全拒限定调用；前一步 STEP-0719（合并 `5087654`：`codegen.sico` 整文件 `ERR:E-SH-IR-EXPRESSION` 定位至 `cg_b_string`/`cg_b_not(host_call)` if 条件）、STEP-0720（MSVC 复检 W5-18a）仍为前步；W5-18b（M14）在飞、**M21（C1 限定兄弟模块调用）已计划**；**工具链修正（2026-12-15）**：本机 MSVC 可用（VS 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`），GNU `1.100.0-x86_64-pc-windows-gnu` 不可构建 runner 套件，STEP-0719「无 C 编译器 / BLOCKED-EXTERNAL」声明已作废；主线在永久 stop-loss 下**恢复主动推进**（(2) 紧凑 IR 传输 → (3) W5 最小自编译 → (4) R5 自举闭环 → (5) R6 出口审计），**门值未变**（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO），overall 仍 NO-GO。 |
```

**差异**：仅前沿描述块更新（STEP-0719 定位 → STEP-0722 C1 REAL GAP 裁决 + 前步 STEP-0719/0720 命名 + M21 计划）；门值列表、overall NO-GO、stop-loss / Route-B 表述、账本计数行与工具链修正句逐字未动。

## 2. M20 路线成本裁决（零 diff 调查，勿重推导）

- **A（前端拓宽）/ B（源改写）/ D（紧凑 IR 传输）均不能在当前 stop-loss 内闭合 M22**：A 需逐门拓宽并撞 `control_while_function_ir` 248/256 零 headroom 墙；B 牺牲整文件 pin 的证据含义（ADR/RFC 口径禁止静默改写证据语义）；D 只拆 8 MiB 通道墙而不解任何语义门。
- **C（经 ADR 重定义/收缩 5 文件闭包）是唯一有界闭合器，但属 owner 决策且改变里程碑合同**。
- **C1（限定兄弟模块调用）为主导残余拒绝形状，实测 107 个调用站点**。
- **整文件 pin 现状：3 byte-exact / 6 拒绝**（闭包 5 文件内：`compiler_lexer` 与 `parser` byte-exact；`compiler` + `compiler_parser` + `codegen` 仍拒绝）。

## 3. STEP-0722 前沿事实（M19，并入本记录）

guest 前端无模块集入口（两模块输入 → `ERR:E-SH-IR-MODULE`）；被调函数已声明且 `use` 导入行在场时限定调用 `callee.fn(...)` → `ERR:E-SH-IR-CALL-TARGET`（非限定声明调用 exit 0，`use` 行单独存在不造成拒绝）；把被调模块并入编译集不能翻转四个 C1 pin（`compiler.sico:859`/`checker.sico:29`/`compiler_parser.sico:6`/`parser_driver.sico:34`）。证据：[`step-0722-m22-w5-c1-module-set-gap-verdict.md`](./step-0722-m22-w5-c1-module-set-gap-verdict.md)。

## 4. M21 下一有界尝试

分支 `feat/m22-qualify-sibling-module-call-targets`（worktree `wt-21`，planned）：声明索引模块限定化（裸名 + `模块.名字` 双键）、调用目标解析把 `callee.fn(...)` 解析到限定键、未解析者稳定类型化拒绝；`ERR:E-SH-IR-MODULE` 仍挡两模块输入时再驱动 guest 模块集。**stop-loss**：`control_while_function_ir` 零新增 local（保持 248/256，不上调 256）；`parser.sico` 整文件 byte-exact（arena guard `sico_guest_arena_accommodates_full_parser_selfhost_input`）不得破坏；若需新 local 或破坏 parser.sico byte-exact → STOP、回退并报告实测阻塞器，不交付跑步机。

## 5. 未改变（诚实边界，本轮全为记录）

- **门值**：门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO；M22 overall 仍 **NO-GO**（stop-loss / Route-B 判定不变）。
- **STEP 前沿编号**：不推进（前沿为 STEP-0722，合并 `8c1a6b2`；本文件为记录号 STEP-0725，不推进前沿）。
- **账本计数**：`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（§6 复测）。
- **冻结语料**：`selfhost/corpus-v0.json`、`selfhost/corpus-w1/` 未触碰；DIVERGENCE_WAIVER = 0 未变。
- **产品源**：`selfhost/`、`runner/`、`crates/` 零改动。
- **M17 r3 非阻塞备注折叠**：(a) 前沿探针 `pwsh` 行恢复 powershell 5.1 回退说明括号（本机无 pwsh）；(b) `docs/ledger/m22-plan-log.md` 链接现已解析（M17 已合并落地，此前为悬空）。

## 6. 验证（2026-12-15，本 worktree）

- `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs` → 3/3 PASS（exit 0）。
- `tools/verify.ps1 -Scope match` → `LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（exit 0）。
- `wc -c docs/handoff-m22.md` → 3037 B（< 3072）。
- `git diff --check` = OK。

## 7. 收口数据

- 变更文件：`docs/STATUS.md`、`docs/plans/M22-compiler-self-host.md`、`docs/ledger/m22-plan-log.md`、`docs/handoff-m22.md`、`docs/evidence/m22/step-0725-*.md`（本轮新增）。
- 分支：`feat/m22-record-the-step-0722-frontier-and-th`（worktree `wt-22`），未 push。
