# STEP-0739 — M53 证据：`cfg(unix)` 编译断裂修复 + Linux 构建门禁（runner/sico-runner 与根 workspace）

日期：2026-12-16。任务：STEP-0739（分支 `feat/runner-linux-build-fix-the-cfg-unix-comp`，worktree `wt-53`，base `dev` = `87c927b`）。本轮交付：**修复 `sico-runner` 在 Linux 上完全无法编译的 `cfg(unix)` 断裂**，并**在 CI 增加一个真 Linux 构建门禁**，使「仅 Windows 编译通过、Linux 断裂」这类错误不再能合并。

M37（unix-verify）在真实 Linux 主机上运行 `cfg(unix)` 含容套件时发现：`runner/sico-runner` 在 Linux 上根本无法编译，`cargo test --test process_corpus` 报 E0599（`process_host.rs:585` 调用 `status.signal()` 但没有任何 `std::os::unix::process::ExitStatusExt` 导入）。该代码随 M28 `process@1.2.0` 一并合入，只在 Windows 上被审查与合并过，从未在 Unix 上编译过。

## 1. 环境

| 项 | 值 |
|---|---|
| Docker Desktop | 29.10.2（WSL2 后端；M37 已建容器 `sico-unix-verify` 仍在跑） |
| 镜像 | `docker.1panel.live/library/rust:1.100`，digest `sha256:df62ac7989cb1de3fe91497ed50fdb5148534baafcb75bdabef0a5f7b965f7a2`（Docker Hub 直连被墙，同 M37） |
| 容器 | `sico-unix-build`（本轮新建；worktree `wt-53` 以 RW 挂到 `/workspace`，复用 M37 的命名卷 `sico-cargo`/`sico-rustup`，新增命名卷 `sico-linux-target` 承载构建产物，产物不进仓库） |
| 工具链 | `rustc 1.100.0 (0ef1bc386 2026-11-09)`、`cargo 1.100.0 (3acc79c0c 2026-11-05)`，由 workspace `rust-toolchain.toml` 解析（验证：`cd /workspace && rustc --version`）；镜像默认 1.100.1 从未参与构建 |
| 注入 | 未注入 TMPDIR/TMP/TEMP（Docker Desktop 会把注入值改写到主机 `%TEMP%`，在只读挂载上会失败） |

## 2. 按序列出的每一个 `cfg(unix)` 编译错误（不是只列第一个）

cargo 会因前置错误遮蔽后续错误，故按「修复一项 → 重跑」迭代，得到完整清单：

| # | 错误 | 位置 | 触发命令 | 退出码 | 处置 |
|---|---|---|---|---|---|
| 1 | `E0599: no method named signal found for reference &ExitStatus`（trait `ExitStatusExt` 未导入） | `runner/sico-runner/src/process_host.rs:585:16` | `cargo test --test process_corpus`（`runner/sico-runner`） | 101 | 已修复：补 `#[cfg(unix)] use std::os::unix::process::ExitStatusExt;` |
| 2 | `E0277: the trait bound u64: From<i32> is not satisfied`（`status.signal()` 返回 `Option<i32>`，`map(u64::from)` 不能成立；两处 span `587:9`/`587:29`） | `runner/sico-runner/src/process_host.rs:587` | `cargo test --test process_corpus --no-run`（仅修复 #1 后重跑） | 101 | 已修复：`status.signal().map(\|signal\| signal as u64)` |
| 3 | `E0277: WindowedUiBackend doesn't implement Debug`（`WindowedUiBackend::new().expect_err(...)` 需要 `Debug`；非 Windows 后端变体未实现 `Debug`） | `runner/sico-runner/tests/ui_click_routing.rs:1137:42` | `cargo check --workspace --all-targets`（`runner/sico-runner`） | 101 | **未修复**——测试文件与 `sico-ui-renderer-d2d` 均超出本任务 scope；见 finding（下文 §5） |

错误 #1 与 #2 修复后，`sico-runner` lib 与 `process_corpus` 测试二进制在 Linux 上构建成功（`cargo test --test process_corpus --no-run` → 退出码 0）。错误 #3 只在 `--all-targets`（含测试目标）下出现；产品面（lib+bins）不受影响。

## 3. 两个 workspace 的 Linux 构建状态（各自独立 Cargo workspace）

