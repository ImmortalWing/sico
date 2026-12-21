# STEP-0746 — 证据：M27 H4 slice 1 — 自举注释纪律扫描器的纯 Sico 移植（100% 判决对等）

日期：2026-12-21。任务：M82（worktree `wt-82`，分支 `feat/h4dogfood-port-comment-discipline-scanne`，
base `dev`，初版 HEAD `443dd98`，r1 评审对象 `2551efe`，r1 修订 `7d9445e`，本版为 r2 修订后的重提交）。
r1（review-m82-r1，fix-then-merge）指出的问题已全部处理：P1-1 变异语料每 case 独立树、
P2-1 偏差清单更正、P2-2 行级对等措辞 + 输出换行、P2-3 证据/测试卫生。
r2 遗留的 P2 也已处理：`comment_discipline_parity.rs` 头注释仍把 CRLF 称作偏差，改为点名
lone-CR 偏差并注明语料无行边空白；另按可选项把**不可读路径**（目录冒充文件）case 折进判决级
对等注记，并补为测试内的独立 case。

背景：`docs/plans/M27-harness-ai-script-orchestration.md` §H4 第 1 项要求把
`tools/validate-selfhost-comment-discipline.py`（STEP-0508，M22 S5）移植为纯 Sico harness 脚本，
以 `fs-dir@1` + `sico.fs.read` 在**显式读授权**下运行，并在真实仓库文件与注入违规变异语料上达到
**100% 判决对等**（stdout 行级一致、退出码一致、stderr 问题行在路径前缀归一化后行级一致）。
Python 扫描器保持字节原样作为 oracle；`tools/verify.ps1` 与 `tools/validate-selfhost-comment-discipline.py`
**均不改动**（本片只读引用，变异语料是把 `.py` 复制进临时 `tools/` 目录）。

范围：`tests/end-to-end/**`（新增 port）、`runner/sico-runner/tests/**`（新增对等测试 + bootstrap 注册）、
`docs/evidence/m27/`（本证据）、`tools/harness/**`（未触及——本片无 harness 宿主改动，hostcall 与
授权面复用既有 `fs-dir@1` 提供方）。

---

## 1. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `tests/end-to-end/m27-comment-discipline.sico` | 新增 | 纯 Sico 移植（12,748 B / 325 行），`sico check` / `sico build --profile script-v0` 全绿 |
| `runner/sico-runner/tests/comment_discipline_parity.rs` | 新增 | 3 个测试（真实仓库、变异语料、根参数直传），473 行 |
| `runner/sico-runner/tests/bootstrap_bundle.rs` | 修改 | 把 `m27-comment-discipline.sico` 登记进 post-freeze 批次清单（§1 列表） |
| `docs/evidence/m27/step-0746-*.md` | 新增 | 本证据 |

## 2. 移植设计要点

- **规则逐条复现**（对照 Python 源码）：`FORBIDDEN` 16 词（`let set match if while for return end
  function record enum case break continue use module`）；`FILES` = `parser.sico → whole_module=true` /
  `codegen.sico → whole_module=false`；注释 = `trim` 后以 `//` 开头；词检查 = 最大 `[A-Za-z_]` 连续段。
- **词元等价性**：Python 用 `re.split(r"[^A-Za-z_][^A-Za-z0-9_]*", stripped)` 切词，本片用单遍扫描
  累加最大 `[A-Za-z_]` 段。二者产生的候选词元完全一致——FORBIDDEN 全是纯小写字母词，任何含数字/
  标点的 Python 词元都被数字/标点（非 `[A-Za-z_]`）切开，而多字节 UTF-8 字符（首字节 ≥ 0x80）
  在两侧都当作分隔符。故凡能命中 FORBIDDEN 的词元都是且仅是某个最大 `[A-Za-z_]` 段。
- **函数体归属（单遍状态机）**：Python 用 `function_spans` + `owner` 判定注释是否在函数体内；
  本片用单个 `in_body` 标志，逐行先在**当前**状态检查注释，再推进 `function ` / `end function`
  转换。经逐例对照，二者对 `function ` 头（不在自身 span 内）与 `end function` 行（在自身 span 内）
  及嵌套/散落 `function ` 的情况均给出相同归属。Sico 无嵌套函数，故不会出现 span 交叠分支。
