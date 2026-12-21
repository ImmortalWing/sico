# STEP-0761 — 证据：M27 gate 4 闭门记录（合并后证据，STEP-0761）

日期：2026-12-22。任务：M103（worktree `wt-103`，分支
`feat/gate4close-record-gate-4-closure-from-th`，base `dev`）。本步在依赖任务
M96（STEP-0753，RFC-0063 四包接线）、M97（STEP-0754，MCP harness 工具）、
M99（STEP-0757，`-Scope core` 自满足 runner 前置）、M98（STEP-0755，文档残留）与
M95（gate 4 拆分纠正，`05d48fc` / `a38f5ee`，无 STEP 记录）在本步启动时均已合入
`dev`，本步从合并后的真实证据记录 M27 exit gate 4 的闭门。闭门由 tower 按本证据与
测试结果作出；本步不自行改门
的**裁决**，只记录裁决所依据的证据、命令与真实输出。

范围：`docs/STATUS.md`、`docs/plans/M27-harness-ai-script-orchestration.md`、
`docs/handoff-current.md`、`docs/reports/m27-m25-closure-audit-v1.md`、
`docs/evidence/m27/`（本证据）。`docs/evidence/m27/step-0762-*`（M105 所有）**未触碰**。

---

## 1. 合并后基线（测量 tip）

本步所有「已合并」git 事实在**撰写时（2026-12-22，round 1）**的 `dev` 头
**`55b0e8b`** 上测得（当时 `git merge-base dev HEAD` = `55b0e8b`）。`dev` 头随后续
合入移动（`merge-base` 随每次 rebase 移动），故本证据内一切 git 事实均标注该测量
tip，不作「当前」未标注断言；本文件不记录 `merge-base`/`git log dev` 的**实时查询
结果**。

合并状态（撰写时 `git log --oneline -40 dev` 于 tip `55b0e8b` 上的输出）：

- **M95（gate 4 拆分纠正）**：`05d48fc` Merge branch `feat/gate4split-correct-the-overclaimed-gate`（`a38f5ee` docs(m27): correct overclaimed gate 4 closure into measured 4a/4b/4c）。
- **M96（RFC-0063 四包接线，4a）**：`5b683e9` Merge branch `feat/stdlibpackages-wire-the-four-rfc-0063-pa`（`1225808` feat(m27): wire the four RFC-0063 stdlib packages as consumers）。
- **M97（MCP harness 工具，4c）**：`257a4d2` Merge branch `feat/mcpharness-expose-harness-check-and-run`（`7ac7612` expose harness check/run、`ebd8fd9` r1 空授权/诊断/非空跑、`5010d65` r2 dry_run + 保留设备名）。
- **M99（`-Scope core` runner 前置）**：`9defc0f` Merge branch `feat/verifycore-build-the-runner-prerequisite`（`3471ff9`、`d8b43fb`）。
- **M98（文档残留）**：`55b0e8b` Merge branch `feat/docsresidual-clear-the-three-recorded-lo`。

## 2. 需要验证的事实

本步按指令逐项**自行验证**以下事实（命令 + 退出码 + 观察输出见 §3）：

- **(a)** `crates/sico-mcp-server/src/lib.rs` 的 `TOOL_NAMES` 实际集合；
- **(b)** 包消费方测试在本机 MSVC runner workspace 通过；
- **(c)** `-Scope core` 在测量 tip `55b0e8b`（撰写时 `dev` 头）通过（自满足 runner 前置）；
- **(d)** `-Scope docs` 在测量 tip `55b0e8b`（撰写时 `dev` 头）通过；
- **(e)** `-Scope runner` 在本机实际运行范围（如实陈述，不冒充全量）；
- **(f)** warm-cache 数值：**引用** M90 决策与 STEP-0747 survey，**不重新测量**。

## 3. 验证命令与结果

