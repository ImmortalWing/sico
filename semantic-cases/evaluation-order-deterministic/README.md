# 求值顺序确定


本组验证 SEM-004「求值顺序确定」。


- 参数按源码顺序求值，条件两侧的操作数按书写顺序求值；
- 条件中非原子操作数必须显式先求值到绑定，交换形式比较的语义才确定。

## 必须接受

| Case | 说明 |
|---|---|
| [`EVAL-001`](./valid/ordered-comparison.sico) | SEM-004 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`EVAL-101`](./invalid/swap-form-non-atom-operand.sico) | `INFIX_SWAP_OPERAND_NOT_ATOM` | non-atom operand in a swap-form > condition; evaluate the operand into a binding first or rewrite as b < a |
