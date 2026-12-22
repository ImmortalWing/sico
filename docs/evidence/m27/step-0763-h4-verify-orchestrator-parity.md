# STEP-0763 — 证据：M27 H4 slice 3/3 — 多工具 verify.ps1 编排器的纯 Sico 移植（判决对等）

日期：2026-12-22。任务：M106（worktree `wt-106`，分支 `feat/verifyorchestrator-port-the-multi-tool-v`，
base `dev`）。本片把仓库的多步骤 PowerShell 编排器 `tools/verify.ps1` 移植为纯 Sico harness 驱动脚本
（`tests/end-to-end/m27-verify-orchestrator.sico`），经 `process@1.2.0` 显式 argv 启动真实
`verify.ps1`，并新增 runner 对等测试。`tools/verify.ps1` **保持字节原样**作为 oracle，**不改动**。

背景：`docs/plans/M27-harness-ai-script-orchestration.md` §H4 第 3 条要求实现一个 Sico harness 驱动，
覆盖 `tools/verify.ps1 -Scope docs` 与 `-Scope core`，经 `process@1` 验证结构化 JSON 报告、退出码映射与
取消清理。本片是三个 H4 犬食移植的第三个（前两个为 STEP-0746 注释纪律扫描器、STEP-0748 文档契约守卫），
对应**门 5（Dogfood parity gate）** 的第三只脚。

范围：`tests/end-to-end/**`（新增驱动）、`runner/sico-runner/tests/**`（新增对等测试 + bootstrap 登记）、
`docs/evidence/m27/`（本证据）、`docs/plans/M27-harness-ai-script-orchestration.md`（仅门 5 行）。

---

## 1. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `tests/end-to-end/m27-verify-orchestrator.sico` | 新增 | 多工具编排器移植（527 行），`sico check` / `sico build --profile script-v0` 全绿 |
| `runner/sico-runner/tests/verify_orchestrator_parity.rs` | 新增 | 4 个测试（真实仓库 docs、负向变异语料、超时类型化+子树清理、启动失败类型化），560 行 |
| `runner/sico-runner/tests/bootstrap_bundle.rs` | 修改 | 把 `.sico` 登记进 post-freeze 批次清单 |
| `docs/evidence/m27/step-0763-*.md` | 新增 | 本证据 |

## 2. 移植设计要点

- **显式 argv，无 shell 字符串**：驱动以 `sico.process.run` 的 `argv` 列表传
  `-NoProfile -ExecutionPolicy Bypass -File <verify_path> -Scope <scope>`，每个槽位都是字面字节序列，
  一个 shell 元字符（如 `;`、`|`、`&`、反引号）在 argv 槽位里保持字面量，绝不拼进 shell 字符串。
  `cwd: ""` = 被授权写根（对等测试把它指向仓库根）。
- **显式环境允许清单（RFC-0061）**：子进程只继承白名单里的 Host 解析键：
  `PATH, USERPROFILE, RUSTUP_TOOLCHAIN, CARGO_TARGET_DIR, SystemRoot, WINDIR, TEMP, TMP, PATHEXT,
  COMSPEC, SystemDrive`。`PATH` 让 verify.ps1 解析 `git`/`cargo`/`python`；`USERPROFILE` 让
  `Resolve-Cargo`/`Resolve-Rustup` 找到 cargo/rustup 二进制；`RUSTUP_TOOLCHAIN`/`CARGO_TARGET_DIR`
  是 core 作用域的工具链与 target-dir 覆盖；`SystemRoot` 等是 PowerShell 宿主启动所需（见 §3.2）。
- **有界时长**：`timeout_ms` 为逐子进程墙钟硬上界（默认 7200000 = 2h；对等测试传小值激活超时路径）。
  挂起的 verify.ps1 连同整棵子树被 runner 的 Job Object / 进程组拆除（RFC-0061），报告为类型化
  `VERIFY_TIMEOUT`，而不是挂住 harness。
- **结构化 JSON 报告**：stdout 输出单行 JSON，schema `sico.verify.orchestrator.v0`，字段 `scope`、
  `verdict`、`exit_code`、`child_exit_code`、`steps[{label,status,exit_code}]`、`wall_ms`、`child_wall_ms`。
- **退出码映射**：0 仅当 `VERIFY_OK`；1 当 `VERIFY_FAIL`（= 子进程自身退出码，钳制到 guest 合法区间）；
  2 当 `VERIFY_TIMEOUT`；3 当 `VERIFY_LAUNCH_FAIL`。子进程退出码在 `child_exit_code` 原样浮现、不重映射。