运行环境：Windows 主机。根 workspace 由 `rust-toolchain.toml` 钉
`channel = "1.100.0"`（无 host 后缀；`components = ["clippy","rustfmt"]`），本步
cargo 命令未设 `RUSTUP_TOOLCHAIN` 覆盖，故在该 Windows 主机上解析到默认 host 的
**MSVC `1.100.0-x86_64-pc-windows-msvc`**。§3b（4a 包消费方）与 §3b'（4c MCP 集成）
的 cargo 命令因此均在 **MSVC** 下运行；GNU `*-x86_64-pc-windows-gnu` 在本机不可
构建——`ring`（`sico-http-provider`/`wasmtime` 的 cc-rs 构建）缺
`gcc.exe`/`dlltool.exe` 而失败，按 STEP-0745/0753 既有裁决用 MSVC
（`runner/sico-runner/` 为独立 workspace，同样用 MSVC；AGENTS.md 的根 workspace
GNU 配置不适用于本步——本步未设 `RUSTUP_TOOLCHAIN`，且 GNU 在此不可构建）。
`CARGO_TARGET_DIR` 指向 `C:/sico-build/`（D: 空间受限，mission note 允许）。
**`-Scope docs`（§3d）不调用 cargo**（仅文档/契约守卫，见 `tools/verify.ps1` 的
`docs` 分支），不受工具链影响。

### (a) TOOL_NAMES 实际集合

`crates/sico-mcp-server/src/lib.rs:34-41`：

```rust
pub const TOOL_NAMES: [&str; 6] = [
    "inspect",
    "validate_fix",
    "plan_execution",
    "summarize_execution",
    "harness_check",
    "harness_run",
];
```

**实际集合 = 6 个工具**：四个既有 `sico.ai-tool.v0` 工具（`inspect`/`validate_fix`/
`plan_execution`/`summarize_execution`）**加上** `harness_check` 与 `harness_run`。
计划 Phase H3 措辞（§Phase H3「…author, check, dry-run, and execute…」）与 gate 4c
旧文本（「TOOL_NAMES 仍恰为 four，无 harness 工具」）均已按此**更正**（见 §5 文档
改动清单）。`harness_check` 的工具描述（`lib.rs:560-562`）：
「Syntax + static-semantics check of an inline Sico harness script; nothing is
executed. A clean check does not imply the script is executable under the harness
profile — use harness_run with dry_run for that gate.」；`harness_run`
（`lib.rs:563-565`）：「Execute an inline Sico harness script under the harness
profile with explicit grants and return the sico.run.summary.v0 summary; compiler
diagnostics are returned when the script does not compile. With dry_run, compiles
under the harness profile and returns without executing.」

### (b) 包消费方测试（gate 4a 执行证据）

命令（runner 独立 workspace，MSVC；`CARGO_TARGET_DIR=C:/sico-build/wt-103-runner`）：

```
cargo test --manifest-path runner/sico-runner/Cargo.toml --test harness_stdlib_packages_consumer
```

**EXIT 0**（`Finished test profile in 3m50s`；运行
`harness_stdlib_packages_consumer.rs`）：

```text
running 2 tests
test emit_stdlib_package_artifacts ... ignored, one-shot artifact generation; run with SICO_EMIT_STDLIB_SAPP=1
test four_rfc0063_packages_are_published_and_consumed_cleanly ... ok
test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.96s
```

`four_rfc0063_packages_are_published_and_consumed_cleanly` 通过：3 层断言全绿
（工件新鲜度——确定性重编 == 提交 `.sapp` 字节；锁完整性——每条锁条目 sha256 ==
对应工件；可消费性——经提交锁 + 工件 `sico build` 成功 + `prepare_program_with_packages`
链接/实例化 + op 矩阵 + 拒绝面 + ReDoS 界）。该测试**不要求** MinGW：包编译走
`compile_package_component`（纯 Sico 路径，工具链无关），GNU 失败在 `ring`（
`sico-http-provider`/`wasmtime` 的 cc-rs 构建），**非包测试本身**。故原
「唯一测试路径本机无 MinGW 不可构建——blocked-external-evidence」的 4a 判断已不成立。
（`emit_stdlib_package_artifacts` 是 `#[ignore]` 单次工件生成测试，需
`SICO_EMIT_STDLIB_SAPP=1`，正常 `cargo test` 不写仓库；本步不运行，提交工件已在
STEP-0753 §4 A 生成并提交。）

