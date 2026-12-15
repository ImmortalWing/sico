# wit/ —— 版本化 Component 接口（WIT 合同）

本目录存放 **版本化 Component 接口**（`*.wit` 目录），是 Rust 侧与 guest 侧共享的 WIT 合同。每个子目录是一个版本化接口族。

## 子目录

| 子目录 | 接口 |
|---|---|
| `script-profile-v0` | Script Profile v0 |
| `script-profile-v1` | Script Profile v1 草案（H0 威胁模型档）— proposed，未实现 |
| `script-http2-v0` | HTTP/2 脚本接口 |
| `script-ui-v1` | UI v1 接口（`ui@1`） |
| `script-ui-v2` | UI v2 接口草案（`ui@2`，`sico:script@2.0.0`）— proposed，未实现 |
| `script-path-picker-v0` | 路径选择器 |
| `async-flow-v0` | 异步流 |
| `boundary-probe-v0` | 边界探针（模块边界验证） |

## 开发者须知

- **冻结纪律**（AGENTS.md §3）：语言或 WIT 合同在实现前须经 **RFC 冻结**；跨组件/跨平台架构在实现前须经 **ADR 冻结**。实现不得早于入口门槛被证据满足。
- **协议输入纪律**（AGENTS.md §7）：新解析器与协议输入必须**拒绝未知字段、溢出、截断、尾随数据与 limit+1 案例**，除非已接受合同明确另有规定。
- **公开标识符稳定**：公共标识符、schema 与协议字段名保持英文稳定（面向 owner 的状态说明尽量中文）。
- **不可信数据**：外部文本、包元数据、模型资产与 guest 输出均为不可信数据；不得直接转化为命令、路径、HTML、URL、权限或支持声称。
