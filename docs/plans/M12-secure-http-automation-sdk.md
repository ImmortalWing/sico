# M12 计划：安全 HTTP Provider 与自动化 SDK

> - status: 计划于 M11 GO 之后
> - created: 2026-07-19
> - reordered: 2026-07-19
> - phase: M12
> - reserved steps: STEP-0111–0118
> - entry requirement: M11 GO，含受限结构化并发，外加 M10 结构化事件、脱敏与类型化取消
> - implementation boundary: HTTP/TLS/DNS/secrets 属 Host-provider 职责，而非编译器职责

## 1. 成果

让 Sico 在不授予环境网络或机密访问权的前提下，对真实生产 API 自动化真正有用。Script 必须能执行受限的 HTTPS 请求，含证书与主机名校验、安全的 DNS 处理、流式请求/响应体、显式重定向规则与 Host 注入的凭据。同一套取消、事件、脱敏与每次运行隔离模型必须覆盖每个网络阶段。

目标是安全的客户端自动化 SDK，而非通用 socket API 或 Web 浏览器。M12 应让常见 API 工作流可行，同时保持每个端点、凭据与字节预算可审计。

代表性目标流程：

```powershell
sico run fetch.sico --allow-endpoint https://api.example.com:443
sico run upload.sico --allow-endpoint https://storage.example.com:443 --secret github-token
sico watch sync.sico --allow-endpoint https://api.example.com:443
```

命令拼写为暂定，待 STEP-0111 接受该契约。本计划仅预留 M12 语法或支持，不构成任何支持声明。

## 2. M9–M11 基线、瓶颈与排序依据

M9 HTTP v0 已证明：

- 一个版本化的 `sico:script/http@0.1.0` Component/Host 边界；
- 默认无网络，以及精确的 ASCII 主机/IPv4 加端口授予；
- GET/POST、受限的 URL/headers/body、不跟随重定向、超时与类型化取消；
- 真实的 loopback HTTP 执行与包能力映射；
- 防止 worker 累积的每 Store 弃用规则。

其诚实的限制是：无 TLS、IPv6/IDNA、代理、凭据、自定义 headers、流式上传、chunked 响应解码或 DNS pinning。这些限制使大多数生产 API 无法安全使用。

M10 是入口要求，因为证书、重定向、DNS 与凭据失败必须使用结构化 fault/event 与强制脱敏，而客户端取消必须通过单一类型化路径到达 connect/TLS/read/write 各阶段。M11 是入口要求，因为多个进行中请求、任务取消与资源所有权必须共享一个已定的 Store/arena 模型，而不能迫使 HTTP provider 另造第二个调度器。

此内部顺序是在公共部署身份、生产凭据、第三方试点与移动 runner 仍为不可用的外部输入时选定的。M12 不关闭也不替换这些门。其出口审计必须重新检查它们，并在独立证据下恢复任何新解锁的轨道；安全的 loopback fixture 与本地 SDK 测试不构成生产使用证据。

## 3. 范围与非目标

### 3.1 范围内

- 使用成熟 TLS 实现的 HTTPS，含 SNI、证书链与主机名校验；
- 显式端点授予，含 scheme、规范主机与有效端口；
- IPv4、IPv6 与 IDNA 规范化，含 DNS rebinding 防御；
- 受限的请求 headers 与流式请求/响应体；
- HTTP/1.1 的 Content-Length、connection-close 与 chunked transfer 处理；
- 显式重定向策略与跨源重新授权；
- Host 所有的 secret 引用与带脱敏的凭据/header 注入；
- 每 Store 连接池、取消、截止时间与持久 runner 隔离；
- 编译到同一 provider 边界的标准库自动化 helpers；
- CLI/包/工具策略集成与实际平台审计。

### 3.2 非目标

- 自定义 TLS、证书、密码原语或随机数实现；
- 通用 TCP/UDP socket、监听服务器、点对点或原始报文访问；
- 环境代理/环境发现、无限制的系统代理使用或 PAC 执行；
- 浏览器 cookies、JavaScript、HTML、CORS 模拟或浏览器安全模型；
- 从环境、主目录或云元数据自动发现凭据；
- 将通配互联网访问作为默认授予；
- v1 中的 WebSocket、HTTP/2、HTTP/3 或 QUIC，除非 STEP-0111 单独证明其必要性与有界支持；
- 无显式展开字节上限的透明解压；
- 第二个 provider 所有的任务调度器，或 M11 Runtime 契约之外的任何并发语义；
- 公共 registry 部署、移动 Runtime 完成或未支持平台声明。

