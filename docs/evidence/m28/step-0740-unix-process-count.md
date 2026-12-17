# STEP-0740 — M54 证据：实现真实的 Unix `RunScope::assigned_process_count`（替换 `cfg(unix)` 常量零）

日期：2026-12-17。任务：M54（分支 `feat/unix-process-count-implement-real-assign`，worktree `wt-54`，base `dev` = `95aea53`）。本轮交付：**把 `RunScope::assigned_process_count()` 的 `#[cfg(unix)]` 臂从常量 `Ok(0)` 换成真实计数**，使 M28 门 3 的 Linux 零孤儿断言不再对着常量断言（M37 finding 1 的空洞断言），并给出「revert-red → GREEN」「非常量」「Linux 全量套件」三组可复核证明。

M37 finding 1 原文：`RunScope::assigned_process_count()` 在 `#[cfg(unix)]` 下无条件返回 `Ok(0)`（`crates/sico-process-provider/src/lib.rs:165-178`），于是 Linux 零孤儿断言（`provider_corpus.rs:88`，`"scope never reached N processes; count=Ok(0)"`）对常量零断言，永远到不了 1/2，3 条失败是空洞常量而非真实泄漏。owner 裁决：**实现真实计数**，不收缩 Windows-only 声明；若计数不可达（如沙箱无 cgroup），停止并上报，由 tower 收窄 RFC-0061 证据域。

## 0. 契约：实现前先声明 `assigned_process_count` 要求的意义

（依任务 1，先读 Windows 臂与 RFC-0061 证据、后写代码。以下为写码前固定的契约。）

**要求意义**：`assigned_process_count()` 返回该 run scope **当前拥有（assigned）的存活进程数**，且须与平台包含原语在拆除时能达及的集合一致：

- **Windows 语义**（`windows_job::Job::assigned_process_count`，`NumberOfAssignedProcesses`）：run job 内全部存活进程 = 直接子进程 + 全部后代（job 继承）。这是 `QueryInformationJobObject(JobObjectBasicProcessIdList)` 的计数；`ERROR_MORE_DATA` 时计数域仍有效，故零孤儿证明可断言拆除后为空树。
- **Unix 等价集合**：每个 `spawn()` 的子进程以 `setpgid(0,0)` 自建进程组（`pgid == child pid`），后代继承该组（除非 `setsid` 逃逸，RFC-0061 已声明）。因此 scope 拥有的集合 = **每个已 spawn 子进程所在进程组内的全部存活成员**。这正是 `kill(-child-pgid)` 能达及、`terminate_tree` 能拆除的集合。
- **零孤儿证明的判据**：`0` 必须只意味着「scope 拥有空树」。常量 `Ok(0)` 在「树非空」时也返回 0，故无法区分「无孤儿」与「无法观察孤儿」——这正是 M37 finding 1 的缺陷。
- **错误语义**：计数无法确定时必须返回**类型化错误**，绝不伪造零（与 Windows 臂「查询失败 → `Err`」一致）。
- **僵尸排除**：`/proc/<pid>/stat` 状态字段为 `Z`/`X`（退出未 reap）的进程**不计为存活**——`terminate_tree` 后孙进程常以僵尸残留（容器 PID 1 无 subreaper），若计入则零孤儿断言永远失败（M37 驱动的僵尸误计即此）。

## 1. 环境与工具链（实际使用）

