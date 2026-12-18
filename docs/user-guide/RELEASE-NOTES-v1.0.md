> [English](./RELEASE-NOTES-v1.0.en.md) · [中文](./RELEASE-NOTES-v1.0.md)

# v1.0 release notes（候选；尚未发布）

> status: **candidate / release NO-GO until clean-host drill and full regression are recorded**（2026-12-03）
> workspace version: `0.1.0`（owner 裁决 O6：仅 release GO 时 bump `1.0.0`）
> authority: [STEP-0706](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0706-m25-owner-decisions-o1-o6.md)、[M25 计划 §3](../plans/M25-release-v1-completion.md)、[STEP-0697 §3](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0697-m25-release-gate-adjudication.md)

## 冻结范围（O2）

- v1.0 冻结 `SEMANTICS.md` 的 **52 条【确认】**规则。
- **21 条【草案】**不是 v1.0 规范：列为 v1.1 冻结候选；其 16 组 oracle 语料（16 正 / 12 反）保留在 `semantic-cases/manifest.json` 的 `draft_bucket_c_groups` 独立键，不并入 v1.0 正式 `groups`。
- batch 1–4 的破坏性变更与迁移说明见 [LANGUAGE-V1-MIGRATION](./LANGUAGE-V1-MIGRATION.md)；`for` / `in` / `some` / `none` 是唯一在役破坏性保留字引入。
- 固定宽度 `I64`/`U64` 是 v1.0 数字子集；`Int`/`Decimal` 任意精度为显式限制（RFC-0003 保持 `proposed`），见 [LIMITATIONS](./LIMITATIONS.md)。

## 原生 UI 机制（O3）

- v1.0 交付 Sico 原生 UI 库机制面 G1–G6：真 OS 窗口、guest 可观测的逐字节帧、`closed` 事件（诚实降级口径）、click 路由到节点句柄、跨进程确定性帧、clean-room-consumer 真源码 × 真窗口。
- **`ui@1` 的 `select` 事件在 v1.0 不产生**。G4 按门文本原文 click 口径判达成；`select` 延至 v1.1 合同扩展，RFC-0052 Amendment A3 仅为草案。
- M24 整体的 M17 roster 与门 6/7 仍为 NO-GO，不得由本机制面声明上溢。

## 平台与外部门控（O5）

| 平台 | v1.0 声明 | 证据 / 门控 |
|---|---|---|
| Windows x64 | 唯一原生支持平台 | 安装/升级/卸载 D1–D3（当前为 temp 目录 + 当前用户）；沙箱干净主机演练待执行 |
| Linux x86_64 | runner 层可执行；无 Desktop Host / 安装器 | WSL2 Ubuntu-24.04 runner 全绿（STEP-0126） |
| macOS | 不声明 | 无原生 runner，具名延期 |
| Android | 不声明 | 无授权设备，具名延期 |
| HarmonyOS | 不声明 | M6 外部门，具名延期 |

四条外部门控一次性具名延期，**不是成功证据**：live-model 凭据、公开发布者身份、macOS runner、Android 授权设备。公网 rollout 不在本版本主张内。

## 双实装状态（O1）

- Rust oracle 是唯一权威实现，**不可退役**。
- M22 编译器自举由 owner 2026-12-03 例外宣布 stop-loss + Route-B 重基线；预注册 R3 条件（连续 4 STEP 零前沿进展）实测从未满足，此为例外裁决而非条件达成。该永久 stop-loss 已由 owner 2026-12-15（[STEP-0728](../evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md)）**取消**：M22 回到普通里程碑（经七门 + R6 出口审计可达 GO），R3 四步窗口规则不再适用，路线 A/B/C/D 重新进入范围；门值未变（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO），M22 overall 仍为 **NO-GO**。
- M22 overall 保持 NO-GO；`selfhost/` 现为 **3/9 文件整文件 byte-exact**（`formatter`/`parser`/`compiler_lexer`，2026-12-16 复测，[STEP-0735](../evidence/m22/step-0735-w5-frontier-after-c1.md)），`B == C` 不动点未达成。2026-12-03 快照为 2/8（8 文件整文件 pin 分类，`parser.sico` 另由 511 站/129 组账本覆盖，STEP-0697）；两处口径不同（8 文件 vs 9 文件集），**不可混算**。本版本不得把 self-host 写成 GO。

## 发布与信任

- v1.0 Windows bundle 无 Authenticode 签名（2026-11-29 owner 裁决显式延期）；包级 `--sign-key` 与 Authenticode 不同层，不可互相顶替。
- 版本号仍为 `0.1.0`；仅当 v1.0 release 判 GO 时，在同一次改动 bump `1.0.0` 并重跑 `tools/validate-v1-version-single-source.ps1`。

## 可复现构建要求

- 两次独立 clean 构建的 `sico.exe` / `sico-app.exe` 已实测逐字节相同，前提是固定 `SOURCE_DATE_EPOCH`。该值已固化在 `.cargo/config.toml`（`1700000000`），无需手工导出；SHA256：`3afed5a7…` / `0a76af39…`，证据见 [STEP-0707](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0707-m25-gate3-gate6-verification.md)。

## 当前未闭合门

1. 干净 Windows 主机（Windows Sandbox）内 D1–D3 演练未执行（功能已启用，`RestartNeeded=True`，重启时点待 owner 安排）。
2. M0–M24 回归尚未从一条命令全绿：根 workspace `-Scope core` 的 `cargo clippy` 因环境缺 `gcc.exe`（`ring v0.17.14`）失败，属外部阻塞（需 owner 授权安装）；runner 面唯一红项 `selfhost_local_bounds`（`parser.scalar_ir`/`general_while_function_ir` 各 252 locals，守卫 ≤248）已由 [STEP-0711](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0711-m22-local-bounds-extract-helpers.md) 闭合（252→245，`selfhost_local_bounds` 直跑 1 passed，整份 `parser.sico` 模块 IR 与 Rust oracle 字节一致），门 6 剩余唯一阻塞即上述 `gcc.exe`。
3. `v1.0 release GO/NO-GO` 与 `project §13 completion GO/NO-GO` 两个裁决尚未发布。
