# STEP-0716 — Prism v1 令牌冻结与帧语料重冻结

日期：2026-12-14。承接 [STEP-0338](./STEP-0338-m24-native-ui-fluent-d2d-renderer.md)（fluent-subset-v0 冻结）与 [ADR-0018](../adr/ADR-0018-native-renderer-fluent-subset-v0.md)（渲染器架构、Direct2D/DirectWrite 绘制栈、确定性合同、授权模型均不受影响）。本步把渲染器令牌集从 `fluent-subset-v0` 冻结为 **`prism-v1`**，按 Sico Prism DESIGN.md §3–§5 载入颜色、字阶与几何常量，并重冻结布局/命中语料、帧语料与 runner G5 证据，登记证据主机与残余限制。令牌版本关系与重冻结授权记录在 [ADR-0019](../adr/ADR-0019-prism-v1-token-set.md)。本步**不是** Prism v1 GO：组件角色、焦点/禁用状态、参考 PNG 与转换器试点属后续任务。

## 1. 令牌集变更（产品源仅 `crates/sico-ui-renderer-d2d/src/tokens.rs`）

`TOKEN_SET_VERSION` 由 `fluent-subset-v0` 改为 `prism-v1`。颜色、几何与字阶按 DESIGN.md 载入（保持既有 `0xRRGGBB` 表示与 `to_color_f` 接口；公开节点/渲染签名未动）：

- **颜色**（`color`）：`ACCENT` `#007C83`（Prism 青）、`ACCENT_BORDER`/`ACCENT_HOVER` `#006A70`、`ACCENT_PRESSED` `#00585E`、`ACCENT_HIGHLIGHT` `#18B7B0`、`BACKGROUND` `#F5F4F0`（暖灰白）、`SURFACE` `#FFFFFF`、`SURFACE_SUBTLE` `#ECEBE6`、`CONTROL_FILL` `#FFFFFF`、`CONTROL_BORDER` `#C9CDD0`、`TEXT_PRIMARY` `#1D232A`、`TEXT_SECONDARY` `#56616C`、`TEXT_ON_ACCENT` `#FFFFFF`、`PROGRESS_TRACK` `#ECEBE6`、`IMAGE_PLACEHOLDER` `#ECEBE6`、`WARNING` `#8A4B00`、`ERROR` `#B3261E`、`SUCCESS` `#237A57`。
- **几何**（`geometry`）：`CORNER_RADIUS` 4.0、`PANEL_RADIUS` 6.0（`radius.panel`）、`BORDER_WIDTH` 1.0（`border.default`）、`FOCUS_BORDER_WIDTH` 2.0（`border.focus`）、`CONTROL_HEIGHT` 32.0、`CONTROL_PADDING_H` 12.0、`CONTROL_PADDING_V` 6.0、`SPACING` 8.0→**12.0**（`space.3`）、`WINDOW_PADDING` 16.0→**24.0**（`space.6`）、`PROGRESS_HEIGHT` 4.0、`PROGRESS_RADIUS` 2.0、`MIN_BUTTON_WIDTH` 64.0→**80.0**、`DROPDOWN_CHEVRON_WIDTH` 20.0、`DROPDOWN_CHEVRON_STROKE` 1.5、`TEXT_MAX_WIDTH` 4096.0。
- **字阶**（`typography`）：`DISPLAY_SIZE`/`DISPLAY_LINE_HEIGHT` 28.0/36.0、`TITLE_SIZE` 20.0→**24.0**、`TITLE_LINE_HEIGHT` 28.0→**32.0**、`SECTION_SIZE`/`SUBTITLE_SIZE` 16.0→**18.0**、`SECTION_LINE_HEIGHT`/`SUBTITLE_LINE_HEIGHT` 22.0→**26.0**、`BODY_SIZE` 14.0、`BODY_LINE_HEIGHT` 20.0→**22.0**、`LABEL_SIZE`/`LABEL_LINE_HEIGHT` 13.0/20.0、`CAPTION_SIZE` 12.0、`CAPTION_LINE_HEIGHT` 16.0→**18.0**、`CODE_SIZE`/`CODE_LINE_HEIGHT` 13.0/20.0。`FONT_FAMILY`/`LOCALE` 保持 `Segoe UI Variable`/`en-us`。

`TextRole`（Caption/Body/Subtitle/Title）与 `to_color_f` 保持既有接口；DESIGN.md 的 display/section/label/code 角色以常量载入（后续任务按合同接入绘制与组件角色）。`tokens.rs` 顶部文档、`lib.rs` 与 `Cargo.toml` 的描述同步改为 Prism v1 语义。

## 2. 测试与证据

