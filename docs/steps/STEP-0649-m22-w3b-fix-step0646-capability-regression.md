# STEP-0649 — M22 W3-b 修复 STEP-0646 能力回归（嵌套 intrinsic 作 `let` 绑定）+ 账本重冻结

> **2026-11-24 当前快照订正**：本条引用的旧 dive pin 名在当前二进制中不存在；当前有效 pin 为 `w3b_match_arm_user_call_byte_equal`。当前 `sico_compiler_lowers_checked_arithmetic_match_ir_closure_byte_exactly` 的冻结 helper 清单还漏了 `record_field_projection_ty_json` 与 `construct_field_projection_instruction_json`，在补齐前会在 Rust oracle 语义检查阶段以 E2031 失败，不能证明 guest 回归。STEP-0654 补齐该清单并重新取得当前 closure/全量站点证据；本条历史 verdict 分布不得替代当前测量。M22 overall 仍 NO-GO。

> - created: 2026-11-23
> - updated: 2026-11-23（根因定位 + 修复 + 外科探针 ir-equal + 全量并行重冻结 417 站 + 固件/守卫验证完成）
> - status: delivered locally（internal-fixture 证据；**未 commit/push；未翻任何门；M22 overall 仍 NO-GO**）
> - supersedes: STEP-0647 §5 的「重冻结被回归阻塞」处置——本片解除该阻塞并完成重冻结
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.7 R3/R4
> - depends: STEP-0646（引入回归的 ok 臂用户调用实现）、STEP-0647（定位回归并阻塞重冻结）、STEP-0648（版本化并行测量驱动器）
> - evidence-level: internal-fixture

## 1. 目的与结论

STEP-0647 发现 STEP-0646 的 ok 臂用户调用实现把 `checked_arithmetic_match_ir` 推到 guest 当前降级子集之外（closure 由 `ir-equal` 退化为 `guest-refused:ERR:E-SH-IR-EXPRESSION`），并把重冻结阻塞、红钉保留为回归信号。本片执行 STEP-0647 §5 给出的阻塞解除定义：**在 guest 当前降级子集内重新推导 ok 臂用户调用降级**，清除回归，然后重冻结账本。

**结论：回归已修复。** 根因是**单个**具体构造（非 STEP-0647 推测的「多处叠加」）：`let` 绑定的 RHS 是**嵌套 intrinsic 调用**。修复后 dive pin 保持 BYTE-EXACT 绿，`checked_arithmetic_match_ir` 全 closure 恢复 `ir-equal`（guest IR 与 Rust oracle 逐字节等同）。

## 2. 快速迭代诊断工具（本片方法论）

STEP-0647 的 bisect 之所以误判为「多处叠加、回退任一单 hunk 都不清」，是因为当时 EXPRESSION 缺陷与 CALL-SHAPE 缺陷**叠加**（先撞 EXPRESSION，修掉一处才暴露下一处），且每轮验证用 ~60s 的外科探针（含组件轴 + sha）。

本片先建**秒级诊断循环**再 bisect：

- 临时诊断探针 `zz_diag_callshape_probe`（`#[ignore]`，交付前移除）：
  - `SICO_DIAG_FUNCTION=<name>`：用 `match_sico_closure` 构建该冻结函数的 closure、只跑 `run_guest`（跳过组件轴/sha），~5s/轮，把 closure source 落盘 `target/tmp/diag/last-closure.sico`。
  - `SICO_DIAG_SOURCE=<file>`：跑任意可编辑 `.sico` 文件——**改文件不需重建**，把 bisect 循环降到秒级。
- 截断 bisect：在函数体的**零嵌套深度分割点**插入提前 `return "{}"`，二分定位触发区域（保留前缀清除 ⇒ 触发在后缀）。

## 3. 根因 bisect（干净隔离）

对 `checked_arithmetic_match_ir`（535 行函数体，51 个零深度分割点）截断二分：

| 变体 | 保留区域 | 结果 |
|---|---|---|
| 整函数体 trivial | — | 清除（exit=0）⇒ 问题在函数体内 |
| 保留到 2741（新代码前） | — | 清除 |
| 保留到 2872（含 H1 ok_is_user_call 检测 + H2 ok_value_start + **H3 ok_value_end**） | 2742–2872 | **CALL-SHAPE** |
| 保留到 2794（仅 H1） | 2742–2794 | 清除 |
| 保留到 2858（H1+H2） | 2742–2858 | 清除 |

⇒ 触发点唯一锁定在 **H3（ok_value_end 计算，2865–2872）**。再对 H3 内三个候选构造逐一隔离：

