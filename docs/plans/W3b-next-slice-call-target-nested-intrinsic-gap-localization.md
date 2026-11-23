# M22 W3-b 下一片计划：CALL-TARGET 族缺口定位（嵌套 intrinsic 作 record 字段值 / 实参）

> - created: 2026-11-21
> - owner: M22（W3-b 形状前沿闭合轨）
> - depends: STEP-0644（CONSTRUCT-VALUE 族闭合 + 账本 417）、commit `8208140`（`gw_record_construct_rhs_packed`）
> - status: **ct2-closed（2026-11-23，owner 授权放宽 List 投影边界后闭合）——CT2 `encode(join(input.arguments," "))` guest GREEN 且与 oracle 逐字节等同；外科式放宽（只动 construct 表达式投影，本地 cell/named-type 仍 fail-closed，STEP-0613g 仍绿）；join intrinsic 识别重新加上；账本 refreeze `LEDGER_CURRENT sites=417 pending=0`（仅 386 行号变/0 语义变）；bare-param 遗留 hunk 误删后已重建。W3-b parity 实测：component-equal 仍 3、CALL-TARGET 仍 11，本片解锁数 = 0（剩余 CALL-TARGET 不走 List 投影路径，另片）。详见 §9（取代 §8 的 blocked-refuted）。工具链已升 rustc 1.100 MSVC。STEP-0645 未取、未 commit/push（待 owner）。**

## 1. 现状（2026-11-21 STEP-0644 后全量 parity 复测）

42 条 accepted 语料分布：`component-equal` **2** / **CALL-TARGET 13**（最大族）/ **MATCH-SHAPE 10** / **CALL-TYPE 5** / **EXPRESSION 3** / `unsupported codegen source shape` 3 / `GWPACK-OTHER` 2 / 其他 4 / `rust-refused:E2029` 1（`for-loop-collections`，并发 RFC-0059 语义变更）。CONSTRUCT-VALUE 已清零。

## 2. 根因（2026-11-21 bisect + oracle IR 对拍，实测支撑）

**红锚**：`script-args-echo.sico`（26 行/1 fn/无 `use`）——oracle **接受**（EXIT=0，built component），guest 拒 `ERR:E-SH-IR-CALL-TARGET`。

**bisect 隔离**（最小 fixture，oracle 均接受）：
- **CT1**：`ok(ScriptOutput(stdout: sico.text.encode("x"), ...))` —— **单层** intrinsic 作字段值 ⇒ guest **成功发射 2028 B**（`exit=0`）。单层 intrinsic 字段臂（`construct_field_call_ir`）已工作（与 `call_in_a_construct_field` pin 一致）。
- **CT2**：`ok(ScriptOutput(stdout: sico.text.encode(sico.text.join(input.arguments, " ")), ...))` —— **嵌套** intrinsic 作字段值 ⇒ guest **拒 `ERR:E-SH-IR-CALL-TARGET`**。

⇒ **真病灶 = 嵌套 intrinsic 调用**：通用 record 臂的 `construct_field_call_ir` 只降**单层** intrinsic 字段值，**不递归展平嵌套调用**。

**oracle IR 标准形态**（`rust_ir(CT2)` dump，逐字节权威）——oracle 把嵌套调用**扁平化为顺序指令链**，内层先发、外层把内层 result 作参数：
```
{"result":1, "op":"project",  "base":0, "field":"arguments"}                       // input.arguments
{"result":2, "op":"const_string", "data":" "}                                    // " "
{"result":3, "op":"intrinsic", "name":"sico.text.join",  "arguments":[1,2]}      // 内层：join(args," ")
{"result":4, "op":"intrinsic", "name":"sico.text.encode", "arguments":[3]}       // 外层：encode(<inner result 3>)
{"result":5, "op":"const_string", "data":""}                                      // stderr ""
{"result":6, "op":"intrinsic", "name":"sico.text.encode", "arguments":[5]}
{"result":7, "op":"const_i64", "data":0}                                          // exit_code
{"result":8, "op":"construct", "name":"ScriptOutput", "fields":[{stdout,4},{stderr,6},{exit_code,7}]}
{"result":9, "op":"variant", "name":"ok", "payload":[8]}
```
关键：**外层调用的 `arguments` 引用内层的 `result` id**；每条指令的 `range` 覆盖其源码跨度（内层 `503-539`、外层 `486-540`，外层 range 含内层）；construct 字段 `stdout` 引用**最外层** result `4`。

