# Sico 架构与边界

1. **语言与编译链（`sico` 根 workspace）**
   - 分层硬边界（由 `tools/validate-module-boundaries.ps1` 机械强制）：
     - `sico-lexer` → `sico-parser` → `sico-semantics` → `sico-ir` → `sico-codegen-wasm` → `sico-cli`（纯编译器核，禁止依赖 runtime / host / 平台 crate）。
     - `sico-package` / `sico-runtime` / `sico-app-cli` / `sico-desktop-host`（打包 `.sapp`、签名校验、Wasmtime 宿主运行与默认拒绝能力授权）。
     - `sico-ui-renderer-d2d`（唯一承载 Win32 / Direct2D / DirectWrite 平台 `unsafe` 的隔离渲染 crate）。
   - 单一版本真源：`Cargo.toml` `[workspace.package].version`（由 `tools/validate-v1-version-single-source.ps1` 强制）。
2. **脚本运行器（独立 workspace：`runner/sico-runner/`）**
   - 负责 Wasmtime Store 生命周期、fuel 限额、取消令牌、`ui@1` / `picker` / `fs` / `http` 能力授权与类型化错误折叠。
   - **单向基座边界**：`sico` 语言与 runner 基座完全独立自包含，不反向依赖外部 `Sico Prism` 仓库；`Sico Prism` 应用直接构建并运行在 `sico` 基座之上。

## 接口与兼容性

- [模块边界](./development/MODULE-BOUNDARIES.md)定义允许的依赖方向。
- [RFC](./rfc/README.md)定义语言与协议接口，[ADR](./adr/README.md)说明架构决定。参照各项的接受状态。
- [支持范围](./STATUS.md)区分已验证能力和限制。平台测试与手编组件不能代替真源码运行。
