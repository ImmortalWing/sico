# 值的内存管理不可观察


本组验证 SEM-052「值的内存管理不可观察」。


- 程序无法取地址、无法比较别名，也无法观察到分配与释放；
- 值的传播只通过 `let`/`set` 的具名绑定表达。

## 必须接受

| Case | 说明 |
|---|---|
| [`MEM-001`](./valid/copy-value-no-alias.sico) | SEM-052 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

本组**没有** `invalid/` 反例：SEM-052 在 v0 的 check/build 通道没有对应的类型化诊断（详见下方「证据缺口」）。

## 证据缺口

**语言不提供可观察内存的语法**：取地址尝试（`let p = &a`）在词法阶段即被拒收（`unregistered lexical error UnexpectedCharacter('&')`），不是类型化诊断，因此本组没有 `invalid/` 反例。「不可观察」在 v0 由语法缺失而非诊断保证，这一事实如实登记为待 owner 澄清（是否需要一条显式的类型化拒绝）。
