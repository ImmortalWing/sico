# STEP-0738 — M37 证据：在真实 Linux 主机上运行 `cfg(unix)` 进程包含路径（M28 门 3 残余复证）

## 0. 契约与常量

- 本步对应 mission M37（unix-containment-verify），分支 `feat/unix-containment-verify-run-the-cfg-unix`，worktree `wt-37`。
- 复证的残余：docs/evidence/m27/step-0730 §9.1/§9.2/§9.6(d)。四条 Unix 路径此前**只编译未运行**（本机为 MSVC Windows）：
  - §9.1(a) `cfg(unix)` `kill(-child-pgid)` 进程组拆除（`Spawned::terminate_tree`）；
  - §9.2 `impl Drop for Spawned { terminate_tree() }` run 级 backstop（未 reap 的 child 被 drop 时拆树）；
  - §9.1(b) `setsid`/`setpgid` 脱离子进程组的后代可逃逸 `kill(-child-pgid)`（RFC-0061 §Containment 已声明，运行时行为未证明）；
  - §9.6(d) captured `run` 的捕获收尾与三个 stdin join 阻塞点在 Unix 上无绝对 deadline（`setsid` 逃逸的子孙可让捕获收尾/join 挂住）。
- 未证明的问题（RFC-0061 + §9.6(d)）：run 是否实际返回、join 是否被界、逃逸的后代是否仍被计入。
- 诚实性红线：不替代伪造结果；不编辑产品代码（runner/sico-runner、sico-process-provider 均出域）；不粉饰。

## 1. 平台与预检（preflight，硬边界 10 分钟）

主机：Windows（Git Bash），Docker Desktop 29.6.1（`desktop-linux` 上下文），WSL 存在但停止。

| 预检项 | 命令 | 结果 |
|---|---|---|
| Docker daemon | `sc.exe query com.docker.service` → `STOPPED`；`sc.exe start com.docker.service` → **拒绝（错误 5，需提权）**；启动 `Docker Desktop.exe` 后 `docker info` | **daemon 20s 内上线**（`docker info` 成功） |
| Docker Hub 直连 | `docker pull rust:1.100` | **失败**：`Head https://registry-1.docker.io/v2/library/rust/manifests/1.100 ... connectex ... did not properly respond`（Docker Hub 被网络阻断） |
| 镜像镜像 | `docker pull docker.1panel.live/library/rust:1.100` | **成功**（~16 分钟；`docker.m.daocloud.io` 镜像 12 分钟无进展被终止） |
| crates.io（主机） | `bash -c '... /dev/tcp/index.crates.io/443 ...'` | **OPEN**（index/static/crates.io 全 OPEN） |
| 容器出口 | `docker run --rm rust:1.100 curl ... https://index.crates.io/config.json`；`... https://static.rust-lang.org/...` | **HTTP 200 / 4.2s** 与 **HTTP 200 / 1.3s**（容器内出口可用；alpine busybox wget 曾挂起，与本文无关） |
| worktree 只读挂载 | `docker run --rm -v D:/.../wt-37:/workspace:ro rust:1.100 bash -c 'touch /workspace/.ro-test'` | **`Read-only file system`**（只读强制生效；`process_host.rs` 可见） |

**预检结论：通过**。Docker daemon 可用；Rust 镜像经 `docker.1panel.live` 镜像拉取成功（Docker Hub 直连被阻断）；crates.io 与 static.rust-lang.org 主机与容器均可达。无 BLOCKED-EXTERNAL。

## 2. 工具链（实际使用）

- 镜像：`docker.1panel.live/library/rust@sha256:df62ac7989cb1de3fe91497ed50fdb5148534baafcb75bdabef0a5f7b965f7a2`（标签 `rust:1.100`）。
- 容器内核：`Linux 96c184bf88e4 6.18.58.1-microsoft-standard-WSL2 #1 SMP PREEMPT_DYNAMIC Tue Oct 27 00:24:11 UTC 2026 x86_64 GNU/Linux`。
- 工具链：仓库 `rust-toolchain.toml`（`channel = "1.100.0"`，`components = ["clippy","rustfmt"]`，`profile = "minimal"`）在容器内自动安装，实际 `rustc 1.100.0 (0ef1bc386 2026-11-09)`、`cargo 1.100.0 (3acc79c0c 2026-11-05)`。
- 容器镜像默认工具链为 `rustc 1.100.1`（`/usr/local/rustup/toolchains/1.100.1-x86_64-unknown-linux-gnu`，容器默认 active-toolchain），但**所有构建均在 `cd /workspace` 下执行**，rustup 由工作区根 `rust-toolchain.toml` 解析到 `1.100.0`：实测 `cd /workspace && rustc --version` → `rustc 1.100.0 (0ef1bc386 2026-11-09)`。故三阶段实际使用 **1.100.0**，与 Windows 主机 MSVC 1.100.0 同位；镜像内的 1.100.1 只在 CWD 不在工作区时被默认选中，未参与本轮任何构建。
- 编译依赖：`cc (Debian 14.2.0-19) 14.2.0`、`GNU ld 2.44`、`/usr/lib/x86_64-linux-gnu/libc.so.6` 存在。

## 3. 精确容器命令（复用脚本 `tools/verify-unix-containment.sh`）

宿主机侧（脚本宿主机半段）打印并执行：

```bash
docker run --rm -e SICO_UNIX_VERIFY_IN_CONTAINER=1 -e CARGO_NET_GIT_FETCH_WITH_CLI=true \
  -v D:/SorftWare/sico/.tower/worktrees/wt-37:/workspace:ro \
  docker.1panel.live/library/rust:1.100 \
  bash -c 'cd /workspace && /workspace/tools/verify-unix-containment.sh'
```

