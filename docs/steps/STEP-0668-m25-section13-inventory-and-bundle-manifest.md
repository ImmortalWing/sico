# STEP-0668: M25 §13 bullet-level inventory and v1.0 bundle composition manifest

> - status: **complete（盘点片；纯测量 + 只读证据映射，零生产代码改动；未 commit/push、未翻任何门）**
> - phase: M25 release v1.0（[M25 计划 §7 kickoff](../plans/M25-release-v1-completion.md) 要求的第一个 STEP）
> - date: 2026-11-29
> - author: autonomous-agent
> - inputs: [`AGENT_GOAL.md`](../../AGENT_GOAL.md) §13、[`STEP-0170`](./STEP-0170-m20-exit-audit.md)（上一版 §13 审计表）、[`M25 计划`](../plans/M25-release-v1-completion.md) §2/§3/§7、[`tools/install-windows.ps1`](../../tools/install-windows.ps1)、[`tests/language-matrix/application-profile-v0.json`](../../tests/language-matrix/application-profile-v0.json)
> - parallel track: M22 自举轨由另一代理推进（本步**不触碰** `selfhost/`、M22 步骤文档与 M22 门）

## 1. Objective

按 [`M25 计划 §7`](../plans/M25-release-v1-completion.md) 的 kickoff 要求，在任何发布工程动工**之前**完成三件事：

1. 把 [`AGENT_GOAL.md §13`](../../AGENT_GOAL.md) 的项目完成标准从 STEP-0170 的 **8 行领域级表**降到 **29 条 bullet 级**，逐条给证据链接或具名缺失门；
2. 冻结 **v1.0 bundle 组成清单**（可从安装器实测推出，而非声明）；
3. 实测 X6「一命令回归」在本机**是否可执行**，并把阻塞项精确化到可裁决粒度。

本步是**测量 + 映射**，不是实现：不修改任何 crate、不新增 RFC/ADR、不改七门、不调限额。

## 2. Context and evidence

### 2.1 为什么 STEP-0170 的表不够用

[`STEP-0170`](./STEP-0170-m20-exit-audit.md) 的 §13 表是 **8 行领域级**（语言与规范 / 工具链 / Runtime / 平台 / AI 工作流 / 生态 / 审计 + 总体）。[`AGENT_GOAL.md §13`](../../AGENT_GOAL.md) 实际列出 **29 条独立要求**（语言 4 + 工具链 4 + Runtime 3 + 平台 3 + AI 4 + 生态 5 + 审计 6）。领域级聚合会把「4 条里 1 条绿」读成「GO」，正是 [`M25 计划 §5`](../plans/M25-release-v1-completion.md) 警告的「§13 refresh can surface evidence gaps late」。

### 2.2 与 M22 的边界

2026-11-28 修订已把 M22 从 M25 发布阻塞链解耦（[`ROADMAP`](../ROADMAP.md) M22 段）。本步因此**不**把 M22 自举状态读作发布阻塞；但按 [`M25 计划 §2`](../plans/M25-release-v1-completion.md) 第 3 条，M22 双实现行须显式登记为「S7 GO 或 R3 止损 NO-GO」，且**不得描述为自举 GO**。当前登记 = 止损 NO-GO。

## 3. Scope

- **In**：§13 29 条 bullet 的证据映射；v1.0 bundle 组成清单；X6 可执行性实测与环境阻塞精确化。
- **Out**：不修 `selfhost/`（M22 代理独占）；不取 M22 共享 STEP 号（本片 = **STEP-0668**，最新已用 0667）；不改任何门；不 commit/push；不安装工具链（见 §9 需 owner 裁决）。

## 4. §13 逐项审计（29 条 bullet）

判定词汇：`GO` / `部分` / `NO-GO` / `外部门控`。

### 4.1 语言与规范（4 条）

