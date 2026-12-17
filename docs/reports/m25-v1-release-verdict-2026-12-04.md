# M25 v1.0 与项目 §13 完成裁决（2026-12-04）

> 权威入口：[M25 计划 §2/§3](../plans/M25-release-v1-completion.md)、[STEP-0697 七门对账](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0697-m25-release-gate-adjudication.md)、[STEP-0706 owner 裁决](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0706-m25-owner-decisions-o1-o6.md)、[STEP-0707 门 3/6 实测](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0707-m25-gate3-gate6-verification.md)、[STEP-0708 formatter 修复](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0708-guest-formatter-block-indentation.md)、[STEP-0711 `selfhost_local_bounds` 修复](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0711-m22-local-bounds-extract-helpers.md)、[Route-B 重基线登记](./m22-route-b-rebaseline-register-2026-12-09.md)。
> 证据等级：全部 `internal-fixture`；干净主机演练与外部门控未执行，不声称 `clean-room-consumer` 或 `production`。

## 1. 两个独立裁决

| 裁决 | 结果 | 一句话依据 |
|---|---|---|
| **v1.0 release** | **NO-GO** | 门 6 未绿（clippy `gcc.exe` 阻塞已消——MSVC `cl.exe` 可用实测 clippy GO；残余 `cargo test` 全量未跑，wasmtime 联网 + D2D 冻结漂移），且干净 Windows 主机 D1–D3 未执行 |
| **project §13 completion** | **NO-GO** | 四条外部门控具名延期、M22 自举 NO-GO、Desktop 平台广度不足，§13 条件未全部满足 |

两个结论彼此独立：审计已完成不等于任何 GO；外部门控的延期不得改写成成功。

## 2. §2 入口门

| 条款 | 状态 | 依据 |
|---|---|---|
| M23 exit audit explicit | GO | STEP-0500，四项目闭合 |
| M24 gate explicit | GO（explicit 为 NO-GO） | M24 计划 §3 门 5 分项状态 + STEP-0706 O3 |
| M22 dual-implementation row | **形式满足** | owner 2026-12-03 例外宣布 stop-loss + Route-B 重基线（STEP-0706 O1）；R3 预注册条件从未满足，M22 永久 NO-GO |
| M19 CI/release green | GO | `verify.ps1` + CI 在役 |
| Owner inputs | GO（全部具名延期或已裁决） | STEP-0706 O2–O6 |

## 3. §3 出口门逐门