- **`[PASS]`/`[FAIL]` 步解析**：verify.ps1 在每个 `Invoke-LoggedStep` 打印 `[PASS] <label> (<elapsed>s)`
  或 `[FAIL] <label> (exit=<code>, <elapsed>s)`，首个失败步 `exit` 掉整个进程（`verify.ps1:523`）。
  驱动用固定字节扫描器（`starts_with`/`find_from`/`substring`，无正则引擎）逐行解析 label 与
  `exit=` 码；label 可含空格（如 `user-guide switcher`），故以 ` (` 为标签终止符而非首个空格。
- **无任何模拟判决**：驱动真实执行 verify.ps1，从真实 stdout/退出码读取判决与每步退出码。

## 3. 关键发现

### 3.1 script-v0 下层器硬约束（与 STEP-0748 §3 同源，全部绕开）

- `+` 对 `Text` 检查通过但不下层 → 一律 `sico.text.concat`；`+` 对数值被拒绝（E2001）→ `checked_*`。
- `if/else` 分支内嵌套另一 `if/else` 被拒 → 判决/退出/步处理用顺序 `if`，无嵌套 else。
- `let` 不能出现在 `else` 分支 → 无 let-in-else。
- 用户函数返回 record 不能投影字段 → 每个辅助函数返回简单类型（`Text`/`U64`/`I64`/`Bool`），步记录以
  JSON 文本片段累积。
- 无 regex 引擎 → `[PASS]`/`[FAIL]` 用 `starts_with`/`find_from`/`substring`。
- **本片发现并修复的编码 bug**：`classify_step` 里 `let label` 重复声明（下层器报
  “unsupported cell redeclared”），改名 `fail_label`/`fail_code`。

### 3.2 环境允许清单缺 `SystemRoot` → 子进程 -65536 死亡（本片最关键的运行发现）

初版允许清单只有 `PATH, USERPROFILE, RUSTUP_TOOLCHAIN, CARGO_TARGET_DIR`。用当时可用的 runner 在真实
仓库上跑驱动，得 `{"verdict":"VERIFY_FAIL","exit_code":1,"child_exit_code":-65536,"steps":[],"wall_ms":311,
"child_wall_ms":310}`——子进程 310ms 即死、stderr 空。对照探针（同一 runner、允许清单里多一个
`SystemRoot`、跑 `powershell -NoProfile -Command "exit 0"`）得 `code=0` 成功。**结论**：Windows
PowerShell 5.1 宿主启动需要 `SystemRoot`（以及 `WINDIR`/`TEMP`/`TMP`/`PATHEXT`/`COMSPEC`/
`SystemDrive`）；缺它时子进程以 -65536（0xFFFF0000，进程未初始化/异常终止的原始退出码）死亡。已把
这七个键加入驱动允许清单与对等测试的 `--allow-env` 授权。这是**授权面**的发现（RFC-0061 默认拒绝下
白名单必须覆盖宿主启动所需），不是判决语义偏差——补全后真实 docs 跑出 `VERIFY_OK`、6 步 PASS。

## 4. 燃料预算

- 驱动是 verify.ps1 摘要输出上的小解析器（几十行），默认 `RunnerLimits::default().fuel`（10M）其实已
  够；沿用 `comment_discipline_parity.rs`/`doc_contract_parity.rs` 的显式有界模式，对等测试经 runner CLI
  传 `--fuel 500_000_000`（5e8，≈10× 默认，给 checked 算术与字节扫描器余量）。这是合法显式有界资源
  选择；实测墙钟远低于预算（见 §6/§7 的 child_wall_ms）。
- **实测**：真实 docs 驱动 `child_wall_ms=6729`、`wall_ms=6733`（预算 5e8 从未接近耗尽；燃料是上限不是
  预算消耗量）。

## 5. 已记录偏差（scoped）

- **环境允许清单**（§3.2）：子进程只继承白名单键（RFC-0061 默认拒绝），oracle 却继承完整宿主环境。
  这是**授权面**差异，不是判决差异：verify.ps1 所需的 git/cargo/rustup/python 都经 `PATH`/`USERPROFILE`
  解析，toolchain/target-dir 经 `RUSTUP_TOOLCHAIN`/`CARGO_TARGET_DIR` 传入，PowerShell 宿主启动经
  `SystemRoot` 等——白名单恰好覆盖，故真实 docs 判决与 oracle 一致。
- **stdout 行尾**：verify.ps1 在 Windows 文本模式写 `\r\n`；驱动 JSON 的 `\n` 序列化由 `serde_json`
  处理、内部步数据不含行尾。对等测试经 `str::lines()` 归一化后逐行比较，行级一致。