| 项 | 值 |
|---|---|
| 镜像 | `docker.1panel.live/library/rust:1.100`，digest `sha256:df62ac7989cb1de3fe91497ed50fdb5148534baafcb75bdabef0a5f7b965f7a2`（本机已有，未重新拉取；与 M37/M53 同镜像） |
| 容器 | `sico-unix-count`（新建；worktree `wt-54` 以 `:ro` 挂到 `/workspace`，复用命名卷 `sico-cargo`/`sico-rustup`；构建产物在容器内 `CARGO_TARGET_DIR=/tmp/t-count`，不进仓库） |
| 容器内核 | `Linux 2f3840a6d0e8 6.18.58.1-microsoft-standard-WSL2 #1 SMP PREEMPT_DYNAMIC Tue Oct 27 00:24:11 UTC 2026 x86_64 GNU/Linux` |
| 工具链 | 仓库 `rust-toolchain.toml` 解析：`rustc 1.100.0 (0ef1bc386 2026-11-09)`、`cargo 1.100.0 (3acc79c0c 2026-11-05)`（实测 `cd /workspace && rustc --version`；镜像默认 1.100.1 未参与构建） |
| Docker Desktop | 29.10.2（WSL2 后端；本轮启动 daemon，20s 内上线，`docker info` 成功） |
| 注入 | 未注入 `TMPDIR`/`TMP`/`TEMP`（Docker Desktop 会把注入值改写到主机 `%TEMP%`，只读挂载上会失败——M37/M53 已记录） |

## 2. 实现（`crates/sico-process-provider/src/lib.rs`）

### 2.1 `RunScope` 增加 Unix 侧注册表

```rust
pub struct RunScope {
    #[cfg(windows)] job: Job,
    /// Unix: 该 run spawn 的进程组（pgid == 直接子进程 pid，每组一个）。
    /// scope 拥有这些组；assigned_process_count 统计这些组的存活成员。
    /// 组空后剪枝，避免 pid 复用被误计。
    #[cfg(unix)] child_groups: Mutex<BTreeSet<u32>>,
}
```

`create()` 初始化 `Mutex::new(BTreeSet::new())`；`spawn_unix` 在 `command.spawn()` 成功后调用新增的 `RunScope::register_child_group(child_pgid)`（`pgid == child.id()`）。注册时机安全：Rust 的 fork+exec 路径在 `pre_exec`（`setpgid`）与 `exec` 完成后才从 `spawn` 返回，故返回时子进程已在自己的进程组内，无「spawn 未完成即注册」窗口。

### 2.2 `assigned_process_count` 的 `#[cfg(unix)]` 臂

```rust
let mut groups = self.child_groups.lock()...?;      // 注册表中毒 → 类型化 Err
let snapshot: Vec<u32> = groups.iter().copied().collect();
if snapshot.is_empty() { return Ok(0); }            // 未 spawn 任何子进程 → 真 0（非伪造）
let (count, alive) = crate::unix::count_live_group_members(&snapshot)?;
if alive.len() < snapshot.len() { groups.retain(|pgid| alive.binary_search(pgid).is_ok()); }  // 剪枝空组
Ok(count)
```

### 2.3 `unix` 模块：`/proc` 扫描（`count_live_members` / `read_group_and_state`）

- `count_live_group_members(pgids)`：对每个组调用 `count_live_members`，累加存活数并报告仍存活的组；`u32` 上溢 / 组大于 `u32` 时类型化 `Err`。
- `count_live_members(pgid)`：`read_dir("/proc")` 失败 → `Err`（**计数不可得即拒绝，不伪造**）；单个条目读取失败（进程在 readdir 与 stat 之间退出）→ 跳过，非错误。
- `read_group_and_state(path)`：解析 `/proc/<pid>/stat` 字段 3（state）与字段 5（pgrp）。`comm` 可含空格与 `)`，故从最后一个 `)` 之后切分。`state ∈ {Z, X}` → 不算存活。
- 非 Linux Unix（无 `/proc`）→ `read_dir` 失败 → 类型化 `Err`，符合「计数不可得 → 拒绝」契约（本轮只在 Linux 上验证）。

`#[cfg(not(any(windows, unix)))]` 臂由 `Ok(0)` 改为 `Err(Unsupported)`（与 `contains()` 同臂一致；该平台 `create()` 本就拒绝，臂不可达但不再假报零）。

### 2.4 新增语料（`tests/provider_corpus.rs`）

