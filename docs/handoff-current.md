# 当前交接

> 状态真源：`docs/STATUS.md` 与实际测试。规范细节看 accepted RFC/ADR，本单只列接手所需信息。

## WP1：M25 RC

**已实现**：发布脚本执行 `core/runner/ui/docs/match`；门解析唯一 GNU 工具链并逐 scope 显式透传 `-Toolchain`（不再依赖 verify.ps1 的删除分支），逐 scope 记录实际 rustc host 并断言为 GNU；GNU C 前置检查（`gcc` 能编译 C + `dlltool` 能生成导入库）在首个长构建前类型化拒绝；冷启动先构建 `sico-runner` debug 二进制并导出 `SICO_RUNNER`；manifest 记录 `toolchain.name` 与逐 scope `toolchainHost`，校验拒绝非 GNU host（含 MSVC-mismatch 反向测试）。

**实测**：干净 SHA `42c5288` 无跳过运行在约 4.4s 内以类型化 `PREFLIGHT_GNU_C_MISSING tool=gcc.exe` 拒绝——本机缺 MinGW-w64 `gcc.exe` 与可用 `dlltool.exe`（具名阻塞，见 `docs/evidence/m25/2026-12-21-clean-sha-release-candidate.md` §10）；GNU 目标契约未放宽。dirty/skip-gates 调试候选此前已完成 scalar/script smoke、payload 链接、SDK smoke、install/upgrade/uninstall，且 `publishable=false`。**2026-12-21 owner 委托 tower 裁决：v1.0 保持 NO-GO**——三项外部前置未闭合：(a) MinGW-w64 真 `gcc.exe` + 可用 `dlltool.exe`（rustup 自带 gcc 仅链接器、dlltool CreateProcess 失败），(b) Windows Sandbox D1–D3，(c) Authenticode 签名；本 mission 未安装系统工具链、未产出发布资产。**待完成**：主机 MinGW-w64 前置（`SICO_MINGW_BIN` 或 PATH）→ 干净已提交 SHA 的完整候选、双次 clean build、Sandbox D1–D3（本机 `WindowsSandbox.exe Exists=false`）、签名和双裁决。调试产物不是正式发布 GO。

## WP2：ui@1.1 + Prism

**已实现**：`button_role`、`set_enabled`、`set_focus`、`wait-event`；popup select、Tab/Enter/Escape、显式 show-window；v1 ABI 兼容。Prism 转换器完成 PNG→PNG、ui@1.1 迁移和九用例验收。

**视觉进展**：八张 PNG 全部完成并目视审核——六张纯离线帧（`empty`/`ready`/`progress`/`success`/`error`/`narrow-long-path`）经 `sico-runner --dump-frame` 双独立无头进程验证字节一致且与真实窗口抓帧 SHA-256 完全一致；`focus`/`dropdown` 为固定 DPI 真实窗口交互抓帧。审查 I1–I3、M1、M7 已闭合。基准提交已推送（`sico` `edf1e56`、`Sico_Prism` `a57119f`）；随后新增的 M28 U3a–U3c 渲染底座（`56/56` 单测通过）与 `dropdown` popup 左内边距打磨当前在 `sico` 工作区未提交。

## M27 Harness

**H3 profile harness 已落地**：`sico run --profile harness`（冻结预设、共享 RFC-0029 内容寻址缓存、`--json` 摘要 `sico.run.summary.v0`，STEP-0747 / M84）已合并；授权仍显式且默认拒绝。

