# M0–M24 功能遗漏审计（"声称完成但真实路径未验证"）

> - date: 2026-11-20
> - trigger: owner「检查 M1 到 M24 有无遗漏功能，比如今天发现 M5 就有遗漏」
> - nature: 只读文档 + 源码 + validator 交叉核查；**不翻任何 M 门、不修改产品代码**
> - calibration: M5 `m5-exit-audit.md` addendum + STEP-0640

## 1. 判定标准（由 M5 校准案例抽象）

M5 的遗漏形态：出口项标记 `runtime-verified`/GO，但测试只覆盖"带全参数"的理想路径，真实默认使用路径（裸 `open "%1"`）从未被测；且注册表 mutation "deliberately not performed by automated validation" ⇒ 声称成立而实际坏掉。

据此定义六类遗漏：

1. 测试只走理想路径（全参数/预置状态/模拟后端），真实默认路径从未测；
2. 报告有 "deliberately not performed"/"not automated"/手工-only 标注却仍计入 GO；
3. flag/环境变量绕过使核心逻辑在测试中未真正执行；
4. 证据标签混淆：contract-verified 冒充 runtime-verified、internal-fixture/自报值冒充 production、外部项目冒充语言核心门证据；
5. 语料/站点"全绿"但大量站点因夹具上限（closure-too-large/pending）从未开测；
6. 门从 NO-GO 翻 GO 靠口径重释/文档措辞而非新执行证据。

**不计遗漏**（类别 a）：报告中已诚实登记为 deferred/NO-GO/external-gate/backend-refusal 且未借其翻门的项。

## 2. 汇总表

| 里程碑 | 出口裁决 | 本次结论 | 遗漏数（当前仍成立） |
|---|---|---|---|
| M0 | GO | 未发现遗漏（递延项均诚实登记） | 0 |
| M1 | GO | 未发现遗漏（真实二进制 CLI 测试确凿） | 0 |
| M2 | GO | 未发现遗漏 | 0 |
| M3 | GO | **发现遗漏**：Runtime lookup 默认路径从未测 | 1 |
| M4 | GO | **发现遗漏**：显式信任 CLI 链零覆盖 + 同根因 Runtime lookup | 2 |
| M5 | GO+addendum | 已知遗漏（STEP-0640 已闭合，本轮不重复） | — |
| M6 | NO-GO | 未发现遗漏（Android 外部 runner 已诚实登记） | 0 |
| M7 | NO-GO | 未发现遗漏（public identity 外部门已登记） | 0 |
| M8 | GO | **发现遗漏**：`sico.text.replace` check:true/build:false（STEP-0203 已事后登记） | 0（已修正） |
| M9 | GO | 未发现明确遗漏（1 项 gate 措辞偏宽，已诚实登记） | 0 |
| M10 | GO | 未发现明确遗漏（1 项证据质量偏弱，已登记） | 0 |
| M11 | GO | 未发现遗漏 | 0 |
| M12 | GO | 未发现遗漏 | 0 |
| M13 | GO | 未发现遗漏（ADR-0011 FAIL 公开 + owner ADR-0012 决策） | 0 |
| M14 | GO | **发现遗漏（高）**：gate 1 作用域 check/build 缺口 | 1 |
| M15 | GO | **发现遗漏**：gate 1 跨宿主 validator 不执行 runner | 1 |
| M16 | GO | 未发现遗漏 | 0 |
| M17 | NO-GO | 未发现遗漏 | 0 |
| M18 | 4/5 | 未发现遗漏 | 0 |
| M19 | GO | 历史遗漏（fresh-clone CI green 当时不成立，已修复） | 0（已修复） |
| M20 | NO-GO | 未发现遗漏 | 0 |
| M21 | 6/6 GO | **发现遗漏**：LSP 补全缺新语法、hint 仅 CLI、byte-identical 弱断言、配套面欠账 | 4 |
| M22 | NO-GO | 未发现硬性遗漏（门 7 判据转绿为诚实登记的观察项） | 0 |
| M23 | GO | 未发现遗漏 | 0 |
| M24 | NO-GO | **发现遗漏（高/中高）**：gate 5 G6 证据路径、gate 2 C1 口径重释、gate 4 派生、工具链口径翻转 | 4 |

