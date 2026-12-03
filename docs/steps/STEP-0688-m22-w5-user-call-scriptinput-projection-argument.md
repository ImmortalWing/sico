# STEP-0688 — M22 W5-2c：用户调用实参的 `ScriptInput` 字段投影（直线环境路由）

> status: implementation + local verification complete（账本已由 STEP-0690 增量重冻结并离线复核；不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-02 · evidence: `internal-fixture`

## 1. Objective

让 `ScriptInput` 参数的字段投影（`input.stdin` / `input.arguments`）作为**用户自定义函数**的实参时，不再被 `ERR:E-SH-IR-CALL-TYPE` 拒绝，而是发出 `project` 指令并把实参 kind 改为字段类型。这是 STEP-0686 关闭 chain intrinsic 尾部形状之后，W5 的下一处最小缺口。

## 2. Context and evidence

- STEP-0686 的注释把 `compiler.sico` 整文件 pin 的新前沿写成 `while_call_rhs_packed:3058` 的实参 kind 比对；本步用**编号标记实证**表明该归属是错的：
  1. 把 `selfhost/parser.sico` 全部 203 处 `ERR:E-SH-IR-CALL-TYPE` 逐处编号为 `…CALL-TYPE-P01…P203`（备份后临时改，随后完整恢复）；
  2. 用夹具 `let count = count_words(input.arguments)` 跑 guest，返回 `ERR:E-SH-IR-CALL-TYPE-P172`；
  3. `P172` 位于 **`straight_environment_call_arguments_packed`** 的 `secap_kind` 与 `parameter_kind_by_id(...)` 比对处（标记时 `parser.sico:24359`，最终源码 `:24356`），不是 `while_call_rhs_packed`。
- 根因：该路由的 `straight_environment_expression_pack` 把 `input.arguments` 当作普通参数，回传 kind `{"kind":"named","data":"ScriptInput"}`，没有 `project` 指令，于是与形参的 `{"kind":"list","data":{"kind":"string"}}` 不符。
- 真假分支实证：先按旧注释在 `while_call_rhs_packed` 加了委托臂，整文件 pin 反而从 `CALL-TYPE` 变成 `CALL-TARGET`；撤掉该臂后 pin 回到 `CALL-TYPE`。因此**没有保留那条基于过期注释的改动**。
- Rust oracle 无法降低「`main` 内做记录字段投影」的脚本（STEP-0686 已实证），因此本片证据级别为 guest 降低 + 永久 Rust `verify` + `canonical_json` 重序列化，**无**字节级 oracle 差分。

## 3. Scope

只改 `selfhost/parser.sico`（1 处插入 12 行，复用既有 `gw_chain_field_argument_packed`）与 `runner/sico-runner/tests/selfhost_compiler.rs`（1 条新测试，68 行）。不改 Rust oracle、语言规范、冻结语料、fuel/内存限额、七门或 ADR-0015。

## 4. Options and decision

- 选项 A：按 STEP-0686 注释修改 `while_call_rhs_packed:3055` —— **不采用**。编号实证显示真实前沿在直线环境路由；而且初步实验使整文件 pin 迁移到 `CALL-TARGET`（新拒绝），没有收益。
- 选项 B：在 `straight_environment_expression_pack` 内部识别投影并直接生成 project —— **不采用**。该函数是通用表达式打包器，插入状态会影响所有实参/局部变量读取路径；且需要重复字段类型与 range 的校验逻辑。
- 选项 C（采用）：在 `straight_environment_call_arguments_packed` 拿到 `secap_pack` 之后、kind 比对之前，插入受约束委托臂：只在「实参首词后紧跟 `.`」且「首词是 `ScriptInput` 参数」时调用 `gw_chain_field_argument_packed`，把它的 4 行 pack 拆回 `secap_value / secap_kind / secap_operand_count / secap_instr`。其它形状完全走原路径。

## 5. Changes