`tools/verify-unix-containment.sh` 为复用入口：宿主机侧构造并打印上命令；容器侧（`SICO_UNIX_VERIFY_IN_CONTAINER=1`）依次执行三阶段。每阶段构建产物写在容器本地 `CARGO_TARGET_DIR=/tmp/t-*`（worktree 只读挂载，cargo 不写宿主磁盘）。

> 实测陷阱（记录于下，供后续复用）：**不得**以 `-e TMPDIR=...` 注入 `TMPDIR/TMP/TEMP` —— Docker Desktop 在该主机上把注入值替换为主机 `%TEMP%`（`C:/Users/.../Temp`），cargo 遂在只读挂载下创建 `/workspace/C:/Users/.../Temp` 失败。不注入时容器内**无** `TMPDIR`，cargo 用 `/tmp`，构建正常（§4 阶段 1/2 即以此通过）。

> 阶段 3 布局（round-1 P2-4 后）：容器侧现为 **3b probe** → **3c 七个隔离相位循环**（`--phase=`，每相独立进程，PRIMARY 证据，§6.2 判定即依此）→ **3d 全程顺序运行**（旁证，§6.3）。脚本内循环为真实 for 循环（`tree stdin-in-group stdin-setsid capture-in-group capture-setsid drop-in-group drop-setsid`）；未知相位名驱动以退出码 2 拒绝（实测 `--phase=bogus` → `unknown --phase=bogus`，exit 2），故循环非桩（§11）。

> 阶段 2 布局（round-2 P2-2 后）：`process_corpus` 的 `fixture_bin()` 由编译期 `CARGO_MANIFEST_DIR` 解析 `<repo-root>/target/debug/<name>`（`tests/process_corpus.rs:45-61`），而 worktree 以 `:ro` 挂载，`/workspace/target` 无法创建 → 阶段 2 在只读挂载下**确定性 0/24**（夹具 bin 不存在）。故阶段 2 在容器内**先 `cp -a` 到可写副本 `/tmp/ws-unix-verify`**（不设 `CARGO_TARGET_DIR`，bins 落在副本自身的 `target/debug/`），再分两步：
> - **2a 按检出原样**：编译墙（finding 2，E0599 at `process_host.rs:585`）；
> - **2b 仅在副本上套用 finding 2 的编译修法**（import + `signal as u64`，不触碰仓库产品代码）：语料墙 **7 passed / 17 failed**（夹具未构建时 0/24，见 §9 墙 2、§11）。

## 4. 运行结果（三阶段）

> 全部在容器内实跑；命令与退出码逐条记录。工具链 1.100.0（见 §2）。

### 阶段 1：`sico-process-provider` provider_corpus（根 workspace）

命令：`cd /workspace && cargo test -p sico-process-provider --test provider_corpus`（`CARGO_TARGET_DIR=/tmp/t-root`）
**退出码 101**；结果 **2 passed; 3 failed**（`finished in 3.02s`）。

| 测试 | 结果 |
|---|---|
| `create_teardown_is_idempotent_and_safe` | **ok** |
| `literal_argv_reaches_the_child_byte_exact` | **ok** |
| `child_is_contained_and_teardown_kills_it_with_zero_orphans` | **FAILED** |
| `dropping_the_run_scope_terminates_the_whole_tree` | **FAILED** |
| `grandchild_is_killed_with_parent_zero_orphans` | **FAILED** |

失败断言文本（`crates/sico-process-provider/tests/provider_corpus.rs:88`，`wait_for_scope_count` panic）：
- `scope never reached 1 processes; count=Ok(0)`（`child_is_contained_...`）
- `scope never reached 2 processes; count=Ok(0)`（`dropping_the_run_scope_...`、`grandchild_is_killed_...`）

**根因**：`RunScope::assigned_process_count()` 在 `cfg(unix)` 下无条件返回 `Ok(0)`（`crates/sico-process-provider/src/lib.rs:165-178`，注释称 "the registry in the runner is authoritative on Unix; this probe cannot enumerate a process group..."）。于是 Linux 上零孤儿断言对着常量零断言，永远到不了 1/2，3 条失败是**空洞常量**而非真实泄漏。**结论：RFC-0061 §Validation item 1 的零孤儿证明在 Windows 构造上成立，Unix 上无法区分「无孤儿」与「无法观察孤儿」**。已按 tower 裁决记 `tower.finding`（type bug, severity high，见 §7），**未**修 provider/runner（出域）。

**旁证（Unix 侧树拆除证明是否存在）**：仓库内**无任何** Unix 侧测试在 OS 层证明树拆除（无 `/proc` 扫描、无 pid-liveness 检查）。唯一树拆除证明是 Windows Job Object 计数与 runner 的 `run_live_processes` 字段（`process_host.rs:1377-1385` → `assigned_process_count()` → Unix 上也是常量 0），后者在 Unix 上即使有后代存活也报 0。M37 驱动（§5 阶段 3）补上了这一缺失的 OS 层证明。

### 阶段 2：`runner/sico-runner` process_corpus（独立 workspace）

命令：`cd /workspace/runner/sico-runner && cargo test --test process_corpus`（`CARGO_TARGET_DIR=/tmp/t-runner`）
**退出码 101（编译失败，0 条测试执行）**。

```
error[E0599]: no method named `signal` found for reference `&ExitStatus` in the current scope
  --> src/process_host.rs:585:16
   |
585 |         status.signal().map(u64::from)
   |                ^^^^^^ method not found in `&ExitStatus`
   |
   = help: items from traits can only be used if the trait is in scope
help: trait `ExitStatusExt` which provides `signal` is implemented but not in scope; perhaps you want to import it
   |
27 + use std::os::unix::process::ExitStatusExt;

error: could not compile `sico-runner` (lib) due to 1 previous error
```

