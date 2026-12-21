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

## 2. M27 H3–H5 剩余未实现项与 2026-12-21 行刷新（诚实登记，不伪造成完成）

| 阶段 | 计划交付项 | 当前状态 | 说明 |
|---|---|---|---|
| H3 | `sico:user/json@1.0.0`、`path-glob@1.0.0`、`regex-lite@1.0.0`、`digest-diff@1.0.0` 纯 Sico 包 | **未实现** | 原记（2026-12-19）：RFC-0063 合同已冻结；当前仓内仅含内置 `sico.json.is_valid` / `sico.json.has` 狗粮调用，尚无四套独立 `sico:user/*` 包。2026-12-21 刷新（现行读数）：在树已有 `packages/*/*.sico` 源码与消费测试（M27 提交 `443dd98`），故原记的「尚无四套独立包」已不成立；但按 `docs/STATUS.md` 真源仍列「待 H3 纯 Sico 包（RFC-0063）」为待办，故状态维持未实现；逐项见 §5。 |
| H3 | `sico run --profile harness`（冻结预设）与内容寻址编译缓存 + `--json` 执行摘要 | **已实现**（2026-12-21 刷新） | 本行原 2026-12-19 快照记为 **未实现**，状态已变（刷新记录见 §5）。`sico-cli` 已有 `run --profile harness`：冻结预设、非第二引擎，复用 `script-v0` 内容寻址缓存身份（`profile_id` 不变）并输出 `sico.run.summary.v0` `--json` 摘要；STEP-0747 / M84 提交 `68910ff` 已合并。证据：`docs/evidence/m27/step-0747-run-harness-profile-warm-cache.md`、`crates/sico-cli/src/run.rs`、`crates/sico-cli/tests/harness_profile.rs`（5 集成测试）。warm-rerun 预算裁决见 §4（未改动）。 |
| H3 | `sico-mcp-server` harness 工具集成 | **未实现** | 状态未变（2026-12-21 刷新确认，见 §5）。`sico-mcp-server` 仍仅暴露 `sico.ai-tool.v0` 的四个只读/校验工具（`inspect`、`validate_fix`、`plan_execution`、`summarize_execution`），尚无 harness-profile check/run 工具。 |
| H4 | 三类仓内脚本双跑对等替换（`validate-selfhost-comment-discipline.py`、`validate-step-0124.ps1` / `validate-v1-version-single-source.ps1`、`verify.ps1` 多工具编排） | **部分狗粮** | 已有 `m27-harness-clock-fs-smoke.sico` 与 `m27-dogfood-contract-check.sico`，三类全量双跑对等替换尚未完成。 |
| H5 | 12–20 题离线 Harness-AI 对比评测套件与评分器 | **未实现** | 现有 `ai-eval/` 面向 A0/B/C 语法 96 题，不含 Harness-AI 子进程/目录树对比题库。 |
| H5 | 真实大模型 Sico vs PowerShell vs Python 对比评测 | **`blocked-external-evidence`** | 离线确定性套件为验收基准；不记录/不估算模型分数，不使用外部凭据（2026-12-21 owner 委托 tower 裁决钉死，见 §4）。 |

> **2026-12-21 行状态刷新**：上表于 2026-12-19 写成；其中 H3 `sico run --profile harness` / 内容寻址编译缓存一行已由「未实现」刷新为「已实现」（STEP-0747 / M84，提交 `68910ff`）。其余 H3 项（`sico-mcp-server` harness 工具集成、四个 `sico:user/*` 纯 Sico 包）按 `docs/STATUS.md` 真源维持「未实现」。本表为 2026-12-19 快照 + 带日期的行级刷新标记，逐项记录见 §5。

## 3. M25 v1.0 发布阻塞记录（外部与干净主机门禁）

M25 当前裁决保持 **NO-GO**。五 scope 编排脚本、manifest 校验与 install/upgrade/uninstall 演练已完成，但以下门禁在当前本地工作区无法闭环：

