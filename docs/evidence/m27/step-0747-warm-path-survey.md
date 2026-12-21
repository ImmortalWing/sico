# STEP-0747 — 证据：M27 gate 4 warm rerun 预算分解（M85 warm-path survey）

日期：2026-12-21。任务：M86（worktree `wt-86`，分支
`feat/warmpath-evidence-and-gate4-status-recor`，base `dev`）。

本证据把 M85（只读 survey）的 warm-path 测量与裁决**如实记录**，作为 M27 exit gate 4 的
诚实状态底稿。**本文件不改任何阈值、不新增实现**；数值全部可回溯到 M85 的实测命令
（源记录：tower mission M85 注记 + survey-summary 消息 `0a283d07-15d6-4638-878c-6e4cc8ed45fd`，
2026-12-21）。M84（STEP-0747）此前已落地 `sico run --profile harness` 冻结预设 + 共享
RFC-0029 内容寻址缓存 + `--json` 摘要（`docs/evidence/m27/step-0747-run-harness-profile-warm-cache.md`）。

---

## 1. 环境与主机（沿用 M85 方法学）

- 主机：**Windows**，Rust 1.100.0（MSVC），**release 二进制**（`target/release/sico.exe`
  6.6 MB、`runner/sico-runner/target/release/sico-runner.exe` 18.7 MB，在 M85 worktree
  `wt-85` 内新建）。
- 脚本：`tests/end-to-end/script-args-echo.sico`（参数回显，无授权、无 I/O），隔离
  `SICO_CACHE_DIR` 于系统临时目录；`SICO_RUNNER` 指向 worktree runner
  （解析：`crates/sico-cli/src/run.rs:1098-1113`）。
- 外部墙钟：**单一 PowerShell 进程**用 `[Diagnostics.Stopwatch]` 环绕 `&`，min/median（7 次），
  避免每次调用再付 PowerShell/bash 启动成本。**A–D 四行均用该 harness**；`sico run` 的进程级读数
  不由本表给出（见 §2.1，理由见表中 G/I 两行）。
- in-CLI `wall_ms` 取自 `sico.run.summary.v0` 单调字段（`crates/sico-cli/src/run.rs:257`），
  跨度从 `run_run` 起点（`run.rs:175`）到 runner 退出（F 行）。
- **方法学限制（诚实记录）**：M85 表把 I 行标为 bash `time`，与其 §1 声明的单一 PS `Stopwatch`
  harness 冲突，故 I 行的**实际命令不可回溯**；本证据不引用该行，进程级读数改按 §2.1。

## 2. 测量分解（本机，release）

| # | 测量 | 命令（M85 实录） | min | med | max | 方式 |
|---|---|---|---|---|---|---|
| A | OS 进程创建地板 | `cmd /c exit 0` | 113 | **124** | 133 ms | PS Stopwatch ×7 |
| B | sico CLI 启动 | `sico --version` | 93 | **105** | 110 ms | PS Stopwatch ×7 |
| C | runner spawn+init 仅 | `sico-runner <nonexistent>` | 88 | **95** | 97 ms | PS Stopwatch ×7 |
| D | runner 全 warm | `sico-runner <cached component>` | 105 | **111** | 114 ms | PS Stopwatch ×7 |
| E | **Wasmtime 块** = D − C（`Engine::new` + `Component::new` JIT + Linker + Store + instantiate + guest run） | 派生 | — | **16** | — | 派生 |
| F | **in-CLI warm rerun** | `sico run --profile harness --json <script>` | 118 | **119** | 123 ms | `--json` `wall_ms`，`cache:hit`，n=7 |
| G | in-CLI 冷跑（全新缓存） | `sico run --profile harness --json <script>` | **不引用** | — | — | M85 未记录 n/median/max；单点 118 ms 等于暖跑 min、低于暖跑中位 119 ms，与 STEP-0747 已提交的冷跑 **135 ms** / 暖跑中位 **104 ms**（缓存跳过 ≈31 ms 编译）不自洽 |
| H | CLI warm 路径 = F − D（读源 + assemble + 缓存身份 hash + RFC-0029 查找 + spawn 装配） | 派生 | — | **8** | — | 派生 |
| I | 全 `sico run` 外部墙钟 | M85 表标注 bash `time` | **不引用** | — | — | M85 表标注与 §1 方法学（单一 PS `Stopwatch` harness）冲突 → 实际命令不可回溯；且 167–190 ms 低于本表分量下界 B+D+H≈**224 ms** |

