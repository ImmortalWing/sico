# STEP-0651 — M22 W3-b `construct_intrinsic_kind` 缺 `i64.to_text`：真因钉死 + 修复（CALL-TARGET → RETURN-COUNT）

> - created: 2026-11-24
> - updated: 2026-11-24（本轮）
> - status: **CALL-TARGET 门突破（错误推进实证）+ 417 站账本零翻转**；`checked-mul-div.sico` **整文件仍未过**（新门 `E-SH-IR-RETURN-COUNT`）；accepted parity **仍 2/42**（**未 commit/push；未翻任何门；M22 overall 仍 NO-GO**）
> - supersedes: STEP-0650 §「下一个阻塞」的修复靶点推断（靶点订正见 §2）
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.11 C W3-b
> - depends: STEP-0650（`gw_match_open_pack` ok 臂硬拒删除、MATCH-SHAPE 门突破）
> - evidence-level: internal-fixture

## 1. 目的与结论

STEP-0650 已把 `checked-mul-div.sico` 的真门推进到 `E-SH-IR-CALL-TARGET`，并把形状钉死为「record 构造字段值内的二级嵌套 intrinsic」（`sico.text.concat("failed check ", sico.i64.to_text(failures))`）。本片**钉死该门的机制、放行缺口 intrinsic，并给出最小修复**。

**本轮成果（主代理亲自诊断 + 修复 + 验证）**：
- **真因**：`construct_intrinsic_kind`（`selfhost/parser.sico:11468`）的 intrinsic 表**缺 `i64.to_text`**——只登记 `text.{encode,concat,join,length}`、`bytes.{utf8_decode,length}`、`u64.to_text`。
- **机制**：`construct_intrinsic_kind` 返回 `""` ⇒ `construct_expression_parts`（`parser.sico:11884`）的 intrinsic 分支拿不到结果、回落 `construct_user_call_parts`（`parser.sico:11825`）⇒ 对 callee `sico` 查 `function_declaration_index` 得 `== words_len`（未声明）⇒ `E-SH-IR-CALL-TARGET`（`parser.sico:11829`）。
- **修复**：`construct_intrinsic_kind` 补 `i64.to_text → "string"`（+6 行，沿用既有嵌套 `if/else` 风格）。
- **错误推进实证**：`checked-mul-div.sico` 整文件由 `ERR:E-SH-IR-CALL-TARGET` 推进到 **`ERR:E-SH-IR-RETURN-COUNT`**——嵌套 `i64.to_text` 已被接受并降级（否则仍是 CALL-TARGET）。
- **417 站账本零翻转**：census 重算 `LEDGER_WRITTEN sites=417 pending=0`；**id 集合完全一致、非行号/非 sha 字段 0 翻转、判定分布逐类相同**（95 `ir-equal+component-equal` / 297 `ir-equal+component-other:FuelExhausted` / 25 `closure-too-large`），仅 line 号整体 +6 平移（本修复新增 6 行）。

**仍未闭环**：`checked-mul-div.sico` 整文件仍拒——**新门 `E-SH-IR-RETURN-COUNT`**（§6）。accepted parity **仍 2/42**（本片未使任何 accepted 条转 `component-equal`）。

## 2. 真因与靶点订正

STEP-0650 的「修复靶点 = `gw_record_construct_rhs_packed`（`parser.sico:7461`）」推断**不成立**。实际链条是：

```
record 构造字段值 sico.text.concat("failed check ", sico.i64.to_text(failures))
  → construct_expression_kind       (parser.sico:11751)   ← 只分类，不看字段值递归
  → construct_expression_parts      (parser.sico:11884)
      → construct_intrinsic_parts   (parser.sico:11974)  ← 支持任意深度嵌套（递归调 construct_expression_parts）
          → construct_intrinsic_kind (parser.sico:11468) ← ★ 缺口在这里（叶子名单）
      → (kind == "") construct_user_call_parts (parser.sico:11825)
          → function_declaration_index(words, "sico") == words_len
          → "ERR:E-SH-IR-CALL-TARGET"   (parser.sico:11829)
```

关键观察：`construct_intrinsic_parts`（11974 起）**本身已是递归下降**——它用 `construct_expression_parts` 递归降级每个实参段（`cip_arg_pack`），并支持嵌套 intrinsic 作实参。缺口只在**叶子名单** `construct_intrinsic_kind` 少登记一个名字。

同一机制也解释了 STEP-0650 记录的 `I3_totext_local_direct`（`to_text(failures)` 直接作字段 ⇒ `CONSTRUCT-VALUE`）：`construct_expression_kind` 同样经 `construct_intrinsic_kind` 分类，`""` ⇒ 字段类型解析失败 ⇒ CONSTRUCT-VALUE。故**一个缺口、两个错误码**，本片一次修复同解两者。

