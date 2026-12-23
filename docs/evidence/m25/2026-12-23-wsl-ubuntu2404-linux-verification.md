# WSL2 Ubuntu-24.04 Linux 构建与测试验证证据（2026-12-23）

> 证据等级：`internal-fixture`（本机 WSL2 `Ubuntu-24.04` 交叉验证，不替代 GitHub Actions 独立 Linux CI `linux-build.yml`）

## 1. 环境与工具链

| 项 | 值 |
|---|---|
| 宿主 | Windows x64 (`SUN-NOTE`) · WSL2 `Ubuntu-24.04` |
| Linux 内核 | `6.18.33.2-microsoft-standard-WSL2` |
| Rust / Cargo | `rustc 1.100.0` / `cargo 1.100.0` |
| C 链接器 | `/usr/bin/gcc` |
| 构建目录 | `CARGO_TARGET_DIR=/tmp/sico-linux-target`（避免跨 9p 文件系统 I/O 与 Windows target 冲突） |
| 校验脚本 | `./tools/verify-linux-build.sh /mnt/e/github/sico` |

## 2. 编译验证（PASS）

```bash
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=/tmp/sico-linux-target
./tools/verify-linux-build.sh /mnt/e/github/sico
```

- 结果：**`VERIFY_LINUX_BUILD_EXIT=0`**
- 根 workspace 与 `runner/sico-runner` 独立 workspace 均在 Linux 上编译通过。
- 注：非 Windows 编译 `crates/sico-ui-renderer-d2d/src/windowed.rs:1796` 存在 1 条无害 warning（`unused import: super::*`）；`crates/sico-automation-host/examples/{m16_corpus,real_loop}.rs` 缺少 `#[cfg(windows)]` 门控，因此在 Linux 下使用 `cargo test --workspace --lib --tests --no-fail-fast` 跳过 Windows 专用示例目标。
- 顺手修复：`runner/sico-runner/src/ui.rs` 补充了 `impl std::fmt::Debug for D2dUiRenderer`，解除 Linux 上 `ui_authority` 测试编译阻塞。

## 3. `runner/sico-runner` Linux 测试结果

### 3.1 单元测试（`--lib`）

```bash
cargo test --locked --manifest-path runner/sico-runner/Cargo.toml --lib
```

- 结果：**61 passed / 7 failed / 0 ignored**（`RUNNER_LINUX_TESTS_EXIT=101`）
- 本次改动相关测试全部通过：
  - `fs_host::buffered_write_tests::atomic_fs_write_creates_overwrites_and_cleans_up ... ok`（原子 `sico.fs.write` 在 Linux POSIX `rename` 上通过）
  - `fs_host::buffered_write_tests::buffered_fs_write_refuses_final_segment_reparse_point ... ok`
- 失败项（全部为既有 `process_host::tests` Windows 路径校验假设，均 panic 于 `src/process_host.rs:1688:14: grant: InvalidPath`）：
  1. `process_host::tests::high_integrity_requires_digest_pin_or_trusted_host_tool_and_probe_startup_succeeds`
  2. `process_host::tests::late_wait_cannot_rebase_the_spawn_deadline`
  3. `process_host::tests::max_child_procs_cap_refuses_at_n_plus_one`
  4. `process_host::tests::run_clock_exhausted_is_resource_limit`
  5. `process_host::tests::spawn_large_stdin_never_read_is_timed_out_not_hung`
  6. `process_host::tests::spawn_registers_and_wait_reaps`
  7. `process_host::tests::spawn_without_stdin_closes_the_write_end_and_exits_zero`

### 3.2 集成测试（6 个目标）

```bash
cargo test --locked --manifest-path runner/sico-runner/Cargo.toml \
  --test ui_authority --test ui_guest_visible --test ui_frame_determinism \
  --test ui_click_routing --test fs_dir_source --test image_codec_package --no-fail-fast
```

- 结果：**17 passed / 0 failed / 0 ignored**（`RUNNER_INTEG_EXIT=0`）
- 分项：`4 + 5 + 5 + 1 + 1 + 1 = 17` 全部通过（非 Windows 下 `UnsupportedPlatform` 语义正常）。

## 4. 根 workspace Linux 测试结果（`--lib --tests --no-fail-fast`）

```bash
cargo test --locked --workspace --lib --tests --no-fail-fast
```

- 汇总：**108 个测试二进制，611 passed / 24 failed / 8 ignored**（`ROOT_LINUX_TESTS_EXIT=101`）
- **本次改动零回归**；全部 24 项失败按既有 Linux 差异分类如下：

| 分类 | 数量 | 具体原因与测试名 |
|---|---|---|
| WSL2 interop 误调 Windows `sico-runner.exe` | **16** | `/mnt/e/github/sico/runner/sico-runner/target/release/sico-runner.exe` 无法读取 `/tmp/...` 路径，报 `os error 3` (`exit=121`)：`checked_result_user_function_runs`、`csv_io_and_dataframe_packages_build_deterministically_and_run_e2e`、`harness_profile_*` (4)、`module_edits_invalidate_the_run_cache`、`modules_check_build_run_and_test`、`ndarray_package_builds_deterministically_and_runs_e2e`、`csv_package_consumer_runs_end_to_end`、`stats_package_consumer_runs_end_to_end`、`sico_test_discovers_passes_and_fails_deterministically`、`sico_test_reports_success_and_args_contract`、`tetris_chain_fails_closed_on_empty_capture`、`tetris_chain_reads_board_masks`、`granted_harness_run_passes_the_sico_run_summary_through` |
| 测试伪造 runner 脚本缺 POSIX `+x` | **3** | `Permission denied (os error 13)`：`run_grants_script_ui_to_the_in_process_runner`、`open_routes_a_granted_ui_package_to_the_script_runner_and_reuses_the_persisted_decision`、`permission_choice_seam_covers_deny_allow_once_and_allow_persistent` |
| Windows `.exe` 关联断言 | **2** | `"association executable must be an .exe"`：`artifact_writer_emits_the_complete_auditable_set`、`association_plan_is_per_user_and_passes_one_quoted_path` |
| 非 Windows 无 Direct2D 后端 | **2** | 预期返回 `UnsupportedPlatform`：`frame_corpus::a_frame_without_a_window_is_refused`、`frame_corpus::typed_refusals_fail_closed` |
| Windows Job Object 进程树语义 | **1** | `child survived the run-scope drop`：`dropping_the_run_scope_terminates_the_whole_tree` |

## 5. 结论与后续建议

- Linux 编译链与核心语言/IR/codegen/package/UI 契约（含本次原子 `sico.fs.write` 与非 Windows `UnsupportedPlatform` 降级）已在 WSL2 `Ubuntu-24.04` 上实证通过。
- 上述 24 项根测试失败与 7 项 `runner` `process_host::tests` 失败均为既有 Windows/interop 差异，未在本次任务中扩 scope 修改；后续如推进正式 Linux 支持，可优先在测试夹具中隔离 `sico-runner` 路径、补 POSIX `chmod +x`、并给 Windows 专用测试与 `sico-automation-host/examples/` 补 `#[cfg(windows)]`。
