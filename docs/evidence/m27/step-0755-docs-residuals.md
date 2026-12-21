# STEP-0755 — 证据：M98 清掉三条已登记的低优先级文档残留

日期：2026-12-21。任务：M98（worktree `wt-98`，分支
`feat/docsresidual-clear-the-three-recorded-lo`，base `dev`，撰写时（round 1）HEAD
`5b683e9`）。本步清掉三条
由更早 tower 工作登记、但一直未修的**低优先级文档残留**，并按 AGENTS.md 的「取更低声称、修权威
文档、不发明新声称」原则先取真实证据再动手。

三条残留互相独立，逐条先验证、后修改：

1. `docs/user-guide/TROUBLESHOOTING.{md,en.md}` 缺少 M92 已交付的减号拒绝措辞；
2. `tools/release-windows.ps1` 把 `checks.sourceRuntimeSmoke` / `checks.extractedSdkSmoke`
   记成 `'3'` 而不是布尔；
3. `docs/reports/script-standard-library-v0.md` 仍在为早已交付的表面写
   “check-accepted, build-refused”。

范围：`docs/user-guide/**`、`docs/reports/**`、`docs/development/**`、
`tools/release-windows.ps1`、`docs/evidence/m27/`（本证据）。`docs/development/**` 是
round-1 审查后由 tower 扩入（为修 `RELEASING.md` 门禁 6/7 的一致性），见 §9。
`crates/**`、`docs/STATUS.md`、gate 文本**未触碰**。

---

## 1. 前置条件：M92 已合入 `dev`

减号措辞必须引用 M92 实际交付的诊断，因此本步在 M92 合入后才能开工。撰写时（round 1）工作树
HEAD `5b683e9` 包含 M92 的合入提交 `7719448`（`Merge branch
'feat/minusoperator-binary-and-unary-minus-che'`，2026-12-21 21:21）与其 STEP-0752 实现
`babe013`。`git merge-base --is-ancestor babe013 HEAD` 在 tip `a6c70ba` 上为真。

## 2. 探针环境：主检出区的 `sico.exe` 是过期的

工作树内没有现成 `sico` 二进制；主检出区 `D:\SorftWare\sico\target\debug\sico.exe`
（2026-12-21 21:22）看似新鲜，但用它探针五个减号形态时**全部返回
`check ok` / exit 0**——包括 M92 明确断言应拒绝的形态。结论：该二进制不是从 M92 合入后的
源构建的，**不能作为证据**。

因此在工作树内自行构建编译器（`cargo build --locked -p sico-cli`，
`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`，35.23s 完成）并用工作树自己的
`sico.exe` 重跑探针。下表即工作树构建二进制的真实输出。

探针源写在 `target/m98-probes/`（构建产物目录，不进版本控制）。

| 探针 | 源 | 真实输出 | exit |
|---|---|---|---|
| 二元 `-`（Int 字面量） | `return 5 - 3` | `E2001 target/m98-probes/int-minus.sico:2:10 expected I64.checked_sub or U64.checked_sub, found the - operator` | 1 |
| 同宽 I64 | `return I64.literal(1) - I64.literal(2)` | `E2001 target/m98-probes/i64-minus.sico:2:10 expected I64.checked_sub, found unchecked -` | 1 |
| 同宽 U64 | `return U64.literal(1) - U64.literal(2)` | `E2001 target/m98-probes/u64-minus.sico:2:10 expected U64.checked_sub, found unchecked -` | 1 |
| 一元 `-`（非字面量） | `let a = 1` / `return -a` | `E2001 target/m98-probes/unary-int-var-minus.sico:3:10 expected I64.checked_sub or U64.checked_sub, found the - operator` | 1 |
| 负整数字面量（对照） | `return -5` | `check ok: target/m98-probes/negative-literal.sico (syntax + semantics)` | 0 |

`--json` 通道的诊断形状（`sico.diagnostics.v0`）：`code = "E2001"`、`key =
"TYPE_MISMATCH"`、`severity = "error"`、`arguments = {expected, found}`。span 覆盖整个
减号表达式而非单独的 `-` 记号：

- 二元 `int-minus.sico`：`range.start = {line 2, column 10, byte 38}`、
  `range.end = {line 2, column 15, byte 43}`（即 `5 - 3`）；
- 一元 `unary-int-var-minus.sico`：`range.start = {line 3, column 10, byte 50}`、
  `range.end = {line 3, column 12, byte 52}`（即 `-a`）；