| 目标 | 命令（容器内） | 退出码 | 状态 |
|---|---|---|---|
| 根 workspace | `cd /workspace && cargo check --locked --workspace` | 0 | ✅ 构建通过 |
| runner workspace | `cd /workspace/runner/sico-runner && cargo check --locked --workspace` | 0 | ✅ 构建通过 |
| runner workspace（含测试目标） | `cargo check --workspace --all-targets` | 101 | ❌ 仅错误 #3（ui_click_routing，finding） |
| `sico-process-provider`（`cfg(unix)` 载有 `RunScope::assigned_process_count`，lib.rs:165-178） | 作为上述两者的路径依赖被构建 | 0 | ✅ 编译通过（其测试套件见 §4/M37 finding） |
| 根 workspace（含测试与示例目标） | `cargo check --workspace --all-targets` | 101 | ❌ 仅 `sico-automation-host` 两个示例（`real_loop`、`m16_corpus`）——Windows-only `win32` 模块被无条件引用，见 finding（§5） |

结论：修复 #1+#2 后，**两个 workspace 的产品面（lib+bins）均在 Linux 上编译通过**；`--all-targets` 的红色完全来自两处独立的、超出本任务 scope 的既有问题（见 §5）。

## 4. `cargo test --test process_corpus`（M37 因编译断裂无法触达的套件）真实结果

先构建 provider 夹具二进制（`cargo build -p sico-process-provider --bins`，`fixture_bin` 断言要求它们存在），再运行：

```
cd /workspace/runner/sico-runner && cargo test --test process_corpus
```

结果：**退出码 101，7 passed / 17 failed（0.32s）**。7 个通过的测试全部走已构建的 `process_helper`/`argv_probe` 夹具；17 个失败全部根源于 **`ping_exe()` 是 Windows 专用夹具**（`process_corpus.rs:38-43`，SystemRoot 未设置时解析为 `/System32/ping.exe`）：

- 12× 断言点在 `process_corpus.rs:97:10`（`grants_with` → `grant(alias, ping_exe())` → `InvalidPath`，`expect("grant under the corpus")`）；
- 3× 断言点在 `process_corpus.rs:89:38`（`temp_exe` → `fs::copy(ping_exe(), ...)` → `expect("copy ping.exe to a temp grant path")`）；
- 1× 断言点在 `process_corpus.rs:178:56`（`exec_grant_refusals_are_typed_and_never_store` → `grants.grant("ping", ping_exe())`）；
- 1× 断言点在 `process_corpus.rs:205:53`（`exec_allowlist_limit_plus_one_is_a_typed_refusal` → `grant under the bound`）。

这些是**真实 Unix 语义缺口**（语料写死 `ping.exe`，Linux 上无对应夹具），不是编译断裂。按任务纪律：**未改动测试使其变绿**，作为 typed finding 上报（§5），并给出 Linux 可运行语料所需条件。

## 5. 三个 typed finding（均超出本任务 scope，未越界修改）

1. **`process_corpus` 的 `ping_exe()` 夹具是 Windows-only**（§4）：Linux 上 17/24 断言必然失败。Linux 可运行语料需要一个真二进制夹具（睡眠 `-n <秒>` 后退出 0、无 shell，如 `/bin/sleep` 或编译型 helper），并把 `temp_exe`/`grants_with`/`exec_grant_refusals`/`exec_allowlist_limit_plus_one` 改用该夹具。属后续任务。
2. **`tests/ui_click_routing.rs:1137` 的 `WindowedUiBackend: Debug` 断裂**（错误 #3）：非 Windows 后端的 `WindowedUiBackend` 未实现 `Debug`，`expect_err` 在 Linux 上无法编译。修复点在 `crates/sico-ui-renderer-d2d`（给非 Windows 变体补 `Debug`）或测试侧避免 `expect_err`。修复后 `cargo check --workspace --all-targets` 才可能在 runner 变绿。
3. **`sico-automation-host` 两个示例在 Linux 上不可编译**：`examples/real_loop.rs`、`examples/m16_corpus.rs` 无条件引用 `sico_automation_host::win32`（与 `windows_sys`），而 `win32` 模块在 lib 侧是 `#[cfg(windows)]` 门控的。根 workspace `--all-targets` 因此为红。修复需给示例加 `#[cfg(windows)]`（或拆出 Windows-only 示例目标），属后续任务。

## 6. CI 门禁（`linux-build` job，`m22-w1-ci.yml`）

