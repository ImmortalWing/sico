# STEP-0729 — M26：把 M22 match 账本的测量边界做成确定性（去掉墙钟竞态），重冻结 136 组

**日期**：2026-12-16。**任务**：M26（分支 `feat/m22-match-ledger-determinism-make-the-bo`，worktree `wt-26`，dev base `5005791`，M21 已并入）。承接 M14 因果实验（step-0721 §9）与两条 M22 账本 finding（`.tower/comms/findings/20261215-tower-bug-*`）。**STEP-0729 是记录号，前沿 STEP 编号不推进**（前沿仍为 STEP-0722）。**没有关闭任何门，M22 overall 仍 NO-GO**。

---

## 1. 背景：账本不是稳定 oracle（M14 因果实验，step-0721 §9）

step-0721 §9 因果判定实验（第 4 轮）在**干净 dev `cc30a82`**（无守卫）与**分支 `58fa39b`**（含守卫 `c175172`）上各测 19 组移动组，5 个配置（dev 串行×2、dev 并行×1、分支串行×2），分类结果：

- **stable-new 1**：`scalar_ir`（守卫真效应，`closure-too-large` 字节 1065083→1065192，+109）。
- **stable-old 2**：`direct_host_call_let_ir`、`record_construct_function_ir`（账本本就对）。
- **flaky 16**：细分「稳定真值错」8（4 codegen + `construct_intrinsic_parts` + `fixed_guard_condition_json` + `gw_bytes_equal_encode_first_packed` + `list_get_match_ir`）、「并行相关未确证」2（`argument_instructions`、`argument_values_at`）、「同配置逐遍翻转」6（`construct_field_value_ir`、`construct_lowering`、`direct_bytes_equal_encode_ir`、`environment_call_arguments`、`user_call_expression_json`、`while_bytes_at_rhs_packed`）。

**首要结论**：干净 dev 串行两遍实测 ≠ 账本值的组数为 11/19、9/19（并集 11/19）；dev 并行 = 15/19（复审 12/19）。→ **账本在任何分支上都不是稳定 oracle**；firmware 测试 `sico_compiler_reproduces_the_frozen_match_site_ledger` 在 dev 上独立于任何分支已是红色；C1 计数（107）因此低置信。

**需要确定性处理的 8 组**：6 组同配置翻转 + 2 组并行相关未确证。

## 2. 竞态定位：墙钟 Timeout 与燃料耗尽的赛跑

### 2.1 竞态代码路径

Timeout 由 runner 的 **epoch deadline 看门狗**产生，不在测试 harness，而在 `runner/sico-runner/src/lib.rs`：

- 每个 Store 的 epoch deadline 回调（`lib.rs:2591-2602`）：每过 1 个 epoch，`remaining_ticks -= 1`；当 `remaining_ticks <= 1` 时 `deadline_arbiter.commit(RunOutcome::Timeout)` 并 `Err(Marker("timeout"))` → `classify_error`（`lib.rs:3901`）把它归类为 `RunOutcome::Timeout`。
- `remaining_ticks` 初值 = `ticks_for(limits.timeout)`（`lib.rs:2575`），其中 `ticks_for(timeout) = timeout.as_millis() / TICK.as_millis()`（`lib.rs:3870`），`TICK = Duration::from_millis(5)`（`lib.rs:3026`）。
- 看门狗线程（`lib.rs:2608-2616`）每 `TICK`（5ms）`engine.increment_epoch()`，直到 `done` 置位（调用结束）。

故 **timeout 是墙钟量**：`timeout_ticks = 120_000ms / 5ms = 24_000` 个 epoch ≈ 120s 墙钟。**燃料耗尽是确定性量**：每个 guest 指令按预算扣燃料，`fuel` 用尽即 `RunOutcome::FuelExhausted`。

### 2.2 测试 harness 的限值

`runner/sico-runner/tests/selfhost_compiler.rs` 的 `run_guest_with_args`（所有 guest 编译共用）：

```rust
let limits = RunnerLimits {
    fuel: 1_000_000_000_000,                 // 1T 确定性燃料
    timeout: std::time::Duration::from_secs(120),  // 120s 墙钟
    memory_bytes: 2560 * 1024 * 1024,
    hostcall_fuel: 8 << 30,
};
```

### 2.3 竞态机制（为何只有部分组、为何只在负载下）