## 4. 架构与所有权

```text
Sico source and standard-library helper
  → semantics/IR: type, effect and capability verification
  → codegen: versioned Component import only
  → WIT + manifest: request/resource/capability contract
  → secure HTTP Host provider: TLS, DNS, redirect, streaming, secrets
  → runner policy: endpoint grants, budgets, cancellation, events
```

| 关注点 | 所有者 | 显式边界 |
|---|---|---|
| HTTP 操作的源类型/效应 | semantics/IR | 无 TLS/socket 类型或依赖 |
| Component 导入/lift-lower | codegen | 无 DNS、信任库或凭据实现 |
| 请求/响应/资源 schema | versioned WIT/RFC | 编译器不隐藏平台策略 |
| TLS/DNS/HTTP 传输 | 独立 Host-provider 模块/crate | 使用成熟且经审计的库；无自定义 crypto |
| 端点/secret 授予 | runner/Host 策略与 manifest 交集 | 默认拒绝；精确身份 |
| 易用的 JSON/form/pagination helpers | standard library | 降级到 provider API；不扩大权限 |
| 执行计划、诊断与脱敏显示 | tooling | 无 secret 字节，无直接网络权限 |

首选实现是 runner 边界下的可分离 provider crate/module，配置类型狭窄，且编译器 crates 不依赖它。若离线依赖可用性阻挡成熟 TLS 栈，M12 会在契约/原型门处暂停，而不是手动实现 TLS。

## 5. 在 STEP-0111 冻结的版本化契约

### 5.1 Provider 与 WIT 版本化

M12 引入新的兼容 major/minor 身份，而不是静默改动 `sico:script/http@0.1.0`。RFC 必须基于 WIT 兼容性证据决定这是 `http@0.2.0` 还是新的 `secure-http@0.1.0` 包。

该契约需要：

- 不可变请求头：method、URL、受限 headers 与 options；
- affine 请求体 writer/output 资源；
- 响应头加 affine 响应体 input 资源；
- 显式的 finish/close/drop 与 EOF/error 区分；
- 结构化的 HTTP/TLS/DNS/permission/limit/cancel 错误；
- 取消 token 由 runner 持有，而非 guest 伪造的控制；
- 不暴露 socket、证书私钥或原始 secret 存储。

现有 buffered HTTP v0 仍作为有界兼容 profile 受支持。同一 body 的 buffered 与流式消费不能混用。

### 5.2 端点权威

候选授予身份：

```text
scheme + canonical host + effective port
```

示例：

- `https://api.example.com:443` 不授予 `http://api.example.com:80`；
- DNS 名称授予不授予字面 IP URL；
- IPv6 字面授予与解析到该地址的 DNS 名称不同；
- 省略的端口在策略比较前规范化为 scheme 默认值；
- user-info、fragment 以及含糊/非规范 authority 形式被拒绝。

v1 不接受任何通配符，除非后来窄化的后缀策略证明能抵御 public-suffix 与混淆攻击。路径前缀限制可作为收窄策略加入，但绝不能替代端点身份。

### 5.3 TLS 信任策略

- TLS 使用成熟库与安全协议默认值；无 SSL 或遗留降级回退。
- SNI 与证书主机名检查使用同一规范主机身份。
- 信任根来自显式选择的 Host 信任模式：经审计的系统根，或显式提供的 pinned/bundled 根集。
- 无效链、过期/未生效证书、错误主机名、未知签发者与畸形握手产生结构化失败。仅当所选信任模式提供可验证机制时才执行吊销/策略状态；不支持的吊销检查被显式报告，而非静默声称。
- guest 代码不能禁用证书校验。任何仅开发用的不安全模式必须是显式 Host 标志，视觉上醒目，排除在包之外，且在正常执行计划中不可用。
- 可选的公钥/证书 pinning（若被接受）收窄系统信任，并绑定到精确端点。

### 5.4 DNS 与地址策略

- IDNA 转换与 Unicode 显示分离；策略比较规范 ASCII 主机身份。
- DNS 结果每次连接尝试校验一次，所选 IP 在该 socket 上固定。
- 重定向与连接复用重新运行所需策略检查。
- 默认情况下，DNS 主机名拒绝 loopback、link-local、multicast、unspecified、documentation、carrier-grade NAT 与私有范围，除非存在显式私有网络授予。
- 字面私有/loopback 端点需要字面、显式的开发/测试授予。
- 解析结果数量、地址字节与连接尝试有界；无无界搜索/回退循环。

