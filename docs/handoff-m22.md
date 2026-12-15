# M22 活跃交接单（Living Handoff）

> 本文件只保留当前活跃状态（保持 **< 3 KB**）；历史流水账（STEP-0389 至 STEP-0672 完整原文，396 KB）已逐字归档至 Git 分支 `dev0.0.2` 的 `docs/ledger/handoff-m22-log.md`（提交 `518f9bc`）；当前主干后续 addenda 见 [`docs/ledger/m22-plan-log.md`](./ledger/m22-plan-log.md)。

## 1. 当前目标

- **总状态**：M22 整体仍 **NO-GO**（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO；唯一真源见 [`docs/STATUS.md`](./STATUS.md) 与 [`docs/plans/M22-compiler-self-host.md`](./plans/M22-compiler-self-host.md)）。依 owner 裁决 O1–O6（STEP-0706）已转 **stop-loss + Route-B**，不再阻塞 v1.0 发布；主线在永久 stop-loss 下**恢复主动推进**（活动性变化，非门变化）。
- **最新合并**：`STEP-0719`（2026-12-15，commit `5087654`）—— 将 `codegen.sico` 整文件 pin 的 `ERR:E-SH-IR-EXPRESSION` 定位至 `cg_b_string`（`selfhost/codegen.sico:10612-10635`）的 `cg_b_not(host_call)` if 条件；探针证明 match 主体与前 5 语句可降级，`cg_b_not(cell)` 最小模块即 EXPRESSION（分派上下文相关）。记录见 [`docs/evidence/m22/step-0719-m22-w5-cgb-not-hostcall-if-condition.md`](./evidence/m22/step-0719-m22-w5-cgb-not-hostcall-if-condition.md)。
- **在飞**：`M13`（MSVC oracle 复检 STEP-0719 定位 + step-0719 日期修正）、`M14`（攻击 `cg_b_not(host_call)` 形状）。
- **剩余主线（计划 §3）**：(2) 紧凑二进制 IR 传输 → (3) W5 最小自编译子集 → (4) R5 自举闭环 `B == C` → (5) R6 出口审计。

## 2. 已拍板约束

- 不改 M22 七门值、ADR-0015 `A == B == C`、证据等级、Rust oracle 语义或冻结语料（`selfhost/corpus-v0.json` 235 条 + `selfhost/corpus-w1/`，DIVERGENCE_WAIVER = 0）；账本基线 546 站 / 136 组（`epoch=sico-m22-match-harness-v1`）。
- `selfhost/parser.sico` 与 `selfhost/codegen.sico` 同一时间只允许一个写入方；不得无证据上调 fuel/内存/local 限额；dev-tier 绿灯不可当出口证据（出口证据须独立 CI 裁决 + 门复审）。
- **工具链**：本机 MSVC 可用（VS 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`）；GNU `1.100.0-x86_64-pc-windows-gnu` 不可用于 runner 套件。

## 3. 精确文件路径

- 计划与真源：`docs/plans/M22-compiler-self-host.md`、`docs/STATUS.md`
- 核心 guest 源码：`selfhost/codegen.sico`、`selfhost/parser.sico`
- 冻结语料：`selfhost/corpus-v0.json`、`selfhost/corpus-w1/`
- 前沿证据：`docs/evidence/m22/step-0719-m22-w5-cgb-not-hostcall-if-condition.md`
- 前沿探针与证据：`tools/probe-m22-frontend-frontier.ps1`、`docs/evidence/m22/`
- 流水账：`docs/ledger/m22-plan-log.md`
- 方向记录：`docs/reports/m22-route-b-rebaseline-register-2026-12-09.md`、`docs/reports/m22-w5-direction-review-2026-12-09.md`

## 4. 下一步验证命令

```powershell
# 1) 以 MSVC 重建 M22 oracle（在 runner/sico-runner/ 下执行）
$env:RUSTUP_TOOLCHAIN='1.100.0-x86_64-pc-windows-msvc'
$env:Path="$env:USERPROFILE\.cargo\bin;$env:Path"
cargo test --offline -p sico-runner --test selfhost_compiler sico_compiler_lowers_full_codegen_sico_byte_exactly -- --exact --nocapture
# 2) 文档/规划合同验证
.\tools\verify.ps1 -Scope docs
# 3) M22 账本离线新鲜度
.\tools\verify.ps1 -Scope match
# 4) 前沿探针（PowerShell 7/pwsh；本机未装 pwsh 时以 powershell 5.1 代替）
pwsh -File tools/probe-m22-frontend-frontier.ps1
```
