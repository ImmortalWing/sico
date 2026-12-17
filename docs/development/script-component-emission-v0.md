# Script Component 发射 v0（guest 镜像规范）

> - status: 冻结参考，用于 STEP-0486 S5 组件代码生成波次（门 3）
> - date: 2026-10-20
> - 唯一权威来源：[`crates/sico-codegen-wasm/src/lib.rs`](../../crates/sico-codegen-wasm/src/lib.rs)（`compile_script_program` → `build_script_core` → `compile_function` → `emit_script_return`）和 [`canonical.rs`](../../crates/sico-codegen-wasm/src/canonical.rs)；布局表见 [`script-canonical-abi-layout-v0.md`](./script-canonical-abi-layout-v0.md)
> - 实现：本文档是 guest 侧发射器（`selfhost/codegen.sico`）必须逐字节复现的发射算法的*可读冻结*。Rust 后端仍是唯一字节 oracle（RFC-0011）；本文档与 Rust 输出之间的任何不一致均为本文档的缺陷。

## 1. 范围

本规范涵盖 `sico:script/program@0.1.0` Component 面向 Script profile 入口 `run: func(input: script-input) -> result<script-output, script-error>` 的**确定性发射**：

- 函数的局部槽位（local-slot）方案，
- 每个 IR 操作的指令序列，
- Script 结果向 Canonical ABI 返回区的降级（lowering），
- 固定的组件/核心模块脚手架（scaffolding）。

它不涵盖内建辅助表（intrinsic helper table）、传输（fs/streams/http）模块或用户导入；这些属于独立的波次切片。凡超出所述子集的 shape，guest 必须**类型化拒绝**，绝不静默近似。

> **Guest 侧注意（STEP-0491，2026-10-21）**：本文档冻结的是 **Rust 侧**发射算法。guest 侧另有一个 Rust 侧没有的独立约束：guest 自己的前端必须能够**降级（lower）** guest 自身关于该发射器的源码。2026-10-21 实测表明，该降级存在一个*shape 边界*——循环体内深嵌套的 `match`、右端在该深度为嵌套内建调用的 `set`，以及主体操作数仅在循环体内被赋值的尾部 `match`，都会使 guest 以 `ERR:E-SH-IR-CALL-SHAPE` 拒绝自身源码。编写 guest 发射器前，请选择 guest 已能降级的 shape（见 [`../handoff-m22.md` §4](../handoff-m22.md) 中的边界表）；下文 Rust 算法对*发射什么*保持权威，但对 *Sico 源码可如何书写*并非权威。

> **IR 输入状态（STEP-0496，2026-10-21）**：guest 现在在进程内**摄取（ingest）** IR。STEP-0496 为 `selfhost/codegen.sico` 添加了面向字节的 canonical-IR 扫描器和一个 `run` 发射计划提取器（driver 模式 `--emit-ir-plan`）：guest 从扫描到的 IR 推导出的计划文本，与 Rust oracle 从同一 `sico_ir::Module` 推导出的计划**逐字节相同**（oracle 侧生成器位于 fixture 测试文件中，而非 oracle crate 中），且计划子集之外的每个 shape 都被类型化拒绝（`ERR:E-SH-CG-IR-PLAN` / `-TYPE` / `-OP` / `-TERMINATOR`）。计划文本是**可验证的中间产物**，而非发射目标：下文布局对*发射什么*保持权威，发射器可直接基于扫描到的 IR 工作。仍缺失的是**发射**一侧——guest 侧发射器必须从摄取的 IR 逐字节复现下文布局。实测燃料成本：plan 模式在 Script-profile fixture 上需要的预算超过 runner CLI 的默认 10M（10M < cap ≤ 20M），因此发射切片必须为随 IR 大小增长的面向字节扫描预留预算（见 [STEP-0496](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0496-m22-w2-s5-ir-ingestion-plan.md)）。

## 2. 组件与核心模块布局

组件（section id 依 `wasm_encoder::ComponentSectionId`）：

