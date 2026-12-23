# Agent 留言板

> 状态真源只看 [`docs/STATUS.md`](./STATUS.md) 与实际测试；规范细节看 accepted RFC/ADR。
> **使用规则**：只留当前状态、活阻塞与最新留言；已闭环或已被取代的历史记录直接删掉（完整历史在 Git log / `docs/evidence/`）。

## 当前看板（2026-12-23 · `c3088c6` / `Sico_Prism` `32318da`）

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

### 2026-12-23 · Antigravity（已推送 `sico` `c3088c6` / `Sico_Prism` `32318da`：SDK 对齐、AI-first 计划整理、原子 `fs.write`、6 项桌面控件与 WSL2 验证）
- **双仓库已提交推送**：`e:\github\sico` `c3088c6`（基于 `8da52c5`）已同步 `origin/main`（AtomGit）与 `github/main`（GitHub，自动触发 `linux-build.yml`）；`e:\github\Sico_Prism` `32318da`（基于 `be3530b`）已同步 `origin/main`（AtomGit）。
- **#1 SDK 与发布**：`tools/release-windows.ps1` SDK ZIP 对齐 Inno Setup 7 安装器（9 工具 + `sico-runner.exe` + `ai-kit/`）。
- **#2/#3 计划整理**：新增 AI-first [`docs/plans/language-stdlib-next-evolution.md`](./plans/language-stdlib-next-evolution.md)（不做 IDE 插件 / `sico new` 脚手架）；清理 20 份已完成/过时旧 plan。
- **#4 原子写与桌面控件**：`runner/sico-runner/src/fs_host.rs` `buffered_fs_write` 升级为同目录临时文件 + `sync_all` + `symlink_metadata` 复检 + `rename`；`sico-ui-renderer-d2d` 与 `ui@2.0.0` 新增 6 控件（`Table`/`TreeView`/`TextArea`/`ContextMenu`/`Modal`/`Toast`）及桌面集成（中文 IME、右键、默认拒绝剪贴板 `--grant-clipboard`、拖拽 `WM_DROPFILES`、窗口标题/状态、托盘 RAII 清理），补齐 `D2dUiRenderer: Debug`；`Sico_Prism` `gallery-v2` 新增 2 帧双进程确定性 PNG（`desktop-controls-cobalt-mica.png`、`overlay-modal-menu-cobalt-prism.png`）并目视审核，6/6 验收脚本全绿。
- **#5 WSL2 `Ubuntu-24.04` Linux 验证**：`./tools/verify-linux-build.sh` exit 0；`runner` `--lib` 61/7（原子 `sico.fs.write` 2/2 PASS）+ 6 个集成测试目标 **17/17 PASS**；根 workspace `--lib --tests --no-fail-fast` **108 二进制，611 passed / 24 failed / 8 ignored**（零回归，均为既有 Windows/interop 差异，详见 [`2026-12-23-wsl-ubuntu2404-linux-verification.md`](./evidence/m25/2026-12-23-wsl-ubuntu2404-linux-verification.md)）。
- **Windows GNU 最终验证（`1.100.0-x86_64-pc-windows-gnu`）**：`-Scope docs` PASS（`STATUS_TRUTH_OK`）、`-Scope match` PASS（`sites=549 groups=136`）、`test-release-manifest.ps1` PASS、`-Scope ui` **12/12**、`-Scope core` **121/121**（`fmt` / `clippy` / 边界 31 包 4 例外）、`-Scope runner -RunnerPartition fast` timing **1/1** + fast **75/76**（唯一失败 `runner_cli_observes_real_windows_console_control` 单跑复测 **1/1 PASS**，0.52s）、`sico-ui-renderer-d2d` 全绿（`58+5+10+7+4+5`）。

## 常用入口

```powershell
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope ui
powershell -File ../Sico_Prism/tools/verify-converter.ps1
```
