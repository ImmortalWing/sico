# STEP-0730 — M27 H2b 证据：RFC-0061 `process@1.2.0` allowlisted、无 shell 子进程 host provider + 字面 argv / 零孤儿 / 负语料证明

日期：2026-12-16。任务：M27 H2b（分支 `feat/m27-h2b-process-1-allowlisted-subprocess`，worktree `wt-28`，base `dev` = `3ed8386`）。本轮交付 RFC-0061 的 `sico:script/process@1.2.0` **allowlisted、无 shell 子进程 host provider**：`run`（有界捕获）与 `spawn`/`child`（M9 流式）两条能力、八个类型化 `process-error` 拒绝、字面 `argv`、作用域 `cwd`、显式环境白名单、类型化退出记录、每子进程墙钟超时，以及接入既有 `CancelToken`/`CancellationSource` 取消树的整树拆除；用真实 provider（`ping.exe` / `argv_probe` / `process_helper`）跑通 **24 条 runner 语料 + 5 条 provider 语料 + 6 条 lib 单测**，含一个「若经过 shell 即注入」的字面 argv 证明与两个零孤儿拆除证明。

**任何门值、`wit/script-profile-v1/world.wit`、`crates/sico-package/**`、`tests/ui_idle_wait.rs` 均未改变**；本轮动的是新 crate `crates/sico-process-provider/**`、根与 runner 的 `Cargo.toml`/`Cargo.lock`、`runner/sico-runner/` 的五个源文件 + 一个新语料 + 本 WIT 包 + 本文档。

## 0. 契约与常量

| 项 | 值 | 出处 |
|---|---|---|
| 精确 import 字符串 | `sico:script/process@1.2.0` | RFC-0061（`process@1` 是简写，裸 `process@1` 不是合法 import 串） |
| 能力名 | `process.spawn`（冻结，单复数统一） | ADR-0021 D1–D8 |
| 逐调用拒绝 | `enum process-error { denied, not-found, pin-mismatch, invalid-input, escape, resource-limit, cancelled, io }` | RFC-0061 |
| 诊断纪律 | 有界类名，**绝不回显路径/argv/host 文本/秘密值** | ADR-0021 D8 |
| `MAX_PROCESS_ALIAS_BYTES` | `64`（+1 → `denied`） | `limits.rs:44` |
| `MAX_PROCESS_ARGV_SLOTS` | `1024`（+1 → `resource-limit`，**从不静默截断**） | `limits.rs:48` |
| `MAX_PROCESS_ARGV_BYTES` | `65536`（每 slot；+1 → `resource-limit`） | `limits.rs:50` |
| `MAX_PROCESS_ARGV_TOTAL_BYTES` | `1048576`（总和；+1 → `resource-limit`） | `limits.rs:52` |
| `MAX_CHILD_CAPTURE_BYTES` | `1048576`（每通道；+1 → `resource-limit`，**从不静默截断**） | `limits.rs:57` |
| `MAX_EXEC_ALIASES` | `256`（白名单上界；第 +1 个 grant 为类型化拒绝，**从不静默合并**） | `limits.rs`（`ExecGrantError::Limit`） |
| `DEFAULT_MAX_CHILD_PROCS` | `8`（+1 个活动子进程 → `resource-limit`） | `limits.rs:61` |
| `DEFAULT_CHILD_TIMEOUT_MS` | `60000`（0 = 默认值） | `limits.rs:64` |

冻结在 WIT 侧的镜像：`wit/script-process-v0/process.wit`（`package sico:script@1.2.0` + `interface process`，`spawn-options`/`capture-options`/`exit-status`/`process-error`/`child` resource），跟随 `wit/script-env-v0/env.wit` 与 `wit/script-http2-v0/http2.wit` 的单接口规格产物惯例。**本 WIT 不是实现声明**：runner 用 `func_wrap` 手接线（`process_host.rs::link_process`），编译器前端尚未发射 `sico:script/process@1.2.0` import（见 §9 残余）。

## 1. 交付结构

