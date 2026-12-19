# Dual-implementation register v1 (v1.0 audit snapshot)

> - status: **current**（v1.0 审计时点快照；M25 §3 出口门 5 的承载制品）
> - date: 2026-12-03
> - refresh: 2026-12-14（§2 self-host 行三处计数按当前 dev 树重实测：9 个 `.sico` 文件 / `parser.sico` 549 站·136 组 / 整文件 byte-exact 3/9；命令见 §2 复核注与 §4 行）
> - refresh: 2026-12-18（STEP-0745：549 站 / 136 组，0 pending / 0 陈旧；WP4 冻结新 SOA 扩张，v1.0 后 records 重基线）
> - amendment: 2026-12-15（[STEP-0728](./../evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md)，合同状态修正，非翻门）——owner 取消 M22 的永久 stop-loss / Route-B 指定，M22 回到普通里程碑；八个门值未变，M22 overall 仍 **NO-GO**。本 register 的 M22 行与 M25 §2 依赖随之改为「M22 当前 NO-GO + 明确解耦 v1.0 发布门」（见 §2.1）。
> - phase: M25 release v1.0
> - owner: STEP-0697
> - 纪律：本 register **只登记事实与既有裁决**，不新增裁决。表中任何 `NO-GO` 不得被读作 `GO`，缺失行不得读作成功（M25 计划 §2 末句）。

## 1. Rust oracle 行

| 项 | 事实 | 证据 |
|---|---|---|
| 权威实现 | `crates/*` Rust 编译器（lexer / parser / checker / IR lower / wasm codegen），**唯一权威**；self-host 不替代它 | AGENTS.md §4/§6；M22 计划 §6 non-goals |
| 语言 v1 冻结语料 | `corpus-v0.json` 冻结 215 条（batch 3 后新增文件按 RFC-0047 先例排除，不回溯改写） | STEP-0328/0329 register entry；[M23 计划 §9](../plans/M23-language-v1-batch-3.md) |
| 构建/执行语料 | `script-build-corpus-v1.json` **235 条 / 42 accepted / 193 refused**；42 accepted 双构建字节一致，`wasmparser 0.253.0` 接受 | STEP-0660 |
| 矩阵 | `tests/language-matrix/application-profile-v0.json` **34 executable / 31 refused**；两条短名行 append-only 加 `superseded_by`，行数不变 | STEP-0668 §14.3 #3 |
| 诊断目录 | `catalog_version = 0`、**51** 码 | STEP-0668 §4 数值复核 |
| 语义规则 | `SEMANTICS.md` **73 标题 = 52【确认】/ 21【草案】**；桶 C 16 组 oracle 语料已建（28 case） | STEP-0668 §14.1；STEP-0679 |

## 2. Self-host 行

`selfhost/` 共 **9** 个 `.sico` 文件（`ls selfhost/*.sico | wc -l` → 9；本表行数与文件数一致）。整文件判定（`runner/sico-runner/tests/selfhost_compiler.rs`）：

| 文件 | 大小 | 状态 | 证据 / 前沿 |
|---|---:|---|---|
| `formatter.sico` | 22,885 B | **byte-exact** | `sico_compiler_lowers_full_formatter_byte_exactly`；整组件逐字节等同（STEP-0626） |
| `compiler_lexer.sico` | 11,395 B | **byte-exact（122,623 B）** | STEP-0694 |
| `compiler.sico` | 40,582 B | typed refusal | `ERR:E-SH-IR-CALL-TARGET`（编号 P012 = `construct_user_call_parts:14721`，限定名模块调用，属 G1 链接单元） |
| `compiler_semantics.sico` | 50,971 B | typed refusal | `CALL-TARGET`（`count_byte:195-206`） |
| `checker.sico` | 1,317 B | typed refusal | `CALL-TARGET`（`main:28-42`） |
| `compiler_parser.sico` | 20,540 B | typed refusal | `EXPRESSION`（`lossless_tokens:5-8`） |
| `codegen.sico` | 483,675 B | typed refusal | `EXPRESSION`（`cg_stream_alias_entry_hex:259-271`：用户调用条件守卫 + `let` + 最终 return 三重叠加） |
| `parser_driver.sico` | 1,387 B | typed refusal | `GWPACK-OTHER`（`main:33-49`） |
| `parser.sico` | 1,588,349 B | **byte-exact（整文件 pin）** + 按函数覆盖账本 | 整文件 pin 测试 `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`（双通道模块 IR 逐字节等同；STEP-0495 建立、STEP-0711/0712 复跑 ok）；函数级缺口另由匹配账本 **549 站 / 136 组**（`LEDGER_CURRENT`，`py tools/census-m22-match-sites.py --check` → `sites=549 groups=136`）覆盖 |

