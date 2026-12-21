# STEP-0750 — M22：ADR-0017 Option A records 重基线前置盘点（零产品代码改动、零门值改动）

**日期**：2026-12-21。**任务**：M89（分支 `feat/m22recordsrebaseline-adr-0017-option-a-p`，worktree `wt-89`，base `dev`，当前 tip `6087c9b`）。本步为 **WP4 冻结下的证据维护**：只做**只读盘点 + 前置清单**，**不跑燃料墙 match harness、不跑 `tools/validate-m22-s5-dev.ps1`、不编辑 `selfhost/parser.sico` / `selfhost/codegen.sico`、不改任何产品代码、不改任何门值**。产出：一张面向未来 records 重基线的**有界实现片清单** + 一张「现在禁止什么 / 何时才能开工」的边界说明。**STEP 取号说明**：0749 已被 M88（`feat/compilerconsistency-text-concat-and-repl`，commit `50e851b`，`docs/evidence/m23/step-0749-m88-text-concat-and-replace-parity.md`）使用，本步顺取 **0750**（复核 `docs/handoff-current.md`、`docs/evidence/`、`git log --all` 均无 0750）。

**结论摘要**：

- **账本/前沿只读复核（轻量，本步实测）**：`py -3 tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`，**exit 0**（= 0 pending / 0 陈旧）。数字所有权在 [STEP-0745](./step-0745-match-closure-remeasure.md)（549 站 / 136 组 / 0 pending / 0 陈旧），本步只复核新鲜度，未重测。
- **九源整文件 pin（3 byte-exact / 6 拒绝）**：唯一权威测量是 [STEP-0735](./step-0735-w5-frontier-after-c1.md)（base `f6475f8`，MSVC）：`compiler_lexer` / `formatter` / `parser` byte-exact，`compiler` / `compiler_parser` / `compiler_semantics` / `checker` / `parser_driver` / `codegen` 类型化拒绝。**tip `6087c9b` 上未再复测**（STEP-0740 语义改过 `parser.sico`、f5d1fd7 注释搬迁过 `parser.sico`/`codegen.sico`）——诚实判读：7 个未改源文件的判定在 tip 仍有效（字节恒等）；`codegen.sico` 仅注释搬迁（语义不变、判定由构造保持、触发行 `:279` 复核未变）；`parser.sico` 是**唯一需要在重基线前复测**的一项（STEP-0740 语义改动后未复跑 arena guard）。
- **记录面现状（与 RFC-0047 口径对账）**：`record` 声明 + `field name: Type` + 具名字面量**已在 4 个源文件使用**（`checker.sico`、`compiler.sico`、`formatter.sico`、`parser_driver.sico` 的 ABI 边界记录 `ScriptInput`/`ScriptOutput`/`ScriptError` + `enum ScriptErrorCode`）——即**记录值（record-as-value）已是可执行面**；**`List[record]` 缺席**（9 文件无任何 `List[<记录类型>]`，仅 `List[Text]`/`List[U64]` 标量列）。SOA 平行列现状：9 源含 `List[` 的**行数**合计 **374**（`grep -c 'List\['`；`parser.sico` 231、`codegen.sico` 99、`compiler_semantics.sico` 15、`compiler.sico` 13、`compiler_parser.sico` 7、`formatter.sico` 6、`checker`/`compiler_lexer`/`parser_driver` 各 1），`List[` **出现次数**合计 **710**（`grep -o 'List\[' | wc -l`）；`compiler_semantics.sico` 的语义表以**并行 `List[Text]` 列**模拟记录（`parameter_type(owners,names,types,…)`、`record_field_type(owners,names,types,…)`、`is_versioned_record(record_names,field_owners,field_names,field_types,…)`、`versioned_payloads_for(…7 列)`）。
- **前置清单（有界）**：R1 记录面（Rust oracle：parser/HIR/semantics/IR/verifier/codegen/formatter + `List[record]`）→ R2 自宿主源重基线（SOA 平行列 → 真记录）→ R3 canary/账本重冻结。各片可移动的门与判据见 §4。
- **现在禁止**：新 SOA 功能扩张、fuel/内存/local 限额上调、七门门值、ADR-0015 `A==B==C`、证据等级标签、冻结语料（`corpus-v0.json` 235 条 + `corpus-w1/` 5 条，`DIVERGENCE_WAIVER` 保持 0）、`parser.sico`/`codegen.sico` 双写、多实例 `validate-m22-s5-dev.ps1`。**开工触发**：v1.0 路线门闭合（ADR-0017 调度注 STEP-0547/0548：parked 至 M25 v1.0 完成审计后）+ 单独登记的 ADR-0017 Option A 实施片（有入口门 + 有界出口测试）+ RFC-0033 四段证据（explicit desugar、source-map identity、formatter idempotence、typed diagnostics）+ 实测消费者。

