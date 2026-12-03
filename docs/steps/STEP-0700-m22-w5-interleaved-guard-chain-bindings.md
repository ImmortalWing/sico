# STEP-0700 — 守卫链的中间绑定与本地返回（`codegen` 前沿前移 30 个出口）

> status: implementation + oracle byte-exact fixture + ledger re-freeze complete（2026-12-03；不翻门；未 commit/push）
> milestone: M22 W5-7（`codegen.sico` 前沿）
> 关联: [STEP-0699](./STEP-0699-m22-w5-guard-chain-bindings-and-entry-prefix.md)（订正其 §5 的「模块规模」结论）、[STEP-0696](./STEP-0696-m22-w5-guard-clause-chains.md)、账本 `selfhost/match-component-coverage-v1.json`

## 1. 前沿（先订正上一片）

STEP-0699 §5 判「剩余阻塞是上下文/模块规模问题」，依据是：`cg_run_body_hex_from_ir` 的文本单独 lower 与「前置一个无关函数」都 exit 0，只有整文件拒绝。

**这个判读是错的。** 本片的编号实证把它推翻：

1. 整文件 pin 加编号出口，命中 `P044` 是在 `control_if_function_ir` 的兜底门，**不是**前沿本身；
2. 在守卫链的 18 个合法放弃点加函数名闸门后，整文件命中 `ERR:GCF-P06`（「尾语句已出现，又遇到 `if`」）——即守卫链**主动放弃**了 `cg_run_body_hex_from_ir`；
3. 真实原因是两条 STEP-0699 没建模的形状，同时出现在这个函数里：

```sico
function cg_run_body_hex_from_ir(ir: Bytes) returns Text:
  let cgrbhi_body = cgs_run_body_hex(ir)              -- 守卫前
  if sico.text.starts_with(cgrbhi_body, "ERR:"):      -- 守卫 1
    return cgrbhi_body                                -- 返回**局部变量**
  end if
  let cgrbhi_locals = cgs_local_hex(ir)               -- 夹在两条守卫之间
  if sico.text.starts_with(cgrbhi_locals, "ERR:"):    -- 守卫 2
    return cgrbhi_locals
  end if
  ... 四条 let + 一条 set + 最终 return
end function
```

STEP-0699 的模型只有「守卫之前」与「守卫之后」两段，中间夹语句会被当成尾语句，于是下一个 `if` 一出现就放弃。

## 2. 修法（`selfhost/parser.sico`）

| 缺口 | 修法 |
|---|---|
| 守卫的 then 分支 `return <局部变量>` | `gcf_value_packed` 新增「单标识符 → `read_local`」降级：`read_local_instruction_json(base, kind, u64_list_at(cell_locals, cell, 0), anchor_offset, return_expression_end(src, anchor_offset))`，按既有 `1\n<id>\n<kind>\n<instr>` 打包 |
| 夹在两条守卫之间的语句 | 守卫出现时把「待定语句」flush 进新表 `gcf_mid_json`（`mid[i]` = 第 i-1 与第 i 条守卫之间的语句），并把 `gcf_pre_instr` 清空；发射 cond 块 `2i`（i>0）时把 `mid[i]` 放在条件指令**之前**。尾部语句仍在 `gcf_pre_instr`，进最终块 `2n` |
| `locals` 的类型 | `"ty"` 改走 `type_json(kind)`（原来硬编码 `{"kind":"<kind>"}`，列表类型会被二次包裹成 `{"kind":"{"kind":"list",...}"}`） |
| 函数头 `return_type` | 同上，改走 `type_json(return_kind)` |
| 语句关键字偏移 | 守卫链改用**带空格的针**（`find_keyword_skip_end(src, "let ", ...)` / `"set "`）：函数签名里的 `let_count` / `set_count` 会被裸针匹配到，导致 `write_local` 的 `range.start` 指到签名里 |

纯形状（守卫前无语句、守卫后全是尾语句）下 `mid[i]` 恒为空串，发射结果不变——三条 STEP-0696/0699 夹具逐字节照旧。

## 3. 证据（oracle 逐字节）

