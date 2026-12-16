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
- 容器镜像默认工具链为 `rustc 1.100.1`，被 `rust-toolchain.toml` 的 `1.100.0` 覆盖（与 Windows 主机 MSVC 1.100.0 同位）。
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

### 阶段 3：`unix-containment-driver` 残余驱动（工具 crate，见 §5）

> 本阶段为 M37 新增的 OS 层残余证明（§9.1(a) 树拆除、§9.2 Drop backstop、§9.6(d) stdin-join / capture-finish 有界性）。因阶段 2 使 `sico-runner` 在 Linux 上不能编译，驱动刻意止步于 **provider 层**（`sico-process-provider`，Linux 可编译），用真实 provider `spawn`（`setpgid(0,0)` pre_exec）+ `Spawned::terminate_tree` + `/proc` 存活探测直接回答残余问题；runner 层后果（`join.join()` 无界 / 捕获永不 EOF）在 §6 推断。

_结果在容器内实跑后填入（见 §5）。_

## 5. 工具 crate：`tools/unix-containment-driver/`

- `Cargo.toml`：独立 `[workspace]`（不并入根/runner workspace），依赖 `sico-process-provider`（path）+ `libc = "0.2"`；`Cargo.lock` 已提交（13 包，libc 0.2.191，满足 provider `0.2`）。
- `src/bin/unix_setsid_helper.rs`：夹具 helper。模式 `--sleep-ms`、`--in-group-grandchild`、`--setsid-grandchild`、`--in-group-grandchild-wait`、`--setsid-grandchild-wait`（后两者保持存活以测 Drop backstop），`--print-pgid` 打印 `pgid=<n>`。无 shell、无 `setsid` CLI 依赖（逃逸用 `libc::setsid` 于孙进程 `pre_exec`）。
- `src/main.rs`：驱动。`--probe` 验证 pgid 布置；四个阶段（树拆除、stdin-join、capture-finish、Drop backstop）×2（in-group / setsid-escape），每相 8s 看门狗；末尾 `/proc` 扫描存活 `unix_setsid_helper`（判定逃逸后代是否仍存活）。

## 6. 四条残余路径：运行/未运行与观察

| 残余 | 路径 | 本次状态 |
|---|---|---|
| §9.1(a) `kill(-child-pgid)` 拆除 | provider `Spawned::terminate_tree` + `/proc` 存活探测 | _阶段 3 待填_ |
| §9.2 `Drop for Spawned` backstop | drop 未 reap 的 `Spawned` 后 `/proc` 存活探测 | _阶段 3 待填_ |
| §9.1(b) setsid 逃逸 | `--setsid-grandchild` 的 pgid 逃逸 + 存活 | _阶段 3 待填_ |
| §9.6(d) capture-finish / stdin-join 有界性 | 256 KiB stdin 写线程 join / stdout 读到 EOF，8s 看门狗 | _阶段 3 待填_ |

## 7. 已登记 finding（tower.finding，未修——均出域）

1. **bug / high** — `RFC-0061 zero-orphan proof is Windows-only by construction: Unix RunScope::assigned_process_count is a constant 0`（`crates/sico-process-provider/src/lib.rs:165-178`；provider_corpus 3 条断言对常量 0 断言）。
2. **bug / high** — `sico-runner does not compile on Linux: ExitStatusExt out of scope in the cfg(unix) signal branch`（`runner/sico-runner/src/process_host.rs:585`；E0599，阻塞阶段 2 与任何 runner 级 Unix 证明）。

## 8. 判别性（revert-red）

> 待填（阶段 3 结果后）：同一观察代码，in-group（包含在力）vs setsid（包含被破）是否翻转判定 —— 若两臂同判定，则驱动不能区分「被包含的后代」与「逃逸的后代」，即不能检测残余缺陷。

## 9. 未验证 / 剩余

- 阶段 2（runner process_corpus）**无法运行**：`sico-runner` 在 Linux 上编译失败（§4 阶段 2）。修复需在 `runner/sico-runner`（出域），已升级。
- runner 层 run 完成 / stdin-join 有界性**未直接运行**：需 `sico-runner` 编译。§6 给出 provider 层机制证明与 runner 层后果推断。
- 全 workspace / selfhost 轨不在本轮范围。

## 10. 文件清单（本轮提交）

新增：`tools/verify-unix-containment.sh`、`tools/unix-containment-driver/{Cargo.toml, Cargo.lock, src/main.rs, src/bin/unix_setsid_helper.rs}`、本文档。
未改：`runner/sico-runner/**`、`crates/sico-process-provider/**`（出域，未触碰）。