- **`fs-dir@1` 探针（判决中立）**：对 `selfhost/` 目录做一次有界 `list_entries(max_entries=64)`
  以行使 `storage.dir` 授权；其失败被忽略（Python 无目录列举门，故探针失败不得改变判决）。
  逐文件判决来自 `fs_dir.stat`（类型化 `DirError.NotFound` → `: missing`，与 Python `path.exists()`
  分支一致）与 `sico.fs.read`（含 `is_utf8` / `utf8_decode`）。**有意不用 `walk`**：扫描器只处理
  两个已知文件而非整树，walk 是死授权，超出 Python 契约范围。无 native 逃生门、无新宿主授权、
  条目数有界。
- **根参数语义**：`main` 读取可选首个参数作根，默认 `.`（= 被授权的读根）。注意 RFC-0060
  `fs-dir` 是被授权根之下的 **`/` 相对语法**：`scope_path_dir` 把 Windows 盘符前缀或反斜杠一律
  拒绝为 `escape`，故树作用域由 runner 的 `--fs-read-root` 授权决定，根参数须是授权根之下的相对
  路径。变异语料因此把同一临时树授权为读根、port 用 `.`；Python 副本靠 `tools/` 位置推导 ROOT。
- **输出换行**：GREEN 行与 RED 问题列表均以 `\n` 终止，匹配参考 `print` 的行结构。在 LF 主机上
  原始字节与参考一致；Windows 文本模式下参考多一个 `\r`，对等测试以行级归一化处理（见 §6）。

## 3. 关键决策：燃料预算

- **现象**：默认 `RunnerLimits::default().fuel = 10_000_000` 下，真实仓库运行以
  `{"class":"resource-limit.fuel","detail":"FuelExhausted","exit":125}` 失败——port 为 O(n)，但每个
  文件做整字节 `utf8_decode` + `split_lines` 两遍外加逐行 `trim`，10M 对 1.6 MiB 的 `parser.sico` 不够。
- **测量**（2026-12-21，`parser.sico`=1,594,025 B + `codegen.sico`=483,659 B，共 2,077,684 B）：
  180,000,000 → `FuelExhausted`（exit 125）；190,000,000 → 正常 RED（exit 1，68 问题行）。
  实际需求介于 180M–190M（≈185M）。
- **裁决**：对等测试经 runner CLI 显式传 `--fuel 2_000_000_000`（≈10.8× 实测），并在测试常量
  `PORT_FUEL` 与文件头注释中记录理由。这是合法显式有界资源选择（与 `fs_dir_source.rs` 自定义
  `RunnerLimits` 同模式），而非无限燃料：**`--fuel` 只覆盖 `limits.fuel`，`timeout` 保持默认 10s**，
  故墙钟 10s 仍是硬上界，失控循环仍被超时兜底。注意 2B 是**上限**而非消耗量：真实仓库运行只
  消耗其所需的 ≈185M 燃料、实测 ~0.31s 墙钟，从未把 2B 跑完——「2B 约 7.4s」的说法不可复现，
  予以删除。预算取 10× 量级余量，避免自举源码继续增长后扫描器被饿死（Python oracle 无燃料上限）。
- **宿主调用**：`hostcall_fuel` 默认 `128<<20` 且运行中重臂（A2 C1-a 按次计费率），主机调用不构成瓶颈。

## 4. 已记录偏差（scoped，均不在语料内触发）

- **r1 更正（P2-1）**：本版删除初版对 CRLF 的**错误**描述。CRLF 实际上**不是**偏差——Python 的
  `Path.read_text(encoding="utf-8")` 用通用换行，`\r\n` 在到达 `lines[end] != "end function"` 比较前
  已被规范化掉（用 CRLF 树实测：Python 与 port 均报同一行的词违规，判决一致）。
- **孤立 CR（old-Mac）行尾**（真实偏差）：Python 通用换行把裸 `\r` 当换行；`sico.text.split_lines`
  只在 LF 上断行，故孤立 CR 文件对本片是**单行**、不以 `//` 开头、返回 GREEN，而 Python 报 RED。
  实测（`function a():\r  return 1\rend function\r// let\r`）：Python RED（第 4 行 `// let`），
  port GREEN——**假 GREEN**。