**当前仍成立的疑似遗漏合计：约 13 项**（M3×1、M4×2、M14×1、M15×1、M21×4、M24×4），另有 3 项历史/已修正（M8、M19、M4 source-cache 陈旧）。

## 3. 逐项详情（按严重度）

### 高严重度

#### M14-1 · gate 1 "No undeclared check/build/run mismatch — GO" 与真实作用域回收路径不符
- **声称**：`docs/steps/STEP-0141-m14-exit-audit.md:20-26` 依据 `tests/language-matrix/application-profile-v0.json` 判 GO；AGENTS.md §5 称"defining gate 已达成并 GO"。
- **真实路径**：`end if`/`end for` 之后继续读或 `set` 区域内绑定变量时，`sico check` 放行，但 IR lowering 移除 cell 导致 `build` 类型化拒绝——正是 M14 gate 禁止的"check 通过但 build 拒绝"。
- **根因（本轮亲自复核，当前 HEAD 仍存在）**：
  - `crates/sico-semantics/src/lib.rs:979` 声明 `open_scopes: Vec`，全文件只有 `retain`（:987/:1223）和对**已存在** scope 的遍历（:1068/:1170/:1212），**没有任何 `open_scopes.push(...)`** ⇒ vec 恒空。
  - `:1509-1527` `region_close_map` 的 match 只覆盖 `While | If | Match`（:1514），**无 `LineKind::For`**，而 `:1000` 有 For 分支却无关闭映射。
- **测试为何没覆盖**：矩阵里 `while-if-else-break-continue-set`/`for-loops-iterables` 标 check/build/run 全 true，但测试只覆盖区域**内**正常使用，从未覆盖"出域后引用"。
- **交叉登记**：`docs/reports/m14-m26-milestone-audit-2026-09-24.md:19,67-73` 承认 "credible gap"，但 "check/build reproduction is still needed before changing a historical GO verdict"——GO 从未撤销。
- **建议**：补 `open_scopes.push` 与 `region_close_map` 的 For 分支；加"循环/if 变量出域后引用"正反例，实跑 check→build 差分复现，再决定 gate 1 是否维持 GO。

#### M24-1 · gate 5 GO：G6 clean-room pilot 的真实交互路径从未验证，且被 scope-out 的外部项目反成核心门证据
- **声称**：`docs/reports/m24-exit-audit-2026-11-19-refresh-v4-gate2-gate5-go.md:6,70-81` 以 G1–G6 guest 级证据判 gate 5 GO，:77 称 G6 为"真实窗口 build/run"，:13-14 称"真 OS 窗口执行"。
- **真实路径**：
  - `runner/sico-runner/tests/g6_converter_pilot.rs:12-13,20-23` 实际跑 **deterministic `ScriptedUi` + `ScriptedPicker` 模拟后端**，注释明说 Direct2D 帧/OS 窗口壳/原生对话框仍是 named residuals。
  - `docs/steps/STEP-0635-m24-g6-converter-pilot-png-only.md:96-101` 窗口 **HIDDEN**，点击是 host-injected 坐标（`route_click_event`），**非真实鼠标**；`select` declared-but-not-produced。
  - `docs/evidence/m24/g6-converter-pilot.json:56-65` 自身写 `not-claimed: "no M24 §3 gate flip from this project alone; gate 5 stays NO-GO pending E2"`。
- **口径矛盾**：v4:74 把转换器划为外部项目（PRJ-0001，仓库外）、"不再是 M24 §3 出口门"，但 v4:77/:121 又用该外部项目 pilot 16/16 作语言核心门 gate 5 的 GO 证据——证据归属自相矛盾。
- **建议**：① G6 措辞改为"ScriptedUi/hidden-window/injected-click guest 逻辑证据"，删"真实窗口 build/run"；② 若保留 GO，补生产后端端到端测试（真实可见窗口 + 原生 Win32 picker + 真实鼠标/键盘）；③ 明确外部项目 pilot 是否可作语言核心门证据并同步改 `g6-converter-pilot.json:65`。