**根因**：`signal_of`（`process_host.rs:582-592`）的 `cfg(unix)` 臂调用 `status.signal()` 但 `std::os::unix::process::ExitStatusExt` 未导入；Windows 臂（`#[cfg(not(unix))]` 返回 `None`）编译正常，故本机（MSVC）从未暴露。**结论：`cfg(unix)` 进程代码不只是「未测试」，而是「不能编译」—— 阶段 2 因此无法在 Linux 上运行**。已记 `tower.finding`（type bug, severity high，见 §7），**未**修（出域；M37 任务 5 要求升级而非编辑）。

**更正（round-1 review P2-1，必填）**：本 finding 的初版 Suggested Fix **不完整，单独加 import 不编译**。`status.signal()` 在 Unix 返回 `Option<i32>`，故 `.map(u64::from)` 会再出**第二个**错误 `error[E0277]: the trait bound u64: From<i32> is not satisfied`（`process_host.rs:587:9` 与 `:587:29`；实测两 span 为同一 `map` 行上 `u64::from` 的两个参数位置，import 内联于 cfg 臂时报 `586:9`/`586:29`）。**可行修法**：import + `status.signal().map(|signal| signal as u64)`。已在 scratch 副本（`/tmp/ws-rw`，非产品检出）逐步复现：未修 → E0599；仅 import → E0277（2 errors）；import + cast → `cargo check -p sico-runner --lib` 退出 0。finding 2 已以此更正（见 §7 注）。

### 阶段 3：`unix-containment-driver` 残余驱动（工具 crate，见 §5）

> 本阶段为 M37 新增的 OS 层残余证明（§9.1(a) 树拆除、§9.2 Drop backstop、§9.6(d) stdin-join / capture-finish 有界性）。因阶段 2 使 `sico-runner` 在 Linux 上不能编译，驱动刻意止步于 **provider 层**（`sico-process-provider`，Linux 可编译），用真实 provider `spawn`（`setpgid(0,0)` pre_exec）+ `Spawned::terminate_tree` + `/proc` 存活探测直接回答残余问题；runner 层后果（`join.join()` 无界 / 捕获永不 EOF）在 §6 推断。

**实际结果**：全部在容器内实跑（见 §6 判别性与 §8）。驱动先 `--probe` 验证 pgid 布置：`setpgid(0,0)=true`、in-group 孙进程 `shares_child_group=true`、setsid 孙进程 `escaped_group=true`。随后四相 × 2（in-group / setsid-escape）逐相实跑。完整逐条结果见 §6；判别性翻转见 §8。

## 5. 工具 crate：`tools/unix-containment-driver/`

- `Cargo.toml`：独立 `[workspace]`（不并入根/runner workspace），依赖 `sico-process-provider`（path）+ `libc = "0.2"`；`Cargo.lock` 已提交（13 包，libc 0.2.191，满足 provider `0.2`）。
- `src/bin/unix_setsid_helper.rs`：夹具 helper。模式 `--sleep-ms`、`--in-group-grandchild`、`--setsid-grandchild`、`--in-group-grandchild-wait`、`--setsid-grandchild-wait`（后两者保持存活以测 Drop backstop），`--print-pgid` 打印 `pgid=<n>`。无 shell、无 `setsid` CLI 依赖（逃逸用 `libc::setsid` 于孙进程 `pre_exec`）。
- `src/main.rs`：驱动。入口：
  - `--probe`：验证 pgid 布置（child 自建组、in-group 孙进程同组、setsid 孙进程脱组）。
  - `--phase=<name>`：**单相隔离运行**（独立进程），`name ∈ {tree, stdin-in-group, stdin-setsid, capture-in-group, capture-setsid, drop-in-group, drop-setsid}`。每相在入口取存活 `unix_setsid_helper` 基线，出口按基线差归因存活/僵尸。
  - 无参数：四相 × 2 顺序运行（一实验），末尾全表 `/proc` 扫描。
  - 每 IO 相 8s 看门狗（`bounded_or_hang`，256 KiB stdin 写线程 / stdout 读到 EOF）；`tail_report` 出口前再 settle 1.5s 后归因。
  - **僵尸判定**：`/proc/<pid>/stat` 字段 3 非 `Z`/`X` 才算存活（僵尸目录仍在 `/proc`，纯存在性误判；首次运行已实测误计）。
  - **归因**：`LeakTracker`（入口快照 + 出口差分）把逃逸后代归属到创建它的相位（逃逸者存活过其相位，会污染后续相位）。
  - **树相 `descendant_survivor` 基线差分**（round-1 P2-5）：该字段原为全局 `/proc` 扫描（`live_helper_processes()`），会把上一轮遗留的存活逃逸者误报为本相幸存者（reviewer 即见 `pid=6977/6983/6988 state=S`）；现改为 `LeakTracker` 基线差分（`leak.new_live_survivors()`），只报本相新产生的存活者（实测见 §6.2 注）。
  - **Drop 相位先 settle 400ms**：让 child 先 fork 孙进程再 drop，否则 drop 太快会在 fork 前杀死 child（空树拆除，§9.2 测不到已 fork 的后代；首次运行即如此，修复后单相实测见 §6）。
- 首次运行曾现两处驱动缺陷并已修：① `Child::wait()` 会丢弃未 take 的 stdio，`wait()` 后 `stdin.take()`/`stdout.take()` 返回 `None` → `expect` panic（`src/main.rs:202:48`），改为先 take 后 wait；② `/proc` 存在性存活判定把僵尸计为存活，改为读 state 字段并报告 pid+state+pgid。修复后重跑，全部结果以修复后为准（§6）。