| # | 要求 | 判定 | 证据 / 具名缺口 |
|---|---|---|---|
| 1 | 语法/语义/类型/错误/效果/能力/资源/异步/模块/版本规范稳定状态 | **部分** | `RFC-0001/0002/0004/0006/0008/0010/0013/0022/0039` accepted（[`docs/rfc/README.md`](../rfc/README.md)）；**缺口**：`SEMANTICS.md` 仍标「M0 核心语义草案」（实测 58 处「草案」字样）、[`RFC-0003`](../rfc/RFC-0003-numeric-representation-v0.md) 仍 `proposed` |
| 2 | 所有正式规则有正反例和诊断 | **部分** | `semantic-cases/manifest.json` 58 cases（25 valid / 33 invalid）；[`diagnostics/catalog.json`](../../diagnostics/catalog.json) 49 码；[`STEP-0489`](./STEP-0489-m23-diagnostics-catalog-full-extension.md) 对实现态 8 条 `sico check --json` 实测 **8/8 逐字节一致**；**缺口**：`E8xxx` 保留分区与 E1014–E1016 登记边界内规则无 case，33 条设计态 P0 靠 map 而非实跑 |
| 3 | 规范与编译器行为一致 | **部分** | 唯一已实跑的规范↔编译器对拍轴 = 诊断目录 8 条（STEP-0489）；**缺口**：无覆盖 `SEMANTICS.md` 全条目的校验器；[`STEP-0170`](./STEP-0170-m20-exit-audit.md) gate 1「规范文档同步待 v1 冻结」 |
| 4 | 候选语法有数据驱动结论和迁移历史 | **部分** | `syntax-candidates/METRICS.md` + `metrics-v1.json`（A0/B/C 三套 54 例）；[`RFC-0005`](../rfc/RFC-0005-labeled-block-syntax-baseline.md)/[`RFC-0033`](../rfc/RFC-0033-top-level-script-syntax-decision.md) accepted；**缺口**：迁移历史文档缺失——[`M25 计划 §3.2`](../plans/M25-release-v1-completion.md) 要求 batch 1–4 迁移说明，实测 `RFC-0044`/`RFC-0046` 内 grep「迁移/migration」**零命中** |

**A 组小结：GO 0 / 部分 4。** 四条缺口的收口门同一条 = M25 §3.2「语言 v1 冻结」，**未发现任何证据表明该门已满足**。

### 4.2 工具链（4 条）

| # | 要求 | 判定 | 证据 / 具名缺口 |
|---|---|---|---|
| 5 | check/fmt/build/run/test/inspect 可执行 | **GO** | [`crates/sico-cli/src/lib.rs:73-85`](../../crates/sico-cli/src/lib.rs) 子命令分发；`inspect` 属 `sico-app`（[sico-app-cli/src/lib.rs:65](../../crates/sico-app-cli/src/lib.rs)）；**命名差异**：`fmt` 实为 `format` |
| 6 | 解析/类型/诊断/IR/后端测试完整 | **GO** | 54 个集成测试文件 + 232 处 `#[test]`；`sico-ir/tests/` 与 `sico-codegen-wasm/tests/` 齐；**缺口**：测试按里程碑组织，非按 `SEMANTICS.md` 条款索引 |
| 7 | 稳定生成 Component 和 WIT | **GO** | [`docs/reports/deterministic-core-wasm-backend-v0.md`](../reports/deterministic-core-wasm-backend-v0.md) `STEP_0033_OK deterministic=byte-identical validator=wasmparser-0.253`；M3 审计 2,048 scalar sources 重复 byte-equal；`wit/` 6 个边界；**缺口**：arbitrary `Int`/Decimal 仍非通用 compiler representation（RFC-0003 未 accepted） |
| 8 | 构建确定且版本信息可检查 | **GO** | [`STEP-0168`](./STEP-0168-m19-execution-audit.md) gate 2 两个独立 `SICO_CACHE_DIR` × 2 源 → byte-identical；[`tools/reproducible-build-rehearsal.ps1`](../../tools/reproducible-build-rehearsal.ps1) 可重跑；`sico --version`（[sico-cli/src/lib.rs:89](../../crates/sico-cli/src/lib.rs)）；**缺口**：`target/evidence/m19/` 未入库（gitignored），证据只以 STEP + 脚本存在 |

**B 组小结：GO 4 / 部分 0。**

### 4.3 Runtime 与应用包（3 条）

| # | 要求 | 判定 | 证据 / 具名缺口 |
|---|---|---|---|
| 9 | `.sapp` 格式/manifest/资源/签名/验证完整 | **GO** | [`RFC-0015`](../rfc/RFC-0015-sapp-package-format-v0.md) `accepted`、[`RFC-0016`](../rfc/RFC-0016-development-signing-trust-v0.md) `accepted`、[`ADR-0006`](../adr/ADR-0006-ecosystem-release-trust-boundary-v0.md) `accepted`（本步实测三文件 status 行） |
| 10 | Runtime 安全加载/授权/限额/隔离/故障报告测试 | **部分** | M15 GO（7/7，[`STEP-0158`](./STEP-0158-m15-exit-audit.md)/0162）、M16 GO（[`STEP-0159`](./STEP-0159-m16-exit-audit.md) Windows GDI `PrintWindow`+`SendInput` 真实闭环）；`docs/evidence/m15`、`m16` 存在；**缺口**：M24 门 4 余「预算运行期强制+取消」未闭合 |
| 11 | 文件/网络/存储/时钟/最小 UI 能力可用 | **部分** | 文件与 UI 有实证（M24 §8.6.1 Fluent-subset Direct2D 渲染器 + 冻结 token 表 + 确定性帧语料，`validate-step-0156` 实测 UI corpus **8/8 OK**）；**缺口**：M24 overall 本机仍 NO-GO（`#3 JPEG` 与门 1 加速器为具名外部门） |

