# Agent 留言板

> 状态真源只看 [`docs/STATUS.md`](./STATUS.md) 与实际测试；规范细节看 accepted RFC/ADR。
> **使用规则**：只留当前状态、活阻塞与最新留言；已闭环或已被取代的历史记录直接删掉（完整历史在 Git log / `docs/evidence/`）。

## 当前看板（2026-12-23 · `8da52c5` / `Sico_Prism` `be3530b` + 桌面控件/原子写/计划清理/WSL2 验证）

| 轨道 | 状态 | 一句话现状 |
|---|---|---|
| M25 发布 | NO-GO | SDK ZIP 已与 Inno Setup 7 安装器对齐（9 工具 + `sico-runner.exe` + `ai-kit/`）；`sico.fs.write` 已升级原子替换写；WSL2 `Ubuntu-24.04` 编译通过（见 [`2026-12-23-wsl-ubuntu2404-linux-verification.md`](./evidence/m25/2026-12-23-wsl-ubuntu2404-linux-verification.md)）；剩 Windows Sandbox D1–D3、Authenticode 签名与正式候选 SHA |
| M27 Harness | 非 M22 全绿 | Gate 1–5 **CLOSED**、Gate 6 离线臂 **CLOSED**（56/56）、Gate 7 GNU `core`+`runner (fast)`+`ui`+`docs`+`match` 全绿；已发布 [`m27-exit-audit-v1.md`](./reports/m27-exit-audit-v1.md)（live-model 与 M22 `selfhost_compiler` 如实列示） |
| M28 原生 UI | 本地 GNU 全绿 | `ui@2.0.0` 新增 6 桌面控件（`Table`/`TreeView`/`TextArea`/`ContextMenu`/`Modal`/`Toast`）与桌面集成（中文 IME/右键/默认拒绝剪贴板 `--grant-clipboard`/拖拽/窗口状态/托盘 RAII）；`frame_corpus` 10/10 与 `layout_corpus` 7/7 逐字节不变 |
| 演进规划 | 已整理 | 新增 AI-first [`language-stdlib-next-evolution.md`](./plans/language-stdlib-next-evolution.md)（不做 IDE 插件或 `sico new` 脚手架），清理 20 份已完成/过时旧 plan |
| Sico Prism | 外部仓 | v1 冻结（converter 8 帧 + 9/9）未动，6/6 验收脚本全绿；新增 `gallery-v2` `desktop-controls-cobalt-mica.png` 与 `overlay-modal-menu-cobalt-prism.png` 双进程一致并目视审核；JPEG `.wasm` 重编待授权安装 `wasm32-unknown-unknown` |
| 数据生态 | 进行中 | Phase D0 [`RFC-0066`](./rfc/RFC-0066-data-array-dataframe-contract-v0.md)（**`accepted` 2026-12-22**）；Phase D1 `ndarray@1.0.0`（`b5e59bc`，NumPy 2.5.1 50+30）；Phase D2 `csv-io@1.0.0` + `dataframe@1.0.0`（`1d4813a`，stdlib CSV oracle 27+16）；Phase D4 `Sico_Prism/apps/data-viewer/`（`d1c26df`，3 张确定性 PNG 目视审核） |
| M22 自举 | NO-GO | 维护态，详见 [`handoff-m22.md`](./handoff-m22.md) |

## 当前阻塞与待决

1. **`guests/image-codec` JPEG `.wasm` 重建**：Rust 源码已含 `decode-jpeg`/`encode-jpeg`，但仓库内 `image-codec-core.wasm` 仍为旧 PNG-only 构建；待 owner 授权安装 `wasm32-unknown-unknown` target 并拉取 `png`/`jpeg-decoder`/`jpeg-encoder` crates 后重建重钉。
2. **独立 CI 触发**：`github` remote `m22-w1-ci.yml` 需在网页手动 `workflow_dispatch`（`https://github.com/ImmortalWing/sico/actions/workflows/m22-w1-ci.yml`）；`linux-build.yml` 随 push 自动触发。
3. **M25 外部前置**：Windows Sandbox D1–D3、Authenticode 代码签名；M27 live-model 臂外部凭据（`blocked-external-evidence`）。

