# M22 活跃交接单（Living Handoff）

> 本文件只保留当前活跃状态（保持 **< 3 KB**）；历史流水账已逐字归档至分支 `archive-v0.0.2-history` 的 `docs/ledger/handoff-m22-log.md`；主干 addenda 见 [`docs/ledger/m22-plan-log.md`](./ledger/m22-plan-log.md)。

## 1. 当前目标

- **总状态**：M22 整体仍 **NO-GO**（真源见 [`docs/STATUS.md`](./STATUS.md)、[`docs/plans/M22-compiler-self-host.md`](./plans/M22-compiler-self-host.md)）。owner 2026-12-15 裁决（STEP-0728）**已取消永久 stop-loss**，M22 回到普通里程碑（七门 + 出口审计可达 GO），**门值未变**。
- **最新合并**：`STEP-0735`（2026-12-16，W5 前沿复探，测量步非翻门）——MSVC 重建后于 `f6475f8` 重跑 71 例探针，判据表较 STEP-0536 记录表 **6 例前移**（全为前端拓宽，STEP-0537~0723），记录表已对账；九源整文件 pin **3 byte-exact / 6 拒绝**，阻塞器仍为 `codegen.sico` `ERR:E-SH-IR-CALL-ARGUMENT`（`cg_stream_alias_section_hex:279`）。前步 `STEP-0724`（M21，C1 限定兄弟调用降级）、`STEP-0722`（REAL GAP 裁决）、`STEP-0719`/`STEP-0720` 已合并；模块集驱动（Phase 2，两模块 `ERR:E-SH-IR-MODULE`）仍为**闭包级**阻塞器。
- **在飞/计划**：`M14`（W5-18b）追同一 `codegen.sico` 阻塞器；模块集驱动（Phase 2）为单一大前端工作项。
- **剩余主线**：(2) 紧凑二进制 IR 传输 → (3) W5 最小自编译子集 → (4) R5 自举闭环 `B == C` → (5) R6 出口审计。

## 2. 已拍板约束

- 不改 M22 七门值、ADR-0015 `A == B == C`、证据等级、Rust oracle 语义或冻结语料（`selfhost/corpus-v0.json` 235 条 + `selfhost/corpus-w1/`，DIVERGENCE_WAIVER = 0）；账本基线 546 站 / 136 组（`epoch=sico-m22-match-harness-v1`）。
- `selfhost/parser.sico` 与 `selfhost/codegen.sico` 同一时间只允许一个写入方；不得无证据上调 fuel/内存/local 限额；dev-tier 绿灯不可当出口证据（须独立 CI 裁决 + 门复审）。
- **工具链**：MSVC 可用（VS 18 Community / `rustc 1.100.0-x86_64-pc-windows-msvc`）；GNU `1.100.0-x86_64-pc-windows-gnu` 不可用于 runner 套件。

## 3. 精确文件路径

- 计划与真源：`docs/plans/M22-compiler-self-host.md`、`docs/STATUS.md`
- 核心 guest 源码：`selfhost/codegen.sico`、`selfhost/parser.sico`
- 冻结语料：`selfhost/corpus-v0.json`、`selfhost/corpus-w1/`
- 前沿证据：`docs/evidence/m22/step-0735-w5-frontier-after-c1.md`
- 流水账：`docs/ledger/m22-plan-log.md`

## 4. 下一步验证命令

```powershell
# 1) MSVC 重建 M22 oracle（cwd=runner/sico-runner/）
$env:RUSTUP_TOOLCHAIN='1.100.0-x86_64-pc-windows-msvc'
cargo test --offline -p sico-runner --test selfhost_compiler sico_compiler_lowers_full_codegen_sico_byte_exactly -- --exact --nocapture
# 2) 前沿探针（worktree 内勿跑 verify.ps1——其 repoRoot 指向主检出）
powershell -NoProfile -ExecutionPolicy Bypass -File tools/probe-m22-frontend-frontier.ps1
.\tools\verify.ps1 -Scope docs
```