### 4.4 平台（3 条）

| # | 要求 | 判定 | 证据 / 具名缺口 |
|---|---|---|---|
| 12 | Desktop Host 在声明 Windows/macOS/Linux 版本通过行为测试 | **外部门控** | Windows ✓（M5/M16 真实路径证据）；macOS/Linux = owner 供给 runner（[`ROADMAP`](../ROADMAP.md) phase context）；contract-verified-only 规则仍适用 |
| 13 | Android Host 生命周期/权限/输入/一致性 | **外部门控** | M6 顺延；需授权 SDK/NDK + 设备（M20 gate 3 已登记） |
| 14 | 同一 `.sapp` 跨平台运行无需重编译 | **外部门控** | 依赖 12/13 的 runner；无 runner 处不得声称运行时支持 |

### 4.5 AI 工作流（4 条）

| # | 要求 | 判定 | 证据 / 具名缺口 |
|---|---|---|---|
| 15 | outline/describe/slice/impact/flow 协议稳定 | **GO** | `crates/sico-index/tests/semantic_bench.rs` 对 5 个 operation 逐一断言 `sico.semantic-response.v0`；[`RFC-0002`](../rfc/RFC-0002-semantic-index-query-v0.md) accepted 起未变；`validate-semantic-query.ps1` 绿（10 modules / 5 operations / 8 fixtures） |
| 16 | 诊断短小、结构化、稳定编号 | **GO** | `diagnostics/catalog.json` schema `sico.diagnostic-catalog.v0` 分区命名；[`RFC-0001`](../rfc/RFC-0001-diagnostics-protocol-v0.md) accepted；**例外**：`E8xxx` 保留分区与 E1014–E1016 |
| 17 | AI 生成/理解/修复/影响分析可复现基准 | **GO** | 离线 harness `validate-ai-eval.ps1`（96 tasks）+ scorer 可复现；live-model [`STEP-0128`](./STEP-0128-live-model-evaluation.md)：DeepSeek `deepseek-chat` 96×30=**2880 calls**、temperature 0、**0.909544**（2245/2880）、USD 0.7791/cap 10、零 429 |
| 18 | 达到项目正式质量门槛 | **GO（附具名残余）** | [`ADR-0012`](../adr/ADR-0012-ai-quality-budgets-live-model.md) floor overall≥0.880 / repair≥0.800 / understanding≥0.950；target overall≥0.900；实测 0.909544 **≥ 0.900**；**残余**：B-repair 0.833 < target 0.850（owner 已接受为 tracked）；language-v1 表面 live-model 重测 = owner 凭据外部门 |

### 4.6 生态与交付（5 条）

| # | 要求 | 判定 | 证据 / 具名缺口 |
|---|---|---|---|
| 19 | 标准库/SDK/包发布/签名/更新/兼容策略可用 | **GO** | M19 registry 演练绿（[`STEP-0168`](./STEP-0168-m19-execution-audit.md)）；M21 stdlib 包经 registry 消费证据绿（STEP-0174/0177）；[`tools/package-registry-origin.ps1`](../../tools/package-registry-origin.ps1) 可重跑 |
| 20 | 覆盖 CLI/数据/服务/Component/跨平台 UI 的真实应用 | **部分** | `pilots/` 7 项实测（`api-agent`、`log-analyzer`、`stream-sum`、`tetris-vision`、`third-party-component`、`web-log-viewer`、`README.md`）；`examples/` 15 项；**缺口**：跨平台 UI 腿待 M24 原生 UI 库机制 GO |
| 21 | 至少一次外部开发者/第三方 Component 试点 | **外部门控** | `pilots/third-party-component` 是**净室**工作流 ≠ 外部采用（AGENTS.md §6 明确）；真实外部试点 = owner 门控 |
| 22 | 安全/性能/兼容/发布/迁移/运维文档齐全 | **部分** | [`docs/user-guide/`](../user-guide/README.md) 12 篇实测（INSTALLATION/CLI/BUILD-RUN/LIMITATIONS/PACKAGES-AND-TRUST/TROUBLESHOOTING…）；**缺口**：迁移说明无独立制品（同 bullet 4） |
| 23 | CI/发布产物/安装说明可复现 | **部分** | [`tools/run-ci.ps1`](../../tools/run-ci.ps1) 实测 **15 个 `Invoke-Step`**；**缺口**：见 §5 环境阻塞——全新主机按 AGENTS.md §8 标准命令**跑不起来** |

