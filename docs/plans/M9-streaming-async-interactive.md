# M9 计划：流式、异步与交互式脚本

> - status: GO; STEP-0085–0094 完成
> - created: 2026-07-17
> - phase: M9
> - entry requirement: M8 Script Profile GO，且 Script WIT/manifest/runner 身份稳定
> - execution boundary: M9 仅可在不改变未接受的 M8 契约时于 M8 期间做原型；在自身出口审计完成前不声称 M9 支持

## 1. 结果

将有界的 M8 批处理 profile 扩展为流式与交互式自动化环境。M9 新增带背压的 stdin/stdout、源码级 Task/Future/Stream 执行、经 Component provider 的作用域 HTTP、持久化开发 runner、watch 模式、有状态边界的 REPL，以及经显式审查的顶层脚本语法。

目标流程为：

```powershell
Get-Content large.ndjson | sico run transform.sico > result.ndjson
sico run fetch.sico --allow-net api.example.com:443
sico watch task.sico -- input.json
sico repl
```

## 2. 非目标

- 不受限的子进程或 shell 执行；
- 隐式的网络、环境或文件系统继承；
- 生产级公共 registry 部署；
- 移动端 UI 完成；
- 透明的分布式执行；
- 从本地脚本 runner 声称任意长时间运行服务的可靠性。

任何未来的进程能力都须由单独版本化的 plugin/Host 策略提供，且不属于 M9 核心。

## 3. 入口门

- M8 聚合 ABI 与 Script runner 已足够稳定，可版本化而非重写。
- M8 已具备实测的缓冲 I/O 限额与具代表性的 JSON/文件 pilot。
- Runtime 故障是结构化的，而非从 stderr 文本解析。
- Store 销毁证明运行之间无状态或能力泄漏。
- 已接受的 M8 审计认定流式/异步是下一个瓶颈，而非编译器正确性欠债。

## 4. 拟议执行顺序

| Step | Deliverable | Exit evidence |
|---|---|---|
| STEP-0085 | 流式 Script WIT/resource/cancellation RFC | 完成：RFC-0030 已提出；`sico:script/streams@0.1.0` WIT 可解析；ownership/EOF/backpressure/cancel 矩阵已修正 |
| STEP-0086 | resource Canonical ABI 与流式 codegen | 完成：streams intrinsics + runner resources；精确 drop（stale traps 125）；mixing rule；1/16/256 MiB 透传，峰值 RSS 10.8 MiB；`script-streaming-v0` |
| STEP-0087 | Task/Future/Stream 源码后端 | 完成：顺序执行器（spawn eager/await identity/task group）；类型化 E5101/E5102 含间接逃逸；cancelled edge 123；`script-task-sequential-v0` |
| STEP-0088 | 异步 runner 与流式 stdio | 完成：worker-thread 可取消 IO；阻塞 read/pump/write 取消 120–134 ms（含 spawn+timer）；有界队列；精确 256 MiB；`script-async-runner-v0` |
| STEP-0089 | 作用域 HTTP Component provider | 完成：精确 ASCII host/IPv4 + port 授权；真实 `sico run` loopback POST；无 redirect/TLS；8 KiB URL、64 KiB headers、8 MiB body；timeout/cancel；`scoped-http-provider-v0` |
| STEP-0090 | 持久化开发 runner 与 watch 模式 | 完成：Engine/Component cache/Prepared Linker 复用；每次运行全新 Store；`sico watch`；coalescing/failure/trap 隔离；warm 中位数 5.8–6.1 ms |
| STEP-0091 | 有界 REPL 会话模型 | 完成：RFC-0032 expression cells；确定性 ID；rollback/replay/reset/export；4 KiB/256/16 KiB 边界；峰值 RSS 7.8 MiB |
| STEP-0092 | 顶层脚本语法决策 | 完成：RFC-0033 接受显式类型化 `main`；B/C 在 parser/formatter/HIR/LSP/AI 各处均以 E1013 拒绝 |
| STEP-0093 | editor/debug/AI 执行集成 | 完成：共享 execution-plan v0；直接 argv；LSP/AI run/watch/REPL；1 MiB logs；诚实 cancel/source-map/debug 边界 |
| STEP-0094 | M9 安全、性能与出口审计 | 完成：M8/M9 聚合回归；有界 stream/cancel/HTTP/watch/REPL 证据；仅 Windows Runtime 矩阵；GO |

