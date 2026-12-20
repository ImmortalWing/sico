# WP3–WP4 后续执行规划

> 状态：`planned`（不预留 STEP 号；待对应入口门与合同满足后取号）。
> 上游真源：[M28](./M28-native-ui-interaction-motion-controls.md)、[M27](./M27-harness-ai-script-orchestration.md)、[M25](./M25-release-v1-completion.md)、[M22](../handoff-m22.md)。

## 当前已完成基线（2026-12-19）

- **WP2 `ui@1.1` + `Sico Prism`**：核心实现、I1–I3/M1/M7 审查修复、`sico-runner --dump-frame` 无头导出已落地；`reference/converter/` 六张纯离线双进程一致帧 + 两张交互真实窗口帧全部完成目视审核。
- **验证入口分段**：`tools/verify.ps1 -Scope runner -RunnerPartition fast`（`1/1 + 64/64` 通过）与 `-RunnerPartition selfhost`（独立跑约 86 分钟的 M22 差分语料）已分离，保留五 scope 发布合同不变。

## 已确认执行路线（2026-12-20）

按 owner 确认顺序推进（不预留未来 STEP 号）：

1. **P0（文档对齐、全量验证与分批提交提案）**：对齐审计/计划/状态文档矛盾，在 `sico` 与 `Sico_Prism` 双仓库完成验证矩阵，并在获得明确提交授权后按子系统分批提交工作区改动。
2. **P1（M25 发布候选 — 仅本机可执行部分）**：在干净已提交 SHA 上无跳过执行 `tools/release-windows.ps1`（不传 `-AllowDirty`/`-SkipQualityGates`），并做两次独立 clean build 比对全部发布资产 SHA-256；Windows Sandbox D1–D3 与代码签名继续显式登记为外部/owner 门控阻塞。
3. **P2（M27 H3–H4 与 H5 离线）**：依次交付纯 Sico 包（`sico:user/json@1.0.0` → `path-glob@1.0.0` → `regex-lite@1.0.0` 线性 NFA → `digest-diff@1.0.0`）、`sico run --profile harness` 与内容寻址编译缓存 / MCP harness 工具、H4 三类仓内脚本双跑对等替换（自 `validate-step-0124.ps1` 起步），以及 H5 离线 12–20 题评测套件与确定性评分器（实模评测保持 owner 凭据门控）。

## 阶段一：M28 Phase U3 — 基础桌面控件（`ui@2`）

**渲染底座已完成（2026-12-19，`sico-ui-renderer-d2d` 56/56 通过，未提交）**：
- `U3a`：`NodeKind::Card`（`SPACE_4` 内边距、`PANEL_RADIUS`、`control_border`）、`NodeKind::Divider`（1px 横向拉伸）。
- `U3b`：`NodeKind::Checkbox`、`NodeKind::Toggle`（`set_checked` 类型校验）、`NodeKind::Slider`（`set_slider_range`/`set_value` 越界拒绝不钳位）。
- `U3c`：`NodeKind::TextInput`（`placeholder` 与 `MAX_TEXT_BYTES` 拒绝不截断）、`NodeKind::Scroll`（声明视口 + 偏移）、`NodeKind::Tabs`（`set_active_tab` 越界拒绝 + 仅布局激活页）。
- **视觉打磨已完成**：`dropdown` popup 选项行已补左右 `CONTROL_PADDING_H` 内边距。

**U3 剩余工作**：
1. [已完成] 离线帧语料覆盖全部 8 个新控件（`frame_corpus` 9/9）、`Scroll` 偏移平移与 `Tabs` 仅布局激活页测试（`layout_corpus` 7/7）、`focus_order` 测试。
2. [已完成] `sico-runner` `sico:script/ui@2.0.0` host linker（`UiErrorV2` 11 项/`UiEventV2` 9 项/`D2dUiRenderer` 12 方法/`WindowedUiBackend` 转发/`out-of-range` & `text-too-long` 负例）。
3. [已完成] 编译器 `ui@2.0.0` 源级接线（`sico-semantics`/`sico-ir`/`sico-codegen-wasm`）与 `tests/end-to-end/script-ui-2-0.sico` 真实端到端运行（未授权 `exit=121`，授权 `ui2-ok` `exit=0` + `--dump-frame`）。
4. [已完成] `Scroll` D2D `PushAxisAlignedClip` 裁剪、`Tabs` 仅绘制激活页、U3 交互事件路由（`Toggle`/`SliderChange`/`TextSubmit`/`TabChange`）及 `ui_v2_interactive_event_routing_emits_typed_events` 单测。

