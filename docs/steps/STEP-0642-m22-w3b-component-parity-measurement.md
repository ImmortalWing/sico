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
2. **冻结语料整体过期 42/42**：`script-build-corpus-v0.json` 冻结于 2026-09-24（commit `550059a`）。**2026-11-27 实测订正**：初稿把漂移归因于 batch4 enum IR 段不成立；`9aa8eca` 与 `94ea1fa` 前后对同一 42 条源码产出的 Component SHA **42/42 相同**，batch4 checkpoint 不是这批 Component 漂移的原因。冻结编译器分别用 Rust 1.98/1.100 构建后均复现 42/42 旧 SHA，且 Rust 1.100 的冻结编译器对当前源码也复现 42/42 旧 SHA，排除工具链与源码依赖上下文。`e963872` 的父提交仍为 42/42 旧 SHA，而 `e963872`（STEP-0351）仅把 Script 固定内存从 1024 页改为 2048 页后即 0/42；后续后端演进又把当前组件改为 33792 页。因此首个全量漂移边界是 Rust 后端合同变更，不是 guest 缺陷或测量器 bug；当前 SHA 还包含后续后端变化。需 owner 授权版本化重冻结，不得静默改冻结值。
3. **E2029 重绑定误报 1 条**：`for-loop-collections.sico` 的精确诊断为 `44:37`，指向第二个 `for k in s2:` 循环体内的 `k`（[源码](./../../tests/end-to-end/for-loop-collections.sico#L43)）。它不是循环结束后读取：第二个 `for` 已重新绑定 `k`，但 `sico-semantics` 的 `escaped_for_bindings` 按名称全局保存第一个循环的出域绑定，进入第二个循环时未清除或遮蔽，导致后续循环体读取被误报。故这是 RFC-0059 实现缺陷，不是 accepted/refused 语义归属待裁决项。

## 5. 未做 / 留后续

- 未推进任何门；门 2 仍 PARTIAL、门 3/4/7 仍 NO-GO、M22 overall 仍 NO-GO。
- 未触碰并发的 M5/STEP-0640、RFC-0059、M24 文件；未改 `selfhost/parser.sico` / `codegen.sico`。
- 未 commit/push。

## 6. 证据等级

internal-fixture / 本机快照（MSVC + repo-local msys2 binutils）。**未翻任何 M22 出口门。**

## 7. 2026-11-27 冻结漂移取证补充

- 快照：HEAD `2e2c4d48eebb47556aa6b7717a19fbb0ac1b0b59`，冻结 manifest SHA-256 `dd0104978e955673b3b5f29210961320b48e79428999ea84ab03b6059bbb87c9`。235 条源 SHA 全部与冻结值一致。
- 用 Rust 1.100 构建的冻结编译器 `550059a` 直接重放当前 235 条源码：**verdict 235/235、diagnostic IDs 235/235、diagnostic SHA 235/235、accepted Component SHA 42/42** 与冻结 manifest 相同。同一冻结源码分别用 Rust 1.98 与 1.100 构建编译器，42 条 Component 也全等；故工具链和构建目录/依赖上下文均被实证排除。
- 当前 Rust 编译器（binary SHA-256 `1512af9d28b0a28c4c4c86ab8e6a7c5ce70a2a6e0e2516923314ac877d7895e7`）重放 235 条：**234/235 verdict 相同**；唯一变化是 `for-loop-collections.sico` accepted→refused `E2029`。精确诊断为 `44:37`，位于第二个 `for k in s2:` 的循环体；实现把第一个循环出域的 `k` 永久保存在按名称索引的 `escaped_for_bindings` 中，第二个循环重新绑定 `k` 时未清除该记录，故属于重绑定误报，而非语义变化。193 条冻结拒绝中 **58 条 ID 由 `LEXICAL` 变为 `E1013`**，**77 条 diagnostic SHA 变化**（116 条不变）。41 条当前 accepted 连续两次构建逐字节相同、通过 `wasmparser::Validator`，但 **0/41 等于冻结 Component SHA**。
- `9aa8eca`（batch4 前）与 `94ea1fa`（batch4 checkpoint）对当前 42 条源码的 Component SHA **42/42 相同**；`94ea1fa` 与当前 HEAD 对仍 accepted 的 41 条也 **41/41 相同**。batch4 的 IR `enums` 段缺口是 guest 前端问题，不是本批 Rust Component digest 漂移原因。
- 本轮生成的 **668** 个 Component 文件（含重复构建）全部通过 `wasmparser 0.253.0` 验证。证据为 `internal-fixture`，本机 Rust 1.100 MSVC；未跑 GNU CI、未改冻结 manifest、未 commit/push。
- 处置建议：这不是“换 Rust 重编译即可”的工具链问题，而是 Rust oracle 合同已合法演进。E2029 一项应先修复重绑定误报并复测；随后由 owner 授权生成**新版本化基线**（绑定编译器/工具链/manifest SHA、全 235 条双构建、拒绝诊断与 validator 证据、独立 CI），保留 v0 供历史差分；不得静默覆盖旧 SHA。
