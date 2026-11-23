# Sico 仓库代理指南

本文件适用于整个仓库，是面向编码代理的简明操作指南；[`AGENT_GOAL.md`](./AGENT_GOAL.md) 仍是长篇产品目标。

## 1. 改代码前必读

1. 先运行 `git status --short`，保留所有既有修改与未跟踪文件。
2. 阅读 [`docs/STATUS.md`](./docs/STATUS.md)、[`docs/ROADMAP.md`](./docs/ROADMAP.md) 相关小节，以及 [`docs/plans/`](./docs/plans/README.md) 下匹配的计划文件。
3. 阅读已接受的 RFC/ADR 与待改子系统的最新 STEP。当更晚的已接受 RFC/ADR 另有裁决时，计划不是实现合同。
4. 检查真实的编译器/Runtime/Host 行为与测试。不得仅凭设计文档或 `sico check` 通过来推断实现支持。

若文档与可执行证据不一致：取更低的支持声称，登记差异，并在同一次范围内修复权威文档。

## 2. 当前路线图边界

> **治理政策（owner 指令 2026-11-19）：里程碑只记录和推进语言核心；应用/外部项目（GUI 格式转换器、M26 PDF 工具、Three.js 类似功能、vision 应用包等）使用独立编号（`sico案例程序/<name>/` + `PRJ-xxxx`，仓库外），不占 M/STEP 共享序列。** 核心 = M0–M13 语言基础、M14 语言接受 oracle、M15/M16 宿主能力机制、M22 编译器自举、M23 language v1 第三批、M24 原生 UI 库机制、M25 release v1.0；外部 = M17 vision 包、M18/M24 GUI 格式转换器、M26 PDF 工具 + GUI、Three.js 类似功能。本条取代 DIRECTION.md §2 的 2026-09-22（STEP-0258 GUI 转换器入里程碑）与 2026-09-24（STEP-0263 M26 PDF 入里程碑）中「应用层作为里程碑」部分；M25 发布门改为只依赖语言核心（M22 自举 + M23 语言批 + M24 原生 UI 库机制），不再依赖 GUI 转换器 GO。