### 4.7 审计（6 条）

| # | 要求 | 判定 | 证据 / 具名缺口 |
|---|---|---|---|
| 24 | `STATUS.md` 与真实状态一致 | **部分** | 现行 STATUS current-step = STEP-0662、门状态与 [`M22 计划`](../plans/M22-compiler-self-host.md) 一致；**缺口**：本步实测发现 STATUS 未登记 §5 的两项主机环境阻塞 |
| 25 | `ROADMAP.md` 阶段退出条件均有证据链接 | **GO** | `validate-step-0124.ps1` 实测 `STEP_0124_OK milestones=M14-M26 steps=unreserved`（12 层） |
| 26 | 非平凡步骤有完整步骤文档 | **部分** | `docs/steps/*.md` 实测 **573** 个文件；**缺口**：README 索引历史欠账（[`STEP-0570`](./STEP-0570-m22-step-registry-backfill.md) 实测曾 117 个未登记文件），本步**未**重新跑目录差集 ⇒ 覆盖度待核 |
| 27 | 关键决定有 ADR/RFC | **部分** | ADR 到 0019、RFC 到 0058；**缺口**：[`ADR-0018`](../adr/ADR-0018-native-renderer-fluent-subset-v0.md) **两线状态登记不一致**（`dev` 线按 owner 指令 accepted；`m22-w2` 线登记 proposed）⇒ 按 AGENTS.md §1 取下界声称，差异留 owner 裁决 |
| 28 | 报告数据可复现 | **GO** | 测量证据落 `docs/evidence/`（实测 `m15`/`m16`/`m18`/`m22`/`m24` 五目录）+ 工具脚本随仓库提交可重跑 |
| 29 | Git 历史可按步骤编号追踪 | **部分** | 编号共享序列纪律存在（STEP-0499 记过让位重编号先例）；**缺口**：`origin/dev` 另有一套 STEP-0279–0283 与本分支源码/编号冲突，不得隐式合并（AGENTS.md §7） |

### 4.8 汇总

| 领域 | GO | 部分 | NO-GO | 外部门控 |
|---|---|---|---|---|
| 语言与规范 | 0 | 4 | 0 | 0 |
| 工具链 | 4 | 0 | 0 | 0 |
| Runtime 与应用包 | 1 | 2 | 0 | 0 |
| 平台 | 0 | 0 | 0 | 3 |
| AI 工作流 | 4 | 0 | 0 | 0 |
| 生态与交付 | 1 | 3 | 0 | 1 |
| 审计 | 2 | 4 | 0 | 0 |
| **合计（29 条）** | **12** | **13** | **0** | **4** |

**关键判读**：`NO-GO = 0` 不代表可发布。13 条「部分」中，**语言与规范 4 条 + 审计 24/26/27/29 共 4 条**的收口门都指向同一件事——M25 §3.2 语言 v1 冻结的**版本化制品**（规范/语料/诊断快照 + 矩阵行一致 + batch 1–4 迁移说明 + 冻结语料 byte-exact 重跑）。这 8 条是 v1.0 release GO 的真实关键路径。

## 5. X6「一命令回归」可执行性实测

按 [`AGENTS.md §8`](../../AGENTS.md) 的标准命令集在本机（Windows 10.0.26300 x64 / Git Bash）逐条实测：

| 步骤 | 命令 | 结果 |
|---|---|---|
| whitespace | `git diff --check` | **exit 0**（仅 `docs/STATUS.md` CRLF 警告，既有） |
| planning contract | `validate-step-0124.ps1` | **OK** `milestones=M14-M26 steps=unreserved`（12 层） |
| cross-host matrix | `validate-step-0156.ps1` | **OK** UI renderer corpus **8/8**；证据等级 `internal-fixture`（明示非 runtime oracle） |
| application-profile matrix | `validate-step-0131.ps1` | **RED** `registry probe failed`（真实 exit 1） |
| fmt | `cargo fmt --all -- --check`（msvc） | **clean**（零 diff） |
| 窄测试 | `cargo test -p sico-format` | **7/7 全绿**（含 `for_and_while_blocks_indent_and_dedent_and_are_idempotent`、`all_b_cases_preserve_ast_shape_and_are_idempotent`） |
| 根 workspace 构建 | `cargo build --workspace --all-targets` | **RED**（见 §5.1） |