## 3. 实现切片（预估，**以定位为准**）

1. `construct_field_call_ir`（或其上层 `construct_field_call_count`/`construct_lowering` 的 call 分流）需**递归展平嵌套 intrinsic**：后序遍历调用树，先发内层（各得独立 result id），外层 `arguments` 引用内层 result id，最外层 result 作字段值。
2. **result-id 预算**：`construct_field_call_count` 现返回单层调用的 id 数；嵌套需按调用树节点数计（`join`+`encode` = 2 ids）。`construct_lowering` 的 `cl_value_ids`/`cl_next_result` 累加须随之扩展。
3. **range 拼接**：外层指令 range 须含内层（源码嵌套跨度）；复用既有 `word_span_offset`。
4. 保持窄路由 typed refusal：非 intrinsic 的嵌套（如嵌套用户函数调用 / 非 call 表达式作内层）照旧 `ERR:`。

## 4. 开工前置（AGENTS §10.2 单写入方 + §7 纪律）

1. 取 STEP 号前核对 [`docs/steps/README.md`](../steps/README.md) 与 [`docs/ledger/status-log.md`](../ledger/status-log.md)（当前 M22 线到 **STEP-0644**）。
2. `selfhost/parser.sico` 单写入方：开工/收尾记 HEAD、worktree diff、文件 SHA。
3. **会失败-先行**：写最小差分测试，断言 CT2 的 `ok(ScriptOutput(stdout: <嵌套 intrinsic>))` 与 oracle canonical IR **逐字节等同**（改前 guest 报 CALL-TARGET，改后转 lowered）。红钉落 `runner/sico-runner/tests/selfhost_compiler.rs`。
4. 账本影响：新臂若带新 `checked_add` 守卫 ⇒ 账本 417→418+，循 STEP-0643/0644 纪律重冻结（census `EXPECTED_SITES`+rule、两处固件断言、外科式探针实测、`--update` ⇒ pending=0）。

## 5. 解锁面（预估，需实测）

此臂有望解锁 **CALL-TARGET 13 条**中含嵌套 intrinsic 的部分（`script-args-echo`/`script-word-count`/`script-json-filter`/`script-http-request` 等多为 `ok(ScriptOutput(stdout: <嵌套 encode>))` 形状）。若某条仍拒，其拒绝身份会精确落到下一形状前沿（如 async `spawn`/`await`、用户函数调用、多层 record），据实测身份再定后续片。**不预支解锁数**。

## 6. 诚实边界

- 本片是 W3-b 形状前沿中的**一族一刀**，闭合它不等于 W3-b 闭合（MATCH-SHAPE 10 / CALL-TYPE 5 / EXPRESSION 3 等族仍开放）。
- 全量 `selfhost_compiler` 套件 / 出口整轮电池 / 独立 CI 另计。
- 未翻任何门；M22 overall 仍 NO-GO 直至门 2/3/6/7 全闭合。
- **遗留预存红**（正交）：`sico_compiler_lowers_error_return_variant_construct_byte_exactly` pin 期望 CALL-TYPE、实发 CONSTRUCT-VALUE（`gw_rhs_error_arm` 硬编码 `InvalidInput`，未声明 case 落通用臂 fail-closed）；改 pinned 诊断需 owner 授权。

## 7. 实现记录（2026-11-21，fix-applied / 经验闸门被构建环境阻塞）

### 7.1 根因（订正本文件 §3 的预估——真病灶比预估更窄）

