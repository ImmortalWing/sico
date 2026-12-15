# STEP-0727 — M27 gate-2 证据：RFC-0060 `fs-dir@1.2.0` scoped dir provider + 敌意语料（记录步，非翻门）

日期：2026-12-15。任务：M27（分支 `feat/m27-fs-dir-host-provider-with-no-follow`，worktree `wt-24`，base dev tip `ba773c1`）。本轮为**M27 gate-2 证据步**：闭合归档的 symlink-escape 高危发现（ADR-0021 T1 / RFC-0060 §6 末行「final-component swap」），交付 RFC-0060 的 scoped-dir host provider + streaming `open`，并在真实 fixture 树 / 真实 reparse point 上用敌意语料钉死每个类型化拒绝身份。**任何门值、RFC-0060 冻结语料、WIT、`Cargo.toml`、`crates/sico-codegen-wasm`、`crates/sico-package` 均未改变**；此为记录步，前沿 STEP 不推进。

## 1. 归档发现与修复（before / after）

**发现**（ADR-0021 T1，RFC-0060 §6 行「Link/reparse planted at the final component after the parent check (`open-write`)」）：归档的 `resolve_write`（`grants.rs`，本 STEP 前）只规范化**父目录**（`candidate.parent().canonicalize()` 后 `starts_with(root)`），返回未规范化候选；`link_fs` 的写入走 `std::fs::write`，该调用**跟随**末段 symlink/reparse point。于末段安放一个 junction/symlink 可让写入重定向到授予根之外——父检查通过后、打开前被替换的链接即是 RFC-0060 §6 末行的 swap-race。

**修复**（本次改动）：

- `walk_nofollow`（`grants.rs`）逐段行走，对**任意**段（含末段）的 symlink/reparse point 返回类型化 `escape`；`ResolvedWrite` 给出末段是否已存在及其类型。
- `link_fs` 写入（`fs_host.rs`）改用 `open_nofollow_file`（Windows `FILE_FLAG_OPEN_REPARSE_POINT = 0x0020_0000`）：缺失时 `create_new`（原子不跟随），已存在时 open-then-verify（`symlink_metadata` 复查）。
- `resolve_write` 增加末段 no-follow：末段已是 symlink/reparse point → `escape`。

**before/after 证明**（语料 `symlink_escape_before_after_proof`，在测试内复现归档 `resolve_write`，无特权依赖）：

- fixture 根：`<temp>/sico-m27-fsdir-symlink-before-after-<pid>/root`，兄弟逃逸目录 `<temp>/sico-m27-fsdir-symlink-before-after-<pid>/outside`，junction `root/junc -> outside`。
- **BEFORE**：`archived_resolve_write(root, "junc")` **接受**末段 reparse point（`Ok`）——漏洞成立；归档路径随后 `std::fs::write` 会跟随写入 `outside`。
- **AFTER**：`FsDirProvider::open_write(grants, "junc")` 返回类型化 `escape`；`outside/target.txt` 保持 `original`（无写入逃逸出授予根）。

## 2. 每操作行为（真实 host，MSVC）

