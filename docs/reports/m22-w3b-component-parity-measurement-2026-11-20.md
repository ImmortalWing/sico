# M22 W3-b 真值测量：42 条 accepted 语料的组件级 guest↔Rust 差分（2026-11-20）

> - 性质：**纯测量片，零产品源码改动**；未翻任何门、未重冻结任何冻结语料、未 commit/push
> - STEP：[STEP-0642](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0642-m22-w3b-component-parity-measurement.md)
> - 工件：`selfhost/w3b-component-parity-v1.json`（schema `sico.m22.w3b-component-parity.v1`，42 条逐条记录）
> - 验证器：`tools/measure-m22-w3b-components.py` + 测试 `w3b_measure_accepted_corpus_component_parity`（`#[ignore]`）

## 1. 结论先行

把 M22 门 2 的具名缺口「**语料覆盖 0 条**」从推测变成 **42 条逐条具名清单**。测得：

| 轴 | 数量 | 说明 |
|---|---|---|
| `component-equal` | **2 / 42** | guest 组件 == Rust 生产输出，Validator 通过：`script-echo` / `script-reject` |
| guest 前端 typed refusal | **39 / 42** | 11 CALL-TARGET / 8 MATCH-SHAPE / 6 CALL-TYPE / 5 CONSTRUCT-VALUE / 3 unsupported-codegen-shape / 2 EXPRESSION / 各 1 GWPACK-OTHER、CALL-ARITY、RETURN-TYPE、CALL-SHAPE |
| Rust 拒绝 | **1 / 42** | `for-loop-collections.sico` = E2029（for 变量出域），来自并发 RFC-0059 的语义变更 |
| 冻结 digest 漂移 | **42 / 42** | 所有 `frozen_component_sha256` 已过期（见 §3），测量器如实报告，从不静默重基线 |

> **W3-b 出口判据（guest == Rust == frozen sha + Validator）当前 2/42 满足。** 本片不翻门、不宣告闭合。

## 2. 三个具名发现

1. **guest 前端形状前沿是主体缺口（39/42）**：拒绝身份全部是 M22 长期登记的自举形状门（`ERR:E-SH-IR-CALL-TARGET` = 内建白名单、`MATCH-SHAPE` = 匹配路由、`CALL-TYPE`/`CONSTRUCT-VALUE` 等）。这与 handoff/STEP-0534/0536/0608 的既有判读一致；本片的新增价值是**把它们钉到 42 条真实语料的具体路径**，而不是合成 fixture。
2. **冻结语料整体过期（42/42 digest 漂移）**：`script-build-corpus-v0.json` 冻结于 2026-09-24（commit `550059a`）。**2026-11-27 取证订正**：旧归因“batch4 enum 段变更”不成立；`9aa8eca` 与 `94ea1fa` 前后对同一 42 条源码产出的 Component SHA **42/42 相同**，batch4 checkpoint 不是这批 Component 漂移的原因。冻结源码在冻结编译器下用 Rust 1.98 与 1.100 构建均得到 42/42 冻结 SHA；Rust 1.100 构建的冻结编译器直接编译当前源码仍得到 42/42 冻结 SHA，排除工具链和依赖源码上下文。`e963872` 的父提交 `e1e73ec` 仍复现 42/42，而 `e963872`（STEP-0351）把每个 Script 组件的固定线性内存从 1024 页改为 2048 页后，42/42 同时漂移；当前组件经后续后端演进已声明 33792 页。故首个全量漂移边界是 Rust 后端合同变更；当前 digest 还包含后续变化，不能只归因于内存。漂移不是 guest 缺陷或测量器 bug，重冻结须 owner 授权并版本化。
3. **一条 accepted 语料被 E2029 误拒（1/42）**：`for-loop-collections.sico` 的精确诊断为 `44:37`，指向第二个 `for k in s2:` 循环体内的 `k`（[源码](../../tests/end-to-end/for-loop-collections.sico#L43)）。它不是循环结束后读取：第二个 `for` 已重新绑定 `k`，但 `sico-semantics` 的 `escaped_for_bindings` 按名称全局保存第一个循环的出域绑定，进入第二个循环时未清除或遮蔽，导致后续循环体读取被误报。故这是 RFC-0059 实现缺陷，不是 accepted/refused 语义归属待裁决项。

以上三项中，前两项需 owner 决策（逐族实现、授权版本化重冻结）；第三项已有精确实现归因，应修复 E2029 的重绑定误报后复测，不得把它登记为语言语义冲突。

## 3. 诚实收窄

- `frozen-drift` 是**冻结工件相对当前 oracle 的状态**，不是 guest 失败；`component-equal` 判据始终要求三方（guest、Rust、frozen）字节一致，本片未降低判据。
- 2 条 `component-equal` 的 guest 与 Rust sha 相同（`script-echo` 981 B / `script-reject`），但 frozen sha 仍为旧值 ⇒ 严格按判据它们记 `component-equal`（guest==Rust+Validator），但 `frozen_digest=frozen-drift` 单列；二者不矛盾。
- 测量器初版把源文件复制到临时目录导致 `modules-report/main.sico` 的 `use math_util` 找不到（伪 `rust-refused:E8004`）；已修为在源原路径 build，重测该条为真实 guest 拒绝 `ERR:E-SH-IR-CALL-TARGET`。初版还把 guest 空组件（sha `e3b0c442`）误并入 digest 漂移，已拆成独立 `axis_verdict` / `frozen_digest` 两字段。
- 本机 MSVC + repo-local msys2 binutils，`internal-fixture` 证据；未翻任何 M22 门，M22 overall 仍 NO-GO。

## 4. 2026-11-27 全量冻结重放补充

冻结 commit `550059a` 的编译器用 Rust 1.100 构建后，直接对当前 235 条源码重放，**235/235 verdict、235/235 diagnostic IDs、235/235 diagnostic SHA、42/42 accepted Component SHA** 全部复现冻结 manifest；冻结源码分别用 Rust 1.98/1.100 构建编译器时，42 条 Component 也全等。这同时排除工具链、构建目录和依赖源码上下文。

当前编译器重放同一 235 条源码则为 **234/235 verdict 相同**：`for-loop-collections.sico` 因 `E2029` 从 accepted 变 refused；193 条冻结拒绝中 58 条 `LEXICAL`→`E1013`，77 条 diagnostic SHA 变化。41 条当前 accepted 双构建逐字节稳定且通过 validator，但 0/41 匹配冻结 Component SHA。完整取证与处置边界见 [STEP-0642 §7](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0642-m22-w3b-component-parity-measurement.md#7-2026-11-27-冻结漂移取证补充)。