| 层 | 文件 | 职责 |
|---|---|---|
| 平台 provider（新 crate，**全部平台 `unsafe` 集中于此**） | `crates/sico-process-provider/src/lib.rs`（+ `src/bin/argv_probe.rs`、`src/bin/process_helper.rs`） | 安全公开面：`SpawnOptions`/`RunScope`/`Spawned`/`spawn()`；Windows Job Object 嵌套容器、`CREATE_SUSPENDED` + 先挂 run job 再挂子 job 再恢复（无 spawn-to-assign 窗口）、`teardown()`/`terminate_tree()`/`assigned_process_count()`/`is_contained()` |
| host 接线 | `runner/sico-runner/src/process_host.rs` | `ProcessHostConfig`/`ProcessRunState`（每 Store 作用域 + 有界 child 注册表）、`validate()`（别名/argv/cwd/env/时钟预检）、`run_capture`/`spawn_stream`、WIT ABI 镜像（`SpawnOptionsWit`/`CaptureOptionsWit`/`ExitStatusWit`）、`child_wait`/`child_kill`、取消感知 `wait` |
| 授权与类型 | `runner/sico-runner/src/grants.rs` | `ExecGrants`/`ExecEntry`/`ExecGrantError`、`resolve_process_cwd`、`ProcessError`（`code()`/`message()`） |
| 边界常量 | `runner/sico-runner/src/limits.rs` | 上表全部 `MAX_*`/`DEFAULT_*` |
| 契约镜像 | `wit/script-process-v0/process.wit` | §0 |
| 语料 | `runner/sico-runner/tests/process_corpus.rs`、`crates/sico-process-provider/tests/provider_corpus.rs` | 负语料 + 字面 argv + 零孤儿 + 确定性 + 无 host 文本 |
| 单测 | `process_host.rs::tests`（`#[cfg(test)] mod`） | `max_child_procs` 上限、spawn/wait 注册表生命周期 |

## 2. 设计裁决：Option A — provider crate 独占 `unsafe`

平台 `unsafe`（Windows Job Object：`CreateJobObjectW`/`AssignProcessToJobObject`/`SetInformationJobObject`/`TerminateJobObject`/`QueryInformationJobObject`/`IsProcessInJob`，及 `CreateProcessW` 标志）**只**存在于 `crates/sico-process-provider`（`#[cfg(windows)] mod windows_job`，内含一个 `unsafe impl Send/Sync for Job`，注释说明「job 句柄单线程使用，Win32 job 调用线程安全」）。`runner/sico-runner` 保持 `#![forbid(unsafe_code)]`，通过 provider 的**安全公开面**消费：无裸句柄、无 `unsafe fn`、无 Win32 类型外泄。这与 ADR-0013 `sico-automation-host`、ADR-0018 `sico-ui-renderer-d2d` 的「平台 `unsafe` 隔离 + 公开面安全」模式一致。

**容器层次**（ADR-0021 D5）：每 **RUN** 一个外层 Job（run job 即 run 拆除原语）；每 **CHILD** 一个嵌套 Job（Windows 8+ 嵌套 job），子进程以 `CREATE_SUSPENDED` 创建 → 挂到 run job → 挂到自身嵌套 job → 恢复，杜绝 spawn-to-assign 窗口内的孤儿。`RunScope::teardown()` = `TerminateJobObject(run job)`；`Spawned::terminate_tree()` = `TerminateJobObject(child job)`。

## 3. 字面 argv：无 shell、无命令字符串

RFC-0061 目标「**no command-string path, ever**」（ADR-0021 D1/D3）：不存在接受命令字符串的 host 调用，`cmd /c`、`powershell -Command`、`sh -c` 不可达；`argv` 是 `list<string>` 字面字节，host 从不再分词、不引用/去引用、不解释元字符。白名单 grant 形态为 `--allow-exec ALIAS=PATH`（**别名**，非路径、非命令）；`--exec-sha256 ALIAS HEX` 为可选摘要 pin；两者都在运行前解析。

**证明 `literal_argv_survives_the_shell_free_typed_path`**（`process_corpus.rs:511`）：以 `argv_probe` 为白名单，逐字节回显每个 argv slot 的 `index:len:bytes`。输入八个注入 token：`a; rm -rf /`、`x && y`、`a|b`、`` `whoami` ``、`$(ls)`、`back\slash`、`-e`、`line1\nline2`。若经过 shell，`a; rm -rf /` 会被再分词为两条命令；断言输出与逐 token 期望**逐字节相等**，即 host 传递了一个字面参数。`run_live_processes == 0` 亦断言（运行后无孤儿）。

## 4. 零孤儿 / 整树拆除（Windows Job Object）

**证明 1 `timeout_tears_down_subtree_and_reports_timed_out`**（`process_corpus.rs:418`）：60 秒 `ping -n 60 127.0.0.1` + 300ms 每子进程墙钟上界 → 界触发、子树拆除并 reap，记录报告 `timed_out = true`，且 `run_live_processes == 0`（**零孤儿**）。

**证明 2 `grandchild_is_killed_with_parent_zero_orphans`**（`provider_corpus.rs`）：`process_helper` 派生孙进程后杀父，断言孙亦被终止、`assigned_process_count() == 0`（嵌套 job 携带全部后代）。

**证明 3 `dropping_the_run_scope_terminates_the_whole_tree`**（`provider_corpus.rs`）：drop `RunScope` 即 `TerminateJobObject(run job)`，断言树被整棵终止。`create_teardown_is_idempotent_and_safe` 证明 `teardown()` 幂等且安全。

