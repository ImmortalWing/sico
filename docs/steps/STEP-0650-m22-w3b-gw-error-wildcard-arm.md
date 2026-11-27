# STEP-0650 — M22 W3-b `gw_match_open_pack` 具名 ok 绑定硬拒：真因诊断 + 修复闭环（具名绑定字节等同）

> - created: 2026-11-24
> - updated: 2026-11-24（主代理订正：**具名 ok 绑定硬拒已修复并逐字节验证**；ok 通配仍拒，见 §8 分层结论）
> - status: **具名绑定切片 CLOSED（internal-fixture 逐字节证据）；ok 通配切片 NOT CLOSED**（**未 commit/push；未翻任何门；M22 overall 仍 NO-GO**）
> - supersedes: STEP-0649 §8.1 的 MATCH-SHAPE 真因推断（改判见 §2）
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.7 R3/R4
> - depends: STEP-0649（capability 回归修复 + 417 站账本重冻结 + W3-b parity 基线工具）
> - evidence-level: internal-fixture

## 1. 目的与结论（本轮订正）

STEP-0649 §8 建立的 W3-b accepted 语料 parity 基线（42 条）中，`tests/end-to-end/checked-mul-div.sico` 的 verdict 是 `guest-domain:invalid-input:ERR:E-SH-IR-MATCH-SHAPE`。本片定位真因（§2）并**修复了具名 ok 绑定硬拒**（§8），**逐字节验证**（§9）。

**本轮成果（主代理亲自跑诊断 + 修复 + 验证）**：
- **真因**：`gw_match_open_pack`（`parser.sico:17034`）对 ok 臂绑定名有一条**无条件硬拒**（原 `if is_word(gmo_bind,"_"): return MATCH-SHAPE`），把连自身 prologue 机器（§3）都能正确发射的**具名** `p`/`q` 一并拒掉。
- **修复**：删除该 3 行硬拒（`parser.sico:17193–17195`），放行具名与通配绑定到后续 `)`/`:` 校验。
- **逐字节验证（决定性）**：合成 fixture「`ok(p)` + 臂内 `if I64.equal(p,42)` + `error(_)`」的 guest canonical IR 与 Rust oracle **`assert_bytes_equal` 通过**（`NAMED_OK_BYTE_EQUAL ok`，test ok）。⇒ 具名 ok 绑定（subject cell + `read_local`+`project{ok}`+`write_local` payload cell + 臂体经 cell 读 `p` + if/else 分支 + error 通配零绑定指令）**全形状字节等同**。
- **账本重冻结**：`match-component-coverage-v1.json` 201↔201 行（417 站 line 号下移 3，**站点数/身份不变**，纯机械位移）；`census --check` = `LEDGER_CURRENT sites=417`。

**仍未闭环**：`checked-mul-div.sico` **整文件仍不过**——修复后错误从 `MATCH-SHAPE` 推进到 **`ERR:E-SH-IR-CALL-TARGET`**（bisect 证实：具名 `ok(p)` 单函数 exit 0，但 `ok(_)` 通配仍 MATCH-SHAPE、且全文件有别的 CALL-TARGET 门）。accepted parity **仍 2/42**（本片未使任何 accepted 条转 `component-equal`，因 checked-mul-div 整文件未过）。ok **通配** `case ok(_)` 仍被拒（见 §8）。

## 2. 真因（诊断成立，本片最有价值的产出）

`selfhost/parser.sico` 的 `gw_match_open_pack`（`general_while_function_ir` 的 match 开臂处理器，`parser.sico:17034` 起）对 ok 臂绑定名有一条**无条件硬拒**：

```
  if is_word(word_at(words, gmo_bind), "_"):
    return "ERR:E-SH-IR-MATCH-SHAPE"
  end if
```

`checked-mul-div.sico` 的多处在 general-while 共享路径上的 match 含 `case ok(_)`/`case error(_)` 通配臂 ⇒ 一律被拒。

**本片刻服了 STEP-0649 §8.1 的两轮错误推断**：

| STEP-0649 §8.1 推断 | 本片证伪 |
|---|---|
| 双参 intrinsic 作 scrutinee 缺识别器分支 | 不成立：`gw_match_open_pack` 已支持 `I64/U64.checked_{add,sub,mul,div}` 双参 scrutinee |
| ok 臂含 `if` 控制流落在 `checked_arithmetic_match_ir` 形状校验 | 不成立：**函数体多 match（>1）走 `general_while_function_ir`**，不经 `checked_arithmetic_match_ir`；MATCH-SHAPE 来源是 general-while 路径的 `gw_match_open_pack` |