### 5.1 阻塞 1：仓库钉的 GNU 工具链损坏

`validate-step-0131.ps1` 设 `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu`，报 `missing manifest in toolchain`。实测 `~/.rustup/toolchains/1.100.0-x86_64-pc-windows-gnu/bin/` **只有 `cargo.exe`，缺 `rustc.exe`**。而默认工具链 `1.100.0-x86_64-pc-windows-msvc` 完好（`cargo 1.100.0 (2026-11-05)`、`rustc 1.100.0 (2026-11-09)` 均正常）。

⇒ 本机**无法**按 AGENTS.md §8 规定跑任何 cargo 步骤。**修复 = 重装工具链，属「安装」，需 owner 授权，本步未执行。**

### 5.2 阻塞 2：未文档化的 `RUSTFLAGS` 硬依赖

改用 msvc 后，根 workspace 仍构建失败，错误集中在依赖内部：

```
error[E0425]: cannot find function `compress` in this scope   (sha2 0.11.0 / 0.10.9)
error[E0432]: unresolved import crate::edwards::EdwardsBasepointTable (curve25519-dalek 5.0.0)
error: could not compile `windows-sys` / `getrandom`
```

**根因（已实测定位）**：`sha2-0.11.0` **无 `build.rs`**，其 `compress` 由 [`src/sha256.rs:1`](C:/Users/64473/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sha2-0.11.0/src/sha256.rs) 的 `cfg_if!` 按 `sha2_backend` cfg 选择分支定义；仓库**没有任何 `build.rs`**（实测 `ls crates/*/build.rs build.rs` 全空），`[.cargo/config.toml](.cargo/config.toml)` 只设 `[target.x86_64-pc-windows-gnu] linker = "rust-lld"`，`RUSTFLAGS` 为空 ⇒ `cfg_if!` **全部分支落空**，`compress` 一个都不定义。

**已验证的修复**：

```
RUSTFLAGS='--cfg sha2_backend="soft"' cargo build --locked --offline -p sico-ecosystem
⇒ Finished dev profile in 33.38s, EXIT=0（sha2 0.11.0 / ed25519-dalek / curve25519 全过）
```

⇒ **这是一个真实的发布可复现性缺口**：全新主机按 AGENTS.md §8 跑标准命令集会失败，而修复所需的 `RUSTFLAGS` 在仓库任何位置都没有记录。这直接对应 §13 bullet 23「CI、发布产物和安装说明可复现」的**部分**判定。

**待补**：加 `sha2_backend` cfg 后，`--all-features` 下 `curve25519-dalek` 的 `avx2` 后端是否仍需另设 cfg，本步尚未验证（见 §9）。

## 6. v1.0 bundle 组成清单（冻结）

来源 = [`tools/install-windows.ps1`](../../tools/install-windows.ps1) 的 `$requiredFiles` 硬校验（缺失即 `throw`），**非声明**。实测：

```powershell
$requiredFiles = @(
    'bin/sico.exe',
    'bin/sico-app.exe',
    'bin/sico-dev.ps1',
    'runtime/wasmtime.exe',
    'LICENSE'
)
```

| 类别 | 条目 | 说明 |
|---|---|---|
| 编译器 CLI | `bin/sico.exe` | 安装时执行 `--version` 校验（[install-windows.ps1:178](../../tools/install-windows.ps1)） |
| 包 CLI | `bin/sico-app.exe` | 持有 `inspect` 子命令 |
| 开发脚本 | `bin/sico-dev.ps1` | 开发期执行编排 |
| Runtime | `runtime/wasmtime.exe` | 安装时执行 `--version` 校验（[install-windows.ps1:182](../../tools/install-windows.ps1)） |
| 许可 | `LICENSE` | 必需 |
| 可选 | `bin/sico-desktop-host.exe` | `.sapp` 文件关联注册（`:131`/`:210`，失败仅 `Write-Warning` 不阻断） |

**已有能力**：安装器实测支持 `uninstall`（`SICO_UNINSTALL_OK scope=$Scope`）与 `.sapp` 关联注册；staging 目录 `.sico-staging-<guid>` + 原子提升；已安装于目标位置时拒绝。

