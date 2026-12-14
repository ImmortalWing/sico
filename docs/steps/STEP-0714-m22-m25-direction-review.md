# STEP-0714 — M22–M25 回溯方向与代码质量审阅（审阅片）

日期：2026-12-14。性质：**纯只读回溯审阅**（非实现片），遵循 owner 指令「继续推进M22-M25，每完成一步需要回头审阅前几步前进方向和代码质量」。本片**零产品源改动**、零 `cargo`/构建/测试、未 commit/push、未翻任何门。

## 1. 审阅对象与结论

审阅 STEP-0705 → STEP-0711 七片与 [`m22-route-b-rebaseline-register-2026-12-09.md`](../reports/m22-route-b-rebaseline-register-2026-12-09.md)，对每个声称的「已闭合」以当前 HEAD 的可执行证据重新核对（测试函数在位、行号逐字、账本独立复跑、文档交叉），不采信既有登记。

**结论速览**：BLOCKER 0 / MAJOR 3 / MINOR 9。无「把 typed refusal 误述为进度」；M22 永久 NO-GO、M24 NO-GO、M25 NO-GO（门 3 干净主机 + 门 6 残余 + 门 7 BLOCKED）与可执行证据一致。

**三项 MAJOR**（均非既有登记，本次独立复跑/判读才暴露）：

1. **match-site 账本在 STEP-0711 后失效**：独立复跑 `py tools/census-m22-match-sites.py --check` ⇒ `LEDGER_STALE sites=546 reasons=281`（exit 1）。STEP-0711 修改 `selfhost/parser.sico`（新增 `scalar_general_route_count`、内联 13 处单次使用绑定）后**未重冻结账本**（§7 变更文件清单不含账本），违反 STEP-0687/0690 判据（「改动增删函数必须以固件重测为唯一判据」）。账本最后冻结点 = STEP-0710。
2. **2026-12-09 的 W5 逐函数加宽与 owner O1 stop-loss 方向相反**：O1（STEP-0706，2026-12-03）宣布 M22 永久 NO-GO + Route-B 重基线；六天后 STEP-0709/0710 仍推进 W5 前沿（`EXPRESSION`→`CALL-TYPE`→`RANGE`）。Route-B 登记 §2.3 自述「不再追门」、§4.1「M23 batch-3 立即启」，与 STEP-0709/0710 的实际动作矛盾。
3. **W5 逐函数加宽结构性无法闭合 W5；「前沿位置」是误导性进度指标**：G1 跨模块缺口未做（4/9 文件卡 `use X.f` + `X.f(...)`，`construct_user_call_parts`），逐函数加宽只推进 `codegen.sico` 一个文件、对 4 个 G1 阻塞文件零贡献；「前沿越靠后 = 越接近完成」的指标把「发现下一个隐藏缺口」误读为「进度」（STEP-0705 §3 预测被 STEP-0709 §1 反证；`RANGE` 是被 `char_at` 掩盖的预存缺陷）。

**九项 MINOR**：subject packer 结构重复（6 个同签名近重复函数，`gw_char_at_subject_packed` 含硬编码 JSON 串 / `__h_cap*` 复用 / 逗号惯用法 ×3）；`control_while_function_ir` 局部单元 248 零余量；`RANGE` 守卫行号脆弱（对整份源码长度敏感）；`parser.sico` 持续增长（+2425 行 / +7.7%）；账本 verdict 新增 `Timeout` 类（36 站 `FuelExhausted`→`Timeout`，负载敏感非源码属性）；双实现登记册 2/8 vs Route-B 3/9（「2/8」分母陈旧 8 vs §2 表内实列 9 行；**分类分歧**——dual-impl 判 `parser.sico`「按函数覆盖（无整文件 pin）」而 Route-B §2.1 以模块 IR 分流 pin 判其 byte-exact；§2 表另两处陈旧——codegen 记 `EXPRESSION` 应为 `RANGE`、parser 记「511 站 / 129 组」应为 546/136）；门 6 clippy 解除结论仅 STATUS 一行无 STEP 溯源（GNU `gcc.exe` vs MSVC `cl.exe` 未闭环）；`verify.ps1 -Scope match` 本机不可跑（`python` 为失效的 WindowsApps 别名桩）致账本失效静默；Route-B 登记 §2.2 G1 卡点行号引用错误（`construct_user_call_parts` 引 :14158，实际 :14712，差 554 行落在 `straight_cell_function_ir` 内，`return_expression_start` 守卫引 :24893 实际 :24889/24890；共 **3 处引用实例 / 2 个错误值**，其余 4 处引用逐字命中）。

## 2. 推荐下一步顺序（价值降序）

1. M25 门 3 干净主机（Sandbox D1–D3，O4 重启时点 owner 安排）。
2. M25 门 6 全量 `cargo test` 复测（wasmtime 联网 + D2D 冻结摘要宿主一致性口径）。
3. **账本重冻结或显式废弃**（MAJOR-1 处置；Route-B §4.3 前置；M22 侧唯一必须立即做的事）。
4. M23 batch-3（Route-B §4.1「立即启」，owner 已裁、至今未启）。
5. G1 跨模块拍平（W5 重启的前置；一次解 4/9 文件）。
6. M24 门 3/6/7（M24 overall 可后置——M25 门 3 只依赖 G1–G6 机制面，按 STEP-0706 O3 注记不依赖 M24 overall）。

**不建议**：继续 W5 逐函数加宽（与 O1 相反、结构性不闭合、每步推高账本重冻结面与局部单元压力）。

## 3. 证据与边界

- 证据等级：`internal-fixture` 级盘点。引用测试/行号/账本数字逐字核对（核对表见报告 §3）；全量 `selfhost_compiler` 套件（≥2h）与 STEP-0711 的 ~106s 行为奇偶**未由本片重跑**（审阅预算内不重跑重型套件），逐条声明。
- 独立复跑项：`py tools/census-m22-match-sites.py --check`（⇒ `LEDGER_STALE`，见 MAJOR-1）；账本结构/verdict 分布 `py` 解析；`parser.sico` 函数/行号/`let` 计数；`codegen.sico` 零 diff 核对。
- 边界：本片只读，未改 `selfhost/`、`runner/`、账本、STATUS/ROADMAP/计划/既有 STEP/dual-impl register；未翻门、未 commit/push。

## 4. 指向

完整发现、各 STEP 证据核对表、方向判读与「什么会证伪本审阅」见 [`m22-m25-direction-review-2026-12-14.md`](../reports/m22-m25-direction-review-2026-12-14.md)。
