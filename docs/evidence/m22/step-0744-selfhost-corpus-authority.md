# STEP-0744（M69）— 语料权威记录：测试实际执行 v0，声明目标为 v1（无门值变化）

日期：2026-12-17。分支：`feat/selfhost-corpus-authority-record-which-s`（基 `dev`，工作树 `wt-69`）。
范围：`docs/adr/ADR-0015-compiler-bootstrap-closure-v0.md`、`selfhost/README.md`、本文档。未触碰任何语料 JSON、任何测试文件、任何摘要、任何门值。

## 0. 结论摘要（owner 2026-12-17 裁决，M48 审计差异）

- **测试实际执行的语料是 v0，不是 v1**：`runner/sico-runner/tests/selfhost_compiler.rs` 在 **5 处**引用 `script-build-corpus-v0.json`（行 15348、15611、15906、17057、17208）；仓库内**无任何 Rust / Python / PowerShell 源码加载 `script-build-corpus-v1.json`**。
- **ADR-0015 声明的验收目标语料是 v1**：`docs/adr/ADR-0015-compiler-bootstrap-closure-v0.md:116`（2026-11-28 修正案 §1）把跨实现等价（`A` vs `B`）的对象定为 active `v1` corpus（`script-build-corpus-v1.json`）。
- **本 STEP 不接线测试到 v1、不删除任一语料、不改任何语料内容或摘要**：`script-build-corpus-v0.json` 的冻结摘要因 Rust 后端改动 guest 线性内存（`e963872`，STEP-0351）已 42/42 漂移（[`m22-w3b-component-parity-measurement-2026-11-20.md`](../../reports/m22-w3b-component-parity-measurement-2026-11-20.md)），重冻结须 owner 授权并版本化——接线不是机械测试编辑。
- **无门值变化，M22 仍 NO-GO**：本 STEP 只记录证据与订正文书，不改任何门值（门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO），M22 overall 仍 **NO-GO**。

## 1. 重新验证的事实（任务 1）

### 1.1 五个引用站点（全部指向 v0，无一指向 v1）

`git grep -n "script-build-corpus-v" -- runner/sico-runner/tests/selfhost_compiler.rs`（在工作树 `wt-69`，基提交 `2d5fa8a`）：

```
runner/sico-runner/tests/selfhost_compiler.rs:15320: /// `accepted` entry of the frozen `script-build-corpus-v0.json` on both axes.
runner/sico-runner/tests/selfhost_compiler.rs:15348:         "../../../selfhost/script-build-corpus-v0.json"
runner/sico-runner/tests/selfhost_compiler.rs:15611:     let corpus_bytes = include_bytes!("../../../selfhost/script-build-corpus-v0.json");
runner/sico-runner/tests/selfhost_compiler.rs:15906:             "source_manifest": "selfhost/script-build-corpus-v0.json",
runner/sico-runner/tests/selfhost_compiler.rs:17057:     let corpus_bytes = include_bytes!("../../../selfhost/script-build-corpus-v0.json");
runner/sico-runner/tests/selfhost_compiler.rs:17208:     let corpus_bytes = include_bytes!("../../../selfhost/script-build-corpus-v0.json");
```

其中 3 处是 `include_bytes!`（15611、17057、17208），1 处是 `include_str!`（15348），1 处是报告元数据 `source_manifest` 字符串字段（15906）。语义一致：全部加载 v0。

全仓库 v1 引用排查（Rust / Python / PowerShell 源码）：

```
$ git grep -n "script-build-corpus-v1" -- '*.rs' '*.py' '*.ps1'
(无输出)
```

即：**没有任何 Rust / Python / PowerShell 源码加载 v1**。v1 仅出现在文档（ADR-0015、ROADMAP、plans、reports、dual-implementation-register）与 v1 语料文件自身，以及 v0→v1 的生成记录。

### 1.2 ADR-0015 声明 v1 为 active 的行

`docs/adr/ADR-0015-compiler-bootstrap-closure-v0.md:116`（2026-11-28 修正案 §1）：

```
1. **Cross-implementation equivalence (`A` vs `B`)**: ... on the active `v1` corpus (`script-build-corpus-v1.json`) and the self-host compiler source subset.
```

### 1.3 selfhost/README.md 今天说的

`selfhost/README.md:25`（修正前）：

```
| `script-build-corpus-v0.json` | 构建语料（42 accepted / 193 refused） |
```

只列 v0，且未区分「测试执行」与「声明目标」两个角色。本 STEP 修正为两行（见 §3）。

