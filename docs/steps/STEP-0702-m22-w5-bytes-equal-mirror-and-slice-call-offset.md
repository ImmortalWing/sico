# STEP-0702 — `bytes.equal` 的镜像操作数顺序 + `slice` 主体的用户调用偏移

> status: implementation + 2 oracle byte-exact fixtures（2026-12-03；不翻门；未 commit/push）
> milestone: M22 W5-9（`codegen.sico` 整文件前沿）
> 关联: [STEP-0701](./STEP-0701-m22-w5-operand-shape-chain.md)、账本 `selfhost/match-component-coverage-v1.json`

## 1. STEP-0701 §4 的靶点是两个形状，不是一个

STEP-0701 把下一刀写成一句话：`codegen.sico:1183` 的 `match sico.bytes.slice(bytes, cg_next(off), cgjit_content_len)` 属于「match 主体的 intrinsic 形状」。实测把这条线拆开，`cgj_ident_text` 里其实叠着**两个**互不相干的缺口：

| 缺口 | 位置 | 形状 | 出口 |
|---|---|---|---|
| A | `codegen.sico:1190` | `sico.bytes.equal(sico.text.encode(cgjit_text), cgjit_content)` —— 编码调用在**左**，且两个操作数都是局部变量 | `CALL-SHAPE`（`gw_bytes_equal_condition_packed`） |
| B | `codegen.sico:1183` | `sico.bytes.slice(bytes, cg_next(off), len)` —— 偏移位是**用户调用** | `CALL-SHAPE`（`gw_slice_subject_packed`） |

两者都只影响「守卫链/匹配主体」这一层，不属于操作数族——即 STEP-0701 的结论「前沿是链」在**同一函数内**依然成立，只是链节的种类更多。

### 1.1 缺口 A：既有打包器只认识一种操作数顺序

`gw_bytes_equal_condition_packed` 从 W5 早期就存在，形状写死为：

```
sico.bytes.equal( <Bytes 参数> , sico.text.encode( <Text 参数/单元/用户调用> ) )
```

它在 `is_word(word_at(words, next_index(gbe_left, n)), ",")` 处直接要求「第一个实参只有一个 token、紧跟逗号」，因此 `sico.bytes.equal(sico.text.encode(...), …)` 连左括号都对不上，落 `CALL-SHAPE`。

而 `selfhost/` 里这个镜像顺序有 8 处：

| 形态 | 出现 | 说明 |
|---|---|---|
| `equal(encode(a), encode(b))` | 6 处（`compiler.sico:116`、`compiler_lexer.sico:22`、`compiler_parser.sico:28`、`compiler_semantics.sico:27`、`formatter.sico:43`、`parser.sico:39`） | `text_equal` 辅助函数 |
| `equal(encode(x), <Bytes 值>)` | 2 处（`codegen.sico:940`、`codegen.sico:1190`） | 前者两边都是 encode，后者右边是局部 cell |

### 1.2 缺口 B：`slice` 主体的偏移位只认单 token

`gw_slice_subject_packed` 先把实参按下标切成 `a0` / `a1` / `a2`，然后有一个门：

```sico
if U64.equal(next_index(gss_a1, gss_len), gss_c2):
  ...
else:
  return "ERR:E-SH-IR-CALL-SHAPE"
end if
```

即偏移位必须是**单个 token**。它下游其实支持第三位是用户调用（`gss_arg3_call` / `gss_fn_idx` / `declared_return_kind` 一套），只是没给第二位同样的待遇。

## 2. 修法（`selfhost/parser.sico`）

| 改动 | 说明 |
|---|---|
| 新增 `gw_encode_operand_packed` | 把一个 `sico.text.encode(<atom>)` 操作数打包成 `count \n value \n pieces`；`value` 是**实参** id，编码调用本身由调用方放在 `id_base + count`，这样两个操作数可以背靠背排布。实参只接受 `Text` 参数或 `Text` cell，其余保持 `CALL-ARGUMENT` / `CALL-TYPE` |
| 新增 `gw_bytes_equal_encode_first_packed` | 左操作数是 `sico.text.encode` 时的守卫条件打包。左右都走 `gw_encode_operand_packed` 或单据取值（`Bytes` 参数 / `Bytes` cell 各一次 `read_local`），发射顺序对齐 oracle：左实参 read → 左 encode → 右实参 read → 右 encode → equal |
| 新增 `gw_bytes_equal_starts_with_encode` | 判据函数：`sico.bytes.equal(` 之后紧跟 `sico.text.encode` |
| `gw_condition_early_arm_packed` 分派 | `bytes.equal` 分支先问上面那个判据，命中走新函数，否则落回原函数——**旧形状一行未动** |
| `gw_slice_subject_packed` | 把「第二位必须单 token」的门换成 `gss_a1_is_call` 标志；为真时走新分支：`U64` 返回值的用户函数 + 恰好一个原子实参 → 先发射实参的 `read_local`（若是 cell），再发射 `call` 指令占据 `gss_v1` 的位置 |

