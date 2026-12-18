# STEP-0743 — M22 match 账本 546→549：定位 STEP-0740 三个新增站点并进入 pending（含 354 站陈旧的重测阻塞与固件测试前置）

日期：2026-12-17。任务：M72（分支 `feat/match-ledger-freshness-locate-the-three`，worktree `wt-72`，dev base `27e123a`，账本冻结点 `d65e828`）。承接 owner 路线 `docs/plans/strategy-review-replan-v1.md` §10 WP0-A 第一项：「查明 match 账本从 546 到 549 的三个新增站点，按既有 census 流程恢复新鲜度；不得只改期望数字掩盖差异。新站点先进入 `pending`，只有真实固件测量后才能取得 verdict。」本记录是**证据/账本恢复步**，不是门翻转：账本已恢复到 549 站（3 站 pending、其余保持原测量），但 **`-Scope match` 仍红**——STEP-0740 对 `parser.sico` 的改动使 **354 站 / 54 组陈旧**（329 站 / 53 组闭包摘要 + 25 站 / 1 组 `bound-reason`，见 §0/§6），需按 STEP-0729 §5.1.1 的受影响集口径以真实固件重测，本步未运行固件测试（见 §6/§7）。

## 0. 结论摘要

- **三个新增站点已精确定位**（§3），全部来自 **STEP-0740（M39 / T2-g3，commit `3cee1b8`，合并 `7910e61`）**：`d65e828..HEAD` 内唯一触碰 `selfhost/parser.sico` 的提交就是它，故其两臂（Arm A/B）引入全部三个新守卫。
- **三个站点已按 census 流程进入 `pending`**（`LEDGER_WRITTEN sites=549 pending=3`），**无任何伪造测量**：`source_sha256` / `ir_sha256` / `component_sha256` / `measurement_epoch` 全空。
- **发现并修复 census 脚本一个真实的身份错配缺陷**（§4）：同函数内序号（ordinal）前移时，旧逻辑把 `previous.get(key)` 的测量**盲目继承给不同站点**——新站点会错误继承相邻旧站点的 verdict（= 伪造测量），而真正前移的已测站点反被置为 pending（= 丢失证据）。这是「只改期望数字掩盖差异」的隐蔽形态。已改为**按 head 配平**（key 仅在同 head 时认领；否则按 head 重新归巢）。
- **`--check` 新增 pending 通道**（§5）：`verdict == "pending"` 且无任何 digest/epoch 的记录被接受；若 pending 记录被塞入测量（= 伪造），`--check` 以 `pending-carries-measurement` 点名拒绝（§5.2 revert-red 证明）。
- **重写新增降级守卫**（§5.3/§5.4）：此前已测量的站点不得被重置回 `pending`（否则真实证据被静默抹除而离线 gate 照绿）。两类降级以 `CENSUS_DOWNGRADE` 类型化拒绝；**r2 加固**：提交基线不可用时不再静默 fail-open，改向 stderr 打印 `CENSUS_BASELINE_UNAVAILABLE <reason>` 并默认拒绝（显式 `--baseline-optional` 才可继续），head 回退限定**未认领键**（不再误拒重复 head 的诚实新站）。
- **遗留阻塞（本步不修，报明）**：`--check` 仍 `LEDGER_STALE sites=549 reasons=354`。**构成 = 329 条 `closure-digest`（53 组，全部在 `parser.sico`）+ 25 条 `bound-reason closure-too-large:191fn/1071038B`（1 组，`parser.sico:scalar_ir`）**。前者是这些组的闭包摘要不再匹配当前 S；后者是 `scalar_ir` 的 25 个 `closure-too-large` 记录的 verdict 内嵌**旧**闭包尺寸界 `191fn/1066590B`，而 STEP-0740 使该闭包长到 `191fn/1071038B`，`--check` 的 bound-reason 比较因此触发——这 25 站的 `source_sha256` 按设计为空（`closure-too-large` 记录无对比 digest），故「354 站的 `source_sha256` 不再匹配」只对 329 站为真，对 25 站为「bound-reason 前移」。按 STEP-0729 §5.1.1 的教训（受影响集不能只凭 digest 界定，须以真实固件全量实测为准），恢复绿需要固件测试 `sico_compiler_reproduces_the_frozen_match_site_ledger` 对受影响集重测 + `census --update`。**本步未运行固件测试**（AGENTS.md / 任务红线：不为新站点跑自举编译器取 verdict）。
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

