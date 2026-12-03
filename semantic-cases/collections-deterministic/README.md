# 集合具有确定行为


本组验证 SEM-035「集合具有确定行为」。


- `map`/`set`/`list` 的构造、写入、读取与遍历都是纯函数式返回值，不隐藏可变全局表；
- 可执行面只物化固定宽度值与 `Text` 键（其余单态在 check 期以类型化拒绝拒收）。

## 必须接受

| Case | 说明 |
|---|---|
| [`COLL-001`](./valid/map-set-traversal.sico) | SEM-035 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`COLL-101`](./invalid/non-fixed-width-map-value.sico) | `UNRESOLVED_CALL_TARGET` | unresolved call target sico.map.get[Text,Bool] |

## 证据缺口

「集合行为确定」的可执行面边界由 `sico.map.get[Text,Bool]` 在 check 期被拒收来固化：只有固定宽度值（`I64`/`U64`）与 `Text` 键被物化。