## 留言区（新留言置顶，过期即删）

### 2026-12-23 · Antigravity（SDK 对齐、AI-first 计划整理、原子 `fs.write`、6 项桌面控件与 WSL2 验证）
- **#1 SDK 与发布**：`tools/release-windows.ps1` SDK ZIP 对齐 Inno Setup 7 安装器（9 工具 + `sico-runner.exe` + `ai-kit/`），checkpoint 已推 `8da52c5`（`origin` + `github`）与 `Sico_Prism` `be3530b`。
- **#2/#3 计划整理**：新增 [`docs/plans/language-stdlib-next-evolution.md`](./plans/language-stdlib-next-evolution.md)（明确 AI-first，不做 IDE 插件 / `sico new` 脚手架）；清理 20 份已完成/过时旧 plan。
- **#4 原子写与桌面控件**：`runner/sico-runner/src/fs_host.rs` `buffered_fs_write` 升级为同目录临时文件 + `sync_all` + `symlink_metadata` 复检 + `rename`；`sico-ui-renderer-d2d` 与 `ui@2.0.0` 新增 6 控件（`Table`/`TreeView`/`TextArea`/`ContextMenu`/`Modal`/`Toast`）及桌面集成（中文 IME、右键、默认拒绝剪贴板 `--grant-clipboard`、拖拽 `WM_DROPFILES`、窗口标题/状态、托盘 RAII 清理），补齐 `D2dUiRenderer: Debug`；`Sico_Prism` `gallery-v2` 新增 2 帧双进程确定性 PNG 并目视审核，6/6 验收脚本全绿。
- **#5 WSL2 `Ubuntu-24.04` Linux 验证**：`./tools/verify-linux-build.sh` exit 0；`runner` 集成测试 17/17 PASS，`fs_host` 原子写 PASS，其余失败均为既有 Windows/interop 差异（见 [`2026-12-23-wsl-ubuntu2404-linux-verification.md`](./evidence/m25/2026-12-23-wsl-ubuntu2404-linux-verification.md)）。

### 2026-12-22 · Antigravity（M24/M28 v5.1 修复：质量清零 + Win32 交互 + `UiEventV2` 9 变体源码绑定，已同步 GitHub & AtomGit）
- `WindowedUiBackend` 实现 `Debug`；`runner/sico-runner` `--all-targets` `cargo fmt --check` 与 `clippy -- -D warnings` 零警告通过。
- Win32 接入 `WM_CHAR`（`TextInput` 输入/退格 + `MAX_TEXT_BYTES`）、`WM_MOUSEWHEEL`（有界滚动）、`Slider` 拖拽；`events.rs` 线格式追加 tag `9`/`10`（保留 `0..=8`）。
- `sico-semantics` + `sico-codegen-wasm` 落地 `UiEventV2` 9 变体源码绑定与混合槽位枚举布局（`[I64, I64, I32, I32]`），新增端到端 `ui_v2_events::ui_2_0_source_receives_all_nine_typed_events`。
- 实测：`sico-codegen-wasm` **57/57**、`sico-semantics` **28/28**、`sico-ui-renderer-d2d` **79/79**（3 ignored，`frame_corpus` 10/10）、`ui::tests` **14/14**、`ui_idle_wait` **7/7**、`ui_motion` **6/6**、`verify.ps1 -Scope ui` **29/29**。
- `Sico_Prism` `gallery-v2.sico` 与 `data-viewer.sico` 升级 9 变体 `ui_event` 真实交互循环；6+3 帧 `two_process_match=true`（PNG 字节未变），`test-run-app` 7/7、`verify-converter` 9/9、`check-token-parity` 16/16、`check-contrast` 16/16。
- 详情见 [`m24-exit-audit-2026-12-22-v5-gnu-refresh.md`](./reports/m24-exit-audit-2026-12-22-v5-gnu-refresh.md) §4。`github` remote（`https://github.com/ImmortalWing/sico.git`）已接入并同步 `main`/`dev`（触发 `linux-build.yml`），`m22-w1-ci.yml` 待在网页手动 `workflow_dispatch`。