同时，重写路径对 `pending` 强制清零四个测量字段与 note，使账本再生成幂等——即使旧记录被损坏成「pending + 假测量」，再生成也不继承损坏。**但重写先闭降级洞（§5.3）**：一个此前**已测量**的站点绝不允许被重置回 `pending`，否则会静默丢弃真实证据而离线 gate 照绿。重写对两类降级以 `CENSUS_DOWNGRADE` 类型化拒绝（点名站点与旧态），`--check` 的 pending 接受保持原样（它负责点名 `pending-carries-measurement`，见 §5.2）。

### 5.2 revert-red 证明（gate 真实，提交后脚本上重放）

下表在**提交后的脚本**（非中间草稿态）上重放，与本步账本 / 冻结源 / harness 相同。`MS-244 = parser.sico:stc_call_operand_packed:3`（pending，新站）：

| 状态 | 操作 | `--check` 结果 |
|---|---|---|
| 诚实基线 | 账本 549 站 / 3 pending | `LEDGER_STALE sites=549 reasons=354`，exit 1（329 `closure-digest` + 25 `bound-reason`，见 §6） |
| **红** | MS-244 → `verdict=ir-equal+component-equal` + 三 digest + `measurement_epoch`（= 伪造测量） | `LEDGER_STALE sites=549 reasons=355`，恰 1 条 `parser.sico:stc_call_operand_packed:3:closure-digest 6e7e7475cb05` |
| **红** | MS-244 → `verdict=pending` + 三 digest + `measurement_epoch`（= pending 携带测量） | `LEDGER_STALE sites=549 reasons=359`，5 条：`:source_sha256` `:ir_sha256` `:component_sha256` `:measurement_epoch` 字段失配 + `:pending-carries-measurement` |
| **红** | MS-244 → `verdict=pending` + `source_sha256` + `measurement_epoch` | `LEDGER_STALE sites=549 reasons=357`，3 条：`:source_sha256` `:measurement_epoch` + `:pending-carries-measurement` |
| **恢复** | `cp` 回诚实基线 | `LEDGER_STALE sites=549 reasons=354`，sha256 `9bfb57c599ba5043b49850d31d8e5295e87d537c940194bd1e1ddb33730c4e36`，与基线逐字节一致 |

机制：第一行（伪造 verdict）**无字段失配**——重写对「head 匹配且 verdict 非 pending」的记录**逐字保留**，故 `--check` 只能以该伪造 `source_sha256` ≠ 当前闭包 digest 点名（`closure-digest`），且 `pending-carries-measurement` 因 verdict 非 pending 不触发；后两行（pending + 测量）由重写的 pending 清零产生字段失配，`pending-carries-measurement` 触发。

> r1 证据的 §5.2 误记 359 / 355，源于**旧脚本草稿态**（pending 清零落地前），在提交后脚本上不成立；本表为提交后脚本上的真值（`355 / 359 / 357 / 恢复 354`），与本步重放一致。r2 审查者（review-m72-r1）独立复现同值。

即：**gate 能识别「改期望数字掩盖差异」的两种形态（伪造 verdict / pending 携带测量），恢复后回到确定性基线**。本步未能在「伪造后恢复显示绿」上闭环——基线本身因 §6 的 354 条陈旧而红，非本步引入。

### 5.3 降级洞闭合（重写拒绝，`--check` 原样）

**洞**：r1 的重写 pending 通道接受任何 `verdict == "pending"` 且测量字段全空的记录——一个**已测量**的站点被手改成 `pending` + 空字段后，重写把它当新站再生成，测量被静默抹除，而 `--check` 仍绿（demo：`codegen.sico:cg_next:0` / MS-001 改为 `pending` + 空四字段 → `--check` 仍 `reasons=354`，0 条点名 MS-001）。这正是 owner 明令禁止的「只改期望数字掩盖差异」，且由本步自己引入。

