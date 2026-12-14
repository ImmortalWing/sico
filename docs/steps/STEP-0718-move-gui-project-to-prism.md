# STEP-0718 — 外部 GUI 项目（转换器参考应用）迁出语言仓库至 Sico Prism

日期：2026-12-14。承接 owner 指令「将语言项目的相关外部GUI功能移至新项目，里程碑和步骤编号可重新排列」，落实 2026-11-19 治理政策（GUI 转换器属外部应用项目 `PRJ-0001`，不占 M/STEP 共享序列）：把转换器参考应用整体移入兄弟仓库 **Sico Prism**，并使跨仓库路径耦合**显式且大声失败**。

## 1. 移动（sico 不再持有应用副本）

转换器参考应用（原 `案例项目/gui-converter/`，PRJ-0001）已**逐字节**迁至：

```
D:/SorftWare/Sico Prism/apps/converter/
├── converter.sico      # 应用源码（sico:script/ui@1 clean-room consumer）
├── pkgs/image_codec.sapp
├── sico-lock.json
└── README.md
```

`案例项目/gui-converter/` 在本仓库**降级为指针 README**，不再保留 `converter.sico`、`pkgs/`、`sico-lock.json` 副本。迁移后源/目的校验：4 个文件的 SHA-256 逐字节一致（`converter.sico` `d07e68b5…`、`pkgs/image_codec.sapp` `9ba7c2f0…`、`sico-lock.json` `7368badc…`、`README.md` `b1779a4b…`）。

## 2. 路径契约（显式 + 大声失败）

`SICO_PRISM_APP_DIR` 是唯一解析开关，优先级如下：

1. 设置 `SICO_PRISM_APP_DIR` 时：使用该值；
2. 未设置时：回退到仓库根旁的兄弟路径 `../Sico Prism/apps/converter`；
3. 目录缺失/非目录：**panic（大声失败）**，消息指名缺失路径并说明「需要 Sico Prism 兄弟仓库」（可设置 `SICO_PRISM_APP_DIR` 指向 Prism `apps/converter`），**绝不静默跳过、绝不传假通过**。

消费方（两个）：

| 消费方 | 用途 |
|---|---|
| `runner/sico-runner/tests/g6_converter_pilot.rs` | 端到端证据测试。`converter.sico`、`pkgs/image_codec.sapp`、`sico-lock.json` 均改为**运行时**从解析目录读取（原 `include_str!`/`include_bytes!` 编译期嵌入已删除） |
| `crates/sico-cli/tests/generate_pilot_packages.rs` | `generate_image_codec_package` 包再生成器，写入 `pkgs/image_codec.sapp` 与 `sico-lock.json` |

`tools/verify.ps1` 的 `ui` 与 `runner` 两个 scope 都导出 `SICO_PRISM_APP_DIR`：经 `git rev-parse --git-common-dir` 定位**主检出**根（而非当前 worktree 根）再拼 `../Sico Prism/apps/converter`，故在 git worktree 里也解析正确；`g6_converter_pilot` 保持在 ui 范围且**不引入 ENV_LIMIT 降级**。

## 3. 为什么不复制

应用源码、包二进制与锁文件只维护一份，真源在 Sico Prism 仓库。sico 仓库是语言核心（编译器、runner、`sico:script/ui@1` 原生 UI 运行时、Direct2D 渲染器、图像引擎）；参考应用是 Prism 项目（GUI 项目、Prism 设计系统、参考 PNG、验收）的一部分。保留两份副本会双源漂移，破坏 `clean-room-consumer` 证据的可追溯性。

## 4. 残余耦合（如实登记）

sico 的 `g6_converter_pilot` 端到端测试与 `generate_image_codec_package` 再生成器**仍需兄弟 Sico Prism 检出**才能运行——这是唯一残留耦合。缺失时测试/再生成器大声失败（§2 第 3 条）。这是刻意保留的执行性耦合（测试必须消费真实应用），不是静默依赖；`docs/plans/M24-vision-closure-gui-application-pilot.md` §8.4.1 记录所有权切分与耦合。

## 5. 验证

