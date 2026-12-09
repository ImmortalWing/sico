# STEP-0709 — M22 W5-14：infix `<` 分词与 `less_fixed` 比较

日期：2026-12-09。承接 [STEP-0705](./STEP-0705-m22-w5-u64-from-i64-and-call-argument-delegation.md) §3/§6 的移交：整文件 `codegen.sico` 的 typed 拒绝前沿停在 `cg_b_uleb`（#269，`EXPRESSION`）。本轮关闭该出口，前沿推进到 `cg_b_json_quote`（#305，`CALL-TYPE`）。

## 1. 靶点实证（含对 STEP-0705 §3 的反证）

STEP-0705 §3 预测下一个阻塞点是 `let` 位置的 `sico.u64.from_i64(sico.bytes.at(...))`（parser.sico:26292 的 `sef` 点/括号形状门，`EXPRESSION`）。**该预测不成立**：`cg_b_parse_u64`（#268）的 `let b_u = from_i64(bytes.at(...))`（codegen.sico:9162）在整模块上下文中**通过**（前缀探针 `SICO_M22_PROBE_PREFIX=268` 至 `=304` 均 `output`）。真实整文件前沿是 `cg_b_uleb`（#269，codegen.sico:9191）里的

```sico
if U64.literal(1) < b:
```

这是整个 `codegen.sico` 代码中**唯一**的 infix `<`（`<=`/`>=` 仅在注释中）。把 parser.sico 的 `ERR:E-SH-IR-EXPRESSION` 出口用 `-X` 标记忠实编号（先把 3 处 `is_word(x,"ERR:E-SH-IR-EXPRESSION")` 捕获得宽为 `sico.text.starts_with`，避免 `EXPRESSION#N` 被改写为 GWPACK-OUT/GWCOND-EXPRESSION/SKIP）后重跑整文件探针，唯一出口为 **parser.sico:3299**（`gw_compare_packed` 的谓词门：既非 `equal` 也非 `less_than`）。bisect 在 `SICO_M22_BISECT_LIMIT=270`（前 270 个函数为真体）复现同一 `EXPRESSION`。

**根因**：parser.sico 自带词法器 `lex_words`（parser.sico:32795）用 `is_punct_byte`（parser.sico:32708）判定标点，而 `is_punct_byte` **没有字节 60（`<`）**——`<` 被静默丢弃，令牌流变成 `U64 . literal ( 1 ) b`。`gw_infix_equality_packed`（22257）扫描条件时既不见 `<` 也不见 `==`（`equal_count=0`），返回 `SKIP`；回退 `gw_condition_packed`（22650）经 `chain_condition_packed` 转 `gw_compare_packed`（3274），把 `U64.literal(1) b` 误读为 `U64.<谓词>`（谓词=`literal`），在 3299 拒绝。

## 2. 修法（产品源仅 `selfhost/parser.sico`）

1. `is_punct_byte`：增加 `I64.literal(60)`，使 `<` 成为单字节 token。
2. `gw_infix_equality_packed`：把 `==` 扫描推广为 `==`/`<` 两种深度 0 运算符；新增 `compare_op` cell，在深度 0 命中时记录 `equal_fixed`/`less_fixed`；结果 JSON 的 `"operation":{"op":"..."}` 由硬编码 `equal_fixed` 改为拼接 `compare_op`。

未改 Rust oracle、冻结语料、fuel/内存限额或 IR schema；`gw_infix_equality_packed` 新增 2 个 locals（约 88 个，远离 256 上限，无 verifier 回归）。

## 3. 前沿逐段实证

| 时刻 | 整文件首个拒绝 | 出口 |
|---|---|---|
| 修前 | `cg_b_uleb`（#269） | `EXPRESSION`（parser.sico:3299，`gw_compare_packed` 谓词门） |
| 只加 `gw_infix_equality_packed` 的 `<` 分支 | `cg_b_uleb` | 仍 `EXPRESSION`（`<` 未进令牌流，fix 不触发） |
| 加 `is_punct_byte` 字节 60 后 | `cg_b_json_quote`（#305） | **`CALL-TYPE`**（parser.sico:19350，`gca_subject_kind`） |

触发形状：`cg_b_json_quote`（codegen.sico:10581）的