> 大小列复核命令：`wc -c selfhost/<file>.sico`（2026-12-14，`parser.sico` 1,588,349 B、`formatter.sico` 22,885 B、`codegen.sico` 483,675 B、`compiler_semantics.sico` 50,971 B、`compiler.sico` 40,582 B、`compiler_parser.sico` 20,540 B、`compiler_lexer.sico` 11,395 B、`checker.sico` 1,317 B、`parser_driver.sico` 1,387 B）；行号复核命令：`git grep -n '^function construct_user_call_parts' -- selfhost/parser.sico` → `:14721`。上一版登记的「8 个文件 / `construct_user_call_parts:14158` / 22,639 B / 1,512,641 B」均已过时，按当前 dev 树重实测更正。

### 2.1 M22 里程碑行

| 门 | 状态 | 依据 |
|---|---|---|
| 门 1 / 门 5 | GO | STEP-0535 / `validate-m22-s5.ps1` |
| 门 2 | PARTIAL | W4 对账轴已收口（162 exact / 0 structural / 0 zero），不等于门 2 GO |
| 门 3（`B == C` 不动点 + `.sapp` 信任链） | **NO-GO** | 未达成 |
| 门 4（预算实测） | 不沿用 GO | `B(S)` 实测前不成立 |
| 门 6 / 门 7 | **NO-GO** | — |
| **overall** | **NO-GO** | STATUS §0 |

**R3 stop-loss 条件（预注册，route replan §4）**：连续 4 个 STEP 零 canary 增长 **且** 拒绝前沿不动。实测反例：STEP-0692→0696 每一片都把整文件前沿前移（`CALL-TYPE`→`CALL-TARGET`，`CALL-ARGUMENT`→`EXPRESSION`），STEP-0705 又从 `CALL-TARGET` 推进到 `EXPRESSION` ⇒ **该预注册条件从未满足**。

**2026-12-03 owner 例外裁决（[STEP-0706](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0706-m25-owner-decisions-o1-o6.md) O1）**：owner 以 override 形式宣布 M22 进入 **stop-loss**，并登记 **Route-B 重基线**。该结论固定为「M22 未闭合自举」，不得被描述为 self-host GO，也不得把本次例外重写成 R3 条件已满足（M25 §2 的 M22 行当时据此形式上成立；见下方 2026-12-15 修正）。

**2026-12-15（[STEP-0728](./../evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md)，合同状态修正，非翻门）**：owner **取消** M22 的永久 stop-loss / Route-B 指定，M22 回到普通里程碑（经七门 + R6 出口审计可达 GO）；八个门值未变，M22 overall 仍 **NO-GO**。据此，M22 的永久 NO-GO / stop-loss 状态**不再是**本 register M22 行或 M25 §2 的依赖：该行现由「M22 当前 NO-GO + 明确解耦 v1.0 发布门」承载（M22 为并行/发布后自举轨，不 gate 也不 block 发布审计），M25 其余门仍需独立满足。

## 3. AI workflow protocol 行

| 项 | 状态 |
|---|---|
| AI 生成噪声降低主张 | M23 项 3 已由 owner 复审并 GO（STEP-0498 / STEP-0500）；`blocked-external-evidence` 标签保留给未凭据化的主张 |
| live-model 主张 | 仅来自 owner 凭据运行（M13 `0.9095` 为历史凭据运行）；本 register 不含新的 live-model 主张 |
| 离线测量 | 一律标 `internal-fixture`，与 `clean-room-consumer` / `production` 不可互换 |

## 4. 本 register 不主张什么

- 不主张 self-host GO；M22 overall 仍 NO-GO，`selfhost/` **3/9** 文件 byte-exact（`formatter.sico`、`compiler_lexer.sico`、`parser.sico`，判定命令见 §2 表 + 整文件 pin 测试名）不构成不动点。
- 不主张 Rust oracle 可退役（AGENTS.md §6；M22 计划 §6）。
- M25 §2 的 M22 行现由「M22 当前 NO-GO + 明确解耦 v1.0 发布门」承载（2026-12-15，[STEP-0728](./../evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md) 取消永久 stop-loss 后；M22 为并行/发布后自举轨，不 gate 也不 block 发布审计）；这不代表 M22 self-host GO，也不代表 M25 其余门已满足（见 §2.1）。
