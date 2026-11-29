# STEP-0670: M22 测试债收口第一刀（51 → 10）+ 三项 owner 裁决落地

> - status: implementation + local verification complete；测试债 51 → 10，剩余为机器拓宽战役（已逐根定位）
> - date: 2026-11-29
> - evidence: `internal-fixture`（Windows x64 / MSVC / wasmparser 0.253.0 / 真实 runner）
> - owner 裁决（2026-11-29「同意」）：① 冻结 helper 按新 oracle 重生成 + 尺寸 pin 同批刷新；② guest-ahead 声明子集扩展（断言发射 + validator）；③ split/arena 差分改 header-stripped 库级面 + CLI 面 typed 拒绝钉
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 范围

按 [STEP-0669](./STEP-0669-m22-test-debt-tri-failure-attribution.md) 的归因与 owner 裁决，收口 [STEP-0667 §5.1](./STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md) 登记的 51 条 `selfhost_compiler.rs` 失败中可裁决的部分。基线 235/51/14 → **276/10/14**。

## 2. 实施

### 2.1 尺寸 pin 批量刷新（owner 裁决 ①，约 35 处常量）

cd5ad33 将 Rust 内存模型改为可增长后，oracle 组件尺寸整体漂移（单用户函数 +62、多函数 +287、formatter +632 等均匀档位；W3-b 17 条组件全等已证 guest 侧镜像同步）。全部 pin 常量按实测 oracle 尺寸刷新（含表元组 `("label", src, size)` 与 `expected.len(), N` 两种形态），其中 `oracle_host_call` 的空消息 pin `1025 → 1087`、match 组件表 5 个变体、`nested-match 1389 → 1451` 等逐一定位刷新。刷新后这些测试的字节等值断言全部通过，证实漂移确为双侧镜像、仅常量过期。

### 2.2 `cg_map_put_text_u64_helper_body_hex` 重生成（owner 裁决 ①）

oracle `emit_map_put`（cd5ad33 后）含 in-place 快路 + 几何增长慢路，body 244 B → 589 B。从 oracle 固定快照实测字节（两 fixture 逐位一致）转 hex，仅有的两处 `call alloc`（`10 03`）按既有惯例参数化为 `"10" + cg_leb_hex(alloc_index)`，替换冻结体；`map_and_list_cell` 与六集合两测试字节等值通过。

### 2.3 continue/for-frame 守卫修复（真实前端回归）

STEP-0666 的 break/continue for-frame 守卫写成 `length(gwf) < 9 → STATEMENT`，而 **while 帧恰为 8 字段** ⇒ 所有普通 while 的 break/continue 一律被拒（最小探针：单层/嵌套 if 内 continue 三形状全拒）。修复为「仅当帧 ≥9 字段且字段 8 == "for" 时拒绝」；`end for` 闭路处理（要求 for 帧）保持不变。修复后 while 内 continue 三形状全过、for 内 continue 保持 typed 拒绝（STEP-0666 契约不变），`json_string_token` 闭包与 12 条下游测试转绿。

### 2.4 census15 fixture 被调链补齐

WIP 的 `declared_return_kind` 新增 `result_type_json → record_type_json → record_named_type` 路由，census15 fixture 缺该链 ⇒ oracle E2031。按 `closure(declared_return_kind) − census14` 计算补入三成员（file order）。

### 2.5 测试面更新（owner 裁决 ②③）

- ②：`sico_codegen_guest_refuses_the_component_emission_outside_the_subset` 改名/改判——`IDENTITY_SOURCE`（Script profile 外）保持 typed 拒绝；checked-result helper 断言**发射 + exit 0 + 真 `wasmparser::Validator` 接受**（guest-ahead 声明性分歧，oracle 仍拒该形状）。
- ③：split/arena 两个全 parser.sico 差分改 **header-stripped 双侧库级 IR 差分**，并各加一条 CLI 面 typed 拒绝钉（header'd 独立源 = `ERR:E-SH-IR-MODULE`，对应 oracle E8010 语义）。

## 3. 剩余 10 条（下一刀，根因已定位）

| 族 | 测试 | 根因 |
|---|---|---|
| CALL-SHAPE ×3 | nested_intrinsic_cell_arguments、user_call_inside_intrinsic_cell_argument、user_call_inside_later_intrinsic_argument | 嵌套 intrinsic/call 的 cell 实参形状机器缺口 |
| CONSTRUCT-VALUE ×2 + IR 差异 ×1 | nested_stream_calls_component、nested_stream_pump_and_close_calls、stream_close_boolean_matches | stream 构造形状机器缺口 |
| return 位 join 字面量 | t2_g3、split、arena（全 parser.sico 走查被 `gw_for_frame(fields)=text.join(fields,"\n")` 挡住） | **return 位 `sico.text.join(fields, <literal>)` 机器缺口**（最小探针钉死：转义字符无关、cell 实参过、字面量实参拒） |
| 台账 | reproduces_the_frozen_match_site_ledger | MS-001 行号 641 → 957：parser.sico 行漂移，须 census `--update` 重冻结流程 |

另：`gw_for_frame`/`gw_equality_operand_shape` 等 WIP 新增 for-机器函数自身不可降低（机器自宿主层前沿，STEP-0349 已登记该层）。全函数逐成员探针：199 个函数闭包中 18 个根函数不可降低（EXPRESSION 2 / FUNCTION-END 12（由前两者经闭包传染）/ STATEMENT 2 / 其余 2）。

## 4. W4 快照注记

本片改动 `selfhost/parser.sico`（continue 守卫）与 `selfhost/codegen.sico`（map.put 冻结体）⇒ STEP-0667 的固定快照（parser `05b5ff54…` / Component `fb8c5537…`）不再是当前源快照。已登记的历史证据不变；**下一刀须以当前源重建快照并复跑双语料对账**（check + build），确认 `structural = 0` / `zero = 0` 在新快照下保持。

## 5. 边界

- 剩余 10 条未静默刷新任何断言；机器拓宽属实现战役，另立 STEP；
- 未改 Rust oracle、冻结语料、Runtime 限额或七门定义；
- runner fmt/clippy 干净；`git diff --check` 通过；
- **未翻任何门，M22 overall 仍 NO-GO。**

## 6. 复现

```powershell
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler
cargo fmt --all -- --check  # runner workspace
cargo clippy --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- -D warnings
git diff --check
```