## 1. 账本/前沿只读复核（任务 1；只做轻量，未重测）

命令（本 worktree，Windows，python = `py`）：

```bash
py -3 tools/census-m22-match-sites.py --check
# LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1   （exit 0）
```

**判读**：`--check` 只做离线新鲜度（每个已测站的 `source_sha256`/`ir_sha256`/`component_sha256`/`bound_reason`/`verdict` 对当前源与派生摘要的匹配），**exit 0 = 无陈旧理由 = 0 pending / 0 陈旧**。549 站 / 136 组 / `epoch=sico-m22-match-harness-v1` 的**所有权在 [STEP-0745](./step-0745-match-closure-remeasure.md)（§4/§5，`--update` 折入 + `-Scope match` 绿 + revert-red 证明）**；本步未重跑固件，不重推该数字。

**不跑燃料墙的理由（诚实判读）**：STEP-0745 §6 的固件验证重测（受影响 54 组）单跑 `1896.76s`、`VERIFY54_WALL=1899s`；全量 136 组确定性重测外推 ~4h 且 `tools/validate-m22-s5-dev.ps1` 有单实例红线（SKILL.md 纪律 4）。本步是盘点步，无任何源改动，重测**可证冗余**（确定性 harness + 源未动 → 同 verdict），故以 `--check` 离线新鲜度代替。

## 2. 九源整文件 pin 现状（tip `6087c9b`；引用数字所有者，未重测）

数字所有者 = **STEP-0735 §4**（base `f6475f8`，MSVC `1.100.0-x86_64-pc-windows-msvc`）。9 个 pin 测试（`runner/sico-runner/tests/selfhost_compiler.rs`）：

| 源（行数） | STEP-0735 判定（@ f6475f8） | tip `6087c9b` 有效性 |
|---|---|---|
| `compiler_lexer.sico`（462） | **byte-exact** | **有效**（源未改，字节恒等） |
| `formatter.sico`（839） | **byte-exact** | **有效**（源未改） |
| `parser.sico`（33919） | **byte-exact**（arena guard） | **未验证**——STEP-0740（`3cee1b8`）语义改 +177 行、f5d1fd7 注释搬迁；arena guard **未复跑** |
| `compiler.sico`（982） | 拒绝 `ERR:E-SH-IR-CALL-TARGET` | **有效**（源未改） |
| `compiler_parser.sico`（686） | 拒绝 `ERR:E-SH-IR-EXPRESSION` | **有效**（源未改） |
| `compiler_semantics.sico`（1270） | 拒绝 `ERR:E-SH-IR-CALL-TARGET` | **有效**（源未改） |
| `checker.sico`（42） | 拒绝 `ERR:E-SH-IR-CALL-TARGET` | **有效**（源未改） |
| `parser_driver.sico`（49） | 拒绝 `ERR:E-SH-IR-GWPACK-OTHER` | **有效**（源未改） |
| `codegen.sico`（11057） | 拒绝 `ERR:E-SH-IR-CALL-ARGUMENT` | **由构造保持**——f5d1fd7 仅注释搬迁（语义不变，判定是拒绝**类型**而非行号）；触发行 `:279`（`cg_stream_alias_section_hex` 的 `return cg_section_hex(U64.literal(6), …)`）**复核未变**（仍在 :278-279） |