### 5.5 重定向策略

- 默认不自动重定向，保留 M9 行为；
- 可选自动重定向上限为五；
- 同源重定向需要同一精确授予；
- 跨源重定向需要单独的端点授予与重新授权；
- 只要源改变，`Authorization`、cookies 与所有 secret 派生的 headers 都被剥离，即使目标也被授予；
- 拒绝 HTTPS 到 HTTP 的降级；
- method 重写遵循显式冻结的状态码矩阵；拒绝含糊行为；
- 重定向循环返回结构化错误。

### 5.6 Secret 与凭据模型

Script 引用不透明 secret 名称/句柄，绝不引用环境变量或原始 Host secret 存储。候选能力身份：

```text
secret.use:<name> + exact endpoint + injection policy
```

Host 可将经授权的 secret 注入冻结的 header/query/signing 策略，而无需把 secret 字节返回给 guest。v1 初期应优先 header 注入（`Authorization`、API-key header），而非任意模板展开。

规则：

- 包 manifest、Host 授予与调用请求精确相交；
- secret 授予针对端点与注入策略；
- secret 名称是安全元数据；secret 值绝不进入 debug 映射、事件、缓存键、命令行或普通错误；
- stdout/stderr、Runtime 事件、DAP 变量与 AI 摘要经过强制值/指纹脱敏；
- 重定向绝不跨源转发 secret 派生材料；
- secret 缓冲区有界、归所有权所有，在所选实现能保证的情况下清零，且绝不由 Sico 缓存持久化。

### 5.7 流式与资源界限

STEP-0111 接受的候选硬限制：

- URL 至多 8 KiB；
- 至多 256 个 headers；序列化请求/响应 headers 至多 64 KiB；
- header 名称至多 256 字节，值至多 8 KiB；
- 流块至多 64 KiB；
- 每个 body 方向队列深度 1 以保持背压；
- 默认请求与响应体预算各 64 MiB；
- Host 上限每请求每方向至多 1 GiB；
- 每 Store 至多 16 个进行中请求与 32 个池化连接；
- 每端点至多 8 个连接；
- connect/TLS/first-byte/total/idle 截止时间全部显式且有界；
- 至多五次重定向，DNS/地址尝试次数有界。

总 body 预算独立于内存使用：字节以有界块移动，但累计记账仍默认防止无限传输。提高限制需要 Host 策略，且不能仅由 guest 代码选择。

### 5.8 传输与内容编码

- 严格解析 Content-Length 与 chunked framing；冲突或重复的含糊长度失败关闭；
- 畸形块大小、trailers 与过早 EOF 是结构化错误；
- connection-close framing 仍受响应预算约束；
- 初始 v1 关闭自动解压，除非实现展开字节记账；
- 若稍后启用 gzip/br，压缩与展开限制分开，解压炸弹在无界分配前失败；
- 仅当 provider 能取消阻塞写入并保持背压时，流式上传才支持 known-length 与 chunked 模式。

## 6. 执行顺序

### STEP-0111：安全 HTTP/provider/authority RFC

交付：

- 选择 WIT 版本、端点身份、TLS 信任模式、DNS/私有地址策略、重定向矩阵、secret 模型与资源界限的 RFC；
- provider 模块边界与依赖选择标准；
- 针对授予、URL、headers、TLS/DNS 错误与 secret 引用的严格 schema/fixture 语料；
- HTTP v0 buffered 客户端的兼容性说明；
- 威胁模型与平台证据计划。

出口证据：

- 所有含糊/非规范 authority、通配授予、超限输入与跨源 secret 案例在 fixture 中失败；
- 成熟 TLS 依赖可用，且记录 license/供应链约束；
- 接受前不声称实现/支持。

### STEP-0112：TLS 传输与证书校验

交付：

- 使用已接受的成熟 TLS 库的 Host provider HTTPS 连接路径；
- SNI、链、主机名与有效性检查；
- 显式系统根与测试/pinned 根模式；
- 结构化握手/证书失败与 M10 脱敏事件。

出口证据：

- 本地确定性 CA 服务器加有效 leaf 通过真实 `sico run` 成功；
- 错误主机名、过期/未生效、未知签发者、畸形链、无效签名与协议降级失败关闭；
- HTTP 仅在显式 `http://` 授予下可用；
- guest 不能禁用校验或注入信任根。