#### M21-1 · 新语法配套面欠账，但 gate 1/2 声称 GO（与 M14-1 同根因）
- **formatter 破坏已接受源码**：`crates/sico-format/src/lib.rs:189-214` 的 `opener_close` 只处理 Record/Enum/Capability/Resource/Interface/Match/If/Using/Task/Function，**无 `While`/`For`**（本轮亲自复核）⇒ for/while 体不缩进、`end for` 不 dedent，`sico format` 改写已通过 check 的源码。
- **新语法语料零条目**：`syntax-candidates/`、`syntax-mutations/` 中 for/while/compare/sort/format 零条目；format 测试硬编码计数（`sico-format/src/lib.rs:296` 58→66、`:333` 12），补语料会反向撞断既有测试。
- **保留字诊断缺失**：RFC-0046 §4/§5 承诺 for/in 冲突标识符带 span 的 E1xxx，全仓无此诊断。
- **建议**：formatter 补 While/For + 幂等语料；format 测试改从语料目录动态计数；补 reserved-word 与 limit+1 注册诊断码。

### 中高严重度

#### M21-2 · gate 4 "LSP completion/hover GO 9/9" 未覆盖 M21 核心新语法关键字
- **声称**：`docs/steps/STEP-0177-m21-exit-audit.md:16` 9/9 GO。
- **真实路径**：`crates/sico-language-server/src/lib.rs:819-842` 的 `KEYWORDS` 数组（本轮亲自复核）不含 `for`/`in`/`while`/`set`/`break`/`continue`/`try`。
- **为何没覆盖**：补全测试只断言"无重复"（`:1341-1342`），不断言相对语言关键字表的完整性。
- **建议**：补全表由语言关键字表派生；测试断言"语言关键字集合 ⊆ 补全集合"。

#### M24-2 · gate 2 GO：C1 "hostcall 预算运行期不生效" 靠 doc-only 口径重释关闭
- **声称**：v4:45-55 gate 2 GO，门文本含"budget 强制（limit+1 typed）"，关闭依据 C1-a 口径重释。
- **真实路径**：`docs/rfc/RFC-0051-amendment-A2-...md:36,72-80` 承认预算 "does not take effect at run time"、低于 `stdin_len*64+64MiB` 的预算 "has no observable effect"；:140-143 承认 "the budget does not bound host call count"。`STEP-0638:34` 明确"C1-a 为口径重释+文档，运行期行为不变，字段名/语义措辞错配保留"。
- **测试缺口**：`runner/sico-runner/tests/provenance_runtime.rs:182-334` 六个测试测 memory/wall/fuel/cancel/end-to-end，**无 hostcall budget limit+1 强制**——恰好绕开 C1 那一维。
- **建议**：门文本把"budget 强制"限定为 memory/wall/fuel 三维，明确 hostcall 维已重释为 per-call fuel cost；或补 limit+1 typed 测试；或版本化更名 `max_hostcalls`。

### 中严重度

| 编号 | 里程碑 | 声称 vs 真实路径 | 证据 | 建议 |
|---|---|---|---|---|
| M3-1 | M3 | gate "Runtime lookup proven" 但 validator `validate-step-0036.ps1:74,90` 写死 `--runtime $WasmtimePath`；默认 `SICO_WASMTIME`→bundled→PATH 回退从未测 | `crates/sico-app-cli/src/lib.rs:611-634`；全库无裸 `sico-app run` 测试 | 加零 `--runtime` + `SICO_WASMTIME` 用例断言输出 42；再加 PATH 用例 |
| M4-1 | M4 | gate "explicit trust pass" 但 `sico-app-cli/tests/cli.rs` 所有 run 只走 `--allow-unsigned-dev`，无 `--sign-key`/`--trusted-key`；签名信任链零覆盖 | `crates/sico-app-cli/src/lib.rs:760-779`；真签名只在 M5 工具出现 | 加 pack --sign-key → run --trusted-key 端到端 + wrong-key/stripped-sig 拒绝例 |
| M4-2 | M4 | 同 M3-1：package CLI 出口判 pass 但默认 Runtime lookup 未测 | `validate-step-0044.ps1:14` 仅字符串标记检查 | 与 M3-1 合并修复 |
| M15-1 | M15 | gate 1 "5/5 byte-exact" 的 `validate-step-0156.ps1:7-19` 只读 fixture 自报 `native_hex`/`web_hex` 比相等 + 查文件存在，**不执行任何 runner/浏览器** | `docs/evidence/m15/cross-host-matrix.json:13-17` 静态固化值 | validator 真实跑 native runner + headless Edge 现场提取比对；或降级为 contract-verified |
| M21-3 | M21 | `sico.explain` 之外 action_hint 在 LSP/AI 诊断面无消费者（"诊断对齐主流工具"只完成 CLI 一半） | `crates/sico-cli/src/lib.rs:926` 唯一消费点；LSP 目录无引用 | 把 hint 接进 LSP diagnostics 并加集成测试 |
| M21-4 | M21 | RFC-0045 §4.5 承诺 repeated **builds** byte-identical，实测只测 repeated **runs** 且弱化为 `starts_with` | `runner/sico-runner/tests/stdlib_batch2.rs:88-100` | 改为两次独立 build 的 Component 整串 `assert_eq!` |
| M24-3 | M24 | gate 4 "全部必需门均有执行证据 GO" 是 gate 2/3/1 的纯派生，原样继承 C1 口径缺口 | v4:61-68 | 若 M24-2 未修，gate 4 应维持 PARTIAL |
| M24-4 | M24 | v3 明言"不据 MSVC 证据单独翻任何门"，v4 同一批 MSVC 证据（"承 v3 §0 不变"）仅以"无平台差异"论证翻 gate 2/5 GO，无新 GNU 证据 | v3:15,30 vs v4:12-15 | 标注"MSVC 逐门 GO，权威 GNU 待 gate 7 E4"并绑定 owner 裁决，或待 GNU 复跑再翻 |

