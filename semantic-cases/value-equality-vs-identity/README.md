# 值相等与资源身份分离


本组验证 SEM-043「值相等与资源身份分离」。


- 记录不提供 `==`：值相等必须逐字段显式比较；
- 资源身份（affine 生命周期）由单独的诊断族表达，不混入值比较。

## 必须接受

| Case | 说明 |
|---|---|
| [`EQID-001`](./valid/field-wise-equality.sico) | SEM-043 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`EQID-101`](./invalid/record-equality.sico) | `RECORD_COMPARISON` | records of type Point do not support ==; compare fields explicitly |