**修复**：重写路径在 pending 清零前先判**降级**——若站点此前携带测量，则拒绝。两类判定：
1. **盘上记录仍带证据**（verdict 非空非 pending，或任一 digest/epoch 非空）→ 拒绝；
2. **盘上记录已被清零但提交基线（`git show HEAD:…`）显示其已测量** → 拒绝（纯再生成无法区分「全清零降级」与「真新站」，故以提交基线为参照；git 不可用时降级为仅判 1，固件测试为最终兜底）。

拒绝报 `CENSUS_DOWNGRADE <path>:<function> was <旧态>, refusing pending reset`，exit 1，**账本不写**。`--check` 的 pending 接受保持原样，故 `--check` 仍以 `pending-carries-measurement` 点名「pending 携带测量」（§5.2 后两行），对「全清零降级」它无法察觉（信息已毁，见下）。

**各层捕获矩阵**：重写拒绝「盘上残留证据的降级」与「提交基线已测的全清零降级」；固件测试的 `unmeasured` / `unnamed` 断言后置捕获全部降级（`source_sha256` 空 / verdict 空或 `pending`）；**离线 gate（`--check`）单独无法捕获「全清零」降级**——测量字段已被抹除，无从判别，这是离线检查的信息论边界，非本步缺陷。

**revert-red（重写拒绝）**：

| 状态 | 操作 | 重写（非 `--check`）结果 |
|---|---|---|
| **红** | MS-001（已测 `ir-equal+component-equal`）→ `pending` + 清空四字段 | `CENSUS_DOWNGRADE codegen.sico:cg_next was ir-equal+component-equal, refusing pending reset`，exit 1，账本未写 |
| **红** | MS-244（pending）→ `pending` + 三 digest + epoch | `CENSUS_DOWNGRADE parser.sico:stc_call_operand_packed was pending carrying source_sha256, ir_sha256, component_sha256, measurement_epoch, refusing pending reset`，exit 1 |
| **恢复** | `cp` 回诚实基线 | `LEDGER_WRITTEN sites=549 pending=3`，`--check` → `reasons=354`，sha256 `9bfb57c…` 逐字节一致 |

### 5.4 基线守卫的失败模式与重复 head（r2 加固）

r2 审查确认 §5.3 的守卫本身正确，但指出两处残留：基线不可用时守卫**静默失效**（fail-open），以及 head 回退**过宽**（误匹配仍被认领的记录）。两处均已修复。

**F5——基线不可用不再静默降级**：`load_committed_ledger()` 此前 `except Exception: return {}`，重写随后只用盘上证据、无任何提示——一个被全清零的已测站点会被静默抹除且 exit 0（AGENTS.md §3 禁止隐藏回退）。现改为返回 `(记录, reason|None)`：失败时返回 `({}, <reason>)`，reason 区分「git 不在 PATH / 账本未提交 / git show 超时（10s）/ 账本非 JSON / 无法运行 git」。`main()` 在**重写模式**下、**提交基线为空且盘上账本有记录**时，向 **stderr** 打印 `CENSUS_BASELINE_UNAVAILABLE <reason>; downgrade guard reduced to on-disk evidence`，并**默认拒绝**（exit 1），除非显式传 `--baseline-optional`（明名覆盖，允许以缩小守卫继续）。

「基线空」与「基线不可用」的区分：git 成功且提交账本解析为空（`"sites": []`）是**合法为空**，非不可用；但**若盘上账本仍有记录**（即确有测量可保护），同样以 `CENSUS_BASELINE_UNAVAILABLE the committed ledger carries no records` 拒绝——这是「空提交账本 + 盘上已测记录」的真实失配。**真正的首次冻结**（盘上账本也无记录）既不报警也不拒绝：守卫真空，无测量可保护，符合「首次冻结不哭狼」。

