# 语言与标准库下一阶段演进规划（AI-First 路线）

> - status: `planned`（2026-12-23 立项，**不占核心 `M` 编号、不预留 `STEP` 号**）
> - owner directive (2026-12-23): **Sico 面向 AI 理解、生成、检查与修复设计**，因此明确**不开发 VS Code / IDE 插件**，**不开发交互式 `sico new` 脚手架模板命令**；所有开发者/AI 入口聚焦确定性 CLI、结构化 `--json` 输出、MCP 工具协议与可安装的 AI Skill 知识包（`tools/installer/ai-kit/`）。
> - relation: 接续 M25 v1.0 发布候选收尾与 M28 原生 UI 扩展之后的核心语言与生态演进；与 `data-array-dataframe-ecosystem.md`（Phase D0–D4）协同推进；**不改变或延迟 M25 v1.0 发布门**，也不启动被暂缓的 M22 自举扩张。

## 1. 目标

在保持 Sico 核心铁律（强静态类型、显式错误与副作用、零隐式类型转换、确定性序列化、默认拒绝能力沙箱）的前提下，按 **AI 编程真实痛点** 补齐语言表达力、跨包数据结构 ABI、高频确定性标准库包和自动化分发校验链路，使 AI Agent 无需文本拼装 hacks 即可编写、测试并打包复杂的真实应用。

## 2. Entry gate

| # | 条件 | 当前状态 |
|---|---|---|
| 1 | M25 发布可复现性与双次 clean GNU build 基线已核实 | **已满足**（`2026-12-23` 双次 clean build 10/10 逐字节一致） |
| 2 | M28 原生 UI 扩展与桌面集成完成阶段验证 | **推进中**（见 `M28-native-ui-interaction-motion-controls.md`） |
| 3 | 每个涉及核心语法、类型系统或 WIT ABI 的阶段均须先冻结 accepted RFC（拒绝矩阵 + `limit+1` + 确定性合同） | **长期规则** |
| 4 | 不破坏已冻结的 `ui@1.0.0`、`ui@1.1.0`、`image-codec@1` 与 M25 发布门契约 | **长期约束** |

## 3. Architectural boundaries

1. **核心语言保持小而确定**：`Float64`、受限闭包、`for` 确定性遍历等语法特性只在 accepted RFC 后进入 `sico-lexer` / `sico-parser` / `sico-semantics` / `sico-ir` / `sico-codegen-wasm`；不新增隐式类型转换、隐式空值或隐式 I/O。
2. **标准库与加速优先包化**：编解码、日期时间、压缩、受限 KV/SQLite 与 HTTP 高级封装以版本化 `.sapp` 包形式交付，保持纯计算包零宿主权限，需 I/O 的包只能收窄既有宿主能力。
3. **AI-First 工具链边界**：所有新增 CLI 子命令均须提供稳定机器可读 `--json` 输出、稳定错误码与 `actionHint`；不引入面向人类手工编写的 IDE 扩展或交互式项目生成器。
4. **单向依赖**：`sico` 核心仓库绝不反向依赖 `Sico_Prism` 或外部试点应用；所有新能力先以仓库内隔离夹具验证，再由外部消费仓单向接入。

## 4. Phased work breakdown

### Phase L1：`Float64` 全链路代码生成与数值包解封

- **目标**：消除当前 `sico-codegen-wasm` 不发射 `Float64` 导致的科学计算、统计与图表坐标盲区。
- **范围**：
  - 打通 `sico-lexer` → `sico-parser` → `sico-semantics` → `sico-ir` → `sico-codegen-wasm` 的 `F64` 字面量、显式转换（`F64.from_i64`、`F64.to_i64_trunc`、`F64.to_text`、`F64.from_text`）及基础/ checked 运算。
  - **跨平台确定性约束**：执行算术结果规范化 NaN（canonical quiet NaN），拒绝无序并行归约，保证同输入字节跨 Windows / Linux 逐字节一致。
  - 解封 `packages/ndarray` 与 `packages/dataframe` 中的 `f64` dtype 与 `mean` / `std` / `var` / `min` / `max` 统计函数，并保留 `ndarray@1.0.0` / `dataframe@1.0.0` 兼容性（新面按版本升级或向后兼容扩展）。
- **验证门**：
  - `check` / `build` / `run` 三阶段覆盖 `F64` 正例、隐式 `I64↔F64` 拒绝、除以零/NaN/Infinity/溢出拒绝矩阵。
  - 与 Python NumPy / 标准库 oracle 逐项对账，显式标注 `abs-tol` / `ulp` 容差标签。

### Phase L2：结构化跨包 ABI 与 AI 友好语法人体工学

