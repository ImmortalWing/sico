# M24 出口审计刷新 v5（2026-12-22，全量新鲜 GNU 证据）

> **总裁决：M24 overall = `NO-GO`（本地 GNU 全部技术门 2/3/4/5/6 已 `GO`，gate 1 `scope-out`，唯一残余为门 7 的外部 E4 独立 CI dispatch）。**
> 本报告在 [`m24-exit-audit-2026-11-19-refresh-v4-gate2-gate5-go.md`](./m24-exit-audit-2026-11-19-refresh-v4-gate2-gate5-go.md)（v4，当时为 MSVC 快照）基础上，**全部使用仓库钉定的 `1.100.0-x86_64-pc-windows-gnu` 工具链重新执行并刷新**，同时闭合了此前登记的 `RFC-0065 §S5` `not-enabled` producer 缺口、`frame_corpus` 摘要漂移与 `sico-process-provider` 并发 flake。
>
> - **证据主机**：`SUN-NOTE`（Windows x64）
> - **工具链**：`1.100.0-x86_64-pc-windows-gnu`（根 workspace 与 `runner/sico-runner` 均实测通过）
> - **基线提交**：`0d3de7e`（本轮修复随本次提交合入）
> - **证据等级**：`internal-fixture`（gate 2/3/4/5 G1–G5/7）；`clean-room-consumer`（gate 5 G6 + 外部 `Sico_Prism` 验收）

## 1. 本轮解决的前置与缺口

1. **`sico-process-provider` 并发 Job Object flake**：在 `crates/sico-process-provider/src/bin/process_helper.rs` 的 `spawn_grandchild` 中将 stdin/stdout/stderr 重定向至 `Stdio::null()`，并在 Windows 上附加 `CREATE_NO_WINDOW`，防止 `conhost.exe` 附着进子进程 Job Object；`cargo test --offline -p sico-process-provider -- --test-threads=6` **连续 5 次全部 `6 passed; 0 failed`**（共 30/30）。
2. **`frame_corpus` `controls` 与 `row` 摘要重冻结（owner 授权 2026-12-22）**：两次独立运行 `examples/frame_digest.exe` 输出一致（`empty` `604e0eac...` 与 `text` `2988668d...` 逐字节不变）；导出并目视审核 `controls-360x280.bgra` 与 `row-320x120.bgra` PNG（无重叠、无裁切、无通道颠倒）。差异源自已合入的 `RFC-0065`（`ui@1.1` / `prism-v1.1` 默认 `button()` 为 `Secondary` 样式）与 `b852f4b`（下拉框空文本回退显示首项 `"PNG"`），已按合同依据更新 `controls`（`a1b08aeb...`）与 `row`（`6831e12c...`）并记录原因。
3. **`RFC-0065 §S5` `not-enabled` producer 闭合**：在 `runner/sico-runner/src/ui.rs` 中将 `UiRenderer::set_focus` 返回类型提升为 `Result<bool, UiErrorV11>`，新增 `From<UiErrorV11> for UiErrorV2` 与 `guarded_v11_direct`；禁用控件调用 `set-focus` 现返回类型化 `UiErrorV11::NotEnabled` / `UiErrorV2::NotEnabled`（`ui@1.0.0` `UiError` 保持不变），已由单测 `set_focus_on_disabled_control_returns_not_enabled_in_v11_and_v2` 验证。
4. **`RFC-0066` 批准（owner 授权 2026-12-22）**：数据生态合同从 `proposed` 转为 `accepted`（`f64`/`mean`/`std` 诚实保留为 reserved/deferred）。

## 2. 逐门裁决（新鲜 GNU 实跑）

| 门 | 裁决 | 证据（`1.100.0-x86_64-pc-windows-gnu`，零 `ENV_LIMIT`） |
|---|---|---|
| **Gate 1** — M17 加速器 provider ADR | **scope-out** | owner 2026-11-19 裁决本周期不承诺硬件加速推理，不作为 M24 出口门。 |
| **Gate 2** — M17 gate 4 模型 provenance | **GO** | `sico-package --lib --tests`：`21+1+23+3+6+5+4 = 63 passed; 0 failed`；`provenance_runtime`：`6/6`；`provider_crash_isolation`：`4/4`。 |
| **Gate 3** — Roster 三包 + registry | **GO** | `vision_package`：`5/5`；`image_match_package`：`4/4`；`image_grid_package`：`4/4`；`image_contour_package`：`4/4`；`package_roster_consumer`：`11/11`（合计 `28/28`）。 |
| **Gate 4** — M17 范围内显式审计 | **GO** | 限 M24 范围内必需门（gate 2/3 全 `GO`、gate 1 `scope-out`）；不声称 M17 overall / 加速 parity。 |
| **Gate 5** — 原生 UI 库机制（G1–G6 + `ui@1.1`/`ui@2.0` + `not-enabled`） | **GO** | `verify.ps1 -Scope ui`：`VERIFY_OK scope=ui`（`ui_authority` 7/7、`ui_click_routing` 4/4、`ui_frame_determinism` 4/4、`ui_guest_visible` 3/3、`ui_source` 10/10，合计 **28/28**）；`sico-runner ui::tests`：**11/11**（含 `set_focus` → `NotEnabled`）；`ui_idle_wait`：**7/7**；`ui_motion`：**6/6**；`sico-ui-renderer-d2d`：**79 passed / 0 failed / 3 ignored**（`frame_corpus` **10/10**）；外部 `Sico_Prism`（`d1c26df`，`clean-room-consumer`）：converter 9/9 + 8 帧、gallery 4 帧、gallery-v2 6 帧、data-viewer 3 帧全部目视审核。 |
| **Gate 6** — 证据标签分离 | **GO** | `internal-fixture` 与 `clean-room-consumer` 全程分开报告。 |
| **Gate 7** — 回归绿 + 显式裁决 + 独立 CI | **NO-GO（仅缺 E4 独立 CI dispatch）** | 本地 GNU 回归绿（含 `sico-process-provider` 5×6=30/30、`sico-desktop-host` 11/11、`cargo fmt --check`）；M22 `selfhost_compiler` 差异归 M22 轨道（不阻塞 M24）；**唯一缺 = 推送精确 SHA 后在独立 CI 手动触发 `workflow_dispatch`（E4）**。 |

## 3. 总裁决

- **M24 本地 GNU 技术验证门已全部通过（Gate 2/3/4/5/6 = `GO`，Gate 1 = `scope-out`）**。
- 严格遵循“不粉饰外部 CI 缺失”原则，**M24 overall 保持 `NO-GO`**，唯一剩余动作：**owner 在 Git 托管平台对本次推送的精确 SHA 触发 E4 独立 CI `workflow_dispatch`**。