### 1.4 两语料计数与摘要（本 STEP 前后一致，未改）

| 语料 | schema | accepted | refused | 冻结摘要（基提交 `2d5fa8a`，= tip `c593391` 的父提交；`2d5fa8a..c593391` 未触碰语料文件，故 tip 摘要相同） |
|---|---|---|---|---|
| `script-build-corpus-v0.json` | `sico.m22.script-build-corpus.v0` | 42 | 193 | `dd0104978e…bbb87c9` |
| `script-build-corpus-v1.json` | `sico.m22.script-build-corpus.v1` | 42 | 193 | `c78d9472c0…095db9c` |

（`grep -o '"rust_script_build": "accepted"'` / `"refused"` 计数；`sha256sum` 摘要。）

## 2. 裁决与理由（任务 2）

**owner 2026-12-17 裁决（M48 审计差异）**：

1. **不删除任一语料**，v0 与 v1 均保留。
2. **不改任何语料内容或摘要**。
3. **本 STEP 不接线测试到 v1**。
4. **v1 保持声明目标**；**v0 保持实际执行语料**。
5. **如实记录差异**：ADR 加日期修正案，原文保留可读；`selfhost/README.md` 写明测试实际执行的文件。

**为何接线不是机械编辑**：[`m22-w3b-component-parity-measurement-2026-11-20.md:24`](../../reports/m22-w3b-component-parity-measurement-2026-11-20.md) 记录冻结 v0 语料在 Rust 后端改 guest 线性内存（`e963872`，STEP-0351）后 **42/42 摘要漂移**；重冻结须 owner 授权并版本化。把测试从 v0 切到 v1 会改变被测摘要对象，属于重冻结范畴，须单独授权，不在本 STEP。

## 3. 改动（任务 2/3）

### 3.1 ADR-0015 日期修正案（2026-12-17）

新增一节 `## Amendment (2026-12-17, owner ruling: executed corpus vs declared target corpus)`，位于 2026-11-28 修正案之后、`## Links` 之前。原文与 2026-11-28 修正案均**逐字保留**；新节明确是修正案（标题含日期与 owner 裁决），内容四点：

1. **执行的语料是 v0**（五个引用站点；无源码加载 v1）。
2. **声明目标是 v1**（2026-11-28 修正案 §1 不变）。
3. **接线到 v1 有门禁**：v0 摘要 42/42 漂移（`e963872`，STEP-0351），重冻结须 owner 授权 + 版本化；授权前测试继续执行 v0，不动任何语料/摘要/测试文件。
4. **门值后果**：不删语料、不改摘要、无门值变化；差异记录于 STEP-0744；M22 仍 NO-GO。

### 3.2 selfhost/README.md 语料表修正

`selfhost/README.md:25` 单行（仅 v0）改为两行，各写明角色：

```
| `script-build-corpus-v0.json` | 构建语料（42 accepted / 193 refused）——**测试实际加载的语料**：`runner/sico-runner/tests/selfhost_compiler.rs` 在 15348/15611/15906/17057/17208 行引用它，任何测试不加载 v1（STEP-0744） |
| `script-build-corpus-v1.json` | 构建语料 v1（42 accepted / 193 refused）——**ADR-0015 声明的验收目标语料**（ADR-0015:116 修正案 §1）；当前无测试加载它，接线到测试须 owner 授权版本化重冻结（STEP-0744） |
```

## 4. 无门值变化与 M22 仍 NO-GO（任务 4）

- 本 STEP 未触碰任何门值。真源（`docs/plans/M22-compiler-self-host.md:13` 与 `docs/STATUS.md:12`）：**门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO**。
- **M22 overall 仍 NO-GO**（唯一真源 `docs/STATUS.md` 与 `docs/plans/M22-compiler-self-host.md`）。本 STEP 是记录/订正步，不推进任何门或 STEP 前沿编号的验收语义（STEP-0744 编号本身是记录编号，与 M22 前沿 STEP-0735 的推进无关）。

## 5. 验证清单

**已跑（本机，Windows，工作树 `wt-69`，tip `c593391`；测量以基提交 `2d5fa8a` 为对照，`2d5fa8a..c593391` 只触碰本文档/ADR/README 三文件，故 §1 测量在 tip 上仍成立）**

