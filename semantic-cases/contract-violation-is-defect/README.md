# 契约违反是程序缺陷


本组验证 SEM-075「契约违反是程序缺陷」。


- 记录 `invariant` 是编译期契约；违反契约的构造是程序缺陷，不是运行时可恢复错误；
- 状态机里非法转换必须返回具名错误，不能静默推进。

## 必须接受

| Case | 说明 |
|---|---|
| [`CONTRACT-001`](./valid/range-invariant.sico) | SEM-075 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`CONTRACT-101`](./invalid/invariant-violation.sico) | `INVARIANT_VIOLATION` | Range invariant is false: low <= high |

## 证据缺口

`invariant` 只接受 `X <= Y` 形式且两侧为裸整数 token（`crates/sico-semantics/src/resolver.rs`）；`>` 方向与 `I64.literal(…)` 包装的值都不会被检查，这一限制如实登记。
