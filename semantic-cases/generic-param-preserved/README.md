# 泛型保持参数类型


本组验证 SEM-041「泛型保持参数类型」。


- `List[T]`/`Map[K,V]` 的元素与值类型在实例化后固定，不能替换；
- 集合内建只接受与其单态一致的类型实参。

## 必须接受

| Case | 说明 |
|---|---|
| [`GEN-001`](./valid/list-of-i64.sico) | SEM-041 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`GEN-101`](./invalid/element-type-confusion.sico) | `TYPE_MISMATCH` | expected List[I64], found List[Text] |