| 夹具 | 结果 |
|---|---|
| 新增 `sico_compiler_lowers_a_guard_chain_with_interleaved_bindings_byte_exactly`（真实 `cg_run_body_hex_from_ir` 文本） | **byte-exact** |
| STEP-0699 的两条绑定夹具 + STEP-0696 的三条无绑定夹具 | 仍 **5/5 byte-exact** |
| `selfhost_compiler` 全套（除账本） | **301 passed / 0 failed / 15 ignored（174.30 s）** |
| 整文件 pin 族 | 16/16 通过（`formatter`/`compiler_lexer` 仍 byte-exact；`compiler`/`compiler_semantics`/`checker` 仍 `CALL-TARGET`；`codegen` 仍 `EXPRESSION`） |

全量一度出现 8 个红（`..._closure_byte_exactly`、`step0518`、`step0532`、`module_ir_split`、arena 等），根因是本片放宽后**更多函数被守卫链接管**，暴露了 `locals`/`return_type` 的二次包裹与关键字偏移三个既有缺陷；逐个修完回到 0 红。

## 4. 整文件前沿：`EXPRESSION` 出口 P044 → P014

| 时刻 | 命中 | 所在 |
|---|---|---|
| 修前 | `EXPRESSION-P044` | `control_if_function_ir` 的「条件必须 `I64`/`U64`」兜底门（函数名 `cg_run_body_hex_from_ir`） |
| 修后 | `EXPRESSION-P014` | `gwf_l_operand`：`operand_nonparam_kind` 返回空 |

带函数名/操作数探针读到的拒绝点：**`cg_core_module_hex`**，`atom=sico`、`receiver=U64`，即

```sico
let cgmh_data_len = U64.shr(sico.text.length(cgmh_data), U64.literal(1))
```

**宿主调用作为固定运算的左操作数**——`gwf_l_operand` 只认参数、cell 与字面量。这是下一片（W5-8）的缺口，与本片的守卫链无关。

## 5. 账本

- 站点数不变 **514**（本片未新增 `match`），组数 **129**。
- 脏组 **1 / 129**（`guard_chain_function_ir`），`SICO_M22_MATCH_PARALLEL=4` 重测 **106.36 s**。
- `--update` → `LEDGER_WRITTEN sites=514 pending=0 measured=1`；`--check` = **`LEDGER_CURRENT sites=514 groups=129 epoch=sico-m22-match-harness-v1`**。
- `-Scope match`、`-Scope docs` 均 `VERIFY_OK`。

## 6. 方法记录

1. **不要把兜底门当前沿**：`control_if_function_ir` / `general_while_function_ir` 的 `ERR:` 出口在分派链末端，命中的函数名只说明"前面所有策略都放弃了"，不说明缺哪个形状。先给**放弃点**加闸门读到 `GCF-Pnn`，再谈修法。
2. **探针要筛掉良性放弃**：`guard_chain_function_ir` 对「无守卫函数」也会先处理 `let` 再在末尾退（`gcf_n == 0`），此时 `gw_rhs_packed` 的失败是良性的（`cg_section_hex` 就是）。探针必须加 `gcf_n > 0` 或函数名闸门，否则会读到假前沿。
3. **放宽接管范围 = 放大既有缺陷**：`mid` 语句放开后，8 个原本走别的路径的函数改由守卫链降级，把 `locals`/`return_type` 的类型包裹和关键字偏移三个旧 bug 一次性暴露。改「谁能接管」时必须同时跑全套，而不是只跑新夹具。
4. **裸关键字针不可靠**：`find_keyword_skip_end(src, "let", ...)` 只排除了 `end ` 前缀，签名里的 `let_count` 会被命中；守卫链的第一条语句 `cursor` 就落在函数头，必然踩到。

## 7. 未做

- 未闭合 `cg_core_module_hex` 的「宿主调用作固定运算操作数」（§4）。
- 未跑 `-Scope core`、未重跑 runner 全量 targets。
- 未改冻结语料、未翻门（M22 overall 仍 NO-GO，2/8 整文件 byte-exact）。
- 证据等级 `internal-fixture`。