### 低严重度 / 观察项（诚实登记，不计入遗漏数）

- **M22-1 门 7**：判据 `every_match_site_is_measured_on_the_component_axis` 由"零 closure-too-large"改为"不可测站点须整文件 IR pin 具名背书"后转绿；25 个 `scalar_ir` 站点（MS-375..399）物理不可测、311 站 FuelExhausted 仍未闭合。STATUS:12/STEP-0639 明确"判据收窄、非能力、不发完成信用、未翻门" ⇒ 仅建议把测试重命名为 `component_axis_or_named_pin_backed` 避免"转绿=全测"误读。
- **M8-1（已修正）**：`sico.text.replace` semantics/IR 签名存在但 codegen 无实现，check:true/build:false/run:false（`tests/language-matrix/application-profile-v0.json:258-266`）。M8 GO 声称标准库 complete 时未排除；后由 STEP-0203 修正登记。建议给 M8 审计补 addendum（仿 M5）。
- **M19-1（已修复）**：fresh-clone CI green 声称在 STEP-0168 时未成立（CRLF 语料漂移 + 子串 gate 措辞漂移），2026-09-20 质量评审实测复现；当前 HEAD 已修复。
- **M4-观察**：source cache 仍列为 M4 交付，但 `validate-step-0044.ps1:36` 输出 `source_cache=removed-by-ADR-0007`——文档陈旧，非路径遗漏。
- **M9-观察**：`Editor/AI execution` gate 措辞偏宽，实际交付是 launch plan 非真实 editor 消费；STEP-0093/tooling-execution-plan-v0.md 已诚实登记。
- **M10-观察**：`validate-step-0101.ps1:25-32` 部分用源码字符串包含检查作证据；同脚本也跑 cargo test，STEP-0101 边界已登记。

## 4. 未发现遗漏的里程碑

M0、M1、M2、M6、M7、M9、M10、M11、M12、M13、M16、M17、M18、M20、M23。其中：

- M0/M1/M2：递延项诚实登记，CLI 用 `CARGO_BIN_EXE_sico` 真实进程测试（`crates/sico-cli/tests/cli.rs:614-629`）。
- M6/M7/M20：整体 NO-GO，外部 gate（Android runner、public identity、owner 输入）逐项登记，未冒充成功。
- M9/M10：HTTP loopback roundtrip、DAP 真实 Component、console 取消均真实执行；M10 debug launch argv 与 sico-dap CLI 参数形状一致，无 M5 式裸命令不匹配。
- M11/M12/M13：vacuous 降级、trust 限制、ADR-0011 FAIL + ADR-0012 owner 决策均公开登记。
- M16/M17/M18：合成层/点状/平台范围、首批限定、4/5 + 两项 NO-GO 均诚实标注。
- M23：item 1/2/3/4 与七门在其声明范围内有证据，live-model 不相交样本、runtime leg 从未可演示等缺口全部登记。