### (b') MCP harness 集成测试（gate 4c 执行证据）

`harness_mcp` 是**根 workspace** 测试（`crates/sico-mcp-server/tests/harness_mcp.rs`），
不在 runner workspace。任务指令所给
`--manifest-path runner/sico-runner/Cargo.toml --test harness_mcp` 是**误引**（runner
workspace 无该测试；该形式只列出 runner 现有测试目标），本步以正确路径运行并在
§7 记录更正。`-Scope core`（§3c）的 `cargo test --workspace` 也覆盖它；另单独运行
（MSVC，`CARGO_TARGET_DIR=C:/sico-build/wt-103-core`）：

```
cargo test --manifest-path crates/sico-mcp-server/Cargo.toml --test harness_mcp
```

**EXIT 0**：

```text
running 9 tests
test harness_dry_run_fails_the_profile_gate_for_a_script_with_no_records ... ok
test harness_run_with_an_empty_grant_declaration_is_a_typed_refusal ... ok
test harness_run_surfaces_compiler_diagnostics_without_a_summary ... ok
test granted_harness_check_reports_clean_and_dirty_scripts ... ok
test harness_run_without_a_grant_declaration_is_a_typed_refusal ... ok
test harness_dry_run_compiles_a_valid_script_without_executing ... ok
test harness_tools_are_listed_with_explicit_grant_declarations ... ok
test harness_inputs_refuse_unknown_fields_and_overflow ... ok
test granted_harness_run_passes_the_sico_run_summary_through ... ok
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.60s
```

（逐项名称与 STEP-0754 §4 清单一致；`granted_harness_run_...` 需 runner 二进制。）

**第一次运行如实记录**：首次运行时
`granted_harness_run_passes_the_sico_run_summary_through` 报
`sico-runner is not built (<canonical path>); build it with cargo build -p sico-runner
under runner/sico-runner (or tools/verify.ps1 -Scope runner)`（`harness_mcp.rs:268`），
其余 8 项全绿（8 passed / 1 failed）。这是 M97 返工引入的**非空跑守卫**在 runner 缺席时
的正确行为（测试不冒充空跑通过），不是测试缺陷。根因：本步把 runner 构建到
`CARGO_TARGET_DIR=C:/sico-build/wt-103-runner`，未在**规范路径**
`runner/sico-runner/target/debug/sico-runner.exe` 生成；该测试的 `spawn()` 无条件用
规范回退路径（STEP-0757 §6：尚未改为 `SICO_RUNNER`-优先）。修复：把已构建的
runner 二进制（同一源、同一提交 `55b0e8b`、同一 MSVC 工具链）复制到规范路径，重跑
→ **9 passed / 0 failed**（上表）。`-Scope core` 的 runner 前置步骤在规范二进制存在
时复用（不重建），故本复制与 verify.ps1 的「复用既有」分支一致。

### (c) `-Scope core`（测量 tip `55b0e8b`，撰写时 `dev` 头）

**本步结果（如实）**：`-Scope core` **在本步窗口内未完整跑完**，未取得 `VERIFY_OK scope=core`。
两次尝试均因**并发 cargo 锁争用**而中断：

1. 首次以冷 `CARGO_TARGET_DIR=C:/sico-build/wt-103-core` 运行，在 runner 前置步骤
   后阻塞（同一 tower 工作区多个代理并行 `cargo`，争用 `~/.cargo/registry` 包缓存锁），
   在 600s 后台窗口内无 `VERIFY_OK` 输出，被超时终止。
