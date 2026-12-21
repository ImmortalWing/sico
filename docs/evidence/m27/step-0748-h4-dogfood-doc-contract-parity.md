# STEP-0748 — 证据：M27 H4 slice 2/3 — 文档契约守卫的纯 Sico 移植（判决对等）

日期：2026-12-21。任务：M87（worktree `wt-87`，分支 `feat/h4docs-port-powershell-doc-contract-vali`，
base `dev`）。本片把两个 PowerShell 文档契约守卫移植为纯 Sico harness 脚本，并新增 runner 对等测试。

背景：`docs/plans/M27-harness-ai-script-orchestration.md` §H4 要求把仓库内的 PowerShell 守卫移植为
纯 Sico harness 脚本，在显式读授权下运行，并在真实仓库与注入变异语料上达到**判决对等**（退出码 +
stdout 行级一致；stderr 按守卫分别断言——step 只断言消息文本同时出现在两侧（PowerShell 未捕获
`throw` 的多行错误记录与 port 的单行 `STEP_0124_FAIL:` 不同），v1 为全行对等（参考 `catch` 写单行
`V1_VERSION_SINGLE_SOURCE_FAIL:`，与 port 字节一致）。两个 PowerShell 守卫（`tools/validate-step-0124.ps1`、`tools/validate-v1-version-single-source.ps1`）
**保持字节原样**作为 oracle；`tools/verify.ps1` **不改动**。

范围：`tests/end-to-end/**`（新增两个 port）、`runner/sico-runner/tests/**`（新增对等测试 + bootstrap
登记）、`docs/evidence/m27/`（本证据）、`tools/harness/**`（未触及——本片无 harness 宿主改动）。

---

## 1. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `tests/end-to-end/m27-v1-version-single-source.sico` | 新增 | M25 v1 版本单源守卫移植（937 行），`sico check` / `sico build --profile script-v0` 全绿 |
| `tests/end-to-end/m27-step-0124-contract.sico` | 新增 | M14–M28 应用路线图契约守卫移植（837 行），`sico check` / `sico build --profile script-v0` 全绿 |
| `runner/sico-runner/tests/doc_contract_parity.rs` | 新增 | 4 个测试（真实仓库 + 两守卫 `-SelfTest`、v1 变异语料 5 case、step 变异语料 11 case、非 UTF-8 偏差 fixture），701 行 |
| `runner/sico-runner/tests/bootstrap_bundle.rs` | 修改 | 把两个 `.sico` 登记进 post-freeze 批次清单 |
| `docs/evidence/m27/step-0748-*.md` | 新增 | 本证据 |

## 2. 移植设计要点

- **脚本 v0 单文件、根参数 + 标志**：两个 port 都是单文件 `main`，`input.arguments` 可选地取根
  （默认 `.` = 被授权读根；RFC-0060 `fs-dir` 是被授权根之下的 `/` 相对语法）与 `--self-test` 标志，
  而非 PowerShell 的 `-RepositoryRoot` / `-SelfTest` 约定。变异语料把同一临时树授权为读根、port 用 `.`；
  PowerShell 副本靠 `tools/` 位置推导 ROOT。
- **逐断言复现**（对照 `.ps1` 源码）：
  - v1：`[workspace.package]` 头恰 1 行、`^\s*version\s*=\s*"..."` 恰 1 条且为 semver；`sico --version`
    派生源恰 1 处且无硬编码字面量；两个 user-guide 文档 marker 恰 1、语句行恰 1、语句行含
    `Cargo.toml` + `sico --version`、无反引号版本字面量、无权威版本字面量；installer 门
    `'^sico\s+\S+$'` 仍在且接受派生产出。
  - step：15 个 plan 存在且含 `Entry gate`/`Non-goals`/`Exit gates`、保留 `no STEP numbers reserved`；
    ADR-0015 5 针；M22 `| 5 | Bootstrap architecture ADR accepted…**satisfied**…ADR-0015` 行；
    ROADMAP 15 个 `## M1x` 标题严格递增 + 9 针；两索引链接全部 plan；DIRECTION/DEVELOPMENT/AGENT_GOAL
    路由行；`Assert-CurrentRoute`（ADR-0017 Option A、WP4/M22 冻结、M23 双路由、M24 gate-2 顺延、
    M25 发布/完成分离、外部项目边界、M27/M28 不阻塞对）；`-SelfTest` 10 个文本变异逐个拒绝。