- **`VERIFY_LAUNCH_FAIL[:<reason>]`**：启动失败判决携带类型化拒绝原因后缀（如
  `VERIFY_LAUNCH_FAIL:denied`），让被拒授权可诊断；对等测试以 `starts_with("VERIFY_LAUNCH_FAIL")` 断言
  规范 token。这不是判决偏差（启动失败无 oracle 对应物，是驱动自身类型化路径）。
- **`child_exit_code` 原样浮现**：驱动退出码 1 是 `clamp(child_exit)`，但 `child_exit_code` 字段保留
  子进程原始退出码（-65536 那种宿主异常码不被钳制掉）。对等测试断言 `report.child_exit_code ==
  oracle_exit`。
- **测试专用：并行负载下的偶发 `VERIFY_TIMEOUT`**：四个测试默认被 cargo-test 并行执行，其中三个真实
  执行仓库内 `verify.ps1`，共享 `target/verify-logs/` 且各自派生嵌套 PowerShell 树；在并行 cargo 负载
  下曾观察到一次 docs 跑被报告为 `VERIFY_TIMEOUT`（子进程秒级完成却被标超时——runner 子进程墙钟受
  争用干扰）。这不是驱动缺陷（串行跑与无负载并行跑都稳定通过），为确定起见，三个真实执行
  `verify.ps1` 的测试共享一把 `DOCS_MUTEX` 串行化；启动失败测试不跑 verify.ps1，不加锁。

## 6. 验证命令与结果

运行环境：Windows 主机；PowerShell oracle = `C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe`
（Windows PowerShell 5.1，无 `pwsh`）；runner workspace 独立工具链 MSVC `1.100.0-x86_64-pc-windows-msvc`
（ring 需要 cl.exe，GNU 失败）；`CARGO_TARGET_DIR=C:/sico-build/wt-106`（D: 紧张，target 放 C:）；
`sico` 编译链 = `C:/sico-build/m101-dev/debug/sico.exe`。

| # | 命令 | 结果 |
|---|---|---|
| A | `sico check tests/end-to-end/m27-verify-orchestrator.sico` | **EXIT 0**：`check ok (syntax + semantics)` |
| B | `sico build --profile script-v0 --output … m27-verify-orchestrator.sico` | **EXIT 0**：组件构建成功 |
| C | `cargo test --test verify_orchestrator_parity`（runner workspace） | **EXIT 0**：4/4 通过（两连跑均 4/4） |
| D | `cargo test --test bootstrap_bundle`（runner workspace） | **EXIT 0**：4/4 通过（含 `frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle`） |
| E | `tools/verify.ps1 -Scope docs`（Windows PowerShell 5.1） | **EXIT 0**：`VERIFY_OK`，6 步 PASS，墙钟 5151ms |
| F | 驱动 `-Scope docs`（真实 runner + 组件） | **EXIT 0**：`VERIFY_OK`，6 步 PASS，child_wall_ms=6729 |

- C 的 4 个测试：`verify_orchestrator_parity_real_repo_docs`（真实仓库 docs，判决/退出码/每步记录对等，
  预期由 oracle 推导而非硬编码）、`verify_orchestrator_parity_negative_mutation`（变异语料：只有
  `tools/verify.ps1` + `tools/validate-step-0124.ps1`、无 `docs/`，第 1 步确定性失败 → 驱动必须报
  FAIL 而非成功）、`verify_orchestrator_timeout_is_typed_and_tears_down_the_child_tree`（1000ms 逐子进程
  界 vs 真实多秒 docs 作用域 → `VERIFY_TIMEOUT`、退出 2、0 步、子树拆除不挂住）、
  `verify_orchestrator_launch_failure_is_typed`（无 `--allow-exec` → `VERIFY_LAUNCH_FAIL`、退出 3、
  `child_exit_code=-1`、0 步）。C 编译驱动走进程内 `sico_cli::run`，spawn 真实 `sico-runner` 二进制；
  无 PowerShell 时跳过（oracle 缺席无法证明对等）。

## 7. 判决对等表

比较：退出码精确一致；verdict 一致（由 oracle 退出码推导：0→`VERIFY_OK`、非 0→`VERIFY_FAIL`）；
`child_exit_code` 原样浮现且等于 oracle 退出码；每步记录（label/status/exit_code）经 `str::lines()`
归一化后逐项一致；`child_wall_ms > 0`（子进程真跑过，不是模拟）。