2. 第二次以已缓存构件的 `CARGO_TARGET_DIR=C:/sico-build/wt-103-runner` 重跑（规范
   `runner/sico-runner/target/debug/sico-runner.exe` 已就位，runner 前置走「复用既有
   产物」分支），运行约 20 分钟仍无输出、无 `cargo`/`rustc` 子进程活动、PowerShell
   CPU 平坦——判定为**锁争用下的无进展阻塞**，本步停止该尝试并如实记录。

因此本步**不声称** `-Scope core` 在本机通过。门 7 的 `core` scope 证据在本步窗口内
**未闭环**；其剩余工作见 §6。本步的 4a/4c 执行证据来自**直接运行**的两个测试
（§3b 包消费方、§3b' MCP），不依赖 `-Scope core` 的 `cargo test --workspace`。

（记录口径：本步在测量 tip `55b0e8b`（撰写时合并后 `dev` 头）上运行；`tools/verify.ps1 -Scope core`
在干净树与无并发争用窗口下由 M99（STEP-0757 §4 B/C/H）已录得
`VERIFY_OK scope=core`（`116 passed / 0 failed / 0 timed out of 116 binaries`），
本步不引用先前证据、只记录本步实测。）

### (d) `-Scope docs`（测量 tip `55b0e8b`，撰写时 `dev` 头）

命令：`powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs`。

**EXIT 0**（`VERIFY_OK scope=docs`）：

```text
[PASS] validate-step-0124        STEP_0124_OK milestones=M14-M28 steps=unreserved ...
[PASS] validate-v1-version-single-source   V1_VERSION_SINGLE_SOURCE_OK version=0.1.0 ...
[PASS] user-guide switcher       OK: 28 files checked across 14 pairs
[PASS] status-truth guard        STATUS_TRUTH_OK
[PASS] git diff --check
[PASS] validate-release-gate-contract       VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10
VERIFY_OK scope=docs
```

### (e) `-Scope runner`（如实陈述实际运行范围）

本步运行 **`-Scope runner -RunnerPartition fast`**（`CARGO_TARGET_DIR=C:/sico-build/wt-103-runner`，
MSVC runner 工具链）：`timing-sensitive` + 除 `selfhost_compiler` 外全部 runner 二进制。
**未运行 `-Scope runner` 全量**（含 `selfhost_compiler`，M22 差分 ~75 分钟，超本步预算）。
故 §5 的 gate 7 记录如实标注：本机已运行 `fast` 分区，未运行 `selfhost` 分区。

**实际结果（如实）**：`-Scope runner -RunnerPartition fast` 在本机**未完整跑完**——
`timing-sensitive` 分区 **1/1 通过**，随后 `fast` 分区（排除 `selfhost_compiler`，
70 个 runner 测试二进制）在**并发 cargo 锁争用**（同一 tower 工作区多个代理并行构建）
下未在 600s 窗口内完成，被后台任务超时终止，**无 `VERIFY_OK scope=runner` 输出**。
因此本步**不声称** `-Scope runner`（fast 分区）通过；门 7 的 `-Scope runner` 证据为
**未闭环**，如实记录。`timing-sensitive` 1/1 通过已作为部分证据记录（§5）。
（本步未重跑 fast 分区全量；若后续需要门 7 的 runner 全量证据，须在无并发争用的
窗口重跑 `-Scope runner -RunnerPartition fast` 至 `VERIFY_OK`。）

### (f) warm-cache 数值（引用，不重测）

按指令**不重新测量**：引用 M90 决策（`docs/reports/m27-m25-closure-audit-v1.md` §4
第 1 项 4b）与 STEP-0747 survey（`docs/evidence/m27/step-0747-warm-path-survey.md`）。
两个读数保持**分离**：

- in-CLI `wall_ms` 中位 **119 ms**（n=7，118–123，`cache:hit`）——survey §2 F 行；
- 进程墙钟 **~200–300 ms**（M85 §4 口径；分量下界 ≈224 ms；STEP-0747 已提交 289–319 ms / 中位 ≈303）。

