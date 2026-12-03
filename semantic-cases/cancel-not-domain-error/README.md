# 取消不是业务错误


本组验证 SEM-072「取消不是业务错误」。


- 传输/流中断（stdin 读失败）映射到 `ScriptErrorCode::Cancelled`，
- 不折叠成 `DomainError`，也不静默当成正常结束。

## 必须接受

| Case | 说明 |
|---|---|
| [`CANCEL-001`](./valid/stream-cancel-path.sico) | SEM-072 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

本组**没有** `invalid/` 反例：SEM-072 在 v0 的 check/build 通道没有对应的类型化诊断（详见下方「证据缺口」）。

## 证据缺口

取消在 v0 是 **run 期**才可能出现的传输结果，check/build 期没有可拒绝的写法，因此本组只有正例：它把读失败显式映射到 `Cancelled` 而不是 `DomainError`。`sico run` 在空 stdin 下走 `error(reason)` 分支，stdout 为空且退出码非 0，该行为在 README 中按 run 通道证据登记。