| 命令 | 结果 |
|---|---|
| `git status --short`（改前） | 干净（无既有修改） |
| `git diff --stat dev...c593391`（已提交，tip） | `docs/adr/ADR-0015-…md` **+30/−0** / `docs/evidence/m22/step-0744-….md` **+157/−0**（新增）/ `selfhost/README.md` **+2/−1**；合计 **189 insertions, 1 deletion** |
| `git diff --check` | 干净（exit 0） |
| `git diff --stat dev...c593391 -- selfhost/script-build-corpus-v0.json selfhost/script-build-corpus-v1.json runner/sico-runner/tests/selfhost_compiler.rs docs/ROADMAP.md` | 空（语料 JSON、测试文件、ROADMAP:439/:458 均未动） |
| README 旧措辞单行检查（§6，revert-red） | 旧行**红**（不匹配）、新行**绿**（匹配） |
| `.\tools\verify.ps1 -Scope docs` | **`VERIFY_OK scope=docs` exit 0**（2026-12-17，`validate-step-0124` PASS、`validate-v1-version-single-source` PASS、user-guide switcher PASS、`git diff --check` PASS；log `target/verify-logs/verify-docs-20261217-142201.log`） |

**未跑（主动不跑，理由）**

- `-Scope core`（本 STEP 只改文档，未触碰任何 Rust crate/边界；且 `-Scope core` 在本机已知失败，见 tower 提示）。
- `-Scope runner` / `-Scope ui`（未改 runner/UI 代码）。
- 任何语料重冻结、任何 cargo 测试（未改测试文件，无需重跑）。
- 任何门复审（本 STEP 非翻门步）。

## 6. Revert-red（任务 6）：README 单行检查

用于捕捉旧措辞（README 只说 v0、未区分角色）的**单行检查**（固定字符串，无正则转义歧义）：

```bash
grep -qF '| `script-build-corpus-v0.json` | 构建语料（42 accepted / 193 refused）——**测试实际加载的语料**' selfhost/README.md
```

- **红态（旧行）**：把 `selfhost/README.md:25` 换回旧措辞 `| \`script-build-corpus-v0.json\` | 构建语料（42 accepted / 193 refused） |`，上述检查**退出码 1（不匹配）**——旧措辞不含「测试实际加载的语料」标记。
- **绿态（新行）**：当前（修正后）`selfhost/README.md` 含该标记，上述检查**退出码 0（匹配）**。

实测（`grep -qF`，固定字符串；红态取旧措辞所在的 `dev` 文件内容做单行判定，不修改工作树；等价于把该行换回旧措辞。注意 tip `c593391` 的 `HEAD:selfhost/README.md` 已是**新**措辞，故红态必须从 `dev` 取）：

```bash
# 绿态（当前文件）
$ grep -qF '| `script-build-corpus-v0.json` | 构建语料（42 accepted / 193 refused）——**测试实际加载的语料**' selfhost/README.md; echo $?
0

# 红态（旧 `dev` 行；旧行确在 dev 中，grep -cF 计数 = 1）
$ git show dev:selfhost/README.md | grep -qF '| `script-build-corpus-v0.json` | 构建语料（42 accepted / 193 refused）——**测试实际加载的语料**'; echo $?
1
```

（注：用 `grep -E` 且以 `^|` 开头写此检查是**错误**的——ERE 里 `^|` 是「行首或空」的交替，会匹配每一行、恒绿；故必须用 `grep -qF` 固定字符串，如上。）

## 7. 复跑与确认（完成前检查）

- **已复跑**：`.\tools\verify.ps1 -Scope docs`（文档/规划合同 `validate-step-0124` + `validate-v1-version-single-source` + user-guide switcher + `git diff --check`）→ **`VERIFY_OK scope=docs` exit 0**（2026-12-17，log `target/verify-logs/verify-docs-20261217-142201.log`）。
- 区分本次改动与既有未提交文件（改前 `git status --short` 为空，故全部未提交文件即本次改动）。
- 报告确切命令、平台、证据等级与残留阻塞，不粉饰。

## 8. 开放 follow-up（不在本 STEP 内）

1. **接线测试到 v1**：待 owner 授权的版本化重冻结（v0 摘要 42/42 漂移，[`m22-w3b-component-parity-measurement-2026-11-20.md:24`](../../reports/m22-w3b-component-parity-measurement-2026-11-20.md)）。授权后另开 STEP 把五个引用站点切到 v1 并重测。
2. **v1 与 v0 计数一致但摘要不同**（v0→v1 accepted SHA 42/42 不同，`docs/ROADMAP.md:13`）：这是既知事实，本 STEP 不裁决其验收口径，仅记录执行/声明差异。
