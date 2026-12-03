# STEP-0682 — M24 runner 可执行宿主的显式 UI 后端接线

> status: implementation + local verification complete；门 5 仍 NO-GO
> phase: M24 · date: 2026-12-01 · evidence: `internal-fixture`（手编 Component + CLI 子进程），非 `clean-room-consumer`

## 1. Objective

关闭 STATUS 登记的「可执行宿主入口未接 `with_ui_backend` ⇒ 双击仍无窗口」中**runner 可执行文件**这一段：声明 `ui@1` 的 guest 必须显式授权并接入真实 D2D 后端，否则给出类型化诊断。

## 2. Context and evidence

- 改动前 `runner/sico-runner/src/main.rs:211` 仅 `Runner::new()`；全仓 `with_ui_backend` 只在 `src/lib.rs` builder 与 `tests/*` 出现，生产 `main` 无接线。
- `tools/verify.ps1 -Scope ui` 六二进制 39/39 已证明 builder 接线可用（含真源码 × 真 OS 窗口两测），但那是测试路径，不是可执行文件路径。

## 3. Scope

只改 `runner/sico-runner/src/lib.rs`、`src/main.rs`，新增 `tests/ui_host_entry.rs`。不改 `crates/**`、D2D 渲染器、冻结语料或任何门。

## 4. Options and decision

- 选项 A：缺省自动接 UI 后端 —— 拒绝，违反显式最小权限。
- 选项 B（采用）：`--grant-ui` 显式授权；链接前探测 component 的 UI import；未授权 / 不支持版本 / 后端不可用分别返回 `ui-capability-declined` / `ui-capability-unsupported` / `ui-backend-unavailable`（exit 121），从不静默 `Ok`。

## 5. Plan

审计入口 → 新增 `UiImport` 探测与 `with_native_ui_backend` → `main` 接线 → 子进程 CLI 测试 → UI 回归。

## 6. Changes

- `src/lib.rs:1347` `enum UiImport { Absent, Supported, Unsupported(String) }`。
- `src/lib.rs:1515` `Runner::with_native_ui_backend`（非 Windows 返回 `UiError::NoWindow`，无假后端）；`:1529` `component_ui_import` 在链接前探测声明版本。
- `src/main.rs:64/177/221-248`：`--grant-ui` 与三条 typed 诊断路径。
- 新增 `runner/sico-runner/tests/ui_host_entry.rs`（6 测试：探测分类、原生/类型化后端、三条 CLI 子进程诊断）。

## 7. Validation

- `cargo test -p sico-runner --offline --test ui_host_entry -- --test-threads=1 --nocapture` → **6 passed / 0 failed**；父代理独立复跑 **6/6**。
- `cargo test -p sico-runner --offline --lib -- --test-threads=1` → **50 passed / 0 failed**。
- `cargo clippy -p sico-runner --offline --lib --test ui_host_entry -- -D warnings` → 绿；三个改动文件 `rustfmt --check` 净。
- `& ./tools/verify.ps1 -Scope ui` → `VERIFY_OK`，六二进制 39/39（父代理本轮已复跑 39/39）。
- `git diff --check` → 净。

## 8. Metrics

新增 1 个 CLI 授权开关、3 条 typed 诊断、6 个端到端子进程测试。无性能数据。

## 9. Risks and follow-ups

- **未闭合双击链路**：`sico-app run` / `sico-desktop-host open` 位于 `crates/**`，直接走 wasmtime，不调用 `sico_runner::Runner`，因此仍未接线；不能据本步翻转 M24 门 5。
- 证据标签为 `internal-fixture`（手编 Component + CLI 子进程），不等于 `clean-room-consumer` 双击证据。
- 门 5 仍 NO-GO（G4 `select` 合同缺口、门 3/6/7 未满足）；`frame_corpus` 宿主差异按 owner 已批准情形保持不变。

## 10. Audit links

[`STEP-0581`](./STEP-0581-m24-runner-ui-d2d-backend-wiring.md)、[`STEP-0678`](./STEP-0678-m24-ui-verification-and-frame-digest-host-reconciliation.md)；`runner/sico-runner/src/main.rs:221-248`。
