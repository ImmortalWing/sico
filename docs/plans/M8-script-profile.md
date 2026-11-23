# M8 计划：Script Profile v0

> - 状态：complete（GO 2026-07-18）；STEP-0075–0084 complete
> - 创建：2026-07-17
> - 阶段：M8
> - 入口要求：M3/M4 的 Component、package、trust 与 Runtime 契约；STEP-0074 单命令开发基线
> - 执行边界：本地编译器/Runtime 工作可在无公共部署、移动端 runner 或生产签名身份的情况下推进

## 1. 成果

将 Sico 从标量 Component 验证变成面向 AI 生成自动化的、有用且有界的本地脚本语言。一个 M8 完整的 SDK 必须能带参数与二进制 stdin 运行单个源文件，返回分离的 stdout/stderr 与退出状态，提供确定性缓存行为，并在不授予环境级宿主权限的前提下支持最小的 text/bytes/list/JSON/作用域文件标准库。

目标用户流程为：

```powershell
sico run task.sico -- input.json
Get-Content data.json | sico run transform.sico > result.json
sico eval "40 + 2"
```

M8 保留静态类型、WebAssembly Components、`.sapp` 验证、能力闭包与 Runtime 限额。它不会把 Sico 变成动态类型解释器。

## 2. 基线与计划修正

STEP-0074 验证了 `sico-app dev SOURCE.sico`，但每次运行仍会启动编译器、写出一个 Component、构建并验证一个临时 `.sapp`、再写出另一个临时 Component，并启动一个禁用机器码缓存的独立 Wasmtime 进程。

当前后端比前端与 IR 更窄：它只发射标量常量、经证明的 `i64` 加法与简单返回分支，而通用的 `Call`、`Construct`、`Project`、`Variant`、`Match`、字符串、记录、`Result`、资源与异步操作仍被拒绝。因此 M8 包含一个通用的可执行 codegen 基础；仅靠 CLI 别名无法产生有用的脚本语言。

2026-07-17 Windows release 基线下，一个 114 字节的最小 Component 在两次预热后测得：

| 阶段 | 中位数 | P95 |
|---|---:|---:|
| `sico` 进程启动/版本 | 14.97 ms | 17.58 ms |
| 编译并写出 Component | 32.89 ms | 48.90 ms |
| 打包 `.sapp` | 24.68 ms | 27.61 ms |
| 验证并启动外部 Runtime | 65.38 ms | 95.37 ms |
| 完成 `sico-app dev` | 104.42 ms | 141.96 ms |

这些是非 SLA 的本地测量值。该基准必须在 M8 报告中记录下来，之后才能用作验收比较。

## 3. 需在 STEP-0075 冻结的契约决策

- Script v0 是有界批处理 profile，而不是交互式终端 profile。
- 源 stdin 与 guest stdin 不能消费同一流：`sico run -` 读取源码并提供空的 guest stdin。
- `Text` 为严格 UTF-8；`Bytes` 承载任意八位组。
- Script v0 用 `I64`/`U64` 表示尺寸、退出值与动态机器运算。现有任意精度 `Int` 语义不会被静默削弱；通用 Runtime `Int` 仍是独立的实现项。
- 第一个 Component 边界是封闭的 `ScriptInput → result<ScriptOutput, ScriptError>` WIT 契约；guest 退出值为 `0..=119`，M8 工具结果占用 120–127。
- M8 中 guest 输入/输出是有界的；流式资源属于 M9。
- 参数与有界 stdio 是已验证的 `script.args`/`script.stdio` 能力，仅在显式本地运行时自动授予。环境变量与作用域文件仍保持显式；M8 排除网络。
- Manifest v0 仍指标量 `main()`。Script 包使用新的严格 manifest schema，并记录精确的语义、WIT 与 adapter 身份。
- 缓存条目是内容寻址的性能工件，绝不是信任根，且每次使用前都会重新验证。
- 顶层语句、有状态 REPL、HTTP、进程执行、异步源码降级与流式 I/O 均被排除在 M8 之外。

