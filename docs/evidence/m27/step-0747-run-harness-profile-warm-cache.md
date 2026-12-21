# STEP-0747 — 证据：M27 H3 — `sico run --profile harness` 冻结预设与 `--json` 执行摘要

日期：2026-12-21。任务：M84（worktree `wt-84`，分支 `feat/harnessprofile-sico-run-profile-harness`，
base `dev`）。

背景：`docs/plans/M27-harness-ai-script-orchestration.md` §Phase H3（exit gate 4）要求
`sico run --profile harness <script.sico> [-- ARGS...]`：在既有 Script-profile 运行路径之上提供
**内容寻址编译缓存**（目标 warm rerun 延迟 <= 50 ms）与面向 AI 代理的**机器可读 `--json` 执行摘要**。
本片复用 `crates/sico-cli/src/run.rs`（编译 + `sico-runner` 执行）与 `src/cache.rs`（RFC-0029 缓存身份）；
`harness` 是**冻结预设**，不是第二个执行引擎。授权保持显式且默认拒绝（只透传
`--fs-read-root`/`--fs-write-root`/`--allow-net`，无任何隐式或环境权限）。H4 扫描器移植（M82）为
本片先行落地并已合并。

范围：`crates/sico-cli/src/run.rs`（`--profile` + `--json` 摘要 + 捕获）、`crates/sico-cli/src/test.rs`
（`cached_component_assembled` 返回 `(path, hit)` 的调用点更新）、`crates/sico-cli/tests/harness_profile.rs`
（新增集成测试）、`docs/user-guide/CLI.md` 与 `CLI.en.md`（文档）、`docs/evidence/m27/`（本证据）。

---

## 1. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `crates/sico-cli/src/run.rs` | 修改 | `run` 增加 `--profile script-v0\|harness`；`--json` 成功编译并执行后在 stdout 输出 `sico.run.summary.v0` 摘要；`execute_runner` 在 `--json` 下捕获 guest stdout/stderr（各上限 1 MiB，字节计数为真实总量）；缓存命中/未中由 `cached_component_assembled` 返回 |
| `crates/sico-cli/src/test.rs` | 修改 | 适配 `cached_component_assembled` 的新 `(PathBuf, bool)` 返回 |
| `crates/sico-cli/tests/harness_profile.rs` | 新增 | 5 个集成测试：默认拒绝、显式授权、参数传递、warm rerun 复用缓存、`--json` 摘要不泄漏 argv/env、未知 profile 拒绝 |
| `docs/user-guide/CLI.md` / `CLI.en.md` | 修改 | `sico run` 用法与 `harness` 预设、`--json` 摘要说明 |
| `docs/evidence/m27/step-0747-*.md` | 新增 | 本证据 |

## 2. 设计要点

- **冻结预设，非第二引擎**：`--profile harness` 走与 `script-v0` 完全相同的编译路径
  （`crates::modules::assemble_from_bytes` → `compile_assembled(_, "script-v0", _)` → 缓存身份）。
  缓存身份 `profile_id` 字段保持不变（仍为 `"script-v0"`），因此 `harness` 与 `script-v0` 是
  **同一内容寻址命名空间**：相同源码字节 + 相同模块字节 → 相同缓存键 → 相同条目。实测
  `sico run --json`（默认 `script-v0`）冷跑后紧跟 `sico run --profile harness --json` 报 `cache:"hit"`，
  反之亦然——证明预设不重编译已缓存内容（§7 A/B）。`--profile` 非法值被类型化拒绝
  （`sico: unknown run profile ...`，退出 121，CLI 失败映射）。
- **显式授权、默认拒绝、无环境权限**：`harness` 不新增任何隐式授权；仍只转发
  `--fs-read-root`/`--fs-write-root`/`--allow-net`。无授权时 `sico.fs.read` 由 runner 的
  `resolve_read`（空根）返回 `storage.read not granted`，guest 收到类型化错误而非崩溃
  （测试 `harness_profile_default_deny_and_granted_run` 证明：无授权 → exit 1 `read-denied`，
  显式 `--fs-read-root` → exit 0 读到内容）。CLI 不注入 env/secret；trust roots 与 secret 注入
  仍要求直接调用 `sico-runner`（既有边界，未改动）。