**exit gate 4 为 PARTIAL（2026-12-21 纠正；原「已闭合」为过度声明——gate 4 是三子句门，原裁决仅凭 (b) warm-cache 预算关闭了整门）**：4b（warm-cache 预算）**CLOSED**——`<= 50 ms` warm rerun 目标重谈为可测双口径——in-CLI `wall_ms` 中位 **≤ 150 ms** 且进程墙钟中位 **≤ 400 ms**，均 cache hit。原 `<= 50 ms` 文本保留为已取代目标（M27 计划 §6 注记 + 2026-12-21 amendment）。实测 in-CLI `wall_ms` 中位 **119 ms**（n=7，118–123，`cache:hit`）、进程级 **~200–300 ms**（M85 §4 口径；分量下界 ≈224 ms、STEP-0747 已提交 289–319 ms / 中位 ≈303），双读数均在预算内；主导成本为进程创建 / runner spawn 地板（`cmd /c exit 0` 中位 124 ms、`sico --version` 中位 105 ms、runner spawn+init 中位 95 ms），非 Wasmtime 块（中位 **16 ms**）。测量定义歧义（in-CLI `wall_ms` vs 进程墙钟）与实测地板已钉入计划 gate 4 注记与 `docs/evidence/m27/step-0747-warm-path-survey.md`。**4a（RFC-0063 四包）OPEN（blocked-external-evidence）**：四包源码与消费测试在提交 `443dd98`（11 文件 / 6275 行）但未接线——无 lockfile/manifest 引用、测试外无消费者、无 STEP 证据记录该提交、STATUS 仍列「待」；其唯一测试路径本机无 MinGW（`dlltool`/`gcc` 缺失）不可构建，故宿主级验证为 blocked-external-evidence 而非 passed。**4c（MCP 集成）OPEN**：`crates/sico-mcp-server/src/lib.rs` `TOOL_NAMES` 仍恰为 `inspect`/`validate_fix`/`plan_execution`/`summarize_execution`，无 harness 工具。本纠正不改其他门值、不改 M25 记录、不改审计 2026-12-19 快照日期；M27 整体保持**进行中**。

**owner 未决项已裁决（2026-12-21）**：(1) 测量定义——两读数均入重谈预算；(2) 目标主机——本机 ~90–190 ms 进程创建地板为宿主特性，本机读数不推广到其他主机/平台；(3) keep-alive runner（复用 `PreparedProgram`，新 IPC/daemon 面，需 RFC/威胁模型修订，**未落地**；现有 `sico watch` 每代重 prepare `runner/sico-runner/src/main.rs:640`，非就绪路径）记录为**非阻塞后续项（需 RFC）**，不阻塞 gate 4。gate 6 live-model 臂 `blocked-external-evidence`：不记录/不估算模型分数、不使用外部凭据，离线确定性套件为验收基准。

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

M27 H0–H2（`env@1.2.0` S2–S4、`fs-dir@1`、`process@1` + M10 脱敏事件）源级接线与 M28 动效（`ui_motion` 6/6，settled idle `0.000%` CPU）已在工作区未提交状态落地；H3 `sico run --profile harness` 已合并（见上方「M27 Harness」节：exit gate 4 PARTIAL（4b CLOSED / 4a、4c OPEN，2026-12-21 纠正）、gate 6 live-model 臂 `blocked-external-evidence`、keep-alive runner 为非阻塞后续项）；其余 H3 纯 Sico 包（RFC-0063）、harness CLI/MCP、H4/H5 与 M25 外部阻塞详单见 `docs/reports/m27-m25-closure-audit-v1.md`。

验证现状（2026-12-20，双仓库未提交）：已按 owner 确认路线 `P0 → P1 本机部分 → P2` 对齐文档并完成 P0 非提交验证。`sico`：`-Scope match`（549 站 / 136 组）、`-Scope ui`（5/5 二进制，28/28）、`-Scope runner -RunnerPartition fast`（timing-sensitive 1/1 + fast 67/67）、`-Scope core`（fmt/clippy/test 112/112/module boundaries；既有 `sico-process-provider` 并发抖动本次未复现）、`test-release-manifest.ps1` 与 `-Scope docs`（待本轮改后终跑）均通过；`-RunnerPartition selfhost` 全量（335 测试，~85 分钟）延期至 P1 干净 SHA `tools/release-windows.ps1`。`Sico_Prism`：6/6 脚本通过（`test-run-app`/`test-capture-tools`/`test-converter`/`check-token-parity` 16 色/`check-contrast` 16 组，及 `clean-room-consumer` 的 `verify-converter` 9/9）。双仓库工作区提交待 owner 明确批准后执行。
