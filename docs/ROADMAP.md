# Sico audited roadmap

> - updated: 2026-12-14 (M28 registered per owner directive: Native UI interaction, motion engine and extended controls — non-spinning event wait, interactive window visibility, toggleable 120ms–180ms presentation-layer motion, hover/pressed/focus/disabled/roles, dropdown popup `select`, and desktop widget primitives; decoupled from M25 v1.0 release gate and strictly independent of `Sico_Prism`; no STEP numbers reserved)
> - updated: 2026-12-14 (M27 registered per owner directive: Harness-AI script and orchestration profile — `fs-dir@1` / `process@1` / `env@1` + harness stdlib + `tools/` dogfooding, making Sico the first-choice language for AI-operated harnesses without blocking M25 v1.0 release; no STEP numbers reserved)
> - updated: 2026-11-28 (STEP-0667：W4 拒绝对账按 owner 裁决收口——parity map 33→46 条（+13 纯插入）清零全部 structural，工具冻结基线 178→193；当前源快照双语料复测 check 162 = 162 exact / 0 structural / 0 zero、build 193 = 162 exact / 31 not-guest-reachable 且 `composition_matches_frozen=True`；收口全来自映射合同，`compiler.sico` SHA 与 STEP-0665 逐位相同。未翻门，M22 still NO-GO。)
> - updated: 2026-11-28 (STEP-0666：guest 前端顶层单次 `List[I64]`/`List[Text]` for-loop 降低；`w3b_for_` 7/7 回归，两个真实 fixture canonical IR 全等、words Component 全等且 validator 接受；越界形状 typed 拒绝。未翻门，M22 still NO-GO。)
> - updated: 2026-11-28 (STEP-0665：W3-b 组件面当前源快照复测 42 条 = 17 component-equal-frozen-drift + 25 guest-domain typed 拒（冻结报告 13/29 未改写）；W4 新固定快照 160 exact / 2 structural / 0 zero，0664 剩余 7 条 structural 归因为双侧拒绝对并注册 7 条映射。未翻门，M22 still NO-GO。)
> - updated: 2026-11-28 (STEP-0664：逐条核验 56 条旧式/syntax-C enum 均为 Rust `LEXICAL` 与 guest `ENUM-END` 双侧拒收，注册粗粒度映射；W4 重分类为 162 条 = 155 exact / 7 structural / 0 zero。未改解析器或支持声称，未翻门，M22 still NO-GO。)
> - updated: 2026-11-28 (STEP-0663：记录投影 SSA/local 物化与 `if` 窄 infix `==` 差分通过；W3-b guest 16/42 可发射、48/48 已执行语义一致、26 条 guest 不可用；W4 同一固定快照重映射为 162 条 = 99 exact / 63 structural / 0 zero，声音洞清零。严格 v0 仍 0/42，未翻门，M22 still NO-GO。)
> - updated: 2026-11-28 (路线图结构修订：M22 历史流水账逐字迁入 `docs/ledger/roadmap-m22-log.md`；M22 解耦出 M25 v1.0 发布阻塞链并松绑开发期与 Rust 逐字节一致约束；修正 M24 原生 UI 依赖归属为 M14/M15；将 Core contract optimization 与 language v1 batch 4 纳入主依赖图；清理 M14–M20 过时 `planned` 标签与 M0–M4 旧依赖链。)
> - updated: 2026-11-28 (STEP-0662：M22 guest 解析器三处收敛，W3-b 重测为 Rust validator 42/42、guest 15/42 可发射、已执行语义 case 45/45 一致；27 条 guest typed 拒与 42 条 frozen drift 保留。W4 固定快照全量对账 check-refused 162 条 = 95 exact / 63 structural / 4 zero-lowered，独立校验通过。严格 v0 仍 0/42，未翻门，M22 still NO-GO。)
> - updated: 2026-11-28 (STEP-0661：M22 W3-b 独立组件字节、两侧 validator、v0 frozen drift 与真实 typed outcome 报告落地；Rust validator 42/42，guest 13/42 可发射，已执行语义 case 39/39 一致，29 条 guest typed 拒与 42 条 frozen drift 显式保留。严格 v0 仍 0/42，未翻门，M22 still NO-GO。)
> - updated: 2026-11-27 (STEP-0660：修复 E2029 对顺序同名 `for` 重绑定的误报，语义 16/16、真实 runner `for-loop-collections` 通过；235 条重放 verdict 235/235、accepted 42/42。新增不覆盖 v0 的 `script-build-corpus-v1.json`：42 个组件双构建一致并全部过 wasmparser 0.253.0；v0→v1 accepted SHA 42/42 不同，严格冻结口径仍 0/42，M22 still NO-GO。)
> - updated: 2026-11-27 (STEP-0658：M22 straight-environment 返回/字面量/调用 pack 能力闭环；完整 parser 89.92 s 逐字节通过，串行回归 254/2/13（两红=重冻结前旧账本）。117 组全量实测后重冻结 473 站：99 component-equal / 349 FuelExhausted / 25 closure-too-large、pending=0，重建后结构测试通过。W3-b 42 条最新实测 11 guest↔Rust 全等但 frozen-drift / 30 guest-domain / 1 Rust E2029，严格仍 0/42；冻结 manifest 未改，M22 still NO-GO。)
> - updated: 2026-11-25 (STEP-0655：M22 整份 parser canonical IR 在原限额下闭合；split-driver 与 Rust oracle 共 10,084,963 B 逐字节等同。完整 selfhost 回归 216 passed / 2 failed / 11 ignored，两项失败仅为账本行号与新站点待测；full-parser 两项均通过，格式化重建后定向回归全绿。仅 IR 轴，W3-b 严格仍 0/42，M22 still NO-GO。)
> - updated: 2026-11-24 (STEP-0654：M22 W3-b `checked-mul-div` canonical IR 与 7,253 B Component 逐字节等同；42 条 accepted 中 4 条 guest↔Rust 全等且 validator 接受，但冻结摘要 42/42 drift，严格仍 0/42；37 条 guest-domain、1 条 Rust E2029；417 站 match 账本刷新后固件子集通过，完整回归余 4 红。门状态不变，M22 still NO-GO。)
> - updated: 2026-11-19 (STEP-0627 M22 审计报告隐藏问题落地：C1–C4 + A1/A2/A4/A5 + B1 落地并验证；A3 owner 裁定不做；B2 测量完成（`scalar_ir` 闭包 canonical IR 9,102,533 B = 8.68 MiB > 8 MiB stdout 上限，唯一补救 = 紧凑 IR 传输待 owner 裁决，未上调限额）；match-site ledger 重冻结 405→406、emitter-vocabulary 刷新 sites=342。门状态一律未变，M22 still NO-GO.)
> - updated: 2026-09-28 (STEP-0310 exact-SHA CI adjudication: STEP-0300 f2fd7fc and STEP-0301–0305 8bee75b success; STEP-0306–0309 still local only. Formatter canary 29/30, `main` / SCICOND. Seven-gate M22 exit review NO-GO; R3 stall count 0; parallel origin/dev history unmerged.)
> - previous update: 2026-09-24 (STEP-0263: M26 registered per owner directive — PDF document processing: structural reading, merge, rotate as a versioned package, plus a GUI PDF tool authored over the Sico-language native UI library; no STEP numbers reserved)
> - previous update: 2026-09-22 (STEP-0258: M24 pilot target re-designated — block-game pilot deleted, GUI format converter (JPEG↔PNG first increment) becomes the M18 portfolio-4 application pilot; M24 plan renamed; STEP-0257 superseded)
> - source of phase definitions: [`DEVELOPMENT.md`](../DEVELOPMENT.md)
> - current phase: M14 GO; M15/M16 declared-scope GO; M17 NO-GO; M18 historical GO 4/5 with converter and external pilot open; M19 partial GO; M20 NO-GO; M21 historical GO with quality review open; M22 NO-GO with W1 and 22-C S1/S2 GO on separate isolated CI-tested commits; M23 item 1/2 landed (STEP-0328/0329, owner parallel directive; item 3 deferred-external, item 4 closed) with exit audit issued; M24–M26 planned.
> - governance (owner 2026-11-19): 里程碑只记录语言核心；应用/外部项目（GUI 格式转换器、M26 PDF、Three.js 类似、vision 包）用独立编号 `sico案例程序/<name>/` + `PRJ-xxxx`（仓库外），不占 M/STEP 序列。核心 = M0–M13 语言基础、M14 oracle、M15/M16 宿主机制、M22 自举、M23 语言批、M24 原生 UI 库机制、M25 release；外部 = M17 vision 包、M18 GUI 格式转换器、M26 Sico Prism v1 + PDF、Three.js 类似（2026-12-14 拆分：GUI 项目归 Sico Prism（M26），M24 重定 = sico 侧 UI 基础能力）。取代 DIRECTION.md §2 2026-09-22/24 应用层部分；M25 发布门只依赖语言核心。
> - phase context: M7 public rollout and M6 mobile remain externally blocked; live-model re-measurement, platform parity runners, public identity and device inputs are owner-gated and never implied by internal GO verdicts

## Status vocabulary

| 状态 | 含义 |
|---|---|
| `complete` | 交付物和退出证据齐全 |
| `in-progress` | 已开始且存在未完成工作 |
| `planned` | 已定义但尚未开始 |
| `blocked` | 存在明确外部阻塞 |
| `superseded` | 已被新步骤或决定替代 |

## Cross-cutting repository architecture

| Work package | 状态 | 证据/下一步 |
|---|---|---|
| v0.0.1 开发历史归档 | complete | `codex/archive-v0.0.1-development-history` 已同步两个远端 |
| OpenJDK-style modular monorepo | complete | [`ADR-0007`](./adr/ADR-0007-openjdk-style-modular-monorepo.md)、[`STEP-0073`](./steps/STEP-0073-openjdk-style-modular-monorepo.md) |
| 语言/应用/Host 命令所有权 | complete | `sico`、`sico-app`、`sico-desktop-host`；机器边界 validator |

## M0: 设计与技术基线

状态：`complete`

| Work package | 状态 | 证据/下一步 |
|---|---|---|
| 方向、非目标与技术路线 | complete | [`DIRECTION.md`](../DIRECTION.md) |
| 10 个代表性程序 | complete | [`examples/PLAN.md`](../examples/PLAN.md) |
| 跨样本问题与语义审计 | complete | [`examples/ISSUES.md`](../examples/ISSUES.md)、[`SEMANTICS-AUDIT.md`](../examples/SEMANTICS-AUDIT.md) |
| 核心语义草案 | complete as draft | [`SEMANTICS.md`](../SEMANTICS.md)；正式稳定仍需 RFC/案例 |
| P0 正反例 | complete for 10 groups | [`semantic-cases/`](../semantic-cases/README.md)、[`STEP-0005`](./steps/STEP-0005-remaining-p0-semantic-cases.md) |
| 三套局部语法候选 | complete for 10 groups | [`SYNTAX.md`](../SYNTAX.md)、[`syntax-candidates/`](../syntax-candidates/README.md)；历史对照保留 |
| 静态语法体积指标 | complete | [`METRICS.md`](../syntax-candidates/METRICS.md) |
| 审计体系 | complete | [`STEP-0001`](./steps/STEP-0001-project-state-audit.md) |
| 应用宿主正式命名 | complete | [`ADR-0001`](./adr/ADR-0001-sico-host-terminology.md)、[`STEP-0002`](./steps/STEP-0002-sico-host-terminology.md) |
| 单点错误注入与恢复评测 | complete for design corpus v1 | [`STEP-0012`](./steps/STEP-0012-syntax-evidence-completion.md)、[`report`](./reports/syntax-evidence-v1.md)；36 个 mutation，parser 实测留待 M1 |
| AI 常见错误分类 | complete for designed corpus | [`error taxonomy`](../ai-eval/error-taxonomy.json)、[`STEP-0014`](./steps/STEP-0014-m0-exit-audit.md)；12 类，真实频率 not measured |
| AI 理解与修复基线 | complete for offline protocol v1 | [`STEP-0012`](./steps/STEP-0012-syntax-evidence-completion.md)、[`report`](./reports/syntax-evidence-v1.md)；96 个任务，真实模型数据等待凭据/成本授权 |
| 剩余 P0 语义案例 | complete | [`STEP-0005`](./steps/STEP-0005-remaining-p0-semantic-cases.md)、[`report`](./reports/remaining-p0-semantic-cases.md) |
| 诊断协议 v0 | complete for design contract | [`RFC-0001`](./rfc/RFC-0001-diagnostics-protocol-v0.md)、[`diagnostics/`](../diagnostics/README.md)、[`STEP-0006`](./steps/STEP-0006-diagnostics-protocol-v0.md) |
| 语义索引 JSON v0 | complete for design contract | [`RFC-0002`](./rfc/RFC-0002-semantic-index-query-v0.md)、[`semantic-index/`](../semantic-index/README.md)、[`STEP-0007`](./steps/STEP-0007-semantic-query-json-v0.md) |
| Wasm Component 最小原型 | complete | [`STEP-0010`](./steps/STEP-0010-component-runtime-host-call.md)、[`report`](./reports/component-runtime-host-call-v0.md) |
| Runtime 引擎桌面/Android 对比 | complete for M0 decision | [`ADR-0002`](./adr/ADR-0002-runtime-platform-baseline.md)、[`STEP-0011`](./steps/STEP-0011-runtime-desktop-android-feasibility.md)；Android 真机验证留待 M6 前置探针 |
| 数据驱动语法决定 | complete for M1 baseline | [`RFC-0005`](./rfc/RFC-0005-labeled-block-syntax-baseline.md)、[`STEP-0013`](./steps/STEP-0013-syntax-baseline-decision.md)；选择 B，真实 parser/model 按门槛复审 |
| M0 退出审计 | complete | [`STEP-0014`](./steps/STEP-0014-m0-exit-audit.md)、[`report`](./reports/m0-exit-audit.md)；GO to M1 |

