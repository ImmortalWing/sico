# M22 plan 历史流水账（当前主干延续）

> **归档说明**：本文件是 `docs/plans/M22-compiler-self-host.md` 审计流水账在当前主干（dev）的延续记录。2026-11-28 冷/热分层瘦身及更早的完整历史（原 §3.1 Historical slice baseline、§3.2 Execution queue、§3.3 S5/S6 闭合阶梯、§8 v1 batch 3 candidates，以及计划头部历史 addenda 与旧状态行，另含 STEP-0389 至 STEP-0672 交接流水账）已随提交 `518f9bc`（"archive historical baggage to dev0.0.2"）逐字归档至分支 `dev0.0.2` 的 `docs/ledger/`。本文件自当前主干起**只追加、不删除、不改写**。

---

## 2026-12-15 — owner 状态/证据修正：主线恢复推进、工具链事实更正（非翻门）

**决策**（owner 指令 2026-12-15）：M22 主线在永久 stop-loss（owner O1–O6，STEP-0706）下**恢复主动推进**——活动性变化，**非门状态变化**。完成合同重申为：

1. **(2) 接入 `sico-ir::binary` 紧凑二进制 IR 传输**（消除 8 MiB 通道墙与序列化燃料开销）；
2. **(3) W5 最小自编译子集**（只补 `selfhost/` 9 文件自身编译必需的前端/codegen 能力）；
3. **(4) R5 自举闭环**（`B == C` 不动点 + `.sapp` 信任链 + 门 4 `B(S)` 预算实测）；
4. **(5) R6 出口审计**（最终回归 + 独立 CI + 七门复审）。

**工具链事实更正**：本机 `1.100.0-x86_64-pc-windows-gnu` 无法构建 runner 测试套件（`gcc`/`cc`/`clang` 均不在 PATH，`/usr/bin/link.exe` 为 Unix link）；MSVC 工具链可用（Visual Studio 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`），M22 oracle 可在本机以 MSVC 重建。STEP-0719 记录中的「主机无 C 编译器 / `BLOCKED-EXTERNAL`」结论**作废**（记录于 [`docs/evidence/m22/step-0723-m22-status-refresh-toolchain-corrected.md`](../evidence/m22/step-0723-m22-status-refresh-toolchain-corrected.md)）。

**本轮未改变**：门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO；M22 overall 仍 **NO-GO**。账本基线未变：`LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`。冻结语料（`selfhost/corpus-v0.json` + `selfhost/corpus-w1/`）未触碰。

**当前前沿**：STEP-0719（合并 `5087654`，2026-12-15）—— `codegen.sico` 整文件 pin 的 `ERR:E-SH-IR-EXPRESSION` 定位至 `cg_b_string`（`selfhost/codegen.sico:10612-10635`）的 `cg_b_not(host_call)` if 条件；W5-18a 已合并（STEP-0720 复检确认 STEP-0719 定位并修正 GNU 失败机制）、W5-18b 在飞。