§3 预估病灶在 `construct_field_call_ir`/`construct_field_call_count` 不递归展平。**实测读码 + oracle IR 对拍订正**：展平/id 预算/range 机制**本就正确**——`construct_intrinsic_parts`（`:11831`）已通过 `construct_expression_parts`（`:11879`）递归降每个参数、后序发内层、外层 `arguments` 引用内层 result id、`cip_total` 即调用树节点数（`construct_field_call_count` `:11962` 直接返回它，**无需改**）、外层 range 天然含内层（`cip_offset`=外层首 token、`cip_range_end`=外层闭括号+1）。**真病灶 = `construct_intrinsic_kind`（`:11468`）的内建成员表只收录 `text.encode/concat/length`、`bytes.utf8_decode/length`、`u64.to_text`，不收录 `text.join`** ⇒ 嵌套内层 `sico.text.join(input.arguments," ")` 的 `construct_intrinsic_kind` 返回 `""` ⇒ `construct_intrinsic_parts` 返回 `""`（`:11833`）⇒ `construct_expression_parts` 落到 `construct_user_call_parts`（`:11821`）⇒ `function_declaration_index("sico")` 未命中 ⇒ `ERR:E-SH-IR-CALL-TARGET`（`:11686`）。与 committed parity 报告 `selfhost/w3b-component-parity-v1.json` 记录 `script-args-echo → ERR:E-SH-IR-CALL-TARGET` **实测一致**（红态既有经验证据）。

### 7.2 已落实现（`selfhost/parser.sico`，两处外科式最小改动）

1. **`:11488`** `construct_intrinsic_kind` 的 `text` 家族 else 链补 `join` → `cik_kind = "string"`（与 `concat` 同为 Text→string）。
2. **`:11860`** `construct_intrinsic_parts` 的 arity 表补 `join` → `cip_expected = 2`（`join(list, sep)` 二元；原表只特判 `concat`=2，故 `join` 二参会误落 `ERR:E-SH-IR-CALL-ARITY`）。

`construct_expression_parts`/`construct_field_call_count`/`construct_field_call_ir`/`construct_lowering` **均未改**（机制本就对）。

### 7.3 静态逐字节对拍（oracle 标准形态，§2 dump）

以 base=1 静态追 id 分配，`encode(join(args," "))` 经 `construct_intrinsic_parts` 产出：`project 1(input.arguments)` → `const_string 2(" ")` → `intrinsic join 3 args=[1,2]` → `intrinsic encode 4 args=[3]`（stdout 引最外层 4）；`stderr`=encode("")=`const 5`→`encode 6`；`exit_code`=`const_i64 7`；`construct ScriptOutput 8`；`variant ok 9 payload=[8]`。**与 §2 oracle dump 逐字节等同**。外层 encode range（486-540）天然含内层 join range（503-539）。

### 7.4 红钉（`runner/sico-runner/tests/selfhost_compiler.rs`）

新增 `sico_compiler_lowers_nested_intrinsic_construct_field_byte_exactly`：CT2 `ok(ScriptOutput(stdout: sico.text.encode(sico.text.join(input.arguments," ")), ...))` 断言与 `rust_ir` 逐字节等同；含单层 intrinsic 字段对照（应仍绿）+ 内层换未知名 `sico.text.frobnicate` 应仍 `ERR:E-SH-IR-CALL-TARGET`（窄路由 typed refusal 保留）。

### 7.5 已跑验证（部分）

- `sico outline selfhost/parser.sico`（Rust oracle 解析器）**EXIT=0** ⇒ 两处改动后 parser.sico **解析通过**、括号/if 嵌套平衡。
- 红钉编译曾确认（第一轮 `E0425` 后修为绑定 `outcome`），但因下述构建故障**未能跑通任何 runner 测试**。

### 7.6 ⚠️ 阻塞：构建环境故障（os error 1006）——经验闸门全部受阻

