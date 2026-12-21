# STEP-0752 — 证据：M92 二元/一元减号的 check/build/run 判决对齐

日期：2026-12-21。任务：M92（worktree `wt-92`，分支 `feat/minusoperator-binary-and-unary-minus-che`，
base `dev`）。本片修复 M88（STEP-0749）在 `docs/evidence/m23/step-0749-m88-text-concat-and-replace-parity.md`
§3.1 登记的**同类分歧**：二元 `-` 与一元 `-` 通过 `sico check`（exit 0）却失败 `sico build`（exit 2，
`unsupported core expression`）。检查器未建模二元/一元 `-`，一律返回 `unknown` 放行；lowerer 再以
`unsupported core expression` 拒绝。两处都违反 AGENTS.md §3 的「分别验证 check/build/run、优先类型化拒绝、
禁止隐藏回退或语义漂移」与「没有构造可通过 check 却失败 build」。

范围：`crates/sico-semantics/**`、`crates/sico-ir/**`、`crates/sico-codegen-wasm/**`、
`tests/end-to-end/**`、`tests/language-matrix/**`、`docs/evidence/m23/**`（本证据）。

---

## 1. 判决：每个构造选最小诚实结果 —— 除 `-N` 字面量外均在 `check` 阶段类型化拒绝

| 构造 | 旧行为（pre-fix 二进制） | 新行为 | 诊断 |
|---|---|---|---|
| `"a" - "b"`（Text − Text） | check exit 0 → build exit 2（`unsupported core expression at bytes 39..48`） | **check 类型化拒绝** | `E2001 TYPE_MISMATCH`「`expected I64.checked_sub or U64.checked_sub, found the - operator`」，span 存在 |
| `5 - 3`（Int − Int） | check exit 0 → build exit 2（`… bytes 38..43`） | **check 类型化拒绝** | 同上 |
| `true - false`（Bool − Bool） | check exit 0 → build exit 2（`… bytes 39..51`） | **check 类型化拒绝** | 同上 |
| `5 - "a"`（混合操作数） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 同上 |
| `Point(x:1,y:2) - Point(x:3,y:4)`（record） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 同上 |
| `I64.literal(5) - I64.literal(3)`（同宽 I64） | check exit 0 → build exit 2（`unsupported call target I64.literal(5)-I64.literal at bytes 38..69`） | **check 类型化拒绝** | `E2001`「`expected I64.checked_sub, found unchecked -`」（RFC-0003，与 M88 `+` 的 `checked_add` 判决同构） |
| `U64.literal(5) - U64.literal(3)`（同宽 U64） | check exit 0 → build exit 2（`unsupported call target U64.literal(5)-U64.literal at bytes 38..69`） | **check 类型化拒绝** | `E2001`「`expected U64.checked_sub, found unchecked -`」 |
| `-"a"`（一元 − Text） | check exit 0 → build exit 2（`… bytes 39..43`） | **check 类型化拒绝** | 同二元减号（`… found the - operator`） |
| `-a`（一元 − Int 变量） | check exit 0 → build exit 2（`… bytes 50..52`） | **check 类型化拒绝** | 同上 |
| `-true`（一元 − Bool） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 同上 |
| `-I64.literal(3)`（一元 − 固定宽字面量调用） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 同上 |
| `a - b - c`（链式二元 −） | check exit 0 → build exit 2（同类） | **check 类型化拒绝** | 1 条 `E2001`（span 落在最内层 `-`，见 §3.1） |
| `-5`（一元 − Int 字面量） | check exit 0 → build exit 2（`… bytes 38..40`） | **保持可执行（build 通道修复）** | — |
| `-5 + 3` | check exit 0 → build exit 2（`… bytes 38..40`） | **保持可执行（build 通道修复）** | — |
| `I64.checked_sub(I64.literal(5), I64.literal(-8))`（对照） | check exit 0 → build exit 0 | 不变（仍支持） | — |

### 1.1 为什么拒绝而非实现

