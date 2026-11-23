# tests/ —— Sico 测试与验证证据

本目录是工具链的**端到端、安全、平台与性能测试**（AGENTS.md §6）。按领域分子目录，每个子目录对应一类验证证据。

## 子目录

| 子目录 | 覆盖 |
|---|---|
| `lexical/` | 词法分析 |
| `parser/` | 语法解析 |
| `formatter/` | 规范格式化 |
| `hir/` | 无类型 HIR |
| `ir/` | 类型化 IR 与验证器 |
| `diagnostics/` | 稳定诊断（文本/JSON、span） |
| `cli/` | `sico` 命令行 |
| `packages/` | `.sapp` 包 |
| `ecosystem/` | 发布者/注册表/更新/依赖 |
| `tooling/` | LSP / MCP / AI 工具 |
| `end-to-end/` | 端到端脚本执行 |
| `wasm/` | Core WebAssembly 后端 |
| `architecture/` | 模块边界（`validate-module-boundaries`） |
| `platform/` | 平台支持与拒绝矩阵 |
| `language-matrix/` | 语言特性机器支持矩阵 |
| `performance/` | 性能证据（含带日期的历史工件） |
| `desktop-host/` | Desktop Host |
| `android-host/` | Android Host |
| `sico-tests/` | 共享测试支撑 |

## 证据标签纪律（AGENTS.md §3）

证据等级标签**不可互换**，每条证据只能属于一类：

- `internal-fixture`：仓库内部夹具
- `clean-room-consumer`：净室消费方（独立于 `examples/`）
- `external-pilot`：外部试点（不等于外部采用）
- `production`：生产证据

## 开发者须知

- **性能工件是带日期的历史测量**（如 `performance/m1-frontend-windows-release.json`）：校验器断言其**内部自洽**（如 `canonical + mutations == files`），不要求等于当前语料——语料会重冻结，历史工件不随当前语料漂移（STEP-0584 起口径）。
- **环境敏感断言**：部分预算/时限断言对主机负载敏感（如 2 GiB guest 实例的预算线），以独立 CI 为权威裁决，不在本机噪声上反复基线化（STEP-0499 口径）。
- **测试与校验器关系**：`tools/validate-*.ps1` 校验器常引用本目录语料或 `docs/STATUS.md` 标记；改动语料计数需先实测再改断言，保持 fail-closed（STEP-0594）。
