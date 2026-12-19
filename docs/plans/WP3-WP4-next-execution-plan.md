# WP3–WP4 后续执行规划

> 状态：`planned`（不预留 STEP 号；待对应入口门与合同满足后取号）。
> 上游真源：[M28](./M28-native-ui-interaction-motion-controls.md)、[M27](./M27-harness-ai-script-orchestration.md)、[M25](./M25-release-v1-completion.md)、[M22](../handoff-m22.md)。

## 当前已完成基线（2026-12-19）

- **WP2 `ui@1.1` + `Sico Prism`**：核心实现、I1–I3/M1/M7 审查修复、`sico-runner --dump-frame` 无头导出已落地；`reference/converter/` 六张纯离线双进程一致帧 + 两张交互真实窗口帧全部完成目视审核。
- **验证入口分段**：`tools/verify.ps1 -Scope runner -RunnerPartition fast`（`1/1 + 64/64` 通过）与 `-RunnerPartition selfhost`（独立跑约 86 分钟的 M22 差分语料）已分离，保留五 scope 发布合同不变。

## 阶段一：M28 Phase U3 — 基础桌面控件（`ui@2`）

按最小可验证切片推进，每个控件必须同步交付 `layout/hit` 语料、确定性离线帧、`limit+1` 负例与 `ScriptedUi` 一致性测试：

1. **U3a 结构容器**：`card`、`divider`（纯布局/边框，无新事件）。
2. **U3b 布尔与数值控件**：`checkbox`、`toggle`（`toggle` 事件）、`slider`（`out-of-range` 拒绝、方向键步进）。
3. **U3c 文本与多视图**：`text_input`（UTF-8/CJK、`MAX_TEXT_BYTES=64*1024` 返回 `text-too-long`、v1 `text` 保持 `limit`）、`scroll`（裁剪 + 命中坐标平移）、`tabs`（`set-active-tab` + `tab-change`）。
4. **视觉打磨（顺带项）**：为 `dropdown` popup 选项行补左侧内边距（目视审核发现 `PNG` 文本紧贴左边框）。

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
