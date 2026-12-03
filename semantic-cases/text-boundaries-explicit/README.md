# 文本边界明确


本组验证 SEM-023「文本边界明确」。


- `Text` 与 `Bytes` 是两个类型，编码/解码必须显式调用；
- 字节是否为合法 UTF-8 由 `sico.bytes.is_utf8` 显式判定。

## 必须接受

| Case | 说明 |
|---|---|
| [`TEXT-001`](./valid/utf8-roundtrip.sico) | SEM-023 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`TEXT-101`](./invalid/text-as-bytes.sico) | `TYPE_MISMATCH` | expected Bytes, found Text |