- `selfhost/parser.sico:24344-24355`：新增 12 行委托臂。传给 helper 的 `anchor_offset` 与 `secap_seg_start` 分别对应 `word_span_offset` 的锚点偏移与锚点词序号（与 `straight_environment_expression_pack` 的调用约定一致）；helper 的 ERR 原样透传（`CALL-ARGUMENT` 形状错 / `CALL-TYPE` 字段或参数类型错），不静默回退。
- `runner/sico-runner/tests/selfhost_compiler.rs:17022`：新增 `user_call_scriptinput_projection_argument_lowers_to_project`。正例断言 guest `Output`、IR 含 `"op":"project"` 与 `"field":"arguments"`、Rust `verify` 无错、`canonical_json` 重序列化逐字节相等；反例把 `input.arguments` 改为 `input.stdin`（`Bytes` 投影传给 `List[Text]` 形参）仍为 `ERR:E-SH-IR-CALL-TYPE`。
- 整文件 pin 不变：`compiler.sico` 仍为 `ERR:E-SH-IR-CALL-TYPE`（修法落地后 8/8 整文件 pin 全绿，未发生身份迁移）。

## 6. Validation

- `cargo test --test selfhost_compiler user_call_scriptinput_projection_argument_lowers_to_project -- --test-threads=1` → **1 passed / 0 failed**。
- 归因对照：临时删除 `parser.sico:24344-24355` 的委托臂后同一测试**失败**（`CALL-TYPE`）；恢复后转绿。编号探针标签已全部清除（grep 计数 0）。
- `cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1` → **8 passed / 0 failed / 304 filtered**，7 个既有 pin 与 `compiler.sico` 的 `CALL-TYPE` 身份均不变。
- `cargo test --test selfhost_compiler projection_argument_lowers_to_project -- --test-threads=1` → **2 passed / 0 failed / 310 filtered**（STEP-0686 旧测试无回归）。
- `git diff --check` → 净。
- 账本：本片在 `parser.sico` 中部插入 12 行且改变调用图，按 STEP-0687 的判据**必须重冻结** 503 站账本。
  - 第 1 次全量运行（`381.32 s`）在测量前就失败：`MS-415: the frozen site line no longer holds the match head`（`tests/selfhost_compiler.rs:11286`），**296 passed / 1 failed / 15 ignored**；这是中部插入导致行号漂移的结构性前置断言，不是 verdict 迁移。
  - 旧计划（STEP-0675 两轮法）需要全量测量→刷行号→再全量；**已由 [STEP-0690](./STEP-0690-m22-match-ledger-offline-freshness-and-resume.md) 取代**：离线判脏找出 10 组，断点续测（5+5 组，中途超时不重跑已完成组），`census --update` 合并后 `LEDGER_CURRENT sites=503 groups=126 epoch=sico-m22-match-harness-v1`，`tools/verify.ps1 -Scope match` PASS。**不再需要全量复跑**：0647 判据由离线摘要+epoch 继承保证，只有测量算法变更（epoch bump）才强制权威全量重测。

## 7. Metrics

`parser.sico` 中部 +12 行；新测试 +68 行；匹配站点集合未变（仍 503），但站点行号与闭包 digest 会因插入和调用图变化而漂移，重冻结待收口。无性能面改动（委托臂只在已判定为 `ScriptInput` 字段投影的实参上执行）。

## 8. Risks and follow-ups

- **文档更正**：STEP-0686 与 `docs/STATUS.md` 把 `compiler.sico` 的前沿写成 `while_call_rhs_packed:3058`，编号实证表明 FIR 级归因为 `straight_environment_call_arguments_packed` 的 kind 比对（身份 `CALL-TYPE` 不变，只是函数归属错了）。本 STEP 记录更正，不静默改口。
- `while_call_rhs_packed` 路由里的同类投影仍未覆盖；若后续夹具命中，须另开 STEP（并再次重冻结账本）。
- 仍无 oracle 字节差分；要把它升级为 `external-fixture` 需要 Rust `lower_core` 支持 `main` 的字段投影，属 oracle 能力缺口，不在本片范围。
- 未翻任何门；未 commit/push。
