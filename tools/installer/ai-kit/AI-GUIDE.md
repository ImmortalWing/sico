# Sico AI 开发指南（随安装包分发）

本指南面向 **AI 编程助手**与**开发者**，提供在安装 Sico SDK 后即可直接照用的语言铁律、命令速查、最小可运行模板、避坑清单和 MCP 接入配置。

> 安装路径默认：`{app}`（如 `%LOCALAPPDATA%\Programs\Sico`）。命令行工具位于 `{app}\bin`，运行时位于 `{app}\runtime\wasmtime.exe`，离线文档位于 `{app}\docs`，本指南与可安装 Skill 位于 `{app}\ai`。

---

## 1. 核心定位与安全铁律

- **强类型 + 确定性**：Sico 编译为 WebAssembly Component（`.wasm`）与签名应用包（`.sapp`），同样输入产生逐字节一致的输出。
- **默认拒绝权限**：没有显式 CLI 授权参数时，文件系统、网络、环境变量、子进程、原生 UI 全部失败关闭（fail-closed，常见拒绝退出码 `121` / `122`）。
- **禁止隐式 shell**：`sico.process.run` 仅接受显式白名单别名和 `argv` 列表，**不支持** `cmd /c` / `powershell -Command` / `sh -c`。
- **完整验证闭环**：`sico check` 通过 ≠ `sico build` 或 `sico run` 通过。交付代码前必须依次运行：`sico check` → `sico format` → `sico build --profile script-v0` → `sico run` / `sico-runner`。

---

## 2. 安装后可用工具速查

| 命令 | 用途 | 常用写法 |
|---|---|---|
| `sico check` | 词法、语法、静态语义检查 | `sico check main.sico` |
| `sico format` | 规范化格式化 | `sico format --write main.sico` |
| `sico build` | 编译为 Wasm Component | `sico build --profile script-v0 -o main.wasm main.sico` |
| `sico run` | 编译（带缓存）并调用同级 `sico-runner.exe` 执行 | `"" \| sico run main.sico` |
| `sico run --profile harness` | Harness 预设 + `--json` 结构化摘要输出 | `"" \| sico run --profile harness --json --fs-read-root . main.sico` |
| `sico explain` | 查看诊断码修复建议 | `sico explain E1001` |
| `sico-runner` | 直接运行 `.wasm`（支持 UI/Harness 全量授权标志） | `"" \| sico-runner --grant-ui --show-window --theme cobalt-glass app.wasm` |
| `sico-app` | `.sapp` 应用包打包、验签检查与运行 | `sico-app pack --script --app-id dev.demo.app --app-version 0.1.0 --dev-sign app.wasm -o app.sapp` |
| `sico-lsp` | LSP 语言服务器（支持补全、悬停、跳转、格式化、`actionHint` 诊断） | 由编辑器通过 stdio 启动 |
| `sico-mcp-server` | MCP stdio 服务器（暴露 6 个工具） | 由 AI 客户端通过 stdio 启动 |
| `sico-ai-tool` | 单次 JSON 静态检查/修复验证工具 | `Get-Content req.json -Raw \| sico-ai-tool` |
| `sico-desktop-launcher` | 无黑框双击启动 `.sapp` | 已关联 `.sapp` 文件双击 |

> **PowerShell 非交互提示**：`sico-runner` 启动后会读取 stdin 到 EOF，自动化/AI 调用时请始终传入空输入（如 `"" | sico run main.sico` 或 `cmd /c "sico run main.sico < NUL"`），否则进程会等待键盘输入。

---

## 3. 三个最小可运行模板

### 3.1 CLI / Script（`script-v0`）

```sico
record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record

record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record

enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum

record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match I64.checked_add(I64.literal(1), I64.literal(2)):
    case ok(sum):
      return ok(ScriptOutput(stdout: sico.text.encode(sico.i64.to_text(sum)), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(_):
      return error(ScriptError(code: ScriptErrorCode.DomainError, message: "overflow"))
  end match
end function
```

运行：
```powershell
"" | sico run hello.sico
# 输出: 3
```