- **`--json` 执行摘要（`sico.run.summary.v0`）**：成功编译并执行后，在 **stdout** 输出单个 JSON 对象：
  - `schema`（`sico.run.summary.v0`）、`profile`（`harness`/`script-v0`）；
  - `exit_code`（guest 退出码）、`wall_ms`（`run_run` 起点到 runner 退出的总墙钟毫秒）；
  - `cache`（`"hit"`/`"miss"`，RFC-0029 条目是否被复用）；
  - `stdout_bytes`/`stderr_bytes`（guest 输出**真实总字节数**）；
  - `stdout`/`stderr`（每流内容，UTF-8 lossy，各上限 **1 MiB**；超限由
    `stdout_truncated`/`stderr_truncated` 标记，字节计数仍为真实总量）；
  - `grants`（显式授权清单 `[{"fs-read-root": ...}, {"allow-net": "host:port"}, ...]`，按出现顺序）。
  - **不携带脚本参数与任何环境值**：摘要不含 argv 内容或 env 值；编译期诊断仍按既有规则输出到
    stderr（`sico.run.diagnostic.v0`）。`--json` 下 guest stdout/stderr 被捕获进摘要而不直通终端。
- **捕获语义**：非 `--json` 模式行为完全不变（stdout/stderr 继承终端，无摘要）。`--json` 下
  `execute_runner` 以管道捕获两条流：读线程按 8 KiB 分块读取，累计全部字节、仅保留前 1 MiB，
  故内存有界且计数准确。`sico eval` 仍不捕获（`capture=false`），保持既有 stdout 直通行为——
  本片有意把摘要限定在 `run` 的 AI 编排路径。

## 3. 缓存身份不变性（诚实性核对）

`CacheIdentity::new` 的键字段未变（`profile_id` 仍为 `"script-v0"`）。这带来两个可验证属性：

1. `--profile harness` 与 `--profile script-v0`（或默认）对同一源码产生**相同缓存键**——内容寻址
   成立（§7 B）。
2. 预热重跑（同源码、同缓存）第二次命中同一 RFC-0029 条目——warm rerun 测试断言 `cache:"hit"`。

未引入 `harness` 专属缓存命名空间或第二个编译入口：若这么做会违背「冻结预设、非第二引擎」，
并使 `harness` 对已被 `script-v0` 缓存的源码产生冷编译。

## 4. 测量：warm rerun 延迟（诚实记录，目标未达）

运行环境：Windows 主机，`rust-toolchain.toml` 1.100.0（MSVC），**release 二进制**
（`target/release/sico.exe` + `runner/sico-runner/target/release/sico-runner.exe`），
脚本 `tests/end-to-end/script-args-echo.sico`（参数回显，无授权、无 I/O），隔离 `SICO_CACHE_DIR`。

| # | 测量 | 结果 |
|---|---|---|
| 1 | 冷跑 `sico run --profile harness --json`（in-CLI `wall_ms`） | **135 ms**，`cache:"miss"` |
| 2 | 预热重跑 ×7（in-CLI `wall_ms`，来自摘要字段） | **min 102 / median 104 / max 120 ms**，全部 `cache:"hit"` |
| 3 | 预热重跑整体进程墙钟（bash `time` real，非 `--json`） | 289–319 ms（median ≈ 303 ms） |
| 4 | runner 单独执行已缓存组件（bash `time` real） | 210–220 ms（median ≈ 216 ms） |
| 5 | 冷跑整体进程墙钟（bash `time` real） | **337 ms** |

**裁决：M27 H3 的 <= 50 ms warm rerun 目标在本机未达成。** 工具自身上报的预热重跑 `wall_ms`
中位数 **104 ms**（≈ 2.1× 目标），整体进程墙钟 ≈ 303 ms（≈ 6× 目标）。如实记录，不夸大。

**分解（为何未达）**：
- 内容寻址缓存**本身**生效且很快：冷跑 135 ms → 预热 104 ms，缓存跳过 ≈ 31 ms 的编译期
  （冷编译期 ≈ 31 ms，本身即 <= 50 ms；缓存查找仅数毫秒）。
- 剩余 ≈ 104 ms 中，**runner 的 WASM 实例化 + 执行占主导**（单独执行已缓存组件
  210–220 ms 整体进程 / 其中约百毫秒为执行），加 CLI 缓存查找 + spawn + 摘要。
- runner 的启动/实例化成本在 `sico-cli` 之外的 `runner/sico-runner` crate，超出本片范围
  （本片仅允许 `crates/sico-cli/**` 与文档）。故本片**不能**把 warm rerun 压到 50 ms 以内；
  该预算若要达成，需要在 runner 侧缩短实例化/启动，或在 CLI 侧引入长驻 runner 进程
  （如 `watch` 路径）——均非本片范围，记录为后续工作。
