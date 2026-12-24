# 工具脚本索引

本目录同时保存用户入口、开发工具、发布编排和历史验证脚本。请从下表选择稳定入口，不要把 `validate-step-*` 或内部打包器当作用户命令。

## 用户安装与更新

| 入口 | 用途 | 直接使用 |
|---|---|---|
| Release 中的 `sico-init-*.exe` | 双击安装或更新 Windows 用户级 SDK | 是，普通用户首选 |
| `install-windows.cmd` | 从已解压 SDK 安装或更新 | 是，终端简写入口 |
| `install-windows.ps1` | 安装实现、机器级安装和卸载 | 是，高级入口 |

安装和更新使用同一套收敛逻辑：重复运行新版 EXE 或新版 SDK 中的 `install-windows.cmd`，会先验证新工具，再替换受 Sico 安装标记管理的目录，并去重 PATH。当前没有后台自动更新服务。

## 日常开发

| 入口 | 用途 |
|---|---|
| `sico-dev.ps1` | 一条命令完成源码编译、打包和本地运行 |
| `ensure-wasmtime.ps1` | 定位或准备仓库锁定的 Wasmtime |

已安装 SDK 优先直接使用 `sico-app dev <SOURCE.sico>`；`sico-dev.ps1` 保留暂停窗口和旧脚本兼容。

## Registry origin 运维

```powershell
.\tools\package-registry-origin.ps1
```

该脚本构建、自检并打包独立的只读 registry origin。生产边界、TLS/edge 要求和证据限制见 [`deploy/registry-origin/README.md`](../deploy/registry-origin/README.md)。

## Windows 发布

公开发布只有一个入口：

```powershell
.\tools\release-windows.ps1
```

职责链如下：

```text
release-windows.ps1
  ├─ 质量门禁与模块边界
  ├─ 构建 compiler / app CLI / LSP / AI tool / registry origin
  ├─ 组装 compiler ZIP 与 SDK ZIP
  ├─ internal/package-windows-installer.ps1
  │    ├─ 把 SDK ZIP 封装为 sico-init EXE
  │    └─ 验证 EXE 安装、版本、PATH 与卸载
  ├─ package-registry-origin.ps1
  │    └─ 生成并自检独立 operator ZIP
  └─ 生成 SHA256SUMS / SBOM / manifest / Release Notes
```

`internal/package-windows-installer.ps1` 和 `internal/windows-installer-bootstrap.ps1` 是发布编排的内部步骤，不是普通用户安装命令。`package-windows-host.ps1` 只处理 Desktop Host 试验产物，不属于语言 SDK Release。

完整发布操作见[Windows 手动发布](../docs/development/RELEASING.md)。

## 验证、测量与 AI 评估

- `verify.ps1`：**统一日常验证入口**（`-Scope docs | match | ui | runner | core`，完整日志落盘 `target/verify-logs/`；五套核心 UI 测试不反向加载 Prism 转换器）；
- `check-status-truth.ps1`：里程碑状态真值守卫（`docs/STATUS.md` / `docs/ROADMAP.md` / `docs/plans/README.md` 的陈旧字符串与必需 STEP 断言）；已接入 `verify.ps1 -Scope docs`；
- `run-ci.ps1`：一键 CI（fmt / clippy / 构建 / 串行 runner 核心 / workspace 测试 / 其余 runner 套件 / 模块边界 / 注释纪律 / 规划合同 / 版本单一真源 / 跨主机矩阵 / 空白检查）；
- `validate-module-boundaries.ps1`：架构模块边界门禁；
- `validate-v1-version-single-source.ps1`：v1.0 版本号单一真源守卫；
- `validate-product-docs.ps1` / `validate-step-0131.ps1` / `validate-step-0156.ps1`：用户文档、应用矩阵与跨宿主 UI 语料校验；
- `validate-release-gate-contract.ps1`：v1.0 发布要求契约与当前有效决策登记的机械校验（ID 唯一、引用存在、supersession 闭合、发布门引用有效、状态词汇合法、`source.line` 范围与 id 升序）；已接入 `verify.ps1 -Scope docs`；
- `validate-release-manifest.ps1` / `test-release-manifest.ps1`：候选产物 manifest 的五 scope、工具链、日志摘要和候选身份校验及缺 scope 反向测试；完整候选由 `release-windows.ps1` 调用；
- `validate-selfhost-comment-discipline.py` / `census-m22-match-sites.py` / `census-m22-emitter-vocabulary.py` / `probe-m22-frontend-frontier.ps1`：M22 现役自举校验与账本工具；
- `prepare-ai-eval.ps1`、`test-ai-eval.ps1`、`score-ai-eval.ps1`、`validate-ai-eval.ps1`：AI 评估流水线；
- 历史一次性 `validate-step-*` / `validate-m*-exit` / 测量探针脚本已归档于 Git 分支 `archive-v0.0.2-history`。

新增脚本时应优先放入以上职责之一，并在本页登记；不要继续向 `release-windows.ps1` 内嵌独立安装器实现。