## 5. 有界捕获 + M9 流式 + 退出状态 + 确定性诊断

- **有界捕获**：`run` 在 `MAX_CHILD_CAPTURE_BYTES`（1 MiB）下捕获；流越界 → `resource-limit` 且**不返回退出记录、不截断**。`capture_overflow_is_resource_limit_and_never_truncates`（`process_corpus.rs:460`）用 2 MiB stdout 子进程断言 `Err(ResourceLimit)`。
- **M9 流式**：`spawn` 返回 `child` resource（每 spawn 一个 owned 句柄，随 Store 消亡）；`wait`/`kill` 取消感知。缺省 `stdout`/`stderr` 句柄 = 捕获即弃（仍排入有界缓冲，越界 → `resource-limit`，无第三行为）。`spawn_stream` 接线至 `StreamDest` 路由（`process_host.rs:832`）。
- **退出状态**：`exit-status { code: s64, signal: option<u64>, stdout, stderr, wall-ms, timed-out }`。子进程自身 OS 退出码**原样**透传，**不**重映射到 guest Script 退出码空间（合法 guest 退出 0..=119，host/工具结果 120..=127）。Windows 底面上无 signal-killed 子进程 → `signal` 恒 `none`；`wall-ms` 是 run 单调钟时长（RFC-0062），非 host 墙钟文本。
- **确定性**：`deterministic_exit_records_across_two_runs`（`process_corpus.rs:551`）断言同一子进程两次运行的 `code`/`signal`/`stdout`/`stderr`/`timed_out`/`run_live_processes` 全部一致（`wall_ms` 是单调**时长**，非字节冻结——RFC 主张确定性顺序，不主张冻结时长）。
- **诊断无 host 文本**：`refusal_diagnostics_carry_no_host_text`（`process_corpus.rs:584`）用已删除 grant（→ `not-found`）与越界 cwd（→ `escape`）断言类字符串稳定、有界、不含路径/host 文本（ADR-0021 D8）。

## 6. 负语料（类型化、稳定码）

`process_corpus.rs` 共 24 条，全绿。代表性负例（全部为类型化 `Err`，非 panic、非回退、非静默截断）：