- **无正则引擎，逐形定做扫描器**：harness stdlib 无 regex。8 个形态分别用字节扫描器复现：
  `(?m)^\| 5 \|…`（`m22_bootstrap_line`，行首 + 行内 `**satisfied**` 先于 `ADR-0015`）、
  `(?m)^> - status: accepted \(Option A`（`line_starts_with_ci`）、
  `(?s)## 9\. Sequencing….*`（`index_of` + `substring`）、
  四个 `\s+` 形态（`contains_ws_plus`：左字面量 + 一或多个空白 + 右字面量，空白集 {9–13,32}）、
  其余为普通子串（`contains_ci`）。`IndexOf(Ordinal)` → `index_of`（大小写敏感）；
  `.Replace` → `text_replace`（全部不重叠、ordinal）。
- **大小写语义**：PowerShell `-like`/`-match`/`-notmatch` 大小写不敏感 → `contains_ci`/`starts_with_ci`/
  `contains_ws_plus` 按 ASCII 折叠（65–90 → +32），与 .NET 一致；`IndexOf(Ordinal)`/`.Replace`
  大小写敏感 → `index_of`/`text_replace`。无任何断言被放宽：大小写不敏感检查恰接受参考所接受集合。
- **根参数语义**：`main` 读可选首参作根，默认 `.`。绝对根（盘符/反斜杠）被 RFC-0060 拒绝为 `escape`。
- **输出**：OK 行（step 为 `STEP_0124_OK …`；`-SelfTest` 先 `STEP_0124_NEGATIVE_OK …` 再 OK 行）以
  `\n` 终止；失败时 stdout 空、stderr 单行 `<NAME>_FAIL: <消息>\n`，退出码 1。

## 3. 关键发现：script-v0 下层的真实约束（影响全部 H4 移植）

这些是**下层器（lowerer/IR verifier）的硬约束**，而非语义差异；本片全部绕开并记录如下：

1. **`+` 对 `Text` 类型检查通过但无法下层**：`sico build` 报
   `IR verifier rejected compiler output … TypeMismatch`（每个 `+` 连结算子 1–3 处）。因此所有文本
   拼接改用 `sico.text.concat`。**此前“`+` 可用”的结论只验证过 `check`、未验证 `build`——已更正。**
2. **`+` 对数值类型被检查器拒绝**：`E2001 expected …checked_add, found unchecked +`。数值运算用
   `U64.checked_add`/`U64.checked_sub`/`I64.checked_add`（经 `match` 包裹，失败返回哨兵）。
3. **`end` 是关键字**：不能作变量名（下层器报 unsupported atomic expression）；改名 `hit`。
4. **`let` 声明不能出现在 `else` 分支**：下层器报 unsupported atomic expression；把局部变量上提为函数头
   的 `let` + `set`。
5. **`if/else` 的某分支内含另一个 `if/else`**：下层器报 unsupported atomic expression；改为把越界检查
   前移到调用点 + 单层 `while + if/else` 的辅助函数 `match_bytes_ci_at`。
6. **`sico.text.replace` 类型检查通过但不发射**（unsupported stdlib intrinsic）→ 自实现
   `text_replace`（字节级、全部不重叠、ordinal），与 .NET `String.Replace` 语义一致。
7. **用户函数返回 `Result` 不能在调用点 `match`、返回 record 不能投影字段** → 所有用户辅助函数返回
   简单类型 + 哨兵（`u64_max` / `""`）；`assert_current_route` 以 8 个独立 `Text` 参数接收路线文本
   （`RouteTexts` 记录无法投影），成功返回 `""`。

## 4. 关键决策：燃料预算

- **现象**：默认 `RunnerLimits::default().fuel = 10_000_000` 下，两 port 均以
  `{"class":"resource-limit.fuel","detail":"FuelExhausted","exit":125}` 失败——step-0124 的
  `contains_ci`/`contains_ws_plus` 对每个 plan、ROADMAP、路线文本做全字节扫描（外加 `-SelfTest`
  十个 `text_replace` 在 ROADMAP/路线文件上的变异），10M 远远不够。
- **测量**（2026-12-21，worktree 真实仓库）：
  - v1：45M → `FuelExhausted`；50M → 正常 OK（exit 0）。实测需求 ≈50M。
  - step-0124（非 self-test）：2.2B → `FuelExhausted`；2.4B → OK。实测需求 ≈2.3B。
  - step-0124（`--self-test`）：4.0B → `FuelExhausted`；4.5B → OK。实测需求 ≈4.5B。