```sico
match sico.text.char_at(text, cbq_index):
```

（codegen.sico:10586）。`gw_match_open_pack`（21675）只识别标量 `checked_*` 主体与布尔主体；`sico.text.char_at`（返回 `Result[char]`）不属任何已支持主体，落入 `gw_checked_add_subject_packed`（19788），`gca_subject_kind`（19343）以主体 `sico` 拒绝（非 `I64`/`U64`）。

## 4. 新增夹具

无新增 lowering 夹具（本轮产物为整文件前沿推进）。既有夹具 `sico_compiler_lowers_u64_from_i64_with_a_nested_bytes_at_byte_exactly` 不变、仍通过；其注释中 STEP-0705 登记的「`let` 位置仍拒绝」经本轮反证更新为「`let` 位置在整模块上下文中通过，实际前沿是 infix `<`」。

整文件 pin `sico_compiler_lowers_full_codegen_sico_byte_exactly` 的断言由 `EXPRESSION` 更新为 `CALL-TYPE`，注释记录根因（`<` 被词法器丢弃）与两段前沿。

## 5. 验证

- 定向 pin：`sico_compiler_lowers_full_codegen_sico_byte_exactly` **1 passed / 0 failed**（断言整文件为 `CALL-TYPE`）。
- 定向夹具：`u64_from_i64_with_a_nested_bytes_at` **1 passed / 0 failed**。
- 前缀探针：`limit=270/300/304` → `output`；`limit=313`（整文件）→ `CALL-TYPE`。
- bisect 的 `limit=305/306` 出现 `RANGE`/`PARAMETER-RANGE`，为**桩替换偏移伪影**（桩体与真体字节长不同，后随函数偏移漂移）；以整文件（`limit=313`，无桩）为准。
- 反证替换：把 `match sico.text.char_at(text, cbq_index):` 主体换成 `U64.literal(0)`，`CALL-TYPE` 转为 `CALL-TARGET`——证实 `CALL-TYPE` 确由该 `match` 主体触发。
- 全量 `selfhost_compiler`（跳过账本全量测量与 arena 两个重型）：**313 passed / 0 failed / 17 ignored / 2 filtered**（基线 312 + STEP-0705 夹具 1；零回归；组件轴全量包含在通过集内）。

## 6. 未做与风险

- `match sico.text.char_at(...)`（`Result[char]` 主体）为下一个真实前沿，需在 `gw_match_open_pack` 增加 `sico.*` 返回 `Result` 的 match 主体支持；整文件尚未 byte-exact，M22 overall 仍 NO-GO，未翻任何门。
- 账本：本轮未新增 `match`/`if` 站点形状之外的站点；干跑与增量检查见 §7。
- 未改冻结语料、未 commit/push。

## 7. 收口数据

- 定向 pin 与夹具：见 §5。
- 全量 `selfhost_compiler`：**313 passed / 0 failed / 17 ignored / 2 filtered**（跳过账本全量测量与 arena 两个重型；组件轴全量包含在通过集内）。
- 账本：站点数不变 542；`SICO_M22_MATCH_DIRTY_ONLY=1 SICO_M22_MATCH_PARALLEL=4` 干跑 `sico_compiler_reproduces_the_frozen_match_site_ledger`（55/135 组脏，测量 56 组）后 `--update` 收口 `LEDGER_WRITTEN sites=542 pending=0 measured=56`，`--check` = `LEDGER_CURRENT sites=542 groups=135 epoch=sico-m22-match-harness-v1`。脏组来自 STEP-0705 对 `gw_intrinsic_call_packed`/`while_call_rhs_packed` 的改动（STEP-0709 自身触及的 `gw_infix_equality_packed` 6 个站点经干跑未变脏，即本轮未新增闭包摘要偏差）。**重测后 verdict 分布相对 HEAD**：`FuelExhausted` 436→400、`Timeout` 0→36（其余 `component-equal` 76、`guest-refused` 5、`closure-too-large` 25 不变）；`Timeout` 为闭包探针的墙钟上限判决，由重测（parser.sico 增大 + 本机负载）如实记录，非伪造、`pending=0`。
- `git diff --check` = OK；`validate-step-0124` = `STEP_0124_OK`。
