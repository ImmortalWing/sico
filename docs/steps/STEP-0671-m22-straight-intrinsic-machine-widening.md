# STEP-0671: M22 直行机器通用 intrinsic packer（sef let/return 拓宽）

> - status: implementation + local verification complete；直行机器新增 4 intrinsic × let/return 两位置共 8 臂，5 形状字节级差分通过；return 位 no-let 形状的可达性问题已定位未解决
> - date: 2026-11-29
> - evidence: `internal-fixture`（Windows x64 / MSVC / wasmparser 0.253.0 / 真实 runner + oracle 转储逐字节对照）
> - owner 裁决依据：STEP-0669/0670 的机器拓宽方向（owner「同意」）
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 目标与根因

[STEP-0670](./STEP-0670-m22-test-debt-closure-slice-1.md) 剩余 10 条失败的首位根因：**sef/scc 直行机器的 let/return 位只有 `text.concat`/`text.length`/`list.length` 三族臂**，其余 intrinsic（`text.encode`、`bytes.length`、`text.split_lines`、`text.join`）一律落入 fixed-op 兜底的 `ERR:E-SH-IR-EXPRESSION`。这是 STEP-0347 就登记的 sef/scc 族独立缺口；WIP 新增的 for-机器函数（如 `gw_for_frame(fields) = sico.text.join(fields, "\n")`）自身不可降低即源于此，进而挡住 split/arena 全 parser.sico 走查。

## 2. 实施

### 2.1 通用 packer

[selfhost/parser.sico](../../selfhost/parser.sico) 新增 `straight_intrinsic_call_packed`（镜像 `straight_text_length_packed` 的实参语法与五段 pack 布局 `total \n result \n kind \n pieces \n intrinsic`）：

- 实参语法：嵌套调用（`nested_text_call_packed`）→ parameter（按 `binding_parameter_kind` 严格种类检查）→ cell（cell 模式发 `read_local`、ssa 模式值转发）→ 字符串字面量（`is_string_token` + `scalar_const_instruction_json`）；
- 支持 1–2 实参（顶层逗号深度扫描分界；1 实参形态遇到顶层逗号即 `CALL-SHAPE`，2 实参缺逗号即 `CALL-ARGUMENT`）；
- 结果 id 按 base+advance 顺序推进（实参 piece 先于 intrinsic，与 oracle 一致：join 实例 = const_string result 1 → join result 2）；
- 每实参种类严格检查，错误类型保持 typed 拒绝（`CALL-TYPE`），不放宽。

### 2.2 接线

sef 机器的 let 分派与 return 级联各接 4 臂（encode→bytes、bytes.length→u64、split_lines→list-of-string、join→string），共 8 臂；均经 `is_intrinsic_path` 门控进入通用 packer（ssa 模式）。

### 2.3 差分验证

新测试 [`sico_compiler_lowers_straight_intrinsic_let_bindings_byte_exactly`](../../runner/sico-runner/tests/selfhost_compiler.rs)：encode-let / bytes-length-let / split-lines-let / join-let / two-statement-chain 五形状对 oracle canonical IR **逐字节全等**（rust_ir 期望 vs 真实 runner guest 输出）。

### 2.4 一处拒绝身份精确化（STEP-0529 先例）

`keeps_the_neighbouring_host_call_shapes_typed_refused` 的 `let-other-name` 形状：`let n = sico.bytes.length(data)` 现由 blen 臂降低，`return other` 随后以 `ERR:E-SH-IR-UNRESOLVED` 拒绝（原为 let 位兜底的 `EXPRESSION`）。仍是 typed 拒绝，诊断更精确；pin 已按 STEP-0529 先例更新并注释。

**勘误**：`let-two-statements` 形状（`let n = hostcall; let m = n; return m`）的 oracle **本身即降低**（rust_ir 可算期望 IR）——原 pin 的 `EXPRESSION` 是 guest 旧版 fail-closed 身份而非 oracle 语义；本片后 guest 与 oracle 在该形状上收敛（非 guest-ahead 分歧）。该形状移入降低测试作第五形状。

### 2.5 已定位未解决：no-let return 位流

return 位（无 let 函数直接 `return sico.text.join(...)`）仍拒 `EXPRESSION`：定向标记证明该形状在 sef return 级联之前就被拒（名字门控标记于 return 检查处与 dispatch sef 调用处均未触发）。根因在 scalar_ir 每函数前置检查或更早的分派分支，需下一刀定位。split/arena 全走查与 t2_g3 因此仍红。

## 3. 套件状态

**277 passed / 10 failed / 14 ignored**（基线 276/10 + 新测试通过；`let-two-statements` 从拒绝钉移入降低测试，`keeps_the_neighbouring` 净绿）。剩余 10 条：stream 构造 CONSTRUCT-VALUE ×2 + IR 差异 ×1、嵌套 intrinsic cell 实参 CALL-SHAPE ×3、MS-001 台账重冻结、split/arena/t2_g3（no-let return 位流根因）。

runner fmt/clippy 干净；`git diff --check` 通过；未改 Rust oracle、冻结语料、Runtime 限额或七门定义；**未翻任何门，M22 overall 仍 NO-GO**。

## 4. W4 快照复跑（已执行，双语料保持全绿）

本片与 [STEP-0670](./STEP-0670-m22-test-debt-closure-slice-1.md) 均改动 parser/codegen ⇒ STEP-0667 固定快照失效。本片收口时以当前源码重建快照（compiler Component `f4bd87b0…`、parser `8e36275e…`）复跑 W4 双语料，**结果与 STEP-0667 收口口径完全一致**：

- check：**162 = 162 exact / 0 structural / 0 zero**（[w4-check-refusal-reconcile-step0671-final.json](../../docs/evidence/m22/w4-check-refusal-reconcile-step0671-final.json)，SHA `36c4dd67…`；csv `aca258cc…` 与 0667 的 csv 逐位相同）；
- build：**193 = 162 exact / 31 not-guest-reachable / 0 structural / 0 zero** 且 `composition_matches_frozen=True`（[w4-build-refusal-reconcile-step0671-final.json](../../docs/evidence/m22/w4-build-refusal-reconcile-step0671-final.json)，SHA `0729bceb…`；csv `9e47bda4…` 与 0667 的 csv 逐位相同）；
- 双报告独立校验均 exit 0：

```text
W4_RECONCILE_VALID corpus=check checked=162 exact=162 structural=0 zero=0 not-guest-reachable=0
W4_RECONCILE_VALID corpus=build checked=193 exact=162 structural=0 zero=0 not-guest-reachable=31
```

两个 csv 与 STEP-0667 的对应 csv **逐位相同**（refused 语料的 guest 前端结果在本片改动下零漂移——本片的 packer/臂只新增降低能力，未触及任何 refused 语料条目的结果；json 的差异仅来自快照 SHA 与 execution identity）。W4 对账轴在当前源快照下保持收口。

## 5. 复现

```powershell
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- sico_compiler_lowers_straight_intrinsic_let_bindings_byte_exactly sico_compiler_keeps_the_neighbouring_host_call_shapes_typed_refused --exact
cargo fmt --all -- --check  # runner workspace
git diff --check
```
