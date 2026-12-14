# STEP-0717 — M6 图像引擎：image-preview 等比缩放、圆角裁剪与空状态

日期：2026-12-14。分支 `feat/m6-image-preview-engine-aspect-fit-and-r`，父提交为 dev tip `dbf0353`（`0b68dec` 的 M5 合并，M4 的 `prism-v1` 令牌已在其中）。承接 [STEP-0716](./STEP-0716-prism-v1-tokens-refreeze.md)（`prism-v1` 令牌冻结）与 [ADR-0018](../adr/ADR-0018-native-renderer-fluent-subset-v0.md)（渲染器确定性合同：帧是 `(树, 令牌表)` 的纯函数，字节稳定哈希，证据主机局部）。本步修 `sico` 目录的图像引擎（渲染器 crate 的 image-preview 渲染链路），语义源是 Sico Prism `DESIGN.md` §6.5（218–224 行）：**6px 圆角 + 1px 边框、空状态显示图标与 `选择图片后在此预览`、图片等比缩放并居中禁止拉伸、解码失败保留预览区域尺寸**。本步**不构成** Prism GO：组件角色/焦点状态/参考 PNG/转换器试点仍属后续任务；本步只交付 `sico` 侧图像引擎语义。

## 1. 已核实的缺口（tower 判定，本步直接修，不重新论证）

1. `crates/sico-ui-renderer-d2d/src/render/win.rs` 的 `draw_image` 把位图**拉伸**填满 `box_.to_rect()`，插值用 `D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR`。
2. `win.rs` 的 `NodeKind::ImagePreview` 用 `FillRectangle` + `DrawRectangle` 画**方角**占位底与 1px 方角边框，没有 6px 圆角、没有空状态图标与文案。
3. `crates/sico-ui-renderer-d2d/src/layout.rs` 的 `ImagePreview` 固有尺寸直接取 `node.image.width/height`，也就是**载荷尺寸**。
4. `crates/sico-ui-renderer-d2d/src/backend.rs` 的 `image_preview(parent,w,h)` 用 `set_image(handle,w,h,Vec::new())` 存下声明框尺寸，但 `draw_image(handle,w,h,pixels)` 再次调用 `set_image`，把声明框尺寸**覆盖**成载荷尺寸。所以「框」与「图」永远一样大，等比缩放无从谈起，创建时的 `w,h` 被静默丢弃。

## 2. 目标语义（保持 `script-ui-v1` WIT 签名不变，只改语义与渲染）

- **`image-preview(w,h)` 决定节点框**；`draw-image(w,h,pixels)` 只提供载荷与其真实像素尺寸，**不得改变节点框**。
- **载荷长度必须等于 `w*h*4`**；不匹配、非 image-preview 句柄、超限一律类型化拒绝，**禁止截断或补零**。
- **等比缩放并居中**：载荷绘制在框内按 `min(box_w/px_w, box_h/px_h)` 缩放，双轴居中，**绝不拉伸**；letterbox 露出占位底色（`IMAGE_PLACEHOLDER #ECEBE6`）。
- **裁剪到 6px 圆角矩形**（`PANEL_RADIUS`），边框为 1px 圆角（`BORDER_WIDTH`）；无方角残留。
- **空状态**（无载荷）画占位图标 + 冻结文案 `选择图片后在此预览`，用现有 `TextRole::Caption`，不新增令牌。
- **缩小改用非最近邻插值**（`D2D1_BITMAP_INTERPOLATION_MODE_LINEAR`）；同树两进程渲染字节相同（固定插值模式、无随机源）。

## 3. 代码变更

### 3.1 `tree.rs` — 分离「声明框」与「载荷」

- `UiNode` 新增 `image_box: Option<(u64, u64)>`（声明框），`ImageData` 的 `width/height` 改为**载荷**尺寸（`ImageData` 文档同步）。
- 新增 `UiTree::set_image_box(handle, width, height)`：只写声明框；非 image-preview 句柄 → `WrongParentKind`；`width * height * 4` 溢出 → `Limit{image-dimensions}`（复审 P2-1，防止未校验 u64 以 ~1.8e19 f32 进入布局）。
- `UiTree::set_image`：只写载荷，**不再触碰 `image_box`**；校验改为 `expected == pixels.len()` **严格相等**（原为空载荷豁免 `w*h>0` 的双重用途已删除）。空载荷仅在退化 `w*h==0` 时合法；`draw-image` 传空载荷（非退化）→ `InvalidArgument{image-payload}`。