## 4. 执行序列

| 步骤 | 交付物 | 退出证据 |
|---|---|---|
| STEP-0075 | M8/RFC/ADR/WIT 契约与诚实基线 | 已接受的契约或明确未解决的阻塞项；可复现的基准方法；无虚构实现声明 |
| STEP-0076 | 硬编码 Program + Adapter 垂直原型 | 完成：direct/composed 20 × 6/6；composed 冷启动 P95 15.8033 ms，最差热启动 P95 0.2038 ms；`composition-go` |
| STEP-0077 | 定宽动态标量表示 | 完成：`I64/U64`、类型化溢出/下溢、动态参数/局部变量/结果、2,048 × 8 Core oracle 与 11 个 Wasmtime Component 用例 |
| STEP-0078 | 通用可执行控制流与函数 codegen | 完成：直接调用；带后向边的 dispatcher CFG；内部 construct/project/variant；7 个 Wasmtime 用例加有界燃料循环 trap |
| STEP-0079 | Script 聚合 Canonical ABI | 完成：WIT 驱动的布局表；带检查算术的有界 arena；Text/Bytes/list/record/Result 的 lift-lower；10,000 次带种子 Wasmtime 往返；6 个恶意内存 fail-closed fixture |
| STEP-0080 | 编译器 Script profile、adapter 组合与 manifest v1 | 完成：`sico build --profile script-v0`；adapter 摘要 `185ebf1d…502c7`；组合后的 WASI 0.2.12 command echo/reject 已验证；带精确身份与闭包的严格 manifest v1 |
| STEP-0081 | 结构化进程内 `sico-runner` | 完成：每个 RFC-0029 退出类都有类型化结果；精确 guest 退出；燃料/超时/内存/取消；恶意 guest 下宿主存活；MSVC-only crate 说明 |
| STEP-0082 | 统一的 `sico run`、`eval` 与安全缓存 | 完成：冻结缓存身份，带 reuse/fresh/corrupt-closed 证据；stdout 纯净性；JSON 诊断；引擎缓存延后（离线依赖） |
| STEP-0083 | 最小有用的脚本标准库 | 完成：三层冻结 intrinsic 注册表（text/bytes/list/JSON/fs）、helper 聚合 ABI、全宽 Result + `case ok(x)`、带类型化拒绝的作用域 fs 双接口；四个 pilot 经 `sico run` 全绿；`script-standard-library-v0` |
| STEP-0084 | 性能、安全、平台与 M8 退出审计 | 完成：§11 门 8/8 已验证；原始基准 P95 46.96/44.82/29.00 ms，质量复跑保留 20 样本原始测量与非 SLA 比较；WSL Linux runner 证据 + pilots；诚实 GO；`m8-exit-audit-v0` |

## 5. 架构

首选的可移植路径为：

```text
source.sico
  -> sico compiler: Program Component implementing sico:script/program@0.1.0
  -> sico-app: compose a versioned Script Adapter
  -> WASI CLI Command Component
  -> strict script `.sapp`
  -> sico-runner / Wasmtime
```

adapter 负责 WASI 参数/stdin/stdout/stderr 的转换。编译器只负责语言到 Component 的 codegen。`sico-app` 负责组合、包、信任与能力门。`sico-runner` 负责 Wasmtime/WASI 执行。`sico run` 可以跨可执行边界委托，但不得引入编译器到 Runtime 的 crate 依赖。

如果 STEP-0076 表明组合不稳定或代价过高，则回退方案是调用同一 Program 导出的直接 `sico-runner` 宿主。语言 WIT、缓存身份与包兼容性字段保持不变。

## 6. 表示与安全规则