- M0–M13 全部完成：M12 于 STEP-0127（2026-09-05）获得完整 GO（10/10 门，Windows x64 与 Linux x64 原生运行时证据）；M13 已收口（STEP-0123 出口审计；STEP-0128 权威 live-model 评测 0.9095，DeepSeek deepseek-chat，2880 次真实调用、$0.78，达标 ADR-0012；既定缺口 B-repair 0.833 已登记跟踪）。
- M14 GO（STEP-0141 出口审计）：应用 profile 无未声明 check/build/run 缺口；门 7 记 blocked-external-evidence。
- M15 GO（7/7，STEP-0158/0162）。
- M16 GO（7/7，STEP-0159，Windows 真实路径 GDI PrintWindow + SendInput 闭环实证）。
- M17 NO-GO：门 1 GO（STEP-0166），门 2/4 待 M24。
- M18 GO 4/5（STEP-0164/0165）：组合项 4 按 STEP-0258 重定为 GUI 格式转换器，待 M24。
- M19 GO（部分）；M20 NO-GO（部分）；M21 GO。
- M22 编译器自举轨进行中 / 出口 NO-GO：主动线 `codex/m22-w2` 已于 2026-11-06 并入 `dev`（merge commit `7bcdc35`）；R0 已收口（owner 审计 2026-10-24）、W3-a 已闭环（STEP-0626）；门 1/5/6 GO、门 2 PARTIAL、门 3 NO-GO、门 4/7 不沿用 GO。逐步执行状态与燃料墙判读**只以 [`docs/STATUS.md`](./docs/STATUS.md) 与 [`M22 计划`](./docs/plans/M22-compiler-self-host.md) 为准**（摘要见 §10.1.4 执行脉络表），本文件不复制每步易变的数字。
- M23 language v1 第三批：项 1/2 已落地（RFC-0048/RFC-0049，STEP-0328/0329），出口审计项 1 GO / 项 2 GO / 项 3 deferred-external / 项 4 closed（[M23 审计](./docs/reports/m23-exit-audit-2026-09-30.md)）；项 3 的 owner 凭据语料复测未关闭，不得读作 M23 整体 GO。
- M24 vision closure + GUI 格式转换器（含 Sico 原生 UI 库工作流）：实现切片 STEP-0330~0338 已落（合同复裁、#2 PNG、`#5 ui@1` 绑定+默认拒绝授权、出口审计、门 4 provenance schema、门 3 roster 三包全绿、**§8.6.1 Fluent-subset Direct2D 渲染器 + 冻结 token 表 + 确定性帧语料**；实施细节——完整 `windows` crate 钉 0.52 走预编译 import lib、DIB 须 `BITMAPV5HEADER`+`BI_BITFIELDS`+BGRA mask、像素格式须 `B8G8R8A8_UNORM`+`PREMULTIPLIED`——见 [STEP-0338](./docs/steps/STEP-0338-m24-native-ui-fluent-d2d-renderer.md)）。**但仍只是渲染器核心：OS 窗口壳/事件泵/runner 接线未做 ⇒ 无 guest 可见 UI 能力，无任何 §3 门翻转**；M24 overall 本机仍 NO-GO（#3 JPEG 与门 1 加速器为具名外部门，门 4 余「预算运行期强制+取消」）。**ADR-0018 状态两线登记不一致**（dev 线 STEP-0323 按 owner 指令裁决 accepted；m22-w2 线登记「仍为 proposed」）——按 §1 取下界声称（不当已接受），差异留 owner 裁决。
- M25 release v1.0 完成审计、M26 PDF 文档处理（排在 M25 后）：仅有计划与 owner 指令登记（2026-09-17/22/24；RFC-0053/0054 已按 STEP-0323 指令裁决 accepted），无实现 STEP 号。

任何阶段的实现开工与完成声明，都不得早于其入口门槛被证据满足之时；合同或语料准备可以先期提出，但不得包装为特性支持。M12 的 "Automation SDK" 仅指安全的 HTTP/API 自动化，不含屏幕、窗口或输入自动化。

## 3. 里程碑与证据纪律

- 非平凡实现工作需要唯一 STEP、可复现验证器、证据，以及同步更新的 STATUS/ROADMAP/计划。
- 语言或 WIT 合同在实现前须经 RFC 冻结；跨组件/跨平台架构在实现前须经 ADR 冻结。
- 不得仅为让路线图「看起来有排期」而预分配未来 STEP；只在入口门满足且工作有有界出口测试时分配。
- 里程碑仅在每道出口门都有证据与明确 GO/NO-GO 审计时才算完成。
- 证据标签保持区分：`internal-fixture`、`clean-room-consumer`、`external-pilot`、`production` 不可互换。
- 只有在真实执行过的原生或浏览器 runner 上才可声称运行时/平台支持；合同测试只是 `contract-verified`，不是运行时支持。
- 离线或合成 AI 评测不是 live-model 结果。每项 live-model 声称须记录模型、版本、提示词、语料、token/成本预算与原始运行证据。

## 4. 架构边界

- `sico` 拥有源码检查、格式化、大纲与编译；不得拥有应用信任、Host 策略或平台实现。
- `sico-app` 拥有包/开发执行编排，不得静默重释源码语义。
- 编译器 crate 可发射类型化 IR、Component、绑定与调试身份；不得依赖 runner、TLS、DNS、凭据、DAP 或平台适配器。
- Runtime/runner 拥有 Store 生命周期、限额、调度、取消与类型化执行结果。
- Host provider 拥有存储、HTTP、UI、采集、输入、模型加速等外部效应；授权显式、最小权限、版本化、默认拒绝。
- 标准库 helper 只可收窄或组合授权，绝不可放宽或绕过底层 provider。
- 原生 FFI 属于最小的隔离 adapter/provider crate；编译器与共享安全核心不得含平台特定 unsafe 代码。

