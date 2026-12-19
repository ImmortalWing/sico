# 当前交接

> 状态真源：`docs/STATUS.md` 与实际测试。规范细节看 accepted RFC/ADR，本单只列接手所需信息。

## WP1：M25 RC

**已实现**：发布脚本执行 `core/runner/ui/docs/match`，manifest 记录工具链和日志摘要；安装器覆盖 install/upgrade/uninstall；manifest 校验含反向测试。

**实测**：dirty/skip-gates 调试候选已完成 scalar/script smoke、payload 链接、SDK smoke、install/upgrade/uninstall，且 `publishable=false`。**待完成**：干净已提交 SHA 的完整候选、双次 clean build、Sandbox D1–D3（本机 `WindowsSandbox.exe Exists=false`）、签名和双裁决。调试产物不是正式发布 GO。

## WP2：ui@1.1 + Prism

**已实现**：`button_role`、`set_enabled`、`set_focus`、`wait-event`；popup select、Tab/Enter/Escape、显式 show-window；v1 ABI 兼容。Prism 转换器完成 PNG→PNG、ui@1.1 迁移和九用例验收。

**视觉进展**：八张 PNG 全部完成并目视审核——六张纯离线帧（`empty`/`ready`/`progress`/`success`/`error`/`narrow-long-path`）经 `sico-runner --dump-frame` 双独立无头进程验证字节一致且与真实窗口抓帧 SHA-256 完全一致；`focus`/`dropdown` 为固定 DPI 真实窗口交互抓帧。审查 I1–I3、M1、M7 已闭合。基准提交已推送（`sico` `edf1e56`、`Sico_Prism` `a57119f`）；随后新增的 M28 U3a–U3c 渲染底座（`56/56` 单测通过）与 `dropdown` popup 左内边距打磨当前在 `sico` 工作区未提交。

## M22

NO-GO；549 站 / 136 组、0 pending / 0 陈旧。冻结新 SOA 扩张，v1.0 后 records 重基线。详见 `docs/handoff-m22.md`。

## 关键路径

- `runner/sico-runner/src/ui.rs`
- `crates/sico-ui-renderer-d2d/src/presentation.rs`
- `../Sico_Prism/apps/converter/converter.sico`
- `../Sico_Prism/tools/verify-converter.ps1`
- `tools/release-windows.ps1`
- `tools/validate-release-manifest.ps1`

## 验证

```powershell
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope ui
powershell -File ../Sico_Prism/tools/verify-converter.ps1
powershell -File tools/test-release-manifest.ps1
```

当前令牌为 `prism-v1.1`，强边界 `#858B91`；focus/dropdown 是交互证据，其余六帧仍需纯离线导出。

验证现状：docs/match/ui、renderer 全套、Prism 全套（含九用例）及 `runner -RunnerPartition fast`（1/1 + 64/64）通过。core 为 109/110 测试二进制通过，唯一失败是既有 `sico-process-provider assigned_process_count_tracks_live_processes_not_a_constant`。`runner -RunnerPartition selfhost` 已重跑（5155.1s）：316 passed / 2 failed / 17 ignored，唯一两项失败仍为 `straight_environment_operand_pack` block `48` 的既有 range 差异。