### 3.2 `backend.rs` — 接线

- `image_preview`：`insert` 后调用 `set_image_box(width, height)`（不再 `set_image(_,_,Vec::new())`）。
- `draw_image`：体不变（委托 `set_image`），doc 注明「框不被改写、载荷长度必须精确匹配」。

### 3.3 `layout.rs` — 固有尺寸

- `natural_size` 的 `ImagePreview` 分支改读 `node.image_box`（回退 `(0,0)`，仅当节点被直接 `insert` 未声明框时）。
- `corpus::controls()` 与测试 `small_tree()` 改用 `set_image_box(32, 24)`（载荷为空）。
- 新增单元测试：`image_preview_box_is_declared_by_create_not_by_payload`（框 64×48 + 载荷 32×24 → 布局矩形仍 64×48）、`image_preview_payload_must_match_its_declared_dimensions`（7 字节与 0 字节均拒绝、64 字节接受）、`set_image_box_refuses_non_image_preview_nodes`；复审补 `set_image_box_refuses_overflowing_dimensions`（`(u64::MAX, u64::MAX)` → `Limit{image-dimensions}`，且拒绝不污染后续合法声明）。

### 3.4 `render/win.rs` — 绘制

- `draw_tree` 增加 `factory: &ID2D1Factory` 形参（由 `D2dRenderContext::render` 传 `&self.factory`，原 `_factory` 字段因实际使用改名为 `factory`）。
- `NodeKind::ImagePreview` → `draw_image_preview(...)`：`FillRoundedRectangle`（`PANEL_RADIUS`，`IMAGE_PLACEHOLDER`）→ 用 `factory.CreateRoundedRectangleGeometry` 建圆角几何 + `render_target.CreateLayer` + `PushLayer` 作圆角裁剪 → 有载荷画 `draw_image`，否则画 `draw_empty_image_preview` → `PopLayer` → `DrawRoundedRectangle`（`PANEL_RADIUS`，`control_border`，`BORDER_WIDTH`）。
- `draw_image_preview` 的裁剪 mask 几何体在 `PopLayer()` 后**手工释放一次**（先 `drop(layer)`，再 `ManuallyDrop::drop(&mut parameters.geometricMask)`）：`D2D1_LAYER_PARAMETERS` 无 `Drop`，否则每帧每预览泄漏 1 个几何（复审 P1-1；行为中性，`controls` 摘要仍 `e511d36e…`，不重冻结）。
- 新增 `aspect_fit(box_, w, h)`：`scale = min(box_w/px_w, box_h/px_h)`，双轴居中；退化尺寸返回 `box_`（不绘制）。
- `draw_image`：目标矩形改用 `aspect_fit` 结果，插值改 `D2D1_BITMAP_INTERPOLATION_MODE_LINEAR`。
- 新增 `draw_empty_image_preview`：占位图标（圆角小相框 `DrawRoundedRectangle` + 圆点 `FillEllipse` + 双段山线 `DrawLine`，用 `control_border`/`text_secondary`，不新增令牌）+ 底部居中 `TextRole::Caption` 文案 `选择图片后在此预览`（常量 `IMAGE_EMPTY_CAPTION`）。
- `bitmap_cache_reuses_entries_updates_on_change_and_enforces_bound` 测试加 `set_image_box(2,2)`（否则框退化 0×0 不绘制）。

### 3.5 `tests/frame_corpus.rs` — 冻结与探针