- **目标**：消除跨包接口只能传平坦标量/文本（`RFC-0039` E8017）导致的手工 `SND1` / `SDF1` 序列化样板代码，并降低 AI 生成循环/回调/容器代码的出错率。
- **范围**：
  - **结构化跨包 ABI RFC**：放宽 `RFC-0039` E8017 限制，在版本化 `.sapp` 组件边界支持有界 `record`、`enum`、`List[T]` 与 `Result[T, E]`（附预分配深度与字节上限 `limit+1` 类型化拒绝）。
  - **确定性集合遍历（`for`）**：经 RFC 冻结 `List` / `Map`（确定性键序）遍历语法，与 `while` 互补，杜绝手写下标越界。
  - **受限闭包与泛型容器人体工学**：探索非逃逸/值捕获闭包（用于 `map`/`filter`/`sort_by`）与更简洁的泛型参数推断，始终保持显式类型边界、无借用器复杂度爆炸、无隐式副作用。
- **验证门**：
  - `sico-format` / `sico-parser` / `sico-semantics` / `sico-index` / `sico-codegen-wasm` 同步支持，所有拒绝路径带稳定错误码与 `actionHint`。
  - 使用结构化 ABI 重写 `ndarray` / `dataframe` v2 消费端对照样本，实测代码行数与序列化开销下降，且双次编译逐字节一致。

### Phase L3：高频确定性标准库包矩阵

按真实业务频率依次交付版本化包（均附正/负语料、`limit+1` 拒绝与确定性摘要验证）：

1. **`packages/codec-base`**（纯计算，零宿主权限）
   - `base64`（标准与 URL-safe）、`hex`、`url-encode`/`url-decode`、`sha256`、`hmac-sha256`；
   - 有界 `deflate`/`gzip` 编解码（强制解压炸弹输出上限与压缩率拒绝）。
2. **`packages/datetime`**（纯计算，零环境时钟）
   - RFC 3339 / ISO-8601 解析与格式化、显式时区偏移换算、日期差值/加减、闰年与非法日期类型化拒绝；
   - 时间戳始终由调用方显式传入（`sico.env.*` 或字面量），包内部绝不读取系统时钟。
3. **`packages/kv-store` / `sqlite-bound`**（显式能力授权）
   - 绑定到受控目录根的轻量本地结构化存储（事务化原子提交、行数/字节/查询预算 `limit+1` 拒绝、无任意 SQL 文件路径逃逸）。
4. **`packages/http-client`**（收窄 `sico:script/http@0.2.0`）
   - 类型化 JSON 请求/响应辅助、有界重试退避、显式超时与响应体上限封装；严格保留默认拒绝与白名单端点约束。

### Phase L4：AI-First 包分发闭环与 Skill 自动同步

- **目标**：让 AI Agent 能够以零手工介入、可审计、可复现的方式添加依赖、校验锁文件并保持自身知识库不过期。
- **范围**：
  - 确定性 `sico pkg add / verify / audit` 工作流，对接 `sico-registry` 与本地离线缓存；强校验 `sico-lock.json` SHA-256、签名状态与最小权限清单。
  - 所有工具链子命令补充稳定 `--json` schema 与失败恢复提示（`actionHint`），通过 `sico-mcp-server` 与 CLI 双通道保持同源语义。
  - 增加 CI/脚本 parity 校验，确保 `tools/installer/ai-kit/AI-GUIDE.md` 与 `skills/sico-language/` 中记载的命令、参数、`sico.ui.*` / `sico.*` intrinsic 及常见陷阱与真实编译器源码一致，杜绝文档漂移。

## 5. Non-goals

- 不开发 VS Code / JetBrains / Cursor 等人类 IDE 扩展（AI-first 路线裁决）。
- 不开发交互式 `sico new` 项目脚手架向导或模板市场。
- 不引入动态类型、隐式 `null`、隐式类型提升、无界反射或任意原生 DLL 逃生门。
- 不在缺乏实机基准前宣称性能超越 C/Rust/NumPy/Polars。
- 不在未获 owner 授权前发布公共包仓库服务或重开 M22 自举扩张。

## 6. Exit gates

每个阶段（L1–L4）独立验收，全部满足后方可标记该阶段完成：

1. **合同先冻结**：涉及语法/ABI/宿主权限的阶段均具 accepted RFC/ADR 及完整的拒绝矩阵与 `limit+1` 边界说明。
2. **三阶段与双次确定性**：`check`、`build`、`run` 全部实测通过，双次独立编译产物逐字节一致；跨平台适用项在 Windows GNU 与 Linux（WSL2 或独立 CI）同步验证。
3. **Oracle / 端到端对账**：数值、时间、编解码与存储包均含内容级正/负语料断言（不以“未崩溃”冒充通过）。
4. **文档与 AI 知识包同步**：`tools/installer/ai-kit/`、`docs/STATUS.md` 与 `docs/plans/README.md` 如实反映实测能力，`.\tools\verify.ps1 -Scope docs` 全绿。
5. **非回归**：M0–M25 已冻结契约、`ui@1.0.0`/`ui@1.1.0`/`image-codec@1` 与 `frame_corpus` 保持通过。