`match_compare_site` 对每组跑**两次** guest 编译：IR 轴（`run_guest`）与 Component 轴（`run_guest_with_args(..., "--emit-component-hex")`）。Component 轴把闭包（最大 ~1MB 源）整文件降级并发射组件字节，**耗燃料远大于 IR 轴**（实测：IR 轴 ~25s，Component 轴 ~195-213s）。对 Component 轴靠近 1e12 燃料墙的组，其墙钟用时与 120s 同阶：

- **空载/快机**：燃料在 120s 内耗尽 → `ir-equal+component-other:FuelExhausted`（确定性）。
- **负载/慢机**：120s 墙钟先到 → `ir-equal+component-other:Timeout`（非确定）。

→ 这正是 M14 观察到的 `Timeout ↔ FuelExhausted` 双向翻转与「Timeout 只在负载下出现」的机制：**不是确定性燃料界，而是墙钟超时与燃料耗尽的赛跑**。账本冻结值是单次采样的坏样本（freeze 时刻的机器负载决定取到 TO 还是 FE）。

账本中 10 组（39 站点）冻结为 `ir-equal+component-other:Timeout`，72 组（393 站点）冻结为 `...FuelExhausted`，二者同界。

## 3. 修复：去掉测量中的墙钟竞态

**原则**：测量结果必须是**确定性**的（纯燃料/完成判定），永远不是负载相关的 `Timeout`。guest 工作有界（1T 燃料 + `8<<30` hostcall 燃料），故一次测量必以「燃料耗尽」或「完成」终止。

**改动**（仅 `runner/sico-runner/tests/selfhost_compiler.rs`，55 增/4 删）：

1. 新增 `const MATCH_MEASUREMENT_TIMEOUT: Duration = Duration::MAX;` —— 测量路径的墙钟上限被移除（`Duration::MAX` 经 `ticks_for` 饱和到 `u64::MAX` epoch，看门狗在调用结束前永不触发；`done` 置位即退出）。
2. 把 `run_guest_with_args` 分解为 `run_guest_with_args_timeout(input, args, timeout)`（参数化），共享路径 `run_guest_with_args` 保持 120s（其他所有调用者行为不变）。
3. 新增 `run_guest_for_match_ledger(input, args)`，只被 `match_compare_site` 调用，传 `MATCH_MEASUREMENT_TIMEOUT`；IR 轴与 Component 轴都走它。
4. 新增 `match_assert_deterministic(verdict)`：任何 `Timeout` verdict 立即 panic（`assert!(!verdict.contains("Timeout"))`），防止负载样本被 `census --update` 静默冻结。

**诚实性注记**：不动产品燃料帽、不动 256 local cap、不动 `selfhost/*.sico`、不动闭包定义（`MATCH_CLOSURE_FUNCTION_LIMIT=256` / `MATCH_CLOSURE_BYTE_LIMIT=1MiB` 未动）、不动 `MATCH_MEASUREMENT_EPOCH`（保持 `sico-m22-match-harness-v1`；见 §5 说明）、不动门值。`Duration::MAX` 移除的只是**测量的墙钟安全网**，liveness 由确定性燃料界保证。

## 4. 验证修复：10 个 Timeout 冻结组全部确定性化

在修复后的 harness 上实测（`SICO_M22_MATCH_GROUPS`=10 组冻结为 Timeout 的组，`SICO_M22_MATCH_PARALLEL=4`，`SICO_M22_MATCH_PROFILE=1`）：

- **10/10 组**不再出现 `Timeout`，全部确定性 `ir-equal+component-other:FuelExhausted`。
- 实测单组 Component 轴 ~195-213s（燃料耗尽），IR 轴 ~25s；`environment_call_arguments`、`argument_values_at`（M14 翻转/负载敏感组）实测均为 `FuelExhausted`。

## 5. 重冻结（epoch 保持 v1 的说明）

`MATCH_MEASUREMENT_EPOCH` 保持 `sico-m22-match-harness-v1`。**理由**：确定性化改变的是**测量边界**（去掉墙钟竞态），不是**账本判定函数**（未加宽接受集、未改判定逻辑）。判定函数不变，故不触发 epoch 变更；只是冻结在 `Timeout` 上的 10 组必须改为确定性 verdict。