| 顺序 | id | payload |
|---:|---:|---|
| 1 | 7 | script 类型实例类型（`script_types_instance`） |
| 2 | 10 | 导入 `sico:script/types@0.1.0`（仅类型） |
| 3 | 6 | alias 导出 `script-input` / `script-result` |
| 4 | 7 | `run` 函数类型 `(input: script-input) -> result<script-output, script-error>` |
| 5 | 1 | 核心模块（见下文） |
| 6 | 2 | 核心实例 |
| 7 | 6 | alias 导出 `memory`、`cabi_realloc`、`cabi_post_run`、`run` |
| 8 | 8 | `run` 的 canonical 函数 lift |
| 9 | 11 | 导出 `run` |

核心模块：`type` section（每个函数一个类型，随后 `alloc`、`cabi_realloc`、`cabi_post_run`）、`function` section、`memory` section（一个有界 arena 内存）、`global` section（arena 碰撞指针、perm-region 基址、scratch-mode 标志）、`export` section（`memory`、`run`、`cabi_realloc`、`cabi_post_run`）、`code` section（按函数索引顺序包含每个函数体）。

每个 section 的 payload 长度都是 payload 字节数的真实无符号 LEB128；section id 为单字节。

## 3. 局部槽位方案（`LocalLayout::plan`）

1. **参数**——每个参数的类型用 `flat_ir_types` 扁平化；槽位按声明顺序从 0 开始分配。对 Script 入口：`ScriptInput` → `arguments(ptr,len)`、`stdin(ptr,len)` = 4 × i32（槽位 0..3）。
2. **指令**——按 IR 顺序，每条指令的结果从运行计数器取 `flat` 个槽位（按 flat 顺序）。
3. **函数 cell**——声明的局部量接下来占用各自的 flat 槽位。
4. **Dispatcher**——在所有值槽位之后增加一个 i32 槽位；它保存当前正在执行的 block id。
5. **Scratch**——额外两个 i32 槽位 `(return_area, copy_destination)`，仅在 Script profile 中存在。

`local` 声明 section 列出非参数局部量：每个槽位一组 `(1, ty)`，**除** scratch 对为单组 `(2, i32)`。Rust 写入器不合并相邻组。

扁平化规则（`flat_ir_types`）：`bool` → 1 × i32；`i64`/`u64` → 1 × i64；`string`/`bytes`/`list`/`map`/`set` → 2 × i32 `(ptr,len)`；`result` → 1 × i32 tag，随后是 ok payload，再是 error payload；命名 record → 其字段的 flat 按声明顺序拼接。

Record 布局：`ScriptAbi::record(name)` **优先**使用由模块自身 `records` 表派生的布局（`register_user_records`：flat = 字段 flat 拼接，字节偏移 = `slot_start × 8`，size = `flat × 8`，对齐 8），仅当模块声明不可扁平化时才回退到冻结的 WIT 布局。STEP-0499 修正了该规则的早期解读：字段为 **enum** 的 record 仍可扁平化——`flat_ir_types` 将 `ScriptErrorCode` / `InputStream` / `OutputStream` 映射为一个 i32 槽位——因此 Script-profile 的 `ScriptError`（其 `code` 字段为 `ScriptErrorCode` enum）由模块自身表注册，且**确实**使用模块布局（flat `[i32, i32, i32]`，字段字节偏移 0 和 8）。冻结的 WIT 布局（字节偏移 0 和 4）是 §6 的 *result-area* 布局，在那里保持权威；两种布局不得混为一谈。字段类型超出 Script v0 边界 shape 的 record 会使其整体不被注册，此后每个使用者都保留诚实的类型化拒绝，而不是猜测布局。

## 4. 函数体 shape（`compile_function`）

每个函数体都是一个 dispatcher：

```
i32.const <entry block id> ; local.set <dispatcher>
block ; loop
  local.get <dispatcher> ; i32.const <block id> ; i32.eq ; if
    <block instructions> <terminator>
  end
  unreachable
end ; end
unreachable ; end
```