## 6. 阶段 3 实测：四条残余路径的运行结果

> 全部为容器内实跑。**主证据为单相隔离运行**（每相独立进程，入口基线差分归因，无跨相污染）；全程顺序运行为旁证。PID 为容器内核分配值，仅作归因键；`state=Z`=退出未 reap 的僵尸，`state=S`=存活。僵尸持久存在因容器 PID 1 为 `sleep infinity`（无 subreaper，不 reap 孤儿），故 `exited_unreaped` 项稳定、非竞态。

### 6.1 `--probe`（pgid 布置）

```
[probe] child_pid=1278 child_pgid=1278 setpgid(0,0)=true
[probe] in-group grandchild_pgid=1279 shares_child_group=true
[probe] setsid grandchild_pgid=1282 escaped_group=true
```

### 6.2 单相隔离逐条（`--phase=<name>`，修复后）

| 相位 | 观察 | 输出（容器内实跑） | 判定 |
|---|---|---|---|
| `tree`（§9.1(a) in-group） | `kill(-child-pgid)` 拆树，`/proc` 探测孙进程 | `child_pid=1064 child_pgid=1064 child_alive_after_teardown=false descendant_survivor=[]`；`phase-scan live_escaped=[] exited_unreaped=["pid=1065 state=Z pgid=1064"]` | **GREEN**：孙进程（pgid 1064=child 组）被命中、已退出（僵尸未 reap）；无存活孤儿。零孤儿拆除在 OS 层成立。 |
| `stdin-in-group`（§9.6(d)） | 256 KiB stdin 写线程 join | `stdin-join 256KiB write: bounded (0ms)`；`live_escaped=[] exited_unreaped=["pid=1068 state=Z pgid=1067"]` | **GREEN**：孙进程被拆、读端关闭，写立即解除阻塞。 |
| `stdin-setsid`（§9.6(d)+§9.1(b)） | 同上 | `stdin-join 256KiB write: HANG (> 8000ms)`；`live_escaped=["pid=1072 state=S pgid=1072"]` | **RED**：孙进程 `setsid` 脱组（pgid=1072=自有 session），`kill(-child-pgid)` 不达；仍持 stdin 读端，256 KiB 写 > 8s 未解除阻塞。 |
| `capture-in-group`（§9.6(d)） | stdout 读到 EOF | `capture read to EOF: bounded (0ms)`；`live_escaped=[] exited_unreaped=["pid=1076 state=Z pgid=1075"]` | **GREEN**：孙进程被拆、写端关闭，读立即 EOF。 |
| `capture-setsid`（§9.6(d)+§9.1(b)） | 同上 | `capture read to EOF: HANG (> 8000ms)`；`live_escaped=["pid=1080 state=S pgid=1080"]` | **RED**：逃逸孙进程仍持 stdout 写端，读 > 8s 未 EOF。 |
| `drop-in-group`（§9.2） | drop 未 reap 的 `Spawned` | `child_pid=1266 exited_within_watchdog=true`；`live_escaped=[] exited_unreaped=["pid=1266 state=Z pgid=1266", "pid=1267 state=Z pgid=1266"]` | **GREEN**：Drop→`kill(-1266)` 命中 child（1266，group leader）与孙进程（1267，pgid 1266），双双退出。 |
| `drop-setsid`（§9.2+§9.1(b)） | 同上 | `child_pid=1269 exited_within_watchdog=true`；`live_escaped=["pid=1270 state=S pgid=1270"] exited_unreaped=["pid=1269 state=Z pgid=1269"]` | **RED**：Drop 只拆掉 group leader（1269），逃逸孙进程 **1270 存活**（自有 session），与 §9.1(b) 同因——`Drop for Spawned` 调同一 `kill(-child_pgid)`（lib.rs:238-248→212）。 |

**§6.2 注（round-1 P2-5）**：`tree` 相的 `descendant_survivor` 现已基线差分（见 §5）。原实现为全局 `/proc` 扫描，会把上一轮遗留的存活逃逸者误报为本相幸存者（reviewer 实测见 `pid=6977/6983/6988 state=S`）。修正后重跑证据：先 `--phase=stdin-setsid` 留下一个存活逃逸者（`live_escaped=["pid=14086 state=S pgid=14086"]`，`pgrep` 确认 `14086 /tmp/t-driver/debug/unix_setsid_helper --sleep-ms 30000` 仍活），再跑 `--phase=tree` → `child_pid=14090 descendant_survivor=[]`，`phase-scan live_escaped=[] exited_unreaped=["pid=14091 state=Z pgid=14090"]`。即全局确有存活逃逸者，但本相 `descendant_survivor` 不被污染；in-group 孙进程（14091，pgid=14090）仍被命中并退出。判定不受影响，字段已归因到本相。

### 6.3 全程顺序运行（旁证，修复后）