**pin 计数（3 byte-exact / 6 拒绝）**：`compiler_lexer` + `formatter` + `parser` byte-exact；`compiler` + `compiler_parser` + `compiler_semantics` + `checker` + `parser_driver` + `codegen` 拒绝。该计数与 [docs/handoff-m22.md](../handoff-m22.md) §1、[docs/STATUS.md](../STATUS.md) M22 行、[docs/plans/M22-compiler-self-host.md](../plans/M22-compiler-self-host.md)（§3 头部）及 [STEP-0725 状态记录](./step-0725-m22-status-step-0722-frontier-and-route-verdict.md) 一致。

**自 f6475f8 以来的 selfhost 源改动（仅两条）**：

| 提交 | 日期 | 文件 | 性质 |
|---|---|---|---|
| `3cee1b8`（STEP-0740） | 2026-12-16 | `parser.sico` | **语义**：裸 int/bool 单 token user-call 实参分类（+177 行） |
| `f5d1fd7` | 2026-12-20 | `parser.sico`、`codegen.sico` | **仅注释搬迁**（chore；`git show` 逐字核对为纯注释移动，无代码行） |

**诚实判读**：`parser.sico` 的 arena guard（`sico_guest_arena_accommodates_full_parser_selfhost_input`）在 tip **未复跑**；STEP-0740 只跑过 `selfhost_parser` 套件与 W3-b parity（STEP-0740 §8），未跑整文件 pin。因此「parser.sico byte-exact」在 tip 是**待复测**项——但这**不改变本步结论**（本步不攻击任何形状），只在重基线前把该复测列入前置（§4 R2 出口测试）。

## 3. 记录面现状盘点（RFC-0047 口径对账）

**已存在的记录面（可执行）**：4 个源文件声明 ABI 边界记录并构造具名字面量：

- `checker.sico`、`compiler.sico`、`formatter.sico`、`parser_driver.sico` 均声明：
  - `record ScriptInput: field arguments: List[Text]; field stdin: Bytes` `end record`
  - `record ScriptOutput: field stdout: Bytes; field stderr: Bytes; field exit_code: I64` `end record`
  - `record ScriptError: field code: ScriptErrorCode; field message: Text` `end record`
  - `enum ScriptErrorCode: case InvalidInput/ResourceLimit/DomainError/Cancelled` `end enum`
  - 具名构造：`ScriptError(code: ScriptErrorCode.InvalidInput, message: …)`、`ScriptOutput(stdout: …, stderr: …, exit_code: I64.literal(0))`。

即 **RFC-0047 D1/D2 的声明与字面量语法已在可执行面**（记录值 + 点访问 + 具名构造），用于 guest 入口 ABI；**这与 M22 计划 §3.2「S3 以 struct-of-arrays 为过渡形状、`List[record]` 保持在可执行集之外」并不矛盾**——`record`（值）已可执行，`List[record]`（类型化记录列表）仍在外。

**`List[record]` 缺席确认**：9 源无任何 `List[<记录类型>]`；`List[` 全部为**标量列**。类型实参去重（`grep -o 'List\[[^]]*\]' | sort -u`）后**只有 `List[Text]` 与 `List[U64]`**（无 `List[Bytes]`/`List[Bool]`/`List[I64]`；另有 3 处 `List[<scalar>]` 为 `parser.sico:14494/14514/14516` 的**注释占位符**，非真实类型实参）。故重基线的「`List[record]` 可执行化」（RFC-0047 D5）是**真新增面**，非现状追认。

**SOA 平行列现状（重基线要替换的形状）**：9 源含 `List[` 的行数分布（`grep -c 'List\['`）= `parser.sico` 231、`codegen.sico` 99、`compiler_semantics.sico` 15、`compiler.sico` 13、`compiler_parser.sico` 7、`formatter.sico` 6、`checker.sico` 1、`compiler_lexer.sico` 1、`parser_driver.sico` 1（**合计 374 行**）；`List[` **出现次数**（`grep -o 'List\[' | wc -l`）= **710 处**（`parser.sico` 518、`codegen.sico` 127、`compiler_semantics.sico` 33、`compiler.sico` 13、`compiler_parser.sico` 8、`formatter.sico` 7、`compiler_lexer.sico` 2、`checker.sico` 1、`parser_driver.sico` 1）。两数口径不同：**374 是「含 `List[` 的行数」，710 是「`List[` 出现次数」**，验证者须用对应命令复现。`compiler_semantics.sico` 的语义表用并行列模拟记录：