> **自我更正（r2）**：本节 r1 的推断——「其余组在 v1 与确定性 harness 下产出**相同** verdict」——**不成立**。r1 把「受影响」等同于「闭包 digest 过期」，但 **闭包 digest 未动而 verdict 仍会移动**（这 6 组属 M14「稳定真值错 8」的**冻结坏采样**——M21 之前在 dev `cc30a82` 上已 5/5 测得其真值，M21 并未改变它们；见 §5.1.1）。故 r2 以**全量 136 组在确定性 harness 下的实测**为准，`--update` 合并全部实测（`measured=136`，见 §5.1.1、§5.3）；epoch 仍保持 v1（判定函数未变）。

### 5.1 受影响集 r1（重测 75 组 —— 方法论不足，见 §5.1.1）

在 dev `5005791`（M21 已并入）上，`census --check` 报 1429 条 stale reason；按字段归并：

- **脏组 69**：闭包 digest 因 M21 移动（`source_sha256` 不再匹配当前 S）。
- **Timeout 冻结组 10**：其中 6 组属脏组，4 组（`argument_values_at`、`environment_call_arguments`、`list_get_match_ir`、`straight_environment_operand_check`）digest 未动但冻结为 Timeout，必须重测（确定性真值 ≠ Timeout）。
- **M14 不稳定组 8**：全部 8 组中，4 组已在脏组（`argument_instructions`、`construct_lowering`、`user_call_expression_json`、`while_bytes_at_rhs_packed`），2 组（`argument_values_at`、`environment_call_arguments`）digest 未动但冻结为 Timeout，2 组（`construct_field_value_ir`、`direct_bytes_equal_encode_ir`）digest 未动且冻结为 FE/EQ、按 M14 分类为「同配置翻转」；后者一并重测以确保其确定性真值。

**并集 = 75 组，全部位于 `parser.sico`**（该文件 124 组中受影响 75 组）。并集按互不重叠的三块相加：**脏组 69** + **digest 未动但冻结为 Timeout 的 4**（`argument_values_at`、`environment_call_arguments`、`list_get_match_ir`、`straight_environment_operand_check`）+ **M14 同配置翻转的 2**（`construct_field_value_ir`、`direct_bytes_equal_encode_ir`）= 75。其余 61 组（`parser.sico` 49 组、`codegen.sico` 6 组、`compiler.sico` 2 组、`compiler_lexer.sico`/`compiler_parser.sico`/`compiler_semantics.sico`/`formatter.sico` 各 1 组）digest 未动、非 Timeout、非 M14 不稳定，被 `--update` 原样继承。

### 5.1.1 r2 更正：digest 未动而 verdict 移动的 6 组 = M14「稳定真值错」坏采样（75 组集漏掉）

r1 的 75 组集按「闭包 digest 是否过期」界定受影响，但全量 136 组实测（§5.3）证明该判据**不充分**：**6 组闭包 digest 逐字节未动（`source_sha256` 与冻结快照一致），verdict 却移动了**。

| 组 | 冻结（r1 前） | 全量实测 |
|---|---|---|
| `codegen.sico:cg_b_uleb`、`cg_b_sleb`、`cg_b_u16`、`cg_b_const_bytes`（4 组 / 5 站点） | `guest-refused:ERR:E-SH-IR-EXPRESSION` | `ir-equal+component-refused-guest:unsupported codegen source shape` |
| `parser.sico:fixed_guard_condition_json`、`gw_bytes_equal_encode_first_packed`（2 组 / 6 站点） | `ir-equal+component-other:FuelExhausted` | `ir-equal+component-equal` |

**归属（复审 r1 已独立证实，非 M21 效应）**：这 6 组**本来就在 M14「稳定真值错 8」**（step-0721 §9.2）——§9.1 在 dev `cc30a82` 上以同燃料 1T / timeout 120s 测得其真值已是 `R` 5/5（= `ir-equal+component-refused-guest:unsupported codegen source shape`）与 `EQ` 5/5（= `ir-equal+component-equal`），dev 与分支一致。三项独立证据：(a) `git log 77d8ef6..cc30a82 -- selfhost/` 为空（冻结基线与 M14 dev 之间无 selfhost 提交）；(b) `git diff --stat 77d8ef6 dev -- selfhost/match-component-coverage-v1.json` 为空（dev 账本就是冻结账本）；(c) M21（`f541ae4`/`7fd25e6`）不是 `cc30a82` 的祖先（`git merge-base --is-ancestor f541ae4 cc30a82` 为 false）。→ 这 6 组的冻结值是**冻结时的坏采样**（M14 已按「稳定真值错」归类），r2 重冻结只是把它们修正到 M14 已记录的真值；**不是 M21 语义变化**。r2 前稿的「M21 之前 IR 轴先拒绝…遮蔽了 Component 轴的既有拒绝」是**假解释**，删除（M21 前在 `cc30a82` 上这 6 组已 5/5 为 R/EQ，不存在「先拒绝」）。