- `observed_count(scope, expected)`：轮询 `assigned_process_count` 直至**等于** `expected`，返回实际观察值（打印为证据）。与既有 `wait_for_scope_count`（`>=`）不同，这是**相等**等待，证明探针报告树的精确大小。
- `assigned_process_count_tracks_live_processes_not_a_constant`：两棵独立树（各用独立 scope）——①单进程树观察值 =1；②子进程+孙进程两进程树观察值 =2；各自拆除后 =0；`assert_ne!(1, 2)`。**若探针按 spawn 数而非进程数计数，②会报 1（一次 spawn）而非 2，断言即红**——故非平凡。

## 3. revert-red：Linux 上断言「可以失败」（任务 3）

### 3.1 GREEN（真实实现，最终代码态）

命令（容器内；`CARGO_TARGET_DIR=/tmp/t-count`）：

```
cd /workspace && cargo test -p sico-process-provider --test provider_corpus -- --nocapture
```

退出码 **101**（套件整体；唯一失败见 §5）。计数相关断言全部通过，**退出码 0 的测试**：`create_teardown_is_idempotent_and_safe`、`literal_argv_reaches_the_child_byte_exact`、`child_is_contained_and_teardown_kills_it_with_zero_orphans`、`grandchild_is_killed_with_parent_zero_orphans`、`assigned_process_count_tracks_live_processes_not_a_constant`。

```
running 6 tests
test create_teardown_is_idempotent_and_safe ... ok
test literal_argv_reaches_the_child_byte_exact ... ok
test child_is_contained_and_teardown_kills_it_with_zero_orphans ... ok
test grandchild_is_killed_with_parent_zero_orphans ... ok
test assigned_process_count_tracks_live_processes_not_a_constant ... ok
test dropping_the_run_scope_terminates_the_whole_tree ... FAILED
test result: FAILED. 5 passed; 1 failed; 0 ignored
```

### 3.2 RED（临时把 `#[cfg(unix)]` 臂改回常量 `Ok(0)`，捕获后恢复）

仅替换 `assigned_process_count` 的 Unix 臂为 `{ let _ = self; Ok(0) }`（保留其余代码；`git diff` 于捕获后恢复为字节一致）。同命令：

**两种语料体均实跑（评审 r1 更正：明确哪套语料体产生哪个计数）：**

- **5 条语料体**（新增非常量语料之前）：退出码 **101**，**2 passed; 3 failed**，失败断言全部位于 `provider_corpus.rs:88:13`（`wait_for_scope_count` 的 panic）：`child_is_contained_and_teardown_kills_it_with_zero_orphans`（`scope never reached 1 processes; count=Ok(0)`）、`dropping_the_run_scope_terminates_the_whole_tree` 与 `grandchild_is_killed_with_parent_zero_orphans`（均 `scope never reached 2 processes; count=Ok(0)`）。
- **6 条语料体**（当前，含新增非常量语料）：退出码 **101**，**2 passed; 4 failed**（3.03s）。失败 = 3 条上述 `:88:13`，加新增 `assigned_process_count_tracks_live_processes_not_a_constant` 于 `provider_corpus.rs:110:13`（`observed_count` 的 panic，`last observed 0`）：

```
running 6 tests
test create_teardown_is_idempotent_and_safe ... ok
test literal_argv_reaches_the_child_byte_exact ... ok
test assigned_process_count_tracks_live_processes_not_a_constant ... FAILED
test child_is_contained_and_teardown_kills_it_with_zero_orphans ... FAILED
test dropping_the_run_scope_terminates_the_whole_tree ... FAILED
test grandchild_is_killed_with_parent_zero_orphans ... FAILED
thread 'assigned_process_count_tracks_live_processes_not_a_constant' panicked at crates/sico-process-provider/tests/provider_corpus.rs:110:13:
scope never reported 1 processes; last observed 0
thread 'child_is_contained_and_teardown_kills_it_with_zero_orphans' panicked at crates/sico-process-provider/tests/provider_corpus.rs:88:13:
scope never reached 1 processes; count=Ok(0)
thread 'dropping_the_run_scope_terminates_the_whole_tree' panicked at crates/sico-process-provider/tests/provider_corpus.rs:88:13:
scope never reached 2 processes; count=Ok(0)
thread 'grandchild_is_killed_with_parent_zero_orphans' panicked at crates/sico-process-provider/tests/provider_corpus.rs:88:13:
scope never reached 2 processes; count=Ok(0)
test result: FAILED. 2 passed; 4 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.03s
```