- **行边的 Unicode 空白**（真实偏差）：Python `str.strip()` 剥 U+00A0 等 Unicode 空白；
  `sico.text.trim` 只剥 0x09–0x0D 与 0x20。实测 `"\u00a0// while"`：Python RED（`// while`），
  port GREEN；`"// let\u00a0"` 则两侧都找到同一词，但回显的行文本不同（`// let` vs `// let\u00a0`）。
- **两者均不可达，语料对等成立**：对等测试断言每个扫描语料文件为 **LF-only**（无 `\r`），真实仓库
  两文件亦实测 0 个 `\r`；语料也不含行边 Unicode 空白。故二者不在语料内触发，记录为 scoped-out
  偏差而非默认；若将来可达，port 需对齐 `trim` 与换行断行语义。
- **非 UTF-8**：Python `read_text(encoding="utf-8")` 对非 UTF-8 抛未捕获 `UnicodeDecodeError`（stderr
  为 traceback，exit 1）；本片 `is_utf8` 为假则 fail-closed 输出 `selfhost/parser.sico: non-utf8`
  并同样 exit 1、stdout 空。二者仅**判决级**对等（exit/stdout/stderr 非空），问题行内容不同——
  测试对该 case 只断言判决级对等（如实，不冒充逐字节）。
- **根参数语法**：绝对根参数（Windows 盘符/反斜杠）被 RFC-0060 拒绝为 `escape`。本片对等测试因此
  用「`alt` 相对根不存在 → 两文件 `: missing`（RED）」证明根参数被尊重而非硬编码 `.`，并在 port
  文件头注释明确根参数为授权根之下的相对路径。

## 5. 验证命令与结果

运行环境：Windows 主机，MSVC 1.100.0（runner workspace 独立工具链，默认 active；根 workspace 为
GNU 1.100.0），Python 3.15.2（`py -3`）。`runner/sico-runner/` 为独立 Cargo workspace。

| # | 命令 | 结果 |
|---|---|---|
| A | `sico check tests/end-to-end/m27-comment-discipline.sico`（主 checkout `sico.exe`） | **EXIT 0**：`check ok (syntax + semantics)` |
| B | `sico build --profile script-v0 --output ... m27-comment-discipline.sico` | **EXIT 0**：组件构建成功 |
| C | `cargo test --test comment_discipline_parity`（runner workspace） | **EXIT 0**：3/3 通过 |
| D | `cargo test --test bootstrap_bundle`（runner workspace） | **EXIT 0**：4/4 通过（含新源登记完整性断言） |
| E | Python oracle 在真实仓库 | **EXIT 1**：RED，68 问题行（全在 `parser.sico`；`codegen.sico` 0） |
| F | `tools/verify.ps1 -Scope docs`（Windows PowerShell 5.1） | **VERIFY_OK**：6/6 检查全过 |

- C 的 3 个测试：`comment_discipline_parity_real_repo_files`（真实仓库，行级对等，预期由 oracle 推导
  而非硬编码 RED）、`comment_discipline_parity_mutation_corpus`（7 case 行级 + 2 判决级——非 UTF-8 与
  不可读路径/目录冒充文件，**每 case 一棵独立临时树**——r1 修正：共享树会让 `missing-parser`
  扫到前一 case 的残留文件，`DirError.NotFound → ": missing"` 路径从未被触发）、
  `comment_discipline_explicit_root_argument_is_honoured`
  （根参数直传，无 Python 时与其他两测试一样 skip）。C 编译 port 走进程内 `sico_cli::run`，
  spawn 真实 `sico-runner` 二进制。
- D 的 `frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle` 断言每个 `tests/end-to-end/**`
  源都在冻结清单或 post-freeze 批次中——本片新源登记后全绿；若漏登记该测试即红（负控制成立）。

## 6. 判决对等表（case → 判决）