**真正的方法论教训**：`source_sha256`（闭包 digest）覆盖的是**主体源码**，不是**被编译的 guest**；「受影响集 = digest 过期」的判据无法发现「主体源未动、但冻结 verdict 是坏采样」的组。r1 的 75 组集（digest 脏 69 + Timeout 10 + M14 翻转/负载敏感）恰好漏掉了 M14「稳定真值错 8」里既非 digest 脏、又非 Timeout 的 **6 组**（另 2 组 `construct_intrinsic_parts`、`list_get_match_ir` 冻结为 Timeout，被 r1 的 Timeout 判据接住、r1 已修正为 FE）。**受影响集必须以全量确定性实测为准**（或至少并入 M14 §9.2 已标识的全部不稳定/真值错组），而非仅凭 digest。

**结论**：75 组集按 digest 判据**不足**；以全量 136 组实测为准重冻结（§5.2/§5.3）。这 6 组的账本值本身经独立验证正确（M14 §9.1 的 5/5 + 复审的 12 组串行 control 逐组一致），故 r2 只改证据叙事，不改账本值。

### 5.2 重冻结命令与结果

**r1（75 组集，已被 r2 取代）**：报告 `actual.json`（75 组）。

```bash
py -3 tools/census-m22-match-sites.py --update   # LEDGER_WRITTEN sites=546 pending=0 measured=75
py -3 tools/census-m22-match-sites.py --check    # LEDGER_CURRENT sites=546 groups=136
```

**r2（全量 136 组，当前账本）**：报告为 tower 并行 leg 的全量实测 `%TEMP%\sico-m22-match-coverage\actual.json`（合并时 136 组）。**持久性注记**：该临时报告**非持久**——已被后续并发运行覆盖（现 27 条，`mtime` 07:45），故合并时点的内容以两处持久证据为准：(a) 重冻结账本 `selfhost/match-component-coverage-v1.json`（136 组 verdict/digest 全在其内，`census --check` 与 `verify -Scope match` 均 `LEDGER_CURRENT`）；(b) run 2 日志 `docs/evidence/m22/step-0729-run2-parallel-leg.log`（`test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 334 filtered out; finished in 2966.94s`，sha256 `eb17ae1f45811385ec9efb8b4b0e4dc37fafa5034dee4796e4beb6ab47f90fcb`）。

```bash
py -3 tools/census-m22-match-sites.py --update   # LEDGER_WRITTEN sites=546 pending=0 measured=136 adopted_legacy=0
py -3 tools/census-m22-match-sites.py --check    # LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1  (exit 0)
```

> `--update` 按组合并（`load_actuals` 以 `(path, function)` 为键，`actual.json` 为默认报告名），故全量报告把**全部 136 组**的实测 verdict/digest 写入账本，未继承任何旧值。

### 5.3 结果

**r1（75 组重测；`SICO_M22_MATCH_PARALLEL=4`、`SICO_M22_MATCH_REPORT=actual.json`、profile 开启；2026-12-16 04:07 → 04:47，~40 分钟）**：75 组测毕，**0 组 `Timeout`**（`ir-equal+component-other:FuelExhausted` 73、`ir-equal+component-equal` 1、`closure-too-large:191fn/1066590B` 1）。测试进程以 `exit=101` 结束——预期内的「测量完成、账本仍冻结旧值」：断言把实测 verdict 与**旧**账本（仍含 Timeout）比较，故在写出报告后失败；成功结局即「测量完成、账本待合并」。