`cargo test --manifest-path runner/sico-runner/Cargo.toml <任何测试>` 在 **windows-sys v0.61.2 编译期**稳定失败：
`error: failed to add native library <target>/debug/deps/rustcXXXX/kernel32.dll_imports.lib: 文件所在的卷已被外部更改，因此打开的文件不再有效。(os error 1006)`。

- **跨 3 个独立 target 目录 / 2 个卷**均复现：`runner/sico-runner/target`（D:，851M 温缓存）、`target/ct2-fresh`（D: 冷）、`/c/SicoBuild/ct2`（C: 冷）——**非缓存损坏、非卷特定**，机器级故障。
- 病灶 = `windows-sys` GNU 目标的 `kernel32.dll_imports.lib`（dlltool 生成）在「生成→rustc 打开」之间被失效，典型 **Defender 实时防护 / 卷过滤驱动** 干扰 freshly-dlltool'd `.lib`。
- 磁盘空间充足（D: 74G / C: 360G free），非 disk-full。已清残留 windows_sys 部分产物、杀遗留 cargo 进程，均无效。
- **影响面 = 所有 runner 测试**（wasmtime→windows-sys 依赖链），与本片改动无关；本片改动前同样无法构建。
- **解除需 owner/环境侧动作**（本会话无 admin，未擅动）：① 把仓库 target 目录加 Defender 排除项；或 ② 重启清过滤驱动状态；或 ③ 确认 D:/C: 卷健康。

### 7.7 因阻塞未完成（须环境恢复后收尾）

- 跑通红钉转绿 + construct 族全部 byte-exact pin（`ok_return_construct`/`call_in_a_construct_field`/step0519/step0520/result_match_bound）+ 账本守卫不回归。
- 账本复核：本片两处改动**不新增 `U64.checked_add`/`match` 站**（纯 `if is_word` 臂），预期账本站数 417 **不变**；须跑 census 确认 `pending=0`、`--check`=`LEDGER_CURRENT`（若实测有变再循 STEP-0643/0644 重冻结）。
- 复测 W3-b parity（`w3b_measure_accepted_corpus_component_parity`），实测 CALL-TARGET 11 条（**注意：committed 报告实测 11 条，非 owner 口述 13 条**）中本臂实际解锁数（不预支）。§7.1 机制判断：`text.join` 嵌套形态的 `script-args-echo`/`script-task-collect`/`script-word-count` 等有望推进，但 `record-*`/`bit-ops`/`task-pair`/`modules-report` 等非 intrinsic 嵌套仍留下一前沿。
- 顺取 STEP-0645 + STATUS/status-log（**本会话未顺取**——循 AGENTS §3「无 exit 测试证据不分配 STEP」纪律，待经验闸门转绿再取号）。
- 未 commit/push（未获 owner 授权）。

## 8. 经验定位（2026-11-23，MSVC 平台交叉验证）——方案 A 前提被证伪

§7 的静态推演与「构建阻塞」诊断（§7.6）已过时。本节为本次会话的权威经验记录；证据等级 = MSVC 平台 runner 实测（**交叉验证**，权威仍以 GNU CI 为准）。

### 8.1 构建已解阻（MSVC 替代路径）

GNU 工具链 `windows-sys v0.61.2` 的 `kernel32.dll_imports.lib` os error 1006（机器级，疑 Defender/过滤驱动失效 dlltool 产物）**未修**，但改用 MSVC 绕开 dlltool：
`RUSTUP_TOOLCHAIN=1.98.0-x86_64-pc-windows-msvc` + `CARGO_TARGET_DIR=target/ct2-msvc`。既有绿测试（`ok_return_construct`）在 MSVC 上 PASS ⇒ 平台可信。guest 组件走内容 SHA 缓存。GNU 仍坏，需 owner/环境侧动作（Defender 排除 / 重启）。

### 8.2 判别性二分（决定性，推翻方案 A 前提）

对 construct 字段值 `sico.text.encode(<inner>)` 跑 guest-vs-oracle 对照：