## 3. 为何可以放行（oracle 侧证据，非发明新名）

`sico.i64.to_text` 是 Rust oracle 的**既有真实 intrinsic**，四处独立登记：

| 位置 | 证据 |
|---|---|
| `crates/sico-semantics/src/lib.rs:4255` | `"sico.i64.to_text" => (vec![named("I64")], named("Text"))` |
| `crates/sico-ir/src/lib.rs:1529` | `"sico.i64.to_text" => (vec![Type::I64], Type::String)` |
| `crates/sico-codegen-wasm/src/lib.rs:589` | 在 intrinsic 名表内 |
| `crates/sico-codegen-wasm/src/stdlib.rs:54/123/545` | `(vec![ValType::I64], i32s(2))` + `emit_i64_to_text` |

故 `cik_kind = "string"` 与 `sico-ir` 的 `Type::String` 返回值一致；arity 沿用 `construct_intrinsic_parts` 的默认 1（`to_text` 单参），无需改 `cip_expected`。`I64.literal` 同为真实 intrinsic（`sico-semantics:3824`、`sico-ir/lower.rs:3815`），但本片不涉及。

## 4. 改动

仅 `selfhost/parser.sico` 的 `construct_intrinsic_kind`，+6 行（`git diff --stat` = 6 insertions / 3 deletions，deletions 为 STEP-0650 已登记的 ok 臂 3 行硬拒）：

```
            else:
              if is_word(cik_family, "u64"):
                if is_word(cik_member, "to_text"):
                  set cik_kind = "string"
                end if
              else:
                if is_word(cik_family, "i64"):
                  if is_word(cik_member, "to_text"):
                    set cik_kind = "string"
                  end if
                end if
              end if
            end if
```

未新增任何 intrinsic 名、未放宽任何 fail-closed 守卫、未上调任何限额。

## 5. 验证

### 5.1 错误推进（决定性，empirical）

临时 `#[ignore]` 诊断测试（`runner/sico-runner/tests/selfhost_compiler.rs`，用完 `git checkout HEAD --` 还原）对 `tests/end-to-end/checked-mul-div.sico` 整文件跑 guest：

```
guest refused: Domain { code: "invalid-input", message: "ERR:E-SH-IR-RETURN-COUNT" }
```

修复前同一输入为 `ERR:E-SH-IR-CALL-TARGET`。**CALL-TARGET 消失本身即证明嵌套 `i64.to_text` 已被接受并降级**（否则回落分支仍会发 CALL-TARGET）。

### 5.2 417 站账本零翻转（回归安全，empirical）

改动触及共享热路径，故按纪律重算账本并与改前快照逐站对比：

| 检查 | 结果 |
|---|---|
| `census --check`（改后重算） | `LEDGER_WRITTEN sites=417 pending=0` |
| site id 集合 | **完全一致**（417 对 417） |
| 非行号、非 sha 字段翻转数 | **0** |
| 判定分布 | **逐类相同**：95 `ir-equal+component-equal` / 297 `ir-equal+component-other:FuelExhausted` / 25 `closure-too-large` |
| line 号 | 整体 **+6** 平移（本修复新增 6 行），纯机械位移 |

`git diff --check` = clean。

### 5.3 全量 `selfhost_compiler` 套件

后台运行中（`--manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler`），结果待回填本节。

## 6. 新阻塞：`E-SH-IR-RETURN-COUNT`（归因订正 + oracle IR 对拍）

`checked-mul-div.sico` 尾部：

```
  if I64.equal(failures, I64.literal(0)):
    return ok(ScriptOutput(...))
  else:
    return error(ScriptError(...))
  end if
end function
```

Rust oracle 接受该形状（既有 e2e 语料）。guest 拒 `E-SH-IR-RETURN-COUNT`。

**§6 归因订正（本片，诚实）**：初判「发射点 = `parser.sico:23277`（`scalar_ir` 扁平 `return_seen` 扫描）」**错误**——`scalar_ir` 在 `parser.sico:23219–23232` 有前置门：函数体含 `if` **或** `set` ⇒ `general_fallback_needed=1` ⇒ 整个函数委托 `general_while_function_ir` 并 `continue`。本 fixture 两者都有 ⇒ **RETURN-COUNT 不来自 `scalar_ir` 的扁平扫描**（23282/23564 不可达）。`general_while_function_ir`（`parser.sico:17766–18990`）内唯一的 RETURN-COUNT 发射点是 **`parser.sico:18783`**：整个函数体走完后，末块未以终结符结束（`gcur_term == false`）即拒。

