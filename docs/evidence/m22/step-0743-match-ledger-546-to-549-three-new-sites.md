# STEP-0743 — M22 match 账本 546→549：定位 STEP-0740 三个新增站点并进入 pending（含 354 站闭包摘要陈旧的重测阻塞）

日期：2026-12-17。任务：M72（分支 `feat/match-ledger-freshness-locate-the-three`，worktree `wt-72`，dev base `27e123a`，账本冻结点 `d65e828`）。承接 owner 路线 `docs/plans/strategy-review-replan-v1.md` §10 WP0-A 第一项：「查明 match 账本从 546 到 549 的三个新增站点，按既有 census 流程恢复新鲜度；不得只改期望数字掩盖差异。新站点先进入 `pending`，只有真实固件测量后才能取得 verdict。」本记录是**证据/账本恢复步**，不是门翻转：账本已恢复到 549 站（3 站 pending、其余保持原测量），但 **`-Scope match` 仍红**——STEP-0740 对 `parser.sico` 的改动使 **354 站 / 54 组的闭包摘要陈旧**，需按 STEP-0729 §5.1.1 的受影响集口径以真实固件重测，本步未运行固件测试（见 §6/§7）。

## 0. 结论摘要

- **三个新增站点已精确定位**（§3），全部来自 **STEP-0740（M39 / T2-g3，commit `3cee1b8`，合并 `7910e61`）**：`d65e828..HEAD` 内唯一触碰 `selfhost/parser.sico` 的提交就是它，故其两臂（Arm A/B）引入全部三个新守卫。
- **三个站点已按 census 流程进入 `pending`**（`LEDGER_WRITTEN sites=549 pending=3`），**无任何伪造测量**：`source_sha256` / `ir_sha256` / `component_sha256` / `measurement_epoch` 全空。
- **发现并修复 census 脚本一个真实的身份错配缺陷**（§4）：同函数内序号（ordinal）前移时，旧逻辑把 `previous.get(key)` 的测量**盲目继承给不同站点**——新站点会错误继承相邻旧站点的 verdict（= 伪造测量），而真正前移的已测站点反被置为 pending（= 丢失证据）。这是「只改期望数字掩盖差异」的隐蔽形态。已改为**按 head 配平**（key 仅在同 head 时认领；否则按 head 重新归巢）。
- **`--check` 新增 pending 通道**（§5）：`verdict == "pending"` 且无任何 digest/epoch 的记录被接受；若 pending 记录被塞入测量（= 伪造），`--check` 以 `pending-carries-measurement` 点名拒绝（§5.2 revert-red 证明）。
- **遗留阻塞（本步不修，报明）**：`--check` 仍 `LEDGER_STALE sites=549 reasons=354`，全部为 `closure-digest`（54 组 / 354 站，全部在 `parser.sico`）。STEP-0740 改动 `parser.sico` 使这些组的闭包摘要不再匹配当前 S；按 STEP-0729 §5.1.1 的教训（受影响集不能只凭 digest 界定，须以真实固件全量实测为准），恢复绿需要固件测试 `sico_compiler_reproduces_the_frozen_match_site_ledger` 对受影响集重测 + `census --update`。**本步未运行固件测试**（AGENTS.md / 任务红线：不为新站点跑自举编译器取 verdict）。
- **`docs/STATUS.md` 已对账**：546 站 / 136 组 → **549 站 / 136 组**（`epoch=sico-m22-match-harness-v1`），并如实注明 3 站 pending + 354 站 / 54 组闭包摘要陈旧、其余 82 组保持新鲜。

## 1. 复现（原失败）

命令（统一验证入口，Python 经 `tools/ensure-python.ps1` 解析为 `C:\Users\Sunjy\AppData\Local\Microsoft\WindowsApps\py.exe`）：

```powershell
.\tools\verify.ps1 -Scope match
```

- 结果：`[FAIL] match ledger freshness (offline) (exit=1, 0.6s)`，日志 `target\verify-logs\verify-match-*.log`，失败尾：`CENSUS_MISMATCH expected=546 actual=549`。**exit 1**。
- 直跑 `py tools/census-m22-match-sites.py --check` 同判：`CENSUS_MISMATCH expected=546 actual=549`，exit 1。

## 2. 计数来源与方法

census 规则（`tools/census-m22-match-sites.py`）：`selfhost/*.sico` 中每个 head 为 `U64.checked_add` 的**顶层** `match` 语句（嵌套于其它 match case 体内者不计入），任一参数个数。

