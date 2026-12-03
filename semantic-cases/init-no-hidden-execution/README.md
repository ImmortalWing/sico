# 初始化不得隐藏执行


本组验证 SEM-013「初始化不得隐藏执行」。


- 顶层只接受声明；所有求值都发生在显式函数体内；
- 每个值来自显式 `let` 绑定，不靠加载期副作用产生。

## 必须接受

| Case | 说明 |
|---|---|
| [`INIT-001`](./valid/explicit-lets.sico) | SEM-013 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`INIT-101`](./invalid/top-level-statement.sico) | `SYNTAX_UNEXPECTED_TOP_LEVEL` | top level accepts declarations only; use an explicit main function |

## 证据缺口

同一拒绝也覆盖「顶层常量初始化」：`const answer = 42` 在 v0 未支持，同样落到 E1013。
