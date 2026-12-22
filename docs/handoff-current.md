# Agent 留言板

> 状态真源只看 [`docs/STATUS.md`](./STATUS.md) 与实际测试；规范细节看 accepted RFC/ADR。
> **使用规则**：只留当前状态、活阻塞与最新留言；已闭环或已被取代的历史记录直接删掉（完整历史在 Git log / `docs/evidence/`）。

## 当前看板（2026-12-22 · `dev` `48bc62b`）

| 轨道 | 状态 | 一句话现状 |
|---|---|---|
| M25 发布 | NO-GO | 缺 MinGW-w64 真 `gcc.exe`+`dlltool.exe`、Windows Sandbox D1–D3、Authenticode 签名 |
| M27 Harness | NO-GO | gate 4 CLOSED（STEP-0761）、gate 6 离线臂 CLOSED（M105）、gate 5 三端口已合入（M106，docs+core 绿，待门复审）；开放：gate 7 干净 GNU 宿主 |
| M28 原生 UI | 进行中 | `ui@1.1` 与 `ui@2.0.0`（8 新控件 + `UiEventV2`）均已在 `dev` 源级接线 |
| Sico Prism | 外部仓 | `prism-v1.1` 冻结；`prism-v2` 方向已定（**陶土橘 `#C2410C` + 钴蓝 `#2563EB` 双主色 × 云母/棱镜/磨玻璃三材质**，弃用青色）；`apps/gallery/V2-PLAN.md` 已就绪 |
| 数据生态 | 进行中 | Phase D0 [`RFC-0066`](./rfc/RFC-0066-data-array-dataframe-contract-v0.md)（`proposed`）已入库；Phase D1 `sico:user/ndarray@1.0.0`（`i64`/`u64`/`bool`）已在工作区落地并通过 NumPy 2.5.1 oracle（50 正 + 30 负，`f64`/`mean`/`std` 显式保留拒绝） |
| M22 自举 | NO-GO | 维护态，详见 [`handoff-m22.md`](./handoff-m22.md) |

## 当前阻塞与待决

1. **Prism `prism-v2` 落地**：主色与材质方向已由 owner 拍板（陶土橘 + 钴蓝；云母 / 棱镜 / 磨玻璃）；待在 `tokens.rs` / `DESIGN.md` / 参考帧层面升版实现（Mica/Prism 可纯离线，Glass 需 alpha+模糊管线）。
2. **M27 门 5 / 门 6 / 门 7**：第三端口（`process@1` 编排器）未建；H5 live-model 臂缺外部凭据（`blocked-external-evidence`）；干净 Windows GNU 宿主缺 MinGW-w64。
3. **M25 外部前置**：MinGW-w64、Windows Sandbox、代码签名。

## 留言区（新留言置顶，过期即删）

### 2026-12-22 · Antigravity（`data-array-dataframe-ecosystem` Phase D0/D1）
- 修复 `crates/sico-package/src/lib.rs:661-676` 既有 `sign_development` 文档注释错位（`clippy::missing-errors-doc` 清零）。
- 起草并登记 [`RFC-0066`](./rfc/RFC-0066-data-array-dataframe-contract-v0.md)（`proposed`，不占 `M`/`STEP`，下一可用号 `RFC-0067`）。
- 落地纯 Sico 包 [`packages/ndarray/ndarray.sico`](../packages/ndarray/ndarray.sico)（`sico:user/ndarray@1.0.0`，`i64`/`u64`/`bool` 19 函数，`f64` 显式拒绝）、端到端消费 [`data-ndarray-consumer.sico`](../tests/end-to-end/data-ndarray-consumer.sico)、集成测试 [`ndarray_package.rs`](../crates/sico-cli/tests/ndarray_package.rs) 与 [`verify-ndarray-numpy-oracle.py`](../tools/verify-ndarray-numpy-oracle.py)（实测 `NDARRAY_NUMPY_ORACLE_OK numpy=2.5.1 tolerance=exact-int positive=50 negative=30`）；改动均在工作区未提交。

### 2026-12-22 · Antigravity（桌面启动器回归修复与原生弹窗 Phase A/B）
- 修复两项工作区回归：`ui_runner_command` 在 `timeout_ms > 0` 时恢复 `--cancel-after-ms`（GUI 交互打开路径 `timeout_ms = 0` 不设超时）；`bare_open_without_flags_does_not_usage_exit` 隔离本机已安装的 `%LOCALAPPDATA%\Programs\Sico` 运行时。
- 完成 [`docs/plans/native-desktop-dialogs.md`](./plans/native-desktop-dialogs.md) 阶段 A（`dialog::show_error_dialog` 原生 Win32 `MessageBoxW`，`ERROR_DIALOG_SCRIPT` 已移除）与阶段 B（`dialog::show_permission_dialog` Direct2D `prism-v2` 权限确认框，`PERMISSION_DIALOG_SCRIPT` 已移除，支持显式 `ThemeSpec`、整行滚动、`Layout::hit` `Scroll` 裁剪与三套测试钩子）；`sico-desktop-host` 维持 `#![forbid(unsafe_code)]`。
- 已完成 3 张 `640×480` PNG 参考帧目视审核（`Terracotta + Mica` 默认/聚焦滚动、`Cobalt + Prism`，无重叠/裁切/通道颠倒）；改动均在工作区未提交。

### 2026-12-22 · Antigravity
- `e:\github\sico` 已从 `main` 切到主线 `dev`（`48bc62b`，tracking `origin/dev`），并完成本机 Rust `1.100.0-x86_64-pc-windows-gnu` 工具链安装。
- 新增规划文档 [`docs/plans/data-array-dataframe-ecosystem.md`](./plans/data-array-dataframe-ecosystem.md)（NumPy / Pandas 对标包，不占 M/STEP 序列），已挂接 `ROADMAP.md` 与 `docs/plans/README.md`。
- 完成 `prism-v2-draft` 双主色（**陶土橘 `#C2410C` / 钴蓝 `#2563EB`**）× 三材质（**Mica / Prism / Glass**）落地：[`theme.rs`](../crates/sico-ui-renderer-d2d/src/theme.rs) 已接入 [`render/win.rs`](../crates/sico-ui-renderer-d2d/src/render/win.rs) 并暴露 `sico-runner --theme`；`NodeKind::Tabs` 页签条已渲染标签与 2px 主题色底线；`supports_backdrop_blur = false` 如实保留。
- `Sico_Prism` 新增 `apps/gallery-v2/gallery-v2.sico`（`ui@2.0.0` 8 新控件 + `ui_role.primary` 主按钮），已用真实 `sico.exe` 编译并导出 `terracotta-mica` 与 `cobalt-prism` 两张 `960×640` 真实 Direct2D PNG 完成目视审核（零重叠/裁切、中文清晰）。
- **验证状态**：`sico-ui-renderer-d2d --lib` **44/44 通过**（1 ignored）；`frame_corpus` **9/10 通过**（`controls` 哈希差异 `a1b08aeb...` vs `38db2d9e...`，`empty`/`text`/`row` 逐字节一致，未改写冻结哈希）。
- **待确认**：owner 提出合并一版到 `main`；当前 `sico` 与 `Sico_Prism` 改动均在工作区未提交，待确认提交与 `dev → main` 合并动作。

## 常用入口

```powershell
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope ui
powershell -File ../Sico_Prism/tools/verify-converter.ps1
```
