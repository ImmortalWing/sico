# STEP-0652 — M22 W3-b `end if` 两臂返回 join 块 `unreachable`：RETURN-COUNT 门突破 + 整文件首次编译（字节分歧新门）

> - created: 2026-11-24
> - updated: 2026-11-24（本轮）
> - status: **RETURN-COUNT 门突破（最小 M4 逐字节等同）+ `checked-mul-div.sico` 整文件首次 exit 0（此前 MATCH-SHAPE→CALL-TARGET→RETURN-COUNT 三级拒绝）**；**但整文件 IR 在字节 1632 分歧**（新门）；accepted parity **仍 2/42**（**未 commit/push；未翻任何门；M22 overall 仍 NO-GO**）
> - supersedes: STEP-0651 §6 的「下一片修法（未验证）」——本片已验证并落地
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.11 C W3-b
> - depends: STEP-0651（`i64.to_text` 补登记、CALL-TARGET 门突破）
> - evidence-level: internal-fixture

## 1. 目的与结论

STEP-0651 已把 `checked-mul-div.sico` 的拒因推进到 `ERR:E-SH-IR-RETURN-COUNT`，并归因于 `general_while_function_ir` 的 `end if` else-region 处理缺「两臂都返回时把 join 块标记 `unreachable`」的成对逻辑（对照 `end match` 的 `gunreach`+`gcur_term=true`）。本片**实施该修复、验证最小形状逐字节等同，并发现整文件编译后的新分歧门**。

**本轮成果（主代理亲自诊断 + 修复 + 验证）**：
- **oracle IR 对拍（决定性，临时 `sico-ir` example `dump_ir`）**：M4 形状（`if c: return A else: return B end if` 无尾返回）的 oracle join 块 = `{"kind":"unreachable"}`；M1（单臂 if + 尾返回）的 else 回退块 = `{"kind":"jump",...}`。
- **实测确认触发形状**：最小 M4 fixture（两臂 `I64.literal`）在 guest 下同样 `RETURN-COUNT` ⇒ 触发是**纯 if/else 两臂都返回形状**，非 record-construct 臂（订正 §6 的开放疑问）。
- **修复**：`selfhost/parser.sico` `general_while_function_ir` 的 `end if` else-region 处理（`:18287` 起），在 `if gelse_term … end if` 后新增：`if U64.equal(gttterm,1): if gelse_term: if gw_tail_close_probe(words, gend_next, body_end): set gunreach = append(gunreach, gcur_blk); set gcur_term = true`（镜像 `end match` 的 `parser.sico:18377–18379`；`gw_tail_close_probe` 判 `end` 后紧跟 `end function` = 函数尾）。首版误用 `I64.equal` 于 U64 操作数致 E2001，已改 `U64.equal`。
- **验证**：最小 M4 在 guest 下 **`assert_bytes_equal` 通过**（`M4_BYTE_EQUAL`，含 `unreachable` 块）。
- **整文件推进**：`checked-mul-div.sico` 由 `RETURN-COUNT` 拒**转为 `Output(exit 0)`**——**首次编译通过**（此前 MATCH-SHAPE→CALL-TARGET→RETURN-COUNT 三级拒绝）。
- **账本零翻转**：census 重算 `LEDGER_WRITTEN sites=417 pending=0`；id 集合一致、非行号/非 sha 字段 **0 翻转**、判定分布逐类相同（95 equal / 297 FuelExhausted / 25 closure-too-large）。

## 2. 修复（diff 摘要）

`selfhost/parser.sico` `general_while_function_ir` `end if` else-region（`:18306` 后插入 7 行）：

```
                if U64.equal(gttterm, U64.literal(1)):
                  if gelse_term:
                    if gw_tail_close_probe(words, gend_next, body_end):
                      set gunreach = sico.list.append[U64](gunreach, gcur_blk)
                      set gcur_term = true
                    end if
                  end if
                end if
```