`normalise_line` 剥掉首个 `selfhost` 组件之前的前缀并把 `\`→`/`；比较经 `str::lines()` 逐行，
该函数把行尾 `\r\n`（Python 在 Windows 文本模式下 `print` 的输出）与 `\n`（本 port 的字节输出）
都归一化，并丢弃流末尾的换行。故对等是**行级**（路径前缀 + 行尾归一化后逐行一致），而非原始
字节逐字节；LF 主机上原始字节亦一致（本 port 输出换行终止，见 §2）。`files=2` 恒为 2（两文件）。

| case | Python 退出 | port 退出 | stdout | stderr 问题行 | 对等 |
|---|---|---|---|---|---|
| 真实仓库 | 1 | 1 | 空 | 68（全 parser.sico） | ✅ 行级 |
| clean | 0 | 0 | `GREEN files=2` | 空 | ✅ 行级 |
| inside-body-parser | 1 | 1 | 空 | 1 | ✅ 行级 |
| inside-body-codegen | 1 | 1 | 空 | 1 | ✅ 行级 |
| word-parser | 1 | 1 | 空 | 1 | ✅ 行级 |
| word-codegen-outside | 0 | 0 | `GREEN files=2` | 空 | ✅ 行级（证 `whole_module=false`） |
| word-parser-twice | 1 | 1 | 空 | 2（同一行两词） | ✅ 行级 |
| missing-parser | 1 | 1 | 空 | `selfhost/parser.sico: missing` | ✅ 行级（独立树，真触 `NotFound`） |
| non-utf8-parser | 1 | 1 | 空 | 非空（Python traceback / port `non-utf8`） | ✅ 判决级 |
| unreadable-parser | 1 | 1 | 空 | 非空（Python traceback / port `read refused: io:`） | ✅ 判决级 |

变异语料（CLEAN/INSIDE_BODY/WORD/NON_UTF8 常量）为字节精确、LF-only（`write_corpus` 断言），
每个 case 先断言 Python oracle 自身判决（语料确实触发规则），再比对 port。r1 起每 case 一棵
独立临时树（见 §5 注），`missing-parser` 因此真的触发 `DirError.NotFound`（此前共享树让它扫到
前一 case 残留的 `parser.sico` 字节，测试虽绿但该负例从未被行使）。

两个**判决级** case 只断言判决（exit 1、两侧 stdout 空、port stderr 非空），不断言 stderr 文本：
Python 对应行为是未捕获异常（`UnicodeDecodeError` / `PermissionError`-`IsADirectoryError`），
traceback 与平台相关；port 侧则是 fail-closed 的类型化问题行（`non-utf8` / `read refused: io:`）。
`unreadable-parser` 把 `parser.sico` 建成**目录**：Python `path.exists()` 为真、随后 `read_text`
抛错（exit 1）；port `fs_dir.stat` 成功、`sico.fs.read` 拒绝（exit 1）——判决一致。

## 7. 证据标签与诚实性核对

- **`internal-fixture`**：C（对等测试）在进程内构建 port 并 spawn 真实 runner，语料与真实仓库均在
  测试内驱动——判决对等由可复现测试证明，非人工目测。
- **`clean-room-consumer`**：D（bootstrap 登记）与 A/B（`sico check`/`build` 独立于对等测试）在
  harness 消费方验证 port 是合法脚本源、且被冻结语料边界接纳。
- **红线核对**：`tools/validate-selfhost-comment-discipline.py` 与 `tools/verify.ps1` 未改（`git status`
  确认仅 4 个交付文件变更）；无 native 逃生门；无新宿主授权；条目数与燃料均有界；确定性
  （同输入同输出——扫描不依赖目录顺序，`list_entries` 探针结果被忽略）。

## 8. 未运行项 / 如实陈述

- **`tools/verify.ps1 -Scope docs`**：已运行（表 F）——**VERIFY_OK**，6/6 检查全过
  （validate-step-0124、validate-v1-version-single-source、user-guide switcher、status-truth guard、
  `git diff --check`、validate-release-gate-contract）。
- **`cargo test` 全量 runner 套件**：本片只跑受影响目标（C/D）。未声称全量绿——M27 前序证据
  （STEP-0743 §4）记载 runner 套件存在需先构建 process-provider 夹具的前置条件与既有噪音；本片
  改动不触碰 process/selfhost 自举目标，故未重跑全量。
- **根 workspace**：本片只新增 `tests/end-to-end/*.sico` 与 runner 测试，未改根 workspace 源码；
  根 workspace 的 `cargo fmt`/`clippy` 对新增 `.sico` 不适用（非 Rust）。port 经 `sico check`（A）
  与 `sico build`（B）验证。