**机制（读码定位）**：`if` 语句（`parser.sico:18073`）经 `gw_condition_packed` 记录 branch、开 `then` 区（`gcur_term=false`）；`else`（`parser.sico:18136`）开 `else` 区（`gcur_term=false`）；两区各以 `return` 置 `gcur_term=true`；最外 `end if` 走 else-region 处理（`parser.sico:18287–18340`）——**该路径只 seal、不置 `gcur_term=true`、不注册 `unreachable`**。对照 `end match` 的同类处理（`parser.sico:18350–18380`）：当 match 为函数尾且所有臂返回时，`gw_tail_close_probe` ⇒ **`set gunreach = append(gunreach, gem_join_id)` + `set gcur_term = true`**（`parser.sico:18377–18379`），终结符解析（`parser.sico:18880`）据 `gunreach` 发 `{"kind":"unreachable"}`。

**oracle IR 对拍（决定性，用临时 `sico-ir` example `dump_ir`）**——M4 形状（两臂都返回、无尾返回）：

```
entry(0): branch{condition:0, then_block:1, else_block:2}
block 1: const_i64 1; return
block 2: const_i64 2; return
block 3: [] ; terminator {"kind":"unreachable"}      ← join 块
```

对照 **M1**（单臂 if + 尾返回，guest 通过）：

```
entry(0): branch{condition:0, then_block:1, else_block:3}
block 1: const_i64 1; return
block 2: const_i64 2; return                          ← 尾返回块
block 3: [] ; terminator {"kind":"jump","data":2}     ← else 回退块 jump 到尾返回
```

⇒ **差别的本质**：M4 的 join 块（两臂都返回后不可达）应为 `unreachable` 终结符；guest 的 `end if` else-region 路径**不产生**该处理（与 `end match` 的 `gunreach`+`gcur_term=true` 成对处理不同构）。

**下一片修法（未验证，不可预设）**：在 `end if` 的 else-region 处理（`parser.sico:18287`）中，当 `gelse_term`（else 臂返回）且 then 臂也返回（`gfr_tterm` 对应项为 1）且该 if 为函数尾（无后续语句）时，镜像 `end match` 的 18378 成对处理：把 join 块 id 追加到 `gunreach` + 置 `gcur_term=true`。**必须先实测**：最小 M4 fixture（`I64.literal` 两臂，`target/tmp/m4_fixture.sico`）在 guest 下是否也 RETURN-COUNT——若最小 M4 通过，则真正的触发需 `ok(ScriptOutput(...))`/`error(ScriptError(...))` 的 record-construct 臂，修法不同。

## 7. 诚实收窄

- **本片未建立 `i64.to_text` 的独立逐字节等同 pin**。两次尝试均未取到该证据：
  1. 首个 fixture 用了未解析的 `ScriptError`/`ScriptErrorCode`，**Rust oracle 自己拒绝**（`E2031 UNRESOLVED_CALL_TARGET`）——**fixture bug，非产品缺陷**；
  2. 第二个 fixture（`returns Text` + 单参 `I64`）已写好，但因全量套件占用同一测试二进制，重链接报 `LNK1104` 无法打开 exe 而失败。
  ⇒ 当前对 `i64.to_text` 的证据等级 = **错误推进 + 账本零翻转**，不是字节等同断言。
- accepted parity **仍 2/42**：本片未使任何 accepted 条转 `component-equal`（`checked-mul-div` 整文件仍在下一门）。
- W3-b 其余 11 条 CALL-TARGET **未逐条扫描**；本片只证明 `checked-mul-div` 一条推进，**不可预设其余共享同一形状**。
- MATCH-SHAPE 余 7、CALL-TYPE 6、CONSTRUCT-VALUE 5、GWPACK-OTHER/EXPRESSION/unsupported 等**均未触碰**。
- 全量 `selfhost_compiler` 套件结果待回填；未跑出口整轮、未跑独立 CI（本机 GNU 仍坏，os error 1006 ⇒ 全程 MSVC 交叉、权威以 GNU CI 为准）。
- 未 commit/push；`tests/end-to-end/script-fs-escape.component.wasm` 为既有未跟踪产物，未触碰。

## 8. 下一轮起点

1. **优先**：回填 §5.3 套件结果；补 `i64.to_text` 独立逐字节 pin（fixture：`function convert(failures: I64) returns Text: return sico.text.concat("failed ", sico.i64.to_text(failures)) end function`）。
2. **新门**：让函数体路径识别「if/else 两分支各 `return` 且无尾返回」形状（`parser.sico:23277` 的扁平 `return_seen` 计数需层级感知，或新增专用形状处理器），对拍 oracle 验证字节等同。
3. 扫剩余 10 条 CALL-TARGET，确认是否与本片同形（`i64.to_text` 或其它未登记 intrinsic）。