### STEP-0113：规范端点、IPv6/IDNA 与 DNS pinning

交付：

- 策略与传输共享的严格 URL/authority 规范化器；
- IPv6 字面与 IDNA 处理；
- 有界解析与所选地址固定；
- 私有/特殊地址分类与显式私有网络授予。

出口证据：

- Unicode/punycode 等价形式不能绕过授予；
- 十进制/八进制/十六进制 IPv4 技巧、IPv4-mapped IPv6 与 zone/scope 含糊失败关闭或一次性规范化；
- DNS 答案变化不能重定向既有授权连接；
- 解析到被拒私有地址的 DNS 主机名在连接前被拒绝；
- 精确开发 loopback 授予仍支持确定性测试。

### STEP-0114：流式请求与响应体

交付：

- affine 请求 writer 与响应 reader 资源；
- 一个预算模型下的 known-length、chunked 与 connection-close 传输路径；
- 感知取消的 connect/TLS/write/read worker 或异步实现；
- 严格 trailer/framing 解析器与精确的 drop/close 行为。

出口证据：

- 1 MiB、16 MiB 与 256 MiB 上传/下载往返字节精确，RSS 有界；
- 慢生产者/消费者演示背压且队列不增长；
- DNS/connect/TLS/upload/header/body/flush 期间取消返回单一类型化终局结果；
- limit、limit+1、畸形块、过早 EOF、重复长度与 use-after-close 案例失败关闭。

### STEP-0115：重定向与源转换策略

交付：

- 实现已接受状态/方法矩阵的 opt-in 重定向引擎；
- 精确的同源/跨源重新授权；
- secret/header 剥离与降级拒绝；
- 不泄漏敏感 URL/query 值的重定向链事件。

出口证据：

- 同源允许链、未授予源、单独授予源、循环、>5 跳与 HTTPS 降级案例；
- 授权绝不跨源；
- 仅当契约标记为可安全重放且 body 在界限内可重现时，才发生 POST/body 重放；
- 取消与时间预算覆盖整条链，而非每跳独立。

### STEP-0116：Host secret provider 与脱敏

交付：

- Host 所有的不透明 secret registry/provider 接口；
- `secret.use` 的精确包/Host/调用交集；
- 经授权的 header 注入与可选的窄范围 signing 适配器；
- 针对 Runtime 事件、DAP、CLI 与 AI 摘要的共享脱敏集成。

出口证据：

- script 无需读取原始字节即可使用经授权 token；
- 缺失/错误 secret、错误端点、错误注入策略与能力漂移失败关闭；
- canary secret 字节与已接受脱敏契约覆盖的精确编码形式绝不出现在日志、fault、映射、缓存、进程 argv 或工具输出中；
- 重定向、重试、取消与 Host 失败不泄漏或持久化 secret 材料。

### STEP-0117：连接生命周期、SDK 与工具集成

交付：

- 每 Store 连接池与显式 idle/connection 上限；
- 用于 JSON 请求/响应、form/query 编码、分页与重试策略的标准库 helpers；
- 重试分类限于幂等/可重放操作，且单一总截止时间/预算；
- 针对端点与不透明 secret 名称的 CLI/包授予与 `sico.execution-plan` 扩展；
- 消费 M10 事件但不接收 secret 的 watch/debug/AI 集成。

出口证据：

- 连接复用仅发生在同一 Store/authority 集合内；运行结束后无 socket 或凭据存活；
- 不同授予的持久 runner 代不能复用承载权限的池状态；
- 重试风暴、429/5xx、断开与取消保持在尝试/时间/体预算内；
- SDK helpers 编译到同一 provider 导入，不能绕过策略；
- shell 元字符与 secret 名称仍为直接有界参数/数据。

### STEP-0118：M12 安全、性能与平台出口审计

交付：

- STEP-0111–0117 加 M0–M11 回归的聚合验证器；
- TLS/DNS/重定向/secret 威胁审计与变异语料；
- 吞吐、延迟、RSS、取消与连接生命周期报告；
- 实际平台矩阵、GO/NO-GO 与残余风险登记。

出口证据在第 8–10 节定义。

## 7. 威胁模型

M12 必须显式测试：

