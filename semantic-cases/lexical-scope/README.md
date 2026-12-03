# 词法作用域


本组验证 SEM-010「词法作用域」。


- 名称在词法块内可见；`for` 循环变量随 `end for` 退出作用域；
- 循环体内要用 `set` 把结果带回外层可见的绑定。

## 必须接受

| Case | 说明 |
|---|---|
| [`SCOPE-001`](./valid/nested-binding.sico) | SEM-010 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`SCOPE-101`](./invalid/escaped-loop-name.sico) | `UNRESOLVED_NAME` | name w is not in scope after its for-loop end; bind into an outer variable with set before the loop closes |
