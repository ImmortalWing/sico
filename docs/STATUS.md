# Sico 当前状态

> 只保留当前裁决与残余。历史 STEP、完整审计和归档分支不在这里复述；接手见 `docs/handoff-current.md`。

| 轨道 | 状态 | 当前事实与下一残余 |
|---|---|---|
| M0–M16、M21、M23 | GO | 已登记的语言/Runtime/Host 基线保持；回归以实际验证为准。 |
| M17–M20 | 外部化 / NO-GO | 应用、移动平台和外部证据按各自门处理，不并入当前发布完成 claim。 |
| M22 自举 | NO-GO；WP4 维护态 | 549 站 / 136 组、0 pending / 0 陈旧；3/9 整文件 byte-exact。冻结新 SOA 扩张，v1.0 后 records 重基线；不阻塞发布。 |
| M24 原生 UI 机制 | NO-GO overall | `ui@1.0` 兼容，`ui@1.1` 已交付角色、禁用、焦点、popup select、wait、显式可见窗口与 `--dump-frame` 无头导出；禁用激活无事件，`not-enabled` 暂无 producer（RFC-0065 S5）；整体出口证据待 U3/U4 收口。 |
| M25 v1.0 发布 | NO-GO | 门已改为单工具链显式透传 + 逐 scope 主机断言 + GNU C 类型化前置 + 冷启动 runner 构建；manifest 校验拒绝非 GNU host（含 MSVC-mismatch 反向测试）。本机缺 MinGW-w64 gcc/dlltool，门在长构建前以 `PREFLIGHT_GNU_C_MISSING` 拒绝（具名阻塞）。**2026-12-21 owner 委托 tower 裁决：v1.0 保持 NO-GO**——三项外部前置未闭合：(a) MinGW-w64 真 `gcc.exe` + 可用 `dlltool.exe`（rustup 自带 gcc 仅链接器、dlltool CreateProcess 失败），(b) Windows Sandbox D1–D3，(c) Authenticode 签名；本 mission 未安装系统工具链、未产出发布资产，owner 运行路径为 `SICO_MINGW_BIN` 或 PATH + 无跳过重跑 `tools/release-windows.ps1`。待 GNU C 前置、干净 SHA 完整候选、双次 clean build、Sandbox D1–D3 与签名裁决。 |
| M27 Harness | 进行中（H0–H2 源级接线已落地；H3 profile harness 已落地，**exit gate 4 CLOSED（2026-12-22，STEP-0761）**，gate 5 OPEN、gate 6 离线套件待 M105 合入、gate 7 OPEN；**M27 overall 保持 NO-GO**） | `env@1.2.0`（S2 `list_keys`、S3 `get`、S4 `platform`）、`fs-dir@1`（basic/stream）与 `process@1`（basic/stream + M10 `process-*` 脱敏事件）源级接线与语料已在工作区落地并通过 `bootstrap_bundle` (4/4) 与 `process_source` (4/4)；仓内狗粮已实跑通过。H3 `sico run --profile harness`（冻结预设 + 共享 RFC-0029 内容寻址缓存 + `--json` 摘要，STEP-0747）已合并。**exit gate 4 为 CLOSED（2026-12-22，STEP-0761 / M103）**——三子句全部闭合且有可执行证据：4a（RFC-0063 四包）**CLOSED**——STEP-0753 / M96 把四包接线为可消费（提交锁文件 + `.sapp` 工件带 SHA-256 钉 + 包测试之外的端到端消费方 + runner 消费方测试），本机 MSVC runner 消费方测试通过（STEP-0761 §3 表 A），MSVC 证据满足 4a（4a 措辞无工具链要求、被测为确定性 Wasm 组件、Windows GNU 干净宿主义务属门 7）；4b（warm-cache 预算）**CLOSED**——2026-12-21 owner 委托 tower 裁决把 `<= 50 ms` 预算重谈为可测双口径（in-CLI `wall_ms` 中位 ≤ 150 ms 且进程墙钟中位 ≤ 400 ms，均 cache hit），实测 in-CLI 中位 **119 ms**（n=7，118–123）、进程级 **~200–300 ms**，双读数均在预算内，主导成本为本机进程创建 / runner spawn 地板（`cmd /c exit 0` 中位 124 ms、`sico --version` 中位 105 ms、runner spawn+init 中位 95 ms）非 Wasmtime 块（中位 16 ms），keep-alive runner（需 RFC，**未落地**）为非阻塞后续项；4c（MCP 集成）**CLOSED**——STEP-0754 / M97 让 `sico-mcp-server` 暴露 `harness_check`/`harness_run`（显式授权默认拒绝、空授权类型化拒绝、`dry_run` 编译不执行、Windows 保留设备名拒绝），`TOOL_NAMES` 现为 6（`inspect`/`validate_fix`/`plan_execution`/`summarize_execution`/`harness_check`/`harness_run`，`crates/sico-mcp-server/src/lib.rs:34-41`），`harness_mcp` 测试本机通过（STEP-0761 §3 表 B）。门 4 历史保留：2026-12-21 仅凭 (b) 闭整门的过度声明、2026-12-21 纠正为 PARTIAL，均由 2026-12-22 闭门注记取代（三子句全部有执行证据）。**gate 5 OPEN**——三端口之二已合并（STEP-0746 注释纪律扫描器、STEP-0748 两 PowerShell 文档契约守卫），第三端口（经 `process@1` 覆盖 `verify.ps1 -Scope docs|core` 的 PowerShell 多工具编排器）未建。**gate 6**：离线确定性套件（STEP-0762 / M105）在返工中，其行由 M105 持有（本行不编辑）；live-model 臂 `blocked-external-evidence`（不记录/不估算模型分数、不使用外部凭据，离线确定性套件为验收基准）。**gate 7 OPEN**——干净 Windows GNU 宿主义务未满足（本机缺 MinGW-w64 `gcc.exe`/`dlltool.exe`）；已在测量 tip `55b0e8b`（撰写时合并后 `dev` 头）运行：`-Scope docs` VERIFY_OK、MSVC 包消费方（`1 passed / 0 failed / 1 ignored`）与 MCP（`9 passed / 0 failed`）测试、`-Scope runner -RunnerPartition fast` 的 `timing-sensitive` 分区 **1/1 通过**；**`-Scope core` 未在本步窗口内完成**（两次尝试均因并发 cargo 锁争用中断，无 `VERIFY_OK scope=core`，如实记录）；`fast` 分区全量未取得（无 `VERIFY_OK scope=runner`）；未运行 `-Scope runner` 全量（selfhost ~75 分钟差分）与 GNU 宿主 core/runner。**M27 overall 保持 NO-GO**，开放门具名：gate 5 第三端口、gate 6 离线套件（待 M105 合入）、gate 7 干净 GNU 宿主。详见 `docs/reports/m27-m25-closure-audit-v1.md` 与 `docs/evidence/m27/step-0761-gate4-closure-record.md`。 |
| M28 UI 扩展 | 进行中（U0–U4 预算与动效已通过） | WP2、U3（`ui@2.0.0` 全链路 8 控件 + `Scroll` 裁剪 + 交互事件路由）、U4 预算、`ui_motion`（6/6，settled idle `0.000%` CPU）及 `gallery` 迁移 `ui@1.1` 重冻结已落地；详见 `docs/reports/m28-u4-exit-audit-v1.md` 与 `docs/reports/m27-m25-closure-audit-v1.md`。 |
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