两个新函数的区间口径与既有代码一致：`read_local` 的 range 覆盖**整个原子词**（`start .. start+len`），encode/equal 的 range 覆盖整个调用括号（`start .. close+1`）。

## 3. 证据（oracle 逐字节）

| 夹具 | 覆盖 |
|---|---|
| `sico_compiler_lowers_bytes_equal_with_the_encode_first_byte_exactly` | 缺口 A：`encode(cell)` vs `Bytes` 参数；同一夹具内再测 `encode(param)` vs `encode(param)`（`text_equal` 形态） |
| `sico_compiler_lowers_a_slice_subject_with_a_user_call_offset_byte_exactly` | 缺口 B：`slice(bytes, cg_next(off), len)`，以及「偏移调用返回类型不对 → `TYPE-MISMATCH`」的反向断言 |

`cgj_ident_text` 整函数（带桩被调）从 `CALL-SHAPE` 变为**逐字节相等**——这是本轮最直接的收益：之前 STEP-0701 已经让它能过前 14 条语句，缺口 A/B 补齐后整函数通过。

## 4. 整文件前沿

| 时刻 | 首个拒绝函数 | 出口 |
|---|---|---|
| 修前（STEP-0701） | `cgj_ident_text`（第 79 个函数） | `CALL-SHAPE` |
| 修后 | `cgj_member`（第 80 个函数） | `CALL-TARGET` |

新卡点 `codegen.sico:1223`：

```sico
match sico.bytes.slice(bytes, cg_next(cgjm_i), cgjm_key_len):
  case ok(cgjm_slice):
    if sico.bytes.equal(cgjm_slice, cgjm_key_bytes):
      set cgjm_same = true
    end if
  case error(_):
    return U64.literal(0)
end match
```

即 **match arm 的主体是守卫而不是普通语句**。最小复现（22 行，已确认 `CALL-TARGET`）：

```sico
function arm_if(bytes: Bytes, key: Bytes) returns Bool:
  let same = false
  match sico.bytes.slice(bytes, U64.literal(0), U64.literal(1)):
    case ok(s):
      if sico.bytes.equal(s, key):
        set same = true
      end if
    case error(_):
      return false
  end match
  return same
end function
```

对照实验排除了几个候选解释：`while` 体内「match 之后接 `let`」能过；守卫块内「match 之后接 `let`」能过；只有 **arm 体内嵌守卫** 不行。所以下一片（W5-10）的靶点是 match arm 的块内控制流，不是操作数族、也不是 slice 主体。

## 5. 回归与账本

- 全量 `selfhost_compiler`（跳过三个重型测试：账本全量测量、组件轴全量、arena）：**305 passed / 0 failed / 17 ignored（113.65 s）**。
- 账本站点 **516 → 524**（`gw_encode_operand_packed` / `gw_bytes_equal_encode_first_packed` / `gw_slice_subject_packed` 新增的 `match U64.checked_add` 区间回绕），组 **130 → 132**；`tools/census-m22-match-sites.py` 的 `EXPECTED_SITES` 与固件四处断言同步。
- 脏组只有 **7 / 132**（本轮 `parser.sico` 的改动落在闭包摘要的影响面之外的比例比上一轮小得多），`SICO_M22_MATCH_PARALLEL=4` 增量重测 **244.03 s**，`census --update` = `measured=7 pending=0`，`--check` = **`LEDGER_CURRENT sites=524 groups=132 epoch=sico-m22-match-harness-v1`**。
- 未改冻结语料、未翻门（M22 overall 仍 NO-GO，整文件 byte-exact 仍 2/8）。

### 5.1 一个被推动的旧 pin

`sico_compiler_lowers_nested_slice_match_subject_byte_exactly` 里第四条畸形样本是「给 `sico.bytes.slice` 多塞一个实参」。位移门放开后，它不再在「第二位必须单 token」处被挡，而是在「`U64` 不是用户函数」处被挡——出口从 `CALL-SHAPE` 变成 `CALL-TARGET`，**仍是类型化拒绝、不降级**。该断言已从循环里拆出并写明原因，仍钉 `CALL-TARGET`；其余两条畸形样本仍在循环里钉 `CALL-SHAPE`。

## 6. 遗留与下一片

- **账本固件的非增量全量验证**（132 组，约 90–120 s/组，本轮实测 900 s 超时未跑完）按 STEP-0643/0646/0649 先例显式推迟：本轮只跑了增量测量，其自身断言（`SICO_M22_MATCH_DIRTY_ONLY` + 断点续测）通过。
- W5-10 靶点：match arm 体为守卫（`cgj_member`，`codegen.sico:1223`）。它要求「arm 目标块里再开一个条件块、join 落回 match 的 join」，是块分配问题，不是操作数族问题。