**r2（全量 136 组实测；tower 并行 leg，2961s）**：136 组全部测毕，**0 组 `Timeout`**。与 r1 冻结账本逐组比对，**6 组 verdict 移动**（§5.1.1）；其余 130 组一致。`--update` 采纳全部 136 组（`LEDGER_WRITTEN sites=546 pending=0 measured=136 adopted_legacy=0`）；`--check`：`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（exit 0）。账本与全量报告逐组一致（0 差异）。

**账本 verdict 分布（站点级）**：

| verdict | r1 冻结 | r2 全量重冻结 |
|---|---|---|
| `ir-equal+component-other:FuelExhausted` | 432 | 426 |
| `ir-equal+component-equal` | 84 | 90 |
| `Timeout` | **0** | **0** |
| `closure-too-large` | 25（`191fn/1066590B`） | 25（`191fn/1066590B`） |
| `guest-refused:ERR:E-SH-IR-EXPRESSION` | 5 | **0** |
| `ir-equal+component-refused-guest:unsupported codegen source shape` | 0 | 5 |

组级（136 组）：`FuelExhausted` 82 → 80、`component-equal` 49 → 51、`guest-refused` 4 → **0**、`component-refused-guest` 0 → 4、`closure-too-large` 1、`Timeout` 0（不变）。

**closure 尺寸对账**：§1 引 M14 守卫效应为 `190fn/1065083B`（dev）→ `190fn/1065192B`（分支，+109B，`scalar_ir` 真效应）。冻结的 `191fn/1066590B` = M14 分支值 `1065192B` + M21 的 `parser.sico` 增长（`f541ae4`/`7fd25e6`，**+1 函数 / +1398B**；`1065192+1398=1066590`、`190+1=191`）。这是 M21 真正移动数字的**唯一一处**——其余 135 组的 verdict/digest 移动都归因于冻结坏采样或确定性化，与 M21 无关（§5.1.1）。

**结论**：账本现为**单一确定性 verdict 谱系（无 Timeout）**；10 组 Timeout 冻结在 r1 即被确定性 `FuelExhausted` 取代，r2 又把这 10 组的 IR 轴真值一并确认；6 组「digest 未动但 verdict 移动」在 r2 全部以全量实测真值冻结（§5.1.1）。

## 6. 账本测试两次实测（并行 + 串行）

确定性化之后，测量路径**没有墙钟上限**（`MATCH_MEASUREMENT_TIMEOUT = Duration::MAX`），任何 `Timeout` verdict 都会让 `match_assert_deterministic` 立即 panic，因此**判定函数与调度（串行/并行）无关**——串行与并行只在时序上不同，判定逻辑相同。**并行全量绿 + 串行最不稳定子集绿 + 两者 verdict 一致**，是本 STEP「账本在确定性 harness 下可复现」的实测依据。

### 6.1 并行 leg（账本测试配置，`SICO_M22_MATCH_PARALLEL=4`）

- **第一次（修正前账本）**：**exit 101，2961.08s**，在 verdict 断言失败（`selfhost_compiler.rs:12343`，即 `assert_eq!(site.verdict, outcome.verdict, ...)`；该次运行日志记录于当时行号 `:12332`，后随守卫注释扩展（r5，+3 行）移至 `:12343`）——`codegen.sico:cg_b_uleb` verdict 移动（账本 `guest-refused:ERR:E-SH-IR-EXPRESSION` ≠ 实测 `ir-equal+component-refused-guest:unsupported codegen source shape`）。逐组比对全量报告（`%TEMP%\sico-m22-match-coverage\actual.json`）得 **6 组 verdict 移动**（§5.1.1），全部落在 **r1 的 75 组集之外**——**这次失败就是发现受影响集不足的那次**：r1 重冻结集按 digest 判据不足，确定性 harness 抓到了 r1 方法论漏掉的真问题（非测量假象）。**日志已持久化**：`docs/evidence/m22/step-0729-run1-parallel-leg.log`（22 行，1127 字节，sha256 `caed96cee3e6c4efac9bea83ee606c7dae916d75921ad006948a1d4df6b0d312`，`test result: FAILED. 0 passed; 1 failed; 334 filtered out; finished in 2961.08s`）。
- **第二次（全量 136 组重冻结后）**：**exit 0，136 组全绿，2966.94s**（`test result: ok. 1 passed; 0 failed`，`334 filtered out`）。

### 6.2 串行 leg（12 组边界子集，无 `SICO_M22_MATCH_PARALLEL`）

**命令**：

```bash
SICO_M22_MATCH_GROUPS="argument_instructions,argument_values_at,construct_intrinsic_parts,construct_lowering,environment_call_arguments,gw_record_construct_rhs_packed,list_get_match_ir,straight_environment_operand_check,user_call_expression_json,while_bytes_at_rhs_packed,construct_field_value_ir,direct_bytes_equal_encode_ir" \
SICO_M22_MATCH_REPORT=serial-12.json \
cargo test --test selfhost_compiler sico_compiler_reproduces_the_frozen_match_site_ledger
```

**结果**：**exit 0，12 组全绿，1272.92s**。12 组 verdict 与账本逐组一致：11 组 `ir-equal+component-other:FuelExhausted`，`direct_bytes_equal_encode_ir` 为 `ir-equal+component-equal`，**零 `Timeout`**。这 12 组 = 重冻结前冻结为 `Timeout` 的 10 组 + M14 同配置翻转的 2 组（`construct_field_value_ir`、`direct_bytes_equal_encode_ir`），正是历史上最不稳定的集合。

**为何仍不跑串行全量**：(a) 墙钟已被结构性移除（`MATCH_MEASUREMENT_TIMEOUT = Duration::MAX`），判定只由确定性燃料界决定，串行与并行在判定上等价；(b) 12 组串行 1272.92s → 136 组串行全量外推约 **4 小时**（1272.92s × 136/12 ≈ 4.0h），远超单轮墙钟。故以**最不稳定子集串行 + 全量并行**作为证据组合。

**结论**：并行全量（136 组，exit 0）+ 串行最不稳定子集（12 组，exit 0）均在确定性 harness 下与重冻结账本逐组一致、零 `Timeout`；**「账本在确定性 harness 下可复现」已闭合**。

## 7. C1 重数（M19/M20 的 107）

**M20 普查 107**：`selfhost/*.sico` 语料中**限定兄弟模块调用**（`module.member(`，module 为同语料兄弟模块名）的站点数。

**重数方法**：对 `selfhost/*.sico` 逐文件正则计数 `(?<![\w.])(compiler|compiler_lexer|compiler_parser|compiler_semantics|parser|parser_driver|codegen|formatter|checker)\.([A-Za-z_][A-Za-z0-9_]*)\s*\(`。

**重数结果：恰好 107**（`compiler_semantics.sico` 77、`compiler.sico` 21、`parser_driver.sico` 4、`checker.sico` 3、`compiler_parser.sico` 2）。→ **107 保持不变**，且它是**静态源级计数**，与 harness 的墙钟竞态无关，故与确定性化正交。

**为何「数字保持」**：107 是源级站点计数（调用点仍在语料中），非测量依赖量。**为何 C1 的拒绝结果已变**：M21（`5005791`）使限定兄弟模块调用可降级（`c1_qualified_sibling_module_call_lowers`，step-0724 §9.3），故这些站点的 `ERR:E-SH-IR-CALL-TARGET` 拒绝已消失——这是 M21 的效应，**不是本 STEP 的确定性化**；本 STEP 不改变 C1 站点数与解析语义。

**本轮动态复证**（M21 的 3 个 qualification 测试在本 worktree 重跑）：`c1_qualified_sibling_module_call_lowers`、`c1_unqualified_declared_call_still_lowers`、`c1_unresolvable_qualifier_is_stable_typed_refusal` 全过（`test result: ok. 3 passed`，9.99s，exit 0）。→ 限定兄弟调用现在降级（exit 0，非空 IR），不可解析限定符仍稳定类型化拒绝 `ERR:E-SH-IR-CALL-TARGET`（M21 语义，与确定性化正交）。

## 8. 未做与诚实判读

- **未跑全量串行 136 组**：串行全量外推约 **4 小时**（12 组子集 1272.92s × 136/12），超出单轮墙钟；串行维度以**最不稳定 12 组边界子集**实测（exit 0，1272.92s，见 §6.2），与全量并行一起构成证据组合，此处仅报外推。
- **未跑全 workspace 测试套件**：只跑 `selfhost_compiler` 与 `census`（AGENTS.md 红线：窄范围改动不机械跑全 workspace）。
- **`tools/verify.ps1 -Scope match`**：已在 wt-26 实跑并记录——`[PASS] match ledger freshness (offline)`、`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`、`VERIFY_OK`、exit 0。`tools/verify.ps1:47` 由 `$PSScriptRoot` 推导 `$repoRoot`，故 worktree 内副本指向 worktree 本身（此前「`$repoRoot` 硬编码、无法指向 worktree」的说法是错的）。
- **账本计数行**：`LEDGER_CURRENT sites=546 groups=136`（未变；计数是结构量，稳定性问题只在 verdict 文本）。
