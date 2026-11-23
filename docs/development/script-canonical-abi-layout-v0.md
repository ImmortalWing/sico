# Script Canonical ABI 布局 v0

> - status: 为 STEP-0079 冻结
> - date: 2026-07-17
> - source of truth: [`wit/script-profile-v0/world.wit`](../../wit/script-profile-v0/world.wit) 经由 WebAssembly Component Model Canonical ABI 解释
> - implementation: `crates/sico-codegen-wasm/src/canonical.rs` 从内嵌的 WIT 文本派生本表；本文档是供人阅读的冻结版本，任何不一致均视为缺陷

## 1. 范围

本表固定 Script v0 边界 `sico:script/program@0.1.0.run: func(input: script-input) -> result<script-output, script-error>` 所接受的每个聚合形状的 Core Wasm 与 Canonical ABI 表示。它涵盖 Text（`string`）、Bytes（`list<u8>`）、`list<string>`、Script 记录、错误枚举，以及 `result` 的所有权与清理。它不覆盖嵌套泛型、资源或 Script WIT 中不存在的任何类型。

## 2. 原始类型与复合布局

所有多字节标量均为小端序。`ptr`/`len` 对是对单个 guest 线性内存的无符号 32 位偏移。

| WIT type | Core representation | size | align | flattened |
|---|---|---:|---:|---|
| `string` (Text) | `(ptr i32, len i32)` 指向严格 UTF-8 字节 | 8 | 4 | 2 × i32 |
| `list<u8>` (Bytes) | `(ptr i32, len i32)` 指向任意八位字节 | 8 | 4 | 2 × i32 |
| `list<string>` | `(ptr i32, len i32)` 指向 `len` 个连续的 `(ptr, len)` 条目，每个 8 字节、对齐 4 | 8 | 4 | 2 × i32 |
| `s64` | 一个 `i64` | 8 | 8 | 1 × i64 |
| `enum` with 4 cases | 1 字节判别符，值按声明顺序 | 1 | 1 | 1 × i32 |

判别符大小规则：最多 256 个分支占 1 字节，最多 65,536 个占 2 字节，否则占 4 字节。

## 3. Script 记录

字段按声明顺序布局；每个字段偏移按字段对齐向上取整对齐。记录对齐是最大字段对齐，记录大小按该值向上取整对齐。

`script-input` (align 4, size 16):

| field | type | offset | size |
|---|---|---:|---:|
| `arguments` | `list<string>` | 0 | 8 |
| `stdin` | `list<u8>` | 8 | 8 |

`script-output` (align 8, size 24):

| field | type | offset | size |
|---|---|---:|---:|
| `stdout` | `list<u8>` | 0 | 8 |
| `stderr` | `list<u8>` | 8 | 8 |
| `exit-code` | `s64` | 16 | 8 |

`script-error-code` 判别符：`invalid-input` = 0、`resource-limit` = 1、`domain-error` = 2、`cancelled` = 3。

`script-error` (align 4, size 12):

| field | type | offset | size |
|---|---|---:|---:|
| `code` | `script-error-code` | 0 | 1 |
| `message` | `string` | 4 | 8 |

## 4. Result 与函数扁平化

`result<script-output, script-error>`：偏移 0 处为 1 字节判别符（`ok` = 0、`err` = 1），偏移 8 处为载荷（按最大载荷对齐 8 对齐），载荷大小 `max(24, 12) = 24`，总大小 32，对齐 8。

`run` 参数 `script-input` 扁平化为四个 i32 值 `(arguments.ptr, arguments.len, stdin.ptr, stdin.len)`，不超过 Canonical ABI 的扁平参数上限。扁平化结果超过单个扁平结果上限，因此核心 `run` 返回一个指向 guest 内存内 32 字节结果区的 `i32` 指针。

## 5. 所有权与清理

- 一个 Wasm 实例恰好拥有一个有界 arena。arena 基址紧随静态数据段之后；arena 上限是 guest arena 限额 `ARENA_LIMIT`（2 GiB，由 RFC-0029 STEP-0454 修订案调高），而 **声明的线性内存** — 同时作为内存下限 **和** 上限发射，因此永不增长 — 为 33,792 个 Wasm 页 = 2,214,592,512 B。arena 位于该声明内存 *内部*，因此这两个数字不可互换（RFC-0029 STEP-0497 修订案）。分配使用带检查的 32 位算术，在溢出或越过上限时陷阱；它从不静默回绕。
- Host 到 guest 的降级（lowering）通过 guest 导出的 `cabi_realloc(old_ptr, old_size, align, new_size) -> ptr` 分配 list/string 载荷。降级得到的参数缓冲区的所有权在调用期间转移给 guest。
- Guest 到 host 的提升（lifting）在 `cabi_post_run` 返回前读取 32 字节结果区及每个被引用的载荷。结果载荷字节在降级期间由 guest 复制到自己的 arena；结果缓冲区永不与调用方提供的参数存储别名（alias）。
- `cabi_post_run` 确定性地把 arena 的 bump 指针重置为 arena 基址。因此对同一实例的重复调用复用同一 arena 且不增长内存。清理是幂等的：第二次重置无效果。丢弃 Store 会释放整个实例的分配；没有通用 GC，也没有跨实例引用。
- Text 在每个不可信边界都经过校验。guest 产生的 `string` 值（v0 中仅 `script-error.message`）由 Canonical ABI 提升与独立 host 助手校验为严格 UTF-8；无效字节失败关闭（fail closed）。`Bytes` 从不进行 Text 校验。

## 6. 在边界强制执行的界限

来自 RFC-0029：最多 1,024 个参数；每个参数最多 64 KiB UTF-8 字节；所有参数合计最多 1 MiB UTF-8 字节；stdin、stdout、stderr 各最多 8 MiB；`script-error.message` 最多 64 KiB；guest 线性内存：**声明的** 2,214,592,512 B（33,792 页，最小值 == 最大值）。包或 Host 内存限额只能限制该声明 *内部* 的执行：低于声明界限的限额是不可满足的而非更紧的，并以类型化错误拒绝而非执行（RFC-0029 STEP-0497 修订案；`sico_package::build_script_v1` 与 `sico_runtime::effective_memory_limits`）。指针、长度、对齐、乘法与加法在任何内存访问前都经过检查；违规失败关闭（host 助手：类型化拒绝；engine 提升：陷阱；guest 分配：陷阱）。

## 7. Guest 可见导出

生成的 Program 核心模块导出 `memory`、`cabi_realloc`、`run` 与 `cabi_post_run`。Component 仅导入类型实例 `sico:script/types@0.1.0`，并以 canonical 选项 `utf8`、`memory`、`realloc`、`post-return` 导出 `run`。
