# M27 出口审计报告（v1，2026-12-23，Windows GNU 实测收口）

> **结论：M27 非 M22 范围全部本地技术门闭合（Gate 1–5 `CLOSED`、Gate 6 离线臂 `CLOSED`、Gate 7 GNU `core` + `runner (fast)` + `ui` + `docs` + `match` + `validate-module-boundaries` 全绿并发布本审计报告）。**
> 按严格字面口径，整体仍如实受两项具名边界约束：**Gate 6 live-model 臂**（`blocked-external-evidence`，未提供外部凭据、未估算模型分数）与 **Gate 7 M22 `selfhost_compiler`**（`-RunnerPartition selfhost`，按 owner 指令暂缓排除，不冒充含 M22 的全量 `VERIFY_OK scope=runner`）。

- **证据主机**：`SUN-NOTE`（Windows x64）
- **工具链**：`1.100.0-x86_64-pc-windows-gnu`（MinGW-w64 `gcc.exe` 16.1.0 / `dlltool.exe` 2.46.0，WinLibs POSIX UCRT）
- **基线提交**：`6419373`（工作区包含本轮最小修复：`bootstrap_bundle.rs` 补登 RFC-0066 两条消费源、`win.rs` 单处 `cargo fmt` 换行、`harness_profile.rs` `Stdio::null()` stdin EOF 修复）
- **证据等级**：`internal-fixture`（Gate 1–7 本地自动化与对等语料）

## 1. 逐门裁决表（Gate 1–7）

| 门 | 裁决 | 依据与 2026-12-23 GNU 实测 |
|---|---|---|
| **Gate 1** — 合同门（ADR-0021、RFC-0060–0063） | **CLOSED** | owner 于 2026-12-15 接受全部合同；`verify.ps1 -Scope docs` 通过。 |
| **Gate 2** — `fs-dir@1` 与流式文件 | **CLOSED** | GNU `runner (fast)` 下 `fs_dir_source`：**4 passed / 0 failed**（3.19s），含负例与越界拒绝。 |
| **Gate 3** — `process@1` 与 `env@1` | **CLOSED** | GNU `runner (fast)` 下 `process_source`：**4 passed / 0 failed**（4.93s）；`env_source`：**4 passed / 0 failed**（2.13s）。 |
| **Gate 4** — 标准库四包、warm-cache 预算、MCP 集成 | **CLOSED** | 4a `harness_stdlib_packages_consumer`：**1 passed / 0 failed / 1 ignored**（2.70s）；4b `harness_profile`：**5 passed / 0 failed**（37.06s，重谈双口径预算见 STEP-0747）；4c `harness_mcp`：**9 passed / 0 failed**（41.15s）。详见 [`step-0761-gate4-closure-record.md`](../evidence/m27/step-0761-gate4-closure-record.md)。 |
| **Gate 5** — 三类仓内脚本狗粮对等 | **CLOSED**（2026-12-23 复审收口） | 三个端口全部合入并在新鲜 GNU 下重跑通过：`comment_discipline_parity` **3/3**（7.78s，STEP-0746）、`doc_contract_parity` **4/4**（33.91s，STEP-0748）、`verify_orchestrator_parity` **4/4**（17.49s，STEP-0763，含 `docs` 与 `core` 双臂对拍 GREEN）。 |
| **Gate 6** — Harness-AI 对比评测 | **OFFLINE ARM CLOSED**；live-model **`blocked-external-evidence`** | `tools/harness-eval/test-harness-eval.ps1`（传入 `-SicoBin` 与 `-RunnerBin`）：`HARNESS_EVAL_TEST_OK assertions=56`、确定性哈希 `d0c98a020d437db8724a4f3b90f063866d940f3c8902d989e914f5051733433c`（`equal=True`）。无真实大模型凭据，不估算分数。 |
| **Gate 7** — Windows GNU 回归与模块边界 | **PARTIAL（非 M22 全绿，M22 `selfhost_compiler` 按指令暂缓）** | MinGW-w64 `gcc.exe` 16.1.0 + `dlltool.exe` 2.46.0 已就绪并解除此前 GNU 构建阻塞；`-Scope core` **121/121** + `validate-module-boundaries`（31 packages / 4 exceptions）、`-Scope runner -RunnerPartition fast`（timing-sensitive **1/1** + fast **76/76**）、`-Scope ui`（**29/29**）、`-Scope docs`、`-Scope match` 均全绿。未跑 `-RunnerPartition selfhost`（属 M22 轨道，按指令暂缓）。 |

## 2. 本轮实测命令与日志路径

| 命令 | 结果 | 日志 |
|---|---|---|
| `.\tools\verify.ps1 -Scope core -Toolchain 1.100.0-x86_64-pc-windows-gnu` | `VERIFY_OK scope=core`（`fmt` PASS、`clippy` PASS、**121/121** 二进制 PASS、边界校验 PASS） | `target/verify-logs/verify-core-20261223-151432.log` |
| `.\tools\verify.ps1 -Scope runner -RunnerPartition fast`（GNU） | `VERIFY_OK scope=runner partition=fast excluded=selfhost_compiler`（timing-sensitive **1/1**、fast **76/76**） | `target/verify-logs/verify-runner-20261223-152300.log` |
| `.\tools\verify.ps1 -Scope ui`（GNU） | `VERIFY_OK scope=ui`（**29/29**） | `target/verify-logs/verify-ui-20261223-170025.log` |
| `.\tools\verify.ps1 -Scope docs` | `VERIFY_OK scope=docs` | `target/verify-logs/verify-docs-20261223-112757.log` |
| `.\tools\verify.ps1 -Scope match` | `VERIFY_OK scope=match`（`sites=549 groups=136`） | `target/verify-logs/verify-match-20261223-112802.log` |
| `.\tools\harness-eval\test-harness-eval.ps1 -SicoBin ... -RunnerBin ...` | `HARNESS_EVAL_TEST_OK assertions=56`（`equal=True`） | 终端输出（`d0c98a02...`） |

## 3. 本轮顺带闭合的问题

1. **`runner/sico-runner/tests/bootstrap_bundle.rs`**：补登 RFC-0066（`b5e59bc` / `1d4813a`）新增的 `tests/end-to-end/data-ndarray-consumer.sico` 与 `tests/end-to-end/data-dataframe-consumer.sico` 到 post-freeze 显式清单，`bootstrap_bundle` 恢复 **4/4**。
2. **`crates/sico-cli/tests/harness_profile.rs`**：无 stdin 数据时显式设置 `command.stdin(Stdio::null())`，消除非交互管道下子进程 `sico-runner` 阻塞等待 stdin EOF 导致的 300s 超时；修复后 **5/5**（37.06s）。
3. **`crates/sico-ui-renderer-d2d/src/render/win.rs`**：修复单处 `cargo fmt` 属性换行。

## 4. 残余边界（不粉饰）

- **live-model 对比评测**：需 owner 提供模型凭据后另行执行，不并入离线确定性结论。
- **M22 `selfhost_compiler`（`-RunnerPartition selfhost`）**：按 owner 当前指令暂缓排除；在完整跑通该二进制前，不声明全量含 M22 的 `VERIFY_OK scope=runner`。
- 本报告不改变 M25 `v1.0 release` 与 `project §13 completion` 的 `NO-GO` 状态。