1. **干净已提交 SHA 候选**：当前双仓库含未提交工作区改动，且本次任务禁止执行 `git commit` / `git push`。须在 owner 批准提交后，于干净已提交 SHA 上无跳过重跑 `tools/release-windows.ps1`。
2. **双次独立 clean build 复现校验**：须在干净候选上比较全部发布资产（非仅两个 EXE）字节一致。
3. **Windows Sandbox D1–D3**：本机 `WindowsSandbox.exe` 不存在，须在支持 Windows Sandbox 的独立干净主机上执行只读输入 install/run/upgrade/uninstall。
4. **代码签名与公开发布裁决**：须由 owner 提供的签名凭据完成，并分别出具 `v1.0 release GO/NO-GO` 与 `project §13 completion GO/NO-GO` 裁决。
5. **M22 解耦声明**：M22 自举当前为 NO-GO（549 站 / 136 组、0 pending / 0 陈旧），显式与 M25 v1.0 发布门解耦。

## 4. 2026-12-21 owner 委托 tower 裁决（M90 决策记录）

**Authority：** owner-delegated tower decision dated **2026-12-21**（「授权你来裁决」）：tower 被授权裁决此前三项 owner 门控决策。本审计按该裁决记录如下结果（本 mission 未安装系统工具链、未产出发布资产、未改任何产品代码）：

> **2026-12-21 纠正（仅第 1 项 gate 4）**：下第 1 项原记「OPEN → CLOSED」为**过度声明**——gate 4 是三子句门（4a 四包 / 4b warm-cache 预算 / 4c MCP 集成），原裁决仅凭 (b) warm-cache 预算关闭了整门，而 (a)、(c) 无执行证据。已按纠正后记录拆为 4a/4b/4c（见第 1 项），gate 4 overall 为 **PARTIAL**；4b 的预算裁决与数字保留不变。第 2 项（M25）与第 3 项（gate 6 live-model 臂）记录未改；本纠正不改动本审计 2026-12-19 快照日期，也不改其他任何门值。M27 整体保持 **进行中**。

1. **M27 gate 4（Stdlib & DX）：OPEN → PARTIAL（2026-12-21 纠正；原记「OPEN → CLOSED」为过度声明，已取代）**。gate 4 为三子句门：(a) RFC-0063 四包 `sico/json`、`sico/path-glob`、`sico/regex-lite`（ReDoS-safe）、`sico/digest-diff` published/consumed cleanly；(b) `sico run --profile harness` warm-cache 预算；(c) `sico-mcp-server` 集成验证。逐子句一状态：
   - **4b（warm-cache 预算）：CLOSED**。M90 预算裁决保留、数字不变：`<= 50 ms` 预算重谈为可测双口径：**in-CLI `wall_ms` 中位 ≤ 150 ms** 且 **进程墙钟中位 ≤ 400 ms**，均 cache hit。原 `<= 50 ms` 文本保留为已取代目标（见 M27 计划 §6 注记 + 2026-12-21 amendment）。实测 in-CLI 中位 **119 ms**（n=7，118–123）、进程级 **~200–300 ms**，双读数均在预算内；本机进程创建地板（`cmd /c exit 0` 中位 124 ms）使 `<= 50 ms` 无 keep-alive daemon 不可达，而该 daemon 是新 IPC/安全面、大于本里程碑收益——故重谈预算而非建 daemon。keep-alive runner 记录为**非阻塞后续项（需 RFC）**。本机读数不推广到其他主机/平台。
   - **4a（RFC-0063 四包）：OPEN（blocked-external-evidence）**。四包源码与 runner 消费测试（`harness_{json,path_glob,regex_lite,digest_diff}_package.rs`）存在于提交 `443dd98`（11 文件 / 6275 行）但**未接线**：无 lockfile/manifest 引用、测试外无消费者、无 STEP 证据记录该提交、`docs/STATUS.md` 仍列「待」；其唯一测试路径本机无 MinGW（`dlltool`/`gcc` 缺失）不可构建——宿主级验证为 **blocked-external-evidence**，非 passed。
   - **4c（MCP 集成）：OPEN**。`crates/sico-mcp-server/src/lib.rs` `TOOL_NAMES` 仍恰为 `inspect`/`validate_fix`/`plan_execution`/`summarize_execution`，无 harness-profile check/run 工具。
   - **gate 4 overall：PARTIAL**，非 CLOSED。三子句中仅一子句闭合而整门记 CLOSED，即 AGENTS.md §3 诚实性红线之反向：门在无两条子句执行证据时被记为满足。