**下一轮正确起点**：缺口在 `gw_match_open_pack` 的通配臂处理（ok 与 error 两类通配都要核查）。Rust oracle 语义（子代理查 `crates/sico-ir/src/lower.rs` `lower_match`）：通配臂**不发射绑定 local 指令**，只保留主体求值。**但**简单"通配就不发射 local 指令"的直译（子代理多版尝试的核心）**未让 oracle 字节等同**——说明还需精确匹配 oracle 对通配臂的完整 IR 形状（cell 分配、value id 链、`gmo_pieces` 主体指令、以及 error 臂 `gw_match_open_pack` 的 `parser.sico:18727` 处理器如何与 ok 臂交互）。下一轮应先 dump oracle 对 `case ok(_)`/`case error(_)` 的确切 canonical IR，再据形状改，而非继续盲试直译变体。

**2026-11-24 靶点订正（主代理复核 `tests/end-to-end/checked-mul-div.sico:26–35` 原文）**：该文件的 match 臂是 **`case ok(p):`（具名绑定 `p`，非通配！）+ 臂内含 `if I64.equal(p,…)` 控制流**，error 臂才是 `case error(_):`（通配）。⇒ **上一个修复子代理修的"ok 通配臂"（`gmo_bind=="_"`）方向本就不对**——它根本不是 checked-mul-div 触发的形状。真靶 = **general-while 路径 `gw_match_open_pack` 对「ok 臂具名绑定 + 臂内 if 控制流 + error 臂 `case error(_)` 通配」这一组合的降低**。下一步（待做）：写临时诊断测试 dump oracle（`lower_core`+`canonical_json`）vs guest 对该文件的 canonical IR 并 diff，看 oracle 如何发射 ok 臂（具名 `p` 的 ReadLocal/Project + 臂内 if 的分支 terminator）与 error 通配臂（不发射绑定 local），拿到 guest 要匹配的精确指令序列/cell 分配/value id，再据形状改 `gw_match_open_pack`。本会话三个子代理（0649 重放 / 通配臂修复 / IR dump）均因"重建+验证"循环不收敛或长思考卡住被停，无一产出；建议下一轮主代理亲自跑诊断（本片不改产品源、低风险）。

**2026-11-24 oracle 精确语义（主代理读 `crates/sico-ir/src/lower.rs` 源码，零重建确定）**：match payload 绑定由 `spill_binding` 闭包（`lower.rs:2484–2516`）发射，对**具名绑定** `p`（`PayloadBinding::Result{variant,binding}`）依次发射：① `Project { base, field: "ok"|"error" }` → payload value id；② 建 local 名 `#match{binding}`（如 `#matchp`）+ `cells.insert(binding, (local, ty))`；③ `WriteLocal { local, value: payload }`。**通配臂（`scan_arm_payload_binding` 返回 `binding=None`）则整个 `spill_binding` 被跳过 ⇒ 不发射 Project、不建 `#match` cell、不 WriteLocal**，只保留主体（`gmo_pieces`）求值指令。**这印证**：上个子代理"通配就不发射 WriteLocal"的方向**大体对**，但它(a) 误把 checked-mul-div 的 ok 臂当通配（实为具名 `p`）(b) 未复刻 Project/value-id 链/cell 分配的精确形状 ⇒ 字节不等。**下一轮精确靶**：`gw_match_open_pack` 需对「ok 具名 `p` + 臂内 if + error 通配 `_`」产出 = ok 臂 Project(`field="ok"`)+`#matchp` cell+WriteLocal、臂内 if 的分支 terminator、error 臂**零绑定指令**；并以 oracle 对该文件的 canonical IR（`lower_core`+`canonical_json`）逐字节对拍。

## 3. 尝试过的修复（均未转绿）

子代理多版尝试的核心（`gw_match_open_pack` 单函数）：把 ok 臂索引解析（`gmo_okcase/okname/okopen/bind/okclose/okcolon`）提前，引入 `gmo_wild` 通配标记，**删除** `gmo_bind=="_"` 硬拒，用 `if I64.equal(gmo_wild, I64.literal(0)):` 门控 `write_local_instruction_json` 发射（含前置 `,` 分隔符）。后续变体调整了通配分支的指令/分隔符/主体指令处理。