### 3.2 Harness 脚本（显式授权读取目录/执行白名单命令）

运行带权限的脚本时必须显式传入对应授权旗标：

```powershell
# 只读目录授权
"" | sico run --profile harness --json --fs-read-root . audit.sico

# 子进程与环境变量（通过 sico-runner 精确放行）
"" | sico-runner --json --fs-read-root . --fs-write-root . `
  --allow-exec git=C:\Program Files\Git\cmd\git.exe `
  --allow-env PATH --allow-env SystemRoot `
  harness.wasm
```

常用授权旗标：
- `--fs-read-root <DIR>` / `--fs-write-root <DIR>`（可重复）
- `--allow-net <HOST:PORT>`（精确端点）
- `--allow-env <KEY>`（可重复，默认不继承任何环境变量）
- `--allow-exec <ALIAS>=<PATH>`（可选 `--exec-sha256 <ALIAS> <HEX>`）
- `--timeout-ms <MS>`（运行总超时上限） / `--fuel <N>`（燃料预算）

### 3.3 原生 Direct2D UI 应用（`ui@2.0.0`）

Sico 原生 UI 直接通过 Win32 + Direct2D 渲染（零 Electron / 零 WebView2）。使用 `sico-runner` 弹出可见窗口：

```powershell
"" | sico-runner --grant-ui --show-window --fuel 100000000000 --theme cobalt-glass app.wasm
```

可选 `--theme`（6 套 `prism-v2` 主题，使用免费可商用 `Noto Sans SC` + `Cascadia Mono` 字体）：
- 冷蓝（主推）：`cobalt-mica`（云母纸感）、`cobalt-prism`（光学棱镜）、`cobalt-glass`（16px 柔和磨玻璃）
- 暖石：`terracotta-mica`、`terracotta-prism`、`terracotta-glass`
- 冻结基线：`v1` / `prism-v1.1`

---

## 4. 高频避坑清单（AI 写代码必读）

1. **禁止未检查 `+`**：数值运算必须用 `I64.checked_add` / `I64.checked_sub` / `I64.checked_mul` / `I64.checked_div`（或 `U64.*`）；`+` 对数值报错 `E2001`，对 `Text` 无法下层，必须使用 `sico.text.concat(a, b)`。
2. **字面量需要显式类型**：使用 `I64.literal(0)`、`U64.literal(1)`，不要写裸整数期望隐式转型。
3. **避免嵌套 `if/else` 与 `else` 内 `let`**：`script-v0` 下层器更喜欢顺序 `if` 分支；`let` 放在外层或分支前。
4. **用户函数返回简单类型**：用户自定义函数不要直接返回 record / enum / `Option`，请返回 `Text` / `I64` / `U64` / `Bool` / `Bytes` 或 `Result[ScriptOutput, ScriptError]`。
5. **`for` 循环变量出域报错 `E2029`**：`for item in list:` 的 `item` 仅在循环体内有效；需要带出结果时，在循环前声明 `let` 变量并用 `set` 更新。
6. **无正则引擎与无异常**：文本匹配用 `sico.text.starts_with` / `find_from` / `substring`（或消费 `regex-lite` 包）；错误一律走 `Result` + `match`。
7. **遇到诊断码先查 `sico explain`**：如 `sico explain E1001`、`sico explain E2027`；`sico-lsp` 也会在诊断的 `data.actionHint` 返回同样提示。

---

## 5. MCP 接入配置（`sico-mcp-server`）

`sico-mcp-server` 通过 stdio 暴露 **6 个工具**：
`inspect`、`validate_fix`、`plan_execution`、`summarize_execution`、`harness_check`、`harness_run`。

- `harness_check`：仅做语法与静态语义检查，不执行代码。
- `harness_run`：显式授权运行（缺 `grants` 一律返回 `harness_grant_missing`），传 `dry_run: true` 仅编译不执行。

通用 MCP 客户端配置示例（安装后 `sico-mcp-server` 已在 `PATH`）：

```json
{
  "mcpServers": {
    "sico": {
      "command": "sico-mcp-server",
      "args": []
    }
  }
}
```