- 同宽 I64：`range` 从 `2:10` 覆盖到 `2:41`（整个 `I64.literal(1) - I64.literal(2)`）。

人类可读通道打印的 `file:line:column` 即 span 起点。

## 3. 残留 1：TROUBLESHOOTING 缺减号拒绝措辞

### 3.1 改动前的证据

- `docs/user-guide/TROUBLESHOOTING.md` 与 `.en.md` 全文检索
  `minus|checked_sub|E2001|unary|binary`：**零命中**。两份排错表都没有减号拒绝面。
- M92 自己的证据已把这条登记为 follow-up，不是本步发明的问题：
  `docs/evidence/m23/step-0752-m92-minus-check-build-parity.md` §7
  > `docs/user-guide/TROUBLESHOOTING.{md,en.md}`：M88 曾把 `sico.text.replace` 的 build
  > 拒绝措辞同步为 check 拒绝。本片未改该文件（不在本片范围，且其未记载减号拒绝面）；若
  > owner 希望把减号拒绝纳入用户指南排错表，是单行 follow-up。
- 语言矩阵已有该条目（`tests/language-matrix/application-profile-v0.json` 的
  `refused.unchecked-minus-operator`：`check:false/build:false/run:false`，
  `step: "STEP-0752"`），所以排错表缺这一行是纯粹的文档缺口。

### 3.2 改动

在两份文件的 `backend refusal` / `Backend refusal` 节之后各加一节，标题
`## `-` 运算符被拒绝` / `## The `-` operator is refused`，正文逐项引用 §2 的
真实消息与两种措辞，并注明 build 通道以同一诊断拒绝（不再出现「check 通过、build 失败」的
分歧）。两份文件的结构与新增节位置一一对应；`docs/user-guide/check-switcher.ps1` 只校验
第 1 行双语切换器，故新增正文不影响该检查。

措辞刻意克制：只写减号拒绝面与 `I64.checked_sub` / `U64.checked_sub` 的替代写法，不扩写
`*`/`/` 等其他词法器类（属 M92 §7 的独立 follow-up）。

## 4. 残留 2：`sourceRuntimeSmoke` / `extractedSdkSmoke` 记成 `'3'`

### 4.1 改动前的证据

`tools/release-windows.ps1:826-827`：

```powershell
            sourceRuntimeSmoke = '3'
            extractedSdkSmoke = '3'
```

这两个字段名义上对应脚本内两条冒烟，而这两条冒烟验证的输出都是 `'true'`，不是 `3`：

- **Smoke 1（app-host 路径）**，`release-windows.ps1:571-577`：
  `$smokeOutput = @(& $sicoApp run --allow-unsigned-dev --runtime $resolvedRuntime $smokePackage)`，
  随后 `if ($smokeExitCode -ne 0 -or $smokeResult -cne 'true') { throw … }`，
  打印 `==> release smoke (app-host scalar) result: true`。
- **解压后的 SDK 冒烟**，`release-windows.ps1:707-713`：
  `$extractedSmokeOutput = @(& $extractedApp dev $smokeSource)`，随后
  `if ($extractedSmokeExitCode -ne 0 -or $extractedSmokeResult -cne 'true') { throw … }`，
  打印 `==> extracted SDK smoke result: true`。

`'3'` 来自**第三条**冒烟（脚本路径），它在 manifest 里没有对应字段：
`release-windows.ps1:593-602` 跑 `$sico run $scriptSmokeSource`，要求
`$scriptResult -cne '3'` 即失败，打印 `==> release smoke (script checked-add) result: 3`。
这里的 `3` 是该脚本冒烟的**输出值**（`I64.checked_add(1,2)`），不是退出码（退出码为 0），
因此 `'3'` 既不是布尔、也不是退出码。

- 同对象其余字段是布尔：`cleanWorktree = (-not $dirty)`、`qualityGates = (-not $SkipQualityGates)`
  （`release-windows.ps1:823-824`）。
- `git blame`：两行都来自首个发布提交 `1157fd4`（2026-07-16，`feat: add Windows installer
  and release workflow`），早于 RFC-0044。脚本内的注释（`release-windows.ps1:517-520`）说明
  Smoke 1 的源程序已改为 Bool 返回的 `I64.equal(I64.literal(1), I64.literal(1))`，因为
  “The only main shape the current language still emits is Unit/Bool (bare `main() returns
  Int` and unchecked `+` are E2001 since RFC-0044)”。也就是说 `'3'` 是旧冒烟程序
  （`main() returns Int: return 1 + 2`）的残留值，该形态现已 E2001 拒绝。
