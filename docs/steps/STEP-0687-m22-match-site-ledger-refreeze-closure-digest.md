# STEP-0687 — M22：W5 辅助函数扩张 closure 后的 503 站账本诚实重冻结

> status: implementation + full-suite verification complete（全量固件测量 1 轮，不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-01 · evidence: `internal-fixture`

## 1. Objective

收口 `STEP-0685` / `STEP-0686` 遗留的账本失效：这两个 STEP 都基于 `census --check` 的 `LEDGER_CURRENT` 判定「无需重冻结」，但全量 `selfhost_compiler` 套件实测在 `MS-025` 失败。本步用一次全量固件测量 + `census --update` 把 503 站账本重新冻结到当前源，并把「为什么 `--check` 看不出来」写成可复用的判据。

## 2. Context and evidence

- 失败实证（全量套件单实例，`--test-threads=1`，7,782.69 s）：**295 passed / 1 failed / 15 ignored**，唯一失败
  `sico_compiler_reproduces_the_frozen_match_site_ledger` at `tests/selfhost_compiler.rs:11371`：
  `MS-025: the compared source digest of parser.sico:gw_intrinsic_call_packed`
  `left (measured) = 531effbee320cb73f6b130b2c78498fe23e044b8fdf4b8e51e454d42c9387ccb`
  `right (ledger) = 120ac65806f8f827b127e46f6e75a6d6618e68b1d83a459ee0606a4698fb2960`
- 根因（两类漂移，都不是本步引入的新站点）：
  1. **closure 级 digest**：`source_sha256` 不是单函数哈希，而是该组「匹配闭包」的文本摘要（受 `MATCH_CLOSURE_FUNCTION_LIMIT` = 256 fn / 1 MiB 约束）。`STEP-0685`（`gw_condition_early_arm_packed` + `gw_bytes_equal_condition_packed`）与 `STEP-0686`（`gw_chain_field_argument_packed`）把 3 个新函数接入调用图，**新函数进入 45 个既有组的闭包** ⇒ 45 组 digest 全变，而源文件里没有任何匹配站点移动。
  2. **行号**：`STEP-0681`（`while_call_rhs_packed` +16 行）与 `fixed_literal_or_delegated_packed` 委托臂（+8 行）是文件中部插入 ⇒ 相对 HEAD 冻结版有 **465 站行号漂移**（+16 / +24 两段），这部分在 `STEP-0684` 已重冻结过，本步只是同表刷新。
- 实测统计（HEAD 账本 vs 本步重冻结账本，503 站逐条比对）：`ids 503 / 503`、`head/function 移动 0`、`line 移动 465`、`function_line 移动 458`、`source_sha256 变化 279`（对应 45 个闭包组）、`verdict 变化 25`。
- **`census --check` 为何失效（诚实登记）**：`--check` 把 `enumerate_sites()`（现场重算行号/head）+ `actual.json`（**上一次**测量报告）+ 旧账本三者拼出应有文本再比字符串。源改变后，只要行号没漂（本片两处都是文件尾部追加），拼出的文本就与账本恒等 ⇒ 打印 `LEDGER_CURRENT`。**它能发现行号/站点漂移，不能发现 closure digest 陈旧。**唯一能发现的是重新测量的固件测试本身。

## 3. Scope

只改 `selfhost/match-component-coverage-v1.json`（`census --update` 生成）与文档（本 STEP + `STEP-0685`/`STEP-0686` 的结论更正 + `docs/steps/README.md` + `docs/STATUS.md`）。不改 `selfhost/parser.sico`、`codegen.sico`、Rust oracle、冻结语料、七门、ADR-0015。

## 4. Options and decision

- 选项 A：把 3 个新函数从调用图里摘出去以保住旧 digest —— **不采用**。它们正是 `STEP-0685`/`STEP-0686` 的修法本体，摘掉等于回退功能。
- 选项 B：改 `census --check` 让它自己重测 —— **不采用**。`--check` 是文档侧秒级守卫，重测是固件测试的职责（7,782 s）；把重测塞进 check 会让每次文档校验都跑两小时。
- 选项 C（采用）：用**同一份全量测量报告**（21:44 写入的 `actual.json`，126 组全覆盖，源文件 mtime 19:36 早于报告，故报告与当前源一致）执行 `census --update` 重冻结，然后用重测确认。

## 5. Changes

- `selfhost/match-component-coverage-v1.json`：`LEDGER_WRITTEN sites=503 pending=0`；行号 465 站刷新、`source_sha256` 279 站刷新、`scalar_ir` 组 25 站的 `closure-too-large` 计数由 `178fn/1077069B` 变为 `179fn/1080001B`（**+1 fn = `gw_chain_field_argument_packed`，+2,932 B；verdict 类别仍 `closure-too-large`，无类别迁移**）。`rule` 字段未改（站点集合未变）。
- `docs/steps/STEP-0685-…md` §6、`docs/steps/STEP-0686-…md` §6：追加更正标注，把「本片无需重冻结」改判为「本片使 45 组闭包 digest 失效，已由 STEP-0687 重冻结」。
- `docs/steps/README.md`、`docs/STATUS.md`：登记本步，并把 M22 行里「503 站账本无需重冻结」的表述改为指向本 STEP。

## 6. Validation

- `python tools/census-m22-match-sites.py --update` → `LEDGER_WRITTEN sites=503 pending=0`。
- `python tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=503`，exit 0。
- 定向固件测量（受影响组）：`SICO_M22_MATCH_GROUPS=gw_call_chain_packed,gw_condition_packed cargo test --test selfhost_compiler sico_compiler_reproduces_the_frozen_match_site_ledger -- --test-threads=1` → **1 passed / 0 failed / 310 filtered（194.66 s）**。
- 全量套件重测（`cargo test --test selfhost_compiler -- --test-threads=1`，`D:\SorftWare\sico\runner\sico-runner`，`$USERPROFILE/.cargo/bin/cargo.exe`）→ **296 passed / 0 failed / 15 ignored，7,943.44 s**（重测而非复用报告；上一轮同一命令 295 passed / 1 failed / 7,782.69 s，唯一失败即 `MS-025`）。
- `git diff --check` → 净。

## 7. Metrics

账本站点数 503 不变；组数 126 不变；`pending=0`；`head`/`function` 身份零移动；verdict 类别零迁移；`scalar_ir` 闭包 1,077,069 B → 1,080,001 B（+0.27%）、178 → 179 fn，仍 > 1 MiB ⇒ 继续凭 whole-file IR pin（`sico_guest_arena_accommodates_full_parser_selfhost_input`）见证，不冒称组件轴已测。

## 8. Risks and follow-ups

- **判据升级（须写进后续手记）**：判定「账本是否仍新鲜」不能只跑 `census --check`；只要改动新增/删除了**函数**（哪怕追加在文件末尾、行号零漂移），就必须假定 closure digest 已失效，并以固件重测为唯一判据。`--check` 的语义应理解为「站点枚举与行号一致」，不是「账本新鲜」。
- 每轮全量重测 ≈ 2 h（本轮 7,782.69 s / 上轮 7,483 s + 7,422 s），W5 后续每次新增辅助函数都会再次触发；若要降低成本，可考虑给 `census` 增加「按组局部重测 + 局部写回」模式（尚未做，属独立 STEP）。
- 未翻任何门；未 commit/push。