- **先失败的令牌测试**：按 STEPS.md Task 2 Step 1 在 `tokens.rs` 添加 `prism_v1_tokens_are_frozen`，先在旧令牌上运行 → **失败**（`cannot find value SUCCESS in module color`，旧值为 `fluent-subset-v0`）；载入新令牌后重跑 → **通过**。
- **场景文本**：`examples/frame_digest.rs` 与 `tests/frame_corpus.rs` 的 `text` 场景第二段文本由 `Fluent-subset renderer` 改为 **`Sico Prism renderer`**，与摘要工具/语料一致。
- **BGRA 导出**：`examples/frame_digest.rs` 现写出原始 BGRA 帧至 `target/prism-v1/<scene>-<w>x<h>.bgra`（4 个文件，长度 = 宽×高×4）。该目录是临时产物（在 `target/`，不入库）；参考 PNG 由后续任务从这些帧转换并目视审核，本步不写入 Prism 仓库。
- **跨进程确定性**：`frame_digest` 在两个独立进程运行，四场景输出（名称/尺寸/SHA-256）逐字节一致。

### 2.1 帧哈希（`frame_digest`，证据主机实测）

旧值来源标注：`empty`/`text`/`row` 的旧值与本机 pre-change 实测一致（本机冻结，2026-11-18）；`controls` 的旧值 `1ec38463…` 是 2026-11-20 CI `windows-2025` 冻结值（STEP-0678 option B），本机 pre-change 实测为 `a797c72f…`（已在证据 JSON 的 `re-freeze.old.controls.local-pre-change` 记录）。新值与本机 pre-change 值均在本机（`sun-office`，Windows 10.0.26200）实测；`controls` 旧语料值为 CI `windows-2025` 值。

| 场景 | 尺寸 | 旧（fluent-subset-v0，来源主机） | 新（prism-v1，本机） |
|---|---|---|---|
| empty | 200×120 | `039b877a6cfe7bc6bf44253430aa452f71865b0ce47e2f4d5e15ba7bfc95d503`（本机） | `604e0eac9abaef11e2d5679e190ea2da91641735292946e03683fdf8a64e7412` |
| text | 320×160 | `0bd324c87c0f4e41c3f61d62d7a10bd8f3b2bc15b7443a791b234673ef592868`（本机） | `e5d8e0a41518b4a1c6d1a3007b7be7120ef82d237e6600cef38feb961d627678` |
| controls | 360×280 | `1ec38463383daf82d627a7e8b899d029cf338d761c9072a8450dbd996881fa85`（CI `windows-2025`） | `2794ab5632f37d676d2c76fd7d51cbcf372ed609f7cc85a406605255e2bfef52` |
| row | 320×120 | `03a089b7726bd5c8c2f99d7c50fc208b31cf0a011da5cee7cf8ff3bce8224b45`（本机） | `783fe944a58464590cf8651faa494da468d64e71bd09833c4f91461c12ffb0a3` |

### 2.2 布局/命中摘要（`layout_digest`，平台中立）

| 场景 | 尺寸 | 布局摘要（旧→新） | 命中摘要（旧→新） |
|---|---|---|---|
| empty | 200×120 | `2f90b55b…`（不变） | `a7a471a5…`（不变） |
| text | 320×160 | `97a1ffb4…` → `3f19222b7b71172d8d0db9f822d0e46fac33b4ad390cef374e07f840ffbcccb0` | `42585f1d…` → `758d4ca3d9ad4d4e6ab62689fbea7c319599e4c010695efeba5e1a563a2b41fb` |
| controls | 360×280 | `27fe362d…` → `e01baf2926dca62ead5f6a7134954489bd78d319372d77ca12f01a10c09cd132` | `87be33ba…` → `463c63041b98dfb7e9c13a2ea5a16efc06dec8baf5755b94971129c70e003df0` |
| row | 320×120 | `9da940cb…` → `bc038321e6d6e5d7d4cbdd82a8f49f4d778fb2385779334a142c78b528733382` | `133db61b…` → `81b98b30069d95097fdea59d22444b1cb30ca659f2d9c77990ebb245d121e382` |

`empty` 不变（裸窗口无内边距/测量内容）；`text`/`controls`/`row` 因 `WINDOW_PADDING`、`SPACING`、`MIN_BUTTON_WIDTH` 与字阶变化而重冻。布局语料场景文本沿用 `layout.rs::corpus`（本步不修改 `layout.rs`，故布局场景仍为 `Fluent-subset renderer`；其布局摘要是令牌的函数，与帧场景文本无关，重冻仍有效）。

### 2.3 runner G5 证据重冻结（`runner/sico-runner/tests/ui_frame_determinism.rs`）