| 语料 | 断言 |
|---|---|
| `exec_grant_refusals_are_typed_and_never_store` | 未授权别名 → `Denied`，且**不**入 Store |
| `exec_pin_refusals_are_typed` | pin 不匹配 → `PinMismatch` |
| `exec_allowlist_limit_plus_one_is_a_typed_refusal` | 第 257 个 grant → 类型化 `Limit` |
| `ungranted_alias_is_denied` / `path_shaped_alias_is_denied` | 别名形状不是路径；未授权 → `Denied` |
| `missing_path_is_not_found` | 白名单路径消失 → `NotFound` |
| `digest_pin_mismatch_is_pin_mismatch` | 摘要 pin 不一致 → `PinMismatch` |
| `empty_argv_and_nul_are_invalid_input` | 空 argv / NUL → `InvalidInput` |
| `argv_limit_plus_one_is_resource_limit` | 第 1025 个 slot → `ResourceLimit` |
| `cwd_escape_cases_are_escape` | `..`/绝对路径/`:`/`\` → `Escape` |
| `empty_write_root_grant_is_denied` | 空写根 grant → `Denied` |
| `ungranted_env_key_and_secret_are_denied` | 白名单外 key / Host 秘密 → `Denied` |
| `pre_cancelled_run_returns_cancelled` | 预取消 → `Cancelled` |
| `env_leak_is_absent_from_child_environment` | 子进程环境无泄漏 |
| `capture_overflow_is_resource_limit_and_never_truncates` | 2 MiB → `ResourceLimit` |

生命周期与「不得挂死」语料（`process_corpus.rs`，非拒绝类：断言 typed 退出记录 + `run_live_processes == 0`）：`positive_run_returns_exit_status`（`ping -n 1 127.0.0.1` → code 0、stdout 非空）、`timeout_tears_down_subtree_and_reports_timed_out`（60s 子进程 + 300ms 界 → `timed_out`）、`stdin_write_does_not_deadlock_a_child_that_writes_stdout_first`（r1 P1-1A：先写 stdout 再读 stdin 的子进程 + 8 KiB stdin，断言 8192 输出 + 8192 回显）、`grandchild_holding_stdout_is_torn_down_not_hung`（r1 P1-1B：父进程退出而孙进程仍持有继承的 stdout，reap 后拆树使管道 EOF）、`large_stdin_never_read_is_timed_out_not_hung`（r2 P1：**256 KiB stdin 交给永不读 stdin 的 `--sleep-ms 30000` 子进程 + 300ms 超时 → 必须返回 `timed_out`，当前实现挂死**）、`empty_stdin_reads_to_eof_and_exits_zero`（r3 P1：**空 stdin 交给读 stdin 到 EOF 的 `--echo-stdin` 子进程 → 必须 code 0、空 stdout、不超时、零孤儿；旧实现因永不关闭写端而阻塞到超时，误报 `timed_out` + code 1**）。另有 lib 单测 `spawn_large_stdin_never_read_is_timed_out_not_hung` 覆盖 `spawn` 路径的同构情形。

provider 语料（5 条，`provider_corpus.rs`）：`create_teardown_is_idempotent_and_safe`、`child_is_contained_and_teardown_kills_it_with_zero_orphans`、`grandchild_is_killed_with_parent_zero_orphans`、`dropping_the_run_scope_terminates_the_whole_tree`、`literal_argv_reaches_the_child_byte_exact`。

lib 单测（6 条，`process_host.rs::tests`）：`max_child_procs_cap_refuses_at_n_plus_one`（`DEFAULT_MAX_CHILD_PROCS + 1` → `ResourceLimit`）、`spawn_registers_and_wait_reaps`（spawn 注册、wait 收割、注册表归零）、`run_clock_exhausted_is_resource_limit`（run 时钟在预检处已耗尽 → `ResourceLimit`，见 §11 P2-1）、`spawn_large_stdin_never_read_is_timed_out_not_hung`（spawn 路径 256 KiB 不读 stdin + 300ms 超时 → `timed_out`，见 §11 P1 r2）、`spawn_without_stdin_closes_the_write_end_and_exits_zero`（spawn 无 input-stream → 写端关闭，`--echo-stdin` 读到 EOF 退出 0、不超时、注册表归零，见 §13 P1 r3）、`late_wait_cannot_rebase_the_spawn_deadline`（spawn 后 sleep 500ms 再 `wait`，断言 wait 自身 <150ms 返回 `timed_out` 且 `wall_ms >= 500`，见 §13 P2-1 r3）。

**关于「span」**（评审 P2-7 澄清）：RFC-0061 的 stable code/span 要求中，`process-error` 的八种判别符在本层是**运行时类型化**值（`process_host.rs` 的 `ProcessErrorWit`，即 WIT `enum process-error`），逐次调用只能给出 typed code；**源码 span 属编译期诊断**，本 host 层没有源码位置可指向。可展示的 span 将在 `sico-package` 能力臂（`sico:script/process@1.2.0 -> process.spawn`）落地、由 `sico check`/`sico build` 在编译期给出 import 位置时才有意义。本 STEP 冻结的是 **typed code 的稳定性**（`refusal_diagnostics_carry_no_host_text` 语料逐码断言），span 不属本层。

## 7. M10 可观测事件：本轮零事件（安全），专项事件列为后续

`process_host.rs` **不发射任何可观测事件**：全文件无 `EventQueue`/`EventRedactor`/`redact` 调用点。可观测事件流唯一来源是 `lib.rs::execution_events()`（`EventQueue` 仅由该函数填充），它只从 `ObservedRun`（guest 通道）读取。因此：

- process host 侧**没有任何字节跨越可观测边界** —— 不存在可泄漏秘密的路径（`no secret can leak through a path that doesn't exist`）；
- 任何 process 输出若进入可观测流，只经「返回组件 → 作为 guest 通道输出被发射」这一既有路径，而该路径**已**强制过 `EventRedactor`（`execution_events` 的 `emit_channel` → `queue.push_output(captured, redactor)`）。

**后续（已记录，未在本轮实现）**：一个每 run 的 `process-*` 事件（别名、argv slot 数、退出码、`wall_ms`、stdout/stderr 字节数）需把 `EventQueue` + 一个 `EventRedactor` 实例穿进 `RunState`（`RunState` 当前无队列字段；`EventRedactor` 是 object-safe，可行但涉及公开 `execution_events` 签名与 `EXECUTION_EVENT_SCHEMA` 允许 kind 的契约变更）。本轮按「零事件即安全」收口，不宣称已发射。**该 descope 已按评审 P2-3 另行登记 `tower.finding`**（id 见 §11 行 P2-3；内容写明 descope 原因与后续路径）。

## 8. 验证：精确命令与退出码

平台：Windows x64，工具链 `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`，cargo `$USERPROFILE/.cargo/bin/cargo.exe`。均在 worktree `wt-28` 执行。