**F6——head 回退限定未认领键**：`baseline_record()` 此前回退到「基线中任意带该 head 的记录」，而重写的 `moved_by_head` 只收**位移**记录（键未被认领）。当源编辑新增一个 head 与某**仍被认领**的已测记录重复的诚实新站时，派生正确进 pending，守卫却误匹配该认领记录而拒绝。现把 `claimed`/`moved_by_head` 提为共享 `displaced_by_head(sites, ledger)`，基线用同一逻辑构建 `baseline_moved`，`baseline_record` 只从**未认领键**回退——与派生完全镜像，不再误匹配。当前账本已有 7 组重复 head（`while_call_rhs_packed`、`gw_text_concat_packed`、`straight_cell_function_ir`×2、`gw_call_chain_packed`、`result_word_span_offset`、`scalar_ir` 5 个同 head），复制粘贴守卫是未来合理编辑（含 M74 重冻结），此修复使其诚实通过。

**revert-red（r2，本机复现）**：

| 场景 | 结果 |
|---|---|
| F5：git 移出 PATH + MS-001 全清零 | stderr `CENSUS_BASELINE_UNAVAILABLE git is not on PATH; downgrade guard reduced to on-disk evidence` + `refusing to proceed: pass --baseline-optional to run with the reduced guard`，exit 1，账本未写 |
| F5：同上 + `--baseline-optional` | `LEDGER_WRITTEN sites=549 pending=4`，MS-001 被清为 `pending`（显式覆盖按约定缩小守卫） |
| F5：git 恢复 + MS-001 全清零 | `CENSUS_DOWNGRADE codegen.sico:cg_next was ir-equal+component-equal, refusing pending reset`，exit 1 |
| F5 理由分支（scratch git 仓库，单测 `load_committed_ledger()`） | 未提交 → `git show HEAD:… failed: fatal: path '…' exists on disk, but not in 'HEAD'`；已提交 → `(549 记录, None)`；提交空 `"sites": []` → `(0, None)`（合法为空） |
| F6：复制 `while_call_rhs_packed` 守卫（head `U64.checked_add(scl_seg_offset, sico.bytes.length(sico.text.encode(scl_atom)))`，MS-034/035 持有）插到函数尾，`EXPECTED_SITES=550`（scratch，git 提交基线） | **修复后**：`LEDGER_WRITTEN sites=550 pending=4`，新站 `MS-047 while_call_rhs_packed 3193 pending`（空 digest），exit 0 |
| F6 A/B：同 scratch，`baseline_record` 回退改回「匹配任意记录」（旧行为） | `CENSUS_DOWNGRADE parser.sico:while_call_rhs_packed was ir-equal+component-other:FuelExhausted, refusing pending reset`，exit 1——旧行为误拒绝，证明修复必要 |

**修复后既有行为不回退**：两个真实 F4 降级类仍拒绝（§5.3 表，本机复现同值）；诚实重冻结仍 `LEDGER_WRITTEN sites=549 pending=3`、逐字节恒等（`9bfb57c…`）；`--check` 在 PATH 置空下仍 `LEDGER_STALE sites=549 reasons=354`（确认无 git 依赖）。

## 6. 第二重陈旧（计数检查遮蔽的）

`--check` 的计数守卫（`len(sites) != EXPECTED_SITES`）在 digest 循环**之前**短路，故原失败只报 `CENSUS_MISMATCH`，**遮蔽了更深的陈旧**。恢复计数后暴露 **354 条陈旧理由 = 329 `closure-digest`（53 组）+ 25 `bound-reason`（1 组，`parser.sico:scalar_ir`）**：

- **329 站 / 53 组**的 `source_sha256` 不再匹配当前 S（全部 `parser.sico`），`--check` 报 `closure-digest <digest[:12]>`（每站一条）。原因：`3cee1b8`（STEP-0740）改动 `parser.sico`，使这些组的**闭包文本**改变 → 闭包 digest 改变；而账本记录的 digest 是冻结点 `d65e828` 的。54 组中 2 组（`stc_call_operand_packed`、`straight_environment_operand_pack`）含 3 个新 pending 站。
- **25 站 / 1 组（`parser.sico:scalar_ir`）报 `bound-reason closure-too-large:191fn/1071038B`**。这 25 站的记录 verdict 是 `closure-too-large:191fn/1066590B`，其 `source_sha256` **按设计为空**（`closure-too-large` 记录无对比 digest，IR 由整文件 pin 见证）。STEP-0740 使该闭包长到 `191fn/1071038B`，故 `--check` 的 bound-reason 比较（记录的 verdict 须以当前 bound reason 起头）触发。注意：**「354 站的 `source_sha256` 不再匹配」只对 329 站为真**；这 25 站是 bound-reason 前移，非 digest 失配。
- 其余 **82 组 / 192 站** digest 逐字节未动、非 pending，**保持新鲜**（`--check` 未报）。