### M0 exit gate

- 关键语义都有正反例、诊断根因和明确状态；
- 语法决定有静态、错误恢复和 AI 评测证据；
- 诊断与语义查询协议存在 v0；
- Component 最小链路在选定桌面 Runtime 真实运行；Android 风险、后端和后续实测门槛已有明确 ADR/报告；
- 所有关键开放项明确进入 RFC、ADR 或后续阶段；
- 编译器实现不会隐式替语言做决定。

## M1: 编译器前端与诊断

状态：`complete`

Entry gate：satisfied by STEP-0014。

主要交付：Rust workspace、源码/跨度、词法器、解析与恢复、无损树、语义 AST、格式化器、`sico check`、文本/JSON 诊断、outline、parser fuzzing。

进入条件：M0 exit gate 已由 [`STEP-0014`](./steps/STEP-0014-m0-exit-audit.md) 通过。

退出证据：合法语法案例稳定解析；非法案例产生预期主要诊断；单点错误不会形成不可控级联。

执行计划：[`M1 compiler frontend`](./plans/M1-compiler-frontend.md)，STEP-0015–0021。

当前证据：STEP-0015–0021 已完成；source/lexer/parser/recovery/E1xxx、canonical formatter、CLI、8,192 property inputs、limits 与 performance 全部通过。结论见 [`M1 exit audit`](./reports/m1-exit-audit.md)。

## M2: 静态语义

状态：`complete`

主要交付：名称解析、类型系统、局部推导、名义类型、Option/Result、完整匹配、不可变、效果/能力、资源基础规则和初步语义索引。

进入条件：M1 exit gate 通过。

退出证据：P0 非法案例全部在后端前拒绝；合法案例通过；诊断快照稳定。

执行计划：[`M2 static semantics`](./plans/M2-static-semantics.md)，STEP-0022–0029 全部完成。退出证据：25/25 valid、29/29 exact invalid、semantic CLI、compiler index/query、property/limits/performance；结论见 [`M2 exit audit`](./reports/m2-exit-audit.md)。

## M3: Sico IR 与 Component

状态：`complete`

主要交付：强类型 IR、验证器、lowering、Core Wasm、Component 封装、WIT 绑定和最小端到端 CLI 程序；真实 codegen/Runtime 链路已定义 raw Component `sico build` 与同步 scalar `sico run`。

进入条件：M2 exit gate 通过，M0 Component 原型的技术风险已有结论。

退出证据：2,048-source/1,000-function deterministic Component；Wasmtime Int/Bool/Unit execution；Result/record/resource host boundary；Future/Stream Runtime contract；property/limits/performance 与 M0–M2 regression。结论见 [`M3 exit audit`](./reports/m3-exit-audit.md)。

执行计划：[`M3 Sico IR and Component`](./plans/M3-sico-ir-component.md)，STEP-0030–0037 全部完成。

## M4: `.sapp` 与 Runtime

状态：`complete`

主要交付：包格式、manifest、资源、哈希、开发签名、加载验证、权限交集、隔离存储、资源限额和 `build/run/inspect`；固定源码直跑的编译缓存、参数透传、stdio 与退出码契约，并为后续 `sico -c` 和交互式 REPL 提供稳定 Runtime 接口。

进入条件：M3 exit gate 通过。

退出证据：canonical/strict `.sapp`、development trust、capability closure、isolated storage、11-dimension limits、host survival、package CLI/cache、3,328 security properties 与 M0–M3 regression 全部通过；结论见 [`M4 exit audit`](./reports/m4-exit-audit.md)。

执行计划：[`M4 .sapp and secure Runtime`](./plans/M4-sapp-runtime.md)，STEP-0038–0045 全部完成。

## M5: Sico Desktop Host

状态：`complete`

主要交付：Sico Desktop Host（Windows/macOS/Linux）、文件关联、权限 UI、生命周期、崩溃隔离、最小 UI WIT/SDK 和真实应用。

进入条件：M4 exit gate 通过。

退出证据：同一 `.sapp` 在声明支持的桌面平台保持一致核心行为。

执行计划：[`M5 Sico Desktop Host`](./plans/M5-desktop-host.md)，STEP-0046–0053 全部完成。退出证据：Windows signed install/open/Wasmtime/uninstall、权限/生命周期/typed UI、10,240 properties、release baseline、M0–M4 regression；结论见 [`M5 exit audit`](./reports/m5-exit-audit.md)。

## M6: Sico Android Host

状态：`blocked-external-runner`（STEP-0054–0061 host evidence complete; resume STEP-0060 device validation）

主要交付：Sico Android Host、文件/链接/分享入口、触摸、输入法、生命周期、Android 权限映射和共享行为测试。

进入条件：M5 的应用与 UI 接口达到可移植基线；M0 Runtime 报告证明 Android 可行。

退出证据：同一 `.sapp` 无需重编译即可在 Android 与桌面运行。

执行计划：[`M6 Sico Android Host`](./plans/M6-android-host.md)，STEP-0054–0061；shared core、Intent、permission、lifecycle、native UI contract、Desktop/Mobile parity 与审计已完成。缺少 licensed SDK/NDK/ADB/emulator/device，尚不能证明 Android Runtime、触摸/IME/TalkBack 与启动性能，M6 不得标记 complete。

## M7: 生态、工具与发布

状态：`local-complete / blocked-external-evidence`（product exit NO-GO）

主要交付：标准库稳定边界、包发布与发现、身份/签名/安全更新、LSP、AI 工具协议、真实应用和第三方 Component 试点。

进入条件：平台无关工作由 M4/M5 的 package/Desktop contracts 支撑；移动发布声明仍要求相应平台证据。

退出证据：外部开发者无需修改编译器或 Runtime 即可完成开发、检查、构建、发布、安装、运行和调试。

执行计划：[`M7 ecosystem, tooling and release`](./plans/M7-ecosystem-release.md)，STEP-0062–0069。仓库本地轨已完成 trust、registry、update、dependency stability、bounded LSP、compiler-backed AI tooling 及两版 pilot/exit audit。真实第三方、生产服务、live model、Android/Harmony/Linux runner 与最终项目退出继续作为独立外部 gate；结论见 [`M7 exit audit`](./reports/m7-exit-audit.md)。

### M7 production deployment continuation

状态：`local-complete / blocked-external-deployment-inputs`

仓库所有者于 2026-07-17 明确要求启动实际生产部署环境并简化使用流程，构成 M7 audit 允许的 new roadmap decision。STEP-0074 已实现不持有签名密钥的只读 registry origin、可移植 operator bundle、Windows release 集成和单命令源码工作流。公开部署仍需真实域名/TLS、hosting access、生产身份、密钥托管及外部可用性证据；输入到位后分配新的未使用 STEP，不占用已进入 M8 的 STEP-0075。

执行步骤：[`STEP-0074`](./steps/STEP-0074-production-deployment-origin-and-ux.md)、[`ADR-0008`](./adr/ADR-0008-production-registry-origin.md)。

## M8: Script Profile v0

状态：`GO / STEP-0075–0084 complete`

主要交付：bounded batch Script WIT、动态标量与通用 control/function codegen、Text/Bytes/List/record/Result Canonical ABI、versioned adapter、manifest v1、结构化 `sico-runner`、统一 `sico run`/`eval`、安全缓存，以及 text/bytes/list/JSON/scoped-file 最小标准库。

进入条件：M3/M4 Component/package/trust/Runtime 合约和 STEP-0074 单命令源码基线已存在；不要求公网部署、生产签名身份或移动 runner。

退出证据：args/binary stdin/separated stdout-stderr/exit 的真实 Wasmtime 链路；代表性 word-count/JSON/file scripts；缓存与 capability fail-closed；恶意 guest 后 Host 存活；Windows Runtime 和可获得的平台证据；性能与安全审计。

执行计划：[`M8 Script Profile`](./plans/M8-script-profile.md)，STEP-0075–0084。契约见 proposed [`RFC-0029`](./rfc/RFC-0029-script-profile-v0.md) 与 [`ADR-0009`](./adr/ADR-0009-script-adapter-runner.md)。

## M9: Streaming, async and interactive scripting

状态：`GO / STEP-0085–0094 complete`

主要交付：backpressured InputStream/OutputStream、resource Canonical ABI、Task/Future/Stream source backend、async runner/cancellation、scoped HTTP Component provider、persistent runner/watch、bounded REPL、top-level syntax decision与编辑器/AI执行集成。

进入条件：M8 必须完成自己的 GO，且 Script WIT/manifest/runner identities 可版本化而不是继续重写。M9 不包含 unrestricted process/shell capability。

执行计划：[`M9 streaming, async and interactive scripting`](./plans/M9-streaming-async-interactive.md)，STEP-0085–0094。STEP-0094 已重跑 M8/M9 全部关键门禁并以 Windows x64 Runtime 实证发出 GO；Linux/macOS/mobile M9 execution 不作推断。结论见 [`M9 exit audit`](./reports/m9-exit-audit-v0.md)。

## M10: Runtime observability and debugging

状态：`complete / GO (STEP-0095–0102)`

主要交付：versioned source/debug identity、compiler debug map、structured Runtime frames、typed OS-signal/client cancellation、bounded execution events/logs、minimal DAP 及 LSP/AI feedback integration。

进入条件：M9 GO，且 `sico.execution-plan.v0` 的 compile-only source coordinates、client-owned cancellation 与 debug refusal 已明确冻结。

执行计划：[`M10 Runtime observability and debugging`](./plans/M10-runtime-observability-debugging.md)，STEP-0095–0102 全部完成。STEP-0095 冻结 contracts 与 DAP allowlist；STEP-0096 实现 deterministic debug triplet；STEP-0097 实现 exact Runtime source faults；STEP-0098 实现真实 Windows console control、canonical client cancellation 和单 terminal winner；STEP-0099 实现 task-aware bounded events/redaction；STEP-0100 在真实 Component 上逐项验证 12 supported/20 refused requests 与 6 events 的 DAP 子集；STEP-0101 完成 shell-free debug launch plan 与 data-only AI summaries；STEP-0102 重跑 M0–M9 aggregate 并发出 GO。结论见 [`M10 exit audit`](./reports/m10-exit-audit-v0.md)。Compiler 只拥有 deterministic debug map；Runtime fault/signal/event 与 DAP 分属 runner/tooling，未形成 `compiler → Runtime` 反向依赖。

退出证据：exact source/compiler/Component/debug-map identity、真实 Runtime source frames、typed signal cancellation、task-aware bounded event/log queues、机器清单驱动且在真实 Component 上逐项验证的 DAP 子集、session isolation、M0–M9 regression 与 actual-platform matrix。底层 Runtime 若不能支持真实 breakpoint/pause，必须记录 DAP NO-GO，不得把 post-mortem inspection 改名为 debugger。

## M11: Bounded structured-concurrency Runtime

状态：`complete / GO (STEP-0110 exit audit 2026-09-02, gates 10/10, Windows x64 + Linux x64 native evidence)`

主要交付：Store/arena 架构 ADR、单 Store 协作式 bounded scheduler、structured task scope、await/group/select/race、affine resource 跨 task 所有权、统一 cancellation/terminal winner、bounded channel/stream、persistent-runner/DAP task integration，以及 Windows x64 与 Linux x64 native runner 实证。

进入条件已满足：documentation-only STEP-0103 已在 M10 期间完成，[`ADR-0010`](./adr/ADR-0010-single-store-structured-concurrency.md) 为 `accepted-design`；M10 GO 已发出，scheduler 实现与支持声明现已解锁，仍须保持 task-aware bounded events、redaction 与 exact DAP claims 稳定。

架构候选：v1 选择“每个 top-level run 一个 fresh Store，Store 内 cooperative scheduler”；多 Store 只作为未来 isolated worker，通过显式 bounded message ABI 通信，禁止共享 borrow、Wasm reference、resource handle 或 authority-bearing state。STEP-0103 ADR 必须先 reconcile M8 canonical ABI scratch arena、`post-return`、resource move/borrow、Store teardown 与 persistent generation 铁律。

执行计划：[`M11 bounded structured-concurrency Runtime`](./plans/M11-structured-concurrency-runtime.md)，STEP-0103–0110。并行仅是 Runtime 内部执行机制：child task 只能继承现有 grant 的相同或更小视图，concurrency quota 是资源限额而不是 capability，M11 不引入新 authority。

退出证据：ADR-before-code、arena borrow 不跨 suspension、affine resource 无 alias/leak、limit+1 与 cancellation/race 单终态、persistent generation 隔离、M0–M10 regression，以及 Windows x64 + Linux x64 原生 runner 同一语料。macOS/mobile 只有真实 native evidence 才能宣称。

## M12: Secure HTTP Provider and Automation SDK

状态：`complete / GO（STEP-0127，2026-09-05）；STEP-0111–0118 合同与五层 + STEP-0125 guest-visible http@0.2.0 集成 + STEP-0126 Linux x64 语料全绿`