- **`-` 没有 IR 操作**：`sico-ir` 的 `Operation` 只有 `AddInt`（`+` 的 Int 形式）与固定宽
  `CheckedSub`（`I64/U64.checked_sub` intrinsic）；二元 `-` 的 lowerer 路径不存在
  （`crates/sico-ir/src/lower/expr.rs` 只处理 `top_level_position(tokens, TokenKind::Plus)`），
  所以下一层一律落入 `unsupported core expression`。
- **没有任何文档、矩阵行或 RFC 声称 `-` 是二元/一元运算符**：`docs/user-guide/LANGUAGE-BASICS.md`
  的最小可运行示例只有 `40 + 2`（`+`）；`tests/language-matrix/application-profile-v0.json` 没有
  减号行，其 `fixed-width-arithmetic` 行明确以**方法**形式承载减法（`I64/U64 checked_add/checked_sub/…`）；
  `docs/plans`、`docs/rfc`、`docs/adr` 全库检索无「arithmetic operator / subtraction / minus operator」
  表述。
- **冻结语料从未用过运算符减号**：全库 `.sico` 检索，`-` 只出现为 `I64.literal(-N)`/`U64.literal(-N)`
  的**参数形式**（`checked-mul-div.sico`、`list-i64-sort.sico`、`m27-*.sico` 等）；没有二元 `-`，
  也没有作用于表达式的一元 `-`。
- 因此**没有证据支持实现**：新增 `SubInt`/`NegInt` 会是「没有语料、没有文档、没有 RFC 消费者」的
  新可执行面，与「保持支持矩阵真实」冲突。与 M88 对不支持形态的处理一致：**把拒绝从 build 通道移到
  check 通道**，而不是静默降级或原生逃生门。
- **`-N` 是唯一保留的减号形态**：`-5` 是 Int 常量取负（`checker.rs` 的 `[minus, integer]` 分支折叠为
  负 `Int`，与冻结语料的 `literal(-N)` 同源）。它此前**也**通过 check 却失败 build，属同一分歧类。
  本片在 lowerer 侧补一条最小规则（`-5` → `ConstInt("-5")`，与既有固定宽字面量取负路径同构），使该
  形态在 build 通道落地；不需要新 IR 操作（`ConstInt` 已按 `i64` 解析，见
  `crates/sico-codegen-wasm/src/script_emit.rs` 的 `ConstInt` 分支）。
  注意：`-N` 不能改为在 check 拒绝 —— 检查器对**所有**调用参数统一走 `infer_expression`
  （`checker.rs` 的 `infer_call` 分支），若在表达式层拒绝 `-N`，冻结语料的 `I64.literal(-8)` 会连带
  失败。

## 2. 修复前复现（pre-fix 二进制，`wt-92/target/debug/sico.exe` 在改动前构建）

| 源 | `sico check` | `sico build` |
|---|---|---|
| `function main() returns Text: return "a" - "b"` | exit 0 | exit 2：`unsupported core expression at bytes 39..48` |
| `function main() returns Int: return 5 - 3` | exit 0 | exit 2：`unsupported core expression at bytes 38..43` |
| `function main() returns Bool: return true - false` | exit 0 | exit 2：`unsupported core expression at bytes 39..51` |
| `function main() returns Text: return -"a"` | exit 0 | exit 2：`unsupported core expression at bytes 39..43` |
| `function main() returns Int: return -5` | exit 0 | exit 2：`unsupported core expression at bytes 38..40` |
| `function main() returns Int: let a = 5 / return -a` | exit 0 | exit 2：`unsupported core expression at bytes 50..52` |
| `function main() returns Int: return -5 + 3` | exit 0 | exit 2：`unsupported core expression at bytes 38..40` |
| `function main() returns I64: return I64.literal(5) - I64.literal(3)` | exit 0 | exit 2：`unsupported call target I64.literal(5)-I64.literal at bytes 38..69` |
| `function main() returns U64: return U64.literal(5) - U64.literal(3)` | exit 0 | exit 2：`unsupported call target U64.literal(5)-U64.literal at bytes 38..69` |
| `function main() returns Int: return 40 + 2`（M88 对照） | exit 0 | exit 0 |

即 M88 §3.1 的四个探针全部复现，且操作数矩阵内**所有**二元/一元减号形态（除 `-N` 字面量）都是
「check 通过、build 失败」。