- 消费方：`tools/validate-release-manifest.ps1` 与 `tools/test-release-manifest.ps1` 对
  `checks.*` **没有任何断言**（全仓检索 `sourceRuntimeSmoke|extractedSdkSmoke` 只命中
  `release-windows.ps1` 本身），故这两个字段是 manifest 里的信息性记录，按诚实口径改写即可。

**判定：应为布尔。** 两条冒烟验证输出 `'true'` 且退出码 0，`'3'` 是已废弃冒烟程序的残留；
同对象其余字段为布尔，取布尔与同对象口径一致。

### 4.2 改动与证明

`release-windows.ps1:826-827` 改为：

```powershell
            sourceRuntimeSmoke = $true
            extractedSdkSmoke = $true
```

证明脚本仍产出合法 JSON（按脚本同深度的 `ConvertTo-Json -Depth 20` 复刻 `checks` 对象，
再用 `py -3` 解析并断言类型）：

```text
EMITTED: {
    "cleanWorktree":  true,
    "qualityGates":  true,
    "gnuCToolchain":  "present",
    "sourceRuntimeSmoke":  true,
    "extractedSdkSmoke":  true
}
VALID JSON: checks.sourceRuntimeSmoke = True | checks.extractedSdkSmoke = True
booleans OK, gnuCToolchain = present
```

整脚本语法复核（`[System.Management.Automation.Language.Parser]::ParseFile`）：
`PARSE OK: tools/release-windows.ps1 has no syntax errors`。

未做完整发布运行（需要 release 构建、安装器与注册表 bundle，且不在本步范围），故未重跑
`release-windows.ps1` 端到端；类型/JSON 口径由上述两条命令证明。

## 5. 残留 3：`script-standard-library-v0.md` 的 “check-accepted, build-refused”

### 5.1 改动前的证据

`docs/reports/script-standard-library-v0.md:52-56`（改动前）：

```markdown
- STEP-0203 correction: `sico.text.replace` is registered in semantics/IR
  but absent from backend emission and is therefore check-accepted,
  build-refused (`unsupported stdlib intrinsic`). The STEP-0083 pilots did
  not exercise it; the previous implemented-boundary list overstated its
  support.
```

该措辞已过时——`sico.text.replace` 现在在 **check 阶段**即被 typed 拒绝：

- 工作树编译器真实输出：
  `E2031 target/m98-probes/text-replace.sico:25:16 unresolved call target
  sico.text.replace`，exit 1（探针源 = 语言矩阵里同一 `sico.text.replace("a","a","b")` 形态）。
- 代码：`crates/sico-semantics/src/checker.rs:3048-3055` 推
  `E2031` / `UNRESOLVED_CALL_TARGET` / `unresolved call target {callee}`。
- 测试：`crates/sico-codegen-wasm/tests/check_build_parity.rs:180-207`
  `text_replace_is_refused_at_check_and_build_agrees` 断言 check 报 `E2031`
  且 `lower_core` 以同一 `E2031 UNRESOLVED_CALL_TARGET` 拒绝。
- 矩阵：`tests/language-matrix/application-profile-v0.json` 的
  `refused.text-replace-backend-gap` 记录
  `check:false/build:false/run:false`，refusal 为
  `typed check refusal: E2031 UNRESOLVED_CALL_TARGET … moved onto the check channel by
  STEP-0749`。
- 同一仓库的用户指南早已同步（`docs/user-guide/TROUBLESHOOTING.md:58`：
  「`sico.text.replace`（check 拒绝，E2031，STEP-0203 登记、STEP-0749 前移至 check）」），
  故该报告是唯一落后的一份。

### 5.2 改动（保留历史框架，标出订正）

原句改为过去时（`… was therefore check-accepted, build-refused …`），并在其下加一条带日期的
订正条目：

```markdown
  - Correction (2026-12-21, M88/STEP-0749): `sico.text.replace` is now a
    typed refusal at check — E2031 `UNRESOLVED_CALL_TARGET` — matching the
    build channel, so the check-pass/build-refuse divergence above is closed.
    The wording above describes the STEP-0203 correction state, not today;
    the shipped
    behaviour is verified by
    `crates/sico-codegen-wasm/tests/check_build_parity.rs`
    (`text_replace_is_refused_at_check_and_build_agrees`).
```

