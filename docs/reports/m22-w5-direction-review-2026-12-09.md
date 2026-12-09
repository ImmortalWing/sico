# M22 W5 方向与质量审阅（2026-12-09 检查点）

> 触发：目标「每完成一步需要回头审阅前几步前进方向和代码质量」。
> 范围：STEP-0676 → 0710（W5 前沿推进战役）。只读审阅，未改代码。

## 1. 方向判读

**W5 前沿推进（codegen.sico 整文件自编译，逐函数加宽）必要但不充分，且与两个硬顶相悖：**

1. **真正的 W5 完成路径 = G1 跨模块链接单元**（STEP-0709 设计分析已备：拍平到单 `Module`，与 Rust oracle `lower_core_modules` 一致，codegen 零改动、缺口在 `scalar_ir`+驱动）。逐函数加宽**不能**闭合 W5——`compiler.sico`/`checker.sico` 等程序文件的自编译依赖 `use X.f` + `X.f(...)` 跨模块解析（G1）。
2. **两个硬顶信号**：`scalar_ir` 已 **252 locals > 248 floor**（`selfhost_local_bounds` 红，STEP-0343 债务）；账本重测 **36 站 `FuelExhausted`→`Timeout`**（墙钟上限判决）。逐函数加宽在**增长 walk 函数**、**放慢测量**。
3. **owner O1 裁定（STEP-0706）**：M22 = **永久 NO-GO（stop-loss，Route-B 重基线）**。因此 W5 战役的正确目标**不是**无限追门 2 GO，而是**收敛为 Route-B 重基线记录**——登记「哪些 `selfhost/` 文件已整文件 byte-exact、前沿停在哪、G1 未做」作为重基线档案。

## 2. 代码质量判读

良好，模式一致：`gw_infix_equality_packed` 的 `compare_op`/`ie_op` 采用 `equal_fixed`/`less_fixed`，与既有 `gcp_op`/`ccp_op`/`operation`/`swh_op`/`sww_op`/`swi_op` 六处同型一致；`is_punct_byte` 补 `I64.literal(60)` 单点局部；locals 纪律（STEP-0709 +2 locals ~88 远离上限、STEP-0705 复用 `gic_single_ok` cell）；typed 拒绝无静默回退、探针用完即删、账本 Timeout 如实记录。

**风险点**：加宽集中在 `gw_*` walk 族，趋势指向上限；账本 Timeout 是规模信号，须在 G1 前处置。

## 3. 结论与下一片方向

W5-15（STEP-0710）完成后：
1. **优先 `scalar_ir` locals 回收 ≥4**（252→≤248，STEP-0249 提取-helper 模式，不放宽守卫）——**M25 v1.0 门 6 唯一非环境红项**，直接解锁 v1.0 release，高价值。
2. **再 G1 跨模块**（若继续 W5）——W5 完成路径。
3. **Route-B 重基线登记收敛**——把 M22 现状登记为重基线档案，替代无限逐函数加宽。