```
=== pgid / tree-teardown (residual §9.1(a)) ===
[in-group-tree-teardown] child_pid=1285 child_pgid=1285 child_alive_after_teardown=false descendant_survivor=[]
[in-group-tree-teardown] phase-scan live_escaped=[] exited_unreaped=["pid=1286 state=Z pgid=1285"]
=== stdin-join boundedness (residual §9.6(d)) ===
[in-group] stdin-join 256KiB write: bounded (0ms)
[in-group] phase-scan live_escaped=[] exited_unreaped=["pid=1288 state=Z pgid=1287"]
[setsid-escape] stdin-join 256KiB write: HANG (> 8000ms)
[setsid-escape] phase-scan live_escaped=["pid=1291 state=S pgid=1291"] exited_unreaped=[]
=== capture-finish boundedness (residual §9.6(d)) ===
[in-group] capture read to EOF: bounded (0ms)
[in-group] phase-scan live_escaped=[] exited_unreaped=["pid=1294 state=Z pgid=1293"]
[setsid-escape] capture read to EOF: HANG (> 8000ms)
[setsid-escape] phase-scan live_escaped=["pid=1297 state=S pgid=1297"] exited_unreaped=[]
=== Drop for Spawned backstop (residual §9.2) ===
[in-group] child_pid=1299 exited_within_watchdog=true
[in-group] phase-scan live_escaped=[] exited_unreaped=["pid=1299 state=Z pgid=1299"]
[setsid-escape] child_pid=1301 exited_within_watchdog=true
[setsid-escape] phase-scan live_escaped=["pid=1302 state=S pgid=1302"] exited_unreaped=["pid=1301 state=Z pgid=1301"]
[leak] live surviving unix_setsid_helper processes: pid=1291 state=S pgid=1291, pid=1297 state=S pgid=1297, pid=1302 state=S pgid=1302
```

与单相一致：§9.1(a)/§9.6(d) in-group 全 GREEN，setsid 全 RED；末尾 3 个存活逃逸者（1291/1297/1302）即本实验三条逃逸后代，全部未被计入（Unix `assigned_process_count()` 恒为 0，§4 阶段 1）。唯一出入：全程 `drop-in-group` 只报 child 1299（孙进程 1300 未出现在扫描——疑为该相在全程负载下的 fork 时序竞态；单相 `--phase=drop-in-group` 稳定报出 child+孙进程双僵尸，故归因以单相为准，此处如实记录差异不掩盖）。

**逐条结论**：

| 残余 | 路径 | 本次状态 | 判定 |
|---|---|---|---|
| §9.1(a) `kill(-child-pgid)` 拆除 | provider `Spawned::terminate_tree` + `/proc` 存活探测 | **已运行（provider 层，容器内）**：in-group 孙进程被命中、零存活孤儿（6.2 `tree`）。 | **成立**（OS 层 `/proc` 证据） |
| §9.2 `Drop for Spawned` backstop | drop 未 reap 的 `Spawned` 后 `/proc` 存活探测 | **已运行**：in-group 拆净；setsid 逃逸孙进程存活（6.2 `drop-*`）。 | **部分成立**（拆 group leader，逃逸后代不可达） |
| §9.1(b) setsid 逃逸 | `--setsid-grandchild` 的 pgid 逃逸 + 存活 | **已运行**：`escaped_group=true`；逃逸者全程存活，`kill(-pgid)`/Drop 均不达。 | **复现**（RFC-0061 声明 → 运行时实证） |
| §9.6(d) capture-finish / stdin-join 有界性 | 256 KiB stdin 写线程 join / stdout 读到 EOF，8s 看门狗 | **已运行**：in-group 两相 bounded(0ms)；setsid 两相 HANG(>8s)。 | **违反**（逃逸后代持管 → join/EOF 无界） |

**runner 层后果（推断，非直接运行——sico-runner 在 Linux 不编译，§4 阶段 2）**：provider 层已证逃逸后代使 stdin 写线程与捕获读不解除阻塞；runner 的 `run_captured_for_corpus`（捕获收尾）与三个 stdin join 阻塞点（`process_host.rs`）在 Unix 上无绝对 deadline（step-0730 §9.6(d) 原文），故一旦 `setsid` 逃逸发生：`join.join()` 无界、捕获永不 EOF、`run` 不返回。本轮不编辑 runner（出域，已升级为 finding 2）。

## 7. 已登记 finding（tower.finding，未修——均出域）

1. **bug / high** — `RFC-0061 zero-orphan proof is Windows-only by construction: Unix RunScope::assigned_process_count is a constant 0`（`crates/sico-process-provider/src/lib.rs:165-178`；provider_corpus 3 条断言对常量 0 断言）。
2. **bug / high** — `sico-runner does not compile on Linux: ExitStatusExt out of scope in the cfg(unix) signal branch`（`runner/sico-runner/src/process_host.rs:585`；E0599，阻塞阶段 2 与任何 runner 级 Unix 证明）。**round-1 review P2-1 已更正**：仅加 import 会再出 E0277（`u64: From<i32>` 不满足，`587:9`/`587:29`），可行修法为 import + `status.signal().map(|signal| signal as u64)`；更正后的记录见 `.tower/comms/findings/20261216-unix-verify-bug-sico-runner-does-not-compile-on-linux-exitstatusext-out-of-s-2.md`（初版记录因无更新 API 而保留原文，以 `-2` 为准；reviewer 已将该更正路由给 follow-up M53）。
3. **bug / high** — `Unix: a setsid-descendant that inherits the child pipes hangs run completion and the stdin join`（阶段 3 实测：`--phase=stdin-setsid`/`capture-setsid`/`drop-setsid` 均 HANG 或存活逃逸，`--phase=stdin-in-group`/`capture-in-group`/`drop-in-group`/`tree` 均 GREEN；复现与机制见 §6.2 与 §8。tower.finding 已登记，含完整复现命令与建议修复；未修 provider/runner，出域）。

## 8. 判别性（revert-red / 输入翻转）

同一观察代码、仅改变**逃逸输入**（helper 模式 `--in-group-grandchild` vs `--setsid-grandchild`），判定翻转如下（§6.2 单相数据）：