- **裁决**：对等测试经 runner CLI 显式传 `--fuel`：`V1_FUEL = 500_000_000`（≈10× 实测）、
  `STEP_FUEL = 8_000_000_000`（≈3.5× 实测 / ≈1.8× self-test 实测）。这是合法显式有界资源选择
  （与 `comment_discipline_parity.rs`、`fs_dir_source.rs` 同模式）。`--fuel` 只覆盖 `limits.fuel`，
  `timeout` 保持默认 10s——墙钟 10s 仍是硬上界。预算只作上限，实测墙钟：v1 ≈0.1s、
  step 真实仓库 ≈0.66s、step `-SelfTest` ≈1.6s，从未把预算跑完。

## 5. 已记录偏差（scoped）

- **记录/Result 用户函数与字段投影**（下层器约束，见 §3 第 7 条）：这是**如何连线**的差异而非断言
  或判决差异——8 个路线文本经独立参数传入，`Assert-CurrentRoute` 的每个检查逐条复现。
- **`+`/`let`-in-else/嵌套 if-else**（下层器约束，见 §3 第 1/4/5 条）：均为纯实现细节，不改变任何
  检查的语义或判决。
- **无 regex 引擎**：8 个形态用固定已知的字节扫描器复现（见 §2）。形态固定（守卫只匹配这几种），
  故不做通用正则；每处扫描器的可接受集合与对应 .NET 正则一致（`\s` = {9–13,32}；`\.`/`\(` 转义为
  字面量；`(?m)^` 行首；`(?s)` DOTALL 取首次出现至串尾）。
- **stdout 行尾**：参考在 Windows 文本模式下写 `\r\n`；port 输出 `\n`。对等测试经 `str::lines()`
  归一化（丢弃行尾与末行换行），行级一致；LF 主机上原始字节亦一致。
- **stderr 格式（step-0124）**：参考 `validate-step-0124.ps1` 用未捕获 `throw`，PowerShell 写多行错误记录
  （消息 + 位置 + CategoryInfo）；port 写单行 `STEP_0124_FAIL: <消息>`。消息文本相同；step FAIL case
  只断言消息文本同时出现在两侧 stderr（记录格式不同，不断言逐行）。
- **stderr 格式（v1）**：参考 `validate-v1-version-single-source.ps1` 把全部断言包在 `try/catch` 里，
  `catch` 写单行 `V1_VERSION_SINGLE_SOURCE_FAIL: <消息>`（与 port 字节一致，仅行尾 `\r\n` vs `\n`）；
  v1 FAIL case 断言两侧 stderr **全行对等**（`str::lines()` 归一化后逐行一致、恰 1 行、含消息文本）。
- **非 UTF-8 源（有意 fail-closed 偏差：reference 0 vs port 1）**：参考
  `[IO.File]::ReadAllText(…, UTF8)` 与 `Get-Content -Raw -Encoding UTF8` 用 U+FFFD 替换无效字节并正常返回
  （exit 0、OK 行）；port `is_utf8` 为假则 fail-closed（exit 1、stdout 空）。这是**有意引入的安全方向
  判决偏差**（AGENTS.md §3：不可信输入默认拒绝），**不是对等**。已复现：v1 给
  `docs/user-guide/INSTALLATION.md` 追加 0xFF 0xFE → 参考 exit 0 `V1_VERSION_SINGLE_SOURCE_OK …` /
  port exit 1 `V1_VERSION_SINGLE_SOURCE_FAIL: version marker in docs/user-guide/INSTALLATION.md expected
  exactly 1 occurrence(s), found 0`；step 给 `docs/plans/strategy-review-replan-v1.md` 追加 0xFF 0xFE →
  参考 exit 0 `STEP_0124_OK …` / port exit 1 `STEP_0124_FAIL: M22 must follow current WP4 records
  rebaseline and freeze new SOA expansion`。该偏差由对等测试 `doc_contract_parity_non_utf8_divergence`
  以 fixture 断言（对等断言无法覆盖）；真实仓库 + 5 v1 + 11 step + 10 `-SelfTest` 语料全部 UTF-8，
  对等不受影响。