M16 已交付（GO），但能力边界仍然有效：capture 与 input 是分离授权，均不隐含全桌面访问、剪贴板、凭据、进程控制或键盘访问；必需闭环保持 `observe -> plan -> preview -> execute one action -> verify or stop`。

M17 方面：图像/CV/模型特性属于版本化包或 provider，不属于核心语言语法。确定性视觉为默认，能解决任务即用；模型推理必须显式、有预算且绑定出处。

## 5. 源码/后端诚实性

Sico 前端接受的构造多于每个可执行 profile 所支持。涉及语言特性的改动：

- 分别验证 `check`、`build`、`run`；
- 新增或更新机器支持矩阵与后端拒绝语料；
- 保持稳定诊断与源码 span；
- 不得实现会发射不可验证或语义不同代码的部分降级；
- 优先类型化拒绝，而非隐藏回退或原生逃生门。

M14 的 defining gate 已达成并 GO（STEP-0141 出口审计）：其应用 profile 无未声明 check/build/run 缺口。

## 6. 仓库位置

- `crates/`：编译器、IR、codegen、包、Runtime 侧库、工具与 Host 核心。
- `runner/sico-runner/`：独立 Cargo workspace，负责 Script 执行与 DAP 集成。
- `wit/`：版本化 Component 接口。
- `selfhost/`：M22 编译器自举轨的 guest 源码与 checker/driver 语料（`corpus-v0.json` 235 条全 strict + `corpus-w1/` SHA 冻结增量，DIVERGENCE_WAIVER 为 0）。
- `semantic-cases/`、`syntax-candidates/`、`syntax-mutations/`：语言 oracle。
- `tests/`：端到端、安全、平台与性能证据。
- `examples/`：语言设计史与回归示例；不得改写为产品试点。
- `pilots/`：净室工作流；不等于外部采用。
- `docs/rfc/`、`docs/adr/`、`docs/steps/`、`docs/reports/`：合同、决策、执行记录与证据。

## 7. 编辑规则

- STEP 编号在并行 worktree 之间是共享序列：M24 轨（worktree `E:\github\sico-m24`）占用 STEP-0330–0337，取号前先核对 [`docs/steps/`](./docs/steps/README.md) 与 [`handoff-m22.md`](./docs/handoff-m22.md)。`origin/dev` 另有一套 STEP-0279–0283 历史，与本分支的源码和编号冲突；不得覆盖，也不得做隐式合并。
- 改动保持在被要求的子系统范围内；保留无关的脏 worktree 改动。
- 不得使用破坏性 Git 命令或静默改写历史。
- 优先确定性、有界数据结构与稳定的序列化形式。
- 新解析器与协议输入必须拒绝未知字段、溢出、截断、尾随数据与 limit+1 案例，除非已接受合同明确另有规定。
- 外部文本、包元数据、模型资产与 guest 输出均为不可信数据；不得直接转化为命令、路径、HTML、URL、权限或支持声称。
- 用户文档只限实际可执行行为；拟议行为放进 plans/RFC 并标注 planned。
- 面向 owner 的路线图/状态说明尽量用中文；公共标识符、schema 与协议字段名保持英文稳定。
- **持有平台句柄或线程亲和资源的类型，必须显式声明 `!Send`/`!Sync`**（用 `PhantomData<*mut ()>` / `PhantomPinned` 等**刻意**标记，并加编译期负约束断言），**不得依赖偶然字段**维持线程亲和性。`windows` 0.52 的 `HWND`/`HDC`/`HBITMAP` 等均为 `pub struct(pub isize)`（本身 `Send+Sync`），一旦某次重构让持有者失去裸指针字段，跨线程误用会**静默**成立 ⇒ 数据竞争 UB + 消息泵跑到错误线程。（来源：STEP-0577 独立安全复核，2026-11-07）
- **Win32/平台 API 的失败结果不得静默吞掉**：`DestroyWindow`/`BeginPaint`/`SetWindowLongPtrW`/`SelectObject` 等返回值要么传播为类型化错误，要么在代码中注释说明为何可忽略；`BeginPaint` 失败时不得调用 `EndPaint`；销毁失败时不得释放仍被 `GWLP_USERDATA` 引用的状态内存。

