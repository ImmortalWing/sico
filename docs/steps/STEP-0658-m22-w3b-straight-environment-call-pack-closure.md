# STEP-0658 — M22 W3-b straight-environment 返回/字面量/调用分派与 pack 空字段闭环

> - created: 2026-11-27
> - status: implementation + local verification complete；W3-b 未关闭
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §3.3.5 / §10.11 C（W3-b）
> - depends: STEP-0657
> - evidence-level: internal-fixture / local measurement（MSVC 交叉验证；GNU 仍为 CI 权威）

## 1. 范围

承接 STEP-0657 的两个实际缺陷，完成 `straight_environment_function_ir` 的 Result 返回构造子分派、`<Type>.literal`  lowering，以及零参数调用/空 fixed-operand pack 的精确传输。修复只扩展已声明 guest 子集；不改变 Rust oracle、canonical IR 合同、Component 合同、冻结语料或任何资源限额。

## 2. 实现

- return 臂在用户调用前分派 `ok`/`error`，复用 `gw_rhs_ok_arm` / `gw_rhs_error_arm`，避免 Result 构造子被解析成用户函数。
- let 臂识别 `I64.literal` / `U64.literal`，复用 `fixed_literal_const_instruction`；通用固定操作分支增加空指令守卫。
- 标量参数类型快速路径避免全模块 `record_declared` 扫描；`sico`、`I64`、`U64` receiver 跳过不可能的用户函数查找。
- `gw_rhs_multi_pack` 复用 `while_call_rhs_packed` 返回的声明索引，避免重复解析。
- 零参数调用使用普通/带索引两个非嵌套 helper；带索引 pack 的第四行是声明 ordinal，空实参列表仍保留独立字段。
- 空 fixed-operand 指令列表使用既有 `-` sentinel。两个调用方在读 pack 后把该 sentinel 归一化为空文本，避免 `split_lines` 丢弃尾空行后 `word_at` 返回 `?`。
- 两个手工 parser 闭包组合补入 `record_declared`，使 Rust oracle 与 guest 使用同一合法声明集合。

## 3. 回归证据

- 完整 parser split-channel canonical IR 在最新快照下与 Rust oracle 逐字节相同；最近一次完整 parser 测量 **89.92 s**，全部既有限额不变。
- 完整 `selfhost_compiler` 串行回归：**254 passed / 2 failed / 13 ignored**。两项失败均为当时内嵌的 464/463 站旧账本断言；其余行为测试全部通过。该次运行之后才重冻结 473 站账本，因此不能把这次结果记作重冻结后的全量绿。
- 新增/转正守卫：
  - 跨 `end function` 的第二函数调用与第十函数调用逐字节等同；第十函数调用同时钉住 loop 之后的声明 ordinal。
  - named-record return 的 `let` 与 `let + set` 正例逐字节等同；未声明 record、错误标量返回、`while` body 等范围外形状仍 typed 拒。
  - `U64.bit_or` 与 `U64.shr` 的 canonical IR、Component 均逐字节等同；各自 Rust Component **1039 B**，真实 `wasmparser::Validator` 接受。
- 空 pack sentinel 修复后，完整 parser 再次逐字节通过；未通过放宽前端语句子集来绕过 compiler 自身源码形状。

## 4. 473 站 match 账本

版本化 8 worker 驱动对 **117 个真实闭包组**做全量新鲜测量，冻结 bound 保持 **256 function / 1 MiB**：

- `LEDGER_WRITTEN sites=473 pending=0`
- `LEDGER_CURRENT sites=473`
- 站点判定：**99 `ir-equal+component-equal` / 349 `ir-equal+component-other:FuelExhausted` / 25 `closure-too-large`**。
- 25 个 closure-too-large 站点均由既有整份 parser IR pin 见证；结构测试 `every_match_site_is_measured_on_the_component_axis` 用重建后的 473 站二进制通过。
- 串行固件 `sico_compiler_reproduces_the_frozen_match_site_ledger` 尚未在重冻结后的二进制上完整重跑；不得将并行测量替代表述为串行固件绿。

## 5. W3-b 全量复测

`tools/measure-m22-w3b-components.py` 对 42 条 accepted 语料完成真实 Rust/guest 双轴测量，并刷新 `selfhost/w3b-component-parity-v1.json`：

- **11** `component-equal-frozen-drift`：guest == Rust、非空、validator 接受，但 Rust != 冻结摘要。
- **30** guest-domain typed 拒。
- **1** Rust E2029：`for-loop-collections.sico` 的循环变量在 loop 后离开作用域。
- **42/42 frozen-digest drift**；严格 `component-equal` 仍 **0/42**。
- 本轮修复建立了自举所需能力，但未新增任何一条 W3-b 全等语料；不得把能力测试绿外推为 W3-b 关闭。
- 冻结 manifest 未改；digest drift 与 Rust E2029 留 owner 裁决，验证器不得静默重基线。

## 6. 快照与诚实收窄

- HEAD：`2e2c4d48eebb47556aa6b7717a19fbb0ac1b0b59`
- `selfhost/parser.sico` SHA-256：`e225fdc4ed9d67eb6dc99433e077e1a83c31e8d39ed0a5d55fea8ff133c92452`
- `selfhost/codegen.sico` SHA-256：`ed3a523d94de72243c8fc20d4373842f6a101431de43c7598d4ddf3935adf063`（本片未改）
- `runner/sico-runner/tests/selfhost_compiler.rs` SHA-256：`579decbe8033a65294539e8c30e8bce04e18b782711bdccfe971af7a1cd7ed20`
- 本机为 **1.100.0-x86_64-pc-windows-msvc**；GNU 仍是 CI 权威。未跑出口整轮、独立 CI、W4/W5/W6，未 commit/push。
- 下一批 W3-b 候选靶：嵌套 record 构造、record 的 List 字段内建调用、bare Bool record 字段，以及剩余 CALL-TARGET / CALL-ARGUMENT / STATEMENT 家族；须逐条实测，不得预设同根。
- **门状态不变：M22 overall NO-GO；门 2 PARTIAL；门 3/6/7 NO-GO。**
