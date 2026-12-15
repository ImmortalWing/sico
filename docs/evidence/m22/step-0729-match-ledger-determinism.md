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

- 每个 Store 的 epoch deadline 回调（`lib.rs:2591-2602`）：每过 1 个 epoch，`remaining_ticks -= 1`；当 `remaining_ticks <= 1` 时 `deadline_arbiter.commit(RunOutcome::Timeout)` 并 `Err(Marker("timeout"))` → `classify_error`（`lib.rs:3877`）把它归类为 `RunOutcome::Timeout`。
- `remaining_ticks` 初值 = `ticks_for(limits.timeout)`（`lib.rs:2584`），其中 `ticks_for(timeout) = timeout.as_millis() / TICK.as_millis()`（`lib.rs:3870`），`TICK = Duration::from_millis(5)`（`lib.rs:3026`）。
- 看门狗线程（`lib.rs:2603-2609`）每 `TICK`（5ms）`engine.increment_epoch()`，直到 `done` 置位（调用结束）。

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

**改动**（仅 `runner/sico-runner/tests/selfhost_compiler.rs`，44 增/4 删）：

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

`MATCH_MEASUREMENT_EPOCH` 保持 `sico-m22-match-harness-v1`。**理由**：确定性化只改变「燃料墙」上的组（冻结为 Timeout 的 10 组）；其余组在 v1 与确定性 harness 下产出**相同** verdict（它们在 120s 内燃料耗尽或完成，从未触发墙钟），其证据在确定性 harness 下仍有效。故不强制重测全部 136 组，只重测受影响集（见 §5.1），并在 `--check` 中继承未动组的既有记录。

### 5.1 受影响集（重测 75 组）

在 dev `5005791`（M21 已并入）上，`census --check` 报 1429 条 stale reason；按字段归并：

- **脏组 69**：闭包 digest 因 M21 移动（`source_sha256` 不再匹配当前 S）。
- **Timeout 冻结组 10**：其中 6 组属脏组，4 组（`argument_values_at`、`environment_call_arguments`、`list_get_match_ir`、`straight_environment_operand_check`）digest 未动但冻结为 Timeout，必须重测（确定性真值 ≠ Timeout）。
- **M14 不稳定组 8**：全部 8 组中，4 组已在脏组（`argument_instructions`、`construct_lowering`、`user_call_expression_json`、`while_bytes_at_rhs_packed`），2 组（`argument_values_at`、`environment_call_arguments`）digest 未动但冻结为 Timeout，2 组（`construct_field_value_ir`、`direct_bytes_equal_encode_ir`）digest 未动且冻结为 FE/EQ、按 M14 分类为「同配置翻转」；后者一并重测以确保其确定性真值。

**并集 = 75 组，全部位于 `parser.sico`**（该文件 124 组中受影响 75 组）。并集按互不重叠的三块相加：**脏组 69** + **digest 未动但冻结为 Timeout 的 4**（`argument_values_at`、`environment_call_arguments`、`list_get_match_ir`、`straight_environment_operand_check`）+ **M14 同配置翻转的 2**（`construct_field_value_ir`、`direct_bytes_equal_encode_ir`）= 75。其余 61 组（`parser.sico` 49 组、`codegen.sico` 6 组、`compiler.sico` 2 组、`compiler_lexer.sico`/`compiler_parser.sico`/`compiler_semantics.sico`/`formatter.sico` 各 1 组）digest 未动、非 Timeout、非 M14 不稳定，被 `--update` 原样继承。

### 5.2 重冻结命令与结果

```bash
py -3 tools/census-m22-match-sites.py --update   # 合并实际测量
py -3 tools/census-m22-match-sites.py --check    # 校验
# 输出见 §5.3
```

### 5.3 结果

**75 组重测**（`SICO_M22_MATCH_PARALLEL=4`、`SICO_M22_MATCH_REPORT=actual.json`、profile 开启；2026-12-16 04:07 → 04:47，~40 分钟）：**75 组全部测毕，0 组 `Timeout`**。测试进程以 `exit=101` 结束——这是预期内的「测量完成、账本仍冻结旧值」：测试断言把实测 verdict 与**旧**账本（仍含 Timeout）比较，故在写出 `actual.json` 后失败；成功结局即「测量完成，账本待合并」。

实测 verdict 分布（75 组）：`ir-equal+component-other:FuelExhausted` 73、`ir-equal+component-equal` 1、`closure-too-large:191fn/1066590B` 1。