STEP-0595 的 G5 证据把 guest 树钉在冻结语料 `text` 场景上：`FROZEN_TEXT_DIGEST` 取自 `frame_corpus.rs::CORPUS[1]`。令牌集换成 `prism-v1` 后该摘要随之失效，且该文件的场景文本与 `TEXT2_LEN` 仍为 `Fluent-subset renderer`（22 字节）。本步同改三处：场景文本 → **`Sico Prism renderer`**（19 字节）、`TEXT2_LEN` 22→**19**、`FROZEN_TEXT_DIGEST` → **`e5d8e0a41518b4a1c6d1a3007b7be7120ef82d237e6600cef38feb961d627678`**（在 runner workspace 用 `1.100.0-x86_64-pc-windows-msvc` 实测：`SICO_G5_DIGEST_CHILD=1 cargo test --test ui_frame_determinism emit_offscreen_text_digest`），与 `frame_corpus.rs` / 证据 JSON 的 `text` 摘要同源。

三个真实后端测试由红转绿：`same_guest_tree_renders_n_byte_identical_frames`、`guest_frame_digest_matches_across_processes`、`same_tree_presented_repeatedly_on_one_backend_is_byte_identical`（实测 `4 passed / 0 failed / 0 ignored`，含 `emit_offscreen_text_digest`）。

**排查记录（避免误判为渲染差异）**：初次改文本后 guest 呈现帧为 `df4c5d16…`、离屏 oracle 为 `e5d8e0a4…`，一度疑似「窗口呈现路径与离屏渲染不一致」。定位结果是 `TEXT2_LEN` 误设为 18（漏算末位 `r`），guest 读到截断串 `Sico Prism rendere`，与 oracle 的完整串构成**不同 UI 树**，故摘要不同。`WindowedUiBackend::run()` 与 `D2dUiBackend::render_frame()` 用同一渲染路径、呈现为 DIB 逐字节拷贝，实测两路同树逐像素一致（`diffs=0`）。修 `TEXT2_LEN` 后 guest 与 oracle 同为 `e5d8e0a4…`。

## 3. 验证（根 workspace，`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu`）

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test -p sico-ui-renderer-d2d --locked --offline
```

结果：**全部通过** —— 单元测试 25 passed / 0 failed / 1 ignored；`event_corpus` 5 passed / 1 ignored；`frame_corpus` 5 passed；`layout_corpus` 6 passed；doctests 0。合计 **41 passed / 0 failed / 2 ignored**（各套件 `test result: ok`）。

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" clippy -p sico-ui-renderer-d2d --locked --offline --all-targets -- -D warnings
```

结果：**无警告**（`Finished`，零 warning）。

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" fmt --all -- --check
```

结果：**通过**（`--check` 退出码 0）。

```powershell
git diff --check
```

结果：**无错误**。

runner workspace（独立 workspace；本机 gnu 工具链缺 `dlltool.exe`，故用 **msvc** 工具链）：

```powershell
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-msvc'
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --locked --offline `
  --manifest-path runner\sico-runner\Cargo.toml --test ui_frame_determinism
```

结果：**4 passed / 0 failed / 0 ignored** —— `same_guest_tree_renders_n_byte_identical_frames`、`guest_frame_digest_matches_across_processes`、`same_tree_presented_repeatedly_on_one_backend_is_byte_identical`（三个真实后端测试，均产生真实 OS 窗口）与 `emit_offscreen_text_digest`。摘要实测 `G5_DIGEST e5d8e0a41518b4a1c6d1a3007b7be7120ef82d237e6600cef38feb961d627678`，与 `frame_corpus.rs` / 证据 JSON 的 `text` 值一致。

## 4. 证据登记

`docs/evidence/m24/ui-frame-corpus.json` 更新为：`token-set: prism-v1`、`step: STEP-0716`、`contract: ADR-0019`、证据主机身份（`host.machine = sun-office`、`host.os = Windows 10.0.26200 (build 26200.10251)`）与 `1.100.0-x86_64-pc-windows-gnu` 工具链、四个新 SHA-256、重冻结原因（令牌集由 `fluent-subset-v0` → `prism-v1`，DESIGN.md §3–§5 载入 + `text` 场景文本变更）、逐值标注来源主机的旧哈希（含 `controls` 的 CI `windows-2025` 值 `1ec38463…` 与本机 pre-change 实测 `a797c72f…`）、`re-freeze.evidence-host-change`（主机迁回本机及 CI 重冻义务）、`internal-fixture / runtime-verified renderer-frame` 证据等级。

`docs/evidence/m24/ui-event-corpus.json` 的 `token-set` 同步为 `prism-v1`（附 `token-set-note` 说明事件摘要不依赖令牌、字段仅为元数据一致性），工具链标注同步到 `1.100.0`；三个事件摘要不变。`docs/user-guide/NATIVE-UI.md` 的 G5 限缩注记同步为 `prism-v1`（STEP-0716 / ADR-0019）。令牌版本关系与重冻结授权记录在 [ADR-0019](../adr/ADR-0019-prism-v1-token-set.md)。

## 5. 残余限制