**方法**（`git archive d65e828 selfhost` 冻结树 + HEAD 工作树分别跑 `enumerate_sites()`，按 `path:function:ordinal` 键做差集）：

- 冻结树（`d65e828`，账本冻结点）＝ **546 站**；HEAD＝ **549 站**；HEAD−冻结＝ **恰 3 键**，冻结−HEAD＝ **0 键**。
- 与旧账本 546 键差集：**3 新键 / 0 移除键**。三站全部在 `parser.sico`。

## 3. 三个新增站点（逐站定位）

| 键 | 行 | 函数 | head | STEP-0740 臂 | 语义 |
|---|---|---|---|---|---|
| `parser.sico:stc_call_operand_packed:3` | **13159** | `stc_call_operand_packed`（声明 13054，17 参） | `U64.checked_add(scco_int_off, sico.bytes.length(sico.text.encode(scco_atom)))` | **Arm A** | 裸整数字面量实参的 `const_int` 指令端偏移（`is_canonical_magnitude` 分支） |
| `parser.sico:stc_call_operand_packed:4` | **13177** | `stc_call_operand_packed` | `U64.checked_add(scco_bool_off, sico.bytes.length(sico.text.encode(scco_atom)))` | **Arm A** | 裸布尔字面量实参的 `const_bool` 指令端偏移 |
| `parser.sico:straight_environment_operand_pack:5` | **26004** | `straight_environment_operand_pack`（声明 25868，12 参） | `U64.checked_add(seop_int_off, sico.bytes.length(sico.text.encode(seop_atom)))` | **Arm B** | 裸整数字面量操作数的 `const_int` 指令端偏移（`is_canonical_magnitude(seop_atom)` 分支，`scalar_const_instruction_json(base,"int",...)`） |

**引入提交**：`git blame` 行 26004 → `3cee1b8`（2026-12-17 08:23，STEP-0740 裸 int/bool 单 token user-call 操作数分类）；`git log d65e828..HEAD -- selfhost/parser.sico` → 唯一提交 `3cee1b8`。行 13159 / 13177 亦由 `3cee1b8` 的 Arm A 新增。行 13272 / 13278（`scco_value`/`scco_consumed` 累加）的 blame 是 2026-10-23 旧提交，但它们是**既有站点**，只因 Arm A 在其前插入两守卫而**序号前移**（见 §4），非新增。

**为何冻结集增长**：`3cee1b8`（STEP-0740，M39 T2-g3）在 `stc_call_operand_packed` 插入两处 `checked_add`（裸 int / 裸 bool 实参端偏移），在 `straight_environment_operand_pack` 插入一处（裸 int 操作数端偏移）。该 STEP 的权威 parity 重测证明其语义移动 0 行（step-0740 §5.3），但**源级 `checked_add` 站点数**是结构量，三处新守卫必然 +3。

## 4. census 脚本身份错配修复（ordinal 前移）

**现象**：`stc_call_operand_packed` 的站点在冻结树与 HEAD 的 ordinal 不同——冻结 ord `:3`＝`scco_inner_close_off`（行 13165）、`:4`＝`scco_value`（13224）、`:5`＝`scco_consumed`（13230）；HEAD ord `:3`＝`scco_int_off`（13159）、`:4`＝`scco_bool_off`（13177）、`:5`＝`scco_inner_close_off`（13212）、`:6`＝`scco_value`（13272）、`:7`＝`scco_consumed`（13278）。

**旧逻辑缺陷**：`removed` 只收集「键不在新键集」的记录；同函数序号前移时**无任何键被移除**，`moved_by_head` 为空；随后 `old = previous.get(key)` 按序号盲取——`stc:3` 取到 `scco_inner_close_off` 的测量（**赋给新站 `scco_int_off` = 伪造测量**），`stc:6`/`:7` 取不到（→ pending，**丢失 `scco_value`/`scco_consumed` 的实测**）。一次改期望数字就同时「掩盖差异」并「丢证据」。

**修复**（`tools/census-m22-match-sites.py`）：key 仅在「记录 head == 站点 head」时被**认领**；其余记录视为**位移**，按 head 重新归巢（head 跨序号前移、跨函数拆分均稳定）；找不到同 head 记录的站点才是真正新站 → `pending`。