- 诚实性：报告用工具上报的 `wall_ms`（单调时钟，进程内测量）为主，整体进程墙钟
  （bash `time`）为辅；外部 PowerShell `Stopwatch` 测量在本机因 D: 盘进程创建与杀软抖动
  显著偏高（0.5–2.2 s 且逐次增大），不作为证据引用。

## 5. 验证命令与结果

| # | 命令 | 结果 |
|---|---|---|
| A | `sico run --profile harness --json tests/end-to-end/script-args-echo.sico -- alpha beta` | **EXIT 0**；`{"cache":"hit","exit_code":0,"grants":[],"profile":"harness","schema":"sico.run.summary.v0","stdout":"alpha beta","stdout_bytes":10,...}` |
| B | `sico run --json <same>` 冷跑后紧跟 `sico run --profile harness --json <same>` | 第一次 `cache:"miss"` / 第二次 `cache:"hit"`（内容寻址共享） |
| C | `cargo test -p sico-cli`（全量） | **48 通过 / 0 失败**（含新 `harness_profile` 5 个；桌面/UI 用例因无窗口按既有条件忽略） |
| D | `cargo clippy -p sico-cli --all-targets` | **无警告**（修复了 `too_many_lines`、`as_millis` 截断、`match_same_arms` 三处） |
| E | `cargo fmt -p sico-cli --check` | **通过** |
| F | `tools/verify.ps1 -Scope docs`（Windows PowerShell 5.1） | **VERIFY_OK**：6/6 检查全过（validate-step-0124、validate-v1-version-single-source、user-guide switcher、status-truth guard、`git diff --check`、validate-release-gate-contract） |

- C 的 5 个新测试：`harness_profile_default_deny_and_granted_run`、`harness_profile_argument_passing`、
  `harness_profile_warm_rerun_reuses_the_rfc_0029_cache`、`harness_profile_json_summary_reports_without_leaking_argv_or_env`、
  `harness_profile_rejects_unknown_profiles`。每个测试把 harness 脚本写入独立临时目录、用独立
  `SICO_CACHE_DIR`，并经真实 `sico-runner` 二进制执行；`--json` 摘要断言 `schema`/`profile`/
  `exit_code`/`wall_ms`/`cache`/`stdout_bytes`/`stderr_bytes`/`grants`，且断言摘要 JSON **不含**
  argv 值（`secret-argv-value` 等）与 `env`/`args` 键。

## 6. 证据标签与诚实性核对

- **`internal-fixture`**：C 在测试内驱动真实 CLI 与真实 runner，语料为测试内临时脚本，判决可复现。
- **`clean-room-consumer`**：A/B 在消费侧验证 `harness` 预设行为与缓存共享，独立于测试套件。
- **红线核对**：`harness` 不新增授权、不注入 env/secret、不绕过默认拒绝；`--json` 摘要不含
  argv/env；缓存键未改（`profile_id` 仍 `script-v0`）；无第二执行引擎；`sico-runner`/`runner`
  crate 未改动（`git status` 确认范围外未触及）；确定性（摘要字段固定、grant 顺序稳定）。
- **诚实性**：<= 50 ms 目标**未达**，按实测 104 ms（in-CLI `wall_ms` 中位）如实记录并给出去
  向（runner 启动成本），未伪造达标；`--json` 摘要的 `wall_ms` 为进程内单调时钟，排除外部
  计时抖动。

## 7. 未运行项 / 如实陈述

- **`tools/verify.ps1 -Scope docs`**：已运行（表 F）——**VERIFY_OK**，6/6 检查全过。
- **runner 侧优化**：未做（超出 `crates/sico-cli/**` 范围）；warm rerun 延迟受 runner 启动成本
  主导，若要达成 <= 50 ms 需在 runner/长驻进程侧处理（见 §4）。
- **根 workspace 全量 `cargo test`**：本片只跑 `-p sico-cli`（C）与架构边界用例；未整体运行
  `-Scope core`（fmt+clippy+test 全 workspace）。改动只落在 `sico-cli` 与文档，未触及其他 crate；
  `-p sico-cli` 的 fmt/clippy/test 均单独通过（D/E/C）。
- **release 构建**：仅用于 §4 延迟测量（`--release`），未提交产物（构建输出在 `target/`，不入库）。
