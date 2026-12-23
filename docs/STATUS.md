# Sico 当前状态

> 只保留当前裁决与残余。历史 STEP、完整审计和归档分支不在这里复述；接手见 `docs/handoff-current.md`。

| 轨道 | 状态 | 当前事实与下一残余 |
|---|---|---|
| M0–M16、M21、M23 | GO | 已登记的语言/Runtime/Host 基线保持；回归以实际验证为准。 |
| M17–M20 | 外部化 / NO-GO | 应用、移动平台和外部证据按各自门处理，不并入当前发布完成 claim。 |
| M22 自举 | NO-GO；WP4 维护态 | 549 站 / 136 组、0 pending / 0 陈旧；3/9 整文件 byte-exact。冻结新 SOA 扩张，v1.0 后 records 重基线；不阻塞发布。 |
| M24 原生 UI 机制 | NO-GO overall（Gate 2/3/4/5/6 = **GO**，Gate 1 `scope-out`，**仅缺 Gate 7 E4 独立 CI dispatch**） | 2026-12-22 全量新鲜 GNU（`1.100.0-x86_64-pc-windows-gnu`）刷新：`verify.ps1 -Scope ui` **28/28**、`ui::tests` **11/11**（已闭合 `RFC-0065 §S5` `not-enabled` producer：`set-focus` 禁用控件返回 `UiErrorV11/V2::NotEnabled`）、`ui_idle_wait` **7/7**、`ui_motion` **6/6**、`sico-ui-renderer-d2d` **79/79**（`frame_corpus` 10/10，目视审核并重冻结 `controls`/`row`）、`sico-package` **63/63**、`provenance_runtime` **6/6**、`provider_crash_isolation` **4/4**、roster **28/28**、`sico-desktop-host` **11/11**；详见 `docs/reports/m24-exit-audit-2026-12-22-v5-gnu-refresh.md`。 |
| M25 v1.0 发布 | NO-GO | 2026-12-23 本机 GNU C 前置（MinGW-w64 `gcc.exe` 16.1.0 + `dlltool.exe` 2.46.0）已解除，双次独立 clean GNU build **10/10 全资产逐字节一致**（`MISMATCHES=0`，含 `sico-init*.exe`、`release-manifest.json`、`SHA256SUMS` 与 3 个发行 ZIP，见 [`2026-12-23-gnu-two-clean-builds-reproducibility.md`](./evidence/m25/2026-12-23-gnu-two-clean-builds-reproducibility.md)）。`tools/release-windows.ps1` SDK ZIP 已与 Inno Setup 7 安装器对齐（含 9 工具 + `sico-runner.exe` + `ai-kit/`，`8da52c5`）；`sico.fs.write` 已升级为原子临时文件替换写；WSL2 `Ubuntu-24.04` Linux 编译通过（`verify-linux-build.sh` exit 0，见 [`2026-12-23-wsl-ubuntu2404-linux-verification.md`](./evidence/m25/2026-12-23-wsl-ubuntu2404-linux-verification.md)）。下一阶段语言/标准库演进见 [`language-stdlib-next-evolution.md`](./plans/language-stdlib-next-evolution.md)（AI-first，不做 IDE 插件或 `sico new` 脚手架）；已清理 20 份完成/过时旧 plan。剩余：**2 项外部前置**（Windows Sandbox D1–D3 与 Authenticode 签名）及提交后干净 SHA 正式候选。v1.0 保持 NO-GO。 |
| M27 Harness | **非 M22 全绿**（Gate 1–5 **CLOSED**、Gate 6 离线臂 **CLOSED**、Gate 7 GNU `core`+`runner (fast)`+`ui`+`docs`+`match` 全绿；整体仍受 live-model 外部凭据与 M22 `selfhost_compiler` 暂缓项约束） | 2026-12-23 已发布出口审计 [`docs/reports/m27-exit-audit-v1.md`](./reports/m27-exit-audit-v1.md)：GNU 下实测 `verify.ps1 -Scope core` **121/121** + 边界校验（31 包/4 例外）、`-Scope runner -RunnerPartition fast`（**1/1 + 76/76**，含 `comment_discipline_parity` 3/3、`doc_contract_parity` 4/4、`verify_orchestrator_parity` 4/4、`fs_dir_source` 4/4、`process_source` 4/4、`env_source` 4/4、`harness_stdlib_packages_consumer` 1/1）、`-Scope ui` **29/29**、`test-harness-eval.ps1` **56/56**（`d0c98a02...`）。顺带修复 `bootstrap_bundle.rs`（补登 RFC-0066 两文件，4/4）与 `harness_profile.rs` stdin EOF（5/5）。live-model 臂保持 `blocked-external-evidence`；M22 `selfhost_compiler` 暂缓未跑。 |
| M28 UI 扩展 | 本地 GNU 全绿（待 E4 独立 CI） | `ui@2.0.0` 已在既有 37 原语与三材质独立几何/动效（`MicaCalm`/`PrismSnap`/`GlassSpring`）、`prism-v2` 字体（`Noto Sans SC` + `Cascadia Mono`）与方案 1 配色基础上，追加 6 项桌面控件（`Table`/`TreeView`/`TextArea`/`ContextMenu`/`Modal`/`Toast`，共 19 个 append-only 原语）及桌面集成（中文 IME、右键、默认拒绝剪贴板 `--grant-clipboard`、拖拽 `WM_DROPFILES`、窗口标题/状态、系统托盘 RAII 清理）。`LegacyTeal`（`prism-v1.1`）与冻结 `frame_corpus` **10/10**、`layout_corpus` **7/7** 逐字节不变。详见 [`m24-exit-audit-2026-12-22-v5-gnu-refresh.md`](./reports/m24-exit-audit-2026-12-22-v5-gnu-refresh.md)。 |
| Sico Prism | 外部应用，v1 冻结 + v2 桌面控件/浮层帧目视通过 | v1 转换器 8 帧与 `ui@1.1` 9 用例维持冻结通过，`Sico_Prism` 6/6 验收脚本全绿；`preview-v2.png`、`gallery-v2` 原 9 帧 + 新增 2 帧（`desktop-controls-cobalt-mica.png`、`overlay-modal-menu-cobalt-prism.png`）、`data-viewer` 3 帧全部双进程 BGRA8 一致并目视审核。原子写已闭环；`guests/image-codec` JPEG Rust 实现已存在，但重编 `.wasm` 需授权安装 `wasm32-unknown-unknown` 与拉取 crates。目录为 `../Sico_Prism`。 |

## 验证入口

```powershell
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope ui
.\tools\verify.ps1 -Scope core
.\tools\verify.ps1 -Scope runner
```

发布候选还必须运行 `tools/release-windows.ps1`；根 workspace 绿灯不能替代 runner/UI/match 或干净主机证据。