## 5. 指令发射

| IR 操作 | 发射 |
|---|---|
| `project {base, field}` | 对 base 的 field 的每个槽位：`local.get <base slot>`；`local.set <result slot>` |
| `construct {fields}` | 按 IR 顺序对每个字段：将源值的槽位复制到结果的连续槽位区间 |
| `const_i64` | `i64.const <value>` ; `local.set <slot>` |
| `variant {name, payload}` | `i32.const <tag>`；`local.set <tag slot>`；然后零填充非活动头部区域（`error` variant 将 payload 右对齐），复制 payload 槽位，再零填充非活动尾部区域。零填充按槽位类型使用 `i32.const 0` 或 `i64.const 0`。 |

tag 值：`ok` = 0、`error` = 1（variant tag 表，按声明顺序）。

## 6. Script 结果降级（`emit_script_return`）

只有 Script 入口 `run` 使用此路径。result 区域在字节 0 保存 `Result` tag，在 `result_payload_offset` 保存 payload；区域大小为 `result_size`。

冻结事实（来自 `wit/script-profile-v0/world.wit`）：

| record | 字段（声明顺序） | 字节偏移 | size / align |
|---|---|---|---|
| `ScriptInput` | `arguments` list\<string> (0,4), `stdin` list\<u8> (8,12) | 0, 8 | 16 / 4 |
| `ScriptOutput` | `stdout` (0,4), `stderr` (8,12), `exit_code` s64 (16) | 0, 8, 16 | 24 / 8 |
| `ScriptError` | `code` enum (0), `message` string (4,8) | 0, 4 | 12 / 4 |

派生：`result_payload_offset = align_to(1, max(align)) = 8`；`result_size = align_to(8 + max(24, 12), 8) = 32`。

发射序列：

```
i32.const 32 ; call <alloc> ; local.set <return_area>
local.get <return_area> ; local.get <tag slot> ; i32.store8 offset=0 align=0
; per field of the lowered record, in declaration order:
;   (ptr,len) field:
;     local.get <len> ; call <alloc> ; local.set <copy_destination>
;     local.get <copy_destination> ; local.get <ptr> ; local.get <len> ; memory.copy
;     local.get <return_area> ; local.get <copy_destination> ; i32.store offset=(8+byte_offset) align=2
;     local.get <return_area> ; local.get <len>             ; i32.store offset=(8+byte_offset+4) align=2
;   s64 field:
;     local.get <return_area> ; local.get <slot> ; i64.store offset=(8+byte_offset) align=3
;   i32/enum field:
;     local.get <return_area> ; local.get <slot> ; i32.store8 offset=(8+byte_offset) align=0
local.get <return_area> ; return
```

payload 字节被复制到有界 arena 中，使 result 缓冲区永不与调用方存储别名。要降级的 record 按 payload shape 选择：当返回值的字段映射包含所有输出字段名时选择 output record，否则选择 error record，再否则为类型化拒绝。字段名规范化为 kebab-case → snake_case（`exit-code` → `exit_code`）。

## 7. 该波次使用的字节目标

冻结的最小 echo fixture（`record ScriptInput` / `record ScriptOutput` / `enum ScriptErrorCode` / `record ScriptError` + `run` 返回 `ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(0)))`）是参考 shape：

| 构件 | size |
|---|---:|
| Component | 981 B |
| 核心模块 | 530 B |
| code section | 403 B |
| `run` body | 223 B |
| `alloc` / `cabi_realloc` / `cabi_post_run` 的函数体 | 84 / 72 / 32 B |

该 fixture 的 `run` 函数体是单个 block，含五条指令（`project`、`project`、`const_i64`、`construct`、`variant`）和一个 `return` 终结符；其槽位方案为 4 个参数槽位 + 19 个指令槽位，dispatcher 23，scratch 24/25，以及 21 个局部声明组。
