# Architecture decision records

ADR 记录工程与架构决定，例如 Component Runtime 引擎、`.sapp` 物理格式、构建系统、存储布局和平台集成。

| ADR | 状态 | 标题 |
|---|---|---|
| [ADR-0001](./ADR-0001-sico-host-terminology.md) | accepted | 使用 Sico Host 作为应用宿主产品名称 |
| [ADR-0002](./ADR-0002-runtime-platform-baseline.md) | accepted | Wasmtime 桌面 Cranelift 与 Android Pulley 平台基线 |
| [ADR-0003](./ADR-0003-isolated-storage-wasi-host-v0.md) | accepted | hashed per-app storage identity、reparse-safe root 与显式 WASI grants |
| [ADR-0004](./ADR-0004-desktop-host-identity-lifecycle-platform-v0.md) | accepted | Desktop app/revision identity、single-instance lifecycle 与 platform evidence boundary |
| [ADR-0005](./ADR-0005-android-host-runtime-lifecycle-boundary-v0.md) | accepted | Android Intent/URI、JNI、Runtime、lifecycle 与 ABI evidence boundary |
| [ADR-0006](./ADR-0006-ecosystem-release-trust-boundary-v0.md) | accepted | role-separated production trust、untrusted registry 与 mobile-deferred split track |
| [ADR-0007](./ADR-0007-openjdk-style-modular-monorepo.md) | accepted | OpenJDK-style 单仓模块化、依赖边界与命令所有权 |
| [ADR-0008](./ADR-0008-production-registry-origin.md) | accepted | bounded read-only production registry origin、loopback default 与 operator deployment boundary |
| [ADR-0009](./ADR-0009-script-adapter-runner.md) | proposed | versioned Script adapter、独立 in-process runner 与 compiler/Runtime 进程边界 |
| [ADR-0010](./ADR-0010-single-store-structured-concurrency.md) | accepted-design | single-Store cooperative structured concurrency |
| [ADR-0011](./ADR-0011-ai-quality-budgets.md) | accepted | AI 工作流质量预算 v0（floor/target 两层，target 待 live-model 实证） |
| [ADR-0012](./ADR-0012-ai-quality-budgets-live-model.md) | accepted | AI 质量预算 live-model 实证与预算结论 |
| [ADR-0013](./ADR-0013-native-automation-host-platform-v0.md) | accepted | M16 Native Automation Host 平台适配 v0：Windows 优先、Win32 枚举（UIA 划线）、SendInput、有界动作原子性、适配器最小隔离 crate；2026-09-10 owner 接受，修正案 A1：v0 捕获走 GDI PrintWindow（离线锁定工具链无 WinRT 面），WGC 升级按后续修正案回归 |
| [ADR-0014](./ADR-0014-web-hosting-substrate-v0.md) | accepted | M15 Web 宿主形态 v0：JS canonical-ABI shim 承载编译组件内嵌核心模块（稳定浏览器默认不提供 Component Model），HTTP authority 按 RFC-0037 shim 侧执行且连接池声明为不可代表，M10 三元组降级如实声明，一载一 Store，限额降级声明化，DOM 控件树走 RFC-0042；2026-09-10 owner 接受 |
| [ADR-0015](./ADR-0015-compiler-bootstrap-closure-v0.md) | accepted | M22 编译器自举闭环：Rust seed `A`、两代自编译 `B/C` 字节一致，Rust verifier 永久 oracle，`.sapp` 信任链与预算证据固定 |
| [ADR-0016](./ADR-0016-selfhost-soa-compilation-unit-v0.md) | accepted | M22 SOA 前端与 compilation-unit 边界：共享 lowering 模块、显式 entry/module 角色、canonical LF 身份与 fail-closed 对齐约束 |
| [ADR-0017](./ADR-0017-selfhost-data-model-architecture-v0.md) | accepted (Option A; STEP-0269 owner direction, synchronized STEP-0279) | M22 自举数据模型架构 R0 决议：records RFC 先行，SOA 不变式在 re-baseline 前持续强制；Option B 仅为 revisit fallback |
| [ADR-0018](./ADR-0018-native-renderer-fluent-subset-v0.md) | **accepted**（owner directive 2026-09-30 STEP-0323；2026-11-29 owner 复裁确认，两线登记不一致已收口） | M24 原生 renderer 架构：Direct2D+DirectWrite 自绘 Fluent token 子集（非 WinUI3/XAML 运行时），最小隔离 adapter crate 承载平台 unsafe，帧=UI 状态纯函数，UI 能力 default-deny 且不含 capture/input/剪贴板 |
| [ADR-0019](./ADR-0019-rust-compiled-package-core-production-v0.md) | accepted（2026-09-30，STEP-0330） | Rust 编译的纯计算包核心（digest-pinned `wasm32-unknown-unknown` core module，零 import 纯函数边界，服务 `image-codec` / `image-match` / `image-grid` / `image-contour`） |
| [ADR-0020](./ADR-0020-prism-v1-token-set.md) | **accepted by tower sign-off**（delegated from owner 2026-12-14 direction, pending owner ratification；取代 ADR-0018 §2 令牌表） | M24 Prism v1 令牌集：取代 fluent-subset-v0，色板/字阶/几何变更、重冻结授权与证据主机规则（渲染器架构、绘制栈、确定性合同、授权模型仍归 ADR-0018 §1/§3/§4） |
| [ADR-0021](./ADR-0021-harness-host-isolation-process-containment-v0.md) | **accepted（owner 2026-12-15「两套都接受」；M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结）** | M27 Harness-AI host 隔离与进程组/Job Object 包含 v0：T1–T7 威胁模型（symlink 逃逸、命令注入、参数走私、env/secret 泄漏、孤儿进程、fork bomb、ReDoS），D1–D8 冻结决策（无 shell 能力、alias+digest pin 白名单、字面 argv、显式 env 白名单、per-child 嵌套 Job/进程组包含、目录 no-follow、线性时间 regex、先检后分配） |

| [ADR-0022](./ADR-0022-interactive-window-presentation-motion-engine-v0.md) | **accepted（owner 2026-12-15「两套都接受」；M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结）** | M28 交互式窗口呈现与可开关动效引擎 v0：呈现层动画时钟隔离、`SPI_GETCLIENTAREAANIMATION` 降级、交互/无头窗口可见性开关（含 `.sapp` 双击经 sico-desktop-host）、离线帧保持 `(tree, size, tokens)` 纯函数零时钟；配对 RFC-0064/RFC-0065 |

下一可用编号：`ADR-0023`。

创建时使用 [`ADR template`](../templates/ADR.md)，并在本页登记状态和替代关系。
