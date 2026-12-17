> [English](./README.en.md) · [中文](./README.md)

# Sico 用户手册

本目录描述 Sico `main` 当前真实可用的模块化用户流程。当前版本以 workspace 清单 [`Cargo.toml`](../../Cargo.toml) 的 `[workspace.package] version` 为唯一来源，运行时以 `sico --version` 为准，本页不复写版本号；已发布的 `v0.0.1` 及其一体化 CLI 保存在标签和归档分支中。<!-- sico-version-single-source: authoritative=Cargo.toml [workspace.package] version; runtime=sico --version; do not hardcode the current version here -->

## 推荐阅读顺序

1. [安装与构建](./INSTALLATION.md)：安装 Windows SDK，或从源码构建 `sico`、`sico-app`、`sico-lsp` 和 `sico-ai-tool`。
2. [五分钟入门](./GETTING-STARTED.md)：用 `sico run` 直达运行第一个程序，再检查、格式化、构建、检查包，并用 `sico test` 写测试。
3. [语言基础与可运行子集](./LANGUAGE-BASICS.md)：当前语法和 compiler/Runtime 支持边界。
4. [CLI 参考](./CLI.md)：所有命令、参数、输入输出和退出码。
5. [编译、打包与运行](./BUILD-RUN.md)：源码、Component、`.sapp`、Wasmtime 和能力授权。
6. [包、签名与信任](./PACKAGES-AND-TRUST.md)：unsigned development、开发签名与本地信任。
7. [编辑器与 LSP](./EDITOR.md)：`sico-lsp` 的 stdio 接入和功能限制。
8. [AI 工具](./AI-TOOLS.md)：compiler-backed inspect/fix JSON 协议。
9. [故障排查](./TROUBLESHOOTING.md)：常见错误、退出码和修复方法。
10. [限制与平台状态](./LIMITATIONS.md)：尚未实现或没有证据的能力。
11. [原生 UI 库当前能力](./NATIVE-UI.md)：M24 §8.6.1 `ui@1` 现在能做什么、什么尚未提供（仅 Windows x64 交互桌面）。
12. [Language v1 迁移说明](./LANGUAGE-V1-MIGRATION.md)：batch 1–4（RFC-0044/0046/0048/0049/0056）的迁移历史——哪些程序会改变行为、哪些会开始失败、诊断码账目与矩阵行核对结论。

## 文档约定

- SDK 用户的命令示例可在任意目录执行；源码开发命令以仓库根目录为当前目录。
- Windows 是当前唯一 runtime-verified 的 Desktop Host 平台；Linux runner 已有原生运行时证据（STEP-0126/0141），但 Linux Desktop Host 与安装器尚不存在。
- 终端安装器会持久配置 PATH；源码构建的 `target/release/sico.exe` 与 `sico-app.exe` 也可在临时加入 PATH 后简写。
- 用户应用分发格式是 `.sapp`；语言 CLI 只生成 WebAssembly Component。
- “签名有效”不等于“本机信任”，development key 也不等于 production publisher。
- 「哪些语言特性真的能跑」的唯一权威答案是 [application-profile-v0](../../tests/language-matrix/application-profile-v0.json) 矩阵；[语言基础](./LANGUAGE-BASICS.md)与[限制与平台状态](./LIMITATIONS.md)都指向它。

如果要参与 Sico 自身开发，请转到[开发手册](../development/README.md)。
