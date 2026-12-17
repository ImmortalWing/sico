# selfhost/ —— M22 编译器自举轨（guest 源码与冻结语料）

本目录是 **M22 编译器自举** 的 guest 侧源码与冻结语料：用 Sico 自己重写编译器前端/发射器，目标是 `A == B == C` 固定点（ADR-0015）。**Rust 前端、IR 验证器与后端保留为永久 oracle**。

## 文件

### Guest 源码（Sico）

| 文件 | 角色 |
|---|---|
| `parser.sico` | 前端（词法/语法/IR 降低） |
| `codegen.sico` | 发射器（IR → Core Wasm hex） |
| `formatter.sico` | 格式化器 |
| `compiler.sico` | 编译器驱动（含 `--emit-component-hex` 等模式） |
| `compiler_lexer.sico` / `compiler_parser.sico` / `compiler_semantics.sico` | 自举分件 |
| `parser_driver.sico` | parser 驱动 |
| `checker.sico` | 语料检查器 |

### 冻结语料 / 工件（JSON，SHA 冻结）

| 文件 | 内容 |
|---|---|
| `corpus-v0.json` | 235 条语料（全部 strict，DIVERGENCE_WAIVER = 0） |
| `corpus-w1/` | W1 增量（SHA 冻结） |
| `script-build-corpus-v0.json` | 构建语料（42 accepted / 193 refused）——**测试实际加载的语料**：`runner/sico-runner/tests/selfhost_compiler.rs` 在 15348/15611/15906/17057/17208 行引用它，任何测试不加载 v1（STEP-0744） |
| `script-build-corpus-v1.json` | 构建语料 v1（42 accepted / 193 refused）——**ADR-0015 声明的验收目标语料**（ADR-0015:116 修正案 §1）；当前无测试加载它，接线到测试须 owner 授权版本化重冻结（STEP-0744） |
| `corpus-parity-v0.json` / `corpus-parity-map-v1.json` | 语料 parity 期望与映射契约 |
| `codegen-corpus-v0.json` | codegen 语料 |
| `emitter-vocabulary-v1.json` | 发射词表普查工件 |
| `match-component-coverage-v1.json` | match 站点组件覆盖账本 |
| `w3b-component-parity-v1.json` | W3-b 组件级 parity |

## 开发者须知

- **单写入方纪律**（AGENTS.md §10.2）：`parser.sico` 与 `codegen.sico` **同时只允许一个写入方**；每次开工/收尾记录 HEAD、worktree diff 与文件 SHA，发现并发改动后重新验证最新快照。
- **逐字节等同 vs 自举前沿**：合法源逐字节等同，范围外与畸形输入类型化拒绝，**禁止静默近似**；`逐字节相等 ≠ 在自举前沿之内`（如字面量实参宿主调用，STEP-0540 的 F2/F3 例）。
- **不动燃料/内存上限**：M22 出口不以上调 fuel/内存限额追认；燃料墙归因于发射器层的超线性算子（match 重扫 + `text_concat` 装配），杠杆是降复杂度不是加预算（STEP-0606/0611、owner D-B 否决）。
- **语料重冻结纪律**：先实测再改、断言 fail-closed、`--update` 推迟到全量重测完成；半套测量不烤进冻结工件（STEP-0567 口径）。
- **M22 状态**：当前 overall NO-GO（门 1/5/6 GO、门 2 PARTIAL、门 3 NO-GO、门 4/7 不沿用），以 [`docs/STATUS.md`](../docs/STATUS.md) 与 [M22 计划](../docs/plans/M22-compiler-self-host.md) 为准。