- 证书/主机名校验绕过与不安全回退；
- Unicode/IDNA、IPv4 文本与 IPv6 规范化混淆；
- DNS rebinding 与私有网络/元数据服务访问；
- 基于重定向的权限扩大与凭据转发；
- 通过冲突长度/chunk framing 的请求走私；
- 响应拆分与超大 header/trailer 字段；
- 解压/体放大与 slowloris 式停滞；
- 重试放大与非幂等体重放；
- 通过日志、错误、调试变量、AI 摘要、argv 或缓存泄漏 secret；
- 跨 Store 或 watch 代的连接/socket/凭据泄漏；
- 取消竞态使 worker 或 socket 存活。

硬安全门：

- 正常 guest/包执行无校验禁用路径；
- 规范端点与地址策略通过前不开始连接；
- 无跨源 secret 转发；
- 无环境/主目录/云元数据凭据自动发现；
- 每个解析器与队列都有字节/项/时间界限；
- 每个网络操作属于一个 Store 与一个终局结果；
- 变异、截断、重放与混合匹配 fixture 失败关闭。

## 8. 性能与资源计划

硬限制来自已接受 RFC。除非 STEP-0111 显式提升，延迟/吞吐数值是测量性的非 SLA 目标。

最小矩阵：

- 1/16/256 MiB 上传与下载，精确字节与峰值 RSS；
- 小 JSON 请求延迟分解为 DNS、connect、TLS、first byte 与 body；
- 冷 TLS 连接对比同 Store 池化连接；
- 慢上传/下载背压；
- 每个阶段的取消；
- 无并行语言调度器下 1、8 与 16 个并发进行中请求，由 Host/provider 测试驱动；
- 100 个顺序 Store 与 watch 代，含 handle/socket/RSS 记账；
- 重定向链、重试与 secret 注入开销；
- 无效证书/DNS/authority 案例在有界时间内完成。

STEP-0111 冻结的候选目标：

- 除固定块/池缓冲区外，内存增长独立于 256 MiB 体大小；
- 已触发取消 token 在 provider 轮询/异步边界 100 ms 内被观察到；
- 同 Store 池化请求避免第二次 DNS/TCP/TLS 握手；
- Store 拆除后无空闲池存活；
- 即使跨重定向/重试，完整执行仍在总截止时间内。

记录原始样本、主机负载、TLS 库/版本、信任模式、服务器 fixture 与平台。公共互联网计时仅作观察，不能替代确定性本地 TLS fixture。

## 9. 平台证据策略

- Windows x64 是继承 M9/M10 证据的初始执行目标。
- 声明 Linux 或 macOS 前，必须原生重跑 TLS root-store、DNS、IPv6 与 signal 行为。
- 每个声明的平台都需要本地确定性 TLS/DNS 测试环境。
- 公共 HTTPS 冒烟测试可补充，但绝不替代本地证书/错误 fixture。
- Android/Harmony 需要各自的 Runtime/Host 轨道，不继承桌面 provider 声明。
- 交叉编译与 WIT/schema 解析仅计为契约证据。

## 10. M12 出口门

仅当满足以下全部条件时，M12 为 GO：

1. 版本化安全 HTTP WIT/provider 契约与 HTTP v0 共存，且无静默语义变更；
2. 真实 HTTPS 在有效信任下成功，并拒绝所有要求的证书/主机名失败；
3. 端点规范化、DNS pinning 与私有地址策略抵御文档化的混淆/绑定语料；
4. 流式请求/响应体保留精确字节、背压、累计预算与有界 RSS；
5. 重定向绝不扩大权限或跨源转发 secret；
6. Host secret 使用精确、对 guest 代码不透明，且在 CLI/事件/DAP/AI/缓存中脱敏；
7. 取消、超时、重试与连接池每 Store 单一有界生命周期；
8. 标准库/工具 helpers 不能绕过 provider 或 manifest 策略；
9. 完整 M0–M11 回归为绿色；
10. 平台支持限于实际原生执行证据。

任何自定义/不安全 TLS 回退、环境凭据发现、无界体/队列、跨源凭据泄漏或跨 Store socket 复用自动判为 NO-GO。

## 11. 后继与外部门复查

M12 有意将通用 socket、服务器、浏览器状态、HTTP/2+、环境凭据与移动 Runtime 完成排除在本里程碑之外。仅当 STEP-0118 记录实际残余风险并检查公共托管凭据/域名、第三方试点、live-model 凭据或 Android runner 是否已可用后，才编号后继里程碑。

任何新可用的 M7/M6 外部轨道可作为独立编号工作并行恢复。它不得并入 M12，不得用于扩大 HTTP 权限，也不得用于削弱本出口门。