捕获后恢复真实实现（`git diff` 与 HEAD 零差异，无 `REVERT-RED TOGGLE` 残留）。此即 M37 观察到的空洞常量态（5 条语料体 2/3；M37 阶段 1 即为此态）。**判别性成立**：同一断言在常量零下 `count=Ok(0)` 永不达标（RED），在真实计数下达到 1/2（GREEN）——断言确实「可以失败」，不再是空洞。

## 4. 非常量证明：两个进程数 → 两个观察值（任务 4）

上述 GREEN 运行的 `--nocapture` 输出（`assigned_process_count_tracks_live_processes_not_a_constant`）：

```
observed count, one-process tree = 1
observed count, one-process tree after teardown = 0
observed count, two-process tree = 2
observed count, two-process tree after teardown = 0
```

单进程树报 `1`，两进程树（子+孙）报 `2`，各自拆除后报 `0`；`assert_ne!(1, 2)` 通过。**不是常量**。两值来自按组扫描 `/proc` 的**存活进程**计数，而非 spawn 次数（若按 spawn 计，两进程树会报 1）。

## 5. Linux 全量套件与残余断言（任务 5）

| 命令（容器内，`CARGO_TARGET_DIR=/tmp/t-count`） | 退出码 | 结果 |
|---|---|---|
| `cargo build -p sico-process-provider --bins` | 0 | 夹具 `process_helper`/`argv_probe` 构建成功 |
| `cargo test -p sico-process-provider --test provider_corpus -- --nocapture` | **101** | **5 passed; 1 failed**（5.04s；见下） |
| `cargo test -p sico-process-provider`（全 crate） | **101** | **5 passed; 1 failed**（同上；lib/bin 无其他测试） |
| `cargo check -p sico-process-provider --all-targets` | **0** | 零错误 |

**仍不能通过 / 不能失败的断言清单（如实）**：

