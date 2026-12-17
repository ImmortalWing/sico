# STEP-0742 — 证据：env@1.2.0 S6 编译源端到端（时钟对 swap 守卫）

日期：2026-12-17。任务：M62（worktree `wt-62`，分支 `feat/env-source-e2e-s6-compiled-from-source-r`，base `dev`，base tip `7910e61`）。
接续 M40/STEP-0741（S1 时钟片已从编译源可达）。本片为 **S6**：把 M40 的每层结构断言升级为真实
compiled-from-source 端到端，专防一类结构检查完全看不见的缺陷 —— 两个时钟 intrinsic 都下落到
`() -> i64`，**交换两个 import 索引对一切结构检查不可见**，只有真实运行能抓到。

> 塔台 scope 裁定（M62 inbox 2026-12-17）：本片只写 `docs/evidence/m27/step-0742-*`，
> **不改动** `step-0741-env-s1-clock-intrinsics.md`（M40 记录，M61 正在追加）。故本片为独立新文件。

---

## 1. 改动（逐文件）

- **`tests/end-to-end/script-env.sico`**（新增）：调用 `sico.env.now_monotonic_ms` 与
  `sico.env.elapsed_ms` 的 fixture。逻辑：先预旋 `now-monotonic-ms` 至 ≥1（保证真实 ≥1ms 已过，
  使 `e0` 采样时宿主单调源必 ≥1），再读 `e0 = elapsed_ms()`（本 run 首次）、`n0 = now_monotonic_ms()`，
  随后旋 `elapsed_ms()` 直至 >0（保证"可观察进展"），再读 `n1`、`e1`。stdout 打印 `e0 n0 n1 e1`
  （四个 u64，空格分隔）。
- **`runner/sico-runner/tests/env_source.rs`**（新增）：`include_str!` 该 fixture，经
  `sico build --profile script-v0` 从源编译（与 `http2_source.rs` 同 harness，未新增第二个 harness），
  用 `Runner::run_program_with_env`（真实 runner、真实宿主单调钟，`EnvGrants::default()`——时钟非 grant 门控）
  运行，解析 stdout，断言 RFC-0062 §Clock 契约。
- **`docs/evidence/m27/step-0742-env-source-e2e.md`**（本文件）。

**无生产代码改动**（revert-red 交换为临时改后即还原，见 §4；最终 diff 只含上述两个新文件 + 本文件）。

## 2. 守卫设计 —— 为什么只有端到端能看到 swap

两个时钟 intrinsic 在 canonical/script_emit 下均落到核心签名 `() -> i64`（STEP-0741 §1）。guest
对 `sico.env.now_monotonic_ms` / `sico.env.elapsed_ms` 的调用最终是 `Call(import_index)`。交换两个
import 索引后：

- 组件仍通过 `wasmparser::Validator`（import 集合、实例类型、类型检查都不变）；
- 仍恰导入一个 `sico:script/env@1.2.0`；
- 两个 wire 名 `now-monotonic-ms` / `elapsed-ms` 仍与 WIT 及 `link_env` 注册一致；
- 只改变"guest 调用哪个槽位"。结构检查（M40 的 codegen/checker/IR 测试）都测不到这一步。

**判别量**：`elapsed-ms` 是这对里**唯一**"首次调用恰为 0"的函数（RFC-0062 §Clock：0 at the first call
in this run；`now-monotonic-ms` 是任意 run-local epoch 的单调毫秒，首次读非零、无"首调 0"性质）。
fixture 的**预旋**保证：无论接线正确与否，`e0` 采样时宿主单调源必 ≥1（正确接线：预旋走宿主
`now-monotonic-ms`，是 epoch 单调值，必 ≥1；交换接线：预旋走宿主 `elapsed_ms`——它也是单调且随真实
时间前进，预旋必在 ≥1 处终止，且此刻宿主 `now-monotonic-ms`（epoch 起）也已 ≥1）。

于是：

| 接线 | `e0`（首次 elapsed 读） | `n0`（首次 now 读） | 测试 `e0 == 0` |
|---|---|---|---|
| 正确 | **0**（宿主 elapsed 首调，确定性） | ≥1 | **通过**（确定性） |
| 交换 | **≥1**（宿主 now 值，预旋后确定性） | ≥1 | **失败**（确定性） |

`n0` 两侧都 ≥1（交换时预旋已消耗宿主 elapsed 的"首调 0"，故 `n0` 不是判别量）；判别量独在 `e0`。
`e0 == 0` 是**确定性**判别：正确接线恒 0（契约），交换接线恒 ≥1（预旋保证）。无时序抖动。

## 3. 测试命令与计数（MSVC 1.100.0-x86_64-pc-windows-msvc，worktree 独立 workspace）

runner 为独立 Cargo workspace，命令在其目录内执行；codegen 为根 workspace 包，命令在根执行
（`rust-toolchain.toml` channel 1.100.0、默认宿主 MSVC）。

**基线（无交换）**：

```
# runner/sico-runner/
cargo test -p sico-runner --test env_source    # 1 passed; 0 failed; finished 0.06s
cargo test -p sico-runner --test env_corpus    # 23 passed; 0 failed; finished 0.30s
# (root)
cargo test -p sico-codegen-wasm --all-targets  # 26 passed; 1 ignored(既有); 0 failed
```