保留既有 `windows-gnu` job 不动，新增 `linux-build`（`runs-on: ubuntu-latest`）：

```yaml
linux-build:
  runs-on: ubuntu-latest
  timeout-minutes: 180
  steps:
    - uses: actions/checkout@v4
    - name: Install the pinned Rust toolchain
      shell: bash
      run: |
        rustup toolchain install 1.100.0 --profile minimal
        rustup show active-toolchain
    - name: Compile the root workspace for Linux (cfg(unix) arms)
      shell: bash
      run: cargo check --locked --workspace
    - name: Compile the runner workspace for Linux (cfg(unix) arms)
      shell: bash
      run: cargo check --locked --workspace --manifest-path runner/sico-runner/Cargo.toml
```

- 触发与既有 job 一致（`push` on `codex/m22-w2` + `workflow_dispatch`），未改触发集（`dev` 不含在 push 集是 D14 的既有 owner 裁决，改动触发属于 owner 决定，非本任务）。
- 门禁范围 = 两个 workspace 的产品面（lib+bins）。**未**用 `--all-targets`：runner 的 `--all-targets` 当前因 finding #2（ui_click_routing `Debug`）为红，加上会让门禁在修复后的树上仍红，违背「修复后树必须绿」的门禁交付判据；产品面门禁足以捕获本缺陷类别（#1/#2 均在 `src/`，lib 构建即可捕获）。finding #2/#3 落地后再考虑把 `--all-targets` 纳入。
- **revert-red 证明（门禁真实性判据）**：仅还原 #1 的导入（保留 `.map(|signal| signal as u64)`）后，跑门禁的 runner 命令：
  ```
  cargo check --locked --workspace   # runner/sico-runner，导入已还原
  ```
  → 退出码 101，`error[E0599]: no method named signal ... --> src/process_host.rs:585:16`（与最初缺陷完全一致）。随后恢复导入，同命令 → 退出码 0。证明门禁确实能捕获该缺陷。

## 7. 可复用本地等价物

`tools/verify-linux-build.sh`：在 Linux 环境内编译两个 workspace 的产品面，命令与 CI `linux-build` job 完全一致（root `cargo check --locked --workspace`、runner `cargo check --locked --workspace --manifest-path runner/sico-runner/Cargo.toml`），逐个报告 PASS/FAIL 与退出码，任一失败则整体非零。脚本头注明 Docker 等价调用（含镜像 digest、`CARGO_TARGET_DIR` 卷、不注入 TMP* 的说明），并自带「非 Linux 主机拒绝运行」护栏。

在容器内实测：`CARGO_TARGET_DIR=/build/target bash tools/verify-linux-build.sh` → 退出码 0，两 workspace 均 PASS。

## 8. 平台声明核对（不因「编译通过」升级为「运行时验证」）

- `README.md:7`：`当前 runtime-verified 平台：Windows x86_64 与 Linux x64`，引用 STEP-0126/0127/0141（均早于 `process@1.2.0`；`signal_of` 于 2026-12-16 在 `2586521` 合入）。**本轮修复使 `sico-runner` 在 Linux 上可编译，但并未把该行升级为「Linux 运行时验证」**——`signal` 字段的 Unix 语义只被编译验证（`process_corpus` 在 Linux 上 7/17，且无任何测试实际触发 signal 终止的子进程），未被运行时验证。该行若要继续成立，需在 Linux 上实跑含 process@1.2.0 的运行时证据；否则应由 owner 决定收窄。
- `docs/STATUS.md`：**无 Linux 平台声明**（`grep -i linux` 无命中），故无需修正。
- 本轮可支撑的结论仅限：`sico-runner`、`sico-process-provider` 及根 workspace 的 `cfg(unix)` 代码在 Linux 上**编译通过**（命令与退出码见 §3）。

## 9. 残余

- `process_corpus` 运行时在 Linux 上 7/17（finding #1）。
- `cargo check --workspace --all-targets`（runner，finding #2）与根 workspace `--all-targets`（finding #3）在 Linux 上仍红。
- `signal` 字段 Unix 语义无运行时验证（§8）。
- 本容器 `sico-unix-build` 及 M37 的 `sico-unix-verify` 留在运行中以便复现；结束时可 `docker rm -f sico-unix-build sico-unix-verify`。
- 未跑本轮：根 workspace 全量 `verify.ps1`、selfhost 轨（与 M37 同）。