- `CORPUS` 的 `controls` 摘要更新（见 §4.1）；头部文档加 STEP-0717 重冻结说明。
- `typed_refusals_fail_closed` 增加：空载荷（0 字节）拒绝、非 image-preview 句柄（button）拒绝。
- 新增探针测试（非冻结、几何断言，任意 Windows 主机可比）：
  - `image_payload_is_aspect_fit_and_never_stretched`：框 32×24 + 载荷 8×2（4:1 宽）→ 框不被改写（仍 32×24），顶部/底部 letterbox 带（±4px）为 `#ECEBE6` 占位色，中心为纯红，窗口 padding 为背景色。
  - `empty_image_preview_draws_glyph_and_caption`：空框 160×120 → 内部（去 8px 边）与占位色不同的像素数 > 50（图标+文案已画）**且**底部 `caption_line` 文案带（图标区下方，图标不可达）非占位像素 > 20（复审 P2-2：证明文案确实渲染，而非只有图标）。
- `box_of` 探针把布局 f32 坐标截断为 u32 像素索引，文件级 `#![allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]`（布局坐标非负、值为整数；同 crate `layout_corpus.rs` 同款 allow）。
- clippy 修复（`-D warnings` 全绿所需）：COM 原始指针参数改用 `&raw const panel`/`&raw const parameters`（`borrow_as_ptr`），图标尺寸 `…min(48.0).max(12.0)` 改 `.clamp(12.0, 48.0)`（`manual_clamp`）。
- `render/win.rs` 单元测试 `empty_caption_is_the_frozen_design_string`：`IMAGE_EMPTY_CAPTION` 与 DESIGN.md §6.5 的 `选择图片后在此预览` 逐字节一致（复审 P2-2）。

### 3.6 `runner/sico-runner/src/ui.rs` — 文档

- `UiRenderer::image_preview` / `draw_image` 的 doc 注明「框由 image-preview 决定、draw-image 只供载荷且字节长度必须精确匹配、等比适配」。

## 4. 测试与证据

### 4.1 帧哈希（`frame_digest`，证据主机 `sun-office` / Windows 10.0.26200，`1.100.0-x86_64-pc-windows-gnu` 实测）

| 场景 | 尺寸 | 旧（STEP-0716，prism-v1，本机） | 新（本步，本机） |
|---|---|---|---|
| empty | 200×120 | `604e0eac9abaef11e2d5679e190ea2da91641735292946e03683fdf8a64e7412` | `604e0eac9abaef11e2d5679e190ea2da91641735292946e03683fdf8a64e7412`（**不变**） |
| text | 320×160 | `e5d8e0a41518b4a1c6d1a3007b7be7120ef82d237e6600cef38feb961d627678` | `e5d8e0a41518b4a1c6d1a3007b7be7120ef82d237e6600cef38feb961d627678`（**不变**） |
| controls | 360×280 | `2794ab5632f37d676d2c76fd7d51cbcf372ed609f7cc85a406605255e2bfef52` | `e511d36e9762793db4a2b984e7bd01cc35d52a3ee539c054624517467c1ce9fe`（**变更**） |
| row | 320×120 | `783fe944a58464590cf8651faa494da468d64e71bd09833c4f91461c12ffb0a3` | `783fe944a58464590cf8651faa494da468d64e71bd09833c4f91461c12ffb0a3`（**不变**） |

只有 `controls` 场景含 image-preview，故只有它的摘要移动；`empty`/`text`/`row` 无预览，与本步改动字节一致（实测）。跨进程确定性：`frame_digest` 在两个独立进程各跑一次，四场景输出（名称/尺寸/SHA-256）逐字节一致；`rendering_the_same_tree_twice_is_byte_identical` 进程内通过。

### 4.2 布局/命中摘要（`layout_digest`，平台中立）

| 场景 | 尺寸 | 布局摘要 | 命中摘要 |
|---|---|---|---|
| empty | 200×120 | `2f90b55b902998af5d46020abc066dfe69cbb131bfd18ea33292979095716f04`（不变） | `a7a471a580609be848816f8aa952caf0fcde37a7d7e19813964eaad2516b5730`（不变） |
| text | 320×160 | `3f19222b7b71172d8d0db9f822d0e46fac33b4ad390cef374e07f840ffbcccb0`（不变） | `758d4ca3d9ad4d4e6ab62689fbea7c319599e4c010695efeba5e1a563a2b41fb`（不变） |
| controls | 360×280 | `e01baf2926dca62ead5f6a7134954489bd78d319372d77ca12f01a10c09cd132`（不变） | `463c63041b98dfb7e9c13a2ea5a16efc06dec8baf5755b94971129c70e003df0`（不变） |
| row | 320×120 | `bc038321e6d6e5d7d4cbdd82a8f49f4d778fb2385779334a142c78b528733382`（不变） | `81b98b30069d95097fdea59d22444b1cb30ca659f2d9c77990ebb245d121e382`（不变） |