重谈预算：in-CLI `wall_ms` 中位 ≤ 150 ms 且进程墙钟中位 ≤ 400 ms，均 cache hit
（M90 决策）。两读数均在预算内。主导成本为本机进程创建 / runner spawn 地板
（`cmd /c exit 0` 中位 124 ms、`sico --version` 中位 105 ms、runner spawn+init 中位
95 ms），非 Wasmtime 块（中位 16 ms）。本机读数不推广到其他主机/平台。

## 4. 闭门裁决记录（tower 决策，逐字）

本步把以下 tower 决策**逐字记录**（不重新裁决）：

1. **Gate 4 是 CLOSED。** 4a CLOSED：四个 RFC-0063 包已接线为消费者（提交锁 + `.sapp`
   工件带 SHA-256 钉、包测试之外的端到端消费者、runner 消费者测试）于 STEP-0753，且
   MSVC 主机证据满足 4a——4a 措辞**不带工具链要求**、被测物为**确定性 Wasm 组件**、
   Windows GNU 干净宿主义务属**发布门（gate 7）**而非此处。4b CLOSED：重谈双口径预算
   （in-CLI `wall_ms` 中位 ≤ 150 ms 且进程墙钟中位 ≤ 400 ms，cache hit；原 `<= 50 ms`
   被 2026-12-21 owner 委托决策取代）。4c CLOSED：`sico-mcp-server` 现暴露
   `harness_check` 与 `harness_run`，带显式授权与 dry-run 形态。
2. **Gate 5 保持 OPEN**：三仓库端口中二者已合并且有对等证据（STEP-0746 注释纪律扫描器、
   STEP-0748 两个 PowerShell 文档契约守卫），第三——覆盖 `verify.ps1 -Scope docs|core`
   经 `process@1` 的 PowerShell 多工具编排器——**未建**。具名为剩余工作。
3. **Gate 6**：本步**不编辑** gate 6 行。任务 M105（STEP-0762，离线确定性套件）在返工中，
   持有该行；它在本步之后合入。
4. **Gate 7 保持 OPEN**。记录本机在测量 tip `55b0e8b`（撰写时 `dev` 头）已运行与未运行项（见 §5）。
5. **M27 overall 保持 NO-GO**，开放门具名：gate 5 第三端口、gate 6 离线套件（待 M105）、
   gate 7 干净 GNU 宿主。**M25 v1.0 保持 NO-GO**，三项外部前置不变（MinGW-w64 工具链、
   Windows Sandbox D1–D3、Authenticode 签名）。

## 5. 门 7 在本机的已运行 / 未运行项（撰写时 `dev` 头 `55b0e8b`，2026-12-22）

**已运行（本机，MSVC runner 与 MSVC 根 workspace）**：

- `-Scope docs` → **VERIFY_OK**（§3d，六子守卫全 PASS）。
- `-Scope core` → **未在本步窗口内完成**（§3c，如实）：两次尝试均因并发 cargo 锁
  争用中断，无 `VERIFY_OK scope=core` 输出——门 7 的 core-scope 证据未闭环。
- `-Scope runner -RunnerPartition fast` → **部分通过**：`timing-sensitive` 分区
  **1/1 通过**；`fast` 分区（排除 `selfhost_compiler`，70 个测试二进制）在并发 cargo
  锁争用下未在 600s 窗口内完成，**无 `VERIFY_OK scope=runner` 输出**（§3e，如实）。
- runner 包消费方测试 `harness_stdlib_packages_consumer` → **EXIT 0**（§3b，
  `1 passed / 0 failed / 1 ignored`）。
- MCP `harness_mcp` 集成测试（根 workspace）→ **EXIT 0**，9/9（§3b'；首次 8/9 因
  runner 不在规范路径而由非空跑守卫拒绝，置规范路径后 9/9）。