**复现构成**（导入脚本模块重放 `--check` 的理由判定，账本 / 冻结源 / harness 不变）：`TOTAL_REASONS=354`，`closure-digest: 329`、`bound-reason: 25`（其 25 站全部 `verdict=closure-too-large:191fn/1066590B`、`source_sha256=""`），`pending-carries-measurement: 0`。

**为何不可只重算 digest**：闭包 digest 是「该 verdict 是在哪个源上测得的」的凭据。源改动后，旧 verdict 对当前 S 无证据（STEP-0740 的守卫可能改变同闭包内其它站点的 IR 判定），重算 digest 而不重测＝声称「新源上同 verdict」＝语义漂移降级，AGENTS.md 明令禁止。

**为何不可只按 digest 界定受影响集**：STEP-0729 §5.1.1 的已记录教训——「`source_sha256` 覆盖的是主体源码，不是被编译的 guest；『受影响集 = digest 过期』判据无法发现『主体源未动但冻结 verdict 是坏采样』的组」，故受影响集须以**真实固件全量实测**为准。STEP-0729 r2 正是以全量 136 组确定性实测重冻结（2966.94s 并行 leg + 12 组串行边界 1272.92s）。

**恢复绿的测量**：对受影响集（按 STEP-0729 §5.1.1 口径至少含全部 digest 陈旧组 + 全部历史不稳定/真值错组，r2 实际是全量 136 组）跑固件测试 `sico_compiler_reproduces_the_frozen_match_site_ledger`（写 `%TEMP%\sico-m22-match-coverage\actual.json`），再 `py tools/census-m22-match-sites.py --update` → `--check`。该测试运行自举编译器（每组 IR 轴 ~25s + Component 轴 ~195-213s，全量约 50 分钟）。

### 6.1 固件测试前置（route-to-green 的硬前提，本步只记录）

§6 的「恢复绿测量」**无法直接启动**：`sico_compiler_reproduces_the_frozen_match_site_ledger` 在测量**任何东西之前**就断言账本站数为 546，且拒绝空 `source_sha256` 与 `pending` verdict——故它连本步的 3 个诚实 pending 站都会拒（即使站数已修正）。测量任务的第一步因此是**更新该 Rust 测试**，不是运行它。本步范围外，未改；tower 已将后续测量任务 **M74** 扩权含此。

**硬编码 546（测量前断言）**：`runner/sico-runner/tests/selfhost_compiler.rs` 中 `assert_eq!(ledger.sites.len(), 546, "the ledger registers the 546 candidate sites")` 于 `:12135`（字面 `546` 在 `:12137`，消息在 `:12138`）；`every_match_site_is_measured_on_the_component_axis` 内同断言于 `:12388`（`546` 在 `:12390`，消息在 `:12391`）。

**拒绝 pending / 未测**：`unmeasured` 断言（`source_sha256` 为空且非 pin-backed `closure-too-large`）于 `:12424`；`unnamed` 过滤（`verdict` 空或 `== "pending"`）于 `:12430`、断言消息于 `:12435`。三者都会点名本步的 3 个 pending 站（`stc_call_operand_packed:3`/`:4`、`straight_environment_operand_pack:5`），故修正 546→549 后测试仍红，直至该断言接受「无源 digest 的 pin-backed / pending」站。

**观察到的失败**（r2 审查者独立运行，`firmware-test.log`；`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc cargo test --locked --offline --test selfhost_compiler sico_compiler_reproduces_the_frozen_match_site_ledger -- --exact --nocapture`，构建 ~4m55s，测试 0.01s 失败）：`assertion left == right failed: the ledger registers the 546 candidate sites; left: 549; right: 546`，`test result: FAILED … finished in 0.01s`，panic 于 `selfhost_compiler.rs:12135`。

**本步只读确认**（`grep` / `sed`，未改测试）：上述 :12135/:12137/:12138、:12388/:12390/:12391、:12424、:12430、:12435 的断言与字面全部在场；本步未运行该测试（重跑需 ~5min 构建，且 r2 已给出失败日志，本步只记录前置）。