- 一个 Wasm 实例拥有一个有界 arena；丢弃 Store 会释放整个实例分配。
- Script v0 不声称支持通用 GC、跨实例引用或任意嵌套的泛型 ABI。
- 文本验证在每个不可信边界进行；无效 UTF-8 保持为 Bytes 或显式失败。
- 指针、长度、对齐、乘法与加法在内存访问前都经过检查。
- 边界为 1,024 个参数、每参数 64 KiB、参数总字节 1 MiB、stdin/stdout/stderr 各 8 MiB、ScriptError 文本 64 KiB，以及在更严格 package/Host 限制之前的 profile 内存 64 MiB。
- 输出溢出是资源限制失败，绝不是静默截断。
- 未知的 manifest、WIT、adapter、能力或 Runtime 契约值均 fail closed。

## 7. 缓存契约

源缓存键使用域 `SICO-SCRIPT-SOURCE-CACHE-V0\0`、固定顺序字段，并为可变字节使用 `u64` 小端长度前缀。它哈希：

```text
compiler executable digest
compiler build ID
language semantics version
script WIT version
adapter Component digest
exact source bytes
app identity/version
codegen profile/options
manifest schema
```

缓存写入使用 create-new 临时工件，并在支持处使用原子提交。并发写入方可以复用字节完全一致的已完成条目，但不得覆盖歧义或损坏条目。命中项在执行前会经过结构、密码学与能力三重复验证。Wasmtime 机器码缓存按 Component 摘要、Wasmtime 版本、目标与引擎配置单独作为键。

## 8. 标准库最小值

在 M8 能够不借助原生逃生舱实现代表性自动化之前，它并不有用。最小集为：

- `sico.text`：length、concatenate、trim、contains、prefix、split/split-lines 与 replace；
- `sico.bytes`：length、slice、concatenate、UTF-8 编解码；
- `sico.list`：length、检查式 get 与 append；map/filter/fold 需要闭包或显式延后决定；
- `sico.json`：带文档化数字精度契约的有界 parse/stringify；
- `sico.fs`：通过 Host 授予的根目录进行作用域内 read/write/exists/list。

M8 不暴露任意进程启动、完整环境继承、注册表访问、动态库或不受限的文件系统/网络 API。

## 9. 性能门

M8 报告必须测量冷/热启动、缓存命中/未命中、编译器各阶段、Runtime 编译、峰值 RSS、工件大小、1/8 MiB I/O、字数统计、JSON 与恶意 guest。在基线 Windows 机器上的初始非 SLA 目标为：

- 最热脚本中位数至多 80 ms、P95 至多 120 ms；
- 缓存命中验证中位数至多 20 ms；
- 在声明的内存边界内正确完成 1 MiB 二进制往返；
- 相同输入产生确定性的 Component 与 `.sapp` 字节；
- 在超时、燃料、内存与 trap 用例后 Runtime 宿主仍保持健康。

如果一次性进程内 runner 未达到这些目标，STEP-0084 可为 M9 推荐常驻 runner；它不得向 M8 契约静默添加守护进程。

## 10. 预估排期与门

- STEP-0075–0076：约一周；架构 GO/NO-GO。
- STEP-0077–0079：约五到七周；编译器/后端关键路径。
- STEP-0080–0082：约两到三周；组合、runner、CLI 与缓存。
- STEP-0083–0084：约三到六周；实用库与稳定化。

因此，专注于单线实现的、有用的 M8 预计需要 10–16 周，而更窄的仅传输 Script MVP 可能在 8–10 周左右。估算是规划区间，不是交付承诺。

## 11. M8 退出门

仅当以下全部成立时 M8 才为 GO：

1. 精确的 Script WIT、manifest 与 adapter 身份已版本化并验证；
2. 动态非常量代码、函数、控制流与所需聚合通过真实 Wasmtime 执行；
3. 参数、二进制 stdin、stdout、stderr、错误与退出状态满足通道与限额契约；
4. 缓存损坏、过期身份、权限扩展与畸形 Component 用例均 fail closed；
5. 默认执行不暴露任何环境、文件、网络或进程权限；
6. 代表性文本、字数统计、JSON 与作用域文件程序在无需修改编译器/Runtime 的情况下运行；
7. 性能/安全报告区分实测证据与目标；
8. 所有现有 workspace 回归保持绿色。

M8 完成并不意味着 M9 的流式/异步/交互支持或公共生产部署。