1. **`dropping_the_run_scope_terminates_the_whole_tree`（`provider_corpus.rs:216-241`）在 Linux 上失败**，`provider_corpus.rs:237:21` `"child survived the run-scope drop"`。**这不是计数断言**：计数部分（`wait_for_scope_count(&scope, 2)`，:225）已通过；失败点是 drop `RunScope` 后子进程仍存活。机制（RFC-0061 + `lib.rs` 模块文档）：Unix 上 run 级拆除原语是 **runner 的 per-child 注册表**，`RunScope::teardown()` 在 Unix 是 **no-op**（`lib.rs:123-131`）；且本测试把 `spawned` 移出 scope 块外存活，故 `Drop for Spawned` 的 `terminate_tree()`（`lib.rs:239-247`）也不触发。**Windows 上该测试通过**（run job `KILL_ON_JOB_CLOSE` 在 scope drop 时整树终止）。该失败**先于我**（M37 阶段 1 即 2/3 失败，其中本测试在 :88 因常量零失败；现在失败点后移至 :237，是更精确的语义揭示而非回归）。**已按 out-of-scope 记 `tower.finding`**（§8.1）：修复需改变 Unix teardown 语义（scope drop 时 `kill` 各追踪组），属包含模型变更，非 M54 计数任务。
2. **僵尸不计入**：`terminate_tree` 后未 reap 的孙进程以 `Z` 态残留（容器 PID 1 无 subreaper），`read_group_and_state` 排除 `Z`/`X`，故零孤儿断言成立。这一排除依赖 `/proc/<pid>/stat` 状态字段，在非 Linux Unix（无 `/proc`）上计数为类型化 `Err`（§2.3）。
3. **clippy `-D warnings` 在本 crate 上已红（先于我），本轮净 +1**：`cargo clippy -p sico-process-provider --all-targets -- -D warnings`（实测）退出码 **101**。**base `95aea53` lib 目标 9 条错误 → 分支 lib 目标 10 条**（base 与分支各实跑一遍；base 测量用临时 worktree + 独立容器，`sico-process-provider` 在 `95aea53` 与 `ca50aac` 间零改动）。构成：
   - **base 9 条**：`unused variable: run_scope`（`lib.rs:257:37`，base 的 `spawn()` Unix 臂不接收 `run_scope`——**M54 修掉**）+ 文档反引号 `:50:42`/`:53:42` + `teardown` 单值块 `:107:13`/`:107:17` + 既有 `unix` 模块 `:530:9`（通配导入）/`:535:9`（`probe` 多余返回）/`:543:5`（`is_in_process_group` 多余 `Result`）/`:554:29`（`kill(-(pgid as i32))` 可能回绕）。
   - **分支 = base 9 − 1 + 2（新）**：新错误为 `io_other_error`（`lib.rs:201:17`，Unix 臂 poisoned-registry `map_err` 用 `io::Error::new(ErrorKind::Other, ...)`）与 `redundant_closure`（`lib.rs:238:29`，`register_child_group` 内 `unwrap_or_else(|poisoned| poisoned.into_inner())`）——**两者均在 M54 新代码，上一版证据「新增符号零命中」不准确**（`register_child_group` 恰在该「零命中」集合内）。各一行可修（`io::Error::other(...)`、`unwrap_or_else(std::sync::PoisonError::into_inner)`），但按评审 r1 裁定「本轮无需产品代码变更」，**保留未修并如实披露**；`cargo check --all-targets` 退出 0（零错误）。根 workspace `verify.ps1 -Scope core` 的 `cargo clippy --workspace -- -D warnings` 在本 crate 上本就不会全绿（base 已 9 条）；`cargo check` 门禁（M53 的 CI 用 `cargo check`）不受影响。

## 6. Windows 侧回归（共享代码未破坏）

