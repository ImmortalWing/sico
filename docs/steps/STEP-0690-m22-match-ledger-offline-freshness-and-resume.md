# STEP-0690 — M22：账本离线新鲜度判据、断点续测与去重建收口

> status: implementation + incremental re-freeze + offline verification complete（不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-02 · evidence: `internal-fixture`

## 1. Objective

把 STEP-0687/0688/0689 暴露的四个结构性缺陷一次性收口：**反复全量测量、反复重编、假绿灯、行号当身份**。目标是让源码改动后的账本刷新走"离线判脏 → 只测脏组 → 可中断续测 → 离线复核"，只有测量算法/判据本身变化时才需要一次权威全量重测。

## 2. Context and evidence

- STEP-0687：新增文件尾函数改了 45 组闭包摘要，`census --check` 仍报 `LEDGER_CURRENT`，全量固件测试 295 passed / 1 failed（MS-025），重冻结后 296 passed。
- STEP-0688：中部插入 12 行使 465 站行号漂移，测试在测量前的结构断言 `MS-415` 退出（381 s），必须先刷行号再测量。
- STEP-0689：`SICO_M22_MATCH_DIRTY_ONLY=1` 让中间测量轮只跑脏组（实测 10/126），但 `census --check` 仍是假绿灯、行号身份仍在默认路径、账本被 `include_str!` 嵌入导致每次写入都重编测试目标。
- 本步先离线复刻 Rust 的 `match_sico_functions` / `match_sico_callees` / `match_sico_closure` / `match_sha256`（常量直接从固件源码读取，不手抄），对当前 126 组逐组重算：**116 组摘要一致、10 组确实陈旧**，与 STEP-0689 的脏组干跑名单逐项相同。这是把离线计算提升为权威新鲜度判据的证据。

## 3. Scope

只改 `tools/census-m22-match-sites.py`、`tools/verify.ps1`、`runner/sico-runner/tests/selfhost_compiler.rs` 与文档。不改闭包 bound（256 fn / 1 MiB）、verdict 判定算法、Rust oracle、冻结语料、七门或 ADR-0015。账本新增根字段 `measurement_epoch` 与逐站同名字段；其余 503 站身份、行号、摘要字段语义不变。

## 4. Options and decision

- 选项 A：让 `--check` 每次调用固件测量 —— 不采用。仍是 2 h，且把文档守卫变成慢命令。
- 选项 B：只保留 STEP-0689 的脏组测量 —— 不够。脏组检测正确不等于账本新鲜，`--check` 会继续误报绿灯。
- 选项 C（采用）：四件事一起做：
  1. `--check` 离线重算每组闭包摘要/bound reason，并对 503 站逐字段比对，成为真正的新鲜度判据；
  2. `--update` 只接受摘要仍匹配的测量报告，陈旧报告直接 `ACTUAL_STALE` 拒绝，因此报告时间戳与文件名不再可信；
  3. 账本从 `include_str!` 改为运行时读取，行号退出固件身份判定（仍由 `census --check` 检查并由 `--update` 刷新），消除中部插入的"白跑一轮"；
  4. 脏组测量可按已记录证据断点续测，中断后不重跑已完成组；`measurement_epoch` 把"源码变化"与"测量算法变化"分开，后者才强制权威全量重测。

## 5. Changes

- `tools/census-m22-match-sites.py`：
  - 新增 `sico_functions` / `sico_callees` / `sico_closure` / `expected_evidence` / `validate_actual`，逐行镜像固件辅助函数；预lude、RUN、闭包 bound、epoch 均从 `selfhost_compiler.rs` 读取并缓存，杜绝两份常量漂移。
  - `--check`：结构字段（含 `line` / `function_line`）、verdict、三种摘要、`measurement_epoch` 全部比对，输出 `LEDGER_STALE reasons=N` 与样例；`LEDGER_CURRENT sites=503 groups=126 epoch=…` 才返回 0。
  - `--update`：先验报告再合并；拒绝 `ACTUAL_STALE`；继承组保持原证据，旧记录中摘要仍当前者一次性采纳 epoch（`adopted_legacy`）。
- `runner/sico-runner/tests/selfhost_compiler.rs`：
  - `MATCH_COVERAGE_LEDGER` 改为 `match_load_ledger()` 运行时读盘；新增 `MATCH_MEASUREMENT_EPOCH` 并在账本测试中断言。
  - 删除 `function_line` / `line` 身份断言与 `MatchSicoFunction.line` 字段；参数数、head、labels、case_shape、函数存在性断言保留。
  - 脏组模式新增 `match_expected_evidence` / `match_report_measured`：`actual.json` 中摘要仍匹配的组直接跳过，剩余组为空时提前返回，避免空报告覆盖进度。
- `tools/verify.ps1`：新增 `-Scope match`，一条命令跑离线账本新鲜度检查。

## 6. Validation