主要交付：成熟 TLS 实现上的 HTTPS/SNI/certificate validation、exact scheme/host/port authority、IPv6/IDNA 与 DNS pinning、bounded streaming upload/download、redirect reauthorization、opaque Host secret injection、per-Store connection lifecycle、automation SDK/tooling 和出口审计。

进入条件：M11 GO 已冻结 Store/task/arena/cancellation/in-flight Host-operation accounting；M10 structured events、mandatory redaction 和 typed cancellation 保持稳定；M9 `http@0.1.0` compatibility profile 保留。若没有成熟 TLS stack，M12 在 contract/prototype gate 暂停，绝不自研 TLS。

模块边界：语言 semantics/IR 只拥有 HTTP 类型/effect/capability；codegen 只生成 versioned Component import；TLS/DNS/redirect/credentials 位于独立 Host provider；runner/manifest 负责默认拒绝的 endpoint/secret grants；标准库只提供不扩权的 helpers。Provider 必须复用 M11 scheduler，不创建第二套并行模型。

执行计划：[`M12 Secure HTTP Provider and Automation SDK`](./plans/M12-secure-http-automation-sdk.md)，STEP-0111–0118，另含收尾 STEP-0125（guest-visible `http@0.2.0`：流式/池/重试/上传/secret 经真实 guest Component 实证，源码层导入 emission 留给 M14）、STEP-0126（Linux x64 provider 语料重跑）与 STEP-0127（完整 GO 复审）。M12 不包含 general sockets、ambient proxy/credentials、browser state、public deployment 或 mobile Runtime completion。

退出证据：真实 HTTPS 正反证书矩阵、IDNA/IPv4/IPv6/DNS rebinding 拒绝语料、1/16/256 MiB bounded-RSS streaming、redirect/secret non-leak、one-Store/task connection isolation、M0–M11 regression 与 actual-platform matrix。

M10–M12 之所以在此时推进内部基建，是因为 production domain/identity/credentials、third-party pilots、live-model credentials 和 mobile runners 仍是缺失的外部输入，不能靠仓库代码伪造。每个 exit audit 都必须重新检查这些输入；内部 GO 不得替代任何外部 gate。

## M13: AI tooling closure（parallel support track）

状态：`complete / 收口（STEP-0119–0123 完成；STEP-0128 权威 live-model 实测 0.9095，ADR-0012 预算下达且达标——§13 质量预算项实测 GO）`

主要交付：generation 失败归因与评分器/guide 修正、重测基线、AI 质量数值预算 ADR、agent 框架接入层（MCP）、语义索引 accuracy/latency 与错误频率实测、对照 `AGENT_GOAL.md` §13 的收口审计。

进入条件：无额外进入条件；作为并行支持轨运行，不改变 M11/M12 主线与 STEP 编号预留（沿用 STEP-0074 先例）。仓库所有者于 2026-08-04 批准该轨与 STEP-0119 开工，并承诺提供 DeepSeek API 凭据用于权威 live-model 评测；凭据到位前 subagent 运行只作工程反馈，不产生官方模型分数。

执行计划：[`M13 AI tooling closure`](./plans/M13-ai-tooling-closure.md)，STEP-0119–0123。退出证据与 live-model 插入规则见该计划 §4–§6。

## M14: Application-ready language baseline（complete / GO）

状态：`complete / GO 2026-09-06（STEP-0141 出口审计：gate 1–6、8 GO；gate 7 = blocked-external-evidence，owner 凭据门控）。STEP-0130–0140：控制流/集合/位运算/缺陷修复+arena 审计/checked_mul+div/源级 PRNG/http@0.2.0 源码 emission/有界递归/方块求解器 oracle 移植 4/4 字节级一致/流式变换+能力状态机/sico test`

目标不是宣称语言“永久完成”，而是关闭已接受源码语义与可执行后端之间妨碍真实应用的缺口。主要交付：check/build/run 支持矩阵与拒绝合同、通用循环/迭代和受 Runtime 限额约束的递归、动态集合与记录遍历、固定宽数值/位运算、模块与 versioned package 使用、compiler-facing WIT/Component binding、应用测试入口，以及代表性算法/数据/状态机程序。

进入条件：M12 完整 GO；M13 收口审计给出 AI 工作流 GO/blocked 结论；M0–M13 regression 保持可重跑。M6/M7 的外部平台、身份和公网输入不阻塞本里程碑，但其证据等级不得被 M14 内部工作提升。

退出条件：已登记的 application-baseline 语义不存在未声明的“check 通过但 build/run 拒绝”；至少一个非玩具搜索算法、一个流式数据应用和一个 capability-backed 状态机主要逻辑完全由 Sico 实现；模块/包/WIT 边界、资源限额、确定性、性能和 AI 生成/修复回归全部通过。语言未来仍可演进，但后续应用层不再需要原生逃生舱承载普通业务算法。


执行计划：[`M14 application-ready language baseline`](./plans/M14-application-ready-language.md)。本里程碑只完成语言、编译器、Runtime 与通用 SDK 基线，不实现 DOM、桌面截图、输入注入、OpenCV 或模型推理。

## M15: Web platform and UI controls（complete / GO）

状态：`GO（7/7，STEP-0158 审计 + STEP-0162 关闭 gate 2/4）——前置轨完成（RFC-0039 全切片 + A6 修复）；洁净室消费者 9/9 byte-exact（入口条件 3 关闭）；web 宿主 STEP-0156（JS shim，Edge 152 跨宿主矩阵 5/5 byte-exact）；STEP-0162 RFC-0042 v0 渲染器 + UI 语料 8/8（hostile-text/url、FIFO 事件、rate/size 上限、ARIA——headless Edge 实测）``

承载 [`DIRECTION.md`](../DIRECTION.md) §3.1 的前端目标与 §8.3 阶段 6/7。主要交付：Web 宿主形态 ADR（浏览器直跑 Component 与受控 webview 的证据化选择）、compiler-facing UI/WIT binding、控件/布局/事件/渲染/可访问性合同，以及 DOM、网络、存储和生命周期的标准宿主接口。M12 的 HTTP authority 必须复用；M14 计划 §3.3 的源码模块/package 解析与 compiler-facing user WIT 未随 M14 交付（STEP-0141 范围声明），M15 以前置工作轨先关闭该缺口；不建立浏览器专用语言语义。

进入条件：M14 GO；M13 AI 工作流结论已纳入工具链；原生生态已有可验证的真实应用与包消费基线。owner 于 2026-09-07 决定保留第三项条件：由 M15 计划 §3.0 前置轨退出测试按 clean-room-consumer 级交付关闭（独立代码路径、有界特性清单、如实标注同作者局限），不重划条件。进入前只允许 contract/prototype，不得宣称浏览器或页面级 UI 支持。

退出条件：同一 Sico 业务组件在声明支持的 Web Host 与原生 Host 保持核心行为；网页控件、事件、状态、权限、可访问性和恶意输入语料通过真实浏览器/Host 验证；平台声明只来自实际 runner。

执行计划：[`M15 Web platform and UI controls`](./plans/M15-web-ui-platform.md)。

## M16: Native Automation Host（complete / GO）

状态：`GO（STEP-0159 出口审计：7/7 gate GO）——合同三件套 owner 接受（2026-09-10，A1 GDI-first）；STEP-0150 合成语料 15/15（contract-verified）；STEP-0155 Windows 真实路径闭环（fixture + GDI PrintWindow + SendInput，链式 digest 原始证据 docs/evidence/m16/，真实适配器语料 duplicate/stale/limit+1/drift + 句柄/RSS 预算全过）；E9xxx guest 编译面与 DAP 级取消矩阵为后续 RFC/STEP`

为 AI 的观察—规划—执行—校验循环提供独立、显式授权的原生宿主能力。主要交付：scoped window/surface identity、窗口级截图、pointer/touch 输入、可选键盘输入、preview/commit 分离、操作后状态验证、速率/时间/区域限制、审计事件和紧急停止。capture authority 与 input authority 必须分离；默认不授予全桌面、后台键盘、剪贴板、凭据或任意进程控制。

进入条件：M14 GO；先行 threat model、capability/WIT RFC 与平台 ADR 被接受；M10–M12 的身份、事件、取消、redaction 和 Host-operation accounting 可直接复用。M15 与 M16 可在共享 Host/capability 合同冻结后并行，互不作为虚假平台证据。

退出条件：observe → plan → preview → execute-one → verify/stop 在 Windows 真实窗口上闭环；错误识别、窗口漂移、重复画面、超时、取消和权限变化均 fail closed；macOS/Linux/Android 只有各自真实 native evidence 才能加入支持矩阵。

执行计划：[`M16 Native Automation Host`](./plans/M16-native-automation-host.md)。本里程碑不提供通用 CV/ML 算法，也不包含验证码、认证绕过、反作弊规避或隐藏式用户监控。

## M17: Vision and model package ecosystem（externalized / historical NO-GO）

状态：`NO-GO（整体；gate 1 已由 STEP-0166 翻转为 GO）——RFC-0041 已接受；M7 二进制承载实测 GO；RFC-0043 首批确定性 CV 包 image-vision@1 落地（grey8/threshold/occupancy/occupancy-mask，内容语料 5/5 字节级 + tetris 识别链 e2e 2/2 零补丁）；剩余：gate 2（加速 provider ADR）与 gate 4（model RFC）+ roster 后续包（template match/grid/contour）``

把图像/视觉/推理作为 versioned package 与受限 provider 生态，而不是膨胀核心语言或隐式授予硬件权限。主要交付：稳定 Image/Pixel/Region 数据合同，颜色/缩放/模板/轮廓/网格等确定性基础包，可选原生加速 provider，模型/权重 digest 与 provenance，CPU/GPU/内存/时间预算，以及可重现的精度、回退和跨平台证据。

进入条件：M14 GO；M16 至少完成只读 capture prototype 与图像所有权/大小上限；M7 package/trust/update 边界可承载版本化二进制和模型资产。模型推理不作为传统算法路径的默认依赖。

退出条件：基础 CV 在无模型时完成固定语料；加速路径与参考实现结果在声明容差内一致；模型加载、推理、取消、资源耗尽、恶意权重和 provider 崩溃均隔离；包消费者无需修改 compiler/Runtime。

执行计划：[`M17 Vision and model package ecosystem`](./plans/M17-vision-ml-ecosystem.md)。

## M18: Representative AI applications and external pilots（historical GO 4/5; externalized）

状态：`GO（部分，STEP-0165 出口审计：组合 4/5 项 GO；external pilot 与 application pilot（原 block-game 项）两项 NO-GO 诚实登记）——STEP-0164 交付 API agent / 流式工具 / Web/UI 应用 / 包消费者四类 pilot 证据；2026-11-19/28 治理收口：GUI 格式转换器已外移为仓库外 `PRJ-xxxx` 外部项目，M18 按既有 4/5 历史证据归档结项，不再等待外部转换器反哺`

以真实应用而不是基础设施自证完成度。至少覆盖 API agent、流式数据工具、Web/UI 应用、原生视觉自动化和一个外部 package/Component 消费者。2026-09-13 新增：pilot 必须经 M19 release bundle 安装/升级，不得直接使用 target/ 工件。2026-09-22 owner 指令（STEP-0258）：删除 block-game 自动化试点目标；组合项 4 重定为带 GUI 界面的格式转换器应用（以 Sico 语言原生界面库编写，第一步 JPEG↔PNG 互转），在 M24 关闭。

进入条件：M14 GO ✓（STEP-0141）；逐 pilot 平台前置——API（M12 GO）✓、流式（M9/M11 GO）✓、Web/UI（M15 7/7 GO）✓、原生视觉（M16 GO ✓ + M17 GO ✗ 为当前阻塞）；外部账号/设备/发布身份/凭据仅以 owner 明确授权进入。内部洁净室应用不能冒充第三方采用。

退出条件：代表性应用无需修改 compiler/Runtime/Host 核心即可开发、测试、打包、授权、运行和更新；长时间运行、错误注入、性能、安全、AI 生成/修复和独立复现证据完整；每项产品/平台声明均能追溯到真实 runner 或外部参与者。

执行计划：[`M18 representative AI applications and external pilots`](./plans/M18-ai-application-pilots.md)。

## M19: Production engineering and release readiness（partial GO）

状态：`GO（部分，STEP-0168 出口审计：gate 1/2/4/7 GO；gate 3 安装演练 scoped、gate 5/6 部分——均诚实登记）——run-ci.ps1 一命令 CI（9 步全绿）、可复现构建演练（双缓存目录字节相同，evidence/m19）、registry 演练（publish→discover→download→verify→immutability）；公网部署与 hosted-CI 保持 owner 门控`

把已 GO 的里程碑变成可交付产品：CI 让每项声明可复现、版本化 release 产物与安装/升级、可部署的 registry origin、把所有 "no SLA" 变成实测预算、文档与真实行为一致。不新增用户可见功能。

进入条件：M15–M17 出口审计显式（均已完成）✓；M18 内部 fixture 组合可无补丁运行（外部 pilot 不是入口条件）；编译器缺陷登记清零 ✓；registry 部署外部输入（域名/TLS/身份）保持 owner 门控——M19 只准备、不声明公网部署。

退出条件：全新 clone 一次命令跑通全部验证器与双工作区测试（含浏览器矩阵步）；两次独立构建产出字节相同的 release bundle；干净 Windows 环境 install→run→upgrade→uninstall 带签名演练；私有 origin 端到端发布演练（公网仍 owner 门控）；全部 "no SLA" 预算入 CI 告警；文档审计通过；M0–M18 回归绿 + 显式出口审计。