本机 MSVC 1.100.0，`cargo` 显式 `$USERPROFILE/.cargo/bin/cargo.exe`，worktree `wt-54` 内执行：

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo check -p sico-process-provider` | **0** | 零错误 |
| `cargo build -p sico-process-provider --bins` + `cargo test -p sico-process-provider --test provider_corpus -- --nocapture` | **0** | **6 passed; 0 failed**（1.19s；含新增非常量语料：one=1、two=2、teardown=0；`dropping_the_run_scope_terminates_the_whole_tree` 在 Windows 上通过） |

新增语料为平台通用，**Windows 与 Linux 双平台均绿**（Windows 6/6；Linux 5/6，唯一失败为 §5.1 的既有 teardown 语义差异）。

## 7. 诚实声明：未验证 / 残余

- **`dropping_the_run_scope_terminates_the_whole_tree` 在 Unix 上未通过**（§5.1），属既有 Unix teardown 语义，非本轮计数可修；已记 finding。
- **非 Linux Unix 未验证**：`/proc` 扫描在 macOS/BSD 上无 `/proc` → 类型化 `Err`（符合「计数不可得 → 拒绝」），但未在 macOS/BSD 主机实测（无此类主机；本机为 MSVC Windows + Linux 容器）。
- **`setsid` 逃逸后代不计入**：RFC-0061 声明的逃逸孔（后代 `setsid` 脱组）下，逃逸者不在任何追踪组内，`assigned_process_count` 不计它——这是**正确**的（逃逸者不属 scope 达及集合），但意味着「零孤儿」证明只覆盖组内后代；与 Windows（嵌套 job 无逃逸孔）的不对称是 RFC-0061 已声明的既有设计，非本轮引入。M37 阶段 3 已在 OS 层复现逃逸（`live_escaped=[pid=1072 state=S]`）。
- **pid 复用竞态**：组空后被剪枝（§2.2），避免已回收 pid 被误计；但剪枝与下一次查询之间存在理论竞态（新组恰好获得刚剪枝的 pid）。无 cgroup pin 的前提下这是 Linux 上能做到的最好近似；测试规模（≤ 数个进程）无此窗口。
- **runner 级 `run_live_processes` 未在 Linux 上重跑**：M53 记录 `process_corpus` 在 Linux 上 7/17（`ping_exe()` Windows 夹具），本轮不改 runner。`assigned_process_count` 语义变更后，runner 的 `run_live_processes`（`process_host.rs:1377-1385`/`:1607`）在 Linux 上现在会反映真实计数；但 runner 的 Linux 运行时套件仍被 `ping.exe` 墙挡住（M53 finding 1）。
- **`cargo check --workspace` / selfhost 轨未跑**：与 M37/M53 同，本轮范围是 provider crate + 容器内 provider 套件；根 workspace 全量与自举轨不在范围。
- **clippy `-D warnings` 净 +1（base 已红）**：见 §5.1.3——两条新错（`io_other_error` :201、`redundant_closure` :238）在 M54 代码，base `95aea53` 已 9 条红；按评审 r1 裁定保留未修（本轮仅证据更正），两处均一行可修。

## 8. 登记与文件清单

### 8.1 tower.finding（out-of-scope，未修）

- **bug / medium** — `provider_corpus::dropping_the_run_scope_terminates_the_whole_tree` 在 Unix 上不能通过：`RunScope::teardown()` 在 Unix 是文档化 no-op（run 级拆除 = runner per-child 注册表），drop scope 不杀树，测试又把 `spawned` 移出块外故 `Drop for Spawned` 亦不触发。修复需把 Unix teardown 改为 scope drop 时 `kill` 各追踪组（现 scope 已持注册表，可行），属包含模型变更，非 M54 计数任务；或对该测试加 `#[cfg(windows)]`。证据：§5.1 与 M37 阶段 1（本测试先于我即失败）。

### 8.2 本轮文件（仅 worktree `wt-54`，未提交前状态）

- `crates/sico-process-provider/src/lib.rs`（+161/−13，`git diff 194003c...HEAD --numstat`）：`RunScope.child_groups` 注册表、`create`/`spawn_unix` 注册、`assigned_process_count` 真实 Unix 臂 + `not(any)` 臂改 `Err(Unsupported)`、`unix` 模块 `count_live_group_members`/`count_live_members`/`is_pid_dir`/`read_group_and_state`、模块文档 Unix 计数说明、`assigned_process_count` 契约文档。
- `crates/sico-process-provider/tests/provider_corpus.rs`（+72）：`observed_count` 相等等待 + `assigned_process_count_tracks_live_processes_not_a_constant` 非常量语料。
- `docs/evidence/m28/step-0740-unix-process-count.md`（新增，本文档）。

未改：`runner/sico-runner/**`、`tools/verify.ps1`、`.github/workflows/**`、`docs/evidence/m28/step-0738*`（M37）、`step-0739*`（M53）——按 scope 与任务注记，未触碰未合并的 step-0738/0739。

## 9. 评审 r1 更正（p3-1items → 本轮落盘）

评审 `review-m54-r1`（`p3-1items`）独立复现了 revert-red（`:88:13`）、非常量（1/2/0）与残余（`dropping_the_run_scope_terminates_the_whole_tree` 在 `ca50aac` 上先于我即失败、本分支把失败点移至 `:237` 并严格改进 2/3→5/1），确认 Unix 臂实现正确、无需产品代码变更。两项证据更正已落盘：

