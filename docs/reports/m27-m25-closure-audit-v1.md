# M27 H3–H5 与 M25 发布阻塞收口审计（v1）

> 日期：2026-12-19
> 性质：本地工作区诚实状态与阻塞审计（不执行 commit/push/签名/外部发布）
> 状态真源：[`docs/STATUS.md`](../STATUS.md)、[`docs/handoff-current.md`](../handoff-current.md) 与实际测试输出

## 1. 已在本地工作区完成并实测验证的里程碑

### M28 UI 扩展与动效引擎收口
- `sico-ui-renderer-d2d` 与 `runner/sico-runner/tests/ui_motion.rs` 覆盖 hover/press/dropdown 过渡、`reduced_motion`/`--disable-motion` 即时吸附、无头模式静止与空闲 `wait_event` 低 CPU 占用。
- 实测：`ui_motion` 6/6 通过，settled interactive idle wait 实测 `cpu_percent=0.000`（`wall_seconds=10.093`）。

### `Sico_Prism` 外部应用收口
- `apps/gallery/gallery.sico` 已迁移至 `prism-v1.1` 与 `button_role`，并提供 `tools/export-gallery.ps1` 完成四视图参考帧导出与审核。
- `reference/converter/` 8 张 PNG 与 `reference/gallery/` 4 张 PNG 均已在对应 README 中记录尺寸、哈希、DPI、工具链与主机身份。
- 具名外部/后续合同残余：`image_codec.sapp` JPEG↔PNG 重钉、`sico.fs.write` 原子写、`DESIGN.md §7` 毛玻璃提案（未实现）。

### M27 H0–H2 宿主能力与源级接线
- `env@1.2.0`（S2 `list_keys`、S3 `get`、S4 `platform`）、`fs-dir@1`（basic/stream）与 `process@1`（basic/stream + M10 `process-*` 脱敏执行事件）源级接线与负例语料已落地在 `e:\github\sico` 工作区。
- 端到端测试文件已登记到 `runner/sico-runner/tests/bootstrap_bundle.rs` 的 post-freeze 列表：
  - `bootstrap_bundle`：4/4 通过
  - `process_source`：4/4 通过（修复了取消测试模式误传 `"limit"` 导致的竞态，新增 `"cancel-grandchild"` 确定性验证取消时子树清理）

## 2. M27 H3–H5 剩余未实现项（诚实登记，不伪造成完成）

| 阶段 | 计划交付项 | 当前状态 | 说明 |
|---|---|---|---|
| H3 | `sico:user/json@1.0.0`、`path-glob@1.0.0`、`regex-lite@1.0.0`、`digest-diff@1.0.0` 纯 Sico 包 | **未实现** | RFC-0063 合同已冻结；当前仓内仅含内置 `sico.json.is_valid` / `sico.json.has` 狗粮调用，尚无四套独立 `sico:user/*` 包。 |
| H3 | `sico run --profile harness` 与内容寻址编译缓存 / `sico-mcp-server` harness 工具集成 | **未实现** | `sico-cli` 暂无 `run --profile harness` 子命令；`sico-mcp-server` 仅暴露 `sico.ai-tool.v0` 的四个只读/校验工具。 |
| H4 | 三类仓内脚本双跑对等替换（`validate-selfhost-comment-discipline.py`、`validate-step-0124.ps1` / `validate-v1-version-single-source.ps1`、`verify.ps1` 多工具编排） | **部分狗粮** | 已有 `m27-harness-clock-fs-smoke.sico` 与 `m27-dogfood-contract-check.sico`，三类全量双跑对等替换尚未完成。 |
| H5 | 12–20 题离线 Harness-AI 对比评测套件与评分器 | **未实现** | 现有 `ai-eval/` 面向 A0/B/C 语法 96 题，不含 Harness-AI 子进程/目录树对比题库。 |
| H5 | 真实大模型 Sico vs PowerShell vs Python 对比评测 | **外部阻塞（owner 凭据门）** | 须由 owner 提供模型凭据后运行，严禁伪造模型分数。 |

## 3. M25 v1.0 发布阻塞记录（外部与干净主机门禁）

M25 当前裁决保持 **NO-GO**。五 scope 编排脚本、manifest 校验与 install/upgrade/uninstall 演练已完成，但以下门禁在当前本地工作区无法闭环：

1. **干净已提交 SHA 候选**：当前双仓库含未提交工作区改动，且本次任务禁止执行 `git commit` / `git push`。须在 owner 批准提交后，于干净已提交 SHA 上无跳过重跑 `tools/release-windows.ps1`。
2. **双次独立 clean build 复现校验**：须在干净候选上比较全部发布资产（非仅两个 EXE）字节一致。
3. **Windows Sandbox D1–D3**：本机 `WindowsSandbox.exe` 不存在，须在支持 Windows Sandbox 的独立干净主机上执行只读输入 install/run/upgrade/uninstall。
4. **代码签名与公开发布裁决**：须由 owner 提供的签名凭据完成，并分别出具 `v1.0 release GO/NO-GO` 与 `project §13 completion GO/NO-GO` 裁决。
5. **M22 解耦声明**：M22 自举当前为 NO-GO（549 站 / 136 组、0 pending / 0 陈旧），显式与 M25 v1.0 发布门解耦。