- 根 workspace 单测/集成（`cargo test --workspace`）：本步**未取得**其全量结果——`-Scope core`
  未在本步窗口内完成（§3c）；不声称根 workspace 测试全绿。

**未运行 / 未闭环（如实）**：

- `-Scope runner` 全量（`selfhost_compiler` M22 差分 ~75 分钟，超本步预算）；`fast`
  分区的全量 `VERIFY_OK` 亦未取得（并发争用，§3e）——门 7 的 `-Scope runner` 证据
  **未闭环**。
- **GNU 宿主**的 `core`/`runner` scope：本机缺 MinGW-w64 `gcc.exe` + 可用
  `dlltool.exe`，GNU 目标经 cc-rs 构建 `ring`/`wasmtime` 失败；`-Toolchain *-gnu`
  的 runner 前置被 M99 类型化拒绝（`RUNNER_BUILD` 前的 `ERROR: the runner
  prerequisite cannot build under toolchain '…-gnu'`，STEP-0757 §4 F）。门 7 的
  **干净 Windows GNU 宿主义务因此在本机不可闭环**，门 7 保持 OPEN。
- release-windows.ps1 发布门未运行（M25 侧，属 M25 记录，非本步）。

**结论（门 7）**：门 7 的 clean-GNU-host 证据在本机不可产出；本步已记录本机
（MSVC）能产出并完成的执行证据（`-Scope docs` VERIFY_OK、包消费方与 MCP 测试、runner
`timing-sensitive` 分区 1/1）；`-Scope core` 与 `-Scope runner`（fast 分区全量）因并发
cargo 锁争用未在本步窗口内完成，如实记录。门 7 的剩余工作 = 在干净 Windows **GNU** 宿主
（MinGW-w64 真 `gcc.exe` + 可用 `dlltool.exe`）上重跑 `-Scope core`/`-Scope runner`，
以及本机在无并发争用窗口重跑 `-Scope core` 与 `-Scope runner -RunnerPartition fast`
至 `VERIFY_OK`。

## 6. 什么是仍开放（如实）

- **gate 5（Dogfood parity）**：第三端口（PowerShell 多工具编排器，`process@1`）未建。
- **gate 6（AI harness benchmark）**：离线确定性套件（STEP-0762 / M105）在返工中；本步
  不编辑该行。live-model 臂 `blocked-external-evidence`（不估算分数、不使用外部凭据）。
- **gate 7（Regression & boundary）**：干净 Windows GNU 宿主（见 §5）；本步的 `-Scope core`
  与 `-Scope runner`（fast 分区全量）因并发 cargo 锁争用未在本步窗口内完成——门 7 的
  本机 MSVC 证据亦不完整，须在无并发争用窗口重跑 `-Scope core` 与
  `-Scope runner -RunnerPartition fast` 至 `VERIFY_OK`，再在干净 GNU 宿主重跑
  `-Scope core`/`-Scope runner`。
- **M27 overall：NO-GO**——上三门开放。M25 v1.0：NO-GO——三项外部前置未闭合。
- **keep-alive runner**（复用 `PreparedProgram`，新 IPC/daemon 面）为**非阻塞后续项**，
  需 RFC/威胁模型修订；现有 `sico watch` 每代重 prepare（`runner/sico-runner/src/main.rs:640`），
  非就绪路径。
- **`sico-mcp-server` 测试的 `SICO_RUNNER`-优先解析**：STEP-0757 §6 记录的测试侧改动
  （`spawn()` 与 `granted_harness_run_...` 先读 `SICO_RUNNER`、回退到规范路径）未落地；
  现有测试硬断言回退路径，verify.ps1 导出 `SICO_RUNNER` 后二者一致。属 M99 后续，非本步。

## 7. 文档改动清单（本步范围）

