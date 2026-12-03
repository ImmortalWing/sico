# STEP-0691 — M22：账本测量并行化与阶段耗时归因

> status: implementation + 4-group determinism + full-parallel verified（不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-02 · evidence: `internal-fixture`

## 1. Objective

在不改变任何 verdict、摘要、闭包 bound、fuel/内存限额或 Rust oracle 的前提下，降低 `sico_compiler_reproduces_the_frozen_match_site_ledger` 的墙钟时间。先实测归因，再只优化调度，不为提速牺牲判据。

## 2. Context and evidence

- STEP-0687 权威全量：`cargo test --test selfhost_compiler -- --test-threads=1` = **296 passed / 0 failed / 15 ignored，7,943.44 s**。
- STEP-0684 单独账本测试：`1 passed / 0 failed / 309 filtered，7,421.90 s`。两者相减 ⇒ 其余 295 个测试合计仅 **≈521 s（8 m 42 s）**，账本测试占全量 **≈93.4%**。
- 增量构建已不是瓶颈：`cargo test --no-run --test selfhost_compiler` = **1.61 s**（STEP-0690 §6/§7）。
- 本步新增 `SICO_M22_MATCH_PROFILE=1`，对三类代表组实测阶段耗时：

| 组 | verdict | `guest_ir` | `rust_lower` | `oracle_component` | `guest_component` |
|---|---|---:|---:|---:|---:|
| `codegen.sico:cg_next` | `ir-equal+component-equal` | 7,487 ms | 1 ms | 1 ms | 57 ms |
| `parser.sico:gw_intrinsic_call_packed` | `ir-equal+component-other:FuelExhausted` | 11,486 ms | 323 ms | 63 ms | **83,363 ms** |
| `parser.sico:scalar_ir` | `closure-too-large:179fn/1080855B` | 0 ms | 0 ms | 0 ms | 0 ms |

**根因**：126 组中 **79 组**的 verdict 是 `ir-equal+component-other:FuelExhausted`。这些组在第二次 guest 调用（`--emit-component-hex`）上把 800e9 fuel 跑到耗尽，单组约 83 s；79 × ≈83 s ≈ 6,557 s，正好解释 ≈2 h 的绝大部分。第一次 guest lower 只需 ≈11 s，Rust oracle 只需亚秒级。

## 3. Scope

只改 `runner/sico-runner/tests/selfhost_compiler.rs` 的测试工具路径。不改 `selfhost/*.sico`、Rust oracle、闭包 bound（256 fn / 1 MiB）、fuel/内存/timeout、账本 schema 或任何门/ADR-0015。默认（未设新环境变量）路径保持串行不变。

## 4. Options and decision

- 选项 A（不采用）：降低 `guest_component` 的 fuel 上限来更快得到 `FuelExhausted`。这改变限额语义，且可能把原本 green 的组翻成 exhaustion；判据不允许。
- 选项 B（不采用）：用第一次 guest IR 与 Rust canonical IR 相等推断组件相等，跳过第二次 guest 调用。这把「guest 组件字节已实测」降为「由 IR 相等推断」，证据级别下降；本步不做。
- 选项 C（采用）：**组级并行**。每组本来就拥有独立的 `PreparedProgram` 槽、Store、fuel 与 Engine，并行只改变调度，不改变任何单组计算。用 `SICO_M22_MATCH_PARALLEL=n` opt-in，`n` 夹到 `default_pool_slots()`（本机 4），避免 worker 争抢槽位。

## 5. Changes

- `match_compare_site` 增加 `SICO_M22_MATCH_PROFILE=1` 阶段计时（guest lower / Rust lower / Rust component oracle / guest component），只打印，不影响 verdict 或摘要。
- 测量报告名可由 `SICO_M22_MATCH_REPORT` 指定，诊断性分组运行不再覆盖权威 `actual.json`。
- `match_write_actual_report` 加全局写锁；并行 worker 仍按 target 顺序写快照，保留 STEP-0550 的逐组崩溃安全语义。
- `match_measure_groups_seeded` 支持 `SICO_M22_MATCH_PARALLEL=n`：队列取号、结果按索引回填；脏组续测的种子组保留在每次快照和最终报告中。
- 默认路径（`SICO_M22_MATCH_PARALLEL` 未设）仍是原来的串行循环。

## 6. Validation

- 4 组 `FuelExhausted` 对照（`gw_intrinsic_call_packed`、`while_call_rhs_packed`、`gw_fixed_compare_operand_packed`、`gw_compare_packed`）：
  - 串行：`1 passed / 0 failed`，**381.55 s**（整条命令 383 s）。
  - `SICO_M22_MATCH_PARALLEL=4`：同样 `1 passed / 0 failed`，**136.98 s**（整条命令 140 s）。**加速 2.74×**。
  - 两份 `actual` 报告 **1,608 B 逐字节相同**，4 个 key 的 verdict / `source_sha256` / `ir_sha256` / `component_sha256` 全部一致。
- 全量并行验证（`SICO_M22_MATCH_PARALLEL=4 SICO_M22_MATCH_REPORT=actual-parallel-full.json --test-threads=1`）：**1 passed / 0 failed / 311 filtered，2,577.61 s**（整条命令 2,580 s）；相对 STEP-0687 串行账本测试 **7,421.90 s** = **2.88×** 加速。报告 `%TEMP%/sico-m22-match-coverage/actual-parallel-full.json` 覆盖 **126/126 组**、49,234 B；逐组与冻结账本 503 站核对 **verdict / source_sha256 / ir_sha256 / component_sha256 全部一致（mismatches=0）**，分布为 `FuelExhausted` 79 / `component-equal` 42 / `guest-refused` 4 / `closure-too-large` 1。`census --check` = `LEDGER_CURRENT sites=503 groups=126 epoch=sico-m22-match-harness-v1`。**全量并行已验证**。
- 编译：`cargo test --no-run --test selfhost_compiler` 通过，无警告。

## 7. Metrics

- 已证实 4 组重组加速 **2.74×**，且结果逐字节不变；全量 **126 组加速 2.88×**（7,421.90 s → 2,577.61 s），报告与账本零不一致。
- 估算「≈2 h → ≈45 min」被全量实测修正为 **≈2 h → ≈43 min**；串行全量仍是权威默认路径，并行保持 opt-in。
- 本轮不改变出口纪律：权威全量仍只在 `measurement_epoch` 变化或门复审时跑；并行化只降低那一次的成本。

## 8. Risks and follow-ups

- 并行化依赖 `PreparedPool` 的槽隔离（每个 slot 独立 `Runner`/Engine，每次 run 新建 Store/fuel）。若将来改为共享 Engine，必须重新验证确定性。
- `default_pool_slots()` 上限 4，防止内存放大（每 slot 可持 2.5 GiB guest 预算）。更高并行度需要单独的容量证据。
- 是否把并行设为默认、或是否接受选项 B 的证据降级，属 owner 决定；本步保持 opt-in。
- 未翻任何门；未 commit/push。