执行计划：[`M19 production engineering and release readiness`](./plans/M19-production-engineering.md)。

## M20: Cross-platform runtime, language v1 and completion audit（audited NO-GO; continued by M23/M25）

状态：`NO-GO（整体；STEP-0170 出口审计诚实登记）——语言 v1 第一批已落地（RFC-0044 中缀 == lowering，e2e byte-exact）；裸字面量类型决策记录（NUM-001 oracle 实证）；平台 parity/Android = owner 外部门控；§13 逐项审计表已发布（STEP-0170）。2026-09-17 owner 指令接续：本里程碑的语言 v1 余项由 M23 接续，§13 完成审计与 v1.0 产品结论由 M25 接续；平台广度外部输入（macOS/Linux runners、Android 授权设备）不变，按 M25 出口条件如实声明`

关闭 §13 完成标准中最后两个维度：(a) 平台广度——Desktop Host 的 macOS/Linux parity 证据与 Android（M6 顺延）重启路径；(b) 语言 v1——把 M14–M18 消费者实际需要的 proposed 面（for-loops、闭包、集合迭代等，逐项 RFC）升级为版本化、规范完整的语言发布；最后执行指向全路线图的 §13 完成审计。

进入条件：M19 CI/release 绿；M18 组合无补丁运行；macOS/Linux runners 与 Android 授权设备为 owner 供给的外部输入（合同工作可先行，仅标 contract-verified）；语言面变更逐项带接受的 RFC（RFC-0033 门）。

退出条件：语言 v1 冻结（语法/规范/语料/诊断一致 + 迁移说明）；声明的 macOS/Linux 版本 parity 语料绿；Android 按证据二选一（设备验证绿或显式顺延 + 外部门名称）；AI 工作流协议稳定且实测；§13 逐项审计发布（每项证据链接，未达项注明外部门或顺延）；M0–M19 回归绿。

执行计划：[`M20 cross-platform runtime, language v1 and completion audit`](./plans/M20-platform-breadth-language-v1.md)。

## M21: Developer experience, standard-library batch 2 and ecosystem activation（GO; 2026-09-14）

状态：`GO per STEP-0177 exit audit（6/6 门）；owner session directive（2026-09-13）驱动`

把完成的语言/平台弧线转成"好用"：移除剩余的实测易用性税（byte/text 访问、排序/格式化 stdlib、checked 算术仪式）、诊断与 LSP 质量对齐主流工具、标准库自身作为包经 registry 发布（生态激活）。

进入条件：M19 CI/发布工程绿 ✓（STEP-0168）；M18 组合 4/5 ✓；语言 v1 决策（裸字面量类型、for-loops、错误传播）以 RFC 落地为入口工作；live-model DX 测量仍 owner 凭据门控。

进展：§3.1 stdlib batch 2 已落地（STEP-0174 / RFC-0045）；§3.2 v1 batch 2 已落地（STEP-0175/0176 / RFC-0046：for-loops、错误传播、裸字面量决策记录、List[I64]/[U64] 标量家族含排序比较器）——M22 自举入口随之关闭；§3.3 DX 质量已落地（STEP-0177：16 码行动提示 catalog + sico explain CLI + LSP completion/hover 9/9）；stdlib 包 registry 消费证据绿（rehearsal + packages_resolve）。

退出条件（STEP-0177 审计 **GO 6/6**）：stdlib 第二批含内容断言语料 ✓；v1 第二批 RFC 落地 ✓；每个稳定诊断码有行动提示 ✓；LSP completion/hover 对 pilot 工作区演示 ✓；标准库作为包被 pilot 经 registry 消费 ✓；M0–M20 回归绿 + 显式出口审计 ✓。两项外部门控（AI 修复重测 owner 凭据、独立作者消费者招募）诚实登记，不构成 M21 失败。

执行计划：[`M21 developer experience, standard-library batch 2 and ecosystem activation`](./plans/M21-developer-experience-and-stdlib.md)。

## M22: Compiler self-host track（in-progress; entry satisfied 2026-09-14）

状态：`in-progress / NO-GO（2026-11-28 路线图修订：已从 M25 v1.0 发布阻塞链解耦，作为并行/后置语言自举轨推进）`

- **已保留的关键成果**：S1/S2 声明子集、W1 独立 CI GO、W3-a 整份 `formatter.sico` 组件逐字节闭环（STEP-0626）、整份 `parser.sico` canonical IR 闭合（10,084,963 B，STEP-0655）、E2029 修复与 `script-build-corpus-v1.json` 42/42 accepted 校验（STEP-0660），以及 W3-b 独立验收轴（STEP-0661）与解析器收敛（STEP-0662/0663：Rust validator 42/42、guest 16/42 可发射、已执行语义 case 48/48 一致；STEP-0664：W4 固定快照 162 条 = 155 exact / 7 structural / 0 zero；STEP-0665：组件面复测 17/42 component-equal + 7 条映射注册；STEP-0666：guest 有界 `List[I64]`/`List[Text]` for-loop；严格 v0 仍 0/42）、**W4 拒绝对账收口（STEP-0667：双语料 structural = 0 / zero = 0、build 基线对齐 193 且 `matches_frozen=True`、parity map 46 条）**和 2026-11-28 底层优化（RFC-0029 4 MiB 可增长内存、`text.concat`/`map.put`/`set.add` 均摊原地追加、`sico-ir::binary` 紧凑二进制 IR v1 底座）。
- **2026-11-28 路线图修订与路径修剪（owner 批准）**：① M22 不再阻塞 M25 v1.0 发布；② 解绑“guest 发射 Wasm 必须与 Rust oracle 逐字节相同”的跨实现约束，改为以 **语义等价 + `wasmparser` 通过 + 运行输出一致 + 自举自身不动点 `B == C`** 收口（[`ADR-0015`](./adr/ADR-0015-compiler-bootstrap-closure-v0.md) 增补 2026-11-28 修正案，历史原文保留不删）；③ R1 519 站点账本退回纯定位工具、[`RFC-0058`](./rfc/RFC-0058-m22-split-scalar-ir-component-axis-v0.md) 记为 `deferred`；④ W4 以 `zero = 0` + 清零剩余 7 条 `structural` + 基线对齐 193 收口（不追 span 三元组）；⑤ 停止追补外部脚本全集剩余窄路由，主线收缩为 **接入 `sico-ir::binary` 紧凑二进制 IR 传输 → 补齐 `selfhost/` 最小自编译子集（W5）→ 闭合 `B == C` 不动点、`.sapp` 信任链与门 4 预算实测**。
- **历史执行流水账**：STEP-0246–0660 共 101 条原内联记录已**逐字迁移**至 [`docs/ledger/roadmap-m22-log.md`](./ledger/roadmap-m22-log.md)（零信息丢失）；逐步现行台账以 [`docs/STATUS.md`](./STATUS.md) 与 [`M22 计划`](./plans/M22-compiler-self-host.md) 为准。

## M23: Language v1 batch 3 — expression ergonomics（implementation complete locally; 2026-09-17 registered, 2026-09-30 landed）
> - **2026-11-19 更新（language v1 batch 4，STEP-0629..0632；非 M23 项、独立 batch 轨）**：闭合 STEP-0628 登记的 `poll_event` 语言缺口——payload enum match 绑定泛化 + `Option`/`some`/`none` + `ui_event` 宿主面约定（RFC-0056 **accepted**，owner 2026-11-19），`sico.ui.poll_event` 源签名回 `Option[ui_event]` 且 ui.wit/runner 字节不动、guest Text 解码面退役；runner `ui_source` 6/6 绿（handle/index 归因）、探针 13/13、workspace clippy 绿。v0 边界：user enum/Option 不跨函数签名；嵌套绑定模式 v0 拒。实现切片与证据见计划 [`language-v1-batch4`](./plans/language-v1-batch4-option-variant-match.md)；**不改 M23 任何裁决**，自举 re-baseline 影响按 D6 登记为「guest 前端 typed refusal 可接受中间态、零 selfhost 热文件改动」。

状态：item 1/2 实现落地（STEP-0328/0329，owner 2026-09-30 指令「现在有个代理在完成M22，你来完成M23」授权并行推进，M23 计划 §2 登记）——[`RFC-0048`](./rfc/RFC-0048-language-v1-batch3-infix-comparison-logical-and.md) 中缀比较 `< <= > >= !=` + `&&`（if/while 条件位，EqualFixed/LessFixed 反糖、swap 形原子限制 E2025、短路按构造）与 [`RFC-0049`](./rfc/RFC-0049-language-v1-batch3-let-bound-if-match.md) 两种 let 绑定语句形（E2026/E2027、join 后绑定可见、statement-match payload spill 复用）经真实 runner e2e byte-exact + 拒绝语料 + limit+1 嵌套证据 + 矩阵行/校验器 + 格式化幂等落地；`<=` 无消费记号的 check 绿/build 拒分裂按 RFC 收口。开工盘点 STEP-0284（卡 23-A）冻结四项仪式计数；item 4 按计划 §8.4 决策规则收口（组合式为最终形态）；item 3 因 AI 语料外部门保持 deferred。双实现登记：自托管前端声明不相交子集（零消费新表面），M22 差分字节稳定，re-baseline 另行登记（M23 计划 §9）。出口审计：[`m23-exit-audit-2026-09-30.md`](./reports/m23-exit-audit-2026-09-30.md)（item 1/2 GO；item 3 保持外部门 deferred，不作完成宣称）。**M23 整体 GO（STEP-0500，2026-10-21）**：独立 CI 两轮全绿（`39524849306`=`7e5ad3c`、`39525367456`=`4e14b9d`，`windows-gnu` job 11/11 内层步骤 PASS）⇒ 计划 §3 七门逐门有证据 + 2026-09-30 审计三项残余全闭合（#1 STEP-0498、#2 STEP-0500、#3 STEP-0489）；出口审计 = [`m23-exit-audit-2026-10-21.md`](./reports/m23-exit-audit-2026-10-21.md)。**裁决不覆盖** M22 任何门（M22 维持自己的 NO-GO）、平台广度（CI 证据只覆盖 Windows x64 GNU）、AI 噪音主张。独立 CI 于 2026-10-21 恢复可达并触发两次（`39454624507` / `39457030463`），两次同点红于单一用例 `sico-app-cli::run_executes_a_script_package_end_to_end`（`forcing trap when growing memory to 2214592512 bytes`）；根因归属 **M22 轨**的常量错配（codegen 声明客人内存下界 `MEMORY_PAGES=33792` 页 = 2,214,592,512 B，而 `sico-runtime` 宿主上限为 2 GiB = 32768 页，由 `c50b3fd`/STEP-0484 引入），已用仓库固定 wasmtime 在本机确定性复现并做反证（[归因报告](./reports/ci-arena-ceiling-attribution-2026-10-21.md)）——**不是 CI runner 内存预算问题**；其余 CI 步骤全绿、M23 代码未被牵连，但独立 CI 门仍为红且归属 M22，故 item 3 与该门均不因本次复测闭合。

> - **2026-10-21 更新（M22 轨 STEP-0497 修复 + 归因订正）**：该红点已由 **M22 轨**修复（owner 裁决归 M22 修，M23 未动 `crates/sico-codegen-wasm` / `crates/sico-runtime`），本机逐字复现后转绿。**归因订正**：真正**绑定**的约束是**包 manifest 的 64 MiB**（`sico-app-cli::script_limits()` 继承 `RuntimeLimits::default()`），effective ceiling = `min(包 manifest, 宿主)` ⇒ 只把宿主上限抬到 2.5 GiB 用例**仍红**（实测）；宿主 2 GiB 是第二个独立缺口（同样低于声明下界 2,214,592,512 B）。修复取"不改变发射字节"的一侧：包 manifest 限值对齐声明下界、宿主上限 2.5 GiB、低于声明下界一律 typed refusal（`build_script_v1` 拒绝 + `PackageRuntimeError::MemoryCeilingBelowDeclared`），并加四条**不依赖 runtime 二进制**的可执行守卫；RFC-0029 增补 STEP-0497 修正案（2 GiB = arena 上限，声明线性内存 = 33,792 页 = 2,214,592,512 B 且 min == max）。记录：[STEP-0497](./steps/STEP-0497-m22-w2-ci-arena-ceiling-repair.md)、[归因报告补解](./reports/ci-arena-ceiling-attribution-2026-10-21.md)。**独立 CI 门已转绿（2026-10-21）**：owner 授权后与 STEP-0496 一起提交为 `7e5ad3c` 并推送 `github/codex/m22-w1-ci`（fast-forward `6808569..7e5ad3c`），**独立 runner 上的 CI run `39524849306` 裁决 `conclusion: success`**（job `windows-gnu` 全 success，01:01:29Z → 01:28:08Z）⇒ 红点在独立 runner 上确认转绿，**STEP-0497 闭合**；M22 门 3 不受本修复影响，仍 NO-GO。

