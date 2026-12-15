# M22 活跃交接单（Living Handoff）

> 本文件只保留当前活跃状态（保持 **< 3 KB**）；历史流水账已逐字归档至 Git 分支 `dev0.0.2` 的 `docs/ledger/handoff-m22-log.md`；当前主干后续 addenda 见 [`docs/ledger/m22-plan-log.md`](./ledger/m22-plan-log.md)。

## 1. 当前目标

- **总状态**：M22 整体仍 **NO-GO**（唯一真源见 [`docs/STATUS.md`](./STATUS.md) 与 [`docs/plans/M22-compiler-self-host.md`](./plans/M22-compiler-self-host.md)）。依 owner 2026-12-15 裁决，**永久 stop-loss 已取消**，M22 回到普通里程碑（七门 + 出口审计可达 GO），**门值未变**；M20 路线 A–D 重入范围，M21 为路线 A 第一扇门。
- **最新合并**：`STEP-0722`（M19，`8c1a6b2`）—— C1 聚类**裁决为真实模块集缺口**：`ERR:E-SH-IR-MODULE` / `ERR:E-SH-IR-CALL-TARGET`，四 pin 全拒限定兄弟调用。见 [`docs/evidence/m22/step-0722-m22-w5-c1-module-set-gap-verdict.md`](./evidence/m22/step-0722-m22-w5-c1-module-set-gap-verdict.md)。
- **在飞/计划**：`M14`（攻 `codegen.sico` `cg_b_string:10622` `ERR:E-SH-IR-EXPRESSION`）；`M21`（planned，C1 限定兄弟模块调用）；前步 STEP-0719/0720 已合并。
- **剩余主线（计划 §3）**：(2) 紧凑二进制 IR 传输 → (3) W5 最小自编译子集 → (4) R5 自举闭环 `B == C` → (5) R6 出口审计。

## 2. 已拍板约束

- 不改 M22 七门值、ADR-0015 `A == B == C`、证据等级、Rust oracle 语义或冻结语料（`selfhost/corpus-v0.json` 235 条 + `selfhost/corpus-w1/`，DIVERGENCE_WAIVER = 0）；账本基线 546 站 / 136 组（`epoch=sico-m22-match-harness-v1`）。
- `selfhost/parser.sico` 与 `selfhost/codegen.sico` 同一时间只允许一个写入方；不得无证据上调 fuel/内存/local 限额；dev-tier 绿灯不可当出口证据（出口证据须独立 CI 裁决 + 门复审）。
- **工具链**：本机 MSVC 可用（VS 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`）；GNU `1.100.0-x86_64-pc-windows-gnu` 不可用于 runner 套件。

## 3. 精确文件路径

- 计划与真源：`docs/plans/M22-compiler-self-host.md`、`docs/STATUS.md`
- 核心 guest 源码：`selfhost/codegen.sico`、`selfhost/parser.sico`
- 冻结语料：`selfhost/corpus-v0.json`、`selfhost/corpus-w1/`
- 前沿证据：`docs/evidence/m22/step-0722-m22-w5-c1-module-set-gap-verdict.md`
- 流水账：`docs/ledger/m22-plan-log.md`
- 方向记录：`docs/reports/m22-route-b-rebaseline-register-2026-12-09.md`

## 4. 下一步验证命令

```powershell
# 1) 以 MSVC 重建 M22 oracle（在 runner/sico-runner/ 下执行）
$env:RUSTUP_TOOLCHAIN='1.100.0-x86_64-pc-windows-msvc'
$env:Path="$env:USERPROFILE\.cargo\bin;$env:Path"
cargo test --offline -p sico-runner --test selfhost_compiler sico_compiler_lowers_full_codegen_sico_byte_exactly -- --exact --nocapture
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
# 前沿探针（pwsh；无 pwsh 时用 powershell 5.1）
pwsh -File tools/probe-m22-frontend-frontier.ps1
```