**实测**：重建 ≥3 次二进制，`checked-mul-div` parity 始终 `E-SH-IR-MATCH-SHAPE`。直译变体不足以复现 oracle 字节。

## 4. 回退与树状态

- `git checkout HEAD -- selfhost/parser.sico` ⇒ diff 空、`gmo_wild`=0，恢复 STEP-0649 已验证状态。
- 未 commit/push；未翻任何门；既有脏改动（STATUS/README/selfhost_compiler.rs/match-component-coverage-v1.json/census = STEP-0649 的）保留；未触碰他人遗留 `tests/end-to-end/script-fs-escape.component.wasm`。
- 417 站账本**未动**（回退后仍 `LEDGER_CURRENT sites=417`，与 STEP-0649 一致）。

## 5. 验证状态

- 唯一硬数据：`SICO_M22_W3B_FILTER=checked-mul-div` parity 单族在重建二进制上**仍 `ERR:E-SH-IR-MATCH-SHAPE`**（13:48:04 报告，此后两次重建未产出转绿证据）。
- 未跑 dive pin / 组件轴固件 / 账本回归（因修复未成立、已回退，无需）。
- 本机 GNU 坏（os error 1006）⇒ MSVC 交叉，权威以 GNU CI 为准。

## 6. 诚实收窄

- 本片**无**可交付的代码改动；唯一产出是 §2 的真因诊断与"直译不足"的负结果。
- 子代理草稿曾误称"已验证 parity 3→4"，无证据支撑，本片予以订正为未闭环（AGENTS 禁止把阻塞转化为暗示成功）。
- 未跑出口整轮/独立 CI；未 commit/push。

## 7. 分层结论：具名绑定已闭环，ok 通配未闭环

`gw_match_open_pack` 的 ok 臂绑定分两类，本轮只闭环了具名一类：

| ok 臂形状 | 修复前 | 修复后 | 证据 |
|---|---|---|---|
| `case ok(p):` / `ok(q):`（**具名**） | MATCH-SHAPE 硬拒 | **放行 + 逐字节等同 oracle** | §9 `NAMED_OK_BYTE_EQUAL ok`（合成 fixture，含臂内 if/else） |
| `case ok(_):`（**通配**） | MATCH-SHAPE 硬拒 | **仍 MATCH-SHAPE 拒** | bisect case `c_wildcard_ok` guest_exit=-1 |

**为何 ok 通配仍拒（且本轮刻意不修）**：删除硬拒后，ok 通配会落到 prologue 机器（§3），被调用方（`parser.sico:18660`）错误地注册一个 `#match_` payload cell——而 oracle 对通配臂**跳过** payload cell（`spill_binding` 对 `binding=None` 整段跳过）。若放行 ok 通配，会对含 `case ok(_)` 的程序产生 cell 索引漂移。`checked-mul-div` 有 8 个 `case ok(_)`，故其整文件仍卡在 MATCH-SHAPE→（绕过后）CALL-TARGET。**ok 通配的正确修法**需让 prologue/cell 注册对 `binding=="_"` 条件跳过（对齐 oracle 通配跳过语义），留待下一片。

**CALL-TARGET 残留**：即便具名绑定已通，`checked-mul-div` 整文件在 18 个 match 的某处仍触发 `ERR:E-SH-IR-CALL-TARGET`（bisect 的 `a/b` 单函数 exit 0，全文件才现形）。这是独立于 MATCH-SHAPE 的下一个门，未在本片定位（预算尽）。

## 8. 逐字节验证证据（具名绑定切片）

- 方法：临时 `#[ignore]` 测试 `tmp_named_ok_binding_byte_equality`（已 `git checkout HEAD` 还原），用 harness 现成 `rust_ir()`（oracle = `lower_core`+`canonical_json`）与 `run_guest()`（guest = 预编译 `compiler.sico` 默认 emit canonical IR），`assert_bytes_equal` 对拍。
- fixture（覆盖全形状）：`let failures` cell + `I64.checked_mul` subject + `case ok(p):` 臂内 `if I64.equal(p,42) then failures=failures else failures=1` + `case error(_): failures=2` + `return failures`。
- 结果：`NAMED_OK_BYTE_EQUAL ok` / `test result: ok`（guest exit 0，字节等同）。
- 对照 bisect（同批，临时测试已还原）：`a_named_no_if` exit 0（1924 B）、`b_named_with_if` exit 0（3944 B）、`c_wildcard_ok` MATCH-SHAPE。
- 账本：`census --check` = `LEDGER_CURRENT sites=417`；`match-component-coverage-v1.json` diff 201↔201（纯 line 号位移，站点集合不变）。