| 相位 | in-group（包含在力，绿色臂） | setsid（包含被破，红色臂） | 翻转 |
|---|---|---|---|
| stdin-join 256 KiB 写 | bounded (0ms) | HANG (> 8000ms) | ✅ 翻转 |
| capture read to EOF | bounded (0ms) | HANG (> 8000ms) | ✅ 翻转 |
| 树拆除孙进程 | 命中、退出（`Z`） | 存活（`S`，自有 session） | ✅ 翻转 |
| Drop backstop 孙进程 | 命中、退出（`Z`） | 存活（`S`，自有 session） | ✅ 翻转 |

**判别性成立**：驱动能区分「被包含的后代」（拆净/有界）与「逃逸的后代」（存活/HANG），不是恒 GREEN 或恒 RED 的空洞探针。翻转完全由逃逸输入驱动，**未改任何产品代码**（`sico-process-provider`、`sico-runner` 零改动），与「revert-red」同构：把逃逸臂拉回 in-group 即由红转绿，证明红色判定不是产物噪声而是真实机制。

> 注：本夹具的逃逸者 `--sleep-ms 30000`，30s 后自行退出，故单测里 HANG 被逃逸者寿命上界；但真实 daemonize 后代可永不退出，且 runner 侧这些 join/EOF 点无 deadline（§6），故「有界性违反」成立，非夹具伪影。

## 9. 未验证 / 剩余

- 阶段 2（runner process_corpus）**无法运行**，且是**两道墙**（round-1 P2-2，必填）：
  - **墙 1（编译）**：`sico-runner` 在 Linux 上编译失败（§4 阶段 2，E0599 + 修正后再现的 E0277）。修复需在 `runner/sico-runner`（出域），已升级为 finding 2。
  - **墙 2（语料夹具，修复编译后仍挡住；round-2 P2-2 更正）**：`cargo test --test process_corpus` 在 Linux 上的结果**取决于前置** —— 需先在**可写检出**中 `cargo build -p sico-process-provider --bins` 构建夹具 bin（`fixture_bin()` 由编译期 `CARGO_MANIFEST_DIR` 解析 `<repo-root>/target/debug/<name>`，`tests/process_corpus.rs:45-61`）。同一容器实测两种状态：
    - **夹具 bin 未构建：0 passed / 24 failed**（0.00s）——只表示「夹具未构建」，不是墙本身。
    - **构建后：7 passed / 17 failed**（0.32s）——**24 = 17 + 7**：17 条为真实 Windows 墙（仅 Windows 的 `ping_exe()`：12× `:95:10 grant under the corpus: InvalidPath`、3× `:87:38 copy ping.exe NotFound`、1× `:176:56`、1× `:203:53`；两种状态都失败），7 条只需 `process_helper`/`argv_probe`，bin 存在即通过（缺失时在 `:56:5 fixture … not built` panic）。
    - **7 passed / 17 failed 是有意义数字**；0/24 仅表示夹具未构建（M53 以 7/17 为准）。
    - **行号基准（round-2 P2-2 追加）**：上述 spans（`:95:10`/`:87:38`/`:56:5`/`:176:56`/`:203:53`）为本分支 merge-base **`f6475f8`** 的行号；在 `dev`（`d2c7868` 缩短该文件 module doc 两行后）为 **`:97:10`/`:89:38`/`:58:5`/`:178:56`/`:205:53`**（M53 报告的即 dev 号）。
    - `temp_exe` 复制 `ping_exe()`，SystemRoot 未设时解析为 `/System32/ping.exe`，夹具**无 `cfg(unix)` 守卫**。**结论：runner 级 Unix 证明还需一个 Linux 夹具或对语料加 cfg 门**（出域修复，随 finding 2 一并升级；M37 不编辑）。
- runner 层 run 完成 / stdin-join 有界性**未直接运行**：需 `sico-runner` 编译（墙 1）+ 语料可跑（墙 2）。§6 给出 provider 层机制证明与 runner 层后果推断。
- **README 声明与现状不符（round-1 P2-3，必填，仅记录不改）**：`README.md:7` 声称 `当前 runtime-verified 平台：Windows x86_64 与 Linux x64（runner 已在这两个平台实证：STEP-0126 …、STEP-0127 …、STEP-0141 …）`。这些 STEP 先于 `process@1.2.0`；`signal_of`（`process_host.rs:582-592`）由 commit **`2586521`**（`M28 STEP: RFC-0061 process@1.2.0 allowlisted subprocess (intermediate)`，2026-12-16 15:15:10 +0800）引入，而该函数 `cfg(unix)` 臂在 Linux 上不编译（墙 1），故 `process@1.2.0` 的 Linux 运行时验证**当前并不成立**——README 的 Linux 行引用的是 process@1.2.0 之前、且不覆盖 process 路径的 STEP。**docs/STATUS.md 不携带 Linux 声明**（仅 `:11` 一条 macOS/Android 平台广度备注），「STATUS 声称 Linux 已验证」这一信念无依据。按 scope 与 review 指示，README.md 与 docs/STATUS.md **本步不改**，修正归 follow-up mission（M53）。
- **工具链**：三阶段实际用 `rustc 1.100.0`（工作区 `rust-toolchain.toml` 解析，§2 实测确认）；镜像默认 1.100.1 未参与构建，无偏差。
- **容器环境伪影（如实声明，不影响结论）**：PID 1 = `sleep infinity`（无 subreaper），被杀/逃逸后代以僵尸形态留存，`exited_unreaped` 由此稳定；僵尸计数是「未 reap」而非「泄漏进程」，逃逸判定以 `state=S`（存活）为准。
- 全 workspace / selfhost 轨不在本轮范围。

## 10. 文件清单（本轮提交）