- `parameter_type(owners: List[Text], names: List[Text], types: List[Text], …)` — 3 平行列（参数属主/名/型）
- `record_has_field` / `record_lacks_field(owners, names, …)` — 2 平行列
- `record_field_type(owners, names, types, …)` — 3 平行列
- `is_versioned_record(record_names, field_owners, field_names, field_types, …)` — 4 平行列
- `versioned_payloads_for(parameter_owners, parameter_names, parameter_types, record_names, field_owners, field_names, field_types, …)` — 7 平行列
- `map_get(keys, values, …)` — 2 平行列（key/value）

**对账（诚实）**：RFC-0047 §2 引用 STEP-0265 §2 的「18 平行列」**早期估计**，但同节自认 EC-4 普查（STEP-0270）测得 360 行直列仪式 / 16,931 行（2.13% 上限代理）**不支持大幅行数缩减**。本步实测的并行列（最高 7 列、`compiler_semantics.sico` 15 处 `List[`）与「18 列」估计口径不一致——重基线动机应取 RFC-0047 的**类型化不变量与长期可维护性**，而非行数节省。

## 4. 有界实现片清单（ADR-0017 Option A + RFC-0047；文件级、含可验证判据）

> 前置声明：以下清单**只是盘点**，非实施授权。每一片都须在 v1.0 路线门闭合 + 单独登记（§5 触发条件）后才可开工；开工按 [STEP 取号纪律](../handoff-m22.md)（入口门满足 + 有界出口测试时才取号，不预分配）。

| 片 | 涉及源/形状 | 必跑差分（可验证判据） | 可移动的门 | 判据（可验证） |
|---|---|---|---|---|
| **R1 — 记录面（Rust oracle）** | Rust 侧：parser、HIR、semantics、IR、verifier、codegen、formatter + `List[record]` 单态化（RFC-0047 D1–D5）。**不触及自宿主 9 源** | EC-1 语法（declarations/literals/access/limit+1/`record` 标识符 typed refusal）、EC-2 语义（nominal 不等、immutability、copy-on-write、`List[record]` len/get/append、`for` 迭代、`Result` 交互）、EC-3 降低（canonical IR JSON byte-exact vs Rust oracle + RFC-0011 codegen byte-exact + WIT-surface 拒绝） | 门 2（PARTIAL）——冻结语料/artifact 等价的**新面**前置；门 3（NO-GO）不由此闭合 | EC-1..EC-5 全绿；`sico check`/`build`/`run` 的未声明缺口计数保持 0；每个 limit+1 有 typed refusal；canonical IR JSON append-only（无重编号）；**不移动任何既有字节**（additive-only，RFC-0047 §6） |
| **R2 — 自宿主源重基线** | `parser.sico`（231 `List[`）、`codegen.sico`（99）、`compiler_semantics.sico`（15，语义表平行列）、`compiler.sico`（13）、`compiler_parser.sico`（7）、`formatter.sico`（6）；把 SOA 平行列替换为真 `record`；**保持 9 文件对外行为与 Rust oracle 逐字节一致** | S1 格式差分（`selfhost_formatter.rs` `sico_formatter_matches_rust_on_every_accepted_source_and_is_idempotent` + W3-a 整组件 pin `sico_compiler_emits_the_whole_formatter_component_byte_exactly`，STEP-0626 28,459 B）；S2 检查器子集差分（`selfhost_checker.rs` 冻结诊断分区 + E1xxx/E2xxx/E3xxx 身份套件）；九源整文件 pin；**`parser.sico` arena guard 复测**（STEP-0740 后待复测项，见 §2） | 门 2（PARTIAL）主攻；门 3（NO-GO）前置（不自闭合） | 整文件 pin 3→更多 byte-exact / 6→更少拒绝（或重基线后按新面 re-freeze）；S1/S2 差分绿；`sico format` 幂等；**行为保持**（不静默改变任何接受/拒绝判定） |
| **R3 — canary/账本重冻结** | `selfhost/match-component-coverage-v1.json`（账本）+ `tools/census-m22-match-sites.py`（`--update` 只）+ canary 定义 | match-ledger re-freeze（`census --update` 只，无手写 digest/verdict）+ `-Scope match` 绿 + revert-red；canary 重生成 | 门 2（PARTIAL）收口；R3 计数器**重基线后才重启**（ADR-0017 Validation） | `LEDGER_CURRENT sites/groups/epoch`（re-freeze 后新基线）；`-Scope match` exit 0；篡改已测站 digest → `LEDGER_STALE` 点名（revert-red）；**不静默改写历史账本**（新表面建新基线） |

