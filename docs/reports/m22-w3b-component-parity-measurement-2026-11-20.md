# M22 W3-b 真值测量：42 条 accepted 语料的组件级 guest↔Rust 差分（2026-11-20）

> - 性质：**纯测量片，零产品源码改动**；未翻任何门、未重冻结任何冻结语料、未 commit/push
> - STEP：[STEP-0642](./../steps/STEP-0642-m22-w3b-component-parity-measurement.md)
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
2. **冻结语料整体过期（42/42 digest 漂移）**：`script-build-corpus-v0.json` 冻结于 2026-09-24（commit `550059a`），其后 commit `94ea1fa` 改变了 Rust oracle 的 canonical IR 组件输出（batch4 enum 段相关）。实测每条源文件 `source_sha256` 与冻结值完全一致（源未变），而 `rust_component_sha256` 全部与冻结值不同 ⇒ 漂移来自 oracle 输出变更，非 guest 缺陷、非测量器 bug。
3. **一条 accepted 语料已被新语义合法拒绝（1/42）**：`for-loop-collections.sico` 在 for 循环外读取循环变量 `k`，被本会话并发落地的 RFC-0059 / E2029 拒绝。该语料在冻结时是 accepted，当前 Rust oracle 判 refused，属冻结语料与新语义的冲突。

以上三项均**不在测量片的处理权限内**：①需逐族前沿门实现片（M22 主体），②需 owner 授权重冻结冻结语料，③需 owner 裁决 accepted/refused 归属。

## 3. 诚实收窄

- `frozen-drift` 是**冻结工件相对当前 oracle 的状态**，不是 guest 失败；`component-equal` 判据始终要求三方（guest、Rust、frozen）字节一致，本片未降低判据。
- 2 条 `component-equal` 的 guest 与 Rust sha 相同（`script-echo` 981 B / `script-reject`），但 frozen sha 仍为旧值 ⇒ 严格按判据它们记 `component-equal`（guest==Rust+Validator），但 `frozen_digest=frozen-drift` 单列；二者不矛盾。
- 测量器初版把源文件复制到临时目录导致 `modules-report/main.sico` 的 `use math_util` 找不到（伪 `rust-refused:E8004`）；已修为在源原路径 build，重测该条为真实 guest 拒绝 `ERR:E-SH-IR-CALL-TARGET`。初版还把 guest 空组件（sha `e3b0c442`）误并入 digest 漂移，已拆成独立 `axis_verdict` / `frozen_digest` 两字段。
- 本机 MSVC + repo-local msys2 binutils，`internal-fixture` 证据；未翻任何 M22 门，M22 overall 仍 NO-GO。