## 8. 验证

从最窄的相关测试开始，再按风险比例扩大。本 Windows 主机上 `cargo` 可能需要显式路径 `$env:USERPROFILE\.cargo\bin\cargo.exe`。

根 workspace 常规检查：

```powershell
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-gnu'
$env:SICO_TEST_WASMTIME = & .\tools\ensure-wasmtime.ps1
& $cargo fmt --all -- --check
& $cargo clippy --locked --offline --workspace --all-targets --all-features -- -D warnings
& $cargo test --locked --offline --workspace --all-targets --all-features
.\tools\validate-module-boundaries.ps1
```

runner 是独立 workspace：

```powershell
& $cargo test --locked --offline --manifest-path .\runner\sico-runner\Cargo.toml
```

仅文档的路线图改动至少运行相关验证器与 `git diff --check`。M14–M24 规划合同由以下检查：

```powershell
.\tools\validate-step-0124.ps1
git diff --check
```

当窄范围文档或 fixture 改动不可能影响编译代码时，不得机械地跑全 workspace；记录跑了什么、没跑什么。

## 9. 完成检查单

报告完成前：

- 确认被要求的结果，而不只是尝试过的动作；
- 从干净的命令调用重跑相关验证器；
- 检查 `git status --short`，区分你的文件与既有改动；
- 合同变更时同步更新文档、schema、fixture 与测试；
- 报告确切的测试、平台与证据等级；
- 列出残留阻塞，不得把其转化为暗示成功；
- 未经用户明确要求，不得 commit、push、发布、安装、授予权限或使用外部凭据。

## 10. M22 整改与完整收尾实施计划（2026-10-24 审计）

> **面向代理工作者：** 必需子技能：用 `superpowers:subagent-driven-development`（推荐）或 `superpowers:executing-plans` 逐任务执行本计划。步骤使用 checkbox 语法跟踪。本节只登记计划，不代表任何剩余项已经完成。

**目标：** 先修复 STEP-0535 的证据与覆盖口径，再按既有 S5-W2 → W7 阶梯完成 M22 的冻结语料、自举固定点、`.sapp` 信任链和七门出口审计。

**架构：** 保留 Rust 前端、IR verifier 和后端为永久 oracle；guest 只通过生产输出的逐字节差分扩大声明子集。先建立真实 S 站点和畸形 IR 的防伪测试，再扩实现；不把合成 fixture 的成功外推为整族或整文件成功。

**技术栈：** Sico guest、Rust、`sico_ir` canonical JSON、`sico-codegen-wasm`、Wasmtime runner、`wasmparser::Validator`、PowerShell 验证器、GitHub Actions Windows GNU。

**规格：** [`M22 计划 §3.3/§4`](./docs/plans/M22-compiler-self-host.md)、[ADR-0015](./docs/adr/ADR-0015-compiler-bootstrap-closure-v0.md)、[ADR-0016](./docs/adr/ADR-0016-selfhost-soa-compilation-unit-v0.md) 和 [RFC-0011](./docs/rfc/RFC-0011-deterministic-core-wasm-backend-v0.md)。

### 10.1 审计基线与判定（2026-10-24 快照，2026-11-21 已精简）

- 基线证据（STEP-0534 CI / STEP-0535 本机复跑 / 4 合成形状 / 门 1/5 GO、2 PARTIAL、3/6 NO-GO / 畸形 IR fail-closed 缺口）原文见[归档](./docs/reports/m22-agents-addenda-archive.md)；其中红测与 fail-closed 缺口已由 R0 收口、STEP-0605/0609/0626 全部转绿。当前门状态以 [`docs/STATUS.md`](./docs/STATUS.md) 为准：**M22 overall NO-GO**。
- R0–R6 看板残差台账（原 §10.1.1）已移归档：R0 已收口；R1 进行中（B4 绿、519/519 未闭）；R2/R3-b/R4/R5/R6 未闭合；W3-a 已闭环（STEP-0626）。执行顺序以 §10.1.3/§10.1.4 为准。