原报告的 2026-07-18 历史陈述**未被改写**，只加了可追溯的订正标注；这与 M92 §7 对历史审计
报告的处理原则（按历史快照保留原措辞）一致。

## 6. 命令与验证

平台：Windows，`Git Bash`；Python 入口 `py -3`（`python` 不在 PATH）；工具链
`1.100.0-x86_64-pc-windows-msvc`（工作区 `rust-toolchain.toml` 钉 `channel = "1.100.0"`，
无 host 键，故取 rustup 默认 host）。

```text
# 前置：M92 已在 dev（round-1 快照，tip `5b683e9`；rebase 后 tip 的 top-8 已不含它们，
#   但二者仍为 HEAD 祖先）
git log --oneline -8                       # 当时 top-8 含 7719448(M92 合入)、babe013(STEP-0752)
git merge-base --is-ancestor babe013 HEAD  # 真

# 构建工作树编译器
cargo build --locked -p sico-cli           # Finished dev profile in 35.23s

# 残留 1 / 3 的真实诊断（工作树自己的 sico.exe）
target/debug/sico.exe check target/m98-probes/{int-minus,i64-minus,u64-minus,unary-int-var-minus,negative-literal,text-replace}.sico
target/debug/sico.exe check --json target/m98-probes/{int-minus,i64-minus,unary-int-var-minus}.sico

# 残留 2 的 JSON 证明
powershell -NoProfile -File /tmp/m98-checks-probe.ps1   # ConvertTo-Json -Depth 20
py -3 -c "import json; …"                              # 断言两字段为 bool True
powershell … [Parser]::ParseFile('tools/release-windows.ps1')   # PARSE OK

# 文档验证入口
powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs   # 见下节结果
```

`tools/verify.ps1 -Scope docs` 结果：全部子步通过——`validate-step-0124`、
`validate-v1-version-single-source`、user-guide switcher、status-truth guard、
`git diff --check`、`validate-release-gate-contract`。

## 7. 刻意未改项（含理由）

- **`sico eval` 的回退输出**：M100（未合入）才会让 eval 渲染语义诊断。本步**没有**把 eval
  当前的回退写法文档化为预期行为，排错条目只描述 check/build 打印的内容。
- **`crates/**`**：零改动（`git diff --stat` 不含任何 crate）。本步不改语义、不改诊断文案、
  不改语言矩阵。
- **`docs/STATUS.md`、gate 文本、里程碑计划**：不属于本任务，未触碰。
- **未新增 `tests/end-to-end/**` 夹具**：减号拒绝面已由 M92 的
  `assert_minus_refusal` 固化，本步只补文档，不重复固化测试。
- **探针源留在 `target/m98-probes/`**：位于构建产物目录（被 `.gitignore` 覆盖），不进版本控制，
  也不改 `tests/end-to-end/**`。

## 8. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `docs/user-guide/TROUBLESHOOTING.md` | 修改 | `backend refusal` 节后新增 `## `-` 运算符被拒绝`，引用 STEP-0752 的两种真实措辞 |
| `docs/user-guide/TROUBLESHOOTING.en.md` | 修改 | 同节的英文对应节 `## The `-` operator is refused`，结构与中文版一一对应 |
| `tools/release-windows.ps1` | 修改 | `checks.sourceRuntimeSmoke` / `checks.extractedSdkSmoke` 由 `'3'` 改为 `$true`（826-827） |
| `docs/reports/script-standard-library-v0.md` | 修改 | `sico.text.replace` 一句改过去时并追加 2026-12-21 日期订正条目（E2031 check 拒绝） |
| `docs/development/RELEASING.md` | 修改（round 1） | 门禁 6/7 由「结果必须为 `3`」改为脚本实际断言的 `true`，并说明 `1 + 2` → `3` 属于哪条冒烟（见 §9） |
| `docs/evidence/m27/step-0755-docs-residuals.md` | 新增 | 本证据 |

---

## 9. Round-1 审查修正（RELEASING.md 门禁 6/7 + 四个单行 nit + scope 扩入）

round-1 审查（`review-feat-docsresidual-clear-the-three-recorded-lo-review-m98-r1-r1.md`，
verdict `p2-1items` / `merge`，reviewed `9ab468e`）确认三条残留全部交付且诊断引文逐字命中，
但给出 1 条 P2-1 与 4 条单行 nit。tower 判 P2-1 的矛盾足够操作化，**把本任务 scope 扩到
`docs/development/**`**，要求在本任务内一并修正后再合入。

