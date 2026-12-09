# STEP-0706 — M25 六项 owner 裁决落地（O1–O6）

日期：2026-12-03。依据：[STEP-0697 §5](./STEP-0697-m25-release-gate-adjudication.md) 的裁决方案。owner 在本会话一次性拍板，**六项全部选推荐项 A**；本步只执行裁决，不伪造尚未取得的证据。

## 1. 裁决记录

| 项 | owner 一句话 | 本步动作 |
|---|---|---|
| O1 | 「M22 按例外转 stop-loss，Route-B 重基线」 | register §2.1 与 M25 计划 §2 写入 **owner override**：预注册 R3 条件未满足，历史 NO-GO 永久固定；M22 overall 仍 NO-GO |
| O2 | 「v1.0 只冻结已确认 52 条」 | LIMITATIONS + release notes 写明 21 条【草案】为 v1.1 候选；16 组桶 C 语料保留在 `draft_bucket_c_groups` 独立键；门 2 技术条款满足 |
| O3 | 「G4 按 click 口径，select 延 v1.1」 | M24 计划 §3 门 5 加 owner裁决注记（历史「G4 部分」逐字保留）；release notes 写明 `ui@1` 的 `select` 在 v1.0 不产生 |
| O4 | 「启用 Sandbox 取干净主机」 | 实测 `Containers-DisposableClientVM` 由 `Disabled` 变为已启用，`RestartNeeded = True`；**不自动重启**，沙箱内 D1–D3 待 owner 安排重启后执行 |
| O5 | 「四条外部门全部具名延期」 | release notes + STATUS：live-model 凭据、发布者身份、macOS runner、Android 设备四条具名延期；平台矩阵按 STEP-0697 §3.4 六行 |
| O6 | 「版本号随裁决 bump」 | 解释为推荐项原文「仅在 v1.0 release GO 时 bump」；当前 release 尚未 GO，故 **0.1.0 不动**，版本守卫保留 |

## 2. 证据与边界

- 所有裁决均来自本会话 owner 对四项结构化问题的显式选择，非代理推断。
- O1 的不可回退点：M22 不得再被描述为 self-host GO；`B == C` 不动点仍未达成。
- O2 的不可回退点：v1.0 冻结面固定为 52 条确认规则，21 条草案不进入 v1.0。
- O3 的不可回退点：release notes 必须显式写出 `select` 在 v1.0 不产生，避免读者误以为已交付。
- O4 的重启时点由 owner 安排；在沙箱 D1–D3 完成前，M25 门 3 的干净主机条款仍未闭合，v1.0 release 不得判 GO。
- O5 的延期只是具名登记，不把缺失证据升级为成功，也不满足项目 §13 完成门。
- O6 的版本号与裁决绑定：若后续 release GO，必须在同一次改动 bump 并重跑 `tools/validate-v1-version-single-source.ps1`。

## 3. 未做

- 未自动重启主机，未在沙箱内执行 D1–D3；未发布 v1.0 release GO。
- 未改 `SEMANTICS.md` 状态标记、未并入桶 C 语料到正式 `groups`。
- 未改 M22 七门/ADR-0015/冻结语料；未 commit/push。