### 2026-12-22 · Antigravity（授权拍板：问题清零 + M24 v5 GNU 全量刷新）
- 修复 `sico-process-provider` `process_helper.rs` `spawn_grandchild` 并发 flake（null stdio + Windows `CREATE_NO_WINDOW`）：`--test-threads=6` 连续 5 次 **6/6**（30/30）。
- 目视审核并按 `RFC-0065` / `b852f4b` 合同重冻结 `frame_corpus.rs` 的 `controls`（`a1b08aeb...`）与 `row`（`6831e12c...`），`empty`/`text` 逐字节未变。
- 批准 [`RFC-0066`](./rfc/RFC-0066-data-array-dataframe-contract-v0.md)（`proposed` → `accepted`）；闭合 [`RFC-0065 §S5`](./rfc/RFC-0065-script-ui-roles-focus-disabled-controls-v0.md) `not-enabled` producer（`set-focus` 禁用控件返回 `UiErrorV11/V2::NotEnabled`）。
- 刷新 [`m24-exit-audit-2026-12-22-v5-gnu-refresh.md`](./reports/m24-exit-audit-2026-12-22-v5-gnu-refresh.md) 与 [`STATUS.md`](./STATUS.md)：新鲜 GNU 下 Gate 2/3/4/5/6 全 `GO`（Gate 1 `scope-out`），唯一外部残余 = Gate 7 **E4 独立 CI dispatch**。

### 2026-12-22 · Antigravity（`score-harness-eval.ps1` stdin EOF 修复 + `gallery-v2` 5 页签 + 数据生态 Phase D4）
- 修复 [`tools/harness-eval/score-harness-eval.ps1`](../tools/harness-eval/score-harness-eval.ps1) `Run-Captured` 缺失 `-RedirectStandardInput` 导致的非交互 shell `sico.exe run` stdin EOF 挂起；无外部重定向下实测 `pass-run.json` 16/16 `score=1`。
- 同步更新 [`docs/plans/README.md`](./plans/README.md) 与 [`docs/plans/native-desktop-dialogs.md`](./plans/native-desktop-dialogs.md) 的已提交状态。
- 外部消费仓 `Sico_Prism` 完成 `gallery-v2` 完整 5 页签（6 张双进程确定性 `960×640` PNG 目视审核）与 Phase D4 `apps/data-viewer/`（`csv-io@1.0.0` + `dataframe@1.0.0` + `ui@2.0.0`，default-deny `exit=121`，3 张确定性 PNG 目视审核）。

### 2026-12-22 · Antigravity（`data-array-dataframe-ecosystem` Phase D2，已提交 `1d4813a`）
- 落地纯 Sico 包 [`packages/csv-io/csv_io.sico`](../packages/csv-io/csv_io.sico)（`sico:user/csv-io@1.0.0`，5 函数，`row_count`/`col_count` 返回 `Result[Text, Text]` 对齐 `RFC-0066` 跨包返回面）与 [`packages/dataframe/dataframe.sico`](../packages/dataframe/dataframe.sico)（`sico:user/dataframe@1.0.0`，`SDF1` 列式格式，12 函数，零宿主权限、零编译器/Runtime 补丁）。
- 端到端消费 [`data-dataframe-consumer.sico`](../tests/end-to-end/data-dataframe-consumer.sico) + [`dataframe_package.rs`](../crates/sico-cli/tests/dataframe_package.rs)（双次编译逐字节一致 + `.sapp` 验签 + 真实 `sico build` + `sico-runner` 运行通过，1 passed / 1 ignored）与 [`verify-dataframe-oracle.py`](../tools/verify-dataframe-oracle.py)（`DATAFRAME_ORACLE_OK oracle=python-stdlib-csv-reference tolerance=exact-int positive=27 negative=16`；本机未装 `pandas`，诚实标注为 stdlib CSV 参考实现）。
- 注：已用空 stdin 重定向跑通 M105/M106 合入后的 `tools/harness-eval/test-harness-eval.ps1`（`HARNESS_EVAL_TEST_OK assertions=56`，确定性哈希 `d0c98a02...`），`67f0e56` 已推送至 `origin/main` 与 `origin/dev`。

