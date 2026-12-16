# STEP-0732 — M28 U1b：console-control 夹具解析真实 CPython

日期：2026-12-16。任务：M31（分支 `feat/m28-u1b-console-control-fixtures-resolve`，worktree `wt-31`，base dev tip `41a1ffe`）。本轮为 **M28 U1b 夹具修复步**：`runner/sico-runner/tests/runner.rs` 的两个真实 Windows console-control 端到端测试（`runner_cli_observes_real_windows_console_control`、`runner_watch_observes_console_control_while_idle`）直接 `Command::new("python")` 派生解释器；在本机上 `python` 解析到 **Microsoft Store 应用执行别名（App Execution Alias）存根**，导致夹具在运行 sico-runner 之前就失败——这是夹具侧（harness）原因，不是 runner 侧原因。本步把「解释器如何解析」改成一个探针 helper，并证明两个测试在真实 CPython 上转绿。**这是夹具步**：`src/`、`wit/`、`Cargo.toml`/`Cargo.lock` 均未触碰；脚本、重试语义（`STATUS_CONTROL_C_EXIT` + 空 stderr 重试）、`CREATE_NEW_PROCESS_GROUP`、123 + cancelled 检查与全部断言逐字保留，唯一改动是解释器解析方式。本步按序取 **STEP-0732**，经 `grep -rl STEP-0732` 确认仓库与并行 worktree（含 wt-31）均未占用。

## 1. 缺陷与观察（本机实测）

**存根行为**（`python -c "import sys; print(sys.version)"`，直接调用）：

- 退出码：**49**（非零；任务上下文里描述为「exits 0」，本机实测为 49——无论哪种，探针规则都不认它）
- stdout：**空**（0 字节）
- stderr（177 字节）：`Python was not found; run without arguments to install from the Microsoft Store, or disable this shortcut from Settings > Apps > Advanced app settings > App execution aliases.`

**`py -3`（CPython）行为**：

- 退出码：**0**
- stdout：`3.15.2 (tags/v3.15.2:5e58eaa, Oct 25 2026, 17:27:03) [MSC v.1951 64 bit (AMD64)]`
- stderr：空

**关键点**：CPython 的 `sys.version` 输出**不含**字面词 `"Python"`（`3.15.2 (tags/...`）。因此探针命令改为让真实解释器**显式打印标记词**：`-c "import sys; print('Python', sys.version)"` → 真实 CPython 输出 `Python 3.15.2 (tags/...`（含 `"Python"`），存根输出仍为空且非零。这样「stdout 含 `Python`」这个判据对真实解释器**成立**，对存根**不成立**——判据被字面满足，同时与「真实解释器」等价。

## 2. 探针规则与实现

**规则**（`tests/runner.rs` 新增 `#[cfg(windows)] fn python_command() -> std::process::Command`）：

- 候选按序：`["python"]`、`["python3"]`、`["py", "-3"]`（候选 = 程序名 + 可选前导参数，`py -3` 是一个条目）。
- 每个候选以 `-c "import sys; print('Python', sys.version)"` 执行（`output()`）。
- 接受判据：退出码 0 **且** stdout 非空 **且** stdout 含 `"Python"`。命中即返回一个 `Command`（程序名 + 前导参数已设置，调用方再补 `-c`/脚本/参数）。
- 未命中则记录 `exit <code>, stdout <...>, stderr <...>`（spawn 失败记录 `spawn failed (<err>)`）。
- 全部候选失败：`panic!` 一条**自解释**消息，列出每个候选名及其返回（不静默跳过、不放宽任何断言）。

**探针判据为何依赖「打印什么」而非「退出码」**：存根按任务上下文可退 0（本机实测 49），故退出码不可靠；`python`/`python3`/`py` 在 PATH 上的区分也不可靠（本机 `python` 就是存根）。唯一可靠信号是候选**实际打印了什么**：探针让真实解释器打印标记词，存根打印空。

## 3. 两个 console-control 测试在本机的真实结果

**命令**（`runner/sico-runner/` 下，`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`）：

`cargo test --test runner console_control` — 过滤器一次命中 2 个测试（无需拆分；逐名单跑数字见下）。

**过滤器一次跑**（真实输出，摘尾部；构建 6m 11s 后）：

```
running 2 tests
test runner_watch_observes_console_control_while_idle ... ok
test runner_cli_observes_real_windows_console_control ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 35 filtered out; finished in 2.33s
```

**逐名单跑**（`--exact`，已构建后每次约 10 s 完成，含 cargo 重新 fingerprint）：

| 测试 | 结果 | 计时 | 断言保留 |
|---|---|---|---|
| `runner_cli_observes_real_windows_console_control` | `ok` | 1.99 s | `1 passed; 0 failed; 36 filtered out` |
| `runner_watch_observes_console_control_while_idle` | `ok` | 1.85 s | `1 passed; 0 failed; 36 filtered out` |

两个测试在本机（`python` = Store 存根、`py -3` = CPython 3.15.2）**由红转绿**。修复前两者都会以夹具侧失败告终：`python` 存根不认 `-c` 探针，脚本根本不被执行，`assert!(output.status.success(), "{}", stderr)` 因 stderr 里的 `Python was not found; ...` 而失败。

**命中候选**：`py -3`（`python` 被探针拒绝：exit 49 + 空 stdout；`python3` 在本机亦不命中，同走存根路径）。


## 4. 诚实限制

- 本机 `python` 在 PATH 中是 Store 存根、`py -3` 是 CPython 3.15.2，因此真实路径是「`python` 被探针拒绝 → `py -3` 命中」。**回退路径**（某台机器 PATH 上第一个就是可用 `python`）只由探针**顺序**（`["python"], ["python3"], ["py", "-3"]`）被覆盖，**没有**第二台主机实跑验证——如果日后在「第一候选即真实 CPython」的机器上跑，探针会直接返回它，但本步没有这样的第二主机证据。
- 本步只改了 `tests/runner.rs` 与 `docs/evidence/m28/step-0732-*.md`；未跑整包 runner 测试套件或 selfhost 二进制（tower 2 小时墙钟上限），只跑两个 console-control 测试 + `cargo check --all-targets`。