| 变体 | 改动 | 结果 |
|---|---|---|
| 提升 if 块内 `let ok_call_close` 到 if 外 | 块内 `let`→`set` | 仍 CALL-SHAPE ⇒ 块内 `let` 非触发点 |
| 中和 `word_span_offset` 5 参调用 | `set ok_end_base = ok_value_start` | 仍 CALL-SHAPE ⇒ 5 参调用非触发点 |
| 中和 `let ok_end_addend = sico.bytes.length(sico.text.encode(binding_name))` | `let ok_end_addend = U64.literal(0)` | **清除** ⇒ **触发点 = 嵌套 intrinsic 作 let 绑定** |
| 把嵌套 intrinsic 拆成两个单调用 let | `let binding_encoded = sico.text.encode(...)` + `let ok_end_addend = sico.bytes.length(binding_encoded)` | **清除** ⇒ 修复确认 |

**根因**：guest 前端支持「嵌套 intrinsic 作 match **实参**」（HEAD 里 `match U64.checked_add(ok_value_start, sico.bytes.length(sico.text.encode(binding_name)))` 正是此形），但**不支持「嵌套 intrinsic 作 `let` 绑定 RHS」**。STEP-0646 的 H3 重构把该嵌套 intrinsic 从 match 实参改写成了 `let` 绑定，触发 `E-SH-IR-CALL-SHAPE`。STEP-0647 观察到的「回退任一单 hunk 都不清」是因为 H3 在多个截断前缀里都存在、且当时 EXPRESSION 与 CALL-SHAPE 叠加。

## 4. 修复

`selfhost/parser.sico` 的 `checked_arithmetic_match_ir`，把 ok 值 end 的被加数从嵌套 intrinsic let 拆成两个单调用 let：

```
let binding_encoded = sico.text.encode(binding_name)
let ok_end_addend = sico.bytes.length(binding_encoded)
```

各自 RHS 是单次调用（全文件通用、guest 支持的模式）。if 用户调用分支仍 `set ok_end_addend = U64.literal(1)`、`set ok_end_base = word_span_offset(...)`（已验证非触发点）。

**验证**：
- dive pin `sico_compiler_lowers_user_call_in_match_arm_byte_exactly`：**绿**（BYTE-EXACT 保持）。
- `checked_arithmetic_match_ir` 全 closure guest 降低：exit=0（CALL-SHAPE 清除）。
- 外科式探针 `sico_compiler_probes_the_match_site_closure_bound`（冻结 bound 256fn/1MiB 未上调）：verdict = **`ir-equal+component-other:FuelExhausted`** —— 与 HEAD 完全一致；`ir-equal` = guest IR 与 oracle 逐字节等同（**回归清除**），`FuelExhausted` 是预存发射端燃料墙（owner D-B，非回归）。

## 5. 账本重冻结（101 组全量并行实测）

用 STEP-0648 入库的并行驱动器（8 worker，各隔离 TMP，冻结 bound 256fn/1MiB 未上调）全量实测 101 组，合并后 `SICO_M22_MATCH_ACTUAL=actual-refreeze.json census --update`。

**站数 418 → 417**：本片的 H3 修复把 STEP-0646 的 ok_value_end 守卫从 if/else 双 `checked_add` match 合并为单个顶层 match，这消除了 STEP-0646 新增的第 418 站（它本就是 if 臂的重复守卫）。故候选集回落到 417；`census EXPECTED_SITES` 与两处固件计数断言同步 418→417。净效果优于 STEP-0646：获得 ok 臂用户调用能力且**不引入额外 match 站**。

**账本结果**：`LEDGER_WRITTEN sites=417 pending=0` → `LEDGER_CURRENT sites=417`。verdict 分布：95 `ir-equal+component-equal` / 290 `ir-equal+component-other` / 25 `closure-too-large` / 7 `guest-refused`。

两类变更（都诚实正确）：

1. **修复主回归**：`checked_arithmetic_match_ir` 全 7 站（MS-376..382，含 ok_value_end 的 MS-379）由 STEP-0647 记录的 `guest-refused:ERR:E-SH-IR-EXPRESSION` 恢复为 **`ir-equal+component-other:FuelExhausted`**（IR 轴与 oracle 逐字节等同，组件轴预存燃料墙）。
2. **纠正预存账本漂移**：`general_while_function_ir` 7 站由 HEAD 账本记录的 `ir-equal+component-other:FuelExhausted` 更正为 **`guest-refused:FuelExhausted`**。**归因（实测）**：把 parser.sico stash 回 HEAD 后重测该组**同样得 `guest-refused:FuelExhausted`**——即 HEAD 账本本身对该组已陈旧（其 closure 因近期 W3-b 提交对共享 helper 的改动长大、越过 IR 燃料墙，而账本未随之重冻结）。此旋转**非本片或 STEP-0646 引入**，重冻结是纠正而非洗绿（`guest-refused:FuelExhausted` 是 typed、可归因的燃料墙拒绝，owner D-B 不上调限额的既定结果）。STEP-0647 §3 曾把它归因为 STEP-0646 closure 增长——本片实测订正：HEAD 上即已 guest-refused。

