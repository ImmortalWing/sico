# M22 Route-B 重基线登记（2026-12-09 收敛档案）

> 触发：目标「每完成一步需要回头审阅前几步前进方向和代码质量」+ owner O1 裁决（STEP-0706）。
> 性质：**收敛档案**，把 M22 现状登记为 Route-B 重基线，替代无限逐函数加宽。
> 范围：只读盘点 + 登记；未改任何 `selfhost/` 源码、未翻门、未改冻结语料、未 commit/push。

## 1. 裁决基线

- **owner O1（STEP-0706，2026-12-03）**：M22 = **永久 NO-GO（stop-loss）**，转 Route-B 重基线；R3 预注册条件从未满足。
- **Route-B 定义（`docs/plans/M22-M26-route-replan-v1.md` §4）**：M22 停止推进；M23 batch-3 实现立即可启（其测量消费者已存在）；**M22 在 M23 出口审计后以 batch-3 面重基线重新进入**（S1/S2 差分重跑、ADR-0015 合同不变、先前 stop-loss 裁决保留在登记册）。
- **M25 入口门要求（route-replan §6）**：双实现登记册的 M22 行必须携带显式裁决——GO，或 **stop-loss-declared + Route-B 重基线已登记**——二者之一满足入口门；缺失裁决不满足任何（缺省永不隐含成功）。

## 2. W5 前沿状态（2026-12-09，含 STEP-0705→0711）

### 2.1 整文件 byte-exact 文件（guest 编译器逐字节降级 == Rust oracle）

| `selfhost/` 文件 | 状态 | 证据 |
|---|---|---|
| `formatter.sico` | **byte-exact** | `sico_compiler_lowers_full_formatter_byte_exactly`（rust_ir 字节比对；STEP-0708 块缩进修后 1 passed） |
| `parser.sico` | **byte-exact** | `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`（STEP-0495 双通道 IR 拼接 == oracle，STEP-0711 复跑 ok） |
| `compiler_lexer.sico` | **byte-exact** | `sico_compiler_lowers_full_compiler_lexer_sico_byte_exactly`（STEP-0694 修后整文件降级 == oracle） |

### 2.2 未整文件 byte-exact（类型化拒绝 pin，非降级）

| 文件 | pin | 卡点 |
|---|---|---|
| `compiler.sico` | `ERR:E-SH-IR-CALL-TARGET` | `construct_user_call_parts`（parser.sico:14721）：限定模块调用 `use X.f` + `X.f(...)` 未被 `function_declaration_index` 解析 = **G1 跨模块缺口** |
| `codegen.sico` | `ERR:E-SH-IR-RANGE` | `general_while_function_ir` 的 `return_expression_start` 守卫（函数定义 parser.sico:23640；`set gcursor = gws_line_end_offset` :23844；`RANGE` 返回 :24899），预存缺陷（STEP-0710 §6；被 char_at `CALL-TYPE` 掩盖至 STEP-0710 才暴露） |
| `compiler_parser.sico` | `ERR:E-SH-IR-EXPRESSION` | `lossless_tokens`（compiler_parser.sico:5-8） |
| `compiler_semantics.sico` | `ERR:E-SH-IR-CALL-TARGET` | `count_byte`（compiler_semantics.sico:195-206） |
| `checker.sico` | `ERR:E-SH-IR-CALL-TARGET` | `main`（checker.sico:28-42） |
| `parser_driver.sico` | `ERR:E-SH-IR-GWPACK-OTHER` | `main`（parser_driver.sico:33-49） |

> 行号与体积复核命令（2026-12-14，当前 dev 树，`git grep -n` / `wc -c`）：
> - `git grep -n '^function construct_user_call_parts' -- selfhost/parser.sico` → `:14721`（先前登记 :14158 已过时）
> - `git grep -n '^function general_while_function_ir' -- selfhost/parser.sico` → `:23640`
> - `git grep -n '^      set gcursor = gws_line_end_offset' -- selfhost/parser.sico` → `:23844`
> - `git grep -n 'return "ERR:E-SH-IR-RANGE"' -- selfhost/parser.sico` → 该守卫的 `RANGE` 返回在 `:24899`（先前登记 :24893 已过时，文件增大 +6 行）
> - `wc -c selfhost/parser.sico` → **1,588,349 B**；`wc -c selfhost/formatter.sico` → **22,885 B**
> - `py tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=546 groups=136`（§2.4 的 546 站/136 组与现树一致）
> - 注：本登记为 2026-12-09 收敛快照；[STEP-0712](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0712-m22-w5-gw-find-code-text-backslash-parity.md)（已合并）随后把整文件 `codegen.sico` pin 从 `ERR:E-SH-IR-RANGE` 前移到 `ERR:E-SH-IR-EXPRESSION`，故本表 `RANGE` 行为历史快照值，当前前沿以 STEP-0712 为准。