| inner 形状 | guest | oracle | 判读 |
|---|---|---|---|
| `concat("a","b")`（纯字面量） | 绿 | 接受 | 嵌套展平本就工作 |
| `join("a","b")`（纯字面量） | 绿 | **拒绝**（join 第一参须 List） | guest 不查型，产 oracle 会拒的 IR |
| `utf8_decode(input.stdin)` | 绿 | 接受 | 跨字段嵌套本就工作 |
| `u64.to_text(bytes.length(input.stdin))`（双层） | 绿 | 接受 | 双层展平本就工作 |
| `u64.to_text(U64.literal(5))` | **CALL-TARGET** | 接受 | **真缺口（构造器字面量）** |
| `join(input.arguments," ")` | CALL-TARGET/EXPRESSION | 接受 | **List 边界（见 §8.3）** |
| `encode(input.arguments)`（直接 List 投影） | **EXPRESSION** | 接受 | **List 边界** |
| `encode(input.stdin)`（Bytes 投影） | 绿 | 接受 | 标量投影正常 |

**结论（推翻方案 A）**：`construct_expression_parts` 的「指令链 vs 单指令」机制**本就完整正确**——所有 oracle-合法的非 List、非构造器嵌套形状（纯字面量、跨字段、双层）均已绿。方案 A 要改的递归展平**不需要改**。

### 8.3 CT2 按字面形态不可闭合：落在刻意 pinned List 边界的错误一侧

`construct_field_kind`→`record_field_kind`→`record_scalar_kind("List")`→`ERR` ⇒ List 字段投影 fail-closed `EXPRESSION`。这是**有意的窄路由**，被 STEP-0613g codegen boundary 测试**钉死**（`let x = input.arguments` 须保持 `ERR:E-SH-IR-EXPRESSION`；注释明言 "at the refusal, not at an approximation"）。

关键：`sico.text.join` 签名 = `(List[Text], Text)→Text` ⇒ **任何 oracle-合法的 `join` 都需 List 第一参** ⇒ 在 construct 字段里必然撞此边界。CT2 `encode(join(input.arguments," "))` 因此**不可机械闭合**——闭合它 = 推翻已测量的 fail-closed 边界 = owner 级裁决（且会 un-pin STEP-0613g 测试），违反 AGENTS §5。

### 8.4 真正残留的合法嵌套缺口：构造器字面量（独立机制，另片处理）

`encode(u64.to_text(U64.literal(5)))`：oracle 接受（非 List），guest `CALL-TARGET`。机制 = `construct_intrinsic_kind` 只认 `sico.<family>.<member>(` 拼写；`U64.literal(`（无 `sico.` 前缀）不匹配 ⇒ 内层落 `construct_user_call_parts` ⇒ `function_declaration_index("U64")` 找不到 ⇒ CALL-TARGET。对比：`I64.literal(0)` 作**直接** construct 字段值走 `construct_field_value_ir` 专门认 `T.literal`，故单层绿；作**嵌套参数**则走 `construct_expression_parts` 断。**这是与方案 A 描述不同的独立机制，应另开切片。**

### 8.5 join 改动：已落→经验证不解锁任何合法程序→诚实回退

本轮曾给 `construct_intrinsic_kind`/`construct_intrinsic_parts` 补 `join`（kind=string, arity=2）。经验证明：合法 `join` 必带 List（§8.3）⇒ 该改动只让「oracle 会拒的」`join("a","b")` 在 guest 变绿，**不解锁任何 oracle-合法程序**。循 AGENTS §5「不保留无承载代码」**已回退**。parser.sico 现仅剩本片之前遗留的 `construct_field_value_ir` bare-param hunk（非本轮所改，按 AGENTS §7 保留）。

### 8.6 ⚠️ 自伤事故：行尾 CRLF（已修复，须引以为戒）