| 命令 | 结果 |
|---|---|
| `cargo test -p sico-process-provider --test provider_corpus`（根 workspace） | **5 passed; 0 failed**（`finished in 0.82s`；含零孤儿×2、字面 argv byte-exact、teardown 幂等） |
| `cargo build -p sico-process-provider --bins`（根 workspace） | `Finished dev in 1.56s`（`argv_probe`、`process_helper` 夹具 bin） |
| `cargo check --all-targets -p sico-process-provider`（根 workspace） | **EXIT=0，零错误、零警告** |
| `cargo test --test process_corpus`（`runner/sico-runner`） | **24 passed; 0 failed**（`finished in 2.31s`；含 r1 两条 P1-1 语料、r2 一条大 stdin 超时语料与 r3 一条空 stdin 语料） |
| `cargo test --lib process_host`（`runner/sico-runner`） | **6 passed; 0 failed**（`finished in 1.08s`；含 r1 run 时钟预检、r2 spawn 路径大 stdin 超时、r3 空 stdin 关闭与 spawn deadline 判别） |
| `cargo check --all-targets`（`runner/sico-runner`） | **EXIT=0，零错误、零警告**（`Finished dev in 16.87s`） |
| `git diff --check dev...HEAD` | **exit 0**（无空白错误；未提交工作区亦 exit 0，仅 CRLF→LF 信息警告） |

## 9. 残余与未验证（诚实声明）

1. **Unix 路径未从本机运行验证**：`cfg(unix)` 的 `kill(-child-pgid)`/进程组拆除与新增的 `Drop for Spawned` backstop**只编译未运行**（本机为 MSVC Windows）。RFC-0061 已声明 Unix 侧一个 `setsid`/`setpgid` 脱离子进程组的后代可逃逸；Windows 嵌套 job 无此逃逸。Unix 行为需在 Linux/CI 主机复证（外部依赖，非本轮可完成）。
2. **Unix run 级 registry 扫描点未在本机执行**（评审 P2-2 的残余）：代码层面已闭合 —— `Spawned::drop` 对任何被 drop 而未 reap 的 child 调 `terminate_tree()`，`link_process` 的 resource-drop hook 亦已 `terminate_tree()`；两者叠加使「句柄活着直到 Store drop」这一 Unix 窗口由资源表析构时的 `Spawned::drop` 兜住。该路径在 Unix 上的**运行时行为**未在本机复证（无 Unix 主机），Windows 上 Drop 幂等且与 run-job 关闭叠加。
3. **`sico-package` 能力臂未实现**：`crates/sico-package/src/lib.rs::capabilities_for_imports` **尚无** `sico:script/process@1.2.0 -> process.spawn` 映射，故包级 import 目前被拒为 `UnknownCapability`（default-deny，RFC-0017）。runner 级证据用直接编码的 Program Component（与 `http@0.2.0`、`env@1.2.0` runner 夹具同技）。已按出域记 `tower.finding`（sico-package 能力臂），该臂落地时一并补编译期 span（§6）。
4. **全 workspace 套件与 `selfhost_compiler` 未跑**：仅跑 provider crate + runner workspace 的相关目标；全 workspace 与自举轨不在本轮范围，会耗时数十分钟且与本特性无关。
5. **M10 `process-*` 事件未发射**：见 §7（零事件即安全；专项事件为后续，已按 P2-3 登记 `tower.finding`）。
6. **观察项（评审非阻塞，如实记录，本轮未做）**：(a) captured `run` 的子进程不进 registry，`--max-child-procs` 不把 captured 子进程计入 —— 与「max concurrently live children」措辞不完全一致（store 单线程故并发受限）；(b) `ExecGrants::grant` 的 reparse-point 检查在 `canonicalize` 之后基本是死代码（symlink 已被解析）；(c) WIT ABI 只由 `run_captured_for_corpus` 在 ABI 之下驱动，无任何 linked component 走 `func_wrap` 的真实 Lift/Lower —— 与 `sico-package` 能力臂同批补；**已由 STEP-0737 闭合**（2026-12-16，分支 `feat/process-abi-proof-real-wit-lift-lower-pr`，merge `d8829a5`；详见 `docs/evidence/m28/step-0737-process-abi-lift-lower-proof.md`）：一个直接编码的 Program Component 导入 `sico:script/process@1.2.0`，经真实 `func_wrap` 链接驱动 `process.run`，真实 Lift 的 `capture-options` 与真实 Lower 的 `exit-status`+`process-error` 跨界；七条实跑测试中四个类型化拒绝按判别式钉住（`denied`/`not-found`/`resource-limit`/`escape`），另有两条「ABI 路径不可泄漏」证明；判别性经两条 revert-red 周期实跑（周期 A 移除 `run` 链接 → 0 passed/7 failed；周期 B 放宽 argv slot 上界 → 6 passed/1 failed；恢复 → 7 passed/0 failed）；(d) `read_captured`/`drain_done` 与三个 stdin 写线程 join 点（`run_capture` 的 stdin join、`child_wait` 的 stdin join、resource-drop hook 的 stdin join）都无绝对 deadline：Windows 上 reap 后 `terminate_tree()` 关闭整棵树管道使这些路径不可达，Unix 上 `setsid` 逃逸（§9.1）的子孙仍可让捕获收尾/join 挂住 —— 需 Unix 主机复证（外部依赖）。代码注释「the join … is bounded」已按 r3 观察项改为平台限定（`HostChild::stdin_join` 文档与 `pump_stdin` 处注释现仅对 Windows 成立；Unix 未证明）。
7. **`tests/ui_idle_wait.rs` 未触碰**：本轮无此文件（该文件不在 wt-28，属其他工作树既有未提交内容）。