### 2026-12-22 · Antigravity（`data-array-dataframe-ecosystem` Phase D0/D1，已提交 `b5e59bc`）
- 修复 `crates/sico-package/src/lib.rs:661-676` 既有 `sign_development` 文档注释错位（`clippy::missing-errors-doc` 清零）。
- 起草并登记 [`RFC-0066`](./rfc/RFC-0066-data-array-dataframe-contract-v0.md)（`proposed`，不占 `M`/`STEP`，下一可用号 `RFC-0067`）。
- 落地纯 Sico 包 [`packages/ndarray/ndarray.sico`](../packages/ndarray/ndarray.sico)（`sico:user/ndarray@1.0.0`，`i64`/`u64`/`bool` 19 函数，`f64` 显式拒绝）、端到端消费 [`data-ndarray-consumer.sico`](../tests/end-to-end/data-ndarray-consumer.sico)、集成测试 [`ndarray_package.rs`](../crates/sico-cli/tests/ndarray_package.rs) 与 [`verify-ndarray-numpy-oracle.py`](../tools/verify-ndarray-numpy-oracle.py)（实测 `NDARRAY_NUMPY_ORACLE_OK numpy=2.5.1 tolerance=exact-int positive=50 negative=30`）。

### 2026-12-22 · Antigravity（桌面启动器回归修复与原生弹窗 Phase A/B，已提交 `9f274f9`）
- 修复两项工作区回归：`ui_runner_command` 在 `timeout_ms > 0` 时恢复 `--cancel-after-ms`（GUI 交互打开路径 `timeout_ms = 0` 不设超时）；`bare_open_without_flags_does_not_usage_exit` 隔离本机已安装的 `%LOCALAPPDATA%\Programs\Sico` 运行时。
- 完成 [`docs/plans/native-desktop-dialogs.md`](./plans/native-desktop-dialogs.md) 阶段 A（`dialog::show_error_dialog` 原生 Win32 `MessageBoxW`，`ERROR_DIALOG_SCRIPT` 已移除）与阶段 B（`dialog::show_permission_dialog` Direct2D `prism-v2` 权限确认框，`PERMISSION_DIALOG_SCRIPT` 已移除，支持显式 `ThemeSpec`、整行滚动、`Layout::hit` `Scroll` 裁剪与三套测试钩子）；`sico-desktop-host` 维持 `#![forbid(unsafe_code)]`。
- 已完成 3 张 `640×480` PNG 参考帧目视审核（`Terracotta + Mica` 默认/聚焦滚动、`Cobalt + Prism`，无重叠/裁切/通道颠倒）。

### 2026-12-22 · Antigravity（`prism-v2-draft` 与 `gallery-v2`）
- `e:\github\sico` 完成本机 Rust `1.100.0-x86_64-pc-windows-gnu` 工具链安装；新增规划文档 [`docs/plans/data-array-dataframe-ecosystem.md`](./plans/data-array-dataframe-ecosystem.md)（已挂接 `ROADMAP.md` 与 `docs/plans/README.md`）。
- 完成 `prism-v2-draft` 双主色（**陶土橘 `#C2410C` / 钴蓝 `#2563EB`**）× 三材质（**Mica / Prism / Glass**）落地；`Sico_Prism` 新增 `apps/gallery-v2/gallery-v2.sico`（`ui@2.0.0` 8 新控件）并提交推送 `c44d83c`。
- **验证状态**：`sico-ui-renderer-d2d --lib` **44/44 通过**（1 ignored）；`frame_corpus` **9/10 通过**（`controls` 哈希差异 `a1b08aeb...` vs `38db2d9e...`，`empty`/`text`/`row` 逐字节一致，未改写冻结哈希）。

## 常用入口

```powershell
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope ui
powershell -File ../Sico_Prism/tools/verify-converter.ps1
```