STEP 编号由本计划预留，但各 STEP 记录仅在相应工作开始时创建。

## 5. 流式模型

M9 用 affine resources 取代大数据整缓冲传输：

```text
InputStream.read(max-bytes) -> result<bytes, stream-error>
OutputStream.write(bytes) -> result<unit, stream-error>
OutputStream.flush() -> result<unit, stream-error>
close(resource)
```

读写必须有界、保持背压，并将 EOF 与错误分开暴露。资源不可复制、不可在关闭后使用、不可超出其作用域借用，也不可在 Store 销毁后保留。M8 的缓冲入口仍作为兼容 profile 受支持。

## 6. 异步与取消模型

- 每个生成的 Task 都属于一个词法 task 作用域。
- 除非契约显式 join 或 cancel 子任务，否则作用域不得在存在存活子任务时返回。
- Future 完成、超时、取消与 Host 失败竞争产生唯一的终结结果。
- 流的生产具有显式容量，不能静默变为无界。
- 取消从 CLI/Host 经 runner 传播到 guest 任务与阻塞的 host 调用。
- HTTP 与文件操作使用相同的取消与资源记账模型。

## 7. HTTP provider

HTTP 是版本化的 Component/Host provider，而非编译器 intrinsic。权限决策须指明确切 endpoint 或可审计的模式。M9 必须在启用该 provider 前定义 redirects、DNS、proxies、TLS 错误、body/header 限额、上传流式、凭据与日志脱敏。

默认策略仍为无网络。`--allow-net api.example.com:443` 不授权其他 hosts、端口、本地地址、redirects 或监听 socket。

## 8. 持久化 runner、watch 与 REPL

持久化进程可复用 Engine、Linker、adapter 与已编译产物，但每次执行都获得新的 Store、WASI 上下文、能力集与资源表。一次运行中的崩溃或 trap 不能污染后续运行。

watch 模式合并文件系统事件，且仅在成功完成新编译后重新运行。REPL cells 记录为有界源码历史并确定性重编译/重放；M9 不需要动态对象 VM。Reset 丢弃 Store 与 cell 状态。

RFC-0033 保留显式类型化 `main`。STEP-0092 使用 parser recovery、formatter 稳定性、HIR、LSP 与 AI-tool 证据比较了带标签的 `script:` 块与不受限的顶层语句；两个简写候选均在语义分析前以 E1013 拒绝。

## 9. 性能门

M9 必须测量至少 1 MiB、16 MiB 与 256 MiB 透传；慢消费者背压；HTTP 小/大 body；取消延迟；重复 watch 运行；REPL 增长；以及峰值 RSS。

以已接受的 M8 基线为前提，初始目标为：

- 流式内存保持有界，独立于总输入大小；
- 最小缓存脚本的持久化 warm 重跑中位数不超过 20 ms；
- 在实测桌面 runner 上，取消在 100 ms 内到达阻塞的 guest/host 操作；
- 没有输出或日志队列在未配置边界时增长；
- 256 MiB 透传在无整输入/整输出缓冲的情况下完成。

这些是规划目标，而非当前证据。

STEP-0094 实测 256 MiB 精确透传，峰值 runner RSS 10.8 MiB，持久化 warm 中位数 5.994 ms，且阻塞操作在 100 ms 定时器触发后 24–36 ms 内被取消。完整结果与测量限定见 [`M9 出口审计`](../reports/m9-exit-audit-v0.md)。

## 10. M9 出口门

仅当流式资源、结构化异步取消、作用域 HTTP、持久化 runner 隔离、watch 与 REPL 边界均经独立验证；顶层语法要么有证据地接受、要么显式拒绝；且完整 M0–M8 回归保持绿色时，M9 才为 GO。平台支持仅在具有实际执行证据的 runner 上声称。

STEP-0094 满足该门，并为 Windows x64 Runtime 证据发布 GO。其他平台声称仍未验证。下一计划为 [`M10 运行时可观测性与调试`](./M10-runtime-observability-debugging.md)。