| 门 | 判读 | 证据 / 缺口 |
|---|---|---|
| 1 §13 逐项审计 + 两裁决分离 | **GO** | STEP-0668 §4 的 29 条 bullet 级表；本文分别发布两个裁决 |
| 2 语言 v1 冻结 | **GO（限 52 条确认）** | 52【确认】冻结、21【草案】列 v1.1（owner O2）；formatter 幂等 118/118（STEP-0708 后全绿）；冻结语料 byte-exact 235 条；矩阵 34+31 行数不变；迁移说明 `LANGUAGE-V1-MIGRATION.md` |
| 3 M24 机制 + bundle 可复现 + 干净主机 + 演练 | **PARTIAL** | 机制面 G1–G6（G4 按 click 口径，O3）；两次 clean 构建 **byte-identical**（`.cargo/config.toml` 固定 `SOURCE_DATE_EPOCH=1700000000`，SHA256 `3afed5a7…`/`0a76af39…`，STEP-0707 §1）；Windows Sandbox 已启用但 `RestartNeeded=True`、D1–D3 未执行 |
| 4 平台矩阵诚实 | **GO** | 六行声明见 [RELEASE-NOTES-v1.0 §平台与外部门控](../user-guide/RELEASE-NOTES-v1.0.md)；Linux 只声明 runner 层 |
| 5 双实装登记 current | **GO** | [`dual-implementation-register-v1`](./dual-implementation-register-v1.md)，含 O1 例外注记 |
| 6 回归绿 + 文档审计 + STATUS 一致 | **PARTIAL** | `verify.ps1 -Scope docs`/`-Scope match` 均 `VERIFY_OK`；`selfhost_local_bounds` 红项已由 [STEP-0711](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0711-m22-local-bounds-extract-helpers.md) 闭合（`scalar_ir`/`general_while_function_ir` 252→245，busiest 248，守卫 `busiest+8<=256` 未放宽）；**clippy 缺 `gcc.exe` 阻塞经 2026-12-09 复测已消失**——裁决时根 workspace 被强制 GNU 工具链（`RUSTUP_TOOLCHAIN='...-gnu'`），GNU 目标下 `ring` 找 `gcc.exe`（未装）exit 101；现 `RUSTUP_TOOLCHAIN` 未设、活动工具链为 **MSVC**（`host: x86_64-pc-windows-msvc`），`ring` 改用已装 `cl.exe` 编译，`cargo clippy --locked --offline --workspace --all-targets --all-features -- -D warnings` 实测 **Finished 40.67s / 零错误**，`cargo fmt --all -- --check` exit 0，`validate-module-boundaries` = `MODULE_BOUNDARIES_OK`（30 包/4 例外）。**残余**：`cargo test`（全 workspace）未跑——`ensure-wasmtime.ps1` 需从 GitHub 下载 `wasmtime-v46.0.1`（网络连接关闭）+ 已知 D2D 冻结摘要漂移（`frame_corpus_digests_are_frozen`，`controls` 摘要 `a797c72f…`→实测 `1ec38463…`，M24 冻结语料漂移，需 owner 重冻结裁决）；`verify.ps1 -Scope core` 脚本因 wasmtime 联网前置未跑通完整链 |
| 7 两裁决发布 | **GO（本文）** | v1.0 release NO-GO；project §13 completion NO-GO |

## 4. 残留阻塞与下一步

1. **门 6 clippy `gcc.exe` 阻塞已消（2026-12-09 复测）**：根因是裁决时被强制 GNU 工具链；现活动工具链为 MSVC（`RUSTUP_TOOLCHAIN` 未设、`host: x86_64-pc-windows-msvc`），`ring` 用已装 `cl.exe` 编译，全量 `cargo clippy -D warnings` 实测零错误。**无需安装 MinGW/MSVC**；建议把根 workspace 固定到 MSVC 工具链，避免再被切回 gnu 使 `gcc.exe` 问题复发。**残余**：`cargo test`（全 workspace）需 `wasmtime-v46.0.1`（`ensure-wasmtime.ps1` 联网下载失败）且含已知 D2D 冻结摘要漂移（owner 重冻结裁决）。
2. ~~**预存测试债**~~ **已闭合（STEP-0711，2026-12-09）**：`scalar_ir`/`general_while_function_ir` 各回收 7 个 local（252→245），`selfhost_local_bounds` 的 headroom floor 8 重新成立（busiest 248，`248+8==256`），守卫未放宽。
3. **干净主机**：owner 安排重启后在 Windows Sandbox 内执行 D1–D3（安装 / 升级 / 卸载）并留证。
4. **M22 自举**：按 owner O1 的 Route-B 重基线另立轨；**Route-B 重基线登记已落盘**（[`m22-route-b-rebaseline-register-2026-12-09.md`](./m22-route-b-rebaseline-register-2026-12-09.md)），W5 收敛为 3/9 文件整文件 byte-exact（`formatter.sico`/`parser.sico`/`compiler_lexer.sico`），前沿 `general_while_function_ir` `return_expression_start` `RANGE`（预存缺陷），G1 跨模块未做。
5. **外部门控**：live-model 凭据、发布者身份、macOS runner、Android 设备；仅具名延期，未满足 §13。

## 5. 本裁决不改什么

- 不改 M22 七门/ADR-0015；M22 overall 仍 NO-GO，2/8 文件 byte-exact 不构成不动点。
- 不改 `SEMANTICS.md` 状态标记、不把 16 组桶 C 语料并入正式 `groups`。
- 不 bump 版本号：仍 `0.1.0`，仅 release GO 时 bump 到 `1.0.0`。
- 未 commit/push；未发布公网 rollout。