## 7. 未做与诚实判读

- **未运行固件测试 / 未跑自举编译器**：任务红线「不为新站点运行自举编译器取 verdict」；§6 的重测是恢复 `-Scope match` 绿的必需测量，本步只记录所需测量，不虚构。因此 **`-Scope match` 仍红**（`LEDGER_STALE reasons=354`），exit 1。账本保持「549 站 / 3 pending / 354 站陈旧」的诚实态。
- **未改 Rust 固件测试（§6.1 前置，属 M74）**：route-to-green 的第一任务是更新 `runner/sico-runner/tests/selfhost_compiler.rs`（硬编码 `546` → `549`，并让 `unmeasured` / `unnamed` 断言接受 3 个诚实 pending 站）。该测试在本步范围外，本步只读确认其断言行号并记录观察到的失败，**未运行、未修改**；tower 已把后续测量任务扩权为 **M74** 含此。
- **未改任何门值**：门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO；M22 overall 仍 NO-GO。未改 `runner/`、`crates/`、冻结语料、闭包定义（`MATCH_CLOSURE_FUNCTION_LIMIT=256` / `MATCH_CLOSURE_BYTE_LIMIT=1MiB` 未动）。
- **未跑根 workspace 全量**（`-Scope core` / `ui` / `runner`）：本步只改 1 个 guest 源相关的 census 脚本 + 账本 + STATUS；census 是离线纯 Python 检查，不涉及 Rust 构建。
- **未改写历史报告**：`docs/evidence/m22/step-07xx` 既有记录保持原文。
- **`docs/plans/strategy-review-replan-v1.md` 未动**（owner 计划，任务外；只读引用）。
- **离线 gate 的信息论边界（§5.3/§5.4）**：`--check` 单独**无法**捕获「已测量站被全清零降级为 pending」——测量字段已被抹除，无从判别。该层由重写拒绝 + 固件测试后置兜底，见 §5.3 各层捕获矩阵。**基线不可用时守卫不放任静默**（§5.4）：重写向 stderr 打印 `CENSUS_BASELINE_UNAVAILABLE <reason>` 并默认拒绝；若显式传 `--baseline-optional`，守卫缩小到仅盘上证据，此时「全清零」降级只由固件测试后置捕获——该缩小是被显式请求的，非静默回退。

## 8. 验证清单（本机，Windows）