## 10. 文件清单（本轮提交）

新增：`crates/sico-process-provider/{Cargo.toml, src/lib.rs, src/bin/argv_probe.rs, src/bin/process_helper.rs, tests/provider_corpus.rs}`、`wit/script-process-v0/process.wit`、`runner/sico-runner/tests/process_corpus.rs`、本文档。
修改：根 `Cargo.toml`/`Cargo.lock`、`runner/sico-runner/{Cargo.toml,Cargo.lock,src/grants.rs,src/limits.rs,src/process_host.rs,src/lib.rs,src/main.rs}`。
未改：`wit/script-profile-v1/world.wit`、`crates/sico-package/**`、`runner/sico-runner/src/ui.rs`、`crates/sico-ui-renderer-d2d/**`、`tests/ui_idle_wait.rs`、`docs/STATUS.md`（合并门由 tower 更新）。

## 11. r1 复审修复（fix-then-merge）

评审（`.tower/comms/reviews/review-feat-m27-h2b-process-1-allowlisted-subprocess-m28-process-review-r1-r1.md`，`p1-1items / fix-then-merge`，reviewed commit `7eade90`）的阻断项与 P2 逐条处理如下。

| 项 | 问题 | 修复 | 证明 |
|---|---|---|---|
| **P1-1A**（阻塞） | `run_capture` 在启动 drain 线程**之前** `write_all(stdin)`：子进程先写 stdout 再读 stdin 时互锁，且此时 timeout/cancel 均未生效 | 先 `drain_captured(stdout)`/`drain_captured(stderr)`，**之后**再写 stdin | 新语料 `stdin_write_does_not_deadlock_a_child_that_writes_stdout_first`（helper `--stdout-then-stdin 8192` + 8 KiB stdin，断言 8192 输出 + 8192 回显） |
| **P1-1B**（阻塞） | `read_captured` 用 `rx.recv()` 等 EOF；父进程把 stdout 句柄继承给孙进程时 reap 后永不等，timeout/cancel 不覆盖 | reap 后 `spawned.terminate_tree()` 关闭整棵子树管道；`read_captured` 改为 `recv_timeout(2ms)` + 取消感知，取消中收尾 → typed `cancelled` | 新语料 `grandchild_holding_stdout_is_torn_down_not_hung`（helper `--grandchild-detach 30000`，断言 typed 记录 + `run_live_processes == 0`） |
| **P2-1** | RFC 的 run 时钟预检不存在，文档过度声称 | `ProcessRunState::with_run_budget`（run 墙钟预算，`RunnerLimits::timeout`）；`validate` 取 `min(child, remaining)`，`remaining == 0` → typed `resource-limit`；该 deadline 同时是 `wait_child` 的上界 | 新 lib 单测 `run_clock_exhausted_is_resource_limit`；`grants.rs` 的 `ResourceLimit` 文档「RUN clock exhausted at the pre-check」**现已与实现一致** |
| **P2-4** | sha256 摘要 pin 用 `std::fs::read` 全量读入可执行文件，无上界，每次 spawn 触发 | 改为 64 KiB 固定 buffer 流式 hash（`File` + `update`），内存上界固定 | 现有 `digest_pin_mismatch_is_pin_mismatch` 仍绿（pin 语义不变） |
| **P2-5** | provider 在 `command.spawn()?` 之后才建 per-child job；`Job::create` 失败时 suspended 子进程被 drop，既不 resume 也不 terminate → 永久孤儿 | `Job::create` 失败路径先 `child.kill()` 再返回错误 | `provider_corpus` 5 条仍绿；失败路径在 Windows floor 上无法真实复现（需 job 创建失败），此为代码层面闭合 |
| **P2-9** | `pump_stdin` 超过 1 MiB 静默 `break`，与「never a silent truncation」不一致 | `pump_stdin` 返回 `Result<_, ProcessError>`，越界 → typed `resource-limit`；`spawn_stream` 拒绝时拆树、移除句柄与注册表项，不留活子进程 | `--max-child-procs`/capture 同类纪律一致；流式 stdin 路径经 `route_channel` 先启动 drain |
| **P2-6** | env-leak 语料只断言退出 0，未证明「未授权 key 不在子进程环境里」 | 语料追加：`--env PATH`（未授权 key）断言 helper 输出 `ABSENT\n` | `env_leak_is_absent_from_child_environment`（扩展后仍绿） |
| **P2-8** | `child_wait` 文档称幂等但只缓存 `Ok`；首次 `Err` 后第二次恒为 `cancelled` | 缓存整个 `result`（记录或拒绝），二次 `wait` 返回**同一**记录或**同一** typed refusal | `HostChild::outcome` 文档与实现一致 |
| **P2-2** | Unix run 级 registry 从未被扫描（`RunScope::teardown()` 在 Unix 是 no-op） | 代码层面新增 `impl Drop for Spawned { terminate_tree() }`：任何被 drop 而未 reap 的 child（guest drop 句柄、Store drop 时资源表析构、spawn 失败路径）一律拆树。Unix 上 `kill(-child-pgid)` 因此成为 run 级 backstop | 本机 MSVC 无法运行 Unix 分支（见 §9）；Windows 上该 Drop 幂等且与 resource-drop hook 叠加 |
| **P2-3** | M10 `process-*` descope 缺一条 finding | 已 `tower.finding` 登记（descope 原因 + 后续路径），见 §7 | 本文件 §7 |
| **P2-7** | 证据对 mission 的 span 要求沉默 | 已在 §6 明确：span 属编译期诊断，本层只有 typed code，随 `sico-package` 能力臂落地 | 本文件 §6 |

