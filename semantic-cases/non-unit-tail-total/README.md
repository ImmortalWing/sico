# 非 Unit 函数不能隐式越过末尾


本组验证 SEM-065「非 Unit 函数不能隐式越过末尾」。


- 非 `Unit` 返回类型的函数必须由显式 `return` 覆盖每条路径；
- `if`/`match` 的每个分支都要给出返回值。

## 必须接受

| Case | 说明 |
|---|---|
| [`TAIL-001`](./valid/total-return-paths.sico) | SEM-065 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

本组**没有** `invalid/` 反例：SEM-065 在 v0 的 check/build 通道没有对应的类型化诊断（详见下方「证据缺口」）。

## 证据缺口

**v0 checker 没有「非 Unit 函数越过末尾」的 check/build 期类型化拒绝**：`function pick(v: Bool) returns I64: if v: return … end if end function` 在 `sico check` 与 `sico build --profile script-v0` 都绿，直到 `sico run` 才以 `RunOutcome::Trap`（trap 原因 `UnreachableCodeReached`，exit 125）暴露。故本组只登记正例，反例缺口如实标记为待 owner 裁决（应补一条 check 期诊断还是把 trap 视为已登记拒绝）。