- `gttterm` = then 臂末块是否终止（`u64_list_at(gfr_tterm, grec_idx)`）；`gelse_term` = else 臂是否终止；`gw_tail_close_probe` = 该 `end if` 为函数尾。
- 与 `end match` 的 `parser.sico:18377–18379`（`gw_tail_close_probe` ⇒ `gunreach`+`gcur_term=true`）同构；终结符解析（`parser.sico:18880`）据 `gunreach` 发 `{"kind":"unreachable"}`。
- 首版 bug（已修）：`I64.equal(gttterm, U64.literal(1))`——`gttterm` 是 `U64`，须 `U64.equal`；`E2001 expected I64, found U64` 于 `parser.sico:18307`。

## 3. 新门（本轮发现）：整文件 IR 字节分歧

`checked-mul-div.sico` 编译通过但 IR 分歧：**`byte mismatch at 1632; actual_len=59713, expected_len=53018`**（guest 多 6695 B）。分歧内容（`#match11` 本地声明）：

| | 实际（guest） | 期望（oracle） |
|---|---|---|
| ok 载荷类型 | `{"kind":"i64"}` | `{"kind":"u64"}` |
| range.start | 1919 | 2489 |

- **ok 载荷类型 guest 判 `i64`、oracle `u64`**（`#match11` 是某 `U64.checked_div` match 的结果本地）——**本地类型推断 bug**。
- range.start 更早（1919 vs 2489）——本地列表布局/range 不同。
- **本质**：该 bug **此前从未暴露**——文件此前被更早门（MATCH-SHAPE/CALL-TARGET/RETURN-COUNT）拒绝，从未走到本地声明发射；本片解锁编译后才可见。
- **账本未捕捉**：417 站账本 `ir-equal` 是按单个 match 站点测的，未覆盖「多 match + 尾部 if/else 组合下本地类型推断」的整函数上下文（诚实收窄：账本 ≠ 整文件等同）。

## 4. 诚实收窄

- accepted parity **仍 2/42**：`checked-mul-div` 现在能编译但**非逐字节等同**（§3 分歧），故未转 `component-equal`。
- **未跑全量 `selfhost_compiler` 套件**：首次后台启动 25 分钟后被终止（为释放测试二进制），此前已跑 ~37 个测试全 `ok`（含 step0507/0519/0532 等 `byte_exactly` pin），唯一 FAILED = `sico_guest_arena_accommodates_full_parser_selfhost_input`（**STEP-0646 §5 已登记的预存红「guest_arena RECORD-TYPE」，非本片引入**）；套件需重启完整跑（~130 min 账本重测在内）。
- `i64.to_text` 的独立逐字节 pin（STEP-0651 §5.3 遗留）**仍未取到**（受套件二进制锁阻塞）；当前该修复证据 = 错误推进 + 账本零翻转 + 本片 M4 相关，`i64.to_text` 独立 pin 留待套件后。
- 其余 10 条 CALL-TARGET 未扫；MATCH-SHAPE 余 7、CALL-TYPE 6、CONSTRUCT-VALUE 5 未触。
- GNU 本机仍坏（os error 1006）⇒ 全程 MSVC 交叉、权威以 GNU CI 为准；未跑出口整轮/独立 CI。
- 未 commit/push；`tests/end-to-end/script-fs-escape.component.wasm` 为既有未跟踪产物、未触碰。

## 5. 下一轮起点

1. **新门**：定位 `#match11` 本地 `ok` 载荷类型 `i64` vs oracle `u64` 的推断路径（疑在 match 结果本地的类型推断，`parser.sico` 某处对 `U64.checked_div` 的 ok 载荷类型硬编码/误推），修后重跑整文件 `assert_bytes_equal`。
2. 补 `i64.to_text` 独立逐字节 pin（fixture：`function convert(failures: I64) returns Text: return sico.text.concat("failed ", sico.i64.to_text(failures)) end function`）。
3. 重启全量 `selfhost_compiler` 套件。
4. 扫剩余 10 条 CALL-TARGET 确认是否与本片同形。
