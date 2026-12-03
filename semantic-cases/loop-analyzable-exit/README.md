# 循环必须具有可分析出口


本组验证 SEM-066「循环必须具有可分析出口」。


- `while` 的布尔条件与 `break`/`continue` 让每一轮迭代的出口可静态分析；
- `for` 只接受可执行的可迭代主体（`List[Text|I64|U64]`、`List[record]`、`Map`、`Set`）。

## 必须接受

| Case | 说明 |
|---|---|
| [`LOOP-001`](./valid/bounded-countdown.sico) | SEM-066 的正例（Script profile，check/build/run 全绿） |

## 必须拒绝

| Case | 诊断键 | 默认短消息 |
|---|---|---|
| [`LOOP-101`](./invalid/non-iterable-loop-subject.sico) | `TYPE_MISMATCH` | for-loop subject must be an executable iterable (List[Text\|I64\|U64], List[record] with I64/U64 fields, Map, Set) |

## 证据缺口

`while true` 且无 `break` 的循环在 check 期**不**被诊断（`sico check` 绿）；「循环必须有可分析出口」在 v0 只通过「`for` 主体必须是可执行可迭代」这一条类型化拒绝落地。无界循环的静态诊断缺口语料已如实登记为待 owner 澄清。
