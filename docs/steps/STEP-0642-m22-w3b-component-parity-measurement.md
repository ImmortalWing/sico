# STEP-0642 — M22 W3-b 组件级语料真值测量（42 条 accepted 逐条差分）

- 日期：2026-11-20
- 类别：measurement complete locally（**纯测量片，零产品源码改动、零冻结语料改动；未翻任何门、未 commit/push**）
- 关联：M22 门 2 `script-build-corpus-v0.json` 的具名缺口「语料覆盖 0 条」；报告 [`m22-w3b-component-parity-measurement-2026-11-20.md`](../reports/m22-w3b-component-parity-measurement-2026-11-20.md)

## 1. 问题

门 2 是 M22 七门中唯一 PARTIAL，其 ME-gap 明确写「37/42 条 accepted 语料组件级差分未做、语料覆盖 0 条」。W3-a（`formatter.sico` 组件级闭环，STEP-0626）与多块 `run` 缺口（STEP-0612）已落地 ⇒ W3-b 入口门槛满足。本片按 M22 计划 §3.3「真值测量片（T）先行」纪律，先把缺口变成逐条证据，不做产品代码改动。

## 2. 改动

1. **`runner/sico-runner/tests/selfhost_compiler.rs`**：新增 `#[ignore]` 测试 `w3b_measure_accepted_corpus_component_parity`，读冻结语料，对每条 accepted：
   - 源 `source_sha256` 与冻结值比对（源未漂移才继续）；
   - Rust 轴在**源原路径**跑 `sico build --profile script-v0`（保证同目录 `use` 模块可解析），输出字节 sha 与冻结 `component_sha256` 比对；
   - guest 轴跑 `--emit-component-hex`；
   - 判据分两字段：`axis_verdict`（guest==Rust + wasmparser::Validator）与 `frozen_digest`（冻结值是否漂移），逐条冲刷报告防止中断丢数据。
   - 支持 `SICO_M22_W3B_FILTER`（子集）/ `SICO_M22_W3B_REPORT`（输出路径）。
2. **`tools/measure-m22-w3b-components.py`**（新）：版本化封装，跑探针并汇总 verdict family；支持 `--report-only` 读纯数组探针输出或带 schema 的冻结工件。
3. **`selfhost/w3b-component-parity-v1.json`**（新）：42 条逐条冻结工件，含 schema、统计与诚实口径声明。

## 3. 验证与结果

- 单条 smoke（`script-echo`）：guest 981 B == Rust 981 B，同 sha `5169d04a…`，冻结值 `3e41db2f…`（旧）。
- 全量 42 条实测（`/d/SorftWare/sico/target/tmp/w3b-final.json`）：
  - `axis component-equal` **2**、`axis guest-domain` **39**、`axis rust-refused` **1**；
  - `frozen-drift` **42/42**；
  - guest 拒绝族：CALL-TARGET 11、MATCH-SHAPE 8、CALL-TYPE 6、CONSTRUCT-VALUE 5、unsupported-shape 3、EXPRESSION 2、其余各 1。
- 修掉两个测量器自造缺陷：①临时目录复制破坏多文件 `use`（`modules-report`）⇒ 改在源路径 build；②guest 空组件误并入 digest 漂移 ⇒ 拆 `axis_verdict` / `frozen_digest`。
- 编译：`cargo test --offline --test selfhost_compiler --no-run` 通过（含新 ignored 测试）。

## 4. 具名剩余工作（不属本片）

1. **guest 前端形状前沿 39 条**：全部是 M22 长期登记的自举形状门，需逐族实现片（M22 主体，非单片可闭）。
2. **冻结语料整体过期 42/42**：`script-build-corpus-v0.json` 冻结于 2026-09-24，其后 Rust oracle 输出因 batch4 enum 段变更 ⇒ 需 owner 授权重冻结；本片拒绝静默改冻结值。
3. **E2029 语义冲突 1 条**：`for-loop-collections.sico` 被并发 RFC-0059 合法拒绝，accepted 归属需 owner 裁决。

## 5. 未做 / 留后续

- 未推进任何门；门 2 仍 PARTIAL、门 3/4/7 仍 NO-GO、M22 overall 仍 NO-GO。
- 未触碰并发的 M5/STEP-0640、RFC-0059、M24 文件；未改 `selfhost/parser.sico` / `codegen.sico`。
- 未 commit/push。

## 6. 证据等级

internal-fixture / 本机快照（MSVC + repo-local msys2 binutils）。**未翻任何 M22 出口门。**
