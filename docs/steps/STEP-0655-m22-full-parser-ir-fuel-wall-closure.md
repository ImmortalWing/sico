# STEP-0655 — M22 整份 parser canonical IR 燃料墙闭合与声明范围订正

> - created: 2026-11-25
> - status: **implementation + local verification complete；仅 IR 轴闭合**
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §3.3.5 / §10.11 B–C
> - depends: STEP-0654
> - evidence-level: internal-fixture / local measurement（MSVC 交叉验证；GNU 仍为 CI 权威）

## 1. 交付范围

本片闭合整份 `selfhost/parser.sico` 在 split-driver 下的 canonical IR 字节差分，不改变燃料、内存、通道、局部变量、基本块、指令或闭包上限，也不把 IR 通过外推为 Component 通过。

1. 在 `gw_record_construct_rhs_packed` 的全模块 `record_declared` 扫描前增加返回/载荷类型预筛，避免普通调用和类型不可能匹配的 record-shaped 调用支付整模块扫描成本。
2. `scalar_ir` 的函数声明起点改用既有 `gw_find_code_text`，不再把注释或字符串中的 `function` 当作声明锚点。
3. 增加最小注释回归，并在整文件字节差分失败时输出函数/块级结构化差异，便于继续定位真实语义分歧。

## 2. 实现与红测

### 2.1 记录构造查询预筛

`selfhost/parser.sico:7589` 起先确认候选记录名后存在 `(`；随后：

- 非 `ok(...)` / `error(...)` 包装要求 `return_named_type_is` 命中候选记录名；
- 包装形式要求 `result_variant_named_type` 的载荷类型命中候选记录名；
- 任一条件不成立立即返回空结果，不进入 `record_declared`；
- 通过预筛后才执行原有声明扫描和后续详细形状检查。

诊断依据：未优化基线在固定 `800_000_000_000` fuel 下耗尽，命名栈为 `record_declared <- gw_record_construct_rhs_packed <- gw_rhs_packed <- general_while_function_ir <- scalar_ir <- main`。原始 `record_declared` 与 `is_word` 工作实现保留，不以更改比较语义或提高限额绕过该墙。

### 2.2 声明范围订正

`selfhost/parser.sico:23452` 将：

```sico
let fn_start = find_text_from(src, "function", source_cursor)
```

改为：

```sico
let fn_start = gw_find_code_text(src, "function", source_cursor)
```

预筛使整份 parser 首次跑完后，双通道 IR 仅在 `result_variant_named_type` block 0 的 `range.start` 相差 377 B：guest 选中前一条注释中的 `function`，Rust oracle 选中真实声明。结构化差异诊断先锁定该函数与字段，原始字节核对再确认注释命中；没有用修改期望值或放宽 span 检查掩盖差异。

`runner/sico-runner/tests/selfhost_compiler.rs:598` 的最小回归覆盖同一形状：两个真实函数之间放置含 `function phantom` 的行注释。修复前输出长度 1,965 vs 1,967 B、范围起点 167 vs 124；修复后与 Rust canonical IR 逐字节相同。

## 3. 验证结果

工具链：`1.100.0-x86_64-pc-windows-msvc`，独立 `target/parser-opt`，`SICO_SELFHOST_COMPONENT_CACHE=0`。

完整 `selfhost_compiler` 回归：

```text
216 passed / 2 failed / 11 ignored / 0 filtered
145.67 s
```

两项失败均是账本快照尚未刷新，而非产品差分失败：

- `sico_compiler_reproduces_the_frozen_match_site_ledger`：机械函数行号漂移；
- `every_match_site_is_measured_on_the_component_axis`：MS-024 / MS-040 两个新增站点尚无实测摘要。

同轮两个 full-parser 测试均通过。格式化测试文件并重建后，从干净命令调用重跑：

| 验证 | 结果 |
|---|---|
| `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly` | 1 passed，101.04 s；stdout+stderr 与 Rust oracle 共 **10,084,963 B** 逐字节相同 |
| `sico_compiler_ignores_` | 2 passed，8.10 s |
| `record_construct` | 2 passed，8.19 s |
| runner 包 `cargo fmt --check` | exit 0 |
| `git diff --check` | exit 0 |

未运行出口整轮或独立 CI；本机 GNU 仍受缺少 `dlltool.exe` 阻塞。没有记录“优化后的精确 fuel 消耗”，因为函数指令偏移不是燃料测量。

## 4. 边界与残余

- 本片只闭合 **IR 轴**；整份 parser 的 guest Component 发射、非空字节、validator 与冻结摘要均未由本片证明。
- W3-b 当前工件仍为 42 条 accepted 的既有快照；严格口径仍 **0/42**，不得因 parser IR 通过改写。
- 两个新增 match 站点及 48 个受 parser 变更影响的闭包组必须用当前源重新测量；旧的部分测量快照不作当前证据。
- 门状态不变：**M22 overall NO-GO；门 2 PARTIAL；门 3/6/7 NO-GO**。

## 5. 快照

- HEAD：`2e2c4d48eebb47556aa6b7717a19fbb0ac1b0b59`；
- `selfhost/parser.sico` SHA-256：`5cc8e15940b783baf00c4dd8cc28a7263cfb760dbd73b4cd50111386bed51993`；
- `selfhost/codegen.sico` SHA-256：`2db4fc83bc2427e92577682e5eb16b7ec610233fdfa9750b2305803d3b9b5a2e`。

下一 concrete action：完成当前 parser 快照下 50 个受影响/新增闭包组实测并刷新 419 站账本；随后重跑 W3-b 严格测量，再单独尝试整份 parser 的 Component 轴。**未 commit/push。**