布局摘要全部不变：`controls` 场景的框在改动前后都是声明框 32×24（`set_image_box` 与旧的 `set_image(_,_,Vec::new())` 产生同尺寸），载荷为空不影响布局。`layout_corpus.rs` 无摘要变更。

### 4.3 runner G5 证据（`runner/sico-runner/tests/ui_frame_determinism.rs`）

G5 锚定的是冻结 `text` 场景（window→column→text→text，无 image-preview），本步不触碰 Text/Column/Root 绘制路径，故 `FROZEN_TEXT_DIGEST` **不变**（`e5d8e0a41518b4a1c6d1a3007b7be7120ef82d237e6600cef38feb961d627678`）。文件无需改动；在 runner workspace（msvc 工具链）实测 `emit_offscreen_text_digest` 打印该值（见 §6）。

## 5. 证据登记

`docs/evidence/m24/ui-frame-corpus.json`：`step` → `STEP-0717`，`contract` 补 STEP-0717 语义；`re-freeze` 块改记本步（原因 = aspect-fit + 圆角裁剪 + 线性插值 + 空状态图标/文案），`re-freeze.old` 保留 STEP-0716 值（`controls` = `2794ab56…`），附 `prior-freeze`（STEP-0716 证据主机从 CI 迁回本机的说明与 CI 重冻义务）；`cases[2].controls.sha256` = `e511d36e…`；`token-set` 保持 `prism-v1`；schema 标签保持 `.v1`。

`docs/evidence/m24/ui-event-corpus.json`：**不改**——事件语料摘要不依赖图像渲染，本步无事件改动；其 `token-set` 仍为 `prism-v1`（STEP-0716 已同步）。

## 6. 验证

根 workspace（`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu`）：

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test -p sico-ui-renderer-d2d --locked --offline
```

结果：**全部通过** —— lib 单元 30 passed / 0 failed / 1 ignored（含复审补的 `set_image_box_refuses_overflowing_dimensions` 与 `empty_caption_is_the_frozen_design_string`）；`event_corpus` 5 passed / 1 ignored；`frame_corpus` 7 passed（含 2 个新探针，`empty_image_preview_draws_glyph_and_caption` 已加文案带断言）；`layout_corpus` 6 passed；doctests 0。合计 **48 passed / 0 failed / 2 ignored**。

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" clippy -p sico-ui-renderer-d2d --locked --offline --all-targets -- -D warnings
& "$env:USERPROFILE\.cargo\bin\cargo.exe" fmt --all -- --check
git diff --check
```

结果：clippy 零警告（`-D warnings` 全绿，含 `&raw const` 与 `clamp` 修复）；`cargo fmt -p sico-ui-renderer-d2d -- --check` 退出码 0（本 crate 已格式）；`git diff --check` 无错误。

> 注意：根 workspace `cargo fmt --all -- --check` 退出码 1，失败点全在 **M5 既有文件**（`crates/sico-cli/tests/generate_pilot_packages.rs` 等，`e934ece` 引入、dev tip 已存在），**不在本步文件清单**；本步未触碰、未修复（超出 M6 范围，见 §7）。

runner 独立 workspace（本机 gnu 缺 `dlltool.exe`，用 msvc）：

```powershell
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-msvc'
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --locked --offline `
  --manifest-path runner\sico-runner\Cargo.toml --test ui_frame_determinism