**验证**（重放配平，逐站打印）：`stc:3`（int_off）→ `pending`；`stc:4`（bool_off）→ `pending`；`stc:5`（inner_close）→ 继承自身 `FuelExhausted` 实测；`stc:6`（value）→ 继承自身实测；`stc:7`（consumed）→ 继承自身实测；`straight_environment_operand_pack:5`（int_off）→ `pending`。即：**三个真实新站全部 pending，三个序号前移的已测站全部保住自身 verdict**。

## 5. pending 通道与 `--check`

### 5.1 语义

`verdict == "pending"` 表示「站点存在但从未测量」。诚实状态必须**不带任何测量**：`source_sha256` / `ir_sha256` / `component_sha256` / `measurement_epoch` 全空、`note` 空。`--check` 对 pending 记录只验证「确无测量」，不要求 digest/epoch 匹配当前 S（未测即无证据可比）；若 pending 记录被塞入任一测量字段，报 `pending-carries-measurement`。

同时，重写路径对 `pending` 强制清零四个测量字段与 note，使账本再生成幂等——即使旧记录被损坏成「pending + 假测量」，再生成也不继承损坏，`--check` 点名损坏而非固化它。

### 5.2 revert-red 证明（gate 真实）

| 状态 | 操作 | `--check` 结果 |
|---|---|---|
| 诚实基线 | 账本 549 站 / 3 pending | `LEDGER_STALE sites=549 reasons=354`（全部 `closure-digest`，STEP-0740 源移动，见 §6） |
| **红** | 将 MS-244（`stc_call_operand_packed:3`，pending）改为 `verdict=ir-equal+component-equal` + 填满四 digest + epoch（= 伪造测量） | `LEDGER_STALE sites=549 reasons=359`（多出 5 条：`:verdict` `:source_sha256` `:ir_sha256` `:component_sha256` `:measurement_epoch` 字段失配 + `pending-carries-measurement`） |
| **红** | 将 MS-244 保持 `verdict=pending` 但填入 `source_sha256`+`measurement_epoch`（= pending 携带测量） | `LEDGER_STALE sites=549 reasons=355`，点名 `parser.sico:stc_call_operand_packed:3:pending-carries-measurement` |
| **恢复** | `cp` 回诚实基线 | `LEDGER_STALE sites=549 reasons=354`（与基线逐条一致） |

即：**gate 能识别「改期望数字掩盖差异」的两种形态（伪造 verdict / pending 携带测量），恢复后回到确定性基线**。本步未能在「伪造后恢复显示绿」上闭环——基线本身因 §6 的 354 条闭包摘要陈旧而红，非本步引入。

## 6. 第二重陈旧（计数检查遮蔽的）

`--check` 的计数守卫（`len(sites) != EXPECTED_SITES`）在 digest 循环**之前**短路，故原失败只报 `CENSUS_MISMATCH`，**遮蔽了更深的陈旧**。恢复计数后暴露：

- **354 站 / 54 组**的 `source_sha256` 不再匹配当前 S（全部 `parser.sico`），`--check` 报 `closure-digest`（每站一条）。原因：`3cee1b8`（STEP-0740）改动 `parser.sico`，使这些组的**闭包文本**改变 → 闭包 digest 改变；而账本记录的 digest 是冻结点 `d65e828` 的。54 组中 2 组（`stc_call_operand_packed`、`straight_environment_operand_pack`）含 3 个新 pending 站。
- 其余 **82 组 / 192 站** digest 逐字节未动、非 pending，**保持新鲜**（`--check` 未报）。

**为何不可只重算 digest**：闭包 digest 是「该 verdict 是在哪个源上测得的」的凭据。源改动后，旧 verdict 对当前 S 无证据（STEP-0740 的守卫可能改变同闭包内其它站点的 IR 判定），重算 digest 而不重测＝声称「新源上同 verdict」＝语义漂移降级，AGENTS.md 明令禁止。

**为何不可只按 digest 界定受影响集**：STEP-0729 §5.1.1 的已记录教训——「`source_sha256` 覆盖的是主体源码，不是被编译的 guest；『受影响集 = digest 过期』判据无法发现『主体源未动但冻结 verdict 是坏采样』的组」，故受影响集须以**真实固件全量实测**为准。STEP-0729 r2 正是以全量 136 组确定性实测重冻结（2966.94s 并行 leg + 12 组串行边界 1272.92s）。