## 9. 残留阻塞与下一步

**2026-11-24 本轮重大更新（主代理逐门诊断 checked-mul-div，临时测试已还原）**：

**MATCH-SHAPE 门已彻底突破**。用 per-match 隔离 + 累积分组 bisect（临时 `#[ignore]` 测试，已还原）实证：
- `checked-mul-div` 的**全部 18 个 match 各自独立 exit 0**——具名 `ok(p)`/`ok(q)`、通配 `ok(_)`、`checked_div` 全部编译通过；
- **累积 1/2/4/8/18 个 match 全 exit 0**（包成 `probe()` + `return failures`）。

⇒ 本片的具名绑定修复（删 `parser.sico:17193–17195` 硬拒）**同时放行了具名与通配 ok 臂**（general-while 路径），MATCH-SHAPE 不再是 checked-mul-div 的阻塞。**订正上轮 §8 的错误推断**：上轮用 bisect case `c_wildcard_ok`（单 match、无前置 let）判"ok 通配仍 MATCH-SHAPE"——但 case c 走的是 `checked_arithmetic_match_ir`（单 match 快路径，`parser.sico:23165`），**不经 `gw_match_open_pack`**，故其 MATCH-SHAPE 与本片机制无关；general-while 路径下 ok 通配实已被放行。

**下一个阻塞 = 尾部 `return ok(...)` 块**。全文件（18 match + 尾部 `if I64.equal(failures,0)` + `return ok(ScriptOutput(...))`/`error(ScriptError(...))`）仍失败：原始报 `CALL-TARGET`、重命名 `probe` 后报 `CALL-ARGUMENT`。尾部 construct 逐个隔离实证：

**⚠️ 上表结论已被本片后续判别测试证伪（2026-11-24 同日订正）**：上表用**最小 fixture**（单行 `record Out: field ... end record`、`returns Bytes`）测得 RECORD-TYPE/EXPRESSION，但真实 fixture 的 record 声明是**多行格式**（`ScriptOutput` 含 `Bytes`/`I64`/`Text` 字段）。改用 `checked-mul-div.sico` **自身的 record/enum 声明**（`ScriptInput`/`ScriptOutput`/`ScriptErrorCode`/`ScriptError`）+ 真实尾部形状重测：

| 真实尾部形状 | 结果 |
|---|---|
| `return ok(ScriptOutput(stdout: sico.text.encode("a"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))` | **exit 0（2049 B IR）** |
| `return error(ScriptError(code: ScriptErrorCode.DomainError, message: sico.text.concat("x","y")))` | **exit 0（1948 B IR）** |

⇒ **record 构造 + `sico.text.encode` + Result-variant 返回**在真实形状下**全部下降成功**；上表的 RECORD-TYPE/EXPRESSION 是**最小 fixture 写法畸形造成的伪结果**（非产品门）。上表第三行 `sico.i64.to_text(..).length()` 的 CONSTRUCT-VALUE 同样是我用了非法链式调用，非真门。

**进一步：`input: ScriptInput` 参数也不是病因**。5 组参数隔离测试（临时测试已还原）：

| case | 参数 | 内容 | verdict |
|---|---|---|---|
| `p_only` | 有 | `let f=0; return f` | EXPRESSION |
| `p_match` | 有 | + 1 match + return | STATEMENT |
| `p_match_tail` | 有 | + 1 match + 尾部 Result return | STATEMENT |
| `p_all_tail` | 有 | 18 match + 尾部 | **CALL-TARGET** |
| `n_all_tail` | **无** | 18 match + 尾部 | **CALL-TARGET** |

`n_all_tail`（无参数）同样 CALL-TARGET ⇒ 与 `ScriptInput` 参数无关。

**⚠️ 「18 match + 尾部叠加」结论已证伪（2026-11-24 同日，第二次订正）**：继续用尾部 if/else 隔离（临时测试已还原）：

