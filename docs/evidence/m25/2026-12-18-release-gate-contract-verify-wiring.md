# 2026-12-18 — M79：把 v1.0 发布门契约校验器接线为 `verify.ps1 -Scope docs` 的显式步骤（含 revert-red 证明）

日期：2026-12-18。任务：M79 release-gate-contract-wire（分支 `feat/m79-release-gate-contract-wire-make-the`，worktree `wt-79`）。承接 M78（契约 + 登记 + 校验器已合并）。M78 §11 明示「未改动 `tools/verify.ps1`（M79 单独接线本校验器到 verify scope）」——本任务关闭该缺口：`tools/validate-release-gate-contract.ps1` 现为 `.\tools\verify.ps1 -Scope docs` 的最后一个显式步骤。**未取号 STEP**（沿用 M25 计划「no STEP numbers reserved」），以日期命名。

## 1. 改动内容

### 1.1 `tools/verify.ps1`（`-Scope docs` 新增步骤）

在既有 docs 步骤（validate-step-0124 → validate-v1-version-single-source → user-guide switcher → status-truth guard → git diff --check）之后新增：

```powershell
Invoke-LoggedStep -Label 'validate-release-gate-contract' -Action {
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot 'tools\validate-release-gate-contract.ps1')
}
```

- 以**子进程**调用（与 user-guide switcher 步骤同 idiom），而非 `& script.ps1`。原因：`verify.ps1` 顶部 `Set-StrictMode -Version Latest` 会被调用脚本继承，而校验器对不含 `source_clause` 的要求对象访问 `$r.source_clause`——在 StrictMode Latest 下该访问对缺属性对象直接抛错，导致步骤以「在此对象上找不到属性 source_clause」红掉。子进程隔离 StrictMode，校验器自管 `$repoRoot = Split-Path -Parent $PSScriptRoot`，把两个文件解析到 `verify.ps1` 所运行的树（本 worktree）。
- 步骤经 `Invoke-LoggedStep` 读取子进程退出码：非零 → `[FAIL] validate-release-gate-contract (exit=1, …)` → `exit $exitCode`，scope 变红。零 → `[PASS]`，并把校验器汇总行打印出来。
- 汇总行提取正则新增 `VALIDATE_RELEASE_GATE_CONTRACT_OK` 令牌（在通用 `OK` 之前），保证校验器汇总行总是被打印。
- `.DESCRIPTION` / `.PARAMETER Scope` 的 docs 行同步更新。

### 1.2 `docs/STATUS.md`

「统一验证入口」的 `-Scope docs` 注释补上「+ 发布门契约校验（validate-release-gate-contract）」，与步骤清单一致。

### 1.3 `docs/plans/strategy-review-replan-v1.md`

WP0-B 小节追加状态行（见 §4），记录校验器已被 `verify -Scope docs` 强制、revert-red 已证明，退出条件满足。

## 2. 命令与退出码（2026-12-18，本 worktree `wt-79`）

| 命令 | 结果 |
|---|---|
| `.\tools\verify.ps1 -Scope docs`（干净树） | exit 0，6/6 PASS，含 `[PASS] validate-release-gate-contract` + `VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10` |
| `.\tools\verify.ps1 -Scope docs`（契约被腐蚀） | exit 1，`[FAIL] validate-release-gate-contract (exit=1)`，日志末尾 `PATH_MISSING id=REQ-SEM-CONFIRMED-SNAPSHOT-FROZEN path=SEMANTICS-MISSING.md` / `PATH_MISSING id=REQ-SEM-DRAFT-DEFERRED-V1-1 path=SEMANTICS-MISSING.md` / `VALIDATE_RELEASE_GATE_CONTRACT_FAIL failures=2` |
| 恢复后重跑 `.\tools\verify.ps1 -Scope docs` | exit 0，6/6 PASS，校验器步骤在场 |

日志（`target/verify-logs/`，未提交）：绿 `verify-docs-20261218-161614.log`（`=== STEP: validate-release-gate-contract ===` / `VALIDATE_RELEASE_GATE_CONTRACT_OK …`）；红 `verify-docs-20261218-161554.log`（`=== STEP: validate-release-gate-contract ===` / `PATH_MISSING`×2 / `VALIDATE_RELEASE_GATE_CONTRACT_FAIL failures=2`）。校验器汇总行：**`VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10`**（requirements=38 gates=11 decisions=10）。

## 3. Revert-red 证明（通过 `-Scope docs`，非校验器直跑）

完成定义要求「删掉修复必须让测试红」。本接线为「修复」；证明如下，**腐蚀经 `-Scope docs` 复现**：

1. 备份 `release-gate-contract-v1.json` 到 `%TEMP%`（`C:\Users\Sunjy\AppData\Local\Temp\release-gate-contract-v1.json.m79-backup`），备份 sha256 `6e72a5cc936b42808f095a893b3bdd5a2254a46b8949b5a3ac3e6f5259c2c456`（与 M78 冻结值一致）。
2. 腐蚀工作树契约：`"path": "SEMANTICS.md"` → `"path": "SEMANTICS-MISSING.md"`（影响 REQ-SEM-CONFIRMED-SNAPSHOT-FROZEN / REQ-SEM-DRAFT-DEFERRED-V1-1 两行）；腐蚀 sha256 `2012182159dfbd1e20cc7d854b2ae316ce885dec56392f915935eedd7ea3ab85`。
3. 跑 `.\tools\verify.ps1 -Scope docs` → **exit 1**，步骤命名校验器，失败尾列类型化消息（§2 红行）。
4. 从 `%TEMP%` 备份**逐字节恢复**，sha256 回到 `6e72a5cc…`；`git status` 中契约无残留（只 `tools/verify.ps1`、`docs/STATUS.md`、`docs/plans/strategy-review-replan-v1.md` 为本任务改动）。
5. 重跑 `.\tools\verify.ps1 -Scope docs` → **exit 0**，6/6 PASS，校验器步骤在场。

结论：删除本接线后，同样的契约腐蚀不会使 `-Scope docs` 变红（无任何步骤读取该契约），故接线是真实覆盖；恢复后绿。

## 4. WP0-B 状态（`docs/plans/strategy-review-replan-v1.md` 更新）

WP0-B 退出条件「release-gate contract 能机械列出每项发布要求及其证据入口，现有产物 manifest 继续承载精确候选身份」已满足；本任务把机械校验变为 `verify -Scope docs` 的强制步骤。WP0-B 追加状态行：校验器已接入 `verify -Scope docs`（M79），revert-red 经 scope 级证明；契约/登记 sha256 `6e72a5cc…` / `d96eb8ab…` 与 M78 冻结一致，本任务未改动契约内容。

## 5. 未验证项与后续

- 未运行 `-Scope core`（本机 >90 分钟悬挂，M76 记录，禁止）、`-Scope ui`/`runner`/`match`（发布候选才跑全量）；零 Rust 改动。
- **`tools/README.md:67`** 已登记校验器，但未标注「已接入 `verify.ps1 -Scope docs`」（对照 `check-status-truth.ps1:62` 的「已接入」措辞）；`tools/README.md` 不在本任务 scope（仅 `tools/verify.ps1`、`docs/evidence/**`、`docs/plans/**`、`docs/STATUS.md`），留待后续同步。