用 Python 文本模式写 `parser.sico`/`selfhost_compiler.rs`，Windows 默认 `
`→CRLF，把整文件 24549 行尾转 CRLF。git diff 因 autocrlf 归一化**未显示**，但 `parser_function_text` 直接搜 `
end function
` ⇒ 7 个 step05xx parser 测试齐 panic "function ends" 抓到。已二进制模式转回 LF（两文件 CRLF=0），step05xx 恢复 16 绿。**教训：编辑本仓源文件须保 LF，用二进制/`newline=''`；git diff 不报行尾扰动，测试会报。**

### 8.7 本轮最终树状态与验证（MSVC，全实测）

- `selfhost/parser.sico`：本轮改动**净零**（join 已回退）；仅剩遗留 bare-param hunk。
- `runner/sico-runner/tests/selfhost_compiler.rs`：旧 CT2 红钉 → 换成**绿色 byte-exact pin** `sico_compiler_lowers_nested_intrinsic_construct_field_byte_exactly`：钉 `encode(utf8_decode(input.stdin))` 与 oracle 逐字节等同（工作的展平机制）+ 断言 `encode(input.arguments)` 保持 `ERR:E-SH-IR-EXPRESSION`（List 边界）；doc 注释记录两处 typed-refusal 边界（List / 构造器）。diff 68 ins / 6 del。
- 验证：construct pin **6 绿 / 1 红**（唯一红 = `error_return_variant_construct`，§6 已记录的预存红，与本轮正交）；step05xx **16 绿**（含 step0519/0520 + STEP-0613g List 边界 pin）；新嵌套 pin **绿**。
- **账本未动**：本轮 parser.sico 净零改动 ⇒ 417 站不变，未跑 census（无改动即无 pending）。

### 8.8 诚实收口

- **CT2 未闭合**，且按字面形态**不可闭合**（owner 级 List 边界裁决才可能，见 §8.3）。
- 嵌套展平机制**已正确**（§8.2），本片原定改动不必要。
- 残留合法缺口 = 构造器字面量嵌套（§8.4），**另片**。
- **STEP-0645 未顺取**：本片未达其出口闸门（CT2 非绿、被边界挡），循 AGENTS §3「无 exit 测试证据不分配 STEP」。本轮产出（前提证伪 + 边界定位 + 绿 pin + 事故修复）登记于本 plan 与 status-log，不取 STEP 号。
- 未 commit/push（未获 owner 授权）。


## 9. Owner 授权放宽 List 投影边界——CT2 闭合（2026-11-23，MSVC 1.100.0 实测）

§8 的「不可闭合」结论被 owner 裁决推翻：**owner 指令「放宽边界」**，授权放宽 construct 字段值的 List 投影 typed-refusal。本节为权威记录。

### 9.1 精确放宽范围（外科式，不碰本地 cell / named-type）

先界定「字段投影」vs「本地 cell 存储」是两条路径——STEP-0613g pin 钉的是后者（`let/set` 本地 List/Bytes **cell**），不是前者（字段**投影**）。`construct_expression_parts` 的调用者**只有** `construct_intrinsic_parts:11879`（construct 字段值 intrinsic 的参数下降），`let/set` 与主函数体都不经过它 ⇒ 只放宽该点不波及本地 cell。

- 新增 `record_field_projection_ty_json`：scalar 走 `record_field_kind`（扁平 `{"kind":...}`）；`List[<scalar>]` 产嵌套 `{"kind":"list","data":{"kind":...}}`；**named-type 字段与更深嵌套仍返回 ""（fail-closed）**。
- 新增 `record_field_list_inner_scalar_kind`：从 record 声明读 `List [ <inner> ]` 的内层标量 kind。
- 新增 `construct_field_projection_instruction_json`：吃完整 `ty` JSON（标量扁平 / list 嵌套）构造 project 指令。
- **只**替换 construct 表达式投影点（原 `record_field_kind`→`record_field_projection_ty_json`，`construct_project_instruction_json`→`construct_field_projection_instruction_json`）。
- 重新加上 `join` 的 intrinsic 识别（`construct_intrinsic_kind` kind=string + `construct_intrinsic_parts` arity=2）。

### 9.2 CT2 闭合实测