### 9.1 RELEASING.md 门禁 6/7（原 P2-1，本步修）

改动前 `docs/development/RELEASING.md:45-46`：

```text
6. 源码 `1 + 2` → Component → `.sapp` → Wasmtime，结果必须为 `3`；
7. SDK ZIP 解压后再次运行同一源码，结果必须为 `3`；
```

与实际脚本不符：门禁 6 对应的 app-host 标量冒烟
（`tools/release-windows.ps1:517-535`，断言 571-577）运行
`main() returns Bool: return I64.equal(I64.literal(1), I64.literal(1))`，要求
`-cne 'true'`；门禁 7 对应的解压后 SDK 冒烟（707-713）同样要求 `'true'`。`3` 来自
**第三条**脚本路径冒烟（593-602，`sico run` 执行 `I64.checked_add(1,2)`，标准输出 `3`，
无对应 manifest 字段）。按清单操作的发布工程师会看到脚本输出 `true`、预期 `3`，误判发布损坏。

改动后（保持文档结构与语言，只作一致性修正）：

```text
6. 源码 Bool 标量冒烟（`main() returns Bool`，`I64.equal(1,1)`）→ Component → `.sapp` → Wasmtime，结果必须为 `true`；
7. SDK ZIP 解压后再次运行同一源码，结果必须为 `true`；
```

并在列表下加一句说明 `1 + 2` → `3` 属于哪条冒烟：

```text
另有一条脚本路径冒烟不在上表编号内：`sico run` 执行 `I64.checked_add(1,2)` 的
script-v0 源，标准输出必须为 `3`（无对应 manifest 字段）。上表 6/7 旧文本的
「源码 `1 + 2` → … 结果必须为 `3`」描述的是 2026-07 首次引入脚本时的 app-host
冒烟（`main() returns Int: return 1 + 2`，经 build → pack → `sico-app run`）；
脚本现已改为 Bool 标量冒烟断言 `true`，今天脚本里仍保留 `1 + 2` → `3` 断言的
只有这条 script-v0 冒烟。
```

历史核对（round-2 审查 P2-1 后补）：`git show 1157fd4:tools/release-windows.ps1` 的
211-236 行确认旧 app-host 冒烟为 `one-plus-two.sico`
（`main() returns Int: return 1 + 2`），经 `sico build` → `sico-app pack` →
`sico-app run --runtime` 断言 `'3'`，解压 SDK 冒烟同样断言 `'3'`；`6520b59`
（2026-09-13，STEP-0144-0172）首次加入 script-path 冒烟（`sico run` +
`I64.checked_add(1,2)`），并在同一 commit 把 app-host 冒烟改为 Bool/`true`。
故旧门禁 6/7 的 `1 + 2` → `3` 描述的是当时的 app-host 冒烟，不是 script-path 冒烟。

### 9.2 四个单行 nit

| nit | 文件 | 改动 |
|---|---|---|
| 一元 `-` 集合不完整 | `docs/user-guide/TROUBLESHOOTING.md` / `.en.md` | 「非字面量操作数」→「整数负字面量除外」/「on anything but an integer literal」（`-"a"`、`-true`、`-I64.literal(3)` 同样被拒，与 M92 测试一致） |
| 「still check and run」 | `docs/user-guide/TROUBLESHOOTING.en.md` | →「still check and build」（与 M92 测试名 `negative_int_literal_still_checks_and_builds` 一致；裸 `main() returns Int: return -5` 需 record ScriptInput 声明才能 run，故只 claim check+build） |
| verify 调用记录 | `docs/evidence/m27/step-0755-docs-residuals.md` | `py -3 tools/verify.ps1 -Scope docs` → `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs`（verify.ps1 是 PowerShell） |
| STEP 引用 | `docs/reports/script-standard-library-v0.md` | 「describes the STEP-0083 state」→「describes the STEP-0203 correction state」 |

为保持双语一致，`TROUBLESHOOTING.md` 的「仍可执行」一并改为「仍可 check 与 build」
（与英文版对齐）；该中文措辞是英文 nit 的同构对应，非新增声称。

### 9.3 与既有 finding 的关系