交叉核对：F（119）≈ H（8）+ D（111），分解自洽。

### 2.1 进程级读数（本证据采用的口径）

M85 表中 G（冷跑）与 I（外部墙钟）两行**本证据不引用**（理由见表内）；进程级读数改按下列
三条相互一致的记录：

| 来源 | 读数 | 口径 |
|---|---|---|
| 分量下界（本表） | **≥ ~224 ms** | B（CLI 启动 105）+ D（runner 全 warm 111）+ H（CLI warm 路径 8），尚未含 shell/调用方开销 |
| M85 survey-summary §4「Companion」 | **~200–300 ms**（~5–6× 目标） | 原文表述 |
| STEP-0747 已提交证据 §4 | **289–319 ms**（median ≈ 303）；冷跑 **337 ms**；runner 单独执行已缓存组件 210–220 ms（median ≈ 216） | bash `time` real（该证据自带标注，非本表） |

**采用口径**：进程级 warm rerun ≈ **200–300 ms**（取 M85 §4 范围；分量下界 ~224 ms 与
STEP-0747 的 289–319 ms 均落在该区间或紧邻其上缘）。进程级读数比 in-CLI `wall_ms` 至少多付
一次 CLI 进程创建/启动（B ≈ 105 ms），即进程级 − in-CLI ≈ **80–180 ms**。

## 3. 分解结论：spawn 地板主导，非 Wasmtime

- **进程创建地板 ~90–190 ms**：`cmd /c exit 0`（A，中位 124）与 `sico --version`
  （B，中位 105）本身即如此。这是主机特性（本机 D: 盘进程创建 / 杀软抖动，与
  STEP-0747 证据注记一致），**不是代码**。
- **Wasmtime 块仅 ~16 ms**（E）：runner 进程启动后的一切——`Engine::new`
  （`runner/sico-runner/src/lib.rs:1500`）、`Component::new` JIT（`lib.rs:2199`，经每 Runner
  LRU `compile_cached` `lib.rs:2181-2211`）、fs/streams/fs-dir/env/process/http 的 linker 装配
  （`lib.rs:2042-2111`）、每 run `Store::new`（`lib.rs:2738`）与 instantiate+call
  （`run_unchecked`，`lib.rs:2725+`）。
- **无跨进程 JIT 缓存**：`compile_cached` 是每 Runner 进程内 LRU（容量 16，`lib.rs:2182`），
  引擎配置（`lib.rs:1484-1498`）不设持久编译缓存，故 `Component::new`（Cranelift JIT）在
  **每次进程启动、每次 run** 都执行——但很小（~10 ms，属 E）。
- **冷/暖差**：本证据**不给出**冷/暖差结论——M85 未在只读 survey 中记录可回溯的冷跑读数
  （见 §2 表 G 行「不引用」的理由）。可回溯的已提交证据为 STEP-0747 §4：冷跑 **135 ms** vs
  暖跑 min 102 / 中位 **104** / max 120 ms（in-CLI `wall_ms`），即 RFC-0029 缓存跳过 ≈31 ms
  源→wasm 编译。~30 ms 相对 ~95 ms spawn 地板偏小，但不构成「冷/暖几乎无差」的结论依据。

## 4. 选项对比（对 <= 50 ms 目标）

| 选项 | in-CLI `wall_ms` 结局 | 进程级结局 | 是否可行 |
|---|---|---|---|
| (a) 缩短 runner 启动/实例化 | 最好 ~102 ms（即便 16 ms Wasmtime 块全消失） | ~150+ ms | **否**——95 ms spawn 地板未动；Wasmtime 块仅 16 ms |
| (b) 长驻 runner 复用 `PreparedProgram`（新设计） | **~10–25 ms**（H≈8 + Store+instantiate+call < 17）——**达** | 仍 ~93 ms（CLI spawn）——**不达** | **是，但仅限 in-CLI 读数，且为新工作** |
| (c) 经计划/ADR 重谈预算 | — | — | 进程级读数成立：主机进程创建地板（90–190 ms）单独即超 50 ms |