| 文件 | 改动 |
|---|---|
| `docs/plans/M27-harness-ai-script-orchestration.md` | Phase H3 MCP 措辞更正（实际交付：`harness_check` = 语法+静态语义、`harness_run` = 执行 + `dry_run` 编译不执行）；Phase H3 预算行标注 `<= 50 ms` 已取代（重谈双口径）；gate 4 头 → CLOSED（4a/4b/4c 各自状态 + 历史）；4a → CLOSED（STEP-0753 证据 + 本步 MSVC 测试）；4c → CLOSED（STEP-0754 证据 + `TOOL_NAMES` 6 工具 + 本步测试）；4b 保留 CLOSED（M90 决策）；gate 5 → OPEN（第三端口具名）；gate 6 未编辑（M105 持有）；gate 7 → OPEN（本机已/未运行项）；gate-4 纠正注记尾句标注被闭门注记取代；新增「Gate 4 closure note (2026-12-22)」（5 条 tower 决策逐字 + 闭门依据 + 未改项） |
| `docs/STATUS.md` | M27 行：gate 4 CLOSED（4a/4b/4c 各状态 + 历史 + 证据引用）、gate 5 OPEN、gate 6 离线套件待 M105（未编辑行本体）、gate 7 OPEN、M27 overall NO-GO（开放门具名）、本机已/未运行项；M25 行 NO-GO 三项外部前置未改 |
| `docs/handoff-current.md` | M27 节：gate 4 CLOSED（三子句 + 证据）、gate 5/7 OPEN、M27 overall NO-GO、本机已/未运行项；新增 owner 待决项（gate 5 第三端口、H5 live-model 凭据、gate 7 干净 GNU 宿主）；末行摘要同步 |
| `docs/reports/m27-m25-closure-audit-v1.md` | §2 H3 四包行与 MCP 行 → 已实现；§4 第 1 项 → CLOSED（历史保留：过度声明 + 纠正 + 闭门）；§4 加 2026-12-22 闭门说明；新增 §6（2026-12-22 刷新记录）；M25 记录（§3/§4 第 2 项）与 gate 6 live-model 臂（§4 第 3 项）未改 |
| `docs/evidence/m27/step-0761-gate4-closure-record.md` | 本文件 |

**未触碰**：`docs/evidence/m27/step-0762-*`（M105 所有）；gate 6 行本体；
`crates/**`、`runner/**`、`tools/**`（零产品代码改动）。

## 8. 证据标签与诚实性核对

- **`internal-fixture`**：§3 的测试在测试内驱动语料与提交工件，可复现；`-Scope docs`
  为本步在测量 tip `55b0e8b` 实际运行并录得 `VERIFY_OK`（非照抄先前证据）；`-Scope core`
  本步实际运行但**未在本步窗口内完成**（§3c，如实）。
- **`clean-room-consumer`**：`harness_mcp` 以真实 server 二进制 + 真实 runner 驱动；
  包消费方测试在消费侧（锁 + 工件 + `sico build` + `prepare_program_with_packages`）验证。
- **红线核对**：零产品代码改动（`crates/**`、`runner/**`、`tools/**` 未改）；门 6 未编辑；
  `step-0762-*` 未触碰；warm-cache 数值**引用**而非重测（与 M90/STEP-0747 口径一致，
  两个读数分离）；每个 git 事实标注测量 tip `55b0e8b`；未声称 gate 5/6/7 闭合；
  M27 overall 如实 NO-GO，开放门具名。
- **诚实性**：本步不重测 warm-cache（避免主机状态漂移产生不可比数值）；`-Scope runner`
  只跑 `fast` 分区且**该分区也未在窗口内完成**（`timing-sensitive` 1/1 通过、`fast` 分区
  未取得 `VERIFY_OK`），如实说明、未冒充全量；`-Scope core` 两次尝试均因并发 cargo 锁
  争用中断，如实记录为未闭环；GNU 宿主 core/runner 未运行并说明原因；`harness_mcp`
  为根 workspace 测试（不属 runner workspace），已单独运行并记录（首次 8/9 因 runner
  不在规范路径而由非空跑守卫拒绝，置规范路径后 9/9）。