新增：`tools/verify-unix-containment.sh`、`tools/unix-containment-driver/{Cargo.toml, Cargo.lock, src/main.rs, src/bin/unix_setsid_helper.rs}`、本文档。
未改：`runner/sico-runner/**`、`crates/sico-process-provider/**`（出域，未触碰）。

> 提交说明：初版 commit `9a3eeac` 提交了工具与证据骨架；本文档与 `tools/unix-containment-driver/src/main.rs` 的**阶段 3 实测与驱动修复**（stdin/stdout 取管时机、僵尸判定、单相隔离与归因、Drop 相 fork settle）在本轮第二次提交中落盘。`Cargo.lock` 未因修复变化。`sico-process-provider` 仅编译（依赖），零文件改动。
>
> **round-1 review 更正提交**（p2-5items → 已落）：`tools/verify-unix-containment.sh` 容器侧 stage 3 改为 3b probe / **3c 七相隔离循环（PRIMARY）** / 3d 全程顺序；`src/main.rs` 的 `tree` 相 `descendant_survivor` 改基线差分（删 `process_surviving`）；本文档追加 §4 阶段 2 的 E0277 更正（P2-1）、§6.2 注（P2-5）、§9 的两道墙与 README 声明（P2-2/P2-3）、§11 更正表。最终以最终驱动重跑七相：4 GREEN + 3 RED，与 §6.2 判定逐条一致（仅 PID 变化）。
>
> **round-2 review 更正提交**（p2-1items → 已落）：`tools/verify-unix-containment.sh` 容器侧 stage 2 改为**可写副本**（`cp -a /workspace → /tmp/ws-unix-verify`，`unset CARGO_TARGET_DIR`，先 `cargo build -p sico-process-provider --bins` 构建夹具 bin）后再分 **2a 按检出原样**（E0599 红态）/ **2b 仅副本套修法**（编译绿 + **7 passed / 17 failed**）；本文档追加 §3 stage-2 布局注、§9 墙 2 按双态数字与机制改写（24=17+7、7/17 有意义、行号基准 f6475f8 vs dev）、§11 P2-2 行更新、§12 round-2 更正表（含 revert-red 红/绿输出）。产品代码零改动；`bash -n` 通过；复跑整体 `CONTAINER_EXIT=0`。

## 11. round-1 review 更正（p2-5items → 本轮落盘）

review-m37-r1 独立复现了阶段 1/2、七个隔离相位、输入翻转判别、环境声明与 scope 纪律，确认证据为真（含全程 `drop-in-group` 差异未复现），判 `p2-5items / fix-then-merge`。五项更正与处置：

| # | 更正 | 处置 |
|---|---|---|
| P2-1 | finding 2 Suggested Fix 不编译：仅加 import 再出 E0277（`u64: From<i32>`，`status.signal()` 为 `Option<i32>`）；可行修法为 import + `status.signal().map(\|signal\| signal as u64)` | **已落**：§4 阶段 2 加更正段（两个错误按序）；§7 finding 2 注明；finding 记录以更正版 `…-out-of-s-2.md` 为准（初版因无更新 API 保留原文）；scratch 逐步复现 E0599→E0277→exit 0 |
| P2-2 | 修复编译后 `process_corpus` 仍退出 101：ping.exe 夹具 `temp_exe`=`/System32/ping.exe`（SystemRoot 未设）无 cfg 守卫 → `InvalidPath`；需 Linux 夹具或 cfg 门 | **已落**：§9 记录第二道墙，含**两种状态**（夹具未构建 0/24；构建后 7/17，24=17+7）与机制（17 条真实 Windows 墙 + 7 条只需夹具 bin）；**7/17 为有意义数字**，0/24 仅表示夹具未构建；行号基准注明（merge-base `f6475f8`，dev 为 `:97:10`/`:89:38`/`:58:5`/`:178:56`/`:205:53`）；随 finding 2 一并升级，M37 不修 |
| P2-3 | `README.md:7` 的 Linux runtime-verified 声明先于 `process@1.2.0` 且当前不成立（`signal_of` 由 `2586521` 引入、Linux 不编译）；`docs/STATUS.md` 无 Linux 声明 | **已落**：§9 以 file:line + commit `2586521`（2026-12-16 15:15:10 +0800）记录；README/STATUS 本步不改，归 M53 |
| P2-4 | 脚本 stage 3c 只跑全程顺序，未覆盖七相隔离主证据 | **已落**：脚本容器侧改 3b probe → **3c 七相隔离循环（PRIMARY）** → 3d 全程顺序（旁证）；实测 `--phase=tree`/`--phase=stdin-in-group` 复现、`--phase=bogus` 退出 2（非桩）；`bash -n` 语法通过 |
| P2-5 | `tree` 相 `descendant_survivor` 为全局 `/proc` 扫描，会把上一轮逃逸者误报 | **已落**：改为 `LeakTracker` 基线差分；重跑证据（先 `stdin-setsid` 留逃逸者 `pid=14086` 活，再 `tree` → `descendant_survivor=[]`）见 §6.2 注 |

证据中 reviewer 已复现的数字（§6.2 七相、§6.3 全程、§4 阶段 1/2 退出码与断言文本）**未改动**，仅追加更正/注记。工具与证据在 scope 内（`tools/**`、`docs/evidence/m28/step-0738-*`）；产品代码（`runner/sico-runner`、`sico-process-provider`）零改动；README.md、docs/STATUS.md 未触碰。

## 12. round-2 review 更正（p2-1items → 本轮落盘）

