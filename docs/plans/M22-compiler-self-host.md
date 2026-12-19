# M22 Compiler self-host track

> Status: in progress / NO-GO. **门状态与执行进度唯一真源**：[`docs/STATUS.md`](../STATUS.md) 与 [`docs/plans/M22-compiler-self-host.md`](M22-compiler-self-host.md)（2026-11-28 判读：门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO；门 4 在 `B(S)` 实测前不沿用 GO）。**M22 overall 仍 NO-GO**。
>
> 历史审计流水账全文（原 §3.1 Historical slice baseline、§3.2 Execution queue、§3.3 S5/S6 闭合阶梯、§8 v1 batch 3 candidates，以及头部历史 addenda 与旧状态行）见 [`docs/ledger/m22-plan-log.md`](../ledger/m22-plan-log.md)。

> **2026-12-15 owner 决策（合同状态修正，非翻门）— 取消永久 stop-loss、重开 M22**：owner 取消 M22 的**永久 NO-GO / stop-loss 指定**（owner O1–O6 / STEP-0706、Route-B 指定）。M22 回到**普通里程碑**：经七门 + R6 出口审计即可达 GO。据此：**R3 四步 stop-loss 窗口规则不再适用**（停滞实施 STEP 不再计入窗口、实施 STEP 不再配给）；**路线 A / B / C / D 重新进入范围**（M20 裁决所述前提「当前 stop-loss 内无路线可闭合」不复存在），**路线 A（前端拓宽，一次一扇门）重新可用**，已计划的 **M21（C1 限定兄弟模块调用，实测 107 站）是路线 A 的第一扇门**。历史保留：STEP-0706 与 O1–O6 裁决仍为已接受历史；M20 路线成本裁决照原文保留（作为关于 stop-loss 窗口的陈述仍为真），仅补注一句——该窗口已不复存在。**门值未变**（门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO），M22 overall 仍 **NO-GO**。**M22 是否阻塞 v1.0 发布是独立决策，当前不变**（本记录不隐含任一答案）。证据见 [`docs/evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md`](../evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md)。
>
> **2026-12-15 owner 决策（状态/证据修正，非翻门）**：M22 主线在永久 stop-loss（owner O1–O6，STEP-0706）下**恢复主动推进**——这是活动性变化，不是门状态变化。完成合同重申为：**②** 接入 `sico-ir::binary` 紧凑二进制 IR 传输（解除 8 MiB 通道墙）→ **③** W5 最小自编译子集（只补 `selfhost/` 9 文件自身编译必需的前端/codegen 能力）→ **④** R5 自举闭环（`B == C` 不动点 + `.sapp` 信任链 + 门 4 `B(S)` 预算实测）→ **⑤** R6 出口审计。当前前沿：STEP-0719（合并 `5087654`）把 `codegen.sico` 整文件 pin 的 `ERR:E-SH-IR-EXPRESSION` 定位至 `cg_b_string`（`selfhost/codegen.sico:10612-10635`）的 `cg_b_not(host_call)` if 条件；W5-18a 已合并（STEP-0720 复检确认 STEP-0719 定位并修正 GNU 失败机制）、W5-18b 在飞。
>
> **工具链事实修正**：本机 `1.100.0-x86_64-pc-windows-gnu` **无法**构建 runner 测试套件（`gcc`/`cc`/`clang` 均不在 PATH，`/usr/bin/link.exe` 为 Unix link）；MSVC 工具链可用（Visual Studio 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`），M22 oracle 可在本机以 MSVC 重建。故 STEP-0719 记录中的「主机无 C 编译器 / `BLOCKED-EXTERNAL`」结论**作废**，证据见 [`docs/evidence/m22/step-0723-m22-status-refresh-toolchain-corrected.md`](../evidence/m22/step-0723-m22-status-refresh-toolchain-corrected.md)。
>
> **本轮未改变任何门值**：门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO；M22 overall 仍为 **NO-GO**。
>
> **2026-12-15 前沿推进至 STEP-0722 + M20 路线成本裁决（记录步，非翻门）**：当前前沿为 **STEP-0722**（M19，合并 `8c1a6b2`）——W5 整文件 pin 聚类 **C1 裁决为真实模块集缺口（REAL GAP）**：guest 前端无模块集入口（两模块输入即 `ERR:E-SH-IR-MODULE`），被调函数已声明且 `use` 导入行在场时限定调用 `callee.fn(...)` 仍 `ERR:E-SH-IR-CALL-TARGET`（非限定声明调用 exit 0），故把被调模块并入编译集**不能**翻转四个 C1 pin（`compiler.sico:859`/`checker.sico:29`/`compiler_parser.sico:6`/`parser_driver.sico:34`）；前一步 STEP-0719（合并 `5087654`：`codegen.sico` 整文件 `ERR:E-SH-IR-EXPRESSION` 定位至 `cg_b_string`/`cg_b_not(host_call)` if 条件）、STEP-0720（M13 MSVC 复检）仍为前步。证据见 [`docs/evidence/m22/step-0722-m22-w5-c1-module-set-gap-verdict.md`](../evidence/m22/step-0722-m22-w5-c1-module-set-gap-verdict.md)。
>
> **M20 路线成本裁决**（零 diff 调查，勿重推导）：**A（前端拓宽）/ B（源改写）/ D（紧凑 IR 传输）均不能在当前 stop-loss 内闭合 M22**——A 需逐门拓宽并撞 `control_while_function_ir` 248/256 零 headroom 墙，B 牺牲整文件 pin 的证据含义，D 只拆 8 MiB 通道墙而不解任何语义门；**C（经 ADR 重定义/收缩 5 文件闭包）是唯一有界闭合器，但属 owner 决策且改变里程碑合同**。C1（限定兄弟模块调用）为主导残余拒绝形状，实测 **107 个调用站点**；整文件 pin 现状 **3 byte-exact / 6 拒绝**（闭包 5 文件内：`compiler_lexer` 与 `parser` byte-exact，`compiler` + `compiler_parser` + `codegen` 仍拒绝）。
>
> **本轮未改变任何门值**：门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO；M22 overall 仍为 **NO-GO**；账本基线已由 STEP-0745 更新为 549 站 / 136 组（0 pending / 0 陈旧）；**前沿 STEP 编号不推进**（本文件为记录步）。

> **2026-12-18 现行 WP4 路线**：冻结新的 SOA 功能扩张，仅保留 Rust oracle 正确性修复与证据维护；v1.0 后按 ADR-0017 Option A 做 records 重基线，再推进真实自编译、`B == C` 与 R6。上述 12 月 15 日 W5 前沿记录是历史基线，不是当前待执行队列；当前接手见 `docs/handoff-m22.md`。

## 1. Objective

Rebuild the compiler frontend and language tooling in Sico itself, in two
declared levels:

- **L1 — tool self-host**: a Sico-written formatter and checker subset
  that reproduces the Rust tools' outputs byte-exactly on the frozen
  corpora.
- **L2 — compiler self-host**: a Sico-written compiler for the Script
  profile v0 subset (lex → parse → check → lower → codegen) that
  compiles the frozen corpus byte-identically to the Rust backend and
  then compiles **its own source** (bootstrap closure), verified by the
  existing deterministic-backend oracle (RFC-0011).

The Rust runner, Host providers, DAP and MCP server stay native by
architecture (authority, least-privilege, isolated FFI). Self-host is a
compiler/tooling milestone, not a de-Rust goal; the Rust implementation
remains the permanent differential oracle and is not retired.

## 2. Entry gate

| # | Condition | Status (measured 2026-09-14) |
|---|---|---|
| 1 | M19 CI/release engineering green | **satisfied** — STEP-0168; run-ci 10-step green at v0.1.0 |
| 2 | Byte-level differential oracle exists | **satisfied** — RFC-0011 deterministic backend + frozen snapshot corpora + byte-exact formatter |
| 3 | Language prereq RFC accepted and implemented: byte/text access, collection extension (M21 stdlib batch 2 — shared work, not duplicated) | **satisfied** — RFC-0045 + STEP-0174 (2026-09-14) |
| 4 | v1 batch 2 decisions that the self-host frontend consumes (bare-literal typing, error propagation) accepted | **satisfied** — RFC-0046 + STEP-0175 (2026-09-14); for-loops explicitly NOT required (while suffices), landed anyway |
| 5 | Bootstrap architecture ADR accepted (differential harness, artifact packaging through the M7 trust chain, budget re-measurement policy) | **satisfied** — ADR-0015 / STEP-0198 (2026-09-17): `A == B == C`, Rust oracle retained, canonical `.sapp`, frozen evidence/budget record |
| 6 | M18 combined portfolio still runs without core patches | **satisfied (4/5)** — STEP-0165 |

Entry work (condition 3/4) is the same M21 batch-2 track; M22 does not
fork it.
## 3. Current baseline & remaining work

> **归档链接**：完整历史审计流水账（原 §3.1 Historical slice baseline、§3.2 Execution queue、§3.3 S5/S6 闭合阶梯、§8 v1 batch 3 candidates，以及头部历史 addenda 与旧状态行）已移入 [`docs/ledger/m22-plan-log.md`](../ledger/m22-plan-log.md)。本文件只保留当前基线、剩余工作与合同条款。

**实现片不预留 STEP 号**（no STEP numbers reserved）；开工时按共享序列顺取。

**2026-11-28 owner 路径修剪裁决（生效中）**：
1. **R1 站点账本退回定位工具**：不再追清 349 `FuelExhausted` 与 25 `closure-too-large` 站点；[`RFC-0058`](../rfc/RFC-0058-m22-split-scalar-ir-component-axis-v0.md) 标记为 `deferred`。
2. **解绑跨实现 Wasm 逐字节门**：W3-b 与门 2/3 不再要求相对过期 v0 摘要（0/42）的跨实现逐字节相同，改以 `script-build-corpus-v1.json` + **语义等价 + `wasmparser` 通过** + **自举不动点 `B == C`** 为验收口径（见 [`ADR-0015`](../adr/ADR-0015-compiler-bootstrap-closure-v0.md) 2026-11-28 修正案）。
3. **W4 拒绝对账收口口径**：以 **声音洞 `zero = 0` + 清零剩余 7 条 `structural` + 语料基线正式从 178 对齐至 193** 为收口标准，不为自举补全 Rust 级 span 三元组对齐。
4. **主线收缩**：停止按外部脚本全集逐条叠加窄路由（W3-b 剩余 26 条不再作为硬目标）；主线收缩为 **① 接入 `sico-ir::binary` 紧凑二进制 IR 传输（消除 8 MiB 通道墙与序列化燃料开销）→ ② 只补编译 `selfhost/` 自身源码实际用到的最小子集（W5）→ ③ 闭合 `B == C` 不动点、`.sapp` 信任链与门 4 预算实测**。
5. **保留底线**：W4 `zero = 0`、`wasmparser` + 真实 runner 语义等价、`B == C` 不动点 + `.sapp` 信任链 + 门 4 实测；M22 overall 仍 NO-GO。

**R3 stop-loss**：A stalled implementation STEP **does count** toward the four-STEP stop-loss window；documentation/measurement-only STEPs do not（历史口径原文见 [`docs/ledger/m22-plan-log.md`](../ledger/m22-plan-log.md)）。**2026-12-15（[STEP-0728](../evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md)）起不再适用**：owner 取消永久 stop-loss 后，该四步窗口规则已撤回——停滞实施 STEP 不再计入窗口、实施 STEP 不再配给；「仅文档/测量 STEP 不计数」口径随窗口一并失效。

| 项 | 状态 | 说明 |
|---|---|---|
| 门 1 声明子集 | GO | L1 子集证据完整（STEP-0536/0541/0542） |
| 门 2 冻结语料与 artifact 等价 | PARTIAL | 按 2026-11-28 修正案：以 `v1` 语料 + `wasmparser` + 语义等价 + W4（`zero=0`）收口，依赖紧凑 IR 传输、W5 与 `B(S)` 实测 |
| 门 3 自举闭环 + `.sapp` 信任链 | NO-GO | 自举不动点 `B == C` 未达成；`.sapp` 信任链未演示（历史 `A == B == C` 原文保留于 ADR-0015） |
| 门 4 预算实测 | 不沿用 GO | 须在 `B(S)` 实测后重新判定 |
| 门 5 入口/自举合同 | GO | ADR-0015 合同证据完整（含 2026-11-28 修正案） |
| 门 6 全量回归 + 独立 CI | NO-GO | 干净唯一候选 SHA 的 M0–M21 回归与最终 Windows GNU CI 未闭合 |
| 门 7 出口审计 | NO-GO | 七门全部满足前不得改 GO |
| 已闭合 | — | **R0**（STEP-0535 整改收口 + `tools/validate-m22-s5.ps1` 版本化电池）、**P0–P2**（`text_concat` 左折叠 → 分片列表 + `sico.text.join`，D1 绿）、**B2**（`cgs_value_index` 值索引）、**B4**（变体路由前导 `let` 物化，账本 403→405 重冻结）、**W3-a**（STEP-0626：`formatter.sico` 整组件 28,459 B，guest 与 Rust 生产输出逐字节等同，过真实 `wasmparser::Validator`，燃料 60.8% 预算未上调） |
| 已修剪（2026-11-28） | — | R1 519 站点账本清零（退回纯定位工具）与 [`RFC-0058`](../rfc/RFC-0058-m22-split-scalar-ir-component-axis-v0.md)（`deferred`）；W3-b 相对 v0 的跨实现逐字节门与外部脚本全集剩余 26 条窄路由追补；W4 Rust 级 span 三元组精配 |
| 剩余主线 | — | **① W4 收口（STEP-0667 已完成）**：`structural = 0`、`zero = 0`、build 语料基线对齐 193 且 `matches_frozen=True`；**② 紧凑二进制 IR 传输**（将 `sico-ir::binary` 接入 guest 编译器，解除 8 MiB 通道墙）；**③ W5 最小自编译子集**（只补 `selfhost/` 9 文件自身编译必需的前端/codegen 能力）；**④ R5 自举闭环**（`B == C` 不动点 + `.sapp` 信任链 + 门 4 `B(S)` 预算实测）；**⑤ R6 出口收口**（最终回归 + 独立 CI + 七门复审） |
| W3-b 语料现状 | 收缩 | **STEP-0663/0666** 后：guest 可发射且两侧 validator accepted、已执行语义 case 一致（48/48 + STEP-0666 `for` 回归）；不再追补外部脚本全集剩余 26 条窄路由，转以 `v1` 语义等价与 `selfhost/` 最小自编译子集为准 |
| W4 拒绝对账 | **已收口（STEP-0667）** | **STEP-0667** 固定快照：check 语料 162 条 = **162 exact / 0 structural / 0 zero**；build 语料 193 条 = **162 exact / 31 not-guest-reachable（SCRIPT_ABI，build-stage 才出现）/ 0 structural / 0 zero** 且 `composition_matches_frozen = True`（116 + 31 + 46 = 193）。映射合同 33 → 46 条（+13，纯插入），工具冻结基线 178 → 193；两份报告均通过 `--validate-report`。`exact` 仍是 `(verdict, id)` 等价，**span 轴按裁决不追**（`not-comparable`）；收口**全来自映射合同**——`compiler.sico` 与 compiler Component SHA 与 STEP-0665 逐位相同 |
| W4 对账轴之后的测试债 | **51 → 10（STEP-0670/0671）** | owner 2026-11-29「同意」三裁决落地（[STEP-0670](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0670-m22-test-debt-closure-slice-1.md)）：尺寸 pin 批量刷新 + `cg_map_put_text_u64_helper_body_hex` 重生成（244→589 B 字节等值）+ checked-result helper 断言发射+validator（guest-ahead 声明分歧）+ split/arena header-stripped 库级差分与 CLI 面拒绝钉 + for-frame 守卫误拒 while 帧 break/continue 的前端修复 + census15 被调链补齐。**剩余 10 条**根因逐一定位：return 位 `text.join` 字面量机器缺口（挡 split/arena/t2_g3）、嵌套 intrinsic cell 实参 CALL-SHAPE ×3、stream 构造 ×2+IR 差异 ×1、MS-001 行号 641→957 census `--update` 重冻结——属机器自宿主层拓宽战役，另立 STEP；均未静默刷新。STEP-0671 又落地直行机器通用 intrinsic packer + sef let/return 8 臂（encode/bytes.length/split_lines/join，5 形状 oracle 逐字节全等）；STEP-0672 修复 scc 每实参循环的段形状检查不豁免点分 intrinsic 调用段的缺陷（CALL-SHAPE ×3 字节级清零，W4 新快照双语料复跑全绿且 csv 与 0667 逐位同）；no-let return 位流仍在 sef 级联前被拒待定位；归因见 [STEP-0669](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0669-m22-test-debt-tri-failure-attribution.md)、[STEP-0667 §5.1](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md) |

### Slice structure

Each slice has a bounded exit test; no slice may widen the declared
language surface without an accepted RFC.

- **S0 — language prereqs**: byte/text access + collection extension
  landed with content-asserting corpora (the M21 batch-2 slice; M22
  consumes it).
- **S1 — L1 formatter**: Sico-written formatter for the Script profile;
  differential vs `sico format`: byte-exact on `syntax-candidates/`,
  `semantic-cases/` and `tests/end-to-end/` fixtures, plus idempotence
  (`format(format(x)) == format(x)`).
- **S2 — L1 checker subset**: Sico-written checker producing the declared
  diagnostic subset (outline + the E1xxx identities the corpus freezes);
  differential on the same corpus. The Rust checker remains the oracle;
  Sico v0 must match refusals exactly or produce a declared, disjoint
  subset (typed, no silent divergence).
- **S3 — L2 lexer + parser**: token/AST as declared data shapes
  (struct-of-arrays is an accepted transition shape while List[record]
  stays outside the executable set); equivalence proxy = canonical
  formatter output round-trip (S1 consumes it), not raw spans.
- **S4 — L2 semantics + lowering**: emit the typed IR; **the Rust IR
  verifier is the oracle** (the verifier is NOT rewritten in Sico);
  IR compared via its canonical serialization on the corpus.
- **S5 — L2 codegen**: the RFC-0011 deterministic backend subset for the
  Script profile; component bytes compared byte-exactly against Rust
  output on the corpus.
- **S6 — bootstrap closure**: the Sico compiler compiles its own source.
  Gate: Rust-compiled artifact A and Sico-compiled artifact B are
  byte-identical (or a declared, ADR-approved equivalence class); B
  re-passes the full corpus; B is packaged as a `.sapp` through the M7
  trust chain and executed via `sico-app`; fuel/timeout/wall-time of the
  self-compile measured against the runner budgets (budget record, no
  SLA claim).
- **S7 — exit audit**: evidence pack, budget tables, dual-implementation
  register, explicit GO/NO-GO.

## 4. Exit gates

1. L1: formatter differential byte-exact + idempotent on the frozen
   corpus; checker subset differential green with a declared match/subset
   relation.
2. L2: Sico compiler compiles the frozen corpus; every artifact
   byte-equal to the Rust compiler's.
3. Bootstrap closure demonstrated (S6), including the M7-packaged,
   runner-executed self-compile.
4. Performance: self-compile wall-time, fuel and hostcall budgets
   measured and recorded; regression against the M19 compile-throughput
   budget is registered, not hidden.
5. Dual-implementation register: the Rust compiler stays the oracle;
   neither implementation is deleted or demoted silently.
6. Full M0–M21 regression green + explicit audit.
7. Every claim maps to executed runner evidence (`contract-verified`
   stays distinct from runtime support).


## 5. Evidence classes

STEP-0254 reuses the prepared compiler only inside the differential harness.
Every fixture still executes with a fresh Store and the original limits.
Measured serial suite time is 66.99s versus STEP-0253's 801.46s; this is test
harness overhead reduction, not guest self-compilation performance evidence.

STEP-0317 extends the harness economics (owner directive 2026-09-29): a
shared on-disk component cache keyed by the selfhost source texts plus a
compiler-crate fingerprint (kill switch `SICO_SELFHOST_COMPONENT_CACHE=0`),
opt-level 1 for runner dev dependencies, and a lazily-grown pool of
engine-isolated prepared programs replacing the global mutex. On this host
the filtered single-test invocation drops 23.59s → 1.82s warm (4.55s cold),
the differential suite 57.05s → 12.98s serial (9.35s pool-parallel, 51/51),
and the full runner suite 227.8s → 102.7s. Still harness overhead reduction
only: fixture limits, fresh-Store isolation and the byte-exact oracle are
unchanged, and none of it is gate-4 self-compilation performance evidence.

All M22 evidence is `internal-fixture`. Differential corpus runs are
runtime evidence when executed through a real runner; corpus presence
alone stays `contract-verified`. No external-pilot or production claims
arise from self-hosting.

Validation-host note: STEP-0254 used the pinned Windows MSVC cache. STEP-0280
subsequently provisioned the local Windows GNU path and ran the real runner
with `1.100.0-x86_64-pc-windows-gnu` plus the repository-local
`target/tooling/msys2-binutils/mingw64/bin` gcc/dlltool. Reproduce with the
commands in [the M22 handoff](../handoff-m22.md) §4 and report the actual
toolchain/runner used; toolchain setup is not a product support claim.


## 6. Non-goals

- Runner, Host providers, DAP, MCP server or desktop/web hosts in Sico.
- Rewriting the Rust IR verifier, package trust chain or registry.
- Retiring the Rust compiler/toolchain, or any "no Rust" claim.
- Performance-parity claims between the Sico-written and Rust
  implementations.
- Self-hosting profiles beyond Script profile v0 in the first closure
  (scalar profile follows only as a later, separately gated slice).
- Any language-surface change outside accepted RFCs (RFC-0033 gate).


## 7. Risks

- `List[record]` is outside the executable set: S3 starts
  struct-of-arrays; an accepted extension RFC may replace it later.
- Compile throughput regression is expected; budgets are re-measured at
  S6 and registered per gate 4.
- Language-surface churn invalidates the frontend: S3+ starts only after
  conditions 3–4 of the entry gate are closed.
- Deep recursion in a Sico-written parser consumes the bounded recursion
  budget; parser depth is budgeted per corpus (limit+1 fixtures).
- Host-toolchain reproducibility: the GNU evidence path depends on
  msys2-binutils plus a real C compiler; STEP-0280's local provisioning
  passed, but a different host must first verify both tools and pin the
  matching toolchain (see §5), or a rebuild can fail at `ring`/
  `windows-sys` before reaching the differential test.
