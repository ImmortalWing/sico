# WP3–WP4 后续执行规划

> 状态：`planned`（不预留 STEP 号；待对应入口门与合同满足后取号）。
> 上游真源：[M28](./M28-native-ui-interaction-motion-controls.md)、[M27](./M27-harness-ai-script-orchestration.md)、[M25](./M25-release-v1-completion.md)、[M22](../handoff-m22.md)。

## 当前已完成基线（2026-12-19）

- **WP2 `ui@1.1` + `Sico Prism`**：核心实现、I1–I3/M1/M7 审查修复、`sico-runner --dump-frame` 无头导出已落地；`reference/converter/` 六张纯离线双进程一致帧 + 两张交互真实窗口帧全部完成目视审核。
- **验证入口分段**：`tools/verify.ps1 -Scope runner -RunnerPartition fast`（`1/1 + 64/64` 通过）与 `-RunnerPartition selfhost`（独立跑约 86 分钟的 M22 差分语料）已分离，保留五 scope 发布合同不变。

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

1. 空闲 `wait_event` CPU < 1%；1,000 帧与窗口反复开闭的 RSS/句柄有界性实测。
2. `Sico Prism` `gallery` 全量迁移至 `ui@1.1` 并重冻结受影响 baseline/gallery 帧。
3. 汇总 M28 出口审计报告。

## 阶段三：WP3 / M27 — Harness-AI 能力与狗粮替换

1. **H1–H2 收口**：补齐 `fs-dir@1`、`process@1`、`env@1` 源级可触达面与 hostile 语料（路径穿越、符号链接逃逸、参数字面量注入、超时/取消整树清理）。
2. **H3 标准库包**：`sico/json`、`sico/path-glob`、`sico/regex-lite`（线性 NFA）、`sico/digest-diff`，以及 `sico run --profile harness` 单命令体验。
3. **H4 仓内狗粮**：双跑对标替换至少一个 `.py`（静态扫描）与一个 `.ps1`（文档合同检查或 `verify.ps1 -Scope docs` 编排），记录一致性、耗时与峰值 RSS。

## 阶段四：M22 既有差异与 WP4 维护

- **独立小单定位**：`straight_environment_operand_pack`（`selfhost/parser.sico:25868`）在 block `48` 的 `range` 差异（`{1219697,1219753}` vs `{1219977,1220014}`），导致两个 byte-exact 测试在未修改 HEAD `a419872` 上同步失败；遵循 `sico-m22-selfhost` 双文件单写纪律与不降基准原则。
- **v1.0 后**：执行 records 重基线；在完整出口电池与独立 CI 绿灯前，M22 保持 NO-GO。

## 阶段五：WP1 / M25 正式候选外部收尾（owner 门控）

1. 在用户授权提交的干净 SHA 上无跳过执行 `tools/release-windows.ps1`。
2. 两次独立 clean build 对比全部发布资产 SHA-256。
3. 在具备 `WindowsSandbox.exe` 的主机完成只读输入 install/run/upgrade/uninstall，证据落独立目录。
4. 独立裁决代码签名，并**分别**发布 `v1.0 release` 与 `project §13 completion` 结论。

## 独立既有失败登记（不并入 WP2 回归）

- `crates/sico-process-provider/tests/provider_corpus.rs:141` `assigned_process_count_tracks_live_processes_not_a_constant`：期望 2、观测 3（Job Object 活进程计数环境/子系统行为），待单独排查。