- **帧哈希为证据主机局部**：帧由 DirectWrite 字形栅格化产生，仅在冻结主机（本机 `sun-office`，Windows 10.0.26200，`1.100.0-x86_64-pc-windows-gnu`）上可比；更换 Windows 构建/栅格化环境须重新登记证据主机（ADR-0018 §3 / ADR-0019 §4）。布局/命中语料为平台中立纯计算，任意主机可比。
- **证据主机从 CI 迁回本机（本次 tower 裁决接受，须登记）**：2026-11-20 冻结（STEP-0678，owner 批准的 option B）把 `controls` 钉在 CI `windows-2025` 主机并接受本机不一致（本机 `a797c72f…`）。本轮把四个值都重冻到本机。这是本次 tower 裁决接受的证据主机变更（ADR-0019 status「Accepted by tower sign-off (delegated from owner 2026-12-14 direction), pending owner ratification」）。**CI `windows-2025` 下次运行时必须重新冻结并登记其自有值，否则 `tools/run-ci.ps1` 会红**——本机值与 CI 值的字距栅格化差异是既有事实（`a797c72f` vs `1ec38463`），不因本机重冻消失。
- **runner G5 证据已同步重冻**：`runner/sico-runner/tests/ui_frame_determinism.rs` 的场景文本、`TEXT2_LEN` 与 `FROZEN_TEXT_DIGEST` 已按 §2.3 更新并在 runner workspace（msvc 工具链）实测通过；该文件是 `tools/verify.ps1 -Scope ui` 与 `tools/run-ci.ps1` runner 套件的组成部分，本步修复了它在 `prism-v1` 下的红灯。
- **`frame_digest` 进程退出码 2170**：该 example 在打印四场景摘要并写出全部 BGRA 后，进程 teardown 返回非零退出码（无 panic/错误输出）。实测此现象在**旧版** example（未写 BGRA）同样存在，属既有进程结束期行为，非本步回归；四场景摘要与 `.bgra` 文件均正确，跨进程一致性成立。cargo 因此报 `process didn't exit successfully`，但摘要与文件有效。
- **真实窗口测试默认忽略**：`real_window_smoke_close_present_quit`（event_corpus）与 `windowed::tests::real_window_lifecycle_via_windowed_backend`（lib，经 `#[ignore]` 标注）为 `ignored`，需交互式 Windows 会话 + `--ignored` 运行；本步未运行（令牌重冻结不涉窗口壳）。
- **布局场景文本与帧场景文本不一致**：`layout.rs::corpus` 的 `text` 场景第二段仍为 `Fluent-subset renderer`（本步不改 `layout.rs`），帧场景已为 `Sico Prism renderer`；两者场景形状一致、仅文本不同，布局摘要是令牌的函数，不受影响（`layout_corpus.rs` 头部已改准此说明）。
- **未改 `docs/STATUS.md` / `docs/ROADMAP.md`**，未 push，未 commit 到 `dev`（tower worktree 分支）。

## 6. 未做与诚实判读

- 本步**不构成 Prism v1 GO**：组件主/次按钮角色、焦点/禁用/悬停状态、`text` 场景外的参考 PNG 目视审核、格式转换器试点与对比度复核均属后续任务（STEPS.md Task 5–7）。本步只冻结令牌与重冻语料。
- 新增 `color::ACCENT_HOVER`（`#006A70`，与 `ACCENT_BORDER` 同值）为 DESIGN.md 的 `accent-hover` 显式角色别名，当前未被渲染代码使用（主按钮悬停状态属 Task 5），仅载入令牌表。
- 新色板（`WARNING`/`ERROR`/`SUCCESS`/`SURFACE_SUBTLE`）与 `PANEL_RADIUS`/`FOCUS_BORDER_WIDTH` 载入令牌表但尚未被绘制代码消费；状态与焦点绘制属 Task 5。

## 7. 收口数据

- `git diff --check` = OK；`target/prism-v1/` 四个 `.bgra` 为临时产物（不入库）。
- 变更文件：`crates/sico-ui-renderer-d2d/src/tokens.rs`、`crates/sico-ui-renderer-d2d/src/lib.rs`、`crates/sico-ui-renderer-d2d/Cargo.toml`、`crates/sico-ui-renderer-d2d/examples/frame_digest.rs`、`crates/sico-ui-renderer-d2d/tests/frame_corpus.rs`、`crates/sico-ui-renderer-d2d/tests/layout_corpus.rs`、`runner/sico-runner/tests/ui_frame_determinism.rs`、`docs/evidence/m24/ui-frame-corpus.json`、`docs/evidence/m24/ui-event-corpus.json`、`docs/user-guide/NATIVE-UI.md`、`docs/adr/ADR-0019-prism-v1-token-set.md`、`docs/steps/STEP-0716-prism-v1-tokens-refreeze.md`。