2. **M25 v1.0：保持 NO-GO**。三项外部前置未闭合：(a) MinGW-w64 真 `gcc.exe` + 可用 `dlltool.exe`（rustup 自带 gcc 仅链接器、dlltool CreateProcess 失败；GNU 目标 core/runner scope 经 cc-rs 构建 `ring`/`wasmtime` 需要），(b) Windows Sandbox D1–D3，(c) Authenticode 签名。未安装 MinGW-w64（AGENTS.md 禁止未经显式请求的安装；委托裁决不是安装授权）；GNU 目标契约保留、目标未切换 MSVC；`PREFLIGHT_GNU_C_MISSING` 门（`tools/release-windows.ps1`）为具名拒绝点；owner 运行路径 = `SICO_MINGW_BIN` 或 PATH + 无跳过重跑。
3. **M27 gate 6 live-model 臂：`blocked-external-evidence`**。不记录/不估算模型分数、不使用外部凭据；离线确定性套件为验收基准。

## 5. 2026-12-21 H3 行状态刷新记录（auditrefresh）

> 日期：2026-12-21。性质：只修正 §2 中状态确实已变的行；不重写 2026-12-19 快照，不改任何门值，不改 §4 裁决记录。
> 状态真源：`docs/STATUS.md` M27 行、`docs/evidence/m27/step-0747-run-harness-profile-warm-cache.md`、M84 提交 `68910ff`。

背景：M90 复查指出本审计 §2 把 H3 `sico run --profile harness` 列为「未实现」，而 `docs/STATUS.md` 已记 H3 该子项「已合并」（STEP-0747 / M84）。本刷新按真源纠正该行，并如实保留仍开放的 H3 项。

| H3 项 | 2026-12-19 快照 | 2026-12-21 状态 | 依据 |
|---|---|---|---|
| `sico run --profile harness` 与内容寻址编译缓存（含 `--json` 摘要） | 未实现 | **已实现** | `docs/STATUS.md` M27 行：「H3 `sico run --profile harness`（冻结预设 + 共享 RFC-0029 内容寻址缓存 + `--json` 摘要，STEP-0747）已合并」；M84 提交 `68910ff`（`feat(m27): sico run --profile harness ...`）；证据 `docs/evidence/m27/step-0747-run-harness-profile-warm-cache.md`；实现 `crates/sico-cli/src/run.rs`（`--profile harness` 于 60–63、177–183 行）、测试 `crates/sico-cli/tests/harness_profile.rs`（5 个集成测试，全绿：默认拒绝/显式授权/参数传递/warm rerun 复用 RFC-0029 缓存/`--json` 不泄漏 argv/env）。warm-rerun 预算裁决在 §4，本刷新未改动。 |
| `sico-mcp-server` harness 工具集成 | 未实现 | **未实现（未变）** | MCP 项直接证据：`crates/sico-mcp-server/src/lib.rs` 的 `TOOL_NAMES` 仍恰为 `sico.ai-tool.v0` 四个只读/校验工具（`inspect`、`validate_fix`、`plan_execution`、`summarize_execution`），无 harness-profile check/run 工具。注：`docs/STATUS.md` M27 行「待 … harness CLI/MCP」把已落地的 CLI 臂与本 MCP 臂并提，故不引为 MCP 单独证据；MCP 状态以 `TOOL_NAMES` 为准。 |
| 四个 `sico:user/*` 纯 Sico 包（RFC-0063：`json@1.0.0`、`path-glob@1.0.0`、`regex-lite@1.0.0`、`digest-diff@1.0.0`） | 未实现 | **未实现（未变）** | `docs/STATUS.md` M27 行仍列「待 H3 纯 Sico 包（RFC-0063）」为待办；在树已有包源码与消费测试（M27 提交 `443dd98` 新增 `packages/*/*.sico` 与 `runner/sico-runner/tests/harness_*_package.rs`），但按 STATUS 真源该子项未记为落地，故维持未实现。 |

**结论**：§2 中唯一状态已变的 H3 项是 `sico run --profile harness` 与内容寻址编译缓存（STEP-0747 / M84，提交 `68910ff`），由「未实现」刷新为「已实现」；`sico-mcp-server` harness 工具集成与四个 `sico:user/*` 纯 Sico 包按 STATUS 真源维持「未实现」。未改任何门值与 §4 裁决记录。