> - **2026-10-21 更新（M22 轨 STEP-0499 发射侧第一刀）**：`selfhost/codegen.sico` 新增槽位/局部声明计划（`cgs_run_function` / `cgs_flat_hex` / `cgs_record_hex` / `cgs_local_hex`），`selfhost/compiler.sico` 新增 **`--emit-locals-hex`** 驱动模式；guest 推出的局部声明字节与 **Rust backend 实际发射**的组件里的 local declaration section **逐字节相同**（84 hex = 21 组 = 19 个指令槽（16 × i32 + 3 × i64）+ dispatcher + scratch 对）。**对照方式 = 读 oracle 的生产输出**（`compile_script_program` 真正产出的组件 → `wasmparser` 取 core module 导出 `run` 的函数体局部声明分组再编码），比 STEP-0496 的"测试文件内复刻计划生成器"更强。两个 typed 身份（`ERR:E-SH-CG-IR-PLAN` / `ERR:E-SH-CG-IR-FLAT`）覆盖子集外形状。**顺带修正一处规范与实现矛盾**（`script-component-emission-v0.md` §3 原称 `ScriptError` 不可扁平、恒用 WIT 布局 —— 实为可扁平，用模块自己声明的布局 flat `[i32,i32,i32]`；WIT 布局是 §6 结果区布局）。**编号说明**：并行 M23 会话在 `36f0ee9` 占用 STEP-0498，本片让位重编号为 STEP-0499。记录：[STEP-0499](./steps/STEP-0499-m22-w2-s5-slot-plan.md)。**顺带暴露并登记一个 CI 覆盖缺口**：`runner/sico-runner` 是独立 Cargo 工作区（不在根 `Cargo.toml` 的 `members`），根 `cargo fmt --all -- --check` 不覆盖它，而 `tools/run-ci.ps1` 的 11 步**没有** `fmt (runner)` 步骤（唯一的 runner fmt 检查 `validate-step-0245.ps1` 不在 11 步内，CI 工作流又只调 `run-ci.ps1`）⇒ **runner 工作区的 rustfmt 违规能同时通过本机一键 CI 与独立 CI**（本片新测试的两处排版即由此被 0245 抓出并已修好）；**owner 拍板后本片已修该缺口**——`tools/run-ci.ps1` 增加第 12 步 `fmt (runner)`（与既有 `clippy (runner)` 同形），**自本片起独立 CI 内层步数为 12**；M23 两处记录（STEP-0500 §2、出口审计 §2）按**不篡改历史**的方式同步——那两轮历史 run 的 11/11 仍是历史事实、裁决证据不变，后续 run 记 12/12。**独立 CI 裁决已出（GO）**：本片已**提交并推送**（owner 授权）= 提交 `ee2317f` → `github/codex/m22-w1-ci`（fast-forward `0980034..ee2317f`），独立 CI run **39535461745**（run #22，`event: push`，head_sha `ee2317f`）裁决 `status: completed` / **`conclusion: success`**，job `windows-gnu` 内层 **12/12** 步全 PASS ⇒ 本条已登记的环境敏感预算断言在**独立 runner 上通过**（**预算常量与断言均未改动**、不需要重新基线化）。**门 3 仍 NO-GO**：run 体字节发射、37 语料/formatter/全源 canary 阶梯、ADR-0015 `A == B == C` + `.sapp` 链全部未做。

> - **2026-10-21 更新（M22 轨 STEP-0501 run 体发射真值测量）**：把 Rust backend **实际发射**的 `run` 函数体逐字节取出（读 oracle 的**生产输出**，不复刻发射器；oracle 生产代码零改动），**解码成可复刻的发射规则表**并钉住。实测：参考形态 `run` 体 code = **360 hex = 180 B**；体内部**唯一命中**的分界标记 **`41201001`**（`i32.const 32` = 结果区大小 + `call 1` = 分配器）⇒ **指令段 182 hex（91 B）** / **终止符+尾声 178 hex（89 B）**。规则表覆盖 dispatcher 外壳 / 块分派 / `project` / `const_i64` / `construct`（**按 op 的 fields 顺序**）/ `variant`（tag + 载荷拷贝 + **清零未激活臂**，`error` 臂**右对齐**）/ Script 结果区返回 / 尾声；并**分清两套布局**（局部变量的 8 字节 flat 槽 vs 结果区的冻结 WIT 4 字节布局，`result_payload_offset = 8`）。**附带确认一件对门 3 关键的事实**：参考形态的核心模块**无 data 段** ⇒ **run 体是组件唯一的 IR 相关部分** ⇒ run 体一旦 IR 派生且逐字节等同，**整个组件**就能逐字节等同。**新固件钉** `oracle_run_body_emission_table_is_pinned` + 下一片直接可用的 `oracle_run_instruction_segment_hex`。**分解已切好**：STEP-0502 = guest 发射指令段（无组件级依赖）→ STEP-0503 = guest 发射 Script 结果区返回（需五项冻结的组件级事实）→ STEP-0504 = 用派生 run 体替换 STEP-0487 的冻结 run 体 hex。记录：[STEP-0501](./steps/STEP-0501-m22-w2-s5-run-body-truth.md)。**本片只测量与登记，不实现**；**本机验证全绿**（真值钉 ok + 固件 109/109 + 0245/0262/两个前沿探针 + **一键 CI 12/12**）；**独立 CI 裁决已出（GO）**：提交 `a730ac6` → `github/codex/m22-w1-ci`，run **39549599204**（head_sha `a730ac6`）= `conclusion: success`，内层 **12/12** 步全 PASS ⇒ 本片闭合；门 3 仍 NO-GO。

> - **2026-10-21 更新（M22 轨 STEP-0502 run 体指令段发射）**：guest 从摄取的 IR 推出 `run` 体的**指令段**（dispatcher 外壳 + 块分派头 + 块内指令），与 Rust backend **实际发射**的指令段**逐字节相同**（**182 hex = 91 B**，对照读 oracle 的**生产输出**，不是复刻）。`selfhost/codegen.sico` 新增 **28 个函数**（算术 / 十进制 / 编码 / 布局 / 槽位 / 记录 / 发射七组），`selfhost/compiler.sico` 新增 **`--emit-run-instr-hex`** 驱动模式。两个新编码助手：`cgs_sleb_hex`（**有符号** LEB128 ⇒ `64` 编码为 `c000` 而非 `40`）与十进制解析（**至多 10 位**，保证不溢出且落在 i64 正半区）。新固件钉 `sico_compiler_emits_the_run_instruction_segment_byte_exactly` + `sico_compiler_refuses_the_run_instruction_segment_outside_the_subset`（子集外 typed 拒绝）。**支持子集** = `project`（基为已声明 record 的形参）/ `const_i64` / `const_u64` / `construct`（已声明 record）/ `variant ok|error`（tag 取**冻结的 canonical ABI 判别值** ok=0 / error=1）。**槽宽交叉校验（fail-closed）**：guest 用"声明类型"计数而 oracle 用"推断布局" ⇒ 两者不等即 typed 拒绝，**不静默取一侧**。**踩到并修正 4 条 guest 前端真约束 + 2 条自造缺陷**（`record` 是保留关键字不得作形参名；**同函数内 `let` 无块作用域** ⇒ 两个循环体各自 `let` 同名也会撞；`U64.equal` 返回 **Bool** 不可再包一层；"**找不到**"与"**总数**"不能共用 0 哨兵；**布尔标志必须用中性名字 + 明确默认值**）。固件 **111/111** + 前端前沿探针 **18/18** + 计划层前沿探针 **8/8** + 一键 CI **12/12**。**首轮一键 CI 红点已归因**（`prepared_program_reruns_are_isolated_and_survive_a_trap` 的 warm median 预算断言 22.16 ms vs 20 ms —— 失败二进制的源码 `runner/sico-runner/tests/runner.rs` 与 `HEAD` **逐字节相同**，该断言**已在仓库里登记为环境敏感**，单独重跑 9 次 **0 次超预算**）⇒ **不改预算常量、不改该断言**。**已提交并推送**（owner 授权）= `ee71719` → `github/codex/m22-w1-ci`，独立 CI run **39556951856**（run #24，head_sha `ee71719`）= `conclusion: success`，job `windows-gnu` 06:41:12Z → 07:09:29Z、**内层 12/12** 步全 PASS ⇒ **本片闭合**，且该裁决同时确认那处环境敏感断言在**独立 runner 上通过**。**本片只发射指令段**——`run` 体的 Script 结果区返回 + dispatcher 尾声（178 hex）**已由 STEP-0503 闭合**（整段 `run` 体 360 hex 与 backend 实际发射逐字节等同）；门 3 仍 NO-GO。记录：[STEP-0502](./steps/STEP-0502-m22-w2-s5-run-instruction-segment.md)。

> - **2026-10-21 更新（M22 轨 STEP-0503 run 体结果区返回 + dispatcher 尾声）**：guest 从摄取的 IR 推出 `run` 体的 **Script 结果区返回 + dispatcher 尾声**（**178 hex = 89 B**），与 Rust backend **实际发射**的同一段**逐字节相同**；**顺带把整段 run 体打通**——新增的 **`--emit-run-body-hex`** 输出 **360 hex = 180 B**，与 oracle 的整段 `run` 体**逐字节相同**（对照读 oracle 的**生产输出**，不是复刻；oracle 生产代码零改动）。`selfhost/codegen.sico` 新增 **24 个函数**（冻结事实 8 + IR 导航 9 + 交叉校验 1 + 发射 6）。**两类事实分得很清**：**组件级冻结事实由 guest 携带**（结果区 32 B、分配器索引 1、`ScriptOutput` 字段名/顺序/flat 种类/结果区偏移 8-12-16-20-24/flat 槽偏移 0-2-4 —— 与 STEP-0487 携带冻结核心模块段同性质），**IR 派生事实由 guest 重算**（判别值槽 = 变体值首槽；载荷基槽 = 判别值槽+1；`return_area`/`copy_destination` = dispatcher 槽 +1/+2）；**交叉校验 fail-closed**：字段名/顺序/flat 种类/槽数任一与冻结事实不符即 typed 拒绝，**不静默取一侧**。**支持子集** = `run` 单块 + `return` 一个值 + 该值由 `variant ok` 产生 + 载荷由 `construct` 产生 + 字段恰好 3 个且与冻结 `ScriptOutput` 记录逐位一致；**`error` 臂与 oracle 的双载荷（`has_ok && has_error`）形态一律拒绝**（参考形态不触发 ⇒ `ScriptError` 结果区偏移**无实测真值**，不拿源码推导冒充支持）。**踩到并修正 1 条自造缺陷**：把 `call <index>` 写成了「立即数的 LEB」而不是「操作码 + 立即数」⇒ 新纪律：**`cg_leb_hex` 是裸立即数编码器、不是指令编码器**。**顺带纠正 STEP-0501 §4.3 两处表述偏差**（dispatcher 尾声实为 **6 字节**；`i32.store8` 的 memarg 是 **align+offset 两个 LEB** ⇒ `3a 00 00` 是 3 字节），**真值 hex 本身未变**。新固件钉 `sico_compiler_emits_the_run_body_byte_exactly` + `sico_compiler_refuses_the_run_body_outside_the_subset`。固件 **9 + 101 + 1 + 2 = 113/113** + 前端前沿探针 **18/18** + 计划层前沿探针 **8/8** + 一键 CI **12/12**。**本片只覆盖参考形态**（oracle 只接受 Script v0 入口签名，其它形态无法取真值）；**整组件逐字节等同是 STEP-0504 的事**（用派生 run 体替换 STEP-0487 的冻结 run 体 hex —— 切点已找准：`cg_run_body_hex_minimal()` 的冻结常量 = 组数 `15` + 局部声明段 + 360 hex run 体，**两段现均能 IR 派生**）；37 语料/formatter/全源 canary 阶梯 + ADR-0015 `A == B == C` + `.sapp` 全部未做；**已提交并推送**（owner 授权）= `7cf2ece` → `github/codex/m22-w1-ci`（同一次提交带上 STEP-0502 的独立 CI 裁决回填），独立 CI run **39572167889**（run #25，head_sha `7cf2ece`）= `conclusion: success`，job `windows-gnu` 08:49:22Z → 09:11:57Z、job 内 6 步全 success、内层 **12/12** 步全 PASS ⇒ **本片闭合**；**独立 CI 证明的是本片成立，不是门 3 成立**；门 3 仍 NO-GO。记录：[STEP-0503](./steps/STEP-0503-m22-w2-s5-run-body-result-return.md)。