`ok(ScriptOutput(stdout: sico.text.encode(sico.text.join(input.arguments," ")), ...))` → **guest GREEN，与 oracle canonical IR 逐字节等同（BYTE-EXACT）**。绿色 byte-exact pin `sico_compiler_lowers_nested_intrinsic_construct_field_byte_exactly` 重写为断言 CT2 + 内层未知名 `frobnicate` 仍 `CALL-TARGET`（窄路由保留）。

### 9.3 验证闸门（MSVC 1.100.0，全实测）

- construct 族：**6 绿 / 1 红**（唯一红 = `error_return_variant_construct`，plan §6 预存红，正交）。
- step05xx：**16 绿**，含 **STEP-0613g 本地 cell 边界仍绿** ⇒ 放宽只动投影、未碰本地 cell。
- 账本：我插入 helper/join 分支使下方 match 站行号偏移 ⇒ `LEDGER_STALE`；refreeze（default write，pending=0 且无 `--update` ⇒ 仅更新行号、verdict 全保留）后 **`LEDGER_CURRENT sites=417 pending=0`**，diff 验证 **386 处行号变化 / 0 处非行号变化**。
- 工具链：workspace crate 已要求 rustc 1.100（Rust 1.100.0 升级），改用 `1.100.0-x86_64-pc-windows-msvc` 冷重建（320s）。

### 9.4 ⚠️ 自伤事故 2：`git checkout` 误删 bare-param 遗留 hunk（已重建）

refreeze 前为排查行尾问题误跑 `git checkout -- selfhost/parser.sico`，把 §8.5 之外**前序未提交的 bare-param hunk（`cfv_param_idx`，STEP-0644 在途工作，不在 HEAD 也不在 stash）一并删除**。已从本轮早前捕获的 `git diff` 逐字重建（插回 `construct_field_value_ir` 本地 cell 块后、`CONSTRUCT-VALUE` 错误返回前），`cfv_param_idx` 3 处恢复，construct/step05 套件无回归。**教训：勿对有未提交改动的文件跑 `git checkout --`；本仓前序 WIP 常未提交。**

### 9.5 W3-b parity 实测：本片解锁数 = 0（诚实，不预支）

`w3b_measure_accepted_corpus_component_parity`（`--ignored --exact`，写 tempdir 不碰 frozen 报告）实测 accepted=42：
- **component-equal = 3**（script-args-echo / script-echo / script-reject）——**本片未解锁任何新条**（这三条本就 component-equal）。
- **CALL-TARGET 仍 11 条**（bit-ops-bitboard / control-flow-counter / modules-report / record-copy-on-write / record-list-field / record-nested / script-http-request / script-json-filter / script-stream-passthrough / script-task-pair / script-word-count）——**与 committed 报告 11 条相同，本片未减少**。
- 其余：MATCH-SHAPE 10 / CALL-TYPE 5 / EXPRESSION 4 / unsupported 3 / GWPACK-OTHER 2 / 各 1（CALL-ARITY/RETURN-TYPE/CALL-SHAPE/rust-refused E2029）。

**诚实判读**：CT2（construct 字段值的 List 投影）已真实闭合且逐字节对齐 oracle，但 corpus 剩余 11 条 CALL-TARGET **不走此路径**（病因 = user-call / record /其它 intrinsic 形状，非 List 投影）。本片对 W3-b corpus parity 的解锁数 = **0**。剩余 CALL-TARGET 属**各自独立前沿**（record-nested / record-list-field / script-word-count 等需另片定位其具体病因，不得假定 List 放宽可解锁）。

### 9.6 收口

- **CT2 闭合**（owner 授权放宽 + 逐字节 pin 绿）。
- **STEP-0645 未顺取**：owner 授权的是「放宽边界」这一具体裁决，未授权取号/commit；本片产出（CT2 闭合 + 放宽实现 + bare-param 重建 + 账本 refreeze + parity 实测）登记于本 plan。是否取 STEP-0645 / commit 留 owner。
- 未 commit/push。