**验证**：
- `census --check` = `LEDGER_CURRENT sites=417`；`every_match_site_is_measured_on_the_component_axis` **ok**。
- dive pin `sico_compiler_lowers_user_call_in_match_arm_byte_exactly` **ok**（BYTE-EXACT）。
- construct 族 + match 臂回归守卫批：**7 绿 / 1 红**；唯一红 `error_return_variant_construct` 经 stash 归因在 HEAD parser 上**同样失败**（STEP-0644/0645 记录的预存红，`gw_rhs_error_arm` 硬编码 `InvalidInput` 缺口，与本片正交）。
- 结构校验（`reproduces` 固件的站点 line/head/param-count 前置检查）通过（此前 MS-379 快速失败系二进制内嵌旧账本所致，重建后消除）。

## 6. 诚实收窄

- `sico_compiler_reproduces_the_frozen_match_site_ledger` **全量整轮未跑**（它结构校验通过后会串行重测全部 417 closure，~130 min）——循 STEP-0643 先例显式推迟；本片以并行全量测量（101 组/417 站）+ `census LEDGER_CURRENT` + 组件轴固件 + dive pin + 结构前置校验 + 外科探针 ir-equal 作为重冻结证据。
- 本机 GNU 工具链仍坏（os error 1006）⇒ 全程 MSVC 交叉验证，权威以 GNU CI 为准；未据 MSVC 单独翻任何门。
- 临时诊断探针 `zz_diag_callshape_probe` 已移除并重建干净二进制；`target/tmp/diag/` 变体与并行 scratch 已清理、未入库。
- `general_while_function_ir` 的预存漂移纠正（ir-equal→guest-refused）虽经 HEAD 实测归因、非本片引入，但它是 IR 轴的一次能力记录变化（原记 ir-equal、实为燃料墙拒绝），owner 宜知悉。
- 未跑出口整轮/独立 CI；未 commit/push。

## 7. 门状态

未翻任何门。门 2 仍 PARTIAL、门 3/6/7 仍 NO-GO、**M22 overall 仍 NO-GO**。本片清除 STEP-0646 引入的能力回归、纠正一条预存账本漂移、完成 W3-b 账本 417 站重冻结，使账本重新与冻结 S 一致、清除实现片引入的唯一红钉。

## 8. W3-b accepted 语料 parity 基线（本片附加测量，2026-11-23）

新增可复现基线工具 `tools/measure-m22-w3b-parity-live.ps1`：直接对已重建的 MSVC 测试二进制跑 ignored 探针 `w3b_measure_accepted_corpus_component_parity`，**实时流式输出每条 accepted 语料的测量 verdict**（`W3B_MEASURED path=… axis=…`），并汇总轴分布（`-ReportOnly` 复用已有报告）。绕过本机坏掉的 GNU `cargo test`（runner workspace 钉 GNU，os error 1006），权威仍以 GNU CI 为准。

**accepted 语料 parity 基线（42 条，实测 6.7s）**：`component-equal` **3** / `guest-domain:invalid-input` **38** / `rust-refused` **1** ⇒ `W3B_NOT_CLOSED`。受阻族分布（后续降级工作主靶）：

| 受阻族 | 条数 |
|---|---|
| `E-SH-IR-CALL-TARGET` | 11 |
| `E-SH-IR-MATCH-SHAPE` | 10 |
| `E-SH-IR-CALL-TYPE` | 5 |
| `E-SH-IR-EXPRESSION` | 4 |
| `unsupported codegen source shape` | 3 |
| `E-SH-IR-GWPACK-OTHER` | 2 |
| 其余（CALL-ARITY/RETURN-TYPE/CALL-SHAPE/for-scope 各 1；rust-refused 1） | 5 |

CALL-TARGET(11) + MATCH-SHAPE(10) = 21 条为 W3-b closure 的最大两族，是下一批降级器修复片的优先靶。本片仅交付基线工具与测量，未做语料降级、未翻任何门、未 commit/push。

### 8.1 MATCH-SHAPE 首个精确形状起点（2026-11-23 诊断）

以 `SICO_M22_W3B_FILTER=checked-mul-div` 定位到 MATCH-SHAPE 族的一个确切形状：**对双参 intrinsic 调用的 match**，`tests/end-to-end/checked-mul-div.sico:26`：

```
match I64.checked_mul(I64.literal(6), I64.literal(7)):
  case ok(p): …
  case error(_): …
end match
```