原 §7 以 `tower.finding` 登记的 RELEASING.md 不一致（finding
`20261221-docsresidual-builder-improve-releasing-md-gates-6-7-record-the-wrong-smoke-result-out-of`）
已被本步落地修正，成为历史记录；该条目已从 §7「刻意未改项」移除，scope 说明与交付表相应更新。

### 9.4 复验

`tools/verify.ps1 -Scope docs` 在 round-1 修正后的 tip（`aa45a0e`）重跑 → `VERIFY_OK`
（六子步全过；日志 `target/verify-logs/verify-docs-20261221-223024.log`）。撰写时（round 1）
`dev` 头为 `5b683e9`；M97 合入后 `dev` 移到 `257a4d2`；round-2 前 tower 已把本分支 rebase 到
`dev`（rebase (finish) 于 `31c15b1`，reflog 可查），在该 rebase 时 `git merge-base dev HEAD` 为
`257a4d2`，`5b683e9` 仍为其祖先；`merge-base` 随每次 rebase 移动，故本步不钉死该值。
在 tip `a6c70ba` 上 `git merge-tree --write-tree dev <branch>` exit 0。round-2 的重跑结果见 §9.5。

### 9.5 Round-2 修正（历史归因句 + dev 头陈述）

round-2 审查（`review-feat-docsresidual-clear-the-three-recorded-lo-review-m98-r2-r1.md`，
verdict `p2-1items` / `fix-then-merge`，reviewed `aa45a0e`）指出 §9.1 新增句把旧门禁 6/7 的
`1 + 2` → `3` 归因给 script-path 冒烟——历史归因不成立。这是「不得发明新声称」要避免的那类
错误。

**自行核对的 git 历史**（非照抄审查结论）：

- `git show 1157fd4:tools/release-windows.ps1` 211-236 行：旧 app-host 冒烟写
  `one-plus-two.sico`（`function main() returns Int: return 1 + 2`），经 `sico build` →
  `sico-app pack` → `sico-app run --allow-unsigned-dev --runtime <wasmtime>`，断言
  `$smokeResult -cne '3'`；解压 SDK 冒烟同样断言 `'3'`。即旧门禁 6/7 文本描述的是**当时的
  app-host 冒烟**，且与文档同 commit（`1157fd4`，2026-07-16）一起引入。
- `6520b59`（2026-09-13，STEP-0144-0172）把 app-host 冒烟改为 `scalar-main.sico`
  （Bool，`I64.equal(1,1)`）并断言 `'true'`，**在同一 commit** 首次加入 script-path 冒烟
  `checked-add-script.sico`（`sico run` + `I64.checked_add(1,2)`，stdout `3`）。

**改动**：`docs/development/RELEASING.md:50` 与 §9.1 同句改为「上表 6/7 旧文本的
「源码 `1 + 2` → … 结果必须为 `3`」描述的是 2026-07 首次引入脚本时的 app-host 冒烟
（`main() returns Int: return 1 + 2`，经 build → pack → `sico-app run`）；脚本现已改为 Bool
标量冒烟断言 `true`，今天脚本里仍保留 `1 + 2` → `3` 断言的只有这条 script-v0 冒烟」。
门禁 6/7 的操作断言（`true`）本就正确，未再改动。

**dev 头 / merge-base 陈述**（§9.4）：`dev` 仍停在 `5b683e9` 的说法改为「撰写时（round 1）
`dev` 头为 `5b683e9`；M97 合入后 `dev` 移到 `257a4d2`」。round-3 审查指出「merge-base 仍为
`5b683e9`」在 tower rebase 后不成立，已按 §9.6 不再钉死该值（在该 rebase 时
`git merge-base dev HEAD` 为 `257a4d2`，`5b683e9` 仍为其祖先）。

**复验**：`powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs`
在 round-2 改动落盘后重跑 → `VERIFY_OK`（六子步全过；日志
`target/verify-logs/verify-docs-20261221-224651.log`；工作树 tip `31c15b1` + 本次改动）。

### 9.6 Round-3 修正（merge-base 陈述不再钉死）

round-3 审查（`review-feat-docsresidual-clear-the-three-recorded-lo-review-m98-r3-r1.md`，
verdict `p2-1items` / `fix-then-merge`，reviewed `e71d909`）确认 round-2 的历史归因逐句成立，
但指出一处在 scope 内的缺陷：§9.4 与 §9.5 写的「merge-base 仍为 `5b683e9`」在 tower rebase 后
不成立。

