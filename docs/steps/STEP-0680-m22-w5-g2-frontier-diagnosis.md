# STEP-0680 — M22 W5-2（G2）前沿精确定位：嵌套 intrinsic 作 checked 定宽调用实参

> status: complete（诊断片；零生产改动、不翻门）
> phase: M22
> started: 2026-12-01
> completed: 2026-12-01
> owners: autonomous-agent
> evidence class: `internal-fixture`

## 1. Objective

给 W5-2（G2，`compiler.sico` 整文件 pin 为 `ERR:E-SH-IR-EXPRESSION`）定位**当前 guest 前端的真实拒绝形状**，用最小扰动把 STEP-0676 的粗粒度归因收敛到可实现的机器缺口。

## 2. Context and evidence

- [`STEP-0676`](./STEP-0676-m22-w5-slice1-whole-file-pins-and-g3-concat-user-call.md) §4：W5-2 (G2) 是下一刀；整文件 pin 只给 `EXPRESSION` 身份。
- `selfhost/compiler.sico`：`positive_sleb_length` (:360-367) = `U64.checked_div(sico.text.length(positive_sleb_hex(initial)), U64.literal(2))` 的 match 体；`uleb_hex` (:313-330) 是结构相近的 while 函数。
- guest 机器 `selfhost/parser.sico` 多处 `ERR:E-SH-IR-CALL-TYPE`（:1150/:1284/:3058/:3928 等），此前无法判定哪一处命中。

## 3. Scope

只在 `runner/sico-runner/tests/selfhost_compiler.rs` 临时追加/删除诊断用 `#[test]`（**已全部移除**），不改 `selfhost/parser.sico`、`codegen.sico`、任何限额、冻结语料或门。

## 4. Options and decision

- 选项 A：直接改 `parser.sico` 的定宽实参检查 —— 拒绝。二分结果尚未收敛到具体臂，宽放会触碰类型化拒绝底线。
- 选项 B（采用）：最小扰动二分，登记精确前沿，为下一实现 STEP 提供合同。

## 5. Plan

1. 逐形状构造最小程序并用 `run_guest` 取 typed outcome；
2. 收敛到最小拒绝形状；
3. 移除全部临时探针，复跑整文件 pin 确认无回归；
4. 写本 STEP 与索引。

## 6. Changes

- 仅临时诊断测试（已删除）；最终工作树与进入本步前逐字节一致。
- 新增 `docs/steps/STEP-0680-m22-w5-g2-frontier-diagnosis.md` 与索引行。

## 7. Validation

同一次 `cargo test --test selfhost_compiler tmp_probe_g2_frontier -- --nocapture --test-threads=1` 实测（探针现已删除）：

| 探针 | 形状 | 结果 |
|---|---|---|
| A | `uleb_hex`（while + `hex_byte` 用户调用实参 + `sico.text.concat`） | **Output**（完整降低成功） |
| C2/C3 | `sico.text.length(sico.text.concat(…))` / `sico.text.length(hex_byte(…))` | **Output** |
| D1 | `match U64.checked_div(U64.literal(8), U64.literal(2))` | 降低成功 |
| D2 | `match U64.checked_div(sico.text.length("abcd"), U64.literal(2))` | `ERR:E-SH-IR-CALL-TYPE` |
| D3 | `match U64.checked_div(sico.text.length(hex_byte(…)), U64.literal(2))` | `ERR:E-SH-IR-CALL-TYPE` |
| D4 | `match U64.checked_div(sico.u64.to_text(U64.literal(8)), U64.literal(2))` | `ERR:E-SH-IR-CALL-TYPE` |
| C4/C5 | `sico.u64.to_text(match …)` 表达式位置 match | `ERR:E-SH-IR-MATCH-SHAPE`（既有 RFC-0049 范围，非本缺口） |

**结论**：G2 不是 while/concat/嵌套用户调用本身，而是**定宽 intrinsic（`U64.checked_div` 等）的第一实参为非字面量表达式**时缺少把嵌套结果物化到临时 cell 的实参打包臂。此前 `sico.text.length` 的嵌套实参已支持（C2/C3 绿），故缺口局限在 fixed-op 实参路径。

- 探针删除后复跑 `cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1` → **8 passed / 0 failed / 301 filtered**，与 STEP-0676 完全一致。

## 8. Metrics

诊断探针 3 轮，共 11 个最小形状；最终测试二进制行数回到 16,857。无性能数据。

## 9. Risks and follow-ups

- 整文件 pin 的 `EXPRESSION` 身份与最小探针的 `CALL-TYPE` 身份不同 ⇒ `compiler.sico` 在更早位置还有另一个未降低形状；下一实现 STEP 需先解决它，不能直接把 `CALL-TYPE` 当作整文件前沿。
- 本步未修任何机器臂；W5-2 仍未完成，M22 overall NO-GO、七门不变。
- 修复必须保持 typed 拒绝：只允许把「已被类型系统接受」的嵌套实参物化，不放宽非法实参。

## 10. Audit links

STEP-0676 §4；`selfhost/compiler.sico` :313-367；`selfhost/parser.sico` CALL-TYPE 臂。