## 5. 同根因链与修复优先级

1. **check/build/format 不一致链（M14 + M21-1，最高优先）**：`sico-semantics::open_scopes` 空转 + `region_close_map` 无 For + `sico-format::opener_close` 无 While/For + 新语法语料零条目。这是横跨 M14/M21 的一条链，应在同一个有界 STEP 中一并复现修复，而非分别打补丁；它直接动摇 M14 defining gate 和 M25 语言 v1 freeze 的前提。
2. **默认路径从未测链（M3 + M4）**：裸 `sico-app run` / `--trusted-key` 端到端缺失，与 M5 完全同构，可用零参数回归钉死。
3. **证据标签/口径翻转链（M15 + M21-3 + M24-2/3/4 + M22-1）**：contract/自报/模拟/外部项目冒充 runtime；建议统一按 AGENTS.md §3 证据纪律回查门文本措辞与测试断言强度。

## 6. 边界声明

- 本审计为**只读核查**，未修改产品代码、未跑完整构建/回归、未翻任何 M 门。
- "疑似遗漏"是文档与源码交叉核查的判断，落地修复前需按项目纪律用有界 STEP + 可复现 validator 实证。
- 多项问题（M14、M21、M24）在既有质量评审/深度审计报告已登记为 credible gap，但历史 GO 裁决未回改；本审计把它们按 M5 标准明确列为"声称完成但真实路径未验证"。
- M5 遗漏本身由 STEP-0640 已闭合，本轮不重复计入。

---

## 7. 修复实施记录（owner 2026-11-20 授权「先 A+C，不碰共享文件」）

owner 决策：本轮修 A 层（低风险）+ C 层（测试/证据），B 层（M14 check 语义，需 RFC 冻结）单独留后续。并发代理正改 `selfhost/*`、`sico-desktop-host/*`、`docs/STATUS.md`、`docs/steps/README.md`；本轮**完全不碰这些共享文件**，STEP 记录以本报告为独立载体，待对方收口后由 owner 合并。

### 已落地（每项均带回归钉 + 实跑验证）

| 项 | 文件 | 改动 | 验证 |
|---|---|---|---|
| A1 · M21 LSP 补全 | `crates/sico-language-server/src/lib.rs` | `KEYWORDS` 从 22 项旧子集补到 46 项（含 for/in/while/set/break/continue/try + 全部 lexer 保留字）；测试从"只验无重复"改为 `REQUIRED_COMPLETION_KEYWORDS ⊆ KEYWORDS` 实质断言 | `cargo test -p sico-language-server --lib` **9/9** |
| A2 · M21 formatter | `crates/sico-format/src/lib.rs` | `opener_close` 的 `direct` match 补 `While`/`For` 两臂（`end while`/`end for` 对称 pop/dedent）；新增 `for_and_while_blocks_indent_and_dedent_and_are_idempotent` 回归钉 | `cargo test -p sico-format --lib` **5/5**（含新钉） |
| C1 · M3/M4 Runtime lookup | `crates/sico-app-cli/tests/cli.rs` | 新增 `run_resolves_runtime_from_env_without_explicit_flag`：**不传 `--runtime`**、仅设 `SICO_WASMTIME` 启动 | 用真实 wasmtime-46.0.1 实跑 **1/1**（0.93s，非 skip） |
| C2 · M4 显式信任链 | `crates/sico-app-cli/tests/cli.rs` | 新增 `pack_sign_key_and_inspect_trusted_key_close_the_explicit_trust_chain`：固定 seed 签名 → inspect --json 取 public_key → 正确 key 得 `development-trusted` → wrong key fail-closed | `cargo test -p sico-app-cli --test cli` **6/6** |
| C3 · M15 证据标签 | `docs/evidence/m15/cross-host-matrix.json`、`tools/validate-step-0156.ps1` | fixture 加 `provenance`（`internal-fixture` / `one-time-recorded` / claim boundary）；validator 要求该字段存在并在输出写明"非可重跑 runtime oracle" | PowerShell `Parser::ParseFile` PARSE_OK + 脚本实跑 OK |
| C4 · M21 byte-identical | `runner/sico-runner/tests/stdlib_batch2.rs` | 提取 `EXPECTED_BATCH2_STDOUT` 整串常量替换 `starts_with` 弱断言；新增 `repeated_batch2_builds_are_byte_identical`（两次独立 build 的 Component 整串 `assert_eq`） | `cargo test --test stdlib_batch2` **4/4**（含新钉） |
| C5 · M24 hostcall 口径 | `runner/sico-runner/tests/provenance_runtime.rs` | 在 `narrowed_by_maps_the_frozen_budget` 加 RFC-0051-A2 诚实注释：`max_hostcalls` 是 transport 字段、运行期语义是 per-call fuel **rate** 非调用数上限，运行期效果由 `hostcall_fuel` + fuel 测试承载。**遵守已 ACCEPTED 的 RFC，未新增违背 RFC 的"调用数上限"测试** | `cargo test --test provenance_runtime` **6/6** |