## 12. r2 复审修复（fix-then-merge）

评审（`.tower/comms/reviews/review-feat-m27-h2b-process-1-allowlisted-subprocess-m28-process-review-r2-r1.md`，`p1-1items / fix-then-merge`，reviewed commit `ee11912`）的阻断项与 P2 逐条处理如下。

| 项 | 问题 | 修复 | 证明 |
|---|---|---|---|
| **P1**（阻塞，r2） | r1 只修掉「先起 drain 线程」的互锁一半；**stdin 写仍内联在 `wait_child` 之前**，子进程不读 stdin 时写端在 ~64 KiB 管道缓冲填满后永久阻塞，timeout/cancel 永不求值（`spawn` 的 `pump_stdin` 同构，`spawn` 自身不返回）。复审实跑复现：64 KiB stdin + 300ms → `timed_out` 正常；256 KiB / 1 MiB + 300ms → 6s 不返回 | `run_capture` 把 stdin `write_all` 放**独立线程**，reap + `terminate_tree` 之后 join；`pump_stdin` 把写放线程并存 `HostChild.stdin_join`，`child_wait` 在 reap 后 join（`stdin_join` 字段由此从死状态落地，见 P2-3） | 新语料 `large_stdin_never_read_is_timed_out_not_hung`（**256 KiB 不读 stdin + 300ms → 返回 `timed_out`，零孤儿**）与 lib 单测 `spawn_large_stdin_never_read_is_timed_out_not_hung`（`spawn` 路径同构）均实跑绿 |
| **P2-1** | `wait_child` 的 deadline 从 wait 调用起算，不是 spawn 起算：spawn 后过一会儿才 wait 的子进程拿到一次「新鲜」timeout；一次阻塞 `child.wait()` 可超出 run 墙钟上界最多一个 run budget | `HostChild` 新增 `spawn_deadline: Instant`（spawn + 有效 timeout，再被 run 时钟钳制，见 `child_deadline`）；`wait_child` 入口用 `min(spawn_deadline, run_deadline)` 的**剩余**时长 | `late_wait_cannot_rebase_the_spawn_deadline`（r3，§13）区分新旧实现：spawn `ping -n 30`（300ms 界）后 sleep 500ms 再 `wait`，断言 wait 自身 <150ms 返回 `timed_out` 且 `wall_ms >= 500`（wait 起算的实现会再等 ~300ms）；`run_clock_exhausted_is_resource_limit` 保持绿。r2 所引 `spawn_large_stdin_never_read_is_timed_out_not_hung` 是 spawn 后**立即** wait（微秒级间隔），**不**覆盖 spawn→wait 间隙 —— r3 更正 |
| **P2-2** | 证据 §0/§6 计数（20/2）与 §8 实跑（22/3）自相矛盾 | §0/§6 改 23/5/4，§8 改 23/4，并把 r1 两条 P1-1 语料与 r2 一条大 stdin 语料写入 §6 | 本文档 §0/§6/§8（**r2 时点值**；r3 起为 24/5/6，见 §13 P2-3） |
| **P2-3** | `stdin_join` 恒为 None 的死状态 | 由 P1 的修法落地：`pump_stdin` 存写线程句柄，`child_wait`/resource-drop 各自 join | `spawn_large_stdin_never_read_is_timed_out_not_hung` |