review-m37-r2 判 `p2-1items / fix-then-merge`：阶段 2 在只读挂载下**只能**打印 **0/24**（`fixture_bin()` 由编译期 `CARGO_MANIFEST_DIR` 解析 `<repo-root>/target/debug/<name>`，`tests/process_corpus.rs:45-61`；worktree `:ro` 下 `/workspace/target` 无法创建），要求 stage 2 在容器内**可写副本**上跑、复现 **7 passed / 17 failed**；另要求重跑 P2-1 的 revert-red 证明（红/绿两态）。本轮全部达成；§9 的墙 2 已按双态数字与行号基准改写（见 §9）。

### 12.1 阶段 2 改为可写副本运行（脚本容器侧，round-2 修正）

容器侧进入 stage 2 前先 `cp -a "$REPO/." /tmp/ws-unix-verify`（随后 `rm -f .git`），`unset CARGO_TARGET_DIR`（`fixture_bin()` 读副本自身 `target/debug/`，不得指向 `/tmp/t-*`），再在副本根 workspace `cargo build -p sico-process-provider --bins`（**`STAGE2_FIXTURE_BUILD_EXIT=0`**，bins 落副本 `target/debug/`）。随后两个状态同容器、同副本：

- **2a 按检出原样**（revert-red 红态）；
- **2b 仅对副本套用 finding 2 编译修法**（`python3` 就地替换 `status.signal().map(u64::from)` 为 import + `status.signal().map(|signal| signal as u64)`；仓库产品代码零改动）。

### 12.2 revert-red 证明（P2-1 重跑，同容器同副本）

**红态（2a）** —— 命令 `cd /tmp/ws-unix-verify/runner/sico-runner && cargo test --test process_corpus`，grep 捕获：

```text
error[E0599]: no method named `signal` found for reference `&ExitStatus` in the current scope
   --> src/process_host.rs:585:16
error: could not compile `sico-runner` (lib) due to 1 previous error
```

`STAGE2A_COMPILE_WALL_EXIT=101`（编译墙，E0599，与 finding 2 一致；`test result:` 不存在）。

**绿态（2b）** —— 修法应用到副本后重跑同命令（`tail -40` 捕获尾部）：

```text
finding-2 compile fix applied to the copy (import + signal as u64)
grant under the corpus: InvalidPath

---- refusal_diagnostics_carry_no_host_text stdout ----

thread 'refusal_diagnostics_carry_no_host_text' (6063) panicked at tests/process_corpus.rs:87:38:
copy ping.exe to a temp grant path: Os { code: 2, kind: NotFound, message: "No such file or directory" }
…
test result: FAILED. 7 passed; 17 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.33s
```

`STAGE2_PROCESS_CORPUS_EXIT=101`：**编译绿**（`could not compile` 不再出现），语料墙 **7 passed / 17 failed** —— 本轮实测复现。失败断言定位 `:87:38`、`:176:56`（`valid grant: InvalidPath`）与 merge-base `f6475f8` 基准一致；`:95:10` 的 panic 定位行在 `tail -40` 截断窗口之外（其消息文本 `grant under the corpus: InvalidPath` 仍在，见上），该行号引自 §9 / reviewer 复现（f6475f8 基准），两源一致。

### 12.3 双态数字、机制与行号基准（落盘，与 §9 一致）

- 夹具 bin 未构建 → **0 passed / 24 failed**（仅表示「夹具未构建」，每案前置 `:56:5 fixture … not built`）。
- 副本构建后 → **7 passed / 17 failed**，**24 = 17 + 7**：17 条真实 Windows 墙（`temp_exe` 复制 `ping_exe()`，SystemRoot 未设 → `/System32/ping.exe`，夹具无 `cfg(unix)` 守卫；12× `:95:10`、3× `:87:38`、1× `:176:56`、1× `:203:53`，两种状态都失败）+ 7 条只需夹具 bin（存在即通过）。
- **7/17 为有意义数字**；0/24 仅表示夹具未构建（M53 以 7/17 为准）。
- **行号基准**：`:95:10`/`:87:38`/`:56:5`/`:176:56`/`:203:53` = merge-base **`f6475f8`**；`dev`（`d2c7868` 缩短 module doc 两行后）= **`:97:10`/`:89:38`/`:58:5`/`:178:56`/`:205:53`**（M53 报告即 dev 号）。

### 12.4 本轮复跑整体结果（stage 1/2/3 一并复核，数字与 §4/§6 一致）

- 阶段 1：`STAGE1_PROVIDER_CORPUS_EXIT=101`，`test result: FAILED. 2 passed; 3 failed`，`provider_corpus.rs:88:13` `count=Ok(0)`（与 round-1 逐字一致）。
- 阶段 3c 七相隔离：**4 GREEN + 3 RED** —— tree `descendant_survivor=[]`；stdin-in-group / capture-in-group `bounded (0ms)`；stdin-setsid / capture-setsid `HANG (> 8000ms)` 且 `live_escaped=["pid=6450 state=S …"]`/`["pid=6458 …"]`；drop-in-group `exited_within_watchdog=true`（僵尸）；drop-setsid `exited_within_watchdog=true` 但 `live_escaped=["pid=6465 state=S …"]`（逃逸存活）。与 §6.2 判定逐条一致（仅 PID 变化）。
- 容器：`CONTAINER_EXIT=0`；宿主机半段退出码为脚本尾部 `echo "CONTAINER_EXIT=$?"` 的退出码（恒 0，非容器结果），故**以 `CONTAINER_EXIT=` 为容器权威结果**（本轮 0，无脚本/阶段失败伪装）。
- 复跑日志（宿主重定向）见 `step-0738-round2.log`；工具链 `rustc 1.100.0 (0ef1bc386 2026-11-09)`（worktree `rust-toolchain.toml` 解析，镜像默认 1.100.1 未参与构建），与 §2 一致。
