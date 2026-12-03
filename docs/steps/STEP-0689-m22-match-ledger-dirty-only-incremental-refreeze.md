# STEP-0689 — M22：账本重冻结的脏组增量测量（消除反复全量）

> status: implementation + dry-run verification complete（不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-02 · evidence: `internal-fixture`

## 1. Objective

解决账本重冻结"每改一次源码就全量跑两小时、还可能因行号断言提前白跑一轮"的问题。目标：**中间测量轮次只跑真正变化的组**，默认全量验证路径与判据保持不变。

## 2. Context and evidence

STEP-0687/0688 各经历一次全量 ~2 h（7,782 s / 7,943 s）或一次 381 s 的前置断言白跑。诊断出四个结构性缺陷：

1. 同一个固件测试兼任**回归断言**与**账本测量仪器**，测量靠副作用写 `actual.json`；
2. `census --check` 只做「站点枚举 + 行号 + 上次报告」文本自洽，**不测量**，会给出假绿灯（STEP-0687 已实证）；
3. `line` / `function_line` 被当成身份，中部插入 12 行就让测试在测量前挂掉（`MS-415`）；
4. 组级闭包摘要让任一函数增删污染几十组，看似必须全表重测。

关键可乘之机：`source_sha256` 在 `match_compare_site` 里是**闭包源文本的纯哈希**（`match_sha256(format!("{PRELUDE}{closure}\n{RUN}"))`），构造闭包只需解析函数文本与调用图，**完全不需要跑 guest 或 Rust oracle**。所以"哪些组变了"可以离线秒级判定；`SICO_M22_MATCH_GROUPS` + `census --update` 的部分报告合并能力早已存在，缺的只是自动找出脏组。

## 3. Scope

只改 `runner/sico-runner/tests/selfhost_compiler.rs`（新增脏组检测 + 一个 opt-in 环境变量分支）与文档。**不改**账本 schema、闭包 bound（256 fn / 1 MiB）、verdict 判定逻辑、Rust oracle、冻结语料、七门或 ADR-0015。默认（不设环境变量）路径逐条保留原有全部断言与全组测量。

## 4. Options and decision

- 选项 A：改 `census --check` 让它每次重测 —— 不采用。仍要 2 h，且把文档守卫变成慢命令。
- 选项 B：把 `line` 从身份里摘掉 —— **本步不做**。需要改账本 schema 与固件断言，属独立变更；本步先在测量模式下跳过行号断言，解决"白跑一轮"。
- 选项 C（采用）：新增 `SICO_M22_MATCH_DIRTY_ONLY=1` 测量模式：
  1. 离线对每组重算闭包文本哈希，与账本 `source_sha256` 比对；`closure-too-large` 组比对 bound reason；
  2. 只测脏组，写部分 `actual.json`；
  3. `census --update` 合并：测过的组刷新，未测组按构造保持字节相同而继承；
  4. 默认全量路径供出口/里程碑验证，不被替代。

## 5. Changes

- `runner/sico-runner/tests/selfhost_compiler.rs`：
  - 新增 `match_dirty_groups(groups, function_limit, byte_limit) -> Vec<String>`：复用 `match_sico_closure` / `match_sha256`，不调用 guest/Rust oracle；无源文件或 bound reason 变化时保守标脏。
  - 账本测试开头读 `SICO_M22_MATCH_DIRTY_ONLY`：测量模式下跳过 `function_line` 与 site head 行号断言（其余身份、参数数、head 内容和 labels 断言保留）。
  - 显式 `SICO_M22_MATCH_GROUPS` 仍可叠加收窄；脏组为空时断言失败，避免空跑冒充通过。
  - 验证循环：脏组模式下未测组跳过 outcome 断言（由 census 继承）。
  - `SICO_M22_MATCH_DIRTY_DRY_RUN=1`：只打印脏组名单即退出，零测量成本，用于检测逻辑自检。
- 文档：`docs/steps/STEP-0688` §6 追加工具升级说明；`docs/STATUS.md` 登记。

## 6. Validation

- `cargo test --no-run --test selfhost_compiler` → 编译通过。
- `SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_DIRTY_DRY_RUN=1 cargo test --test selfhost_compiler sico_compiler_reproduces_the_frozen_match_site_ledger -- --nocapture --test-threads=1` → **1 passed / 0 failed，3.88 s**：`10 of 126 groups dirty`（`straight_list_binary_packed`、`straight_list_length_packed`、`record_variant_function_ir`、`straight_environment_nested_fixed_pack`、`straight_environment_operand_pack`、`straight_environment_call_arguments_packed`、`straight_environment_expression_pack`、`straight_environment_fixed_operands_packed`、`straight_environment_function_ir`、`scalar_ir`）。10/126 ≈ 8% 的组，实测测量耗时预计从 ~2 h 降到分钟级。
- `cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1` → **8 passed / 0 failed**；账本测试默认路径的断言文本未改（仅用 `if !dirty_only` 包裹），其完整复跑由 `CgqA48` 后台任务承担，**本步不冒称该默认全量路径已绿**。
- `git diff --check` → 净。

## 7. Metrics

新增 1 个检测函数 + 1 个 opt-in 分支；默认路径零行为变化。干跑 3.88 s 得出 10/126 脏组（上两轮若用本模式，可省去 2 h × N 的中间测量）。

## 8. Risks and follow-ups

- **本步不是"取消全量验证"**：出口/门复审前仍须运行一次默认全量路径；dirty-only 只是中间测量轮。
- `census --check` 的假绿灯语义**尚未在本步修**；已由 [STEP-0690](./STEP-0690-m22-match-ledger-offline-freshness-and-resume.md) 升级为离线权威新鲜度判据（重算闭包摘要 + 503 站逐字段 + epoch）。
- `line` 身份仍未在本步去耦；已由 STEP-0690 从固件身份判定中移除，行号由 census 检查/刷新。
- 未翻任何门；未 commit/push。