```

结果：**4 passed / 0 failed / 0 ignored**（三个真实后端测试 + `emit_offscreen_text_digest`）；摘要实测 `G5_DIGEST e5d8e0a41518b4a1c6d1a3007b7be7120ef82d237e6600cef38feb961d627678`，与 §4.3 一致。

## 7. 残余限制

- **帧哈希为证据主机局部**：帧含 DirectWrite 字形栅格化与 Direct2D 圆角/线性插值合成，仅冻结主机（本机 `sun-office`，Windows 10.0.26200，`1.100.0-x86_64-pc-windows-gnu`）可比；更换 Windows 构建/栅格化环境须重新登记证据主机（ADR-0018 §3）。布局/命中语料为平台中立纯计算，任意主机可比。
- **CI `windows-2025` 需自行重冻结**：本机值与 CI 值的字距/插值栅格化差异是既有事实（STEP-0716 已记），CI 下次运行时必须重新冻结并登记其自有值，否则 `tools/run-ci.ps1` 会红。
- **`frame_digest` 进程退出码：teardown 依赖会话，非本步回归**。本步复审重测（`sun-office`，本会话）：`cargo run -p sico-ui-renderer-d2d --example frame_digest` 与直接运行 `target/debug/examples/frame_digest.exe` 均一致退出 `2170`（cargo 报告 `process didn't exit successfully: ... (exit code: 2170)`，shell 观察为低 8 位 `122`），与 STEP-0716 已记行为一致；而复审方两次实测均为 `exit 0`。结论：该退出码是 DirectWrite/Direct2D teardown 时刻的**会话相关**值，不是固定属性。四场景摘要（名称/尺寸/SHA-256）与 `target/prism-v1/*.bgra` 均在 teardown 前打印/写出，无论退出码为何均有效（本步与复审方双方一致）。
- **空状态仅几何断言，非冻结帧**：`empty_image_preview_draws_glyph_and_caption` 是像素存在性断言（任意 Windows 主机可比），不新增冻结场景；图标/文案的精确视觉属参考 PNG 目视审核（后续任务）。
- **`set_image_box` 仅在 image-preview 上合法**：直接 `insert(ImagePreview)` 未声明框的退化节点渲染为空（框 0×0），正常 guest 路径（`image-preview`）不受影响。
- **真实窗口测试默认忽略**：`real_window_smoke_close_present_quit` 与 `windowed::tests::real_window_lifecycle_via_windowed_backend` 为 `ignored`，本步未运行。
- **未改 `docs/STATUS.md` / `docs/ROADMAP.md`**；未 push；未 commit 到 `dev`（tower worktree 分支）。

## 8. 未做与诚实判读

- 本步**不构成 Prism v1 GO**：解码失败的「可读错误 + 重新选择动作」是 Sico Prism 侧（应用/设计系统）展示行为，`sico` 渲染器只保证「解码失败保留预览区域尺寸」——即 `image-preview` 框不被载荷改写、失败后仍显示空状态占位（框尺寸不变）。应用层的错误文案与重新选择动作属 Prism 转换器试点（后续）。
- 空状态图标用现有图元（圆角相框 + 圆点 + 山线）与既有令牌（`control_border`/`text_secondary`）绘制，**未新增令牌**；图标是占位符号，不追求 WinUI 3 逐像素一致（本渲染器从不声称该一致）。
- `PushLayer` 圆角裁剪每帧为每个含图预览创建 1 个几何 + 1 个层，有界于节点数（≤4096）；几何体在 `PopLayer()` 后**手工释放一次**（`D2D1_LAYER_PARAMETERS` 无 `Drop`，复审 P1-1 修复；未做跨帧复用，确定性优先）。
- 未改 `docs/evidence/m24/ui-event-corpus.json`（事件语料与图像渲染无关）。

## 9. 收口数据

- `git diff --check` = OK；`target/prism-v1/` 四个 `.bgra` 为临时产物（不入库）。
- 变更文件：`crates/sico-ui-renderer-d2d/src/tree.rs`、`crates/sico-ui-renderer-d2d/src/layout.rs`、`crates/sico-ui-renderer-d2d/src/render/win.rs`、`crates/sico-ui-renderer-d2d/src/backend.rs`、`crates/sico-ui-renderer-d2d/tests/frame_corpus.rs`、`runner/sico-runner/src/ui.rs`、`docs/evidence/m24/ui-frame-corpus.json`、`docs/user-guide/NATIVE-UI.md`、`docs/steps/STEP-0717-m6-image-preview-aspect-fit-and-rounded-clip.md`。