> - **2026-10-21 更新（M22 轨 STEP-0504 派生组件 = 参考形态整组件逐字节等同）**：guest 源码里 STEP-0487 留下的**冻结 run 体常量**（`15` 组数 LEB + 42 B 局部声明 + 180 B code = **223 B**）被**删除**，换成**现算**的 `cg_leb_hex(组数) + cgs_local_hex(ir) + cgs_run_body_hex(ir)`（三段分别来自 STEP-0499 / STEP-0499 / STEP-0502+0503）⇒ **字节不变、来源从「写死」变成「现算」**。`selfhost/codegen.sico`（2624 → 2623 行）删 `cg_run_body_hex_minimal()` 与死代码 `cg_minimal_fixture_source()`，新增 `cg_run_body_hex_from_ir(ir)`，`cg_core_module_hex` / `cg_component_hex` / `component_hex_for_ir` 全部改为**吃 IR**；`selfhost/compiler.sico`（977 → 982 行）的 `--emit-component-hex` 从「逐字节比对冻结 fixture 源码」改为「**词法 → IR → 发射**」，既有 typed 契约（`unsupported codegen source shape`）**未放宽**。**组件字节解剖（实测，从 guest 实际产出的组件解析）**：组件 **981 B**；核心模块 **530 B**（段 {1,3,5,6,7,10}，**无 data 段** ⇒ 与 STEP-0501 §3.2 互证 ⇒ **run 体是唯一的 IR 相关部分**）；code section 4 个函数 = `run` **223 B（IR 派生）** + `alloc` 84 B + `realloc` 72 B + `post` 18 B（后三个**冻结**）。**「发射跟着 IR 走」是字节级差分实测、不是断言**：第二个参考形态 `ECHO_COMPONENT_FIXTURE_SOURCE_EXIT7`（只差 `I64.literal(0)` → `I64.literal(7)`）与参考形态的组件**都**与 oracle `compile_script_program` 的**生产输出逐字节相同**、**都**通过 `wasmparser::Validator`，且两者**必须不同**——实测**只差 1 个字节**：组件字节 **567**（= 核心模块 205 = run 体 75 = run 体 code 32）= `42`（`i64.const` 操作码）后的 **SLEB 立即数**（`00` vs `07`），上下文 `02 21 06 20 03 21 07 42 00` 证明那一位正是源码常量落地的位置。**新增「IR 只能有一个函数」守卫**（`cgj_array_item(ir, functions, 1) != 0` 即拒绝）：guest 携带的**函数段是冻结的**（run/alloc/realloc/post 四个），backend 遇到第二个源函数会**多发一个核心函数**，冻结函数段装不下 ⇒ 若不拒绝 guest 会**静默丢掉**那个函数、产出「看似合法、语义错误」的组件 ⇒ 按 ADR-0016 决策 6 **typed 拒绝**。新固件钉 `sico_codegen_guest_emits_the_derived_component_bytes_byte_exactly` + `sico_codegen_guest_refuses_the_component_emission_outside_the_subset`；STEP-0487 的既有组件钉仍绿；固件 **9 + 103 + 1 + 2 = 115/115**。**诚实收窄**：**本片只覆盖参考形态**（oracle 只接受 Script v0 入口签名）；**组件里仍有 758 B 是冻结骨架**（类型/导入/别名/导出段 + 三个 helper 体）⇒ guest 现在是「**冻结骨架 + IR 派生的 run 体**」，**不是**通用组件发射器，IR 相关字节只占 223/981 ≈ 22.7%；**`error` 臂仍无实测真值**（承自 STEP-0503）⇒ 继续 typed 拒绝；**ADR-0015 的 `A == B == C` 没有被本片闭合**（那需要**三段 runner 执行** A=进程内编译 / B=执行 A / C=执行 B 且三者逐字节等同，本片只提供了「guest 组件 == backend 组件」这一条**内容腿**且仅对参考形态成立）；37 语料/formatter/全源 canary 阶梯 + `.sapp` 链全部未做；门 3 仍 NO-GO。**本机验证电池 11/11 BATTERY_GREEN**（`fmt (runner)` 00:04 / one-key CI **12 步 CI GREEN** 05:08 / 0245 00:56 / 0262 02:17 / 前端前沿探针 **18/18** 02:08 / IR 计划层前沿探针 **8/8** 00:25 / 0124 00:00 / 0131 00:01 / 0156 00:00 / `git diff --check` 00:00 / 行尾审计 00:01）+ 固件 **115/115**（LF 修正后的树上复测同值）。**踩到并修正 2 条自造缺陷**：**(a)** `selfhost/codegen.sico` 的**工作副本整文件是 CRLF**（2623 CRLF / 0 LF，**全仓唯一**；`.gitattributes` 的 `* text=auto eol=lf` 在**入库时**归一化成 LF ⇒ 提交内容不受影响，但本机证据字节 ≠ CI 检出字节）⇒ 字节级 CRLF→LF 转换并**整轮重跑电池**；**(b)** 电池的**行尾审计实测检出 (a) 并返回 1，汇总却仍打印 `BATTERY_GREEN`**（退出码管道缺陷：步骤体用 PowerShell 变量当返回值，`Run-Step` 读的是上一个原生命令的 `$LASTEXITCODE`）⇒ 拆成独立脚本用 `powershell -File` 调用。**已提交并推送**（owner 授权）= `579645b` → `github/codex/m22-w1-ci`（fast-forward `7cf2ece..579645b`），独立 CI run **39585258425**（run #26，head_sha `579645b`）= `conclusion: success`，job `windows-gnu` 10:31:54Z → 10:59:49Z、job 内 6 步全 success、内层 **12/12** 步全 PASS ⇒ **本片闭合**；**独立 CI 证明的是本片成立，不是门 3 成立**。记录：[STEP-0504](./steps/STEP-0504-m22-w2-s5-derived-component.md)。

> - **2026-10-21 更新（M22 轨 STEP-0505 `error` 臂真值测量 = 把 `ScriptError` 结果区偏移从「冻结推导」升级为「实测」）**：Rust backend 对一个返回 `error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "boom"))` 的 Script-profile `run` **真的发射组件**（**939 B**，通过 `wasmparser::Validator`）⇒ **`error` 臂有真值**。**实测**：`ScriptError.code` → **结果区 8**（`i32.store8`，**1 字节**）、`message` → **结果区 12（指针）/ 16（长度）**（`i32.store` align=2）；`error` 臂**结果区返回段 = 59 B（118 hex）**（ok 臂 89 B），尾部仍是 **6 字节 dispatcher 尾声**；`error` 臂**局部声明段 = 17 组 / 18 槽**（17 i32 + 1 i64），ok 臂 21 组 / 22 槽（19 i32 + 3 i64）⇒ **槽位计划随载荷变**。**结构规则差异**：`error` 臂 = 1 个 i32 标量（`code`）+ 1 个 list（`message`），**没有** i64 字段（段里不含 `37 03`），同样**没有**运行时分派 ⇒ **新规则：结果区里的标量 i32 字段用 `i32.store8` 存 1 字节**（**实测**，非推导）。**guest 当前拒绝点已精确定位：不在 codegen，而在 IR 构造阶段**——`--emit-locals-hex` / `--emit-run-body-hex` 返回 `ERR:E-SH-IR-CONSTRUCT-VALUE`；**根因**：Rust 前端把**枚举 case** 降级为 **空载荷的 `variant` op**（`{"op":"variant","data":{"name":"ScriptErrorCode.InvalidInput","payload":[]}}`），而 guest 的 `construct` 字段值只支持 `const_string` / 字段投影 / `I64`·`U64` 字面量 ⇒ **缺「枚举 case 操作数」这一种形状**（guest 的点分分支**会**被走进——`record_named_type` 只校验标识符形态——但 `record_field_kind` **只扫 `record` 声明** ⇒ 对 enum 返回**空串** ⇒ 分支守卫不成立）。新固件钉 `oracle_error_arm_result_area_truth_is_pinned`（全部读自 backend 生产输出）。**诚实收窄**：**本片只测量、不实现**——guest 仍 typed 拒绝、**不支持** `error` 臂；真值只覆盖这一个 fixture；槽位索引是**实测字节事实、不是分配规则**（下一片必须重算槽位计划）；37 语料/formatter/全源 canary 阶梯 + `.sapp` 链全部未做；门 3 仍 NO-GO；**本机验证电池 11/11 BATTERY_GREEN**（mt (runner) 00:01 / one-key CI **12 步 CI GREEN** 05:10 / 0245 00:58（内含固件 **104 passed**）/ 0262 02:13 / 前端前沿探针 02:11 / IR 计划层前沿探针 00:25 / 0124 00:00 / 0131 00:01 / 0156 00:00 / git diff --check 00:00 / 行尾审计 00:01 ⇒ LINE_ENDING_AUDIT_GREEN）；**踩到并修正 1 条自造缺陷**（程序化回填常量破坏了 rustfmt 排版 ⇒ **第一遍电池第一步 mt (runner) 就红了** ⇒ 用 cargo fmt 让 formatter 自己排版 + 复核纯 LF ⇒ 整轮重跑 11/11 绿）。记录：[STEP-0505](./steps/STEP-0505-m22-w2-s5-error-arm-truth.md)。

残余闭合（STEP-0489，2026-10-20）：出口审计登记的 `diagnostics/catalog.json` / `semantic-case-map` 全量协议扩展**已关闭**——8 个已实现未登记的语义码（E2021–E2027、E2031）进目录（41→49），E2024/E2025/E2026 的编译器侧同形对齐（补 `operator`/`rewrite` 参数、统一 match 臂文案），新增实现态增量语料 `diagnostics/implementation-cases/` 与逐字节对拍校验器 `tools/validate-step-0489.ps1`（真实编译器 `sico check --json` 8/8 一致）；冻结 P0 语料与快照零改动；E8xxx（RFC-0001 保留分区）与 E1014–E1016 的登记边界显式化。M23 **整体仍非 GO**：item 3 裸字面量复称缺 owner 凭据的 live-model 语料腿、STEP-0328/0329 独立 CI 裁决为外部门；同一 BOM 类的 Windows PowerShell 5.1 stdin 投递缺陷在本步修复了 0328/0329 两条校验器（改字节精确文件重定向），与 0262 同模式修复同族。

残余闭合（STEP-0490，2026-10-21）：item 3 的**不依赖凭据部分**完成——selfhost 腿在固定提交（2531427，9/9 blob 逐字节一致）上重测：字面量构造调用 2,169 → 3,236，但**密度 3.199 → 3.055/KB**（比较谓词密度 59.671 → 54.166/千行），即显式宽度仪式没有变稠；独立第二套仪表对拍一致（3,236）并给出假设 typed-literal 形的对照（可省 42,042 B = 3.88%）；AI 腿的语料来源（冻结协议 10 个 A0 生成任务）、**进版本库的 DeepSeek 适配器**（M13 同款身份/参数/计费/硬上限，纯标准库，密钥只从环境变量读）、离线 fixture 自测全部就位。**未闭合**：provider 凭据不在本机（M13 的 key 是 2026-09-05 会话内交付、从未落盘）→ 需 owner 提供；owner 复审语料腿待走；D3 决定记录未写（无测量不得改语法）。同时修掉一个真缺陷：`tools/census-m23-ceremony.ps1` 此前硬编码带日期的冻结产物路径，任何重跑都会静默覆盖证据之记录，现加 `-OutputPath` 参数（默认复现契约不变）。

item 3 的 **AI 腿已实跑**（2026-10-21，owner 提供 DeepSeek 凭据）：100 次真实计费调用（M13 同款身份 `deepseek-chat`/temp 0/top_p 1/4 并发），**成本 USD 0.0272**，75,830 in / 6,116 out provider token，0 失败；产出 100 文件 / 22,091 B / 1,190 行 / 560 表达式行（仓库工具口径）/ 350 调用点的语料，**字面量仪式调用 = 0（0.000/KB）**。该 0 是**表面语法属性**而非 AI 代码属性：A0 是 M1 时代保留的对照语法（`not selected; retained control`）、没有可执行编译器、其指南根本没有显式宽度字面量形，100/100 文件被当前前端以 `E1013` 拒绝（冻结提示要求无 `main` 的声明式程序，而当前语言要求显式 `main`）→ **AI 腿与 selfhost 腿不可比**，既不能佐证也不能否证 3.055/KB。实测类型事实把问题收窄：`Int` 位置裸字面量**已合法**（`return 0` 通过），`I64` 位置裸字面量被 `E2002` 拒绝（`Int`/`I64` 无隐式转换）→ 真正待决的问题是"是否给 `I64`/`U64` 一个免显式构造子的上下文推断宽度字面量"。另：temp 0 下 100 次调用只产出 **14 份逐字节不同的原始输出 = 11 份不同程序**（provider 近确定性：10 个任务里 9 个只产出 1 个程序，出现 2 个变体的 4 个任务**只差一个尾部换行**；只有 `GEN-A0-TASK-002` 真的不同），语料的统计价值有上限，不得当作 100 个独立样本。证据：[`ai-eval-item3-live-model-2026-10-21.md`](./reports/ai-eval-item3-live-model-2026-10-21.md)。

**item 3 闭合**（STEP-0498，2026-10-21）：owner 复审语料通过 → 按原样**冻结入库**（[`ai-eval/runs/item3-2026-10-21/`](../ai-eval/runs/item3-2026-10-21/)，100 文件 + manifest + run 文件 + 逐文件 SHA-256；`ai-eval/runs/README.md` 的"真实模型原始输出不入库"默认策略由此开**显式例外**，审计步骤 = owner 本次复审决定，理由：仓库内唯一 AI 生成 Sico 语料、体量可控、逐文件哈希可核、且 D3 决定记录以它为对象）；**D3 决定记录写入 [`RFC-0046` §3](./rfc/RFC-0046-language-v1-batch2-for-loops-error-propagation-list-elements-v0.md) = D3 stands，不改语法**（记录 selfhost 测量、AI 腿负结果及其成因、`Int`/`I64` 类型事实；真正待决的问题收窄为"免显式构造子的 `I64`/`U64` 上下文推断宽度字面量"，**本片不开 RFC**，未来任何 typed-literal RFC 仍须带完整 RFC-0033 证据与其自身实测消费者）。本片**未改任何语法/语义/IR/codegen/运行时代码**。M23 出口审计的三项残余：#1（item 3 owner 语料）**已闭合**、#3（诊断协议全量扩展）已于 STEP-0489 闭合、#2（STEP-0328/0329 独立 CI 裁决）——CI 恢复可达后已跑三轮，前两轮（39454624507 / 39457030463）红在**同一处**且根因已确定性归因为 M22 轨 `MEMORY_PAGES`(33792 页) vs 宿主上限(32768 页)常量错配（[归因报告](./reports/ci-arena-ceiling-attribution-2026-10-21.md)，本机以仓库固定 wasmtime 逐字节复现 + 5 组反证），M22 轨已由 STEP-0497 修复并推分支，第三轮 run（`39524849306`，SHA `7e5ad3c`）结论待取 —— **M23 整体裁决不在本片作出**，须按出口审计七门口径逐门复审。

