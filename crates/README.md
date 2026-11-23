# crates/ —— Sico 编译器与应用工具链（Rust）

本目录是 Sico 语言工具链的 **Rust 实现**，属于根 Cargo workspace（`members` 见根 `Cargo.toml`；注意 `runner/` 是**独立 workspace**，不在本目录）。

## 架构分层

按 [AGENTS.md §4 架构边界](../AGENTS.md) 组织。改动时应遵守该边界：`sico` 拥有源码检查/格式化/大纲/编译，不拥有应用信任、Host 策略或平台实现；`sico-app` 拥有包/开发执行编排，不得静默重释源码语义。

### 1. 编译器前端（源码 → 语义）

| crate | 职责 |
|---|---|
| `sico-source` | 源码文本与字节区间边界 |
| `sico-lexer` | 无损词法分析 |
| `sico-syntax` | 无损语法树 + 类型化语法包装 |
| `sico-parser` | B 文法的容错解析器 |
| `sico-format` | 语法树规范格式化 |
| `sico-hir` | 无类型结构 HIR + 源码映射 |
| `sico-semantics` | 静态语义分析 |
| `sico-diagnostics` | 稳定的文本/JSON 诊断 |
| `sico-index` | 编译器产出的语义索引 + 查询引擎 |
| `sico-ir` | 类型化、确定性的 IR + 独立验证器 |
| `sico-codegen-wasm` | 确定性、已验证的 IR → Core WebAssembly 后端 |

### 2. 应用包 / Runtime 边界

| crate | 职责 |
|---|---|
| `sico-package` | 确定性 `.sapp` 包构建 + 严格验证器 |
| `sico-app-cli` | 应用打包与 Runtime 启动器（`sico-app`） |
| `sico-runtime` | 选定的 Runtime 进程边界（Component 执行） |
| `sico-ecosystem` | fail-closed 发布者、注册表、更新与依赖合同 |
| `sico-registry-server` | 注册表服务 |

### 3. Host provider（外部效应，显式最小权限）

| crate | 职责 |
|---|---|
| `sico-host-core` | Desktop Host 共享的安全安装/打开核心 |
| `sico-desktop-host` | 已验证 `.sapp` 应用的桌面入口 |
| `sico-mobile-host-core` | Android-neutral 类型化桥接（共享安全核心） |
| `sico-http-provider` | 安全 HTTP Host provider：rustls 传输、端点权威、DNS 策略、流式、密钥（M12） |
| `sico-automation-host` | 原生自动化 Host 能力核心 + 合成表面（M16） |
| `sico-automation-fixture` | M16 真实路径证据的确定性 Windows fixture 应用 |
| `sico-ui-renderer-d2d` | 原生 UI 库的 Fluent 子集 Direct2D 渲染器适配（M24 / ADR-0018） |

### 4. 工具与协议

| crate | 职责 |
|---|---|
| `sico-cli` | 工具链命令行集成边界（`sico`） |
| `sico-language-server` | 有界 LSP 与编辑器工作流适配 |
| `sico-mcp-server` | MCP stdio 服务（暴露冻结的 `sico.ai-tool.v0` 操作） |
| `sico-tooling-protocol` | 编辑器与 AI 工具的共享有界执行计划协议 |
| `sico-ai-tools` | Sico AI 工具的有界结构化检查/修复验证协议 |
| `sico-observability` | 版本化有界可观测与调试工件合同 |

## 开发者须知

- **确定性**：编译器产物（IR、Component、格式化输出）必须是确定性的、有界的数据结构；序列化形式保持稳定（AGENTS.md §7）。
- **模块边界**：编译器 crate 可发射类型化 IR、Component、绑定与调试身份；**不得**依赖 runner、TLS、DNS、凭据、DAP 或平台适配器。原生 FFI 只属于最小的隔离 adapter/provider crate；编译器与共享安全核心**不得**含平台特定 unsafe 代码。
- **`sico` vs `sico-app`**：`sico` 拥有检查/格式化/大纲/编译；`sico-app` 拥有包与开发执行编排。二者命令与模块边界不同（见 `sico-cli`、`sico-app-cli`）。
- **Host provider 授权**：存储/HTTP/UI/采集/输入/模型加速等外部效应由 provider 拥有，授权显式、最小权限、版本化、**默认拒绝**；标准库 helper 只可收窄或组合授权，不可放宽或绕过底层 provider。
- **独立 workspace**：`runner/sico-runner/` 是独立 Cargo workspace（见 [`runner/README.md`](../runner/README.md)），根命令 `cargo fmt --all` 不覆盖它，需用 `--manifest-path` 单独跑（AGENTS.md §8）。