| 命令 | 结果 |
|---|---|
| `tools/verify.ps1 -Scope match`（基线前，546 账本） | `[FAIL]` `CENSUS_MISMATCH expected=546 actual=549`，exit 1 |
| `py tools/census-m22-match-sites.py --check`（基线前） | `CENSUS_MISMATCH expected=546 actual=549`，exit 1 |
| `py tools/census-m22-match-sites.py`（重写，进 pending） | `LEDGER_WRITTEN sites=549 pending=3 measured=<N> adopted_legacy=0`，exit 0 |
| `py tools/census-m22-match-sites.py --check`（恢复后） | `LEDGER_STALE sites=549 reasons=354`，exit 1（329 `closure-digest` + 25 `bound-reason`，见 §6） |
| 理由构成复现（导入脚本模块重放 `--check` 判定，§6） | `TOTAL_REASONS=354`：`closure-digest: 329`、`bound-reason: 25`（全部 `scalar_ir`，verdict `closure-too-large:191fn/1066590B`、`source_sha256=""`）、`pending-carries-measurement: 0` |
| `tools/verify.ps1 -Scope match`（恢复后） | `[FAIL]` `LEDGER_STALE sites=549 reasons=354`，exit 1 |
| revert-red `--check` 三形态（§5.2） | 355 / 359 / 357，恢复 → 354（sha256 `9bfb57c…` 逐字节一致） |
| revert-red 重写拒绝（§5.3，F4） | MS-001 全清零降级 → `CENSUS_DOWNGRADE codegen.sico:cg_next was ir-equal+component-equal, refusing pending reset`，exit 1，账本不写；MS-244 pending+测量 → `CENSUS_DOWNGRADE … was pending carrying source_sha256, ir_sha256, component_sha256, measurement_epoch, …`，exit 1；恢复 → 354 逐字节一致 |
| revert-red 基线守卫（§5.4，r2 F5） | git 移出 PATH + MS-001 全清零 → stderr `CENSUS_BASELINE_UNAVAILABLE git is not on PATH; downgrade guard reduced to on-disk evidence` + `refusing to proceed: pass --baseline-optional …`，exit 1，账本未写；加 `--baseline-optional` → `LEDGER_WRITTEN sites=549 pending=4`（显式覆盖）；git 恢复 → `CENSUS_DOWNGRADE`，exit 1 |
| revert-red 重复 head（§5.4，r2 F6） | 复制 `while_call_rhs_packed` 守卫 + `EXPECTED_SITES=550`（scratch）→ `LEDGER_WRITTEN sites=550 pending=4`，新站 `MS-047 … 3193 pending`，exit 0；同场景改回旧回退 → `CENSUS_DOWNGRADE parser.sico:while_call_rhs_packed was ir-equal+component-other:FuelExhausted`，exit 1 |
| 基线理由分支单测（scratch git 仓库） | 未提交 → `git show HEAD:… failed: fatal: path '…' exists on disk, but not in 'HEAD'`；已提交 → 549 记录 / reason None；提交空 `"sites": []` → 0 记录 / reason None（合法为空，非不可用） |
| `--check` 无 git 依赖（PATH 置空） | `LEDGER_STALE sites=549 reasons=354`，exit 1，与正常路径输出一致（基线只在重写模式加载） |
| 诚实重冻结幂等（重写后 `git hash-object`） | `c2d75ffad4dc7b69dce75e603f5134d11e8cb12e`，与提交账本逐字节一致（基线守卫与 head 回退均不误触发） |
| `py -m py_compile tools/census-m22-match-sites.py` | 通过（SYNTAX_OK） |
| `git diff --check` | 干净（exit 0） |
| `tools/verify.ps1 -Scope docs` | 见 §9 |

> `measured=<N>` 为 `load_actuals()` 读到的临时 `actual.json` 条目数（既有遗留报告，`--update` 未传故**不消费**），非本次测量。该临时文件在本机随时间变化（本步观测到 34 / 36 / 37），**不影响账本**——重写结果逐字节恒等于提交账本（上表 hash 行）。

## 9. `-Scope docs`（统一验证入口）

```powershell
.\tools\verify.ps1 -Scope docs
```

结果：**exit 0**（`VERIFY_OK scope=docs`）。步骤：`validate-step-0124`、`validate-v1-version-single-source`、`user-guide switcher`、`status-truth guard`、`git diff --check` 全部 `[PASS]`。详见本次运行日志 `target\verify-logs\verify-docs-*.log`。

## 10. 开放 follow-up（不在本步内）

1. **恢复 `-Scope match` 绿（属 M74；第一步是改 Rust 测试，不是跑测试）**：先更新 `runner/sico-runner/tests/selfhost_compiler.rs`——硬编码 `546` → `549`（`assert_eq!` 于 `:12135` / `:12388`），并让 `unmeasured`（`:12424`）/ `unnamed`（`:12430`–`:12435`）断言接受 3 个诚实 pending 站；**再**对 §6 受影响集（至少 54 组陈旧 + 全部历史不稳定/真值错组；r2 口径为全量 136 组）跑固件测试 + `census --update`。前置细节见 §6.1。需要运行自举编译器，属独立测量步。
2. **其余「546 站」陈旧引用**（本步范围外，未改）：`docs/handoff-m22.md:14`、`docs/ledger/m22-plan-log.md:18/44`、`docs/plans/M22-compiler-self-host.md:19`、`docs/reports/dual-implementation-register-v1.md:5/35`、`docs/evidence/m22/step-0725-*.md`（历史报告原文保留）。这些属 WP0-A 后续「同步 M22 最新裁决传播」，非本步 match 账本范围。
3. **`selfhost/match-component-coverage-v1.json` 的 3 个 pending 站**：取得 verdict 的唯一途径是固件测试对 `stc_call_operand_packed` / `straight_environment_operand_pack` 两组的实测；此前它们保持 pending 是诚实态。
