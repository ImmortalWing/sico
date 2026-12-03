# 状态机先使用封闭数据与纯转换


本组验证 SEM-111「状态机先使用封闭数据与纯转换」。


- 状态是封闭代数数据（`enum` 的全部构造子已知），
- 转换是纯函数：输入状态与事件，返回新状态，不写外部存储。

## 必须接受

| Case | 说明 |
|---|---|
| [`STAT-001`](./valid/enum-transition.sico) | SEM-111 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`STAT-101`](./invalid/missing-transition.sico) | `NON_EXHAUSTIVE_MATCH` | missing case: Review, Done |