### 说明与边界

- **B 层未动**：M14 `open_scopes`/`region_close_map` 的 check 语义改动按 owner 决策留到 RFC 冻结后；本轮不改产品语义、不翻任何门。
- **C4/C5 验证**：runner 为独立 Cargo workspace、`target/` 锁被并发代理占用；改用独立 `CARGO_TARGET_DIR` 编译并实测通过（C4 4/4、C5 6/6），验证后已清理该临时目录。
- **全部验证汇总**：A1 9/9、A2 5/5、C1 真实 wasmtime 1/1、C2 6/6、C3 validator PARSE_OK + 实跑 OK、C4 4/4、C5 6/6 —— **全绿**。
- 所有改动均为**测试/证据/数据层 + formatter/LSP 补全**，未触碰语言核心语义（semantics/IR/codegen）、未碰共享文件、未 commit/push。

---

## 8. B 层与 M24 gate 5 后续（owner 2026-11-20「继续」指令）

### 8.1 B 层 M14-1：复现完成，RFC 已起草，实施待 owner 接受

- **复现（当前源码 HEAD，独立 target 全新编译 CLI，2026-11-20）**：`for n in …` 的绑定在 `end for` 后读取，`sico check` = `check ok`（exit 0），`sico build --profile script-v0` = `unsupported unresolved value n`（exit 2）。**审计 §3 M14-1 的 check/build mismatch 在当前 HEAD 确证成立。**
- **根因补充发现**：`infer_expression` 对未知局部返回 `Type::Unknown`（`sico-semantics/src/lib.rs:3279`）且无诊断；`Type::Unknown` 是承载 `ok`/`error` 负载位（`:4369-4370`）的宽容推断机制，**不可全局拒绝**。因此仅补 `open_scopes.push` + `region_close_map` 的 `For` 分支不足以让 check 拒绝，需专门的 out-of-scope 诊断。
- **RFC 已起草并获 owner 接受**：`docs/rfc/RFC-0059-scope-exit-binding-resolution-v0.md`，状态 **accepted**（owner 2026-11-20「接受」）。执行 RFC-0046 §3 D1 已冻结语义（for 绑定 loop-scoped），非新语义设计；含 5 项决策、全语料 check→build 差分验证协议（零回归为关闭条件）、红/绿测试契约。
- **已实施**：见 §9。实施期按实测把 D1 精炼为「只对 for 变量」——if/while 块内 `let` 在 build 侧是 function-wide cell、出域后仍可读，若一并 remove 会引入反方向 mismatch。

### 8.2 M24-1 gate 5：证据归属诊断（结论需精确化）

独立诊断报告：`docs/reports/m24-gate5-evidence-attribution-diagnosis-2026-11-20.md`（只读）。

- **指控部分成立**：v4 :77 把 G6 pilot 写成"真实窗口 build/run"不属实——pilot 实跑 `ScriptedUi`/`ScriptedPicker` 确定性模拟后端 + 隐藏窗口 + 注入坐标（`g6_converter_pilot.rs:1-23`），证据 JSON 自己写 `not-claimed: no M24 §3 gate flip`（`:65`）；且 PRJ-0001 在 v4 :74 被划出 M24 §3 门、:77 又反作 gate 5 GO 证据，归属矛盾。
- **指控需澄清**：gate 5 GO 的核心证据 G1–G5（`ui_guest_visible` 7/7、`ui_click_routing` 4/4、`ui_frame_determinism` 4/4）确为生产 `WindowedUiBackend` + 真 OS 窗口执行。故这是**证据措辞/归属诚实性问题，非整个 gate 5 无真实证据**。
- **建议**：仅订正 G6 一项措辞与归属（模拟后端 + 外部项目仅作 consumer 佐证），不动 gate 5 裁决；M24 整体仍 NO-GO（gate 7 E4 独立 CI dispatch）。未修改 v4 门裁决文档。

