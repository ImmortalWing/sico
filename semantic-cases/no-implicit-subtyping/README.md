# 无隐式子类型替换


本组验证 SEM-040「无隐式子类型替换」。


- 记录是名义类型：字段形状相同也不能相互替换；
- 任何替换都必须在源码中显式构造目标类型。

## 必须接受

| Case | 说明 |
|---|---|
| [`NOMIN-001`](./valid/distinct-nominals.sico) | SEM-040 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`NOMIN-101`](./invalid/structural-confusion.sico) | `TYPE_MISMATCH` | expected Size, found Span |