关闭 RFC-0044/0045/0046 已实测但未移除的语言表面摩擦，逐项走 RFC-0033 证据门（显式反糖、source-map 身份、格式化幂等、typed 诊断）：中缀比较/逻辑运算符（最小封闭算符集由 RFC 决定；实测消费者 = selfhost 源码本身的仪式密度）、表达式位置条件（`let x = if/match …`，记录在案的最大结构性冗余税）、裸字面量复称（按 RFC-0046 D3 记录的复测政策，先测后议、不改语法不做承诺）、`text.chars`（RFC-0046 §2 排队项，按消费者证据决定）。

进入条件：实现前须明确 Route A（M22 S7 GO）或 Route B（M22 R3 止损宣告），并逐项接受 RFC、冻结实测消费者证据；盘点和合同起草不等待这两个实现门。

退出条件：每个接受项 e2e byte-exact 语料（含 limit+1 typed 拒绝）；格式化幂等 + 冻结快照 append-only；支持矩阵行与校验器扩展、未声明 check/build/run 缺口保持为零；稳定诊断码与行动提示扩展；self-host 前端 re-baseline 登记（消费新表面或声明不相交子集）；M0–M22 回归绿 + 显式出口审计。AI 噪音下降主张只能来自 owner 凭据的 live-model 重测。

执行计划：[`M23 Language v1 batch 3 — expression ergonomics`](./plans/M23-language-v1-batch-3.md)。

## M24: Vision closure and GUI application pilot（in-progress; core scope = native UI library mechanism）

状态：**executing / §3 audit = NO-GO on this host**（2026-09-30，详见 [`STEP-0333`](./steps/STEP-0333-m24-exit-audit.md)）。前置合同已由 STEP-0330 owner 复裁决全部接受（[`RFC-0050`](./rfc/RFC-0050-image-codec-jpeg-png-v0.md)+A1、[`RFC-0051`](./rfc/RFC-0051-model-provenance-manifest-v0.md)、[`RFC-0052`](./rfc/RFC-0052-native-ui-source-binding-v0.md)+A1、[`ADR-0018`](./adr/ADR-0018-native-renderer-fluent-subset-v0.md) + 新增 [`ADR-0019`](./adr/ADR-0019-rust-compiled-package-core-production-v0.md)）。逐门裁决：**gate 2 加速器=具名外部门**（无具名硬件，reference-only 不翻）；**#2 PNG codec ✓**（STEP-0331，digest-pinned Rust core，runner 5/5）；**#5 `ui@1` 绑定 + 默认拒绝授权 ✓ 含 end-to-end runtime-verified**（STEP-0332，`tests/ui_authority.rs` 2/2；受权真实渲染帧仍 gated on #4）；**gate 4 model provenance=未达但本机唯一可离线推进项**（fixture model 路线不需硬件/JPEG/Direct2D/record；**STEP-0334 已落 `sico.m17.provenance.v0` 封闭 schema + 载入校验原语（`sico-package::provenance`，10/10 单测），gate 仍未达**——余 budget/cancel 的 runner 接线 + 一份冻结 fixture model 载荷）；**gate 3 roster=#E8017 合同门阻挡**（record 返回类型不在已接受包接口值集，须 owner 裁决 region 编码，见 STEP-0330 §8）；**#3 JPEG / #4 Direct2D=具名外部门**（离线无 JPEG crate / 无 Direct2D 绑定）；**gate 5 GUI 转换器随 #3/#4/roster 延期 NO-GO**。⇒ **M24 本机不翻 full GO**；不替代、不静默改合同。M17 gate 2/4/roster 分别裁决，M17 整体保持 NO-GO。

2026-10-21 增补（[STEP-0338](./steps/STEP-0338-m24-native-ui-fluent-d2d-renderer.md)）：**#4 Direct2D 的「本机不可用」前提已被实测推翻**——`windows-sys` 0.52/0.61 根本不含 Direct2D/DirectWrite（须用完整 `windows` crate），且须钉在 **0.52**（0.62 走 `raw-dylib` → 需 `dlltool` → 本机无 binutils；0.52 走已缓存的预编译合并 import lib `libwindows.0.52.0.a`）⇒ 零新增工具链可编译链接并出真实像素。据此交付 `crates/sico-ui-renderer-d2d`：**冻结 Fluent token 表**（`fluent-subset-v0`）+ 离屏确定性帧语料（4 场景 SHA-256 钉死、跨进程一致、5/5 绿）。证据级别 = **internal-fixture / runtime-verified renderer-frame**；**不翻任何 §3 gate**：本片只是渲染器核心，**OS 窗口壳 + 事件泵 + runner 侧 `ui@1` 接线未做** ⇒ 此刻**无 guest 可见 UI 能力**；帧哈希为**证据主机局部**；**M24 overall 本机仍 NO-GO**（#3 JPEG 仍具名外部门、gate 1 加速器仍需具名硬件、gate 4 余「预算运行期强制+取消」、gate 5 转换器待收口）。

2026-11-29 增补：**上文 2026-10-21 增补中的「OS 窗口壳 + 事件泵 + runner 侧 `ui@1` 接线未做 ⇒ 此刻无 guest 可见 UI 能力」已被实现推翻**——窗口壳 + 事件泵由 [STEP-0577](./steps/STEP-0577-m24-window-shell-event-pump.md) 落地、runner 侧 `ui@1` 接线由 [STEP-0581](./steps/STEP-0581-m24-runner-ui-d2d-backend-wiring.md) 落地（`crates/sico-ui-renderer-d2d/src/shell/win.rs`、`events.rs`；`runner/sico-runner/src/ui.rs` 的 `D2dUiRenderer`）。同日实跑 runner 五个 UI e2e（`ui_guest_visible`/`ui_frame_determinism`/`ui_click_routing`/`ui_authority`/`ui_source`）= **24 passed / 0 failed**，打的是生产后端 `WindowedUiBackend`（真 OS 窗口 + Direct2D），`--nocapture` 下无 `ENV_LIMIT` 降级标记。同批补做两项：**① §3 gate 5 的 G6 已达成**——`runner/sico-runner/tests/ui_source.rs` 新增 `real_backend` 模块，以真实源码编译出的 Component × 真实 OS 窗口运行（`clean-room-consumer` 证据，此前真窗口只喂手编组件、真源码只喂 `ScriptedUi`）；**② 悬空消费者已解耦**——`案例项目/gui-converter/`（PRJ-0001）的源仍调 `sico.bytes.le_u64`，而该 intrinsic 的 [RFC-0057](./rfc/RFC-0057-language-v1-batch5-bytes-to-u64-and-i64-cast.md) 已于 2026-11-20 由 owner 裁 `withdrawn`，改写源为 RFC-0057 之前的 **I64 视图手工组装**形态（`sico.bytes.at` + `I64.shl`/`I64.bit_or`）后 `sico build` exit 0 且 `g6_converter_pilot` 回到 **13/13 绿**；代价是重编码写盘 3 条测试退回 [STEP-0635](./steps/STEP-0635-m24-g6-converter-pilot-png-only.md) §4 登记的 blocked（re-encode 仍为 typed refusal），相对 RFC-0057 状态为**能力回退**。⇒ **§3 gate 5 仍不翻 GO**（owner 2026-11-29 裁决：G3 诚实降级、G4 仅 `click` 达成而 `select` 为合同缺口、门 3/6/7 未满足）；**M24 overall 本机仍 NO-GO**；另可执行宿主入口（`sico-app run` / `sico-desktop-host open`）仍未接 `with_ui_backend`，故「双击弹出真实窗口」仍不可能。

2026-12-14 里程碑拆分（[STEP-0713](./steps/STEP-0713-m24-double-click-ui-chain.md) / [STEP-0716](./steps/STEP-0716-prism-v1-tokens-refreeze.md) / [STEP-0718](./steps/STEP-0718-move-gui-project-to-prism.md)）：**M24 重定 = sico 侧的 UI 基础能力**（渲染器 + 图像引擎 + `ui@1` provider）；GUI 项目（设计系统、参考应用、galaxy 演示、参考帧）归 **Sico Prism（M26）**，GUI 转换器（`PRJ-0001`）不再属于本里程碑试点。本里程碑内推进：**① 双击 UI 链路已接通**（[STEP-0713](./steps/STEP-0713-m24-double-click-ui-chain.md)：`script.ui` → `sico-runner --grant-ui`，`SCRIPT_UI_CAPABILITY` 精确映射唯一 `sico:script/ui@1.0.0` import、能力集改从 import 推导、`authorize` 默认拒绝；`-Scope ui` VERIFY_OK 219.5s），**但门 5 真双击证据仍欠**（仍以假 runner 夹具验证）；**② 渲染器令牌集重冻**（[STEP-0716](./steps/STEP-0716-prism-v1-tokens-refreeze.md)：`fluent-subset-v0` → `prism-v1`，布局/命中/帧语料 + runner G5 证据本机重冻，不构成 Prism v1 GO，证据主机 CI `windows-2025` → 本机待 owner 追认）；**③ 转换器参考应用已迁至 Prism**（[STEP-0718](./steps/STEP-0718-move-gui-project-to-prism.md)：逐字节迁至 `Sico Prism/apps/converter/`，`SICO_PRISM_APP_DIR` 跨仓库耦合显式且大声失败），M24 GUI-pilot 退出证据改由 Prism 持有。**未翻任何 §3 gate、M24 overall 本机仍 NO-GO**。

本里程碑承载 M17 视觉收口与重定后的应用试点。

进入条件：M16 GO ✓；M17 gate 1 GO ✓；M18 组合 4/5 ✓（组合项 4 即登记的 NO-GO，目标已重定为 GUI 格式转换器）；逐包/逐 gate RFC 先接受再实现（含格式转换器 codec 合同 RFC）；试点作为本地应用在用户授权下运行，文件访问经既有文件能力 + 用户选定路径组合，不消费 capture/input 授权。

退出条件：M17 gate 2 需具名硬件/provider 的真实对照与隔离证据，reference-only 不翻 GO；gate 4/roster 逐项验收。Sico 原生 UI 库按 RFC→ADR→真实渲染语料验收，Windows GUI 转换器 JPEG↔PNG 双向冻结语料 byte-stable、§8.5 fail-closed 全绿；M18 组合项 4 在转换器 GO 后独立增补审计。M24 审计回归覆盖 M0–M22 和审计时已落地的 M23 变更；M25 统一重跑 M0–M24。

执行计划：[`M24 Vision closure and GUI application pilot`](./plans/M24-vision-closure-gui-application-pilot.md)。本里程碑不提供验证码/认证/反作弊绕过、隐藏监控、全桌面捕获或凭据/进程控制；macOS/Linux/Android 不产生无原生证据的声明。

> 治理重分类（owner 2026-11-19）：本里程碑的 **GUI 格式转换器试点** 与 **M17 视觉收口** 属**外部项目**（`sico案例程序/` + `PRJ-xxxx`，仓库外），不进里程碑门；里程碑核心部分 = 原生 UI 库机制（ADR-0018/RFC-0052）与验证。M17 vision 包同归外部。

## M25: Release v1.0 — platform breadth, completion audit and product exit（planned; 2026-09-17）

状态：`planned / owner session directive（2026-09-17）；no step numbers reserved yet`

以 AGENT_GOAL §13 为准发布版本化 v1.0 产品结论：语言 v1 freeze（batch 1–3 纳入版本化发布：规范/语料/诊断/格式化互洽 + 迁移说明）；§13 逐项审计以 M21–M24 全证据链重发（每项 GO 或显式 deferred + 外部门名称）；M19 残余 gate 在输入允许处收口（全范围签名安装演练、registry 对 v1.0 bundle 的发布演练——公网 rollout 仍 owner 门控，不作声明）；平台广度按 owner 实际提供的 runner 声明（无 runner 处 contract-verified；Android 按 M20 两路出口记录）；v1.0 release bundle 经 M19 管线可复现（两次独立构建字节相同）。

进入条件：M23/M24/M22 裁决均显式，可据此启动审计；v1.0 发布 GO 另要求 M23 第三批 GO、M24 原生 UI 库机制 GO、M19 release-candidate CI/签名演练绿（GUI 格式转换器已外移为外部项目，非发布门）。M22 止损仅作 NO-GO 登记，不能冒充自举 GO；外部输入缺失逐项命名。

退出条件：分别发布 v1.0 release GO/NO-GO 与 project §13 completion GO/NO-GO。M23 或 M24 原生 UI 库机制未通过则发布 NO-GO（GUI 格式转换器已外移为外部项目，非发布门）；语言 v1 freeze、可复现签名 bundle、干净 Windows install/run/upgrade/uninstall、平台矩阵、M0–M24 一命令回归和文档审计均须有证据。§13 任一项未达时项目完成 NO-GO，外部延期不转换为 complete。

执行计划：[`M25 Release v1.0 — platform breadth, completion audit and product exit`](./plans/M25-release-v1-completion.md)。

## M26: PDF document processing（external project / PRJ-xxxx）

状态：`planned / owner directive（2026-09-24「确认，要使用sico原生UI库」+「如果原生UI库不完善那就完善M24」，STEP-0263 登记）；no step numbers reserved yet`

