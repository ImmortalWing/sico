> [English](./README.en.md) · [中文](./README.md)

# Sico 开发者指南

[开发手册](./docs/development/README.md) · [优化与验收](./docs/development/ENGINEERING.md) · [自举路线审计](./docs/development/BOOTSTRAP.md) · [用户手册](./docs/user-guide/README.md)

开发请使用 dev。main 提供用户入口，archive/development-history 保留历史过程。下文介绍可用功能与构建方式。

<p align="center">
  <img src="./assets/brand/woodpecker/app-icon.png" alt="Sico" width="140" />
</p>

<p align="center">Sico（Simple Coding）是一门面向 AI 理解、生成、检查和修复代码的编程语言。</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-0.1.0-07162f" alt="version 0.1.0" />
  <img src="https://img.shields.io/badge/rust-1.100.0-21dce5" alt="Rust 1.100.0" />
  <img src="https://img.shields.io/badge/license-BSD--3--Clause-ffb547" alt="license BSD-3-Clause" />
  <img src="https://img.shields.io/badge/platform-Windows_x86__64_%7C_Linux_x64-16bfcb" alt="Windows x86_64 | Linux x64" />
</p>

| 状态 | 内容 |
|---|---|
| 当前开发版本 | `0.1.0` |
| 已归档版本 | `v0.0.1` |
| runtime-verified 平台 | Windows x86_64 与 Linux x64+ Wasmtime 46.0.1 |
| 尚未完成运行时验证 | Android、HarmonyOS/OpenHarmony 与 Linux Desktop Host |

> Linux runner 已验证不代表 Linux Desktop Host 存在。

`main` 采用类似 OpenJDK 的模块化单仓库：语言编译器、应用 Runtime 和平台 Host 同仓开发，但具有独立依赖边界、命令和发布物。

需要复现 `v0.0.1` 的原始开发流程时，请检出标签 `v0.0.1` 或分支 `archive-v0.0.1-history`。以下文档描述当前 `main`。

## 快速开始

普通用户从 Release 下载 `sico-init-v<VERSION>-x86_64-pc-windows-gnu.exe`，双击即可完成安装和用户 PATH 配置，不需要管理员权限或 Rust/Cargo。安装完成后重新打开终端：

```powershell
sico --version
```

SDK ZIP 内仍保留 `install-windows.cmd/.ps1`，供自动化、机器级安装和卸载使用。详见[安装与构建](./docs/user-guide/INSTALLATION.md)。

从源码开发时，安装 Git、Rust `1.100.0` 与 PowerShell，然后在仓库根目录执行：

```powershell
cargo build --locked --release -p sico-cli -p sico-app-cli
$env:SICO_WASMTIME = & .\tools\ensure-wasmtime.ps1
$env:PATH = "$PWD\target\release;$env:PATH"
```

创建 `hello.sico`：

```sico
function main() returns Int:
  return 40 + 2
end function
```

开发时可以用一个命令完成临时编译、打包和运行：

```powershell
sico-app dev .\hello.sico
```

命令使用显式的本地 unsigned development trust，运行结束后删除临时 Component 和 `.sapp`；它直接调用独立 `sico` 编译器，不改变 `sico`、`sico-app` 和 Runtime 的模块边界。

在独立窗口中运行且希望查看结果后再关闭时使用：

```powershell
.\tools\sico-dev.ps1 .\hello.sico -Pause
```

显式完成编译、打包、检查和运行：

```powershell
sico check hello.sico
sico format --check hello.sico
sico build -o hello.component.wasm hello.sico
sico-app pack --app-id dev.example.hello --app-version 0.0.2 -o hello.sapp hello.component.wasm
sico-app inspect --json hello.sapp
sico-app run --allow-unsigned-dev hello.sapp
```

预期运行结果：

```text
42
```

`--allow-unsigned-dev` 只适用于自己构建且来源可信的本地开发包。

## 命令所有权

| 命令 | 职责 |
|---|---|
| `sico check` | 检查语法与静态语义 |
| `sico format` | 输出、检查或写入规范格式 |
| `sico outline` | 输出顶层声明 |
| `sico build` | 把源码编译为 WebAssembly Component |
| `sico-app pack` | 把 Component 打包并可选签名为 `.sapp` |
| `sico-app inspect` | 验证并检查 `.sapp`，不执行 |
| `sico-app run` | 通过 trust/capability gate 运行 `.sapp` |
| `sico-app dev` | 通过独立编译器和相同 trust/Runtime gate 一命令运行本地源码 |
| `sico-desktop-host` | 安装、打开和管理桌面应用生命周期 |
| `sico-registry` | 只读提供已经签名的 registry transport tree（operator 工具） |

`sico` 不依赖 Runtime 或 Host；`sico-app` 不隐式编译源码。这个显式边界可避免把语言检查、应用信任和平台权限混成一个操作。

## 详细手册

- [用户手册索引](./docs/user-guide/README.md)
- [安装与构建](./docs/user-guide/INSTALLATION.md)
- [五分钟入门](./docs/user-guide/GETTING-STARTED.md)
- [语言基础与可运行子集](./docs/user-guide/LANGUAGE-BASICS.md)
- [CLI 参数](./docs/user-guide/CLI.md)
- [编译、打包与运行](./docs/user-guide/BUILD-RUN.md)
- [包、签名与信任](./docs/user-guide/PACKAGES-AND-TRUST.md)
- [编辑器与 LSP](./docs/user-guide/EDITOR.md)
- [AI 工具](./docs/user-guide/AI-TOOLS.md)
- [故障排查](./docs/user-guide/TROUBLESHOOTING.md)
- [限制与平台状态](./docs/user-guide/LIMITATIONS.md)

## 常用名词解释

术语本身保留英文（它们是稳定的公开标识符），解释用简短中文。

### 产品概念

- **Sico** — Simple Coding，一门面向 AI 理解、生成、检查和修复代码的编程语言。
- **Component**（组件）— WebAssembly Component 模型的可运行单元，Sico 的编译产物。
- **WIT** — WebAssembly Interface Types，定义组件接口的语言。
- **`.sapp`** — Sico 应用包：打包后的可运行应用，含 Component、签名与元数据。
- **Runtime** — 执行 Component 的运行时，管理 Store 生命周期、限额、调度与取消。
- **Host**（宿主）— 提供外部能力（存储、HTTP、UI、输入等）的进程侧；授权显式、最小权限、默认拒绝。
- **`sico` / `sico-app`** — 编译器命令 / 应用打包与执行命令，二者模块边界不同。
- **授权（capability）** — 外部效应的显式授权；标准库 helper 只能收窄或组合，不可放宽绕过底层 provider。

使用限制与发布状态见[支持范围](./docs/STATUS.md)。参与编译器或运行时开发请使用 `dev` 分支。