---

## 9. RFC-0059 实施记录（owner 2026-11-20「接受」后）

owner 接受 RFC-0059 后实施 M14-1 check/build mismatch 修复。全部在独立 `CARGO_TARGET_DIR` 编译当前 HEAD 验证，未碰共享文件、未翻门、未分配 STEP 号。

### 9.1 实施期关键精炼：只对 for 变量（实测驱动）

实施前实测三种区域的出域读取（当前源码 CLI）：

| 模式 | check（修复前） | build | mismatch |
|---|---|---|---|
| `for n in …: … end for; … n` | accept | **refuse**（`unresolved value n`） | **是** |
| `if …: let x=…; end if; … x` | accept | accept（let = function-wide cell） | 否 |
| `while …: let x=…; end while; … x` | accept | accept（cell persist） | 否 |

RFC D1 原文「对所有 While/If/Match/For push/remove」会引入新的 check-拒/build-受 mismatch。按实测精炼为**只对 for 绑定**在 `end for` 移出 locals，精确镜像 IR lower 的唯一 `cells.remove(binding)`。`open_scopes` 保持惰性死代码，不加 push。

### 9.2 改动文件

| 文件 | 改动 |
|---|---|
| `crates/sico-semantics/src/lib.rs` | `region_close_map` 加 `LineKind::For`；`analyze_function` 记录 for 绑定的 end 索引、end 时移出 locals 并加入 `escaped_for_bindings`；新增 `check_escaped_for_refs` 在读取行对出域 for 绑定报 E2029（排除绑定定义位，`set` 到出域名照报） |
| `diagnostics/catalog.json` | 新增 `E2029 / UNRESOLVED_NAME`（category `scope`，partition 2000–2999，参数 `name`） |
| `crates/sico-semantics/tests/semantic_properties.rs` | 3 个回归钉：for 变量出域读取→E2029；`set` 到外层变量的合法模式→clean；if/while `let` cell 出域仍可见→无 E2029 |

### 9.3 验证（全绿）

- §2 同一源码：`check` 现恰好 1 条 `E2029 / UNRESOLVED_NAME`（msg：`name n is not in scope after its for-loop end; bind into an outer variable with set before the loop closes`）；`build` 仍拒绝。if/while let 出域读取：`check` 0 诊断（与 build 放行一致）。
- `cargo test -p sico-semantics --test semantic_properties` **14/14**（含 3 新钉）；`--lib` **6/6**。
- **全语料差分**：436 个 `*.sico` 文件用修复后 CLI 跑 check → **E2029 命中 0、错误 0**，零回归（RFC §5 关闭条件满足）。
- `validate-diagnostics.ps1`：E2029 的 code/key/参数/模板占位符校验通过；脚本随后停在**既有**不一致（semantic-case-map 47 case vs 42 invalid source，本轮未碰），与本次改动无关。

### 9.4 门裁决

M14 gate 1 历史 GO **未被静默翻转**。本轮补齐了 check/build 对齐的复现+修复+零回归差分证据，供 owner 决定「restate GO」还是「重开 M14 出口审计」。未分配 STEP、未编辑共享 `STATUS.md`/`steps/README.md`（并发代理占用）。

---

## 10. M21-3 补闭记录（2026-12-23）

- **缺口**：`sico_diagnostics::action_hint` 此前仅在 `sico-cli` `sico explain` 消费，LSP 诊断面无消费者。
- **修复**：`crates/sico-language-server/src/lib.rs` 在 `LanguageServer::diagnostics` 中为已注册 `action_hint(code)` 的词法/语法/语义诊断附加 `data.actionHint`（未注册码不伪造字段）。
- **验证**：新增单测 `diagnostics_attach_registered_action_hint_for_syntax_and_semantic_errors`（覆盖语法 `E1001`、语义 `E2027` 与无注册 hint 的 `E2029`）。
