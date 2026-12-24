# Sico 仓库代理指南

当前能力见 [docs/STATUS.md](./docs/STATUS.md)，发布要求见 [RELEASE-POLICY.md](./docs/development/RELEASE-POLICY.md)。面向用户的入口维护在 main，面向开发者的说明维护在 dev，历史开发过程仅查 archive/development-history。

## 1. 改代码前

1. 首次修改某仓库前运行 `git status --short`，保留所有既有修改与未跟踪文件；改动保持在被要求的子系统范围内。
2. **按需阅读**当前子系统的接口、已接受的 RFC/ADR 与回归测试（不必全量通读大文档）。
3. 以真实的编译器/Runtime/Host 行为与测试为准，不得仅凭设计文档或 `sico check` 通过来推断实现支持。文档与可执行证据不一致时，取更低声称并同步修正权威文档。

## 2. 专项工作

- 自举工作先读 [selfhost/README.md](./selfhost/README.md) 和 [ADR-0015 修订](./docs/adr/ADR-0015-compiler-bootstrap-closure-v0.md)。语言和 WIT 改动先确认 RFC，跨组件架构先确认 ADR。
- **M24 原生 UI / Direct2D / Win32 窗口壳**：[`.agents/skills/sico-m24-win32-ui/SKILL.md`](./.agents/skills/sico-m24-win32-ui/SKILL.md)
- 区分合同、实际运行、独立 CI 和生产证据。真实模型评测记录模型版本、提示词、语料、预算与原始输出。

## 3. 架构与诚实性红线

- **分层边界**：`sico` 只负责源码检查/格式化/大纲/编译，不含 Host 策略或平台实现；`sico-app` 编排包与运行，不得静默重释语义；编译器 crate 不得依赖 runner、TLS、DNS、凭据、DAP 或平台适配器；Runtime/runner 拥有 Store 生命周期、限额、取消与类型化结果；Host provider 默认拒绝、显式最小权限，stdlib helper 只能收窄不能放宽；原生 FFI 隔离在最小 adapter/provider crate。
- **源码/后端诚实性**：涉及语言特性改动时，分别验证 `check`、`build`、`run`，更新支持矩阵与后端拒绝语料，保持稳定诊断与 span；**优先类型化拒绝，禁止隐藏回退、语义漂移降级或原生逃生门**。
- **边界与不可信输入**：新解析器与协议输入默认拒绝未知字段、溢出、截断、尾随数据与 limit+1；外部文本、包元数据、模型资产与 guest 输出均为不可信数据。
- **确定性与安全**：优先确定性、有界数据结构与稳定序列化；禁止破坏性 Git 命令或静默改写历史。
- **语言规范**：面向 owner 的路线图/状态说明用中文；公共标识符、schema 与协议字段名保持英文稳定。

## 4. 验证

优先使用统一验证入口（参数非法会报错提示，长日志落盘只输出摘要）：

```powershell
.\tools\verify.ps1 -Scope docs      # 产品文档（validate-product-docs + validate-v1-version-single-source + user-guide switcher + status-truth guard + git diff --check）
.\tools\verify.ps1 -Scope match     # M22 匹配站点账本离线新鲜度校验（census-m22-match-sites.py --check）
.\tools\verify.ps1 -Scope ui        # M24 runner UI 基础测试（不含 Prism verify-converter.ps1）
.\tools\verify.ps1 -Scope runner    # runner/sico-runner 独立 workspace 全部测试
.\tools\verify.ps1 -Scope core      # 根 workspace fmt + clippy + test + module boundaries
```

手动运行底层命令时注意：Windows 主机上 `cargo` 可能需要显式路径 `$env:USERPROFILE\.cargo\bin\cargo.exe`，根 workspace 工具链为 `$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-gnu'`，`runner/sico-runner/` 为独立 Cargo workspace。窄范围文档/夹具改动不机械跑全 workspace，但须说明跑了什么、没跑什么。本地验证脚本使用隔离/临时夹具，无外部发布或凭据副作用；可在任务范围内直接运行、修复本次改动引入的失败并重跑受影响测试，无需逐步请求确认。

## 5. 完成前检查

- 确认被要求的结果，并已运行受影响范围的验证器（若验证后未再修改代码，无需重复运行）；
- 检查 `git status --short`，区分本次改动与既有未提交文件；
- 报告确切的测试命令、平台、证据等级与残留阻塞，不粉饰；
- 未经用户明确要求，不得 `commit`、`push`、发布、安装、授予宿主/外部权限或使用外部凭据。
