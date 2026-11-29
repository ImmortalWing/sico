# STEP-0672: M22 scc 机器实参分段检测扩展（点分 intrinsic 路径）

> - status: implementation + local verification complete；CALL-SHAPE ×3 字节级修复，套件 277 → 280 passed
> - date: 2026-11-29
> - evidence: `internal-fixture`（Windows x64 / MSVC / 真实 runner，3 测试对 oracle canonical IR 逐字节全等）
> - owner 裁决依据：STEP-0669/0670/0671 的机器拓宽方向（owner「同意」）
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 根因（两层诊断收敛）

[STEP-0671](./STEP-0671-m22-straight-intrinsic-machine-widening.md) 后剩余 10 条失败中的 CALL-SHAPE ×3（`nested_intrinsic_cell_arguments` / `user_call_inside_intrinsic_cell_argument` / `user_call_inside_later_intrinsic_argument`）经两层定位：

1. 第一层假设（`straight_environment_expression_pack` 缺 intrinsic 实参臂）**被定向标记证伪**（臂内标记未触发）；
2. 真层：**scc 机器自己的每实参循环**。其段形状检查前的 `sccall_call_segment` 检测只认单 token 被调（`word_at(next(seg_start)) == "("`）——点分 intrinsic 路径（`sico.text.length(...)`）不被认作调用段 → 落入 fixed-operand 宽度检查 → 宽度与段不符 → `ERR:E-SH-IR-CALL-SHAPE`。

关键事实：scc 机器的每实参级联**早已有** intrinsic 臂（12970 行起，`construct_intrinsic_kind` 门控 + `argument_instructions` 打包，STEP-0656 的 gw 上下文同形状已证）——被拒的只是**段形状检查不豁免**该臂的结果。

## 2. 实施

[scc 机器的段形状检测](../../selfhost/parser.sico)扩展一个分支：当段首 token 为 `sico` 且路径为 `sico . family . member (` 形（generic——不限 family/member）时，`sccall_call_segment` 置真，跳过 fixed-operand 宽度检查。每实参级联的 intrinsic 臂（`construct_intrinsic_kind` + `argument_instructions` + `argument_instruction_count`）由此正常驱动段 advance/emit。**零新增机器、零放宽**——只是让既有 intrinsic 臂的结果被形状检查承认。

## 3. 验证

- CALL-SHAPE ×3 三测试：**逐字节全等通过**（对 oracle canonical IR）；
- 全量套件：**280 passed / 7 failed / 14 ignored**（277 → 280，零回归）；
- 剩余 7 条：split + arena（no-let return 流，W5 语法覆盖）、stream ×3（record 构造字段值的 intrinsic 臂，`construct_field_value_ir` 级联只覆盖原子值——下一刀）、MS-001 台账重冻结、t2_g3（let-binding 运算符实参形状）。

## 4. W4 快照复跑（已执行，双语料保持全绿）

parser.sico 改动 ⇒ 快照重建（compiler Component `b581c4fc…`）复跑双语料，**结果与 STEP-0667 收口口径完全一致**：

- check：**162 = 162 exact / 0 structural / 0 zero**（[w4-check-refusal-reconcile-step0672-final.json](../../docs/evidence/m22/w4-check-refusal-reconcile-step0672-final.json)，SHA `51a45425…`）；
- build：**193 = 162 exact / 31 not-guest-reachable / 0 structural / 0 zero** 且 `composition_matches_frozen=True`（[w4-build-refusal-reconcile-step0672-final.json](../../docs/evidence/m22/w4-build-refusal-reconcile-step0672-final.json)，SHA `4f95eaf8…`）；
- 双报告独立校验均 exit 0；**两个 csv 与 STEP-0667 的对应 csv 逐位相同**（本片改动对 refused 语料零漂移——门扩展只新增降低能力，未触及任何拒绝条目）。W4 对账轴在当前源快照下保持收口。

## 5. 边界

- 未改 Rust oracle、冻结语料、Runtime 限额或七门定义；runner fmt/clippy 干净；`git diff --check` 通过；
- 未运行全 workspace 或独立 CI；**未翻任何门，M22 overall 仍 NO-GO**。

## 6. 复现

```powershell
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- sico_compiler_lowers_nested_intrinsic_cell_arguments_byte_exactly sico_compiler_lowers_user_call_inside_intrinsic_cell_argument_byte_exactly sico_compiler_lowers_user_call_inside_later_intrinsic_argument_byte_exactly --exact
git diff --check
```