- 离线复刻对账：`groups=126, ok=116, mismatch=10`，与 `SICO_M22_MATCH_DIRTY_DRY_RUN` 的 10 组名单逐项一致。
- `python tools/census-m22-match-sites.py --check`（改 epoch 前）→ `LEDGER_STALE sites=503 reasons=58`，逐条指向 9 组摘要与 1 组 bound reason。
- `python tools/census-m22-match-sites.py --update` → `LEDGER_WRITTEN sites=503 pending=0 measured=43 adopted_legacy=351`；随后 `--check` 仍 `LEDGER_STALE reasons=116`（58 条证据 + 58 条对应 epoch），只剩真实脏组。
- `cargo test --no-run --test selfhost_compiler` → 编译通过（35.93 s / 47.28 s）；空转重跑 1.76 s。账本写入不再触发重编。
- `SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_DIRTY_DRY_RUN=1 …` → `10 of 126 groups dirty`，1 passed，4.03 s。
- 首次脏组测量 10 分钟完成 5 组后被超时终止，部分报告保留 5 组；续测跳过这 5 组（`5 groups remain after resume`），再测剩余 5 组（405.40 s）。旧二进制在测量结束时仍用旧账本做断言而报 `MS-415`（**测量模式应只产报告，已改为测完即返回**）；新二进制下稳态 `--check` 后脏组模式 `0 of 126 dirty`，1 passed / 4.27 s。
- 合并 10 组报告（5 已完成 + 5 续测，按 path/function 去重）→ `census --update` = `LEDGER_WRITTEN sites=503 pending=0 measured=10 adopted_legacy=0` → `census --check` = `LEDGER_CURRENT sites=503 groups=126 epoch=sico-m22-match-harness-v1`。
- 反向测试：把报告中一组 `source_sha256` 改为全零，`SICO_M22_MATCH_ACTUAL=stale-test.json python tools/census-m22-match-sites.py --update` → `ACTUAL_STALE … != current e3dc697ba5ca`，exit 1；账本随后仍 `LEDGER_CURRENT`。
- 稳态回归：脏组模式 1 passed（4.27 s）；整文件 pin **8 passed / 0 failed（8.37 s）**；两条投影测试 **2 passed / 2（7.10 s）**；`tools/verify.ps1 -Scope match` → `VERIFY_OK`（4.6 s）；`-Scope docs` → `VERIFY_OK`（STEP_0124_OK + git diff --check 净）。
- 增量路径复核（同日，无源码/账本改动）：`cargo test --no-run --test selfhost_compiler` → `Finished test profile in 1.61 s`（整条命令 2 s）；`cargo test --test selfhost_compiler projection_argument_lowers_to_project -- --test-threads=1` → **2 passed / 310 filtered，7.42 s**（整条 10 s）；`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_DIRTY_DRY_RUN=1 … sico_compiler_reproduces_the_frozen_match_site_ledger` → **0 of 126 groups dirty，4.02 s**（整条 6 s）；`python tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=503 groups=126 epoch=sico-m22-match-harness-v1`。
- **未重跑 2 h 全量固件测试**：本轮没有修改闭包 bound、verdict 算法、Rust oracle 或被测 `selfhost/*.sico`（账本只按当前摘要刷新 10 组）。其余 116 组的证据由上一轮权威全量测量产生，离线摘要相同 + epoch 相同 ⇒ 确定性下 verdict/IR/Component 摘要不变；这取代的是"每次改源码都全量"，不取代"epoch 变化或门复审时全量"。

## 7. Metrics

离线 `--check` 秒级完成（无需 guest/Rust oracle）；中间测量从 126 组降到 10 组（≈8%），并可中断续测；账本写入不再触发 17k 行测试目标重编；行号漂移不再导致预断言白跑。

增量路径的常用命令（在 `runner/sico-runner/` 下执行，实测值为无源码改动时的空转/窄测）：

| 目标 | 命令 | 实测 |
|---|---|---|
| 增量构建 | `cargo test --no-run --test selfhost_compiler` | 1.61 s（整条 2 s）；Cargo dev/test 默认增量 |
| 单个测试过滤 | `cargo test --test selfhost_compiler <filter> -- --test-threads=1` | 投影测试 2 passed / 310 filtered，7.42 s（整条 10 s） |
| 账本脏组干跑 | `SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_DIRTY_DRY_RUN=1 cargo test --test selfhost_compiler sico_compiler_reproduces_the_frozen_match_site_ledger -- --nocapture --test-threads=1` | 0 of 126 dirty，4.02 s（整条 6 s） |
| 账本新鲜度守卫 | `python tools/census-m22-match-sites.py --check`（或 `tools/verify.ps1 -Scope match`） | `LEDGER_CURRENT sites=503 groups=126` |

整文件 pin 用 `sico_compiler_lowers_full_` 过滤（8 个用例）；全量 `cargo test --test selfhost_compiler` 才是 296 用例 / ~2 h，只在 `measurement_epoch` 变化或门复审时运行。

## 8. Risks and follow-ups

- 退出/门复审仍保留一次权威全量固件验证的纪律：本步不取消它，只把"每改一次源码都全量"降为"epoch 变化或门复审才全量"。
- 离线判据与固件必须同步：两者常量都从 `selfhost_compiler.rs` 读取；若新增第四种闭包构造路径，需同时更新两侧镜像并 bump `MATCH_MEASUREMENT_EPOCH`。
- `measurement_epoch` 是人工常量；修改 `match_compare_site` / codegen oracle / verdict 算法而不 bump，会导致陈旧证据被继承。后续可考虑从固件源码片段自动生成 epoch。
- 未翻任何门；未 commit/push。
