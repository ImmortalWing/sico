# STEP-0696 — M22 W5-2f：无绑定守卫链（early-return guard）降级

> status: implementation + oracle byte-exact + incremental ledger re-freeze（不翻门；M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-03 · evidence: `internal-fixture`

## 1. Objective

让「一串守卫子句 + 单个最终 return」这种函数体形状不再被 `ERR:E-SH-IR-EXPRESSION` 拒绝：

```text
function f(value: U64) returns Text:
  if <cond>:  return <expr>   end if      // 0..n 次
  ...
  return <expr>
end function
```

即 `codegen.sico:cg_hex_digit`（codegen.sico:16-42，六个守卫）及其同族写法。这是 STEP-0695 结束时登记的真实前沿：`control_if_function_ir` 只支持「两支都 return」的形式，遇到无 `else` 的守卫早退就直接返回普通 `EXPRESSION`。

## 2. Oracle 形状（先测后写）

用 `rust_ir` 直接取 oracle 对三种形状的输出，得到必须逐字节复刻的编号规则（n = 守卫数）：

| 块 | id | terminator | range |
|---|---|---|---|
| 入口 | 0 | `branch{then:1, else:2n+1}` | 整个函数 |
| 第 i 个守卫的 then | 2i+1 | `return <值>` | 该守卫的 `if` 范围 |
| 第 i 个守卫的 join | 2i+2 | 继续下一个守卫 / 最后一个 join 承载最终 return | 第 i-1 个守卫的 `if` 范围（i=0 时同入口） |
| 第 i 个守卫的 else | 2n+1+i | `jump 2i+2` | 该守卫的 `if` 范围 |

关键细节（实测得出，不是推断）：

- **join 块的 range 属于「上一个」守卫**，不是自己那个：3 守卫样本里 `b2`（第二个守卫的条件块）range = 第一个 `if` 的范围 `39..80`。
- `if` 范围 = `find_keyword_skip_end(src,"if",cursor)` 到 `return_expression_end(...)`，与 `control_if_function_ir` 现有算法一致。
- 指令 id 按块数组顺序（0,1,2,…）连续分配；else 块不含指令。
- else 块虽然 id 排在最后（`2n+1..3n`），但数组里也排在最后。

## 3. Scope

只改 `selfhost/parser.sico`（新增 3 个函数 + 1 处分派复用）与 `runner/sico-runner/tests/selfhost_compiler.rs`（1 条永久测试 + codegen pin 注释）。不改 Rust oracle、语言规范、冻结语料、fuel/内存限额、七门或 ADR-0015。

## 4. Options and decision

- 选项 A：改写 `control_if_function_ir` 让它支持 N 个守卫。**不采用**：该函数是 900 行手写扫描器，状态机只建模「一个 if + 可选 else」，改成链式要重写整段，风险高且会动到已 byte-exact 的分支。
- 选项 B（采用）：新增 `guard_chain_function_ir`，在既有 `fixed_guard_chain_ir` 返回 `SKIP` 之后尝试；命中则整函数接管，不命中返回 `""` 让原路径继续。
- 分派处**复用已有 local**（`guard_chain_json`）而不是新声明一个：`scalar_ir` 已接近 `MAX_LOCALS_PER_FUNCTION`（256），多 4 个 local 会直接被 IR verifier 判 `Limit`（实测 `function[643]: Limit`）。

## 5. Changes

- 新增 `guard_chain_function_ir(...)`：
  - 先修正 `body_from`（分派传进来的是函数名后的 `(`，需要跳到签名行之后）；
  - 扫描整段 body，出现 `let`/`set`/`while`/`match`/`else` 立即返回 `""`（有绑定的守卫链属于 `fixed_guard_chain_ir` 的辖区）；
  - 逐个解析守卫：条件经 `gw_condition_packed`，then 体必须是单条 `return <expr>`，随后必须是 `end if`；
  - 结尾必须恰好剩一条 `return <expr>`，再后是 `end function`；
  - 按 §2 的编号/范围规则发射块，参数表复用 `parameters_ir`。
- 新增 `gcf_atom_packed(...)`：单 token 值（参数 / `true`/`false` / 字符串字面量）→ `count\nvalue\nkind\njson`。`fixed_literal_const_instruction` 只认 `U64.literal(..)` 一类常量，所以 `return "a"` 原本会退化成 `EXPRESSION`。
- 新增 `gcf_value_packed(...)`：先 `gcf_atom_packed`，再对 `sico.u64.to_text(<单参数>)` / `sico.i64.to_text(<单参数>)` 走 `gw_intrinsic_call_packed`（守卫体内没有 cell，`ssa` 模式读参数），其余交给 `fixed_literal_or_delegated_packed`。
- 三处打包（条件 / 分支值 / 最终值）遇到 `ERR:` 一律**降级为 `""`**，不向外传播：本步是拓宽，接管失败必须让原路径保持原来的错误身份。

## 6. Validation

- 新测试 `guard_clause_chains_without_bindings_lower_byte_exactly`：三种形状（单守卫 U64、单守卫字符串、三守卫含 `sico.u64.to_text`）与 Rust oracle **逐字节相等**，1 passed。
- 整文件 pin：**8/8**（`formatter` 仍 byte-exact，`compiler_semantics` 仍是 `CALL-TARGET`，`codegen` 仍是 `EXPRESSION`——见 §8 的新前沿）。
- 除账本用例外全套 `selfhost_compiler`：**298 passed / 0 failed / 15 ignored（371.52 s，1 filtered = 账本用例）**。
- 探针全部移除；`parser.sico` 无 `GCFD`/`GCF-*`/`-U###`/`CI:`/`CND:` 残留。

## 7. Ledger and guards

- 站点 **507 → 511**：按函数聚合确认只有 `guard_chain_function_ir` 0→3（三处 `match U64.checked_add`）与 `gcf_atom_packed` 0→1，全部来自本步新代码。`EXPECTED_SITES` 与固件两处断言同步到 511。
- 首次 `--update` 写入 511 站、4 组 pending；干跑 **2 of 129 groups dirty**，并行测量 **107.56 s**；再 `--update` = `measured=2 pending=0`。
- `census --check` = **`LEDGER_CURRENT sites=511 groups=129 epoch=sico-m22-match-harness-v1`**；重复干跑 **0 of 129 dirty**。
- `verify.ps1 -Scope match` = `VERIFY_OK`（`LEDGER_CURRENT sites=511 groups=129`）。

## 8. Honest boundary

- 本步只覆盖**没有局部绑定**的守卫链。`codegen.sico` 里大量函数是「守卫 + `let` + 最终 return」，`guard_chain_function_ir` 会主动 LetGo 给 `fixed_guard_chain_ir`；后者只接受**单参数**（`SKIP:ARITY`），所以仍拒。
- 实测新前沿是 `cg_stream_alias_entry_hex`（codegen.sico:259-271）：三个 `if cg_is_word(name, "...")` **用户调用条件**守卫 + 一条 `let csaeh_out` + 最终 return。三种原因叠加：`control_if_function_ir` 要求 `I64`/`U64` 条件；`guard_chain_function_ir` 见 `let` 即退；`fixed_guard_chain_ir` 因 arity=2 返回 `SKIP:ARITY`。
- 曾尝试直接把 `fixed_guard_chain_ir` 的 arity 闸门去掉，`codegen.sico` 前沿没有前移（仍 `EXPRESSION`），说明真阻塞不只是 arity，该实验已回退，未留在代码里。
- 未翻门、未改冻结语料、未 commit/push。M22 overall 仍 NO-GO。