**差分命名对应**：S1 = L1 格式差分（`selfhost_formatter.rs`）；S2 = L1 检查器子集差分（`selfhost_checker.rs`）；canary = STEP-0266 工具。**诚实发现**：ADR-0017/RFC-0047 引用的 `report-m22-canary.ps1` **不在当前树**（`tools/` 无此文件，`git ls-files | grep -i canary` 为空）；STEP-0266 时代的 canary 覆盖度机器已不在，**现行 canary 等价物 = match 账本固件测试（`sico_compiler_reproduces_the_frozen_match_site_ledger`）+ 九源整文件 pin + `tools/probe-m22-frontend-frontier.ps1`（71 例）**。R3 的 canary 重生成须在**现行机器**上定义，而非复活已归档脚本。

**门 3/4/6/7 与本清单的关系（不由此闭合）**：门 3（自举闭环 `B == C`）需真实自编译，records 面只是前置；门 4（预算实测）须在 `B(S)` 实测后重判；门 6（全量回归 + 独立 CI）需 M0–M21 回归 + 最终 Windows GNU CI；门 7（出口审计）须七门全绿。**R1/R2/R3 不直接翻门 3/4/6/7**——它们把门 2 从 PARTIAL 推向可收口的前提，并在新面上重钉基线。

## 5. 现在禁止什么 / 何时才能开工（边界说明）

**现在禁止（WP4 冻结 + SKILL.md 纪律，逐条）**：

1. **新 SOA 功能扩张**（[strategy-review-replan-v1.md](../plans/strategy-review-replan-v1.md) WP4：冻结新 SOA 扩张，只允许 Rust oracle 正确性修复 + 证据维护）。
2. **fuel/内存/local 限额上调**（SKILL.md 纪律 3：无证据支撑不得上调；`MATCH_CLOSURE_FUNCTION_LIMIT=256`、`MATCH_CLOSURE_BYTE_LIMIT=1MiB`、燃料 1T 未动——STEP-0745 §7）。
3. **七门门值**（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO；overall NO-GO——[docs/STATUS.md](../STATUS.md)）。
4. **ADR-0015 `A == B == C` 合同**（含 2026-11-28 修正案）。
5. **证据等级标签**（`internal-fixture`/`clean-room-consumer`/`external-pilot`/`production` 不可互换）。
6. **冻结语料**（`selfhost/corpus-v0.json` 235 条 + `selfhost/corpus-w1/` 5 条；`DIVERGENCE_WAIVER` 保持 0）。
7. **`selfhost/parser.sico` / `selfhost/codegen.sico` 单写者**（同一时间一个写入方）。
8. **多实例 `tools/validate-m22-s5-dev.ps1`**（单实例红线）。
9. **M22 overall 保持 NO-GO**（未跑完整出口电池 + 独立 CI 前，SKILL.md 纪律 5）。

**开工触发（全部满足才可实施 R1）**：

1. **v1.0 路线门闭合**：ADR-0017 调度注（STEP-0547/0548，2026-10-26）——Option A 重基线 parked **至 M25 v1.0 完成审计后**。本清单**只引用**该既有调度注：**不修改** ADR-0017 的 Decision / Revisit 条件，**也不修改**其日期（调度注已把执行 re-date 至 M25 后，本步不重定日期）。
2. **单独登记的 ADR-0017 Option A 实施片**：按 STEP 取号纪律（入口门满足 + 有界出口测试），不预分配、不「顺取」交接单里的历史 W5 工作。
3. **RFC-0033 四段证据**：explicit desugar、source-map identity、formatter idempotence、typed diagnostics（RFC-0047 接受链，STEP-0270）。
4. **实测消费者**：EC-4 冻结列形普查表（自宿主语料 + 应用画像语料），记录实施前投影的 authored-size 缩减。

