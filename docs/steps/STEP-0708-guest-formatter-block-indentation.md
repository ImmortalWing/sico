# STEP-0708 — guest formatter 的 while / for 块缩进修复

日期：2026-12-04。发现于 [STEP-0707](./STEP-0707-m25-gate3-gate6-verification.md) 的 runner 有界回归：`sico_formatter_matches_rust_on_every_accepted_source_and_is_idempotent` 在 118 条冻结语料之一 `tests/end-to-end/bit-ops-bitboard.sico` 失败。

## 1. 根因

`selfhost/formatter.sico` 的 `direct_close` 与 `close_code` 是块开合配对的双表：opener 的 token 类别必须映射到某个 id，`end <keyword>` 的第二个 token 必须映射回同一 id，块体才会增加缩进层级。两表都缺 `While` 与 `For`（`keyword_kind` 已把它们分别识别为 `While`/`For`），所以：

- `while …:` / `for … in …:` 之后不增加 depth；
- `end while` / `end for` 也不减少 depth；
- 块内语句被 formatter 以函数级缩进输出，与 Rust oracle 的 4 空格块体逐行不符。

实测首个红项：`bit-ops-bitboard.sico` 的 `while` 体 2 空格 vs oracle 4 空格；补 `While` 后推进到 `for-loop-collections.sico` 的 `for` 体 2 空格 vs oracle 4 空格；再补 `For` 后 118 条全绿。

## 2. 修法

仅改 `selfhost/formatter.sico`：

- `close_code`：`While → 11`、`For → 12`；
- `direct_close`：`While → 11`、`For → 12`。

id 11/12 未与既有 Record=1 / Enum=2 / Capability=3 / Resource=4 / Interface=5 / Match=6 / If=7 / Using=8 / Task=9 / Function=10 冲突。没有放宽任何断言，没有改 Rust formatter 或冻结语料。

## 3. 验证

- `cargo test --manifest-path runner/sico-runner/Cargo.toml --test selfhost_formatter`：**1 passed / 0 failed（2.59 s）**，覆盖 118 条 accepted 的来源逐字节相等与幂等、117 条 refused 的分类。
- `selfhost_compiler` 有界套件与 runner 有界全量回归结果见 §4 回填。
- 未改 `selfhost/parser.sico`（本片的账本不受影响）；未改 M22/M24 门、未 commit/push。

## 4. 收口数据

- `sico_compiler_emits_the_whole_formatter_component_byte_exactly` 因源码变化而红：Rust oracle 组件尺寸 `29091 → 29419`。按实测刷新该单一尺寸 pin 并注明 STEP-0708 后，**1 passed / 0 failed（37.64 s）**；guest 发射与 Rust 生产组件仍逐字节相等。
- `selfhost/corpus-v0.json` 不含 `formatter.sico`，冻结语料零改动；账本只覆盖 `parser.sico` 函数，本片不影响 `LEDGER_CURRENT sites=542 groups=135`。
- 有界 runner / selfhost_compiler 全量回归结果见 STEP-0707 §5。