**核对**（非照抄审查结论，均在 tip `a6c70ba` 上测）：`git merge-base dev HEAD` =
`257a4d2`（不是 `5b683e9`）；
`5b683e9` 仍为 HEAD 祖先（`git merge-base --is-ancestor 5b683e9 HEAD` 真）；reflog 记录
`rebase (start): checkout 257a4d2…` → `rebase (finish): returning to
refs/heads/feat/docsresidual-clear-the-three-recorded-lo`（`31c15b1`），证明是 tower 在
round-2 前把本分支 rebase 到当时 `dev` 的头 `257a4d2`。

**改动**：§9.4 与 §9.5 的「merge-base 仍为 `5b683e9`」改为不钉死该值——写明「撰写时（round 1）
`dev` 头为 `5b683e9`；M97 合入后 `dev` 移到 `257a4d2`；tower 在 round-2 前把本分支 rebase 到
`dev`，在该 rebase 时 `git merge-base dev HEAD` 为 `257a4d2`，`5b683e9` 仍为其祖先；`merge-base` 随
每次 rebase 移动，故不钉死该值」。文件头（第 4 行）的「HEAD `5b683e9`」同样限定为
「撰写时（round 1）HEAD `5b683e9`」，避免被读成当前值。文件内其余对 `5b683e9` 的引用按
round-4 审查一并改为不作「仍为真」断言：§1 的 M92 合入祖先判定限定为「撰写时（round 1）
HEAD `5b683e9`」（同本次改动）；§6 是 round-1 的命令记录——当时 `git log --oneline -8` 的
top-8 含 `7719448` 与 `babe013`，rebase 后 tip `a6c70ba` 的 top-8 已不再包含它们（二者仍都是
HEAD 祖先），故该记录是当时的历史快照。

**复验**：`powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs`
在 round-3 改动落盘后重跑 → `VERIFY_OK`（六子步全过；日志
`target/verify-logs/verify-docs-20261221-230354.log`；工作树 tip 见 `git log --oneline -1`）。

### 9.7 Round-4 修正（不再为其他小节与「当前」git 事实背书）

round-4 审查（`review-feat-docsresidual-clear-the-three-recorded-lo-review-m98-r4-r1.md`，
verdict `p2-1items` / `fix-then-merge`，reviewed `a6c70ba`）确认 round-3 实质成立，指出四处
evidence-precision 问题，均已按审查逐条修正：

- **§9.6 不再为其他小节背书**：原句「§1 的 M92 合入祖先判定与 §6 的命令记录仍为真」不成立——
  实测 tip `a6c70ba` 上 `git log --oneline -8` 的 top-8 为
  `a6c70ba, e71d909, 31c15b1, 1b2c1cb, 257a4d2, 5010d65, ebd8fd9, 7ac7612`，已不含
  `7719448` 与 `babe013`，故 §6 的命令记录在 tip 上不再可复现（二者仍都是 HEAD 祖先）。§6
  的注释与 §9.6 的描述一并改为把 §6 定位成 **round-1 命令记录**（当时 top-8 含二者），
  不再断言其他小节「仍为真」。
- **§1 限定**：「工作树 HEAD `5b683e9`」改为「撰写时（round 1）工作树 HEAD `5b683e9`」；
  `babe013` 祖先判定标注「在 tip `a6c70ba` 上为真」。
- **「当前」merge-base 统一改过去时**：§9.4 / §9.5 / §9.6 三处的「故当前
  `git merge-base dev HEAD` = `257a4d2`」改为「在该 rebase 时 `git merge-base dev HEAD` 为
  `257a4d2`」，并去掉「当前」——round-4 审查时 `dev` 头已到 `19b598d`，merge gate 会把本分支
  rebase 到它，届时原句为假。
- **本文件通则**（此后沿用）：不再包含可被 rebase/merge 推翻的 git 状态（`merge-base`、
  HEAD、`dev` 头、top-N log）的现在时断言；此类数值一律标注其测量 tip。

**复验**：`powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope docs`
在 round-4 改动落盘后重跑 → `VERIFY_OK`（六子步全过；日志
`target/verify-logs/verify-docs-20261221-232334.log`）。在 round-4 tip `39804df` 上
`git diff --stat e71d909..39804df` 只含本证据文件（1 file，71+/13-）；rebase 后 `e71d909`
不再在 HEAD 祖先链上，同一命令会带上 `dev` 的新提交。