**恢复绿的测量**：对受影响集（按 STEP-0729 §5.1.1 口径至少含全部 digest 陈旧组 + 全部历史不稳定/真值错组，r2 实际是全量 136 组）跑固件测试 `sico_compiler_reproduces_the_frozen_match_site_ledger`（写 `%TEMP%\sico-m22-match-coverage\actual.json`），再 `py tools/census-m22-match-sites.py --update` → `--check`。该测试运行自举编译器（每组 IR 轴 ~25s + Component 轴 ~195-213s，全量约 50 分钟）。

## 7. 未做与诚实判读

- **未运行固件测试 / 未跑自举编译器**：任务红线「不为新站点运行自举编译器取 verdict」；§6 的重测是恢复 `-Scope match` 绿的必需测量，本步只记录所需测量，不虚构。因此 **`-Scope match` 仍红**（`LEDGER_STALE reasons=354`），exit 1。账本保持「549 站 / 3 pending / 354 站陈旧」的诚实态。
- **未改任何门值**：门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO；M22 overall 仍 NO-GO。未改 `runner/`、`crates/`、冻结语料、闭包定义（`MATCH_CLOSURE_FUNCTION_LIMIT=256` / `MATCH_CLOSURE_BYTE_LIMIT=1MiB` 未动）。
- **未跑根 workspace 全量**（`-Scope core` / `ui` / `runner`）：本步只改 1 个 guest 源相关的 census 脚本 + 账本 + STATUS；census 是离线纯 Python 检查，不涉及 Rust 构建。
- **未改写历史报告**：`docs/evidence/m22/step-07xx` 既有记录保持原文。
- **`docs/plans/strategy-review-replan-v1.md` 未动**（owner 计划，任务外；只读引用）。

## 8. 验证清单（本机，Windows）

| 命令 | 结果 |
|---|---|
| `tools/verify.ps1 -Scope match`（基线前，546 账本） | `[FAIL]` `CENSUS_MISMATCH expected=546 actual=549`，exit 1 |
| `py tools/census-m22-match-sites.py --check`（基线前） | `CENSUS_MISMATCH expected=546 actual=549`，exit 1 |
| `py tools/census-m22-match-sites.py`（重写，进 pending） | `LEDGER_WRITTEN sites=549 pending=3 measured=34 adopted_legacy=0`，exit 0 |
| `py tools/census-m22-match-sites.py --check`（恢复后） | `LEDGER_STALE sites=549 reasons=354`，exit 1（全部 `closure-digest`） |
| `tools/verify.ps1 -Scope match`（恢复后） | `[FAIL]` `LEDGER_STALE sites=549 reasons=354`，exit 1 |
| `py -m py_compile tools/census-m22-match-sites.py` | 通过（SYNTAX_OK） |
| revert-red 三种形态（§5.2） | 359 / 355 / 恢复 354，均如列 |
| `git diff --check` | 干净（exit 0） |
| `tools/verify.ps1 -Scope docs` | 见 §9 |

> `measured=34` 为 `load_actuals()` 读到的临时 `actual.json` 条目数（既有遗留报告，`--update` 未传故不消费），非本次测量。

## 9. `-Scope docs`（统一验证入口）

```powershell
.\tools\verify.ps1 -Scope docs
```

结果：**exit 0**（`VERIFY_OK scope=docs`）。步骤：`validate-step-0124`、`validate-v1-version-single-source`、`user-guide switcher`、`status-truth guard`、`git diff --check` 全部 `[PASS]`。详见本次运行日志 `target\verify-logs\verify-docs-*.log`。

## 10. 开放 follow-up（不在本步内）

1. **恢复 `-Scope match` 绿**：对 §6 受影响集（至少 54 组 digest 陈旧 + 全部历史不稳定/真值错组；r2 口径为全量 136 组）跑固件测试 + `census --update`。需要运行自举编译器，属独立测量步。
2. **其余「546 站」陈旧引用**（本步范围外，未改）：`docs/handoff-m22.md:14`、`docs/ledger/m22-plan-log.md:18/44`、`docs/plans/M22-compiler-self-host.md:19`、`docs/reports/dual-implementation-register-v1.md:5/35`、`docs/evidence/m22/step-0725-*.md`（历史报告原文保留）。这些属 WP0-A 后续「同步 M22 最新裁决传播」，非本步 match 账本范围。
3. **`selfhost/match-component-coverage-v1.json` 的 3 个 pending 站**：取得 verdict 的唯一途径是固件测试对 `stc_call_operand_packed` / `straight_environment_operand_pack` 两组的实测；此前它们保持 pending 是诚实态。