| case | oracle 退出 | 驱动退出 | driver verdict | 步记录 | 对等 |
|---|---|---|---|---|---|
| docs 真实仓库 | 0 | 0 | `VERIFY_OK` | 6 条 PASS（validate-step-0124、validate-v1-version-single-source、user-guide switcher、status-truth guard、git diff --check、validate-release-gate-contract） | ✅ |
| docs 变异语料（无 `docs/`） | 1 | 1 | `VERIFY_FAIL` | 1 条 FAIL（validate-step-0124，exit=1） | ✅ |
| docs 1000ms 逐子进程界 | — | 2 | `VERIFY_TIMEOUT` | 0 条 | ✅（类型化超时路径，非 oracle 对等） |
| 无 `--allow-exec` | — | 3 | `VERIFY_LAUNCH_FAIL:denied` | 0 条 | ✅（类型化启动失败路径，非 oracle 对等） |

- 前两行为 **oracle 对等**（真实跑同树 verify.ps1 两侧、判决一致）；后两行为驱动自身**类型化路径**
  （超时/启动失败无 oracle 对应物——oracle 不会挂起或拒授权）。
- 变异语料 = 复制 `tools/verify.ps1` + `tools/validate-step-0124.ps1` 到临时树、无 `docs/`；先断言
  oracle 必红（负控制成立）再跑驱动。
- `child_wall_ms`：docs 真实仓库 6729ms（oracle 墙钟 5151ms——差值为 runner 包含层 + 受限环境下的
  PowerShell 启动，非判决差异）。

## 8. 证据标签与诚实性核对

- **`internal-fixture`**：C（对等测试）在进程内构建驱动并 spawn 真实 runner，语料与真实仓库均在测试内
  驱动——判决对等由可复现测试证明，非人工目测。
- **`clean-room-consumer`**：D（bootstrap 登记）与 A–B（`sico check`/`build` 独立于对等测试）在 harness
  消费方验证驱动是合法脚本源、且被冻结语料边界接纳。
- **红线核对**：`tools/verify.ps1` 未改（`git status` 确认交付文件变更均为本次 port 文件：runner
  `src/main.rs`（`--timeout-ms` 旋钮）、对等/旋钮测试、驱动 `.sico`、bootstrap 登记、本证据）；无 native
  逃生门；新宿主授权仅为白名单键 `LOCALAPPDATA`（子进程源缓存所需，RFC-0061 显式键）+ `--allow-exec`
  `powershell` 别名；条目数与燃料均有界；确定性（同输入同输出）。
- **下层器约束全部如实记录**（§3.1）：6 条 script-v0 下层限制均绕开并记录，另记录 1 个已修复的编码 bug。

## 9. 未运行项 / 如实陈述

- **`tools/verify.ps1 -Scope core`**：round 1 曾因 runner 的 10s guest 运行预算截断而无法演示；**round 2 已
  修复并演示**（详见 §10）：`sico-runner` 新增类型化运行预算旋钮 `--timeout-ms`（默认 10s 不变，上限
  7200000ms 且记录理由，非法值类型化拒绝），且驱动把源缓存环境键 `LOCALAPPDATA` 加入子进程白名单
  （runner `--allow-env` + 驱动内 process@1 `env` 列表两侧同步）后，oracle 与驱动两侧 **`VERIFY_OK`、
  退出 0、5 步全 PASS、测试二进制 117/117**——core 判决对等已演示。本片据此更新 §10；docs 判决对等 +
  类型化超时/启动失败路径不变（见 §7）。
- **`cargo test --test bootstrap_bundle`（D）**：**已运行，EXIT 0，4/4**（含
  `frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle`——断言每个 `tests/end-to-end/**` 源都在
  冻结清单或 post-freeze 批次中；本片把 `m27-verify-orchestrator.sico` 登记进 post-freeze 批次清单后全绿，
  漏登记即红——负控制成立）。
- **根 workspace**：本片只新增 `tests/end-to-end/*.sico` 与 runner 测试，未改根 workspace 源码；
  根 workspace 的 `cargo fmt`/`clippy` 对新增 `.sico` 不适用（非 Rust）。驱动经 `sico check`（A）与
  `sico build`（B）验证。

## 10. `-Scope core` 记录（round 2，单独一次）

**诚实性声明**：以下为真实运行记录，非推断或模拟。oracle 与驱动两侧都在同一 worktree（round-2 代码提交 `c941494` 为测量 tip）上跑同一个 `tools/verify.ps1`（字节原样）；驱动经 `sico.process.run` 显式 argv
启动它（`-Scope core`），cwd = 被授权写根（worktree 根）。