#### 10.1.2 Owner 决策（2026-10-26）：电池分层
| 层 | 工具 | 何时跑 | 证据效力 |
|---|---|---|---|
| 开发期子集 | `tools/validate-m22-s5-dev.ps1`（fast ≈1 min / probes ≈12 min / firmware ≈28 min） | 每次 guest 改动 | 非出口证据 |
| 出口整轮 | `tools/validate-m22-s5.ps1`（15 拍 ≈2.7 h） | 族收口片 X / 候选 SHA / 门 6、门 7 出口 | 出口证据，缺一不算 |

分层只改节奏、不降判据（族级判据、退出门、证据等级、独立 CI 不变）。**原决策二（下一步 B2）已被 §10.1.4 判据取代**：B2 完成（回绿 4/364）、B3 实测否决；指纹复用规则见 `tools/m22-s5-fingerprint.ps1`。

#### 10.1.3 复审（2026-10-26，STEP-0547）：装配策略优先于形状覆盖 — 摘要
全量复核见 [`m22-review-2026-10-26.md`](./docs/reports/m22-review-2026-10-26.md)：门 2/3 瓶颈 = `codegen.sico` 的 `sico.text.concat` 左折叠装配（O(N²)），非形状覆盖 ⇒ 执行序 P0 尺度预检 → P1 装配重写 → P2 批量复算 → P3–P6。**现状**：P0–P2 已完成（D1 绿；D2 = 结构性，回绿 0/364），P3–P6 未做。常设约束：看板降台账；不新增 per-shape packer；不上调 fuel/内存限额追认；`parser.sico:scalar_ir` 24 站受 runner 8 MiB stdout 上限阻挡（不得直接上调）；ADR-0017 Option A 挂起至 M25 之后。原文与 P0–P6 决策门表见归档。

#### 10.1.4 复审（2026-11-07，主线评审）：B3 已被实证否决；燃料墙改判「发射器层 · 常数主导」；主路径改判

> 依据：STEP-0555 §3.1/§4/§10.6、STEP-0556 §3/§10/§11、STEP-0562、STEP-0567、STEP-0572 §1/§5、STEP-0575 §3.2–3.3/§4.4、2026-11-05/06 STATUS 条目。**本节为 addendum 订正，§10.1.1–§10.1.3 原文保留**。**2026-11-18 两轮精简**：原判定点 4 条与 12 条 STEP-06xx 执行结果原文已逐字移至[归档](./docs/reports/m22-agents-addenda-archive.md)，本节只留当前判定、执行脉络表与 owner 裁决。

- **B3 = 已否决，不应重开**（STEP-0555）：FuelExhausted 331→344、component-equal 36→23，0 回绿 / 13 回退；游标化 fuel 净负、模块索引 ≈0.01% 且 331/335 耗尽站点全在 `parser.sico:scalar_ir`（不调 codegen helper）⇒ 触达不到墙；§10.1.2 决策二与 §10.1.3「B3 为主路径」前提失效。
- **燃料墙**：墙在发射器层、fuel ~ IR²；STEP-0606 归因 = **match-dispatcher 重扫 + `text_concat` 装配**两个具名超线性算子，STEP-0611 钉死热叶 `cgj_value_end`（intrinsic-membership 三级重扫驱动）。
- **口径（历史，2026-11-07）**：组件轴 = 335 exhausted / 32 equal / 24 trap(8 MiB) / 5 refused-guest；W4 parity 剩余 3/150 经 STEP-0600 实测**并非燃料墙**。上列数字已被 STEP-0626 部分翻转（MS-081..084 → equal）⇒ 当前站点轴一律以账本 `LEDGER_CURRENT` 与 STATUS 为准。
- **新主路径（2026-11-07 判定 → 2026-11-08 owner 裁决取代）**：① STEP-0579 已跑：match 密度分账无判别力 ⇒ match 主刀否决；② op 级剖析已落地（STEP-0611，D-A）→ 优化刀落地中（0625 intrinsic mask、0626 W3-a 闭环）；D8 限额上调被 D-B 正式否决（**不得无证据上调**）。