codegen 逐二进制：lib 4 passed（含 `env_clock_*` ×2 ok）、13 passed/1 ignored、intrinsic_probe 1、
script_abi 8、example 0。合计 **26 passed / 1 ignored / 0 failed**，与 STEP-0741 §2 完全一致。

## 4. Revert-red 表（交换实验；临时改后即还原）

**交换点**：`crates/sico-codegen-wasm/src/script_emit.rs` `env_indices` 分配（`@389-397`），把
`next + index` 改为 `next + (ENV_IMPORTS.len() - 1 - index)`，即反转 intrinsic→核心槽位的索引映射。
**为什么选这里**：交换 `ENV_IMPORTS` 数组顺序或字段会打破
`env_clock_wire_names_match_the_wit_and_host_registration`（它钉死数组顺序 `["now-monotonic-ms",
"elapsed-ms"]`），那属于**结构可见**交换；唯一**结构不可见**的交换是只反转 `env_indices` 映射——
因为 import section、lowered wiring 与 wire-names 测试都按 `ENV_IMPORTS` 声明顺序派生，只有
`env_indices` 单独决定每个 intrinsic 的调用槽位。该编辑为**临时**（实验用），随后完整还原。

| 状态 | 测试 | 结果（精确） |
|---|---|---|
| 交换 | `env_source`（新 e2e） | **失败**：`0 passed; 1 failed`，断言 `elapsed_first == 0`，`left: 1 right: 0`，输出 `ClockSamples { elapsed_first: 1, now_first: 1, now_second: 1, elapsed_second: 1 }` |
| 交换 | `env_corpus`（runner 结构） | ✅ 通过：`23 passed; 0 failed` |
| 交换 | `codegen --all-targets`（结构） | ✅ 通过：`26 passed; 1 ignored(既有); 0 failed`；`env_clock_*` ×2 ok |
| 还原 | `env_source`（新 e2e） | ✅ 通过：`1 passed; 0 failed`（finished 0.05s） |
| 还原 | `codegen --all-targets` | ✅ 通过：`26 passed; 1 ignored(既有); 0 failed`；`env_clock_*` ×2 ok |
| 还原 | `env_corpus` | ✅ 通过：`23 passed; 0 failed` |

**非对称性（本片要点）**：交换后新 e2e **红**（且红在 `e0 == 0` 这一确定性判别量上），而全部既有
结构测试（codegen 26 项含 2 项 `env_clock_*`、runner `env_corpus` 23 项）**保持绿**。还原后三组
全绿。交换未改任何生产文件（还原后 `git diff crates/sico-codegen-wasm/` 为空）。

## 5. 诚实性：本机验证了什么、没验证什么

- **无外部 wasmtime 二进制**：runner 以**进程内** wasmtime 47.0.2 crate 运行组件（`wasmtime =
  "=47.0.2"`，与 `env_corpus`/`http2_source` 同路径），不依赖 `wasmtime` CLI 或 `SICO_TEST_WASMTIME`。
  "本机下载 wasmtime 超时"的顾虑对本次不适用：端到端经已编译的 runner 进程内完成，未下载任何二进制。
- **全部断言实际执行并观测**：`env_source` 运行 0.05–0.06s，无 skip、无静默降级；交换红与还原绿的
  精确值见 §4（left/right 均为观测输出）。
- **根 workspace 用 MSVC 构建**：`rust-toolchain.toml` 未钉 host（channel 1.100.0），默认宿主 MSVC。
  `tools/verify.ps1 -Scope core` 硬编码 GNU（本机无 gcc.exe）**未执行**；改为直接 `cargo test
  -p sico-codegen-wasm --all-targets`（MSVC）。未跑 `-Scope core`/`-Scope docs`/`-Scope ui` 全量。
- **fmt 注记**：`cargo fmt -p sico-runner -- --check` 在既有未触碰文件上报 diff
  （`src/fs_host.rs`、`tests/process_corpus.rs`、`process_abi_proof.rs`、`fs_dir_corpus.rs`、
  `grants.rs`、`lib.rs`、`main.rs`、`process_host.rs`），**均非本片改动**；本片新增 `env_source.rs`
  未被 fmt 标记。属既有基线状态，未在本片"顺手修复"（超范围）。
- **未验证项**：checker/IR 层的既有单测（`env_clock_pair_types_as_u64` 等）在本机未重跑——本片不触及
  那些 crate 的测试面，M40 已各自 revert-red 验证；本片聚焦 runner 端到端与 codegen 结构面。

## 6. 后续片 / 残余（如实陈述）

- S2 `list_keys`、S3 `get`、S4 `platform` 仍保持类型化拒绝（M40 §5 不变），本片不启动。
- `sico.env.*` 的 check/build/run 支持矩阵与 RFC-0062 §Implementation status 的一致性更新仍属
  M40 上报的后续项，不在本片范围。
- 本片未新增后端拒绝语料（S7）；`sico.env.*` 未知名拒绝已由 checker/IR 单测覆盖。
