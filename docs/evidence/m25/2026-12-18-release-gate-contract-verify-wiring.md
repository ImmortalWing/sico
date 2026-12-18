# 2026-12-18 — M79：把 v1.0 发布门契约校验器接线为 `verify.ps1 -Scope docs` 的显式步骤（含 revert-red 证明）

日期：2026-12-18。任务：M79 release-gate-contract-wire（分支 `feat/m79-release-gate-contract-wire-make-the`，worktree `wt-79`）。承接 M78（契约 + 登记 + 校验器已合并）。M78 §11 明示「未改动 `tools/verify.ps1`（M79 单独接线本校验器到 verify scope）」——本任务关闭该缺口：`tools/validate-release-gate-contract.ps1` 现为 `.\tools\verify.ps1 -Scope docs` 的最后一个显式步骤。**未取号 STEP**（沿用 M25 计划「no STEP numbers reserved」），以日期命名。

## 1. 改动内容

### 1.1 `tools/verify.ps1`（`-Scope docs` 新增步骤）

在既有 docs 步骤（validate-step-0124 → validate-v1-version-single-source → user-guide switcher → status-truth guard → git diff --check）之后新增：

```powershell
Invoke-LoggedStep -Label 'validate-release-gate-contract' -Action {
    $validatorOut = & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot 'tools\validate-release-gate-contract.ps1') 2>&1
    if ($LASTEXITCODE -eq 0 -and -not ($validatorOut -match 'VALIDATE_RELEASE_GATE_CONTRACT_OK')) {
        $validatorOut += 'VALIDATE_RELEASE_GATE_CONTRACT_OK_MISSING: validator exited 0 without its summary line'
        $global:LASTEXITCODE = 1
    }
    $validatorOut
}
```

- 以**子进程**调用（与 user-guide switcher 步骤同 idiom），而非 `& script.ps1`。原因：`verify.ps1` 顶部 `Set-StrictMode -Version Latest` 会被调用脚本继承，而校验器对不含 `source_clause` 的要求对象访问 `$r.source_clause`——在 StrictMode Latest 下该访问对缺属性对象直接抛错，导致步骤以「在此对象上找不到属性 source_clause」红掉。子进程隔离 StrictMode，校验器自管 `$repoRoot = Split-Path -Parent $PSScriptRoot`，把两个文件解析到 `verify.ps1` 所运行的树（本 worktree）。
- 步骤经 `Invoke-LoggedStep` 读取子进程退出码：非零 → `[FAIL] validate-release-gate-contract (exit=1, …)` → `exit $exitCode`，scope 变红。零 → `[PASS]`，并把校验器汇总行打印出来。
- **r1 加固（review-m79-r1 观察项）**：子进程 exit 0 但未打印汇总行也判失败——捕获输出并断言含 `VALIDATE_RELEASE_GATE_CONTRACT_OK`，否则追加 `VALIDATE_RELEASE_GATE_CONTRACT_OK_MISSING` 并置 `$global:LASTEXITCODE = 1`。空 stub `exit 0` 实测：`[FAIL] validate-release-gate-contract (exit=1)` + `VALIDATE_RELEASE_GATE_CONTRACT_OK_MISSING: validator exited 0 without its summary line`；恢复真校验器后重跑绿。净增 ~4 行，满足「≤5 行」门槛。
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

## 6. r1 返工（review-m79-r1，seq 170，p2-1items / fix-then-merge）

**评审发现（P2 数据完整性回归）**：首版 WP0-B 状态行插入使 `docs/plans/strategy-review-replan-v1.md` 从 229 行增至 231 行（hunk `@@ -51,6 +51,8 @@`），把冻结契约 `release-gate-contract-v1.json` 与 `docs/ledger/decision-register-v1.json` 中指向该文件的 **11 处** `source` / `source_clause` 精确行号整体后移 +2（例如 `REQ-VERIFY-SCOPE-DOCS` 215 实际落在 217、`DEC-M25-RELEASE-SCOPE` 60 实际落在 62）。校验器只对 `source.line` 做**范围**检查（第 10 项），故 `-Scope docs` 仍绿、无法捕获——与 M78 r1 订正 11 处行号同类的漂移。

**修复（不改契约 JSON、不重新推导行号）**：把 WP0-B 状态行改为**行数中性**——状态文本直接接在「退出条件」行之后，占用原有空行位置、不再新增行，文件回到 229 行，11 处行号语义与 M78 冻结一致。行号重新推导需授权的契约重新冻结（另立任务），本任务不做。

**证明（命令与结果）**：

| 检查 | 结果 |
|---|---|
| `[IO.File]::ReadAllLines('docs/plans/strategy-review-replan-v1.md').Length` | **229**（dev `ca6545a` 亦为 229；按评审意见用 `ReadAllLines` 而非 `Measure-Object -Line`，后者对数组输入计数偏低） |
| 11 处行号 dev `ca6545a` vs 新 tip 同下标文本比对 | **11/11 `identical=True`**，`mismatches=0` |
| `.\tools\verify.ps1 -Scope docs`（含加固） | exit 0，**6/6 PASS**，`VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10` |

**11 处行号比对明细**（`git show dev:docs/plans/strategy-review-replan-v1.md` 与 `[IO.File]::ReadAllLines` 取同一行号，逐字相等）：L60（`REQ-RFC-0056-V1-BATCH4-MATCH-OPTION` source / `DEC-M25-RELEASE-SCOPE` source）= 发布范围段；L61（`REQ-VERIFY-SCOPE-INDEPENDENT-RESULTS`）= release-windows 门禁段；L62（`REQ-SIG-AUTHENTICODE-DEFERRED` `source_clause` / `DEC-M25-SIGNING-DEFERRAL`）= Authenticode 段；**L215/216/217/218/219 = `-Scope docs` / `-Scope match` / `-Scope ui` / `-Scope runner` / `-Scope core` 五行**；L223 = release-windows 质量门段。五条 `-Scope` 行与 60/62 两处指针逐字相同。

**加固实测**（见 §1.1）：把 `tools/validate-release-gate-contract.ps1` 临时替换为 `exit 0`（不打印汇总行）→ `-Scope docs` **exit 1**，`[FAIL] validate-release-gate-contract (exit=1)` + `VALIDATE_RELEASE_GATE_CONTRACT_OK_MISSING: validator exited 0 without its summary line`；从 `%TEMP%` 逐字节恢复（sha256 `e6f4cac8…`，`git status` 中该文件无残留）后重跑 **exit 0**。

日志（`target/verify-logs/`，未提交）：r1 绿 `verify-docs-20261218-164532.log`、加固红 `verify-docs-20261218-164552.log`、恢复后绿 `verify-docs-20261218-164628.log`。首版日志 `…161554.log`（红）/ `…161614.log`、`…161827.log`（绿）仍与 §2/§3 一致。契约与登记 sha256 全程未变：`6e72a5cc…` / `d96eb8ab…`。