- **执行脉络（2026-11-18 精简）**：上列各 STEP 执行结果的完整原文（含每条「诚实收窄」）已逐字移至 [`docs/reports/m22-agents-addenda-archive.md`](./docs/reports/m22-agents-addenda-archive.md)；逐步权威登记以 [`docs/STATUS.md`](./docs/STATUS.md) 与 [M22 计划](./docs/plans/M22-compiler-self-host.md) 为准，本节不复制每步易变数字（与 §2 口径一致）。下表只留判定级结论：

| 日期 | 片 | 判定级结论 |
|---|---|---|
| 2026-11-07 | STEP-0579 | match 密度分账无判别力（ρ=0.883，尺寸梯度混淆）⇒ **match 主刀否决**；M22 收敛为 op 级剖析 / D8 二选一；附文档治理只读清单 |
| 2026-11-07 | STEP-0606 | 燃料墙归因 = **match-dispatcher 重扫 + `text_concat` 装配**两个具名超线性算子（fuel ~ IR²）⇒ 上调限额买不回站点，杠杆 = 降复杂度 |
| 2026-11-08 | STEP-0611 | op 级归因落地（D-A 授权）：烧点钉死 **`cgj_value_end`**（intrinsic-membership 三级重扫热叶）⇒ 下一刀 = intrinsic 查询族每模块一次预计算 |
| 2026-11-17 | STEP-0623 | variant 路由前导 `let` 物化 ⇒ B4 转绿（逐字节等同）；账本 403→405 外科式重冻结 |
| 2026-11-18 | STEP-0626 | **W3-a 闭环**：`formatter.sico` 与 Rust oracle 逐字节等同（燃料 60.8% 预算，validator pass）；MS-081..084 翻转；附 12 项全仓隐藏缺陷审计（只登记不改码）；**M22 overall 仍 NO-GO** |

- **owner 三项裁决（2026-11-08）**：① **D-A 授权**：op 级燃料剖析 + gcc（进行中，见 STEP-0611 后续）；② **D-B 否决**：不上调 fuel 限额（STEP-0600/0606 实证：上调买不回站点，杠杆在降低 match 重扫与 `text_concat` 装配复杂度）；③ **D-C 解除暂停**：2026-10-30 的 M22 暂停解除，热文件可开特征实现片（仍守 §10.2 单写入方纪律）。主路径 = op 级剖析 → 优化刀，不走 B3、不走限额上调。原文全文见[归档](./docs/reports/m22-agents-addenda-archive.md)。门状态不变：M22 overall 仍 NO-GO。

- **仍属 owner 待裁（2026-11-08 更新：其中 D-A/D-B/D-C 三项已裁决，见上一条 addendum；余项仍开放）**：STEP-0576 文档治理（README 20 组同号 / 0175 重编号 / 0440–0485 悬空引用）处置方式（重编号是 owner 裁决项，**不得自动执行**）。

### 10.2 全局约束

- 不修改 M22 七门、ADR-0015 的 `A == B == C`、证据等级或 Rust oracle；不预留 STEP 号，开工时按共享序列顺取。
- 每项实现先写会失败的差分/拒绝测试，再写最小实现；合法源逐字节等同，范围外和畸形输入类型化拒绝，禁止静默近似。
- 真实 S 站点、合成形状、冻结语料是三种不同覆盖口径，分别报告，不得互相替代；无逐站点证据时只能写「候选覆盖集」。
- `selfhost/parser.sico` 与 `selfhost/codegen.sico` 同时只允许一个写入方；每次开工和收尾记录 HEAD、worktree diff 与文件 SHA，发现并发改动后重新验证最新快照。
- 可复现验证器必须版本化到 `tools/`；不得只依赖 `target/tmp` 脚本或日志。文档只在命令最终 exit 0 后写结果，提交/推送状态以本地 SHA 和远端 SHA 为准。
- 保留无关 dirty/untracked 文件；三个遗留 scratch 文件不得进入候选提交，清理须另行确认。仅在 owner 明确授权后 commit/push，CI 必须绑定精确 SHA。