| case | 内容 | verdict |
|---|---|---|
| **`T0_tail_alone`** | **仅** `if I64.equal(failures,0) then return ok(ScriptOutput(...)) else return error(ScriptError(...)) end if`（**无任何 match**） | **`ERR:E-SH-IR-CALL-TARGET`** |
| `T1_one_match_tail` | 1 match + 尾部 if/else | STATEMENT |
| `T2_one_match_bare_ok` | 1 match + **裸** `return ok(ScriptOutput(...))` | **exit 0** |

⇒ **CALL-TARGET 门与 match 完全无关**，尾部单独即复现。而裸 `return ok(...)` 能下降（T2）⇒ **真门 = Result-variant（`ok(...)`/`error(...)`）在 `if/else` 分支内作 return 值**。`checked-mul-div` 的 `main` 末尾正是这个形状。

**本片下一步（待做，尚未完成）**：
1. 定位「`if/else` 分支内 Result-variant return」的 CALL-TARGET 发射点：guest 侧 `general_while_function_ir`（`parser.sico:17760`）的 `if` 处理器如何下降分支体的 `return`，对比裸 `return ok(...)` 走的路径（后者能过）。**杠杆提示**：W3-b 账本 `CALL-TARGET` 族有 **11 条**（最大单族），若它们共享同一形状，修这一门可能一次解阻多条（待逐条验证，不可预设）。
2. ~~ok 通配~~ **已随具名修复放行（general-while 路径）**，无需单独修。
3. ~~record 构造门 / text intrinsic 门~~ **已证伪为伪结果**，删。
4. 上述 CALL-TARGET 门过了，`checked-mul-div` 才可能整文件下降并转 `component-equal`（W3-b 2/42→3/42）。本片**未**翻任何门、**未** commit/push。

1. 定位「18 match + 尾部 return 块」叠加时的 `CALL-TARGET` 发射点（guest 侧 `gw_*` helper 或 construct lowering）。
2. ~~ok 通配~~ **已随具名修复放行（general-while 路径）**，无需单独修。
3. ~~record 构造门 / text intrinsic 门~~ **已证伪为伪结果**，删。
4. 上述 CALL-TARGET 门过了，`checked-mul-div` 才可能整文件下降并转 `component-equal`（W3-b 2/42→2/42）。本片**未**翻任何门、**未** commit/push。
5. 本机 GNU 坏（os error 1006）⇒ MSVC 交叉验证；权威以 GNU CI 为准。§9 证据为 internal-fixture 级，非出口证据。

## 9b. CALL-TARGET 门精确定位（2026-11-24，if 形状矩阵 + to_text 隔离）

**⚠️ 「Result-variant 在 `if/else` 分支内作 return」这一假设已被证伪（第三次订正）**。if 形状矩阵（真实 record 声明，临时测试已还原）：

| case | 形状 | verdict |
|---|---|---|
| `M1_then_returns_ok` | if then 分支内 `return ok(...)` + 尾裸返回 | **exit 0** |
| `M2_set_then_bare_ok` | set-only if + 尾裸 `return ok` | **exit 0** |
| `M3_else_returns_err` | else 分支内 `return error(...)` | **exit 0** |
| `M4_both_return` | 两分支都返回、无尾返回 | `ERR:E-SH-IR-RETURN-COUNT` |
| `M5_bare_ok` | 裸 `return ok(...)` | **exit 0** |
| `M6_plain_i64_return_in_if` | 普通 I64 在 if 内返回 | **exit 0** |

⇒ if 分支内的 Result 返回**都能下降**；M4 给的是 `RETURN-COUNT`（不是 CALL-TARGET）。

**`to_text` 隔离（决定性）**：

| case | 内容 | verdict |
|---|---|---|
| **`I1_totext_literal`** | `concat("failed ", sico.i64.to_text(I64.literal(7)))` 作 construct 字段（**纯字面量**） | **`CALL-TARGET`** |
| `I2_totext_local` | 同上但 `to_text(failures)` 变量 | `CALL-TARGET` |
| `I3_totext_local_direct` | `to_text(failures)` 直接作字段（不嵌套） | `CONSTRUCT-VALUE` |
| **`I6_concat_literals`** | `concat("x","y")` **无** `to_text` | **exit 0 OK** |
| `I5_plain_local_return` | `returns I64` 裸返回局部 | `EXPRESSION`（artifact：`I64` 非合法返回类型名） |

