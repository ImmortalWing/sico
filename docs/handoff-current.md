# 当前交接

> 状态真源：`docs/STATUS.md` 与实际测试。规范细节看 accepted RFC/ADR，本单只列接手所需信息。

## WP1：M25 RC

**已实现**：发布脚本执行 `core/runner/ui/docs/match`；门解析唯一 GNU 工具链并逐 scope 显式透传 `-Toolchain`（不再依赖 verify.ps1 的删除分支），逐 scope 记录实际 rustc host 并断言为 GNU；GNU C 前置检查（`gcc` 能编译 C + `dlltool` 能生成导入库）在首个长构建前类型化拒绝；冷启动先构建 `sico-runner` debug 二进制并导出 `SICO_RUNNER`；manifest 记录 `toolchain.name` 与逐 scope `toolchainHost`，校验拒绝非 GNU host（含 MSVC-mismatch 反向测试）。

**实测**：干净 SHA `42c5288` 无跳过运行在约 4.4s 内以类型化 `PREFLIGHT_GNU_C_MISSING tool=gcc.exe` 拒绝——本机缺 MinGW-w64 `gcc.exe` 与可用 `dlltool.exe`（具名阻塞，见 `docs/evidence/m25/2026-12-21-clean-sha-release-candidate.md` §10）；GNU 目标契约未放宽。dirty/skip-gates 调试候选此前已完成 scalar/script smoke、payload 链接、SDK smoke、install/upgrade/uninstall，且 `publishable=false`。**待完成**：主机 MinGW-w64 前置 → 干净已提交 SHA 的完整候选、双次 clean build、Sandbox D1–D3（本机 `WindowsSandbox.exe Exists=false`）、签名和双裁决。调试产物不是正式发布 GO。

## WP2：ui@1.1 + Prism

**已实现**：`button_role`、`set_enabled`、`set_focus`、`wait-event`；popup select、Tab/Enter/Escape、显式 show-window；v1 ABI 兼容。Prism 转换器完成 PNG→PNG、ui@1.1 迁移和九用例验收。

**视觉进展**：八张 PNG 全部完成并目视审核——六张纯离线帧（`empty`/`ready`/`progress`/`success`/`error`/`narrow-long-path`）经 `sico-runner --dump-frame` 双独立无头进程验证字节一致且与真实窗口抓帧 SHA-256 完全一致；`focus`/`dropdown` 为固定 DPI 真实窗口交互抓帧。审查 I1–I3、M1、M7 已闭合。基准提交已推送（`sico` `edf1e56`、`Sico_Prism` `a57119f`）；随后新增的 M28 U3a–U3c 渲染底座（`56/56` 单测通过）与 `dropdown` popup 左内边距打磨当前在 `sico` 工作区未提交。

## M27 Harness

**H3 profile harness 已落地**：`sico run --profile harness`（冻结预设、共享 RFC-0029 内容寻址缓存、`--json` 摘要 `sico.run.summary.v0`，STEP-0747 / M84）已合并；授权仍显式且默认拒绝。

**exit gate 4 open（测量未达，阈值未改）**：warm rerun `<= 50 ms` 目标本机未达——in-CLI `wall_ms` 中位 **119 ms**（n=7，118–123，`cache:hit`）、进程级 **~200–300 ms**（M85 §4 口径；分量下界 ≈224 ms、STEP-0747 已提交 289–319 ms / 中位 ≈303）；主导成本为进程创建 / runner spawn 地板（`cmd /c exit 0` 中位 124 ms、`sico --version` 中位 105 ms、runner spawn+init 中位 95 ms），非 Wasmtime 块（中位 **16 ms**）。测量歧义（in-CLI `wall_ms` vs 进程墙钟）与实测地板已钉入计划 gate 4 注记与 `docs/evidence/m27/step-0747-warm-path-survey.md`。

**待 owner 裁决**：(1) 钉死 gate 测量定义（in-CLI `wall_ms` vs 进程墙钟）；(2) 确认目标主机（本机 ~90–190 ms 进程创建地板为宿主特性）；(3) 是否立项 keep-alive runner（复用 `PreparedProgram`，新 IPC/daemon 面，需 RFC/威胁模型修订，**未落地**；现有 `sico watch` 每代重 prepare `runner/sico-runner/src/main.rs:640`，非就绪路径），或重谈诚实预算（in-CLI ~120 ms）。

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

当前令牌为 `prism-v1.1`，强边界 `#858B91`；focus/dropdown 是交互证据，其余六帧为纯离线导出；gallery 四视图已重冻结。

M27 H0–H2（`env@1.2.0` S2–S4、`fs-dir@1`、`process@1` + M10 脱敏事件）源级接线与 M28 动效（`ui_motion` 6/6，settled idle `0.000%` CPU）已在工作区未提交状态落地；H3 `sico run --profile harness` 已合并（见上方「M27 Harness」节：exit gate 4 open、`<= 50 ms` 阈值未改、待 owner 裁决）；其余 H3 纯 Sico 包（RFC-0063）、harness CLI/MCP、H4/H5 与 M25 外部阻塞详单见 `docs/reports/m27-m25-closure-audit-v1.md`。

验证现状（2026-12-20，双仓库未提交）：已按 owner 确认路线 `P0 → P1 本机部分 → P2` 对齐文档并完成 P0 非提交验证。`sico`：`-Scope match`（549 站 / 136 组）、`-Scope ui`（5/5 二进制，28/28）、`-Scope runner -RunnerPartition fast`（timing-sensitive 1/1 + fast 67/67）、`-Scope core`（fmt/clippy/test 112/112/module boundaries；既有 `sico-process-provider` 并发抖动本次未复现）、`test-release-manifest.ps1` 与 `-Scope docs`（待本轮改后终跑）均通过；`-RunnerPartition selfhost` 全量（335 测试，~85 分钟）延期至 P1 干净 SHA `tools/release-windows.ps1`。`Sico_Prism`：6/6 脚本通过（`test-run-app`/`test-capture-tools`/`test-converter`/`check-token-parity` 16 色/`check-contrast` 16 组，及 `clean-room-consumer` 的 `verify-converter` 9/9）。双仓库工作区提交待 owner 明确批准后执行。