**观察项（非阻塞，写入 §9 残余）**：`read_captured`/`drain_done` 没有绝对 deadline —— Windows 上 reap 后 `terminate_tree()` 关闭整棵树管道使该路径不可达；Unix 上 `setsid` 逃逸（§9.1 已声明）的子孙仍可让捕获收尾挂住，需在 Unix 主机复证；captured `run` 的子进程仍不进 registry（§9.6(a) 已如实记录）。

## 13. r3 复审修复（fix-then-merge）

评审（`.tower/comms/reviews/review-feat-m27-h2b-process-1-allowlisted-subprocess-m28-process-review-r3-r1.md`，`p1-1items / fix-then-merge`，reviewed commit `de020a7`）的阻断项与 P2 逐条处理如下。

| 项 | 问题 | 修复 | 证明 |
|---|---|---|---|
| **P1**（阻塞，r3） | 空/缺省 stdin 时 host 从不关闭子进程 stdin 写端：`run_capture`/`spawn_stream` 只在非空 stdin 时 take 写端；provider 无条件 `Stdio::piped()` → 子进程 stdin 是「无写入者、永不 EOF」的管道。RFC-0061 明文「Absent stdin means the child reads empty stdin. There is no third behaviour.」，当前实现恰为被禁的第三种行为 | `run_capture` 在 `options.stdin.is_empty()` 分支 `drop(spawned.child.stdin.take())`；`spawn_stream` 在 `stdin == None` 时登记句柄后立即从 table 取走并 `drop`。两条路径都在 spawn 返回前关闭写端 → 读 stdin 到 EOF 的子进程（grep/cat/sort 型 filter）立即收到 EOF | 新语料 `empty_stdin_reads_to_eof_and_exits_zero`（`run(helper, ["--echo-stdin"], stdin=[], 3000ms)` → code 0、空 stdout、`!timed_out`、零孤儿；旧实现 `timed_out` + code 1）与 lib 单测 `spawn_without_stdin_closes_the_write_end_and_exits_zero`（spawn 无 input-stream 同构）均实跑绿 |
| **P2-1** | spawn 绝对 deadline 修复无判别性测试：现有 lib 单测在「换回 wait 起算」后仍全绿，证据 §12「证明」列高估覆盖 | 新 lib 单测 `late_wait_cannot_rebase_the_spawn_deadline`（spawn `ping -n 30`（300ms 界）→ sleep 500ms → `child_wait`，断言 `timed_out` 且 wait 自身 <150ms 返回、`wall_ms >= 500`） | 实跑绿；行级 revert 修复（`child_wait` 改回 wait 起算）该测试变红（wait 再等 ~300ms），见下方「判别性」 |
| **P2-2** | 证据文档 §11 被插在 §6 与 §7 之间，章节顺序错乱 | §11 移回 §10 之后、§12 之前 | 本文档章节顺序（§0–§13 递增，交叉引用不变） |
| **P2-3** | 语料计数在 §12 仍为 23/5/4 | §0/§6/§8 全部改为 **24/5/6**（新增 corpus 1 条 + lib 2 条）；§12 保留 r2 时点值并注明「r3 起为 24/5/6」 | 本文档 §0/§6/§8 |

**观察项（非阻塞，本轮做）**：stdin 写线程的第三个 join 阻塞点（`run_capture` 的 stdin join、`child_wait` 的 stdin join、resource-drop hook 的 stdin join）已补进 §9(d)；`HostChild::stdin_join` 文档与 `pump_stdin` 处注释「the join … is bounded」已改为平台限定（仅 Windows 由 `terminate_tree()` 关管道保证；Unix 未证明）。

**判别性（revert-变红）验证**：三处新验证均以行级 toggle 临时还原旧行为后实跑确认变红，随即恢复修复行（未用 `git checkout`，已提交内容未变）：
- P1 `run_capture`：去掉 `else` 分支的 `drop` → `empty_stdin_reads_to_eof_and_exits_zero` 变红（panic 于 `process_corpus.rs:495`，`timed_out`）。
- P1 `spawn_stream`：去掉 `else` 分支的 `drop` → `spawn_without_stdin_closes_the_write_end_and_exits_zero` 变红（`assertion left == right failed: reading to EOF … left: 1, right: 0`）。
- P2-1 `child_wait`：`spawn_deadline.saturating_duration_since(now)` 改回 `Duration::from_millis(300)`（wait 起算）→ `late_wait_cannot_rebase_the_spawn_deadline` 变红（`elapsed 304.9217ms`，越过 150ms 断言）。
