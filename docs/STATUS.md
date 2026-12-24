# Sico 支持范围

当前版本以 [Cargo.toml](../Cargo.toml) 为准。v1.0 尚未发布。下表区分命令行、桌面与正式分发的支持范围。

| 能力 | 支持状态 | 限制 |
|---|---|---|
| 源码检查与构建 | 可用 | 语义检查、Wasm 生成与实际运行分别验证。见[语言限制](./user-guide/LIMITATIONS.md)。 |
| 命令行运行 | Windows x64、Linux x64 | 独立 runner 负责资源限额、取消与权限。 |
| 桌面宿主 | Windows x64 | 基于 Win32、Direct2D 与 DirectWrite。Linux 命令行支持不包含桌面宿主。 |
| 移动平台与 macOS | 未交付完整桌面或移动产品 | 不将契约或构建结果视为运行支持。 |
| M24 原生 UI 机制 | NO-GO overall | 基础机制支持 ui@1.1，独立 CI 证据仍待补充。 |
| ui@2.0.0 | 实验性扩展 | 桌面新增接口与 WIT 尚未完全对齐。显式剪贴板 API 默认拒绝，快捷键授权路径待统一。 |
| 数据包 | csv-io、dataframe、ndarray | 整数运算受限额约束，Float64 统计未开放。 |
| AI 工具 | CLI、MCP 与离线评测 | 离线测试不能代表真实模型表现。 |
| M22 自举 | NO-GO，维护态 | Rust 可构建种子。匹配账本 549 站 / 136 组。9 个单文件探针中 3 个 IR 逐字节一致，6 个按预期拒绝。尚无[自编译固定点](../selfhost/README.md)证据。 |
| M25 发布 | NO-GO | 正式候选仍需干净提交、Windows Sandbox 安装与升级卸载验证及 Authenticode 签名证据。 |

[用户手册](./user-guide/README.md) · [平台说明](./platforms/README.md) · [发布要求](./development/RELEASE-POLICY.md)