## 3. 修复后行为（同一批源，同一 `wt-92` 二进制重建后）

关键事实：`lower_core` 先跑语义检查，失败即返回 `CoreLowerError::Semantic(...)`
（`crates/sico-ir/src/lower.rs`），不到达 IR 校验或 codegen。因此修复后，**本片范围内的减号构造**
在 check 与 build 两通道**以同一 `E2001` 诊断一致拒绝**，不再出现「check 通过、build 失败」。

| 源 | `sico check` | `sico build` | 一致 |
|---|---|---|---|
| `"a" - "b"`（Text） | exit 1：`E2001 …:2:10 expected I64.checked_sub or U64.checked_sub, found the - operator` | exit 1：同一诊断 | ✅ 同诊断 |
| `5 - 3`（Int） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `true - false`（Bool） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `5 - "a"`（混合） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `Point(x:1,y:2) - Point(x:3,y:4)`（record） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `I64.literal(5) - I64.literal(3)` | exit 1：`E2001 …:2:10 expected I64.checked_sub, found unchecked -` | exit 1：同上 | ✅ 同诊断 |
| `U64.literal(5) - U64.literal(3)` | exit 1：`E2001 …:2:10 expected U64.checked_sub, found unchecked -` | exit 1：同上 | ✅ 同诊断 |
| `-"a"`（一元 Text） | exit 1：`E2001 …:2:10 …found the - operator` | exit 1：同上 | ✅ 同诊断 |
| `-a`（一元 Int 变量） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `-true`（一元 Bool） | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `-I64.literal(3)` | exit 1：同上 | exit 1：同上 | ✅ 同诊断 |
| `a - b - c`（链式） | exit 1：`E2001 …:5:14 …found the - operator` | exit 1：同上 | ✅ 同诊断 |
| `-5`（一元 Int 字面量） | **exit 0** | **exit 0**（产出 `.wasm`） | ✅ |
| `-5 + 3` | **exit 0** | **exit 0**（产出 `.wasm`） | ✅ |
| `I64.checked_sub(I64.literal(5), I64.literal(-8))`（对照） | exit 0 | exit 0 | ✅ |

### 3.1 链式减号的诊断取舍

`a - b - c` 只报 1 条 `E2001`，span 落在最内层 `-`（`b - c`）：内层拒绝后内层返回 `unknown`，
外层因 `right.is_unknown()` 而不再补发。这与 M88 `+` 的非 `Int` 分支同一形状（未知操作数不重复产出
诊断），且满足本片不变式（**该构造通过不了 check**）。若需要「每个减号各报一条」，是诊断密度的
独立取舍，不在本片范围。

## 4. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `crates/sico-semantics/src/checker.rs` | 修改 | `infer_expression` 新增二元 `-` 分支（`top_level_kind(Minus)` 且 index > 0，同宽 I64/U64 走 `expected <T>.checked_sub, found unchecked -`，其余走 `expected I64.checked_sub or U64.checked_sub, found the - operator`）与一元 `-` 分支（非 `[minus, integer]` 形态），均在 check 阶段以 `E2001` 类型化拒绝并给出表达式 span |
| `crates/sico-ir/src/lower/expr.rs` | 修改 | `expression` 新增 `-N` 规则：二元组 `[Minus, Integer]` → `Operation::ConstInt("-N")`，与既有固定宽字面量取负路径同构，闭合 `-5` 的 build 分歧 |
| `crates/sico-codegen-wasm/tests/check_build_parity.rs` | 修改 | 新增 5 个 check/build 对齐矩阵测试（正/负 + 对照），共用 `assert_minus_refusal` 断言 helper；文件头 doc comment 同步 M92 |
| `tests/language-matrix/application-profile-v0.json` | 修改 | `refused` 新增 `unchecked-minus-operator`（`check:false/build:false/run:false`，`refusal` 记录 `E2001` 与两种消息，`step` 为 STEP-0752，`notes` 记录 `-N` 常量形态仍可执行与 `*`/`/` 属词法器类） |
| `docs/evidence/m23/step-0752-m92-minus-check-build-parity.md` | 新增 | 本证据 |