guest 前端报 `E-SH-IR-MATCH-SHAPE`（Rust oracle 接受，`rust=…` 字节>0、`guest=0`）。对照 match 账本侧：同一构造（match 臂内 intrinsic + ok 绑定）在 STEP-0649 已修为识别器支持，但**语料走的是前端 match-shape 识别器路径**（`selfhost/parser.sico` 的 `lower_user_match_*` 特化分支），对「双参 intrinsic 作为 match scrutinee」缺一个识别器分支。红-first 降级片起点：先写会失败的差分（该 scrutinee 形状 → 期望 ir-equal）、再在对应 `lower_user_match_*` 加双参 intrinsic scrutinee 分支、对拍 oracle 字节等同。

**2026-11-23 续诊断（只读，锁定拒绝点）**：分派逻辑在 `parser.sico:23208–23214`——scrutinee 首词 `sico` → `list_get_match_ir`；**否则一律走 `checked_arithmetic_match_ir`**（23211）。而 `checked_arithmetic_match_ir`（`parser.sico:21973`）的形状解析**已支持双参 intrinsic（receiver.dot.operation(open left, comma right)）+ ok(p)/error(_) 臂**。故 `I64.checked_mul(I64.literal(6), I64.literal(7))` 会路由进它却仍报 `E-SH-IR-MATCH-SHAPE` ⇒ 拒绝点收窄到二者之一：(a) 前置守卫 `match_count==1`（`parser.sico:23198`）——`checked-mul-div.sico` 单函数体含 8 个 match，若该守卫要求整函数恰一 match 则被挡；(b) `checked_arithmetic_match_ir` 内部更深的 ok/error 臂返回形状校验（21973 后半，未逐行读）。下一轮先以 `SICO_M22_W3B_FILTER=checked-mul-div` 单跑 + 探针 ir dump 在 (a)/(b) 间定谳，再改（若为 (a) 则需支持多 match 函数体的逐 match 路由；若为 (b) 则补 checked_mul/checked_div 的返回类型分支）。

**2026-11-23 定谳订正（撤回上一轮的 (a)，改判 (b)）**：上一轮据「checked-mul-div 函数体含 8 个 match ⇒ 进不了 `match_count==1` 块」判为 (a)，**该前提有误**。续读 `parser.sico:22953–22963`：`match_count>1` 的函数走 `general_while_function_ir`（22963，general 路由），其失败报 `E-SH-IR-GWSKIP`/FuelExhausted，**不报 MATCH-SHAPE**。而实测 checked-mul-div 报的是 `E-SH-IR-MATCH-SHAPE` ⇒ 它**确实进入了** `match_count==1` 块（23211 → `checked_arithmetic_match_ir`）。（8 个 match 分布在文件多个函数，含该 scrutinee 的那个函数体恰 1 match。）故真因 = **(b)**：`checked_arithmetic_match_ir`（21973）的形状解析虽支持双参 intrinsic + ok/error 臂，但其 ok 臂期望 `case ok(p): <单个表达式>`；而 `checked-mul-div.sico:27–32` 的 ok 臂是 `case ok(p): if I64.equal(p,…): … else: … end if`——**ok 臂内含 if 控制流而非纯表达式**，落在该识别器更深处的 ok-臂形状校验（21973 后半，21973+ 起逐 token 校验 ok_return 后是否紧跟可发射表达式）被拒。**下一轮红-first 降级片（更正）**：先写会失败的差分（ok 臂含 if 控制流的双参 intrinsic match → 期望 ir-equal），再扩展 `checked_arithmetic_match_ir` 的 ok 臂以接受臂内 if/控制流（或拆 ok 臂为前置 let + 纯表达式返回），重建后 dive pin + 417 站账本无回归 + `SICO_M22_W3B_FILTER=checked-mul-div` parity 复测。侵入共享热路径，须完整回归电池。

**2026-11-24 最终订正（撤回 (b)，真因 = `gw_match_open_pack` 通配臂硬拒；详见 STEP-0650）**：STEP-0650 证伪本节 (b)——`checked-mul-div.sico` 报 MATCH-SHAPE 的函数体**多 match，走 `general_while_function_ir`**（不进 `match_count==1` 的 `checked_arithmetic_match_ir` 块）。真因 = general-while 路径 `gw_match_open_pack`（`parser.sico:17034`）对 ok 臂绑定名 `if is_word(...gmo_bind...,"_"): return ERR:E-SH-IR-MATCH-SHAPE` 的**无条件硬拒**（`case ok(_)`/`case error(_)` 通配臂一律被拒）。STEP-0650 尝试"删硬拒 + `gmo_wild` 门控 `write_local`"修复，重建 ≥3 次二进制，parity **始终仍 MATCH-SHAPE**（直译不足以复现 oracle 字节）⇒ **未闭环、已回退**，parser.sico 恢复 STEP-0649 状态、417 站账本未动。下一轮起点（见 STEP-0650 §2）：先 dump oracle 对通配臂的确切 canonical IR（cell 分配/value id 链/主体指令/error 臂 `parser.sico:18727` 交互），据形状改。accepted parity 仍 3/42。