### 2.3 前沿与缺口判读

- **当前前沿（2026-12-09 快照）**：`general_while_function_ir` 的 `return_expression_start` 守卫（`RANGE`），为**预存缺陷**，非 STEP-0710 引入（错误类型稳定、源码长度脆弱：整文件长度改变会移动其精确行号）。**STEP-0712（2026-12-14，已合并）已闭合该 `RANGE`**（根因 = `gw_find_code_text` 对结尾双反斜杠字面量不闭合），整文件 `codegen.sico` pin 前移到 `ERR:E-SH-IR-EXPRESSION`；本登记 §2.2 的 `RANGE` 行与 §5 的 3/9 计数为 2026-12-09 收敛值，行号已按当前 dev 树重实测（见 §2.2 复核命令）。
- **G1 跨模块**：**未做**。`compiler.sico`/`checker.sico`/`compiler_parser.sico`/`compiler_semantics.sico` 等程序文件的自编译依赖跨模块解析（`use X.f` + `X.f(...)`），逐函数加宽**不能**闭合 W5。STEP-0709 设计分析已备：拍平到单 `Module`，与 Rust oracle `lower_core_modules` 一致，codegen 零改动、缺口在 `scalar_ir`+驱动。
- **W5 逐函数加宽判定**：必要不充分，与两个硬顶相悖（见 §2.4），且 owner 已判 M22 NO-GO ⇒ **不再追门**。

### 2.4 两个硬顶信号（现状）

- **局部单元上限**：`scalar_ir`/`general_while_function_ir` 由 252→**245**（STEP-0711，内联消费点 + 提助函数），`selfhost_local_bounds` 转绿；但 `control_while_function_ir` 恰在 **248** 边界（`busiest + 8 == 256` 恰成立，**零余量**，后续任何新增 `let` 即破坏守卫）。守卫未放宽。
- **账本规模**：546 站 / 136 组（STEP-0710），增量重测 191 s；先前 **36 站 `FuelExhausted`→`Timeout`**（墙钟上限判决）为规模信号。账本非增量全量验证按 STEP-0643/0646/0649 先例推迟。

## 3. M25 门 6 关联（本登记对 M25 的贡献）

- 门 6 唯一非环境红项 `selfhost_local_bounds`（`scalar_ir` 252 > 248）已闭合（STEP-0711）。
- 门 6 剩余唯一阻塞 = 缺 `gcc.exe`（`ring` build script，`BLOCKED-EXTERNAL`，需 owner 授权安装）。
- 双实现登记册 M22 行：本登记 + STEP-0706 = **stop-loss-declared + Route-B 重基线已登记**，满足 M25 入口门裁决形式。

## 4. Route-B 收敛动作（后续）

1. M23 batch-3 按 route-replan §4 立即启（测量消费者已存在）。
2. M22 在 M23 出口审计后以 batch-3 面重基线重新进入：S1/S2 差分重跑、ADR-0015 合同不变、本 stop-loss 裁决保留在登记册。
3. 重基线时先处置两硬顶：`control_while_function_ir` 248 边界（沿「body-scan 大闭包整体提 helper」方向再削）与账本 Timeout（拆分/上限处置）——二者是 G1（若重启 W5）的前置。

## 5. 诚实判读与残余

- 整文件 byte-exact 为 **3/9**（`formatter.sico`、`parser.sico`、`compiler_lexer.sico`）；其余 6 文件为类型化拒绝 pin，**无静默回退/降级**（错误类型稳定）。
- G1 未做；W5 逐函数加宽被判为收敛而非继续追门（owner O1）。
- 本登记未修改 `selfhost/` 源码、未翻任何门、未改冻结语料/IR schema/fuel、未 commit/push；M22 overall 仍 NO-GO（permanently），M25 v1.0 release 仍 NO-GO（门 3 干净主机子项 + 门 6 `gcc.exe` + 门 7 + 四条外部门控）。
- 证据等级：本登记为 `internal-fixture` 级盘点（引用的测试直跑证据见各 STEP 文档），非新执行证据。