| 操作 | 行为 | 拒绝（类型化 `DirError`） |
|---|---|---|
| `list-entries(dir, max)` | 返回 `dir` 的**排序直接子项**（字节序 name）；子项名非 UTF-8 → 整调用 `io`（绝不替换字符） | 越 `max_entries`（绝对值上限 `MAX_FS_DIR_ENTRIES=4096`）→ `resource-limit`；对文件 → `not-directory`；父段 `..`/绝对/`\`/`:`/越界 symlink → `escape` |
| `stat(path)` | 文件返回 `size=len`，目录返回 `size=0`；不暴露 mtime/权限 | 缺失 → `not-found`；越界 symlink → `escape` |
| `mkdir-all(path)` | 创建父链，幂等（含 `.`） | 组件为文件 → `exists`；组件为 symlink/reparse → `escape` |
| `remove-file(path)` | 删除单个文件 | 目录（空或非空，v0 不删目录）→ `not-directory`；缺失 → `not-found`；`. `→ `not-directory` |
| `rename(from, to)` | 首个 write 根内重命名 | 目标已存在 → `exists`；源缺失 → `not-found`；跨设备 → `io`；任一为 link → `escape` |
| `walk(root, opts)` | 排序的有界树（文件**和**目录）；`max-depth` 为**正常停止**；`follow-symlinks:false` 报告 `kind=symlink` 不跟随 | 越 `max_entries` → `resource-limit`；越界/不可读 → `escape`/`io`；产生的 `relative-path` 超 `MAX_FS_PATH_BYTES` → `resource-limit` |
| `open-read(path)` | 返回流式读句柄 | 目录 → `not-directory`；越界 symlink → `escape` |
| `open-write(path)` | create-if-missing + truncate-existing（绝不 append） | 目录目标 → `not-directory`；末段/父段 symlink 或 reparse → `escape`（open 本身 no-follow） |

## 3. 拒绝矩阵覆盖（RFC-0060 §6 冻结语料 → 语料用例）

| RFC-0060 §6 矩阵行 | 语料用例 | 证据 |
|---|---|---|
| 无读/写授予 → `denied` | `no_grant_is_denied` | ✅ |
| `../etc/passwd` 父逃逸 → `escape` | `path_escape_is_refused` | ✅ |
| `/absolute/path` 绝对 → `escape` | `path_escape_is_refused` | ✅ |
| `sub\file` / `sub:file` → `escape` | `path_escape_is_refused` | ✅ |
| 根内 symlink → 外部 → `escape` | `symlink_escape_parent_segment_is_refused`（父段 junction）；`symlink_escape_final_segment_is_refused`（末段文件 symlink + 末段 junction） | ✅ |
| 父检查后末段安放 link/reparse（`open-write`）→ `escape` | `symlink_escape_final_segment_is_refused`（`create_new` + `FILE_FLAG_OPEN_REPARSE_POINT` 使 open 本身拒绝） | ✅（静态） |
| 空路径 → `invalid-input` | `dot_spelling_corner_cases` | ✅ |
| `.` 根拼写 | `dot_spelling_corner_cases`、`positive_corpus_covers_every_operation` | ✅ |
| `mkdir-all(".")` 幂等 | `dot_spelling_corner_cases` | ✅ |
| `remove-file(".")` → `not-directory` | `dot_spelling_corner_cases` | ✅ |
| `open-write(".")` → `not-directory` | `dot_spelling_corner_cases` | ✅ |
| `rename(".", x)` 根为源 | `dot_spelling_corner_cases` | ✅ |
| `list-entries` 对文件 / `stat` 缺失 → `not-directory` / `not-found` | `refusal_identity_kind_and_missing_cases` | ✅ |
| `mkdir-all` 处为文件 → `exists` | `refusal_identity_kind_and_missing_cases` | ✅ |
| `remove-file` 对目录 → `not-directory` | `refusal_identity_kind_and_missing_cases` | ✅ |
| `rename` 到已存在目标 → `exists` | `refusal_identity_kind_and_missing_cases` | ✅ |
| `walk` `max-entries=N` 于 `N+1` 树 → `resource-limit` | `entry_count_limit_plus_one_is_resource_limit` | ✅ |
| `walk` 深于 `max-depth` → 正常停止 | `walk_max_depth_is_a_normal_stop` | ✅ |
| 路径超 4 KiB → `resource-limit` | `path_bytes_limit_plus_one_is_resource_limit` | ✅ |
| 阻塞读期间取消 → `cancelled` | `cancellation_is_a_typed_code` | ✅ |
| 条目名非 UTF-8 → `io`（整调用） | — | ⚠ 未钉（Windows 上无法可靠构造非 UTF-8 文件名） |
| 目录中途消失 → `io` | — | ⚠ 未钉（竞态不可确定性复现） |
| 跨设备 `rename` → `io` | — | ⚠ 未钉（需第二卷） |

## 4. Streaming 内存测量

`streaming_larger_than_8_mib_is_bounded`：9 MiB（9 437 184 B）文件经 `open-read` + 有界 `read_chunk`：

- 单次流式读上限：M9 读钳位 **64 KiB**（65536 B）；host 缓冲区永不超一个 chunk。
- `peak_chunk ≤ 65536`、`total == 9 437 184`（整文件流出）、非空读调用 `> 100`（恰好 9 437 184 / 65 536 = **144** 次非空读 + 1 次空 EOF 读）。
- 一次有界写 chunk（≤ 1 MiB）为整调用 all-or-error；`write_chunk(1 MiB)` 成功且文件长度精确等于 chunk。
- 8 MiB 单缓冲上限**未变**：`MAX_FS_FILE_BYTES == 8 * 1024 * 1024` 由语料断言钉死（buffered `fs-read.read` 路径不在本 provider 作用域）。

> 注：guest RSS 无法在没有 component 的情况下直接测量；host 侧峰值缓冲为 64 KiB，已直接测量。

## 5. 验证（2026-12-15，本 worktree，MSVC `1.100.0-x86_64-pc-windows-msvc`）

- `cargo check --test fs_dir_corpus` → pass（无警告）。
- `cargo clippy --all-targets -- -D warnings` → pass（0 警告）。
- `cargo test --test fs_dir_corpus` → **15/15 pass**。
- `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope runner` → **exit 101**。唯一失败为 `tests/runner.rs` 的两个 console-control 用例 `runner_cli_observes_real_windows_console_control` / `runner_watch_observes_console_control_while_idle`，两者均因**环境**失败（`python --version` → exit 49「Python was not found」：PATH 上仅有 Microsoft Store App Execution Alias 桩，无可用解释器）；这两用例**未被本 diff 触碰**（`tests/runner.rs` 零改动），属既有环境依赖，非本步回归。其余全部通过：`runner` 二进制 35/35、共 40 个测试二进制 `ok`（含 `fs_dir_corpus` 15/15）。日志：`target/verify-logs/verify-runner-20261215-191219.log`。
- `git diff --check` = OK。

## 6. 未改变（诚实边界）

- **WIT**：`wit/` 未触碰；RFC-0060 冻结 `sico:script/fs-dir@1.2.0` 形状未改。
- **`Cargo.toml`、`crates/sico-codegen-wasm`、`crates/sico-package`**：零改动（无编译器侧 fs-dir 导入路径在本作用域内；`sico-codegen-wasm/src/canonical.rs:17` 嵌入的 WIT 为 v0，无 fs-dir）。
- **`fs-read`/`fs-write` buffered 语义**：`MAX_FS_FILE_BYTES == 8 MiB` 上限与 `resource-limit` 拒绝逐字未变。
- **无目录删除**：`remove-file` 对目录（空或非空）恒为 `not-directory`（v0 不删目录）。
- **无 mtime/权限暴露**：`stat`/`walk` 只暴露 `kind` 与 `size`。
- **无 symlink 创建、无跨根 rename、无静默截断**：全部为类型化拒绝或不存在于接口。
- **门值 / 前沿**：本步为记录步，不推进前沿、不动门值。

## 7. 残余与未证据（不粉饰）

- **component 级行**：wasmtime ABI `link_fs_dir` 已接线并编译，但未端到端跑 component；语料直接驱动公开 `sico_runner::FsDirProvider`（即 `link_fs_dir` 接线所用的同一批函数）。component 级 `fs-dir` 行本作用域内无证据。
- **swap-race 字面竞态**：未用线程在「父检查后、open 前」安放链接；由 OS 级 no-follow 创建（`create_new` + `FILE_FLAG_OPEN_REPARSE_POINT`）使 open 本身拒绝来覆盖该行。truncate-existing 的 TOCTOU 窗口残留：std 无「不跟随 reparse point 的原子 no-follow truncate」，采用 open-then-verify（open 后 `symlink_metadata` 复查）。
- **文件 symlink 末段**：本机 `SeCreateSymbolicLinkPrivilege` 可用时用例直接创建文件 symlink（非仅 junction 回退）；语料同时以独立第二用例覆盖 junction 末段，两者均拒绝 `escape`。
- **`cancelled`/非 UTF-8/跨设备/目录消失**：见 §3 标记，本作用域未钉。

## 8. 收口数据

- 变更文件：`runner/sico-runner/src/fs_host.rs`、`grants.rs`、`limits.rs`、`lib.rs`、`runner/sico-runner/tests/fs_dir_corpus.rs`（新增）、`docs/evidence/m27/step-0727-*.md`（本轮新增）。
- 分支：`feat/m27-fs-dir-host-provider-with-no-follow`（worktree `wt-24`），未 push、未合并。