- 迁移后 `g6_converter_pilot` 在应用位于 Prism 路径时全绿（13 条，MSVC 工具链 `1.100.0-x86_64-pc-windows-msvc`，本机 gnu 工具链缺 `dlltool.exe`）。
- 大声失败路径：`SICO_PRISM_APP_DIR` 指向不存在路径时测试失败，消息指名路径。
- `cargo test -p sico-cli --offline` 覆盖 `generate_pilot_packages`（`--ignored` 再生成器为显式夹具生成器，不在默认套件）。
- `git diff --check` 净；`git log --name-only dev..HEAD` 无 `.tmp/` 产物。

## 6. 诚实边界

- 本步是**移动与耦合显式化**，不翻任何 M24 门；M24 GUI-pilot 退出证据（`clean-room-consumer` 转换器运行与 §8.5 fail-closed 语料）自本步起由 Prism 项目持有。
- 本仓库 `docs/plans/M24-vision-closure-gui-application-pilot.md` 仅新增 §8.4.1 记录切分，未改 §3 门编号、证据分级或能力契约。
- 转换器 README 中「语言核心依赖 RFC-0057」一行指历史登记（RFC-0057 已于 2026-11-20 由 owner 裁 withdrawn 回退），应用源码实际走 I64 视图手工组装（STEP-0635 §3.1），迁移时逐字节保留、未改语义。

## 7. 复审修正（review-m5b r1，2026-12-14）

- **worktree 安全解析（medium）**：`tools/verify.ps1` 原用 `$repoRoot`（当前检出根）拼 `../Sico Prism/apps/converter`，在 git worktree（如 `.tower/worktrees/wt-N`）里会指到 `…/worktrees/Sico Prism/…` 而失败；`-Scope runner` 还完全不导出该变量却也会跑 `g6_converter_pilot`。改为经 `git rev-parse --git-common-dir` 定位**主检出**根（再 `git -C … --show-toplevel`）拼接，且 **`ui` 与 `runner` 两个 scope 都导出** `SICO_PRISM_APP_DIR`；测试侧的响亮 panic 保留为兜底。
- **文档 fallback 字面量（low）**：指针 README 与本文 §2 原写 `../../Sico Prism/apps/converter`（多一级），改为仓库根旁的兄弟目录 `../Sico Prism/apps/converter`；代码侧（`g6_converter_pilot.rs` / `generate_pilot_packages.rs` 相对 `CARGO_MANIFEST_DIR` 的 `../../../`）原本正确、未改。
- **M24 计划 §8.4.1 位置与措辞（low）**：原先插在 §8.4 的治理说明与其工作包正文之间，导致 §8.4 正文读起来像 §8.4.1；已移到 §8.4 表格与条目之后、§8.5 之前。措辞改为「应用与验收**所有权**归 Prism」，并点名 sico 保留的执行 harness（`g6_converter_pilot.rs`）与证据记录（`docs/evidence/m24/g6-converter-pilot.json`）；不宣称证据记录本身迁出。
- **生成器标签（trivial）**：`generate_pilot_packages.rs` 的 `#[ignore]` 文案改为 `refreshes Sico Prism apps/converter artifacts`（原写已删除的 `案例项目/gui-converter`）。
- **悬空引用（follow-up）**：`docs/evidence/m24/g6-converter-pilot.json` 的 `path`/`source`/`lock`/`sapp` 四个值改指 `D:/SorftWare/Sico Prism/apps/converter/…` 并加 `path-contract` 字段；`examples/desktop/UI-GALLERY.md` 的参考链接改指 Prism（`examples/desktop/` 起三级上溯到 `D:/SorftWare`，即 `../../../Sico Prism/apps/converter/converter.sico`，已在主检出实测可解析）；`案例项目/README.md` 把 `gui-converter/` 由「活跃项目」改为指针说明并删除从未存在的 `gui-format-converter/README.md` 引用。Prism 侧同步修正 `STEPS.md:50,460` 与 `apps/converter/README.md` 的 `../../docs/…` 链接（改指 `../../../sico/docs/…`），仅改工作树、不在 Prism 提交。