现有 `sico watch` **不是** (b) 的现成实例：它每代重 prepare
（`runner/sico-runner/src/main.rs:640` `prepare_program_with_net_packages`），仍付 JIT，
且每次用户调用仍需新 CLI 进程（进程级仍 ~93 ms CLI spawn）。M85 曾尝试经
`sico-runner --watch --watch-runs 2` + 外部文件交换测量单代成本，**因 Windows 文件锁使
单代 delta 不可靠（T2−T1 ≈ 827 ms）而作废**，不作为证据引用。

## 5. Tower 裁决（M86 执行范围）

M86 记录 (c) 的证据、**保持 gate 4 open**，并**把 keep-alive runner 推迟到显式
owner/RFC 决策**——不在本路由切片内静默降阈值或新建 daemon：

1. **阈值不改**：gate 4 的 `<= 50 ms` 数值本证据**不修改**。无 owner 决策不得降低；
   如实重谈须走计划/ADR 路由（对应 M85 第 4 节「companion (c)」）。
2. **测量歧义钉死**：gate 文本（计划 Phase H3 与 gate 4）未区分 **in-CLI `wall_ms`**
   （进程内单调钟）与**进程墙钟**（用户/AI 代理实际等待）。本机进程级读数至少比 in-CLI 多付
   一次 CLI 进程创建/启动（B ≈ 105 ms），采用口径 ~200–300 ms（§2.1），两个读数指向不同结论
   （(b) vs (c)）；歧义已记录，**未裁决**。
3. **keep-alive runner：延迟项**。(b) 是唯一能达 in-CLI `<= 50 ms` 的路线（派生上界
   ~10–25 ms），但是**新 IPC/daemon 面**——设计变更，需**已接受 RFC/威胁模型修订**——
   且不解决进程级读数（CLI spawn ~105 ms 仍在）。本切片**不实现**，待 owner/RFC 决策。
4. **(a) 由测量否决**：即便 16 ms Wasmtime 块全消失仍剩 ~102 ms in-CLI，因 ~95 ms
   spawn 地板未动。微省项（`generate_address_map(true)`，`lib.rs:1488`，仅为 backtrace
   需要且每编译加成本）可并入 (b) 或注明。

## 6. 证据标签与诚实性核对

- **`internal-fixture`**：本表 A–H 数值来自 M85 在本机对真实 release 二进制与真实 runner 的
  实测（PS `Stopwatch` / `--json` `wall_ms`），可复现；§2.1 的进程级读数引用 M85 §4 表述与
  STEP-0747 已提交证据（bash `time` real 为该证据自带标注）。
- **`clean-room-consumer`**：F 在消费侧（`sico run`）验证，独立于测试套件；G/I 两行不引用。
- **红线核对**：未改代码（`git status` 干净，M85 0 提交只读纪律）；未改阈值；未新增
  daemon/IPC；未夸大——目标未达如实记录；`wall_ms` 为进程内单调钟，排除外部计时抖动。
- **诚实性**：本文件**复述 M85 的实测与派生值**，未重新测量；M85 已作废的 watch 单代
  测量（文件锁伪影）与外部 Stopwatch 抖动读数不作为证据引用；**G/I 两行不引用**——G 无
  n/median/max 且与 STEP-0747 冷/暖差（135 vs 104 ms）不自洽，I 标注 bash `time` 与 §1 方法学
  冲突且 167–190 ms 低于本表分量下界 ~224 ms，进程级读数改按 §2.1。

## 7. 未运行项 / 如实陈述

- **`tools/verify.ps1 -Scope docs`**：由 M86 本切片运行（见 M86 交接），非 M85（只读，
  未跑测试套件）。
- **重测/优化**：未重测（避免与 M85 主机状态漂移产生不可比数值）；未做任何 runner/
  CLI 优化——超出 M86 文档范围。
- **owner 未决项**（自 M85 §5）：(1) 测量定义（in-CLI vs 进程级）;(2) 目标主机（本机
  ~90–190 ms 地板是否即为验收主机）；(3) 是否立项 (b) 或重谈诚实预算（in-CLI ~120 ms）。
