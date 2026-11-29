# STEP-0669: M22 selfhost 测试债三条真失败归因（纯诊断，零代码改动）

> - status: diagnosis complete locally；**零生产代码/零测试断言改动**（处置属合同变更，留后续切片/owner 裁决）
> - date: 2026-11-29
> - evidence: `internal-fixture`（真实 runner 逐测试复跑 + 程序化字节 diff + Rust oracle CLI 复现）
> - scope: [STEP-0667 §5.1](./STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md) 登记的 15 条 WIP 新增失败中 3 条「真失败」逐条归因
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 背景

STEP-0667 §5.1 登记 `selfhost_compiler.rs` 51 条失败（36 条 HEAD 既有尺寸 pin + 15 条 WIP 新增），其中 3 条为「真失败」须单独归因而非改断言。本片对三条逐一复跑并程序化定位。

## 2. 归因一：`sico_codegen_guest_emits_map_and_list_cell_component_byte_exactly`

真实 runner 复跑抓取两侧组件字节数组，程序化 diff：

- 组件首个分歧在字节 360（嵌入 core module 尺寸前缀）：guest core module **2726 B** vs Rust **3071 B**（差 345 B，全部在 code section）；
- code section 12 个 body 的尺寸对比：`[171, 549, 457, 116, 104, 18, 240, 6, 170, **244**, 315, 112]` vs `[171, 549, 457, 116, 104, 18, 240, 6, 170, **589**, 315, 112]`——**仅 body #10 不同（+345）**，其余 11 个 body 尺寸全等；
- body #10 首指令形态：guest `1, 18, 127`（18 个 i32 local）后接直行指针推进；Rust `1, 12, 127` 后接 `block/loop` 重试循环 = **`memory.grow` 增长循环**。

**结论**：body #10 = 客内 `cabi_realloc`/arena realloc 核心 helper（[selfhost/codegen.sico:410](../../selfhost/codegen.sico) 注释明确该冻结体对应 `crates/sico-codegen-wasm::{emit_alloc, emit_realloc, emit_post_return}`）。提交 `cd5ad33` 将 Rust 内存模型改为可增长（`INITIAL_MEMORY_PAGES = 64` + [`emit_ensure_memory_end`](../../crates/sico-codegen-wasm/src/canonical.rs) 前言 + `memory.grow == -1` fail-closed），Rust realloc 变为 589 B 增长形态；guest 冻结 helper 体仍是旧固定内存形态（244 B）。**与 36 条尺寸 pin 同根因**（cd5ad33 内存模型变更），不是 WIP parser/codegen 回退。处置 = 按新 oracle 重生成 guest 冻结 realloc/alloc helper 体（合同可见变更，与尺寸 pin 刷新同批 owner 裁决）。

## 3. 归因二：`sico_codegen_guest_refuses_the_component_emission_outside_the_subset`

复跑：`checked_result_helper` fixture（echo + `function helper(value: I64) returns Result[I64, ScriptError]: return ok(value)`）guest 实测 **exit 0 发射组件**，测试期望 `Domain("unsupported codegen source shape")`。

**结论**：测试注释自证前提已过时——"the packed checked-result return is not implemented yet"（STEP-0507 口径）。[STEP-0658](./STEP-0658-m22-w3b-straight-environment-call-pack-closure.md) 已实现 `ok`/`error` 返回构造子分派，guest 的组件发射子集合法变宽，对该形状发射出过 `wasmparser` 的合法组件；而 Rust CLI 侧 `sico build --profile script-v0` 仍拒绝该源形状（`unsupported codegen source shape`）。**guest 领先于 oracle 的声明性分歧**，非回退。处置二选一（owner/合同裁决）：① 更新测试为「断言发射 + validator 接受 + 语义等价」，并把 guest-ahead 分歧登记为声明子集扩展；② 恢复 guest 与 oracle 的拒绝 parity（在 guest 侧重加子集门），保持「两侧同时拒绝未覆盖形状」的旧契约。`IDENTITY_SOURCE` 分支仍双 typed 拒绝（循环第一个断言当前通过）。

## 4. 归因三：`sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`

复跑：guest 对整份 `selfhost/parser.sico` + `--emit-ir-split` 返回 typed 拒绝 `ERR:E-SH-IR-MODULE`，不再发射模块 IR。

证据链：

- `ERR:E-SH-IR-MODULE` 唯一发射点 = [parser.sico scalar_ir 的 module 门](../../selfhost/parser.sico)（WIP 新增；`git show bf08614:selfhost/parser.sico` 无此门）；
- 门条件 `if is_word(token, "module"): if is_declaration_start(prev): return ERR`，而 `is_declaration_start` 对除 `"end"` 外的一切返回 true ⇒ **prev=""（文件首 token）必拒**；
- `lex_words` 不剥离 module 头 ⇒ 任何 `module <name>` 开头的独立脚本首 token 即 `module`、prev="" ⇒ 一律拒绝；
- Rust 侧 E8010 = **CLI 入口规则**（"the CLI entry file is the program root and does not declare a module"，[crates/sico-cli/src/modules.rs:338](../../crates/sico-cli/src/modules.rs)）：`sico check` 与 `sico build --profile script-v0` 对 CLI 入口参数中的 `module` 声明一律拒绝（math_util.sico 实测两命令同拒）；
- 测试的 `rust_ir` 期望侧走**库级 lower_core**（绕过 CLI 入口规则，接受 `module` 头）⇒ 测试是 **guest-CLI 面 vs Rust-库级面** 的错面比较，旧绿只是因为 guest 当年缺 module 门。

**结论**：guest 拒绝 `module` 头独立脚本与 Rust CLI oracle（E8010）语义一致——这正是 STEP-0663 为关闭 `modules-report/math_util.sico` 的 zero-lowered 声音洞所需的 typed 拒绝（E8010→`ERR:E-SH-IR-MODULE` 映射的实测依据）。**不是 guest 回退；是测试比较面过时**。处置二选一（owner/合同裁决）：① 测试改为 CLI 面对齐（断言 typed 拒绝，或对 header-stripped 源做两侧库级 IR 差分，保留整模块 canonical IR 能力钉）；② 重新界定该差分的官方比较面并在 RFC/ADR 登记两 surface 的关系。

## 5. 复现

```powershell
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler <test_name> -- --exact --nocapture
target/debug/sico.exe check tests/end-to-end/modules-report/math_util.sico   # E8010
```

字节 diff 中间产物：`target/tmp/step0669-map-cell.log`、`target/tmp/step0669-split.log`、`target/tmp/step0669-body10-{guest,rust}.txt`（scratch，不入库）。

## 6. 边界

- 本片**零代码/零断言/零语料改动**；51 条测试债的其余 48 条（36 pin + 12 其余 WIP 新增）未归因；
- 三条处置全部是合同可见变更（冻结 helper 重生成 / 声明子集扩展 / 比较面重定义），不得静默改断言；
- 未 commit/push 前置于本片的任何实现；未运行全 workspace；
- **未翻任何门，M22 overall 仍 NO-GO。**
