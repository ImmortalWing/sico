# 不允许隐式共享可变状态


本组验证 SEM-051「不允许隐式共享可变状态」。


- 状态不通过原地修改共享；字段不可变，更新只能整体替换记录；
- 可变性只出现在显式 `set` 重新绑定本地名称。

## 必须接受

| Case | 说明 |
|---|---|
| [`SHARE-001`](./valid/replace-record.sico) | SEM-051 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`SHARE-101`](./invalid/field-mutation.sico) | `FIELD_IMMUTABLE` | field score.value is immutable; replace the whole record with set |