## 阶段二：M28 Phase U4 — 预算、回归与 Prism Gallery 迁移

1. [已完成] 1,000 帧连续渲染确定性与耗时实测（`u4_thousand_frames_remain_byte_identical_and_bounded`：`frames=1000 elapsed_ms=1484`，约 1.48ms/帧，逐字节一致）。
2. [已完成] `Sico_Prism` `gallery.sico` 迁移至 `ui@1.1`（4 变体 `ui_event` + `wait_event(1000)` 消除忙等），编译与 default-deny（`exit=121`）通过。
3. [已完成] 空闲 `wait_event` CPU 实测（`gallery.sico` `wait_event(1000)`：`cpu_ms=0 wall_ms=3264.9 cpu_pct=0% rss_mb=60.3 handles=370`）与 M28 U4 出口审计报告（[m28-u4-exit-audit-v1.md](../reports/m28-u4-exit-audit-v1.md)）。
4. [已完成（工作区未提交）] 动效引擎与 `gallery` 四视图重冻结：`sico-ui-renderer-d2d` `motion_and_pointer` 与 `ui_motion`（6/6 通过，settled interactive idle `cpu_percent=0.000%`）；`Sico_Prism` `apps/gallery/gallery.sico` 迁移至 `prism-v1.1` / `button_role`，`tools/export-gallery.ps1` 完成四视图参考帧重冻结与 DPI 96 目视审核。

## 阶段三：WP3 / M27 — Harness-AI 能力与狗粮替换

1. [已完成（工作区未提交）] **H1–H2 收口**：`env@1.2.0`（S2 `list_keys`、S3 `get`、S4 `platform`）、`fs-dir@1`（basic/stream）与 `process@1`（basic/stream + M10 `process-*` 脱敏事件）源级接线、e2e 语料与负例测试已在工作区落地并通过 `bootstrap_bundle`（4/4）与 `process_source`（4/4）；详见 [m27-m25-closure-audit-v1.md](../reports/m27-m25-closure-audit-v1.md)。
2. **H3 标准库包**：`sico/json`、`sico/path-glob`、`sico/regex-lite`（线性 NFA）、`sico/digest-diff`，以及 `sico run --profile harness` 单命令体验。
3. **H4 仓内狗粮**：`m27-harness-clock-fs-smoke.sico` 与 `m27-dogfood-contract-check.sico`（真实读取并校验 `release-gate-contract-v1.json` 的 UTF-8/JSON/`schema`/`gates`，未授权 `exit=122`、缺字段 `exit=1`、通过 `exit=0`）已实跑通过；待双跑对标替换完整 `.py`（静态扫描）与 `.ps1`（`verify.ps1 -Scope docs`）。

## 阶段四：M22 既有差异与 WP4 维护

- **独立小单定位（已完成只读根因诊断）**：`straight_environment_operand_pack`（`selfhost/parser.sico:25996-26001`）在 block `48` 的 `range` 差异（`actual: {1219697,1219753}` 指向紧邻上方的 `//` 注释行，而 `expected: {1219977,1220014}` 指向 `if is_canonical_magnitude(seop_atom):` 语句行），导致两个 byte-exact 测试在未修改 HEAD `a419872` 上同步失败；修复前遵循 `sico-m22-selfhost` 双文件单写纪律与不降基准原则。
- **v1.0 后**：执行 records 重基线；在完整出口电池与独立 CI 绿灯前，M22 保持 NO-GO。

## 阶段五：WP1 / M25 正式候选外部收尾（owner 门控）

1. 在用户授权提交的干净 SHA 上无跳过执行 `tools/release-windows.ps1`。
2. 两次独立 clean build 对比全部发布资产 SHA-256。
3. 在具备 `WindowsSandbox.exe` 的主机完成只读输入 install/run/upgrade/uninstall，证据落独立目录。
4. 独立裁决代码签名，并**分别**发布 `v1.0 release` 与 `project §13 completion` 结论。

## 独立既有失败登记（不并入 WP2 回归）

- `crates/sico-process-provider/tests/provider_corpus.rs:141` `assigned_process_count_tracks_live_processes_not_a_constant`：单独运行 **PASS**（`one=1 -> 0`、`two=2 -> 0`）；默认 6 线程并行跑 `provider_corpus` 时稳定失败（`scope never reported 2 processes; last observed 3`），属 Windows Job Object 并发子进程/测试隔离问题，待单独排查（未改动该子系统）。
