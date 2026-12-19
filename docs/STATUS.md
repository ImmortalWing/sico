# Sico 当前状态

> 只保留当前裁决与残余。历史 STEP、完整审计和归档分支不在这里复述；接手见 `docs/handoff-current.md`。

| 轨道 | 状态 | 当前事实与下一残余 |
|---|---|---|
| M0–M16、M21、M23 | GO | 已登记的语言/Runtime/Host 基线保持；回归以实际验证为准。 |
| M17–M20 | 外部化 / NO-GO | 应用、移动平台和外部证据按各自门处理，不并入当前发布完成 claim。 |
| M22 自举 | NO-GO；WP4 维护态 | 549 站 / 136 组、0 pending / 0 陈旧；3/9 整文件 byte-exact。冻结新 SOA 扩张，v1.0 后 records 重基线；不阻塞发布。 |
| M24 原生 UI 机制 | NO-GO overall | `ui@1.0` 兼容，`ui@1.1` 已交付角色、禁用、焦点、popup select、wait、显式可见窗口与 `--dump-frame` 无头导出；禁用激活无事件，`not-enabled` 暂无 producer（RFC-0065 S5）；整体出口证据待 U3/U4 收口。 |
| M25 v1.0 发布 | NO-GO | 五 scope 发布编排、工具链/manifest 证据和 upgrade 演练已接线。待干净 SHA 完整候选、双次 clean build、Sandbox D1–D3 与签名裁决。 |
| M27 Harness | 进行中 | env/process/fs-dir 分阶段实现；STEP-0741 时钟对可从源触达，其余源级面与狗粮按 M27 计划验收。 |
| M28 UI 扩展 | 进行中 | WP2 与 U3（`ui@2.0.0` 全链路 8 控件、D2D `Scroll` 裁剪、`Tabs` 激活页绘制、交互事件路由 `toggle`/`slider-change`/`text-submit`/`tab-change` 及 e2e）已落地验证；待动效与 U4 预算/`gallery` 迁移收口。 |
| Sico Prism | 外部应用，转换器 v1 完成 | 转换器重编码、`ui@1.1` 迁移、九用例通过；6 张纯离线双进程一致 PNG + 2 张真实窗口交互 PNG 全部完成目视审核；gallery 迁移归后续 U4。目录为 `../Sico_Prism`。 |

## 验证入口

```powershell
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope ui
.\tools\verify.ps1 -Scope core
.\tools\verify.ps1 -Scope runner
```

发布候选还必须运行 `tools/release-windows.ps1`；根 workspace 绿灯不能替代 runner/UI/match 或干净主机证据。