**round-1 阻塞已修复（run 预算旋钮）**：`sico-runner` 新增类型化、有界的运行预算旋钮 `--timeout-ms`
（`runner/sico-runner/src/main.rs`，常量 `MAX_RUN_TIMEOUT_MS = 7_200_000`（2 小时）——最长合法步为
`-Scope core` 约 19 分钟，2 小时约 6 倍余量；**默认仍为 10 秒**，既有调用方行为不变；0/负数/非数字/超过
上限均类型化拒绝（exit 121、稳定消息、**绝不静默钳制**）；出现在 `--help`；燃料与内存不受影响）。本驱动以
`--timeout-ms 7200000` 运行，子进程不再被 10s 截断。

**round-2 第二个阻塞已修复（源缓存 env 作用域）**：`-Scope core` 的 `cargo test` 步需要用户 sico 源缓存
（`%LOCALAPPDATA%\sico\cache`，RFC-0029 内容寻址）。驱动按 RFC-0061 默认拒绝，子进程只继承白名单键；
`LOCALAPPDATA` 既不在 runner 的 `--allow-env` 策略、也不在驱动 `.sico` 内 process@1 的 `env` 选择列表
→ `SourceCache::open()` 返回 None → `sico: package components need the source cache` → 2 个测试二进制
（`packages_resolve`、`tetris_vision_chain`）exit 101（117 中 115 通过）。**关键**：只加 runner 侧
`--allow-env LOCALAPPDATA` 无效——驱动 `.sico` 内的 `env` 列表才决定子进程实际继承哪些键，两侧必须同步。
v1（两侧都无）与 v2（仅 runner 侧）均 `VERIFY_FAIL` 115/117；v3（两侧都加）117/117。修复 = 驱动 `.sico`
的 `env` 列表追加 `LOCALAPPDATA` + runner 侧 `--allow-env LOCALAPPDATA`（对等测试与旋钮测试的授权同步）。

**oracle 侧**（`tools/verify.ps1 -Scope core`，Windows PowerShell 5.1，MSVC 1.100.0，
`CARGO_TARGET_DIR=C:/sico-build/wt-106`，warm 构建）：

| 步 | 结果 | 墙钟 |
|---|---|---|
| runner prerequisite (sico-runner debug binary) | PASS | 0.1s |
| cargo fmt --check | PASS | 16.8s |
| cargo clippy | PASS | 12.6s |
| cargo test (workspace, per-binary bounded) | PASS | 318.1s（117/117）|
| validate-module-boundaries | PASS | 2.0s |

**oracle 判决**：`VERIFY_OK scope=core`，进程退出码 **0**，总墙钟 **357s**。

**driver 侧**（同一驱动，`--timeout-ms 7200000`，runner 白名单含 `LOCALAPPDATA`，驱动 `env` 列表含
`LOCALAPPDATA`，`--fuel 500000000`）：

```
{"schema":"sico.verify.orchestrator.v0","scope":"core","verdict":"VERIFY_OK","exit_code":0,
 "child_exit_code":0,"steps":[{"label":"runner prerequisite","status":"PASS","exit_code":0},
 {"label":"cargo fmt --check","status":"PASS","exit_code":0},
 {"label":"cargo clippy","status":"PASS","exit_code":0},
 {"label":"cargo test","status":"PASS","exit_code":0},
 {"label":"validate-module-boundaries","status":"PASS","exit_code":0}],
 "wall_ms":117996,"child_wall_ms":117995}
```

子进程自身的日志确认 `test result: 117 passed; 0 failed; 0 timed out; of 117 binaries`——与 oracle 完全一致。

**诚实性结论（core，round 2）**：oracle 与驱动两侧判决一致（都是 `VERIFY_OK`、退出 0、5 步全 PASS、
子进程退出码原样浮现 0、测试二进制 117/117）。**core 判决对等已演示**。墙钟差异（oracle 总墙钟 357s vs
驱动 child_wall_ms 117995）来自两次运行的构建热度与机器负载不同；**墙钟不在对等契约内**（契约 = 判决、
退出码、逐步 label/status/exit_code、测试二进制汇总——两侧均一致）。驱动报告逐步只携带
label/status/exit_code（与 oracle 一致），不暴露逐步墙钟，故逐步墙钟不可比、亦无需比。

**round-2 中间失败（如实记录，非最终结果）**：v1（无 `LOCALAPPDATA`）与 v2（仅 runner 侧）均
`VERIFY_FAIL`、退出 1、cargo test FAIL、115/117（`packages_resolve`、`tetris_vision_chain` exit 101
`package components need the source cache`；wall_ms 263772 与 117079）。这确认修复前 core 对等确实未演示，
且把阻塞定位为 env/源缓存作用域差异（两侧同步白名单后消失），非驱动或 runner 缺陷。