- **测试专用：`\\?\` 前缀**：Rust `canonicalize` 在 Windows 产出 `\\?\D:\…` 动词路径，PowerShell
  的 .NET `ReadAllText` 拒绝其为非法路径字符。对等测试的 `repo_root()` 剥掉 `\\?\` 前缀，使 oracle
  与 runner 都看到普通盘符路径（真实仓库 case 必需；变异语料用 `temp_dir()` 无此前缀）。
- **`-SelfTest` 变异“未生效”分支**：参考对未生效变异抛 `self-test mutation did not apply: <name>`；
  port 亦返回该消息（`run_self_test` 先比对 `text_replace` 结果与原文本）。真实仓库 10 个变异全部
  生效，故该分支在语料内不触发。

## 6. 验证命令与结果

运行环境：Windows 主机；PowerShell oracle = `powershell.exe`（Windows PowerShell 5.1，无 `pwsh`）；
runner workspace 独立工具链（MSVC 1.100.0）；`sico` 编译链 = `$RUSTUP_TOOLCHAIN` GNU 1.100.0。

| # | 命令 | 结果 |
|---|---|---|
| A | `sico check tests/end-to-end/m27-v1-version-single-source.sico` | **EXIT 0**：`check ok (syntax + semantics)` |
| B | `sico build --profile script-v0 --output … m27-v1-version-single-source.sico` | **EXIT 0**：组件构建成功 |
| C | `sico check tests/end-to-end/m27-step-0124-contract.sico` | **EXIT 0**：`check ok (syntax + semantics)` |
| D | `sico build --profile script-v0 --output … m27-step-0124-contract.sico` | **EXIT 0**：组件构建成功 |
| E | `cargo test --test doc_contract_parity`（runner workspace） | **EXIT 0**：4/4 通过 |
| F | `cargo test --test bootstrap_bundle`（runner workspace） | **EXIT 0**：4/4 通过（含新源登记完整性断言） |
| G | PowerShell oracle 两守卫在真实仓库 | **EXIT 0**：`STEP_0124_OK …`、`V1_VERSION_SINGLE_SOURCE_OK …` |
| H | 两守卫 `-SelfTest` 在真实仓库 | **EXIT 0**：`STEP_0124_NEGATIVE_OK …` + OK 行 |
| I | `tools/verify.ps1 -Scope docs`（Windows PowerShell 5.1） | **VERIFY_OK**（见 §9 注） |

- E 的 4 个测试：`doc_contract_parity_real_repo`（两守卫真实仓库 + step `-SelfTest`，行级对等，
  预期由 oracle 推导而非硬编码）、`doc_contract_parity_v1_mutation_corpus`（5 case，每 case 独立临时树）、
  `doc_contract_parity_step_mutation_corpus`（11 case，每 case 独立临时树）、
  `doc_contract_parity_non_utf8_divergence`（非 UTF-8 fixture：断言有意 fail-closed 偏差 reference 0 vs
  port 1，见 §5）。E 编译 port 走进程内
  `sico_cli::run`，spawn 真实 `sico-runner` 二进制；无 PowerShell 时跳过（oracle 缺席无法证明对等）。
- F 的 `frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle` 断言每个 `tests/end-to-end/**`
  源都在冻结清单或 post-freeze 批次中——本片新源登记后全绿；若漏登记该测试即红（负控制成立）。

## 7. 判决对等表

比较：退出码精确一致；stdout 经 `str::lines()` 逐行一致（归一化 `\r\n`/`\n` 与末行换行）；FAIL case 另断言
stderr——v1 为**全行对等**（两侧同为单行 `V1_VERSION_SINGLE_SOURCE_FAIL: <消息>`），step 为消息文本同时
出现在两侧（参考为未捕获 `throw` 的多行错误记录，格式不同，见 §5）。

非 UTF-8 源**不在**本表内：那是有意的 fail-closed 偏差（reference 0 vs port 1），由
`doc_contract_parity_non_utf8_divergence` 单独断言，不是对等 case；真实仓库 + 5 v1 + 11 step +
10 `-SelfTest` 语料全部 UTF-8，对等不受影响。

| case | 参考退出 | port 退出 | stdout | 对等 |
|---|---|---|---|---|
| v1 真实仓库 | 0 | 0 | `V1_VERSION_SINGLE_SOURCE_OK …` | ✅ 行级 |
| step 真实仓库 | 0 | 0 | `STEP_0124_OK …` | ✅ 行级 |
| step 真实仓库 `-SelfTest` | 0 | 0 | `STEP_0124_NEGATIVE_OK …` + OK 行 | ✅ 行级 |
| v1: duplicate-version | 1 | 1 | 空 | ✅（消息 `…expected exactly 1 occurrence(s), found 2`） |
| v1: bad-semver | 1 | 1 | 空 | ✅（`workspace version is not a semver literal`） |
| v1: version-literal-in-doc | 1 | 1 | 空 | ✅（`hardcodes the authoritative version`） |
| v1: installer-gate-changed | 1 | 1 | 空 | ✅（`installer version gate`） |
| v1: cli-literal-version | 1 | 1 | 空 | ✅（`derived sico --version source`） |
| step: plan-deleted | 1 | 1 | 空 | ✅（`missing application roadmap plan: M27-…`） |
| step: plan-section-removed | 1 | 1 | 空 | ✅（`is missing section: Non-goals`） |
| step: plan-step-reserved | 1 | 1 | 空 | ✅（`must keep implementation STEP numbers unreserved`） |
| step: roadmap-heading-renamed | 1 | 1 | 空 | ✅（`roadmap milestone missing or out of order: ## M27:`） |
| step: roadmap-m27-blocking | 1 | 1 | 空 | ✅（`M27 must remain non-blocking …`） |
| step: index-unlinked | 1 | 1 | 空 | ✅（`plan is not linked from both indexes: M27-…`） |
| step: adr15-needle-removed | 1 | 1 | 空 | ✅（`ADR-0015 missing bootstrap contract: cold and warm wall time`） |
| step: m22-entry-line-removed | 1 | 1 | 空 | ✅（`M22 plan must record bootstrap ADR-0015 entry condition closure`） |
| step: adr17-status-changed | 1 | 1 | 空 | ✅（`ADR-0017 must record the accepted R0 Option A direction`） |
| step: m23-single-route | 1 | 1 | 空 | ✅（`M23 entry and sequencing must retain both implementation routes`） |
| step: m25-converter-gate | 1 | 1 | 空 | ✅（`M25 must separate release from project completion`） |

变异语料 = 复制真实仓库文件到临时树 + 一次注入变异（`.Replace` 语义，`str::replace`），每 case 先断言
`before` 存在且变异确实改变文件；PowerShell 副本放进临时 `tools/`、根 = 临时树；port 根参数 `.`。
step 语料另含路线文本 `docs/plans/strategy-review-replan-v1.md`（`Assert-CurrentRoute` 必需）。

## 8. 证据标签与诚实性核对

- **`internal-fixture`**：E（对等测试）在进程内构建 port 并 spawn 真实 runner，语料与真实仓库均在测试内
  驱动——判决对等由可复现测试证明，非人工目测。
- **`clean-room-consumer`**：F（bootstrap 登记）与 A–D（`sico check`/`build` 独立于对等测试）在 harness
  消费方验证 port 是合法脚本源、且被冻结语料边界接纳。
- **红线核对**：`tools/validate-step-0124.ps1`、`tools/validate-v1-version-single-source.ps1` 与
  `tools/verify.ps1` 未改（`git status` 确认仅 5 个交付文件变更）；无 native 逃生门；无新宿主授权；
  条目数与燃料均有界；确定性（同输入同输出——扫描不依赖目录顺序）。
- **下层器约束全部如实记录**（§3）：发现的 7 条 script-v0 下层限制均绕开并记录，其中
  「`+` 对 Text 通过 `check` 但无法 `build`」更正了此前只验证 `check` 的结论。

## 9. 未运行项 / 如实陈述

- **`tools/verify.ps1 -Scope docs`**：已运行（表 I）——**VERIFY_OK**（validate-step-0124、
  validate-v1-version-single-source、user-guide switcher、status-truth guard、`git diff --check`、
  validate-release-gate-contract）。注：本片新增 `tests/end-to-end/*.sico` 不影响文档契约断言；`git diff
  --check` 覆盖新增文件空白。
- **`cargo test` 全量 runner 套件**：本片只跑受影响目标（E/F）。未声称全量绿——M27 前序证据
  （STEP-0743 §4）记载 runner 套件存在需先构建 process-provider 夹具的前置条件与既有噪音；本片改动
  不触碰 process/selfhost 自举目标，故未重跑全量。
- **根 workspace**：本片只新增 `tests/end-to-end/*.sico` 与 runner 测试，未改根 workspace 源码；
  根 workspace 的 `cargo fmt`/`clippy` 对新增 `.sico` 不适用（非 Rust）。port 经 `sico check`（A–C）
  与 `sico build`（B/D）验证。