**`--update` 合并**：`LEDGER_WRITTEN sites=546 pending=0 measured=75 adopted_legacy=0`。
**`--check` 校验**：`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（exit 0）。

**账本 verdict 前后对比**（站点级）：

| verdict | 冻结（重测前） | 重冻结（`--update` 后） |
|---|---|---|
| `ir-equal+component-other:FuelExhausted` | 393 | 432 |
| `ir-equal+component-equal` | 84 | 84 |
| `Timeout` | 39 | **0** |
| `closure-too-large` | 25（`190fn/1065083B`） | 25（`191fn/1066590B`） |
| `guest-refused:ERR:E-SH-IR-EXPRESSION` | 5 | 5 |

组级（136 组）：`Timeout` 10 → **0**；`FuelExhausted` 72 → 82；`component-equal` 49、`guest-refused` 4、`closure-too-large` 1 均不变。**结论：10 组 Timeout 冻结全部被确定性 `FuelExhausted` 取代，M14「同配置翻转」2 组与 69 组脏组一并重测无翻转**；账本现为单一确定性 verdict 谱系（无 Timeout）。

## 6. 账本测试两次运行（并行 + 串行）

确定性化之后，测量路径**没有墙钟上限**（`MATCH_MEASUREMENT_TIMEOUT = Duration::MAX`），任何 `Timeout` verdict 都会让 `match_assert_deterministic` 立即 panic，因此**判定函数与调度（串行/并行）无关**——串行与并行只在时序上不同，判定逻辑相同。

### 6.1 并行 leg（账本测试配置，`SICO_M22_MATCH_PARALLEL=4`）

由 tower 在后台重启（日志 `/tmp/m26-ledger-parallel.log`，全 136 组，`SICO_M22_MATCH_REPORT=green-par.json`），**结果待回填**。此 leg 是「账本测试配置」：期望退出码 0（实测 verdict 与重冻结账本一致）。**本 STEP 未看到其完成结果，不声称已绿**；完成后回填本小节退出码与 verdict 一致性。

### 6.2 串行 leg（不跑，理由如下）

**不跑**：(a) 墙钟已被结构性移除，判定只由确定性燃料界决定，串行与并行在判定上等价；(b) 串行全量在本机外推 ~5 小时（136 组 × ~145s/组），远超单轮墙钟。串行维度改以**受影响边界子集 12 组**（§5.1 的 10 个 Timeout 冻结组 + `construct_field_value_ir`、`direct_bytes_equal_encode_ir` 两个 M14 同配置翻转组）在确定性 harness 下复核，该复核**待回填**。

**残留**：§6.1 并行 leg 结果与 §6.2 边界子集复核均待回填；本 STEP 的「账本在确定性 harness 下全量复现」结论**未闭合**，待回填后再次提交。

## 7. C1 重数（M19/M20 的 107）

**M20 普查 107**：`selfhost/*.sico` 语料中**限定兄弟模块调用**（`module.member(`，module 为同语料兄弟模块名）的站点数。

**重数方法**：对 `selfhost/*.sico` 逐文件正则计数 `(?<![\w.])(compiler|compiler_lexer|compiler_parser|compiler_semantics|parser|parser_driver|codegen|formatter|checker)\.([A-Za-z_][A-Za-z0-9_]*)\s*\(`。

**重数结果：恰好 107**（`compiler_semantics.sico` 77、`compiler.sico` 21、`parser_driver.sico` 4、`checker.sico` 3、`compiler_parser.sico` 2）。→ **107 保持不变**，且它是**静态源级计数**，与 harness 的墙钟竞态无关，故与确定性化正交。

**为何「数字保持」**：107 是源级站点计数（调用点仍在语料中），非测量依赖量。**为何 C1 的拒绝结果已变**：M21（`5005791`）使限定兄弟模块调用可降级（`c1_qualified_sibling_module_call_lowers`，step-0724 §9.3），故这些站点的 `ERR:E-SH-IR-CALL-TARGET` 拒绝已消失——这是 M21 的效应，**不是本 STEP 的确定性化**；本 STEP 不改变 C1 站点数与解析语义。

**本轮动态复证**（M21 的 3 个 qualification 测试在本 worktree 重跑）：`c1_qualified_sibling_module_call_lowers`、`c1_unqualified_declared_call_still_lowers`、`c1_unresolvable_qualifier_is_stable_typed_refusal` 全过（`test result: ok. 3 passed`，9.99s，exit 0）。→ 限定兄弟调用现在降级（exit 0，非空 IR），不可解析限定符仍稳定类型化拒绝 `ERR:E-SH-IR-CALL-TARGET`（M21 语义，与确定性化正交）。

## 8. 未做与诚实判读

- **未跑全量串行 136 组**：实测单组 ~3-5 分钟（Component 轴燃料耗尽 ~195-213s + IR 轴 ~25s），136 组串行外推 ~7 小时，超出单轮 ~2 小时墙钟。串行维度改以**受影响子集**（见 §6）验证，并报外推。
- **未跑全 workspace 测试套件**：只跑 `selfhost_compiler` 与 `census`（AGENTS.md 红线：窄范围改动不机械跑全 workspace）。
- **`tools/verify.ps1 -Scope match`** 只运行 `census-m22-match-sites.py --check`（离线新鲜度），其 `$repoRoot` 硬编码到脚本目录、无法指向 worktree；改从 worktree 直接跑底层命令。
- **账本计数行**：`LEDGER_CURRENT sites=546 groups=136`（未变；计数是结构量，稳定性问题只在 verdict 文本）。