⇒ **CALL-TARGET 的真门 = construct（record 构造）字段值内的二级嵌套 intrinsic**：`sico.text.concat(..., sico.i64.to_text(<expr>))`。`I1` 用纯字面量也失败 ⇒ 与变量/局部绑定无关；`I6` 去掉 `to_text` 即过 ⇒ 钉死是**嵌套 intrinsic 作为 construct 字段实参**这一形状。

**修复靶点（下一片，尚未实施）**：`gw_record_construct_rhs_packed`（`parser.sico:7461`）——record 构造 RHS 下降，当前应只接受字面量/cell 原子实参，不接受嵌套 intrinsic 路径。需让 construct 字段实参支持嵌套 intrinsic（对齐 oracle 的嵌套求值序）。

**杠杆提示（未验证）**：`CALL-TARGET` 是 W3-b 最大单族（**11 条**）。若这些条目共享「construct 字段内嵌套 intrinsic」形状，修这一门**可能一次解阻多条**；但**不可预设**，须逐条验证。

**artifact 订正**：`returns I64` 的 EXPRESSION 是返回类型名不当（`I64` 非合法返回类型名），非产品门。

## 10. 8 条 MATCH-SHAPE 条目扫描（2026-11-24，量化修复影响面）

对 W3-b 账本中 `axis_verdict=guest-domain:invalid-input:ERR:E-SH-IR-MATCH-SHAPE` 的 **8 条** accepted 条目，逐一用 guest 编译器（含本片修复）测其 IR 下降结果（临时 `#[ignore]` 测试，已还原）：

| 条目 | 修复后 guest verdict | 变化 |
|---|---|---|
| `checked-mul-div.sico` | `ERR:E-SH-IR-CALL-TARGET` | **MATCH-SHAPE → 前进** |
| `block-solver.sico` | MATCH-SHAPE | 不变 |
| `recursion-unbounded.sico` | MATCH-SHAPE | 不变 |
| `script-http2-request.sico` | MATCH-SHAPE | 不变 |
| `script-stream-pump.sico` | MATCH-SHAPE | 不变 |
| `script-stream-read-once.sico` | MATCH-SHAPE | 不变 |
| `script-stream-use-after-close.sico` | MATCH-SHAPE | 不变 |
| `script-task-cancelled.sico` | MATCH-SHAPE | 不变 |

**诚实结论**：本片刻**只解阻了 `checked-mul-div` 一条**的 MATCH-SHAPE 门；其余 7 条是 `gw_match_open_pack`（general-while 路径）**之外**的 MATCH-SHAPE 形状，或不在 general-while 路径上，需另行定位。**没有任何条目因此转 `component-equal`**——`component-equal` 要求 guest 字节 == rust 字节 + 过 `wasmparser::Validator`，比"能下降"高得多，而 8 条的 `guest_component_bytes` 仍全为 0。

⇒ **W3-b accepted 通过数未变（仍 2/42 component-equal）**。本片的价值是**缩小 checked-mul-div 的阻塞**（MATCH-SHAPE→CALL-TARGET）并**订正 §8 的错误方向**，而非提高通过数。

**W3-b 账本全量 verdict 分布（2026-11-24 读取，`w3b-component-parity-v1.json`）**：CALL-TARGET 11 / MATCH-SHAPE 8 / CALL-TYPE 6 / CONSTRUCT-VALUE 5 / unsupported 3 / EXPRESSION 2 / **component-equal 2**（`script-echo`、`script-reject`）/ rust-refused 1（`for-loop-collections` scope 错，非 guest 缺陷）/ GWPACK-OTHER 1 / CALL-ARITY 1 / RETURN-TYPE 1 / CALL-SHAPE 1。

**下一步（按杠杆排序，2026-11-24 订正）**：① 定位「18 个 match 与尾部 return 块叠加」触发的 `CALL-TARGET`（各自单独都 exit 0）——见 §9 参数隔离表；② 其余 7 条 MATCH-SHAPE 各自形状的定位（可能是 `checked_arithmetic_match_ir` 单 match 快路径 `parser.sico:23165` 的类似硬拒，或不在 general-while 路径）；③ CALL-TARGET 族（11 条，最大单族）。~~record 构造 / text intrinsic 门~~ 已证伪为伪结果（§9），删。

## 11. 门状态

未翻任何门。门 2 仍 PARTIAL、门 3/6/7 仍 NO-GO、**M22 overall 仍 NO-GO**。W3-b accepted parity 仍 2/42（`component-equal`）。