**重基线本身的红线**：重写冻结源集 `S` 会使 549 站的 `source_sha256`/`ir_sha256` 与 `A = R(S)` 字节等值证据失效（ADR-0017 调度注）——因此 R3 的账本重冻结必须是**显式 re-freeze**（`--update` 只，无手写 digest），不是静默改写；新表面建新基线，历史账本不重写。

## 6. 未做与诚实判读

- **未跑燃料墙/固件**（match harness 全量/受影响集、`tools/validate-m22-s5-dev.ps1`）：本步零源改动，重测可证冗余；以 `--check` 离线新鲜度 + 引用 STEP-0745/0735 数字所有者代替。
- **未跑九源整文件 pin 复测**（尤其 `parser.sico` arena guard）：STEP-0740 语义改动后未复跑，是 tip 上唯一待复测项（§2）；本步不攻击形状，不因此闭合任何门。
- **未跑 `-Scope core` / `-Scope runner` / `-Scope ui` / `-Scope match`**：本步只改 `docs/evidence/m22/` + `docs/handoff-m22.md`；`match` 已由 §1 `--check` 覆盖（exit 0），`core`/`runner`/`ui` 属独立轨，非本步。
- **未改任何门值 / 账本 / 冻结语料 / 产品源**：`selfhost/` 9 源零改动、`match-component-coverage-v1.json` 零改动、门值与 STATUS 未动。
- **未重新定义 canary**：`report-m22-canary.ps1` 缺席（§4）；现行等价物已列出，重生成属 R3 实施片范围。

## 7. 验证清单（本机，Windows，python = `py`；全部实测）

| 命令 | 结果 |
|---|---|
| `py -3 tools/census-m22-match-sites.py --check` | `LEDGER_CURRENT sites=549 groups=136 epoch=sico-m22-match-harness-v1`，**exit 0** |
| 冻结语料核对（`corpus-v0.json`） | `entry_count=235`，`schema=sico.m22.corpus.v0`，`roots=[semantic-cases, syntax-candidates, tests/end-to-end]` |
| `corpus-w1/` 文件数 | 5 |
| 自宿主 9 源 `List[` 计数 | **行数**（`grep -c 'List\['`）= 374（`parser.sico` 231 / `codegen.sico` 99 / `compiler_semantics.sico` 15 / `compiler.sico` 13 / `compiler_parser.sico` 7 / `formatter.sico` 6 / `checker.sico` 1 / `compiler_lexer.sico` 1 / `parser_driver.sico` 1）；**出现次数**（`grep -o 'List\[' | wc -l`）= 710（`parser.sico` 518 / `codegen.sico` 127 / `compiler_semantics.sico` 33 / `compiler.sico` 13 / `compiler_parser.sico` 8 / `formatter.sico` 7 / `compiler_lexer.sico` 2 / `checker.sico` 1 / `parser_driver.sico` 1）；类型实参仅 `List[Text]` 553 + `List[U64]` 154（另 3 处 `List[<scalar>]` 为注释占位符） |
| `codegen.sico` 触发行复核 | `cg_stream_alias_section_hex` 仍在 :278、阻塞行 `:279`（与 STEP-0735 一致） |
| `tools/verify.ps1 -Scope docs` | **exit 0**，6/6 `[PASS]`：`validate-step-0124`（`STEP_0124_OK`，milestones=M14-M28）、`validate-v1-version-single-source`（`V1_VERSION_SINGLE_SOURCE_OK version=0.1.0`）、`user-guide switcher`（28 文件 / 14 对）、`status-truth guard`（`STATUS_TRUTH_OK`）、`git diff --check`、`validate-release-gate-contract`（`VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10`）；`VERIFY_OK scope=docs` |
| `git diff --check`（提交前） | 干净 |

**未跑（本步主动不跑，理由）**：M22 七门出口电池、独立 CI、`-Scope core`/`runner`/`ui`/`match`（`match` 由 `--check` 覆盖；其余独立轨，非本步）。
