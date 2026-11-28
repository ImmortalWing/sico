# STEP-0664: M22 W4 旧式 enum 拒绝对账

> - status: measurement + mapping contract complete locally; W4 remains open
> - date: 2026-11-28
> - evidence: `internal-fixture`（复用 STEP-0663 固定五源码 Component 的 162 条真实 outcome）
> - scope: 56 条 `LEXICAL -> ERR:E-SH-IR-ENUM-END` 语法核验、粗粒度映射注册、W4 重分类
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 目标与判定

STEP-0663 后 W4 余 63 条 structural，其中 56 条实际诊断为 `ERR:E-SH-IR-ENUM-END`。本片只回答一个问题：这是 guest 漏降级，还是两侧都拒绝非 Script-v0 enum 语法、只是诊断对未登记？

逐条检查 56 个源文件与冻结期望后确认：

- 56/56 的 Rust 冻结诊断均为粗粒度 `LEXICAL`；
- 56/56 的 guest 实际诊断均为 `ERR:E-SH-IR-ENUM-END`；
- 28 条为旧式 `enum Name` + bare variant + `end`；
- 28 条为 syntax-C 花括号 `enum Name { ... }`；
- 无一使用 guest 已支持的 `enum Name:` + `case ...` + `end enum` 形式。

因此本片不实现旧语法，也不把拒绝改称支持；只注册一条 `grain=coarse` 的拒绝对等价类。

## 2. 实施

[`selfhost/corpus-parity-map-v1.json`](../../selfhost/corpus-parity-map-v1.json) 新增：

```text
LEXICAL -> ERR:E-SH-IR-ENUM-END
frontend-lexical-check-rejected:unsupported-enum-syntax
corpus_count=56
```

没有修改 `selfhost/parser.sico`、`selfhost/codegen.sico`、冻结语料、Runtime 限额或任何门的定义。

## 3. 重分类结果

直接复用 STEP-0663 post-equality 快照的同一批 `actual_verdict`，调用 [`tools/reconcile-m22-w4-refusals.py`](../../tools/reconcile-m22-w4-refusals.py) 的同一 `classify` 函数按当前映射重分类；没有重跑 guest，没有改写 outcome。

最终报告：[`w4-check-refusal-reconcile-step0664-final.json`](../../docs/evidence/m22/w4-check-refusal-reconcile-step0664-final.json)，SHA-256 `d142b273ed61d465de650ffdd4fbcd5c00350c797e3fb417f8b154653baf2820`。

| 分类 | 条数 |
|---|---:|
| exact | **155** |
| structural-unmapped | **7** |
| zero-lowered / zero-failed | **0** |
| 合计 | **162** |

独立校验返回 exit 0：

```text
W4_RECONCILE_VALID corpus=check checked=162 exact=155 structural=7 zero=0 not-guest-reachable=0
```

剩余 7 条 structural 为：

- `E5105 -> ERR:E-SH-IR-EXPRESSION`；
- `E2011 -> ERR:E-SH-IR-CONSTRUCT-FIELD`；
- `E7002 -> ERR:E-SH-IR-EXPRESSION`；
- `E2024 -> ERR:E-SH-IR-CALL-TYPE`；
- `E2023 -> ERR:E-SH-IR-TYPE-MISMATCH`；
- `E2001 -> ERR:E-SH-IR-CALL-TYPE`；
- `E2011 -> ERR:E-SH-IR-TYPE-MISMATCH`。

## 4. 复现

```powershell
python tools/reconcile-m22-w4-refusals.py --corpus check --validate-report docs/evidence/m22/w4-check-refusal-reconcile-step0664-final.json
git diff --check
```

## 5. 边界

- 本片只关闭已注册的拒绝对账，不关闭 W4：7 条 structural、span 轴、31 条 SCRIPT_ABI 与 193/178 语料漂移仍在；
- `exact` 仍是 mapping contract 意义上的 verdict/id 等价，不是 `(verdict, id, span)` 三元组一致；
- 未运行全 workspace 或独立 CI；未 commit/push；
- **M22 overall 仍 NO-GO。**