2026-12-14 里程碑拆分（[STEP-0718](./steps/STEP-0718-move-gui-project-to-prism.md)）：**M26 重定 = Sico Prism v1（设计系统、参考应用、galaxy 演示、参考帧）+ PDF 文档处理**。Sico Prism 为本仓库 GUI 项目，转换器参考应用已由 [STEP-0718](./steps/STEP-0718-move-gui-project-to-prism.md) 逐字节迁至 `Sico Prism/apps/converter/`（`SICO_PRISM_APP_DIR` 跨仓库耦合显式且大声失败），M24 GUI-pilot 退出证据改由 Prism 持有；[STEP-0716](./steps/STEP-0716-prism-v1-tokens-refreeze.md)（渲染器令牌集 `prism-v1` 重冻）与 [STEP-0717](./steps/STEP-0717-m6-image-preview-aspect-fit-and-rounded-clip.md)（M6 图像引擎 image-preview 等比缩放 + 圆角裁剪 + 空状态）为 Prism v1 相邻能力片，**均不构成 Prism v1 GO**（证据主机 CI → 本机待 owner 追认）。PDF 仍为既有外部项（[`RFC-0053`](./rfc/RFC-0053-pdf-structural-reading-v0.md)/[`RFC-0054`](./rfc/RFC-0054-pdf-limits-refusals-writer-v0.md) draft），进入仍以 M25 v1.0 release GO 为前提；本里程碑当前无实现 STEP。

以 versioned package（RFC-0043 roster 模式）提供 PDF 结构化阅读（对象模型、xref table/stream、对象流、页树、元数据、页面几何、内容流原始访问）、合并（页树嫁接、对象重编号、xref 重建、字节稳定输出）与旋转（`/Rotate` 90° 步进读写、继承解析）。GUI 试点为以 Sico 语言原生界面库（M24 计划 §8.6.1，WinUI 3-like Fluent）编写的 PDF 工具应用：文件打开/保存对话框、页列表/元数据视图、旋转与合并操作，authority 沿用 M24 格式转换器先例（本地应用 + 用户选定路径 + 既有文件能力）。纯能力里程碑：不进核心语言语义，不新增宿主 authority，标准库/包助手只收窄不扩权。

进入条件：M25 v1.0 release GO 后才开始 PDF 包或 GUI 实现；盘点与 RFC 起草可先行——STEP-0290（卡 26-A）已完成盘点（[`m26-inventory-2026-09-25.json`](./reports/m26-inventory-2026-09-25.json)）并起草 [`RFC-0053`](./rfc/RFC-0053-pdf-structural-reading-v0.md)/[`RFC-0054`](./rfc/RFC-0054-pdf-limits-refusals-writer-v0.md)（draft，待 owner 接受）。M14 GO ✓、M7 versioned binary 边界 ✓；PDF 数据及限额/拒绝 RFC 先接受；GUI 须等 M24 原生 UI 库合同（RFC-0052+ADR-0018）与真实渲染证据；按合同→结构阅读子集→xref stream/object stream/incremental-update 扩展→合并/旋转→原生 GUI 分片；M25 后的 UI 增补以新版本和 v1.0 快照兼容性语料承载。

退出条件：完整阅读/合并/旋转子集的冻结语料 byte-exact/byte-stable 与恶意输入 typed 拒绝；Windows 原生 GUI 构建运行且帧语料确定性；经 M7 安装的消费者不改 compiler/Runtime；M0–M25 回归绿 + 显式审计。各阶段局部 GO 不等于 M26 整体 GO。

执行计划：[`M26 PDF document processing`](./plans/M26-pdf-document-processing.md)。

> 治理重分类（owner 2026-11-19）：M26 为**外部项目**（`sico案例程序/` + `PRJ-xxxx`，仓库外），不进里程碑序列；其进入仍以 M25 v1.0 release GO 为前提。

## M27: Harness-AI script and orchestration profile（planned; 2026-12-14）

状态：`planned / owner directive（2026-12-14「做计划写入里程碑，让它成为harness-ai第一语言选择」）；no step numbers reserved yet`

核心语言/Runtime/Host 能力轨（不阻塞 M25 v1.0 发布门），目标是让 Sico 成为 **AI 编写与运行的 Harness（构建/验证编排、仓库静态审计、日志与数据管道、受控工具插件）第一语言选择**，在不破坏默认拒绝与确定性红线的前提下，替代日常 `.ps1` / `.py` / `.mjs` 胶水脚本。主要交付：

- **H0 合同与威胁模型**：Harness 隔离与进程组回收 ADR，`sico:script/fs-dir@1`、`sico:script/process@1`、`sico:script/env@1` 与 Harness 标准库 RFC；
- **H1 受限目录与大文件流式 I/O（`fs-dir@1`）**：受权根目录内 `read-dir`/`stat`/`mkdir-all`/`remove-file`/`rename`/有界递归遍历、符号链接逃逸拒绝，以及复用 M9 `streams` 的 > 8 MiB 流式文件读写；
- **H2 无 Shell 白名单子进程与环境隔离（`process@1`、`env@1`）**：`--allow-exec <alias>=<path>` + 类型化 `argv`（严禁 `cmd /c` / `powershell -Command` / `sh -c`）+ 受权 `cwd` + 白名单 `--allow-env` + Windows Job Object / 进程组超时与取消回收；
- **H3 Harness 标准库与一命令 AI DX**：纯计算包 `sico/json`、`sico/path-glob`、`sico/regex-lite`（线性时间防 ReDoS）、`sico/digest-diff`，`sico run --profile harness` 内容哈希缓存直跑，以及 `sico-mcp-server` 闭环集成；
- **H4 仓库狗粮替换**：用 Sico 重写 `tools/` 三类真实脚本（Python 静态扫描、PowerShell 合同校验器、PowerShell 多步验证编排），与既有脚本逐项对拍；
- **H5 Harness-AI 对比评测与出口审计**：离线确定性评分语料与 Sico vs PowerShell vs Python 对比协议（live-model 跑分保持 owner 凭据门控）。

进入条件：M8–M12 与 M14/M21/M23 均已 GO ✓；实现前须先接受 H0 威胁模型 ADR 与对应 WIT/stdlib RFC；不得影响或推迟 M25 v1.0 发布门。

退出条件：安全/越权/limit+1/ReDoS/进程树清理语料全绿；标准库与 `sico run --profile harness` 预算达标；三类 `tools/` 狗粮脚本 100% 结论对拍；离线 AI-Harness 评测套件通过；编译器核零 OS/宿主依赖泄漏；`core`/`runner`/`docs` 全量回归绿并发布 M27 出口审计。

执行计划：[`M27 Harness-AI script and orchestration profile`](./plans/M27-harness-ai-script-orchestration.md)。

## M28: Native UI interaction, motion engine and extended controls（planned; 2026-12-14）

状态：`planned / owner directive（2026-12-14「补充里程碑文档」）；no step numbers reserved yet`

核心原生 UI 机制演进轨（不阻塞 M25 v1.0 发布门；`sico` 基座保持独立，不反向依赖 `Sico_Prism`）。定位：把 M24 的最小确定性原生 UI 底座升级为具备真实桌面交互手感、可开关呈现层动效与完备基础控件的原生 UI 引擎，`Sico_Prism` 仅消费其能力并定义设计规范参数与上层应用。主要交付：

- **U0 合同与架构冻结**：呈现层可开关动效与交互窗口模式 ADR，非忙等事件等待与下拉框弹出 RFC，组件显式角色/焦点/禁用态与扩展控件原语（`ui@1.1` / `ui@2`）RFC；
- **U1 交互手感与动效 v0**：非忙等事件等待（消除空转烧 fuel/CPU）、交互窗口可见性（含 `.sapp` 双击弹出）、按钮/下拉框 hover/pressed 状态与 120ms 缓出过渡、下拉框弹出浮层与 `ui_event.select` 派发；
- **U2 语义角色与键盘无障碍**：显式主/次按钮角色、禁用态、Tab 焦点顺序与 2px 焦点环、系统减少动态效果（`SPI_GETCLIENTAREAANIMATION`）退化；
- **U3 高频基础控件原语**：`text_input`、`checkbox`/`toggle`、`slider`、`card`/`divider`、`scroll`、`tabs`，全部附确定性布局/命中/帧语料与 `limit+1` 负向测试；
- **U4 预算实测与出口审计**：空等 CPU < 1%、无句柄/内存泄漏、离线确定性帧零时钟依赖、全量回归与出口审计。

进入条件：M24 基座渲染器与 `verify.ps1 -Scope ui` 绿 ✓；`sico` 与 `Sico_Prism` 单向基座解耦完成 ✓；实现前须先接受 U0 ADR/RFC；不得影响或推迟 M25 v1.0 发布门。

退出条件：交互/动效/无障碍/扩展控件全部通过真实 Windows x64 窗口与离线确定性语料测试，零未处理 Win32 错误与资源泄漏，模块边界与 `ui`/`runner`/`core`/`docs` 全量绿，并发布 M28 出口审计。

执行计划：[`M28 Native UI interaction, motion engine and extended controls`](./plans/M28-native-ui-interaction-motion-controls.md)。

### M14–M26 dependency shape

```text
M12 full GO + M13 closure
          |
          v
M14 application-ready language
   /             |               \
  v              v                v
M15 Web/UI   M24 native UI     M16 Native Automation
             library mechanism
                 |
Core contract optimization ──┤  (RFC-0029 4 MiB growable memory, binary IR v1, governance)
M19–M21 engineering/DX ──────┤
M23 language v1 batch 3 ─────┤
language v1 batch 4 ─────────┤  (RFC-0056 Option + variant match)
                             v
              M25 v1.0 release verdict
              + separate project §13 verdict

Parallel / post-v1.0 language self-host track (decoupled from M25 release gate, 2026-11-28):
M22 compiler self-host (semantic parity + wasmparser + E2E + self-host fixed point B == C)

Parallel / post-v1.0 core host-capability tracks (decoupled from M25 release gate, 2026-12-14):
M27 Harness-AI script & orchestration profile (fs-dir@1 + process@1 + env@1 + harness stdlib + tools/ dogfooding)
M28 Native UI interaction, motion engine & extended controls (non-spinning wait + 120ms–180ms toggleable motion + roles/focus/disabled + text_input/toggle/slider/card/scroll/tabs)

External projects (PRJ-xxxx; not M25 release gates):
M17 vision packages / M18 applications / M26 Sico Prism v1 (GUI converter) / M26 PDF tools
```

2026-11-19 与 2026-11-28 owner 裁决：① M17 vision 包、M18/M24 GUI 转换器与 M26 PDF 工具移出里程碑发布链，改由独立 `PRJ-xxxx` 项目承载；② M24 原生 UI 库机制直属 M14/M15 之下（与 M16 自动化权限隔离、无依赖）；③ M25 v1.0 发布 GO 依赖语言核心（M23 语言批、M24 原生 UI 库机制、Core contract optimization / batch 4）与 M19 发布工程，**不再被 M22 自举阻塞**；M22 作为并行/后置自举轨推进。 2026-12-14 增补：M24 重定为 sico 侧 UI 基础能力；GUI 项目（设计系统、参考应用、galaxy 演示、参考帧）归 Sico Prism（M26），转换器参考应用已由 STEP-0718 迁至 `Sico Prism/apps/converter/`（外部 PRJ，非发布门）。

## Immediate active execution chain

```text
Core contract optimization (RFC-0029 growable memory + binary IR v1 landed, 2026-11-28)
  → language v1 batch 4 (RFC-0056 Option + variant match for ui@1 poll_event)
  → M24 native UI library mechanism exit audit (Direct2D persistent context + window shell + ui@1)
  → M23 language v1 batch 3 closure
  → M25 v1.0 release verdict (+ separate §13 completion verdict)
  → (parallel / post-v1.0) M22 compiler self-host closure over stable v1.0 + binary IR v1
  → (parallel / post-v1.0) M27 Harness-AI script & orchestration profile (H0 contracts → H1 fs-dir → H2 process/env → H3 stdlib/DX → H4 tools/ dogfooding → H5 AI benchmark & audit)
  → (parallel / post-v1.0) M28 Native UI interaction, motion engine & extended controls (U0 contracts → U1 wait/hover/motion/dropdown → U2 roles/focus/disabled → U3 extended controls → U4 audit)
```

> M0–M4 历史 STEP-0001–0038 执行链已归档于 [`docs/steps/README.md`](./steps/README.md)。
### Historical M0 execution sequence

| Step | 目标 | 关键退出证据 |
|---|---|---|
| STEP-0008 | `Int`/Decimal 表示原型 | Rust 实测运算、序列化、限额与 WIT 边界报告 |
| STEP-0009 | resource/async/WIT 映射原型 | affine move/drop、Future/Task/Stream 与 Component 映射证据 |
| STEP-0010 | 最小 Component host-call 链路 | 真实构建、加载、WIT 调用和确定性重跑 |
| STEP-0011 | Runtime 桌面/Android 对比 | 桌面实测、官方资料和可审计选择/保留项 |
| STEP-0012 | 补齐语法证据 | 54-case 静态指标、36 mutation、96-task 离线协议；真实 AI runs 等待外部授权且不得虚构 |
| STEP-0013 | 语法决定 | 接受、合并或淘汰 A0/B/C，并用 RFC 固定理由 |
| STEP-0014 | M0 退出审计 | 全部门槛、残余风险和进入 M1 的明确结论 |