### 10.3 复审要点

- 真实 S 的复杂 case 体、嵌套控制流和多形参函数：必须由站点账本逐条执行，而不是由 4 个合成 fixture 代替。
- 同槽数但不同类型的 Result 投影、非 variant 值上的 variant 模式：必须同时被 guest 与 Rust oracle 拒绝。
- `checked_add` 溢出、`checked_sub` 下溢、ok/error 投影及多槽 Result：必须覆盖实际字节和拒绝边界。
- 1 MiB 级 IR/Component/hex 中间量：必须保持线性组装并记录预算；失败后不得上调限额追认。
- 178 条拒绝、hostile manifest、未知字段、重复路径、截断、尾随数据和 limit+1：必须核对稳定身份、span 与 fail-closed 结果。

### 10.4 R0：STEP-0535 证据整改 — **已收口**
2026-10-24 owner 审计 **R0 exit 达成**：R0.1 修正声明 / R0.2 版本化电池（`tools/validate-m22-s5.ps1`）/ R0.3 畸形 IR fail-closed / R0.4 真实站点账本（v1）/ R0.5 布局边界补测 / R0.6 证据同步全部交付。原 checklist 与验证命令见归档；**R0 exit ≠ M22 GO**。

### 10.5 R1：闭合 `match` 与共享算子关键路径
目标：M-g3'（15 站）/ M-g1（354 站，门已拆）/ M-g2（46）/ M-g3（21）+ 共享算子 + 519/519 站点账本族级收口。文件与族级判据原文见归档及 [M22 计划](./docs/plans/M22-compiler-self-host.md)。

### 10.6 R2：完成剩余宿主族与整源前端
T3–T20 逐族 T/F/C/X 四拍；整份 `codegen.sico`/`compiler.sico` 及其余冻结 S 的 guest canonical IR 全等；1 MiB 规模曲线复测。原文见归档及 M22 计划。

### 10.7 R3/R4：冻结语料与完整 bundle
W3-a **已闭环**（STEP-0626，见 §10.1.4 表）；W3-b 语料逐条全等（当前语料 235 条 / accepted 42，开工前重计——STEP-0612）；W4 178 条拒绝对账；W5 bundle/全集。原文见归档及 M22 计划。

### 10.8 R5：ADR-0015 自举闭环与门 4 实测
`A == B == C` 固定点、R/B 双跑语料、`.sapp` 信任链、B(S) 完整预算（cold/warm wall、fuel、峰值内存、hostcall、M19 对照；IR-only 数据不能替代）。原文见归档及 M22 计划。

### 10.9 R6：最终回归、独立 CI 与七门复审
干净唯一候选 SHA 的 M0–M21 全量回归 + 独立 CI + 逐门新审计（门 6 已有 2026-10-25 GO 快照，终裁未做）。最终验证命令见 §8 与 `tools/run-ci.ps1`；原文见归档。

### 10.10 已完成清单（原文与证据级数字见归档及 [STEP-0626](./docs/steps/STEP-0626-m22-w3a-formatter-component-closure-and-hidden-issues-audit.md)）
入口/自举合同（门 5 GO）、L1 声明子集（门 1）、`parser.sico` 前端 IR 差分 149/149、STEP-0534 独立 CI、T1/T2 部分形状、P0–P2 装配、B2 值索引、**W3-a 整份 `formatter.sico` 组件闭环（STEP-0626，2026-11-18，逐字节等同 + validator pass）**、IR-only 预算观察。

### 10.11 未完成清单（当前必须继续做的工作）