| # | 更正 | 处置 |
|---|---|---|
| P1-1 | §5.1.3 声称「新增符号零 clippy 命中」不准确：`cargo clippy -p sico-process-provider --all-targets -- -D warnings` 在 tip 上红，两条命中在新代码（`io_other_error` `src/lib.rs:201:17`、`redundant_closure` `src/lib.rs:238:29`，后者在 `register_child_group`——恰在该「零命中」集合内）。base 9 条 lib 错误、分支 10 条，净 +1（base 的 `unused variable: run_scope` `:257:37` 由 M54 移除，−1；两条新增，+2）。已重写 §5.1.3：点名两处命中、声明 9→10 净 +1、说明 base 测量（临时 worktree `95aea53` + 独立容器；`sico-process-provider` 在 `95aea53` 与 `ca50aac` 间零改动）。两处各一行可修，按评审裁定保留未修并如实披露。 | §5.1.3（重写）、§7 残余增补 |
| P1-2 | §3.2 报 3 条失败，但 stub 下当前 6 条语料体为 4 条（新增非常量语料亦在 `:110:13` 失败 `scope never reported 1 processes; last observed 0`）。已如实记录两套语料体：5 条语料体 = 2 passed/3 failed（`:88:13` 三条）；6 条语料体 = 2 passed/4 failed（`:88:13` 三条 + `:110:13` 一条，exit 101，实跑重录）。 | §3.2（重写） |

**reviewed_tip / stale-tip**：评审文件 front matter 未带 `reviewed_tip`，门禁按 `stale-tip` 绑定。本轮提交后，复审所提交的 commit 为审查锚点；请求方在 review-request 中明确「待审查 commit = <本分支 tip hash>」（见提交与 review-request）。

## 10. 评审 r2 更正（p3-1items → 本轮落盘）

评审 `review-m54-r2`（`p3-1items`）独立重跑：clippy 计数（base 9、分支 10、`run_scope` 移除、两条新命中在）、6 条语料体 revert-red（2 passed/4 failed，恰好四个失败）、`crates/sico-process-provider/**` 五个 blob 在 `88b024c` 与 `5cd057c` 间字节相同（r1 的 Linux 验证仍成立）、未验证清单已记录。唯一需更正：

| # | 更正 | 处置 |
|---|---|---|
| P1 | §8.2 把 `src/lib.rs` 记作 `+168/−13`；提交 diff 实为 `+161/−13`（`git diff 194003c...HEAD --numstat` = `161 13`；`194003c` = 分支 rebase 到的 dev tip，`merge-base(dev, HEAD)`）。根因：r1 用 `--stat` 读取，其首列数字是**插入+删除**（174），被误当插入数。 | **已落**：§8.2 改 `+161/−13` 并注明以 `--numstat` 为准；`tests/provider_corpus.rs`（`72 0`）经 `--numstat` 复核无误（`step-0740` 自身计数不再记录，见 §11）。今后任何逐文件计数一律用 `--numstat`（评审 r2 指示）。 |

## 11. 评审 r3 更正（p3-1items → 本轮落盘）

评审 `review-m54-r3`（`p3-1items`）裁定：§10 处置栏把证据文件自身计数记作 `step-0740`（`198 0`），但那是**父提交值**——`git diff 194003c...5cd057c --numstat` = `198 0`，而 tip `ae57abb` 上是 `206 0`（r2 更正提交自身编辑该文件 +9/−1），即该数字在落盘时已过时，属 r2 指出的同类计数错误被提交复引。其余全部通过：提交仅证据、`src/lib.rs` `161 13`、`tests/provider_corpus.rs` `72 0`、§10 对 `--stat` 的算术（`161 + 13 = 174`）无误、`crates/sico-process-provider/**` 五 blob 仍与 `88b024c` 字节相同、§7 未验证清单完整。唯一需更正：

| # | 更正 | 处置 |
|---|---|---|
| P1 | 文档记录自身行数（`step-0740` = `198 0`）属自指陈述：数字是父提交值而非 tip 值，读者无从获益，且任何后续更正提交都会再次使其过时。 | **已落**：§10 处置栏删除 `step-0740` 自身计数，仅保留 `tests/provider_corpus.rs`（`72 0`）与产品文件的复核结论；本文档不再记录自身行数。今后逐文件计数只针对产品/测试文件，不记录证据文档自身。 |