**缺口**：无版本化的 bundle 组成 manifest 文件（上述清单散落在 PS1 内）；无「两次独立构建 byte-identical」的 v1.0 演练记录（[`ADR-0019`](../adr/ADR-0019-rust-compiled-package-core-production-v0.md) 的 package-core 可复现是**核心 `.wasm`** 层，尚未覆盖整个安装 bundle）。

## 7. 支持矩阵底物核实

[`tests/language-matrix/application-profile-v0.json`](../../tests/language-matrix/application-profile-v0.json) 实测：顶层 `schema/step/rfc/updated/profile/matrix/exit-corpus`；`matrix.executable` **34 行**、`matrix.refused` **32 行**。

**关键发现**：executable 列表**已含 `enum-payload-match-option-v0`**，即 **batch 4（RFC-0056）的矩阵行早已落地**（随 [`STEP-0630`](./STEP-0630-g1-enum-payload-match-generalization.md)…[`STEP-0633`](./STEP-0633-language-v1-batch4-closure.md)）。同时确认 batch 1–4 全部在列：`infix-equality-conditions`（batch 1/RFC-0044）、`stdlib-batch-2-byte-text`/`for-loops-iterables`/`error-propagation-question-mark`（batch 2/RFC-0046）、`infix-comparison-conditions`/`let-bound-if-match`（batch 3/RFC-0048+0049）、`enum-payload-match-option-v0`（batch 4/RFC-0056）。

⇒ **修正本片启动前的一处判断**：「支持矩阵无独立制品」不成立——机器可读矩阵存在且**已覆盖到 batch 4**。X2 语言 v1 冻结的真实缺口收窄为三件：① `SEMANTICS.md` 状态草案→冻结；② batch 1–4 **迁移说明**无制品；③ RFC-0003 仍 `proposed`。

## 8. Validation

本步为只读测量 + 文档片，无生产代码改动，故按 AGENTS.md §8「窄范围文档改动不得机械跑全 workspace」的纪律，只跑与本片直接相关的门：

- `git diff --check` → exit 0
- `validate-step-0124.ps1` → OK
- `validate-step-0156.ps1` → OK（UI corpus 8/8）
- `validate-step-0131.ps1` → **RED**（根因见 §5.1，非本片引入）
- `cargo fmt --all -- --check`（msvc）→ clean
- `cargo test -p sico-format` → 7/7
- **未跑**：根 workspace 全量 test、runner workspace test（被 §5.1/§5.2 两项环境阻塞挡在门外）、`validate-module-boundaries.ps1`、独立 CI

## 9. Risks and follow-ups

1. **需 owner 裁决（阻塞 X6 全量回归）**：是否授权重装 `1.100.0-x86_64-pc-windows-gnu` 工具链。本步未执行（AGENTS.md §9 禁未经要求的安装）。
2. **建议落库的修复**：把 `RUSTFLAGS='--cfg sha2_backend="soft"'` 写入 `.cargo/config.toml` 的 `[build] rustflags`，并在 AGENTS.md §8 记录——这是 bullet 23「安装说明可复现」的最小收口。属文档+配置改动，无语言语义影响。
3. **待验证**：`--all-features` 下 `curve25519-dalek` 的 `avx2` 后端是否需第二个 cfg（本步未验证，勿据此声称全 workspace 已可构建）。
4. **本步未做**：`docs/steps/` 目录差集重跑（bullet 26 覆盖度）、bundle 可复现演练（X3）、语言 v1 冻结制品（X2）。
5. **STEP 号碰撞风险**：本步取 0668（最新已用 0667）；M22 轨并行取号，若冲突须按 STEP-0499 先例让位重编号。

## 10. Audit links

- [`M25 计划`](../plans/M25-release-v1-completion.md) §3.1（§13 重发）、§3.2（语言 v1 冻结）、§7（kickoff）
- [`AGENT_GOAL.md §13`](../../AGENT_GOAL.md)
- [`STEP-0170`](./STEP-0170-m20-exit-audit.md)（上一版 §13 审计）
- [`ROADMAP.md`](../ROADMAP.md) M25 段
- [`ADR-0015`](../adr/ADR-0015-compiler-bootstrap-closure-v0.md) 2026-11-28 修正案（M22 解耦依据）
- [`ADR-0019`](../adr/ADR-0019-rust-compiled-package-core-production-v0.md)（package-core 可复现先例）