未改：`crates/sico-semantics` 的 `[minus, integer]` 分支（`-N` 折叠语义不变）；`I64/U64.literal`
的固定宽字面量取负路径（`lower/expr.rs` 的 `call` 分支）；`sico-ir` 的 `Operation` 枚举
（**不新增** `SubInt`/`NegInt`，见 §1.1）；`diagnostics/catalog.json`（复用既有 `E2001`）；
`runner/**`；`tests/end-to-end/**` 的既有夹具（本片未新增 e2e 夹具，见 §7）；PowerShell 守卫与
`tools/verify.ps1` 未动。

## 5. 验证命令与结果

运行环境：Windows 主机；根 workspace 工具链 GNU `1.100.0-x86_64-pc-windows-gnu`；
`cargo` = `%USERPROFILE%\.cargo\bin\cargo.exe`。

| # | 命令 | 结果 |
|---|---|---|
| A | `cargo test -p sico-codegen-wasm --test check_build_parity` | **EXIT 0**：12/12 通过（M88 的 7 个 + M92 新增 5 个：二元减号拒绝、同宽 checked_sub 拒绝、一元减号拒绝、`-5` 常量仍可 check+build、`literal(-8)` 参数形态仍可 check+build） |
| B | `cargo test -p sico-codegen-wasm -p sico-semantics -p sico-ir` | 见 §5.1（实跑记录） |
| C | `tools/validate-step-0131.ps1` | **OK**（矩阵新增行通过 schema/step/rfc 与既有断言） |
| D | `tools/verify.ps1 -Scope core` | 见 §5.1（实跑记录） |

探针数据均由 `wt-92/target/debug/sico.exe`（本片改动后重建）逐条驱动，退出码与诊断文案见 §2/§3。

### 5.1 实跑记录

- **B**：`cargo test -p sico-codegen-wasm -p sico-semantics -p sico-ir` → **EXIT 0**
  （codegen-wasm 全量含 Wasm 快照确定性、semantics lib + 集成、ir lowering/快照）。
- **D**：`tools/verify.ps1 -Scope core` → **VERIFY_OK**（exit 0）。
  `cargo fmt --all -- --check` ✓、`cargo clippy --workspace --all-targets --all-features -- -D warnings` ✓、
  `cargo test`（workspace，per-binary bounded）**115 通过 / 0 失败 / 0 超时，of 115 二进制**（287.5s）、
  `tools/validate-module-boundaries.ps1` → `MODULE_BOUNDARIES_OK`（31 packages，4 exceptions）。
  `target/verify-logs/verify-core-20261221-194114.log`。

  **达到 VERIFY_OK 前，本片经历了两次环境性失败，均与源码无关，如实记录：**
  1. **pre-flight 无网络**：`ensure-wasmtime.ps1` 尝试下载 wasmtime 失败（主机无外网）。解决：从主检出
     `target/tooling/` 复制 `wasmtime-v46.0.1-x86_64-mingw/` 到本 worktree 的 `target/tooling/`（gitignored，
     不提交）。
  2. **首次 `cargo test` 构建 exit=101（磁盘满）**：D: 盘在链接 sico-cli/sico-ecosystem/
     sico-ui-renderer-d2d/sico-third-party-pilot 测试二进制时剩余 9.8 MB，多个与减号**无关**的 crate
     「could not compile」（纯磁盘满，非源码错误）。解决：删除**已合并任务** M88 的 worktree 构建缓存
     （`wt-88/target/`，gitignored，释放约 13 GB；未触碰其源码、证据或已提交状态），随后重跑
     **VERIFY_OK**。D: 全程在 91% 使用率下完成。
  3. **clippy `doc-markdown`**（本片测试文件内）：`-D warnings` 对
     `check_build_parity.rs:253` 的 `E2001 TYPE_MISMATCH`（未加反引号）报错，已改为反引号形式并复跑通过。
  4. **runner 二进制 stand-in**：`runner/sico-runner/` 为独立 workspace，其 `target/debug/sico-runner.exe`
     由主检出复制（gitignored），以满足 `crates/sico-cli` 的 6 个 runner 测试二进制；验证期间未重建
     runner（本片不改 `runner/**`）。

  这些均为环境适配（gitignored 产物），不进入提交；源码/证据未因此降级。

## 6. 诚实性核对与证据标签

- **`internal-fixture`**：A/B 在 crate 内用真实 `analyze`/`lower_core`/`compile`/
  `compile_script_program` 驱动最小源与既有端口，判决由可复现测试证明。
- **无隐藏回退 / 无语义漂移**：12 个减号形态中 10 个是**类型化拒绝**（`E2001`），没有静默降级或
  原生逃生门；拒绝的构造现在在 check 通道即被拦截，build 通道以同一诊断拒绝（`Semantic`）。
  `-5` 是 build 通道修复（不是拒绝），使「`-` 通过 check 却失败 build」的最后一个形态闭合。
- **诊断与 span 稳定**：全部复用既有 `E2001 TYPE_MISMATCH`（消息模板
  `expected {expected}, found {found}`，已在 `diagnostics/catalog.json` 登记；本片未新增诊断码，
  因本片范围不含 `diagnostics/**`）。span 来自表达式 range，测试断言 `source.span(range)` 存在。
  未注册 `sico-diagnostics::action_hint`（`sico explain E2001` 返回「no action hint registered」，
  与既有 `E2001` 用法一致；hint 表为增量登记）。
- **确定性**：检查器分支无目录序/哈希依赖；同输入同输出（A 断言 `compile` 两次字节一致）。
- **红线核对**：`runner/**`、PowerShell 守卫与 `tools/verify.ps1` 未改。`examples/**` 全程未触碰
  （其 `+` 迁移由 M93 负责，不在本片范围）。`tests/end-to-end/**` 未新增/未修改夹具（见 §7 说明）。

## 7. 未运行项 / 范围外 follow-up（如实陈述）

- **`run` 通道**：本片 in-scope 测试验证 check + build（`analyze`/`lower_core`/`compile`/
  `compile_script_program`）与 Wasm 校验，**未**新执行 host runner（与 M88 §5/§7 一致）。
  被拒绝的构造无 run 语义（check 通道即拦截）。仍支持的构造（`40 + 2`、`sico.text.concat`、
  `-5` 常量、`literal(-N)` 参数形态）的 run 由既有 e2e/runner 语料覆盖（`tests/end-to-end/`
  的标量路径与 `literal(-N)` 使用者，如 `checked-mul-div.sico`、`m27-*.sico`）；`sico run` 需要
  script-v0 的 `record ScriptInput` 显式声明，裸 `main() returns Int` 不能直接跑，故 `-5` 的
  run 未在此单独实跑。
- **`tests/end-to-end/**` 未新增夹具**：本片的拒绝形态以 crate 内最小源 + `assert_minus_refusal`
  固化，`-N`/`literal(-N)` 的可执行面由既有 e2e 语料与矩阵行背书。若后续需要「减号拒绝面」的
  e2e 负例夹具（类似 `record-refusal-*.sico` 的形状），是独立 follow-up。
- **`docs/user-guide/TROUBLESHOOTING.{md,en.md}`**：M88 曾把 `sico.text.replace` 的 build 拒绝措辞
  同步为 check 拒绝。本片未改该文件（不在本片范围，且其未记载减号拒绝面）；若 owner 希望把减号
  拒绝纳入用户指南排错表，是单行 follow-up。
- **`docs/reports/m23-exit-audit-2026-10-21.md`** 等历史审计：按 M88 §7 的历史快照原则保留原措辞，
  不做 post-dated 改写。
- **链式 `a - b - c` 的诊断密度**：见 §3.1，如需每个减号各报一条，是独立取舍。
- **若 owner 决定实现 `-`**（新增 `SubInt`/`NegInt`）：需同时改 `sico-ir`（`Operation` 枚举、
  binary 编解码、类型检查）、lowerer、codegen（`script_emit.rs` 的 `I64Sub` 路径）、检查器与矩阵，
  并补语料消费者；本片按 §1.1 的证据判定取最小诚实路径（拒绝），故不实现。