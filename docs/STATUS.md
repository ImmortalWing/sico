# Sico 当前状态

> 只保留当前裁决与残余。历史 STEP、完整审计和归档分支不在这里复述；接手见 `docs/handoff-current.md`。

| 轨道 | 状态 | 当前事实与下一残余 |
|---|---|---|
| M0–M16、M21、M23 | GO | 已登记的语言/Runtime/Host 基线保持；回归以实际验证为准。 |
| M17–M20 | 外部化 / NO-GO | 应用、移动平台和外部证据按各自门处理，不并入当前发布完成 claim。 |
| M22 自举 | NO-GO；WP4 维护态 | 549 站 / 136 组、0 pending / 0 陈旧；3/9 整文件 byte-exact。冻结新 SOA 扩张，v1.0 后 records 重基线；不阻塞发布。 |
| M24 原生 UI 机制 | NO-GO overall（Gate 2/3/4/5/6 = **GO**，Gate 1 `scope-out`，**仅缺 Gate 7 E4 独立 CI dispatch**） | 2026-12-22 全量新鲜 GNU（`1.100.0-x86_64-pc-windows-gnu`）刷新：`verify.ps1 -Scope ui` **28/28**、`ui::tests` **11/11**（已闭合 `RFC-0065 §S5` `not-enabled` producer：`set-focus` 禁用控件返回 `UiErrorV11/V2::NotEnabled`）、`ui_idle_wait` **7/7**、`ui_motion` **6/6**、`sico-ui-renderer-d2d` **79/79**（`frame_corpus` 10/10，目视审核并重冻结 `controls`/`row`）、`sico-package` **63/63**、`provenance_runtime` **6/6**、`provider_crash_isolation` **4/4**、roster **28/28**、`sico-desktop-host` **11/11**；详见 `docs/reports/m24-exit-audit-2026-12-22-v5-gnu-refresh.md`。 |
| M25 v1.0 发布 | NO-GO | 门已改为单工具链显式透传 + 逐 scope 主机断言 + GNU C 类型化前置 + 冷启动 runner 构建；manifest 校验拒绝非 GNU host（含 MSVC-mismatch 反向测试）。本机缺 MinGW-w64 gcc/dlltool，门在长构建前以 `PREFLIGHT_GNU_C_MISSING` 拒绝（具名阻塞）。**2026-12-21 owner 委托 tower 裁决：v1.0 保持 NO-GO**——三项外部前置未闭合：(a) MinGW-w64 真 `gcc.exe` + 可用 `dlltool.exe`（rustup 自带 gcc 仅链接器、dlltool CreateProcess 失败），(b) Windows Sandbox D1–D3，(c) Authenticode 签名；本 mission 未安装系统工具链、未产出发布资产，owner 运行路径为 `SICO_MINGW_BIN` 或 PATH + 无跳过重跑 `tools/release-windows.ps1`。待 GNU C 前置、干净 SHA 完整候选、双次 clean build、Sandbox D1–D3 与签名裁决。 |
| M27 Harness | 进行中（H0–H2、H3 profile/四包/MCP、H4 三端口、H5 离线套件均已合并；**exit gate 4 CLOSED、gate 6 OFFLINE ARM CLOSED、gate 5 PARTIAL（`docs`+`core` 绿，待门复审）**、gate 7 OPEN；**M27 overall 保持 NO-GO**） | `env@1.2.0`、`fs-dir@1`、`process@1`、H3 `sico run --profile harness`（STEP-0747）、RFC-0063 四包消费（STEP-0753）、MCP `harness_check`/`harness_run`（STEP-0754）已落地并闭合 **gate 4（STEP-0761）**。**gate 5 PARTIAL（STEP-0763 / M106 已合并）**：三端口全部合入（STEP-0746 注释扫描器、STEP-0748 文档契约守卫、STEP-0763 `m27-verify-orchestrator.sico` + `--timeout-ms`），`docs` 与 `core` 臂对拍均为 GREEN，待里程碑门复审收口。**gate 6 离线臂 CLOSED（STEP-0762 / M105 已合并）**：`ai-eval/harness-v1/`（16 题 + 56/56 评分器自测）；live-model 臂保持 `blocked-external-evidence`。**gate 7 OPEN**：干净 Windows GNU 宿主义务未满足（本机缺 MinGW-w64 `gcc.exe`/`dlltool.exe`）。**M27 overall 保持 NO-GO**。详见 `docs/plans/M27-harness-ai-script-orchestration.md`、`docs/evidence/m27/step-0761-gate4-closure-record.md`、`step-0762-h5-offline-harness-benchmark.md` 与 `step-0763-h4-verify-orchestrator-parity.md`。 |
| M28 UI 扩展 | 本地 GNU 全绿（待 E4 独立 CI） | WP2、U3（`ui@2.0.0` 全链路 8 控件 + `Scroll` 裁剪 + 交互事件路由）、U4 预算、`ui_motion`（6/6）、`not-enabled` producer（`set-focus`）、`frame_corpus`（10/10）及 `Sico_Prism`（`gallery` 4 帧 / `gallery-v2` 6 帧 / `data-viewer` 3 帧）已全部落地并验证；详见 `docs/reports/m28-u4-exit-audit-v1.md` 与 `docs/reports/m24-exit-audit-2026-12-22-v5-gnu-refresh.md`。 |
| Sico Prism | 外部应用，转换器 v1 与 Gallery 重冻结完成 | 转换器重编码、`ui@1.1` 迁移、九用例通过；converter 8 张 PNG 与 gallery 4 张 PNG 完成导出与目视审核；JPEG 包重钉与原子写为具名外部/后续残余。目录为 `../Sico_Prism`。 |

## 验证入口

```powershell
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope ui
.\tools\verify.ps1 -Scope core
.\tools\verify.ps1 -Scope runner
```

发布候选还必须运行 `tools/release-windows.ps1`；根 workspace 绿灯不能替代 runner/UI/match 或干净主机证据。
