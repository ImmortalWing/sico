# 能力拒绝返回去敏错误


本组验证 SEM-084「能力拒绝返回去敏错误」。


- 存储/网络能力未被授权时返回固定的去敏错误文本，不泄漏主机路径或内部标识；
- 该拒绝是 run 期 Host grant 层的结果，不是 check 期诊断。

## 必须接受

| Case | 说明 |
|---|---|
| [`DENIAL-001`](./valid/fs-denial-message.sico) | SEM-084 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

本组**没有** `invalid/` 反例：SEM-084 在 v0 的 check/build 通道没有对应的类型化诊断（详见下方「证据缺口」）。

## 证据缺口

不授予 `--fs-write-root` 时，`sico run` 返回去敏错误文本 `storage.write not granted`（无主机路径泄漏）。这是 **run 通道**的 typed refusal；check/build 全绿。本组只有正例，且其 oracle 是 run 期观察值，不是 check 期诊断。