#### A. STEP-0535 整改 + A2 电池基础设施
A 已收口（R0 exit，红测 5 项全部转绿——0605/0609/0626；详见归档与 STATUS）。A2 余两开放项：可续跑封装器版本化入库（现只在 `target/tmp/`，违 §10.2）；主树脏文件清理（保留无关改动，三个遗留 scratch 文件不进候选提交）。已落地：分层电池 `tools/validate-m22-s5-dev.ps1` + 指纹 `tools/m22-s5-fingerprint.ps1`。

#### B. S5-W2 核心能力与真实覆盖

- [ ] **M-g3'**：`sico.list.get` 宿主调用传输及 15 个真实站点。
- [ ] **M-g1**：checked-arithmetic 形参计数门及 354 个站点。
- [ ] **M-g2**：`checked_sub`、`checked_mul`、`checked_div` 前端和发射及 46 个站点。
- [ ] **M-g3**：`sico.bytes.slice` 匹配头及 21 个站点。
- [ ] **共享算子和 T2 残余**：`U64.less_than` 等发射缺口、T2-g3 的 7 个站点及其跨族依赖；T2 整族仍未闭合。
- [ ] **完整 `match` 族**：519/519 真实站点账本、六项族级判据和独立 CI；当前只有 4 个合成 Component 形状通过。
- [ ] **T3–T20 与剩余语言形状**：逐族完成 T/F/C/X 四拍和真实 S 调用点覆盖；不得以最小 fixture 代替族闭合。
- [ ] **9 文件整源前端**：`codegen.sico`、`compiler.sico` 及其余冻结 S 均需 guest canonical IR 全等；目前只有 parser/formatter 等已声明范围完成。

#### C. 冻结语料、组件尺度和自举闭环

- [x] **W3-a**：`formatter.sico` 整组件逐字节等同。**已闭环（STEP-0626，2026-11-18）**：`A:main`/`B:run` 100% 逐字节等同、过 `wasmparser::Validator`（燃料 60.8% 预算，未上调）；MS-081..084 翻转入账（`LEDGER_CURRENT sites=405`）。测量史见归档及 [STEP-0626](./docs/steps/STEP-0626-m22-w3a-formatter-component-closure-and-hidden-issues-audit.md)。
- [ ] **W3-b**：37 条 accepted 语料逐条 Component 全等并匹配冻结 SHA。
- [ ] **W4**：178 条拒绝逐条核对 `(verdict, diagnostic id, span)`，包括 116 LEXICAL、28 SCRIPT_ABI、34 散码。
- [ ] **W5**：5 文件 bundle 和 9 文件全集 Component 全等，同时满足事前预算和线性组装要求。
- [ ] **W6 固定点**：执行 `A = R(S)`、`B = run(A,S)`、`C = run(B,S)`，三者 Component 校验且 `A == B == C`。
- [ ] **M7 信任链**：B 的 canonical `.sapp`、显式本地信任、发布演练、`sico-app` 自编译，以及 hostile manifest/limit+1 全部完成。
- [ ] **门 4 完整预算**：对 B(S) 记录 cold/warm wall、fuel、峰值内存、hostcall、I/O、timeout/cancellation 和 M19 对照；IR-only 数据不能替代。

#### D. 最终出口

- [ ] **门 2**：上述冻结语料和全部 artifact 全等后才可由 PARTIAL 申请 GO。
- [ ] **门 3**：固定点与 `.sapp` 执行证据完成前保持 NO-GO。
- [ ] **门 6**：干净唯一候选 SHA 的 M0–M21 全量回归及独立 Windows GNU CI 最终 success。
- [ ] **门 7 与 S7**：所有声明映射到当前执行证据，形成新的七门出口审计；七门全部满足前 M22 overall 不得改为 GO。
- [ ] **交付登记**：汇总支持面、同步 STATUS/ROADMAP/plan/handoff/steps README；`origin/dev` 集成按 D14 留 M25，不作为 M22 完成的替代条件。
