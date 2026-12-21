> [English](./TROUBLESHOOTING.en.md) · [中文](./TROUBLESHOOTING.md)

# 故障排查

## 找不到 `sico` 或 `sico-app`

如果使用 Windows SDK 安装器，请关闭并重新打开终端，然后检查持久 PATH：

```powershell
[Environment]::GetEnvironmentVariable('Path', 'User') -split ';' |
  Where-Object { $_ -like '*\Programs\Sico\bin' }
Test-Path "$env:LOCALAPPDATA\Programs\Sico\bin\sico.exe"
```

没有结果时，回到 SDK 解压目录重新运行 `.\install-windows.cmd`。

从源码开发时执行：

```powershell
cargo build --locked --release -p sico-cli -p sico-app-cli
.\target\release\sico.exe --version
.\target\release\sico-app.exe --version
```

或把 `target/release` 加入当前会话 `PATH`。

## Runtime 找不到

错误发生在 `sico-app run`：

```powershell
$env:SICO_WASMTIME = & .\tools\ensure-wasmtime.ps1
Test-Path $env:SICO_WASMTIME
```

也可以传 `--runtime <wasmtime.exe>`。

## `source contract error InvalidUtf8`

源码必须是 UTF-8（无 BOM），不能是 ANSI、UTF-16 或带 BOM 的 UTF-8。裸 CR 和禁止控制字符也会被拒绝。

## `refusing to overwrite`

`sico build` 和 `sico-app pack` 都拒绝覆盖已有产物。确认旧文件是否需要保留，再手工移动、删除或选择新输出路径。

## `entry function main() is missing`

当前可运行子集要求：

```sico
function main() returns Int:
  return 0
end function
```

## backend refusal

`sico check` 覆盖的语言范围比当前 codegen 更广。records/enum、Result 与一般函数调用现已可执行；仍会 typed 拒绝的代表性缺口：`sico.text.replace`（check 拒绝，E2031，STEP-0203 登记、STEP-0749 前移至 check）、checked-result ABI 缝（用户函数直接返回 `Result` 的 script-profile build 拒绝——先在调用点做 checked match）、一等 Task/Future/Stream 值、`try` 表达式（仅 check 阶段）、`List[record]`（E2031）。逐项清单参见[语言支持边界](./LANGUAGE-BASICS.md)与 `tests/language-matrix/application-profile-v0.json`。

## `-` 运算符被拒绝

二元 `-` 与一元 `-`（整数负字面量除外）在 check 阶段被 typed 拒绝（E2001 `TYPE_MISMATCH`，STEP-0752），build 通道以同一诊断拒绝，不再出现「check 通过、build 失败」的分歧。`return 5 - 3` 报 `expected I64.checked_sub or U64.checked_sub, found the - operator`；同宽 I64/U64 保留 RFC-0003 措辞 `expected I64.checked_sub, found unchecked -` / `expected U64.checked_sub, found unchecked -`。请改用 `I64.checked_sub` / `U64.checked_sub`；整数负字面量（`return -5`）仍可 check 与 build。

## package 要求 `--trusted-key`

```powershell
sico-app run --trusted-key trusted-public-key.hex app.sapp
```

自己构建的 unsigned development 包可显式使用 `--allow-unsigned-dev`。

## capability 被拒绝

```powershell
sico-app inspect --json app.sapp
```

`--grant` 只能授予已经请求的能力；storage 还需要 `--storage-root`。

## 旧文档中的源码缓存或 `--raw-component`

这些属于 `v0.0.1` 的一体化开发流程。当前 `main` 的正式子命令包括 `sico run`（Script 直达）以及 `sico build`、`sico-app pack`、`sico-app run`；除 `sico run`/`sico watch` 的 RFC-0029 编译缓存外，不提供隐式源码运行缓存。需要复现旧行为时检出 `v0.0.1` 或归档分支。

## Windows 错误 740

部分测试可执行文件名称可能触发 Windows installer-name heuristic。仓库验证脚本在需要时使用 `__COMPAT_LAYER=RunAsInvoker`；它不会提升权限。不要以管理员身份运行不可信 `.sapp`。

## 获取机器可读输出

```powershell
sico check --json app.sico
sico-app inspect --json app.sapp
```

自动化应使用退出码和 schema 字段，不应解析完整自然语言文本。
