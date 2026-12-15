# STEP-0727 — M27 gate-2 证据：RFC-0060 `fs-dir@1.2.0` scoped dir provider + 敌意语料（记录步，非翻门）

日期：2026-12-15。任务：M27（分支 `feat/m27-fs-dir-host-provider-with-no-follow`，worktree `wt-24`，base dev tip `ba773c1`）。本轮为**M27 gate-2 证据步**：闭合归档的 symlink-escape 高危发现（ADR-0021 T1 / RFC-0060 §6 末行「final-component swap」），交付 RFC-0060 的 scoped-dir host provider + streaming `open`，并在真实 fixture 树 / 真实 reparse point 上用敌意语料钉死每个类型化拒绝身份。经 M24 复审 r1（`p2-5items`、零 P1）后并入本轮三项可修 P2（§9）；再经 M24 复审 r2（`p2-1items`、`fix-then-merge`）后并入一项可修 P2（§11：`streams.pump` 的 file-backed 分发），并记录两处已知限制（§7）与一处平台差异（§7）；经 M24 复审 r3（`p2-1items`、`fix-then-merge`、零 P1，确认 r2 的 pump 修复在变异下三条新用例全红）后并入一处文档修正（§10 跨设备 `rename` 改判**结构不可达**）、三处文档修正（§7 行号、§11 `total`、§7 `walk` 相对路径检查）与两条流式边界用例（§4 末）。**任何门值、RFC-0060 冻结语料、WIT、`Cargo.toml`、`crates/sico-codegen-wasm`、`crates/sico-package` 均未改变**；此为记录步，前沿 STEP 不推进。

## 1. 归档发现与修复（before / after）

**发现**（ADR-0021 T1，RFC-0060 §6 行「Link/reparse planted at the final component after the parent check (`open-write`)」）：归档的 `resolve_write`（`grants.rs`，本 STEP 前）只规范化**父目录**（`candidate.parent().canonicalize()` 后 `starts_with(root)`），返回未规范化候选；`link_fs` 的写入走 `std::fs::write`，该调用**跟随**末段 symlink/reparse point。于末段安放一个 junction/symlink 可让写入重定向到授予根之外——父检查通过后、打开前被替换的链接即是 RFC-0060 §6 末行的 swap-race。

**修复**（本次改动）：

- `walk_nofollow`（`grants.rs`）逐段行走，对**任意**段（含末段）的 symlink/reparse point 返回类型化 `escape`；`ResolvedWrite` 给出末段是否已存在及其类型。
- `link_fs` 写入（`fs_host.rs`）改用 `open_nofollow_file`（Windows `FILE_FLAG_OPEN_REPARSE_POINT = 0x0020_0000`）：缺失时 `create_new`（原子不跟随），已存在时 open-then-verify（`symlink_metadata` 复查）。
- `resolve_write` 增加末段 no-follow：末段已是 symlink/reparse point → `escape`。

**before/after 证明（fs-dir 路径）**（语料 `symlink_escape_before_after_proof`，在测试内复现归档 `resolve_write`，无特权依赖）：

- fixture 根：`<temp>/sico-m27-fsdir-symlink-before-after-<pid>/root`，兄弟逃逸目录 `<temp>/sico-m27-fsdir-symlink-before-after-<pid>/outside`，junction `root/junc -> outside`。
- **BEFORE**：`archived_resolve_write(root, "junc")` **接受**末段 reparse point（`Ok`）——漏洞成立；归档路径随后 `std::fs::write` 会跟随写入 `outside`。
- **AFTER**：`FsDirProvider::open_write(grants, "junc")` 返回类型化 `escape`；`outside/target.txt` 保持 `original`（无写入逃逸出授予根）。

**直接钉住发现所在的那条路径（复审 P2-1）**：归档发现本身在 **buffered `fs-write.write`**（`resolve_write` + `link_fs` 的 `open_nofollow_file`），与 fs-dir 的 `open_write` 是**两条不同路径**。为此把 `link_fs` 闭包体提取为 `buffered_fs_write`（`fs_host.rs`，闭包改为单行委托，行为不变），并在 `fs_host.rs` 的 `#[cfg(test)]` 模块内加真实 fixture 用例 `buffered_fs_write_refuses_final_segment_reparse_point`：在授予根内安放末段 reparse point（优先文件 symlink，`SeCreateSymbolicLinkPrivilege` 不可用时回退目录 junction），驱动 **真实 buffered 路径** `buffered_fs_write(&write_roots, "leak", b"pwned")`，断言

- 返回的错误串含 `escape`（`resolve_write` 的末段 no-follow 类型化拒绝）；
- `outside/target.txt` 仍为 `original`（无写入跟随 reparse point）；
- `outside/leak` 不存在（无新建文件落在授予根外）；
- 同一真实路径的 happy path（写 `ok.txt`）成功且内容精确。

## 2. 每操作行为（真实 host，MSVC）

| 操作 | 行为 | 拒绝（类型化 `DirError`） |
|---|---|---|
| `list-entries(dir, max)` | 返回 `dir` 的**排序直接子项**（字节序 name）；子项名非 UTF-8 → 整调用 `io`（绝不替换字符） | 越 `max_entries`（绝对值上限 `MAX_FS_DIR_ENTRIES=4096`）→ `resource-limit`；对文件 → `not-directory`；父段 `..`/绝对/`\`/`:`/越界 symlink → `escape` |
| `stat(path)` | 文件返回 `size=len`，目录返回 `size=0`；不暴露 mtime/权限 | 缺失 → `not-found`；越界 symlink → `escape` |
| `mkdir-all(path)` | 创建父链，幂等（含 `.`） | 组件为文件 → `exists`；组件为 symlink/reparse → `escape` |
| `remove-file(path)` | 删除单个文件 | 目录（空或非空，v0 不删目录）→ `not-directory`；缺失 → `not-found`；`.` → `not-directory` |
| `rename(from, to)` | 首个 write 根内重命名 | 目标已存在 → `exists`；源缺失 → `not-found`；跨设备 → `io`；任一为 link → `escape` |
| `walk(root, opts)` | 排序的有界树（文件**和**目录）；`max-depth` 为**正常停止**；`follow-symlinks:false` 报告 `kind=symlink` 不跟随；`follow-symlinks:true` 的包含检查以**授予根**为界（§9 P2-4） | 越 `max_entries` → `resource-limit`；越界/不可读 → `escape`/`io`；产生的 `relative-path` 超 `MAX_FS_PATH_BYTES` → `resource-limit` |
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
| 父检查后末段安放 link/reparse（`open-write`）→ `escape` | `symlink_escape_final_segment_is_refused`：**静态拒绝**来自 `walk_nofollow` 末段预检 + `resolve_write` 的末段 no-follow（`symlink_metadata`）；`create_new` + `FILE_FLAG_OPEN_REPARSE_POINT` 使**创建**本身不跟随；truncate-existing 由 open 后的 `symlink_metadata` 复查覆盖竞态窗口 | ✅（静态；字面竞态未做，见 §7） |
| 归档发现所在路径（buffered `fs-write.write`）→ `escape` | `buffered_fs_write_refuses_final_segment_reparse_point`（crate 单元测试，真实 `resolve_write` + `open_nofollow_file`） | ✅ |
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
| `walk` `follow-symlinks:false` → 报告 `symlink` 不跟随 | `walk_follow_symlinks_semantics` | ✅ |
| `walk` `follow-symlinks:true` 且 symlink 逃出授予根 → `escape` | `walk_follow_symlink_outside_granted_root_is_escape` | ✅ |
| 路径超 4 KiB → `resource-limit` | `path_bytes_limit_plus_one_is_resource_limit` | ✅ |
| 阻塞读期间取消 → `cancelled` | `cancellation_is_a_typed_code` | ✅ |
| RFC「非 UTF-8 路径 → `invalid-input`」 | — | ⚪ **结构上不可达**（WIT `string` 强制 UTF-8，host 侧 `to_str()` 在 `&str` 输入下永不失败）→ 见 §10 |
| 条目名非 UTF-8 → `io`（整调用） | — | ⚠ 未钉 → §10 |
| 目录中途消失 → `io` | — | ⚠ 未钉 → §10 |
| 跨设备 `rename` → `io` | — | ⚠ 未钉 → §10 |

## 4. Streaming 内存测量

`streaming_larger_than_8_mib_is_bounded`：9 MiB（9 437 184 B）文件经 `open-read` + 有界 `read_chunk`：

- 单次流式读上限：M9 读钳位 **64 KiB**（65536 B）；host 缓冲区永不超一个 chunk。
- `peak_chunk ≤ 65536`、`total == 9 437 184`（整文件流出）、非空读调用 `> 100`（恰好 9 437 184 / 65 536 = **144** 次非空读 + 1 次空 EOF 读）。
- 一次有界写 chunk（≤ 1 MiB）为整调用 all-or-error；`write_chunk(1 MiB)` 成功且文件长度精确等于 chunk。
- 写钳位 **limit+1 钉死**：`write_chunk(1 MiB + 1)` → 类型化 `resource-limit` 且目标文件保持 0 字节（all-or-error，`streaming_write_over_one_mib_is_a_typed_resource_limit`）；`read_chunk(max = 0)` → 类型化 `resource-limit`（零字节读从不是静默空读，`streaming_read_max_zero_is_a_typed_resource_limit`）。
- 8 MiB 单缓冲上限**未变**：`MAX_FS_FILE_BYTES == 8 * 1024 * 1024` 由语料断言钉死（buffered `fs-read.read` 路径不在本 provider 作用域）。

> 注：guest RSS 无法在没有 component 的情况下直接测量；host 侧峰值缓冲为 64 KiB，已直接测量。

## 5. 验证（2026-12-15，本 worktree，MSVC `1.100.0-x86_64-pc-windows-msvc`）

- `cargo check --all-targets` → pass（无警告）。
- `cargo clippy --all-targets -- -D warnings` → pass（**0 警告**）。
- `cargo test --test fs_dir_corpus` → **19/19 pass**（含 §4 末的两条流式边界用例）。
- `cargo test --lib` → **54/54 pass**（含新增 `fs_host::buffered_write_tests::buffered_fs_write_refuses_final_segment_reparse_point` 与 §11 的 3 个 `streams.pump` 分发用例）。
- `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Scope runner` → **exit 101**。唯一失败为 `tests/runner.rs` 的两个 console-control 用例 `runner_cli_observes_real_windows_console_control` / `runner_watch_observes_console_control_while_idle`，两者均因**环境**失败（`python --version` → exit 49「Python was not found」：PATH 上仅有 Microsoft Store App Execution Alias 桩，无可用解释器）；这两用例**未被本 diff 触碰**（`tests/runner.rs` 零改动），属既有环境依赖，非本轮回归（在干净 dev 上同样以 `Python was not found` 失败，已由复审在 dev 上核实）。其余全部通过：lib 54/54、`fs_dir_corpus` 19/19、`--test runner` 其余 35 项 pass、其余测试二进制 `ok`。日志：`target/verify-logs/verify-runner-20261215-215053.log`。
- `powershell ... tools/verify.ps1 -Scope docs` → **exit 0**（validate-step-0124 PASS、validate-v1-version-single-source PASS、`git diff --check` PASS；日志 `target/verify-logs/verify-docs-20261215-215059.log`）。
- `git diff --check` = OK。

## 6. 未改变（诚实边界）

- **WIT**：`wit/` 未触碰；RFC-0060 冻结 `sico:script/fs-dir@1.2.0` 形状未改。
- **`Cargo.toml`、`crates/sico-codegen-wasm`、`crates/sico-package`**：零改动（无编译器侧 fs-dir 导入路径在本作用域内；`sico-codegen-wasm/src/canonical.rs:17` 嵌入的 WIT 为 v0，无 fs-dir）。
- **`fs-read`/`fs-write` buffered 语义**：`MAX_FS_FILE_BYTES == 8 MiB` 上限与 `resource-limit` 拒绝逐字未变（`buffered_fs_write` 提取仅把闭包体改为委托，控制流不变）。
- **无目录删除**：`remove-file` 对目录（空或非空）恒为 `not-directory`（v0 不删目录）。
- **无 mtime/权限暴露**：`stat`/`walk` 只暴露 `kind` 与 `size`。
- **无 symlink 创建、无跨根 rename、无静默截断**：全部为类型化拒绝或不存在于接口。
- **门值 / 前沿**：本步为记录步，不推进前沿、不动门值。

## 7. 残余与未证据（不粉饰）

- **component 级行**：wasmtime ABI `link_fs_dir` 已接线并编译，但未端到端跑 component；语料直接驱动公开 `sico_runner::FsDirProvider`（即 `link_fs_dir` 接线所用的同一批函数）。component 级 `fs-dir` 行本作用域内无证据 → §10 后续 STEP。
- **swap-race 字面竞态**：未用线程在「父检查后、open 前」安放链接；由 OS 级 no-follow 创建（`create_new` + `FILE_FLAG_OPEN_REPARSE_POINT`）使 open 本身拒绝来覆盖该行。
- **truncate-existing 的 TOCTOU**（复审 r1 定案）：**不成立**。`open_nofollow_file` 在 Windows 带 `FILE_FLAG_OPEN_REPARSE_POINT`，`truncate` 作用在**已打开（不跟随）的句柄**上，验证（`symlink_metadata` 复查）与 truncate 之间**不按路径重新解析**，故无按路径的竞态窗口。复审 r2 另以探针核实 OS 级机制：`FILE_FLAG_OPEN_REPARSE_POINT + truncate` 打开文件 symlink 成功且目标保持 `original`；`create_new` 对已存在 symlink 返回 `AlreadyExists`（映射 `escape`）——`open_write_target` 的 open 后复查在竞态下确实给出 `escape`。
- **Unix `truncate=true` 平台差异（已知限制）**：上面的 r1「TOCTOU 不成立」结论是 **Windows 特定**的——`open_nofollow_file` 的 no-follow 标志只在 Windows 分支（`FILE_FLAG_OPEN_REPARSE_POINT`）；非 Windows 分支**不设** `O_NOFOLLOW`，truncate-existing 依赖 open 之后的 `symlink_metadata` 复查（`open_write_target`）。因此在 Unix 上，末段 symlink 的 truncate 发生在复查返回 `escape` **之前**（窄「先截断、后拒绝」窗口）。属平台差异而非本轮回归；闭合需 Linux 原生验证环境（M27 plan §4 Phase H5），或为非 Windows 分支补 `O_NOFOLLOW`。
- **file-backed 流方法不调 `top_up_stream_budgets`（已知限制）**：`[method]input-stream.read` / `[method]output-stream.write` / `[method]output-stream.flush` 的 file-backed 分支在到达 `top_up_stream_budgets` 之前提前 `return`（`lib.rs` read 闭包 line 3584 / write 闭包 line 3662），即这些方法**不**为 file-backed 句柄重置燃料与 hostcall 预算（stdio 路径调用）。`streams.pump` 不受影响：它对所有路径在循环前调一次 `top_up_stream_budgets` 并在每轮后 `set_fuel`/`set_hostcall_fuel`（原行为保持）。影响评估：`top_up` 只重置每 host call 燃料（1M）与 hostcall 预算（64 MiB），不设流式字节上限；对 40 MiB 量级流（默认燃料 10M + 10s epoch 截止）无实际影响，但「流式字节无界 by design」在远超默认燃料的极端流下不是严格成立。**故意不改**：file-backed read/write/flush 保持一致（都不调 `top_up`），与 `MAX_STREAM_READ`/`MAX_STREAM_WRITE` 的有界钳位共同保证单次调用有界。
- **`walk` 的 `MAX_FS_PATH_BYTES` 检查在构造相对路径之后（已知限制）**：`walk` 先 `format!("{relative_prefix}/{name}")`（`fs_host.rs` line 324）构造 `relative`，再查 `relative.len() > MAX_FS_PATH_BYTES`（line 326）。该串长度受**真实文件名**（`entry.file_name()`）限制、非 guest 可控，故不构成无界分配；但严格说这不是「分配前检查」——超长名字会在检查前分配一次。有界性仍成立（串长 ≤ 各段真实名字长之和 + 深度个分隔符，深度受 `max_depth` 钳制且受真实树深度限制）。**如实记录，不粉饰成「已满足分配前检查」**。
- **文件 symlink 末段**：本机 `SeCreateSymbolicLinkPrivilege` 可用时用例直接创建文件 symlink（非仅 junction 回退）；语料同时以独立第二用例覆盖 junction 末段，两者均拒绝 `escape`。

## 8. 收口数据

- 变更文件：`runner/sico-runner/src/fs_host.rs`、`grants.rs`、`limits.rs`、`lib.rs`、`runner/sico-runner/tests/fs_dir_corpus.rs`（新增）、`docs/evidence/m27/step-0727-*.md`（本轮新增）。
- 分支：`feat/m27-fs-dir-host-provider-with-no-follow`（worktree `wt-24`），未 push、未合并。

## 9. 复审 r1 三项可修 P2（本轮并入）

### P2-1 — 归档发现所在路径的直接回归测试

见 §1 末。把 `link_fs` 的 `fs-write.write` 闭包体提取为 `buffered_fs_write`（`fs_host.rs`），闭包改为单行委托；新增 crate 单元测试 `buffered_fs_write_refuses_final_segment_reparse_point`，在真实 fixture（授予根 + 兄弟 `outside` + 末段 reparse point）上驱动**真实 buffered 路径**，断言类型化 `escape`、`outside/target.txt` 未变、`outside/leak` 未出现、happy path 仍可写。不复刻归档实现。

### P2-4 — `walk` 的 `follow-symlinks` 语义与包含判据

**改判据**：RFC-0060 §walk bounds 写的是「escapes the **granted root**」，而实现原先用 `target.starts_with(&resolved_root)` 比的是 **walk 子根**。后果（过度拒绝、fail-closed，非安全洞）：从 walk 子根指向**同一授予根内兄弟目录**的 symlink 被误判 `escape`。修复：

```rust
// containment = the GRANTED read root the walk operates under, not the walk sub-root
let containment_root = granted_root.as_deref().unwrap_or(&resolved_root);
if !target.starts_with(containment_root) { return Err(DirError::Escape); }
```

`granted_root` 为包含 `resolved_root` 的那个授予读根（`resolve_read_dir` 只返回在授予读根之下的规范路径，故必然找到）；`unwrap_or` 仅为结构上不可达的防御分支。放宽只到 RFC 写的那个边界（授予根），未更宽。

**行为差异（已实测证明）**：`walk_follow_symlinks_semantics` 的 fixture 把 walk 子根设为 `real`、symlink 指向**授予根内但子根外**的兄弟目录 `other`。

- 旧判据（`resolved_root`）：`real/alias -> other` 归一化后 `other` 不以 `real` 开头 → 返回 `Escape`，用例**失败**（实测：把判据临时改回 `resolved_root` 重跑，用例以 `Escape` 失败）。
- 新判据（授予根）：`other` 以授予根开头 → 遍历成功，`alias/outside.txt`（`kind=file`，`size=1`）出现在结果中，用例**通过**。
- 同一 fixture 的 `follow_symlinks:false`：`alias` 报告 `kind=symlink`，且结果中**不出现** `alias/outside.txt`（从不跟随）。
- 真正逃出授予根的 symlink（`walk_follow_symlink_outside_granted_root_is_escape`，junction `real/out -> outside`）在 `follow=true` 下仍 `escape`；`follow=false` 下报告 `symlink` 不拒绝。

### P2-5 — `output-stream.flush` 的 file-backed 接线

`[method]output-stream.flush` 原先对 file-backed 句柄仍走 `io.flush_output(false)`（那是 **stdout** 通道），没有 flush 文件。修复：与 read/write 闭包一致，先取 `(terminal, file_backed)`，file-backed 时 `stream.file.flush()` 并映射为 `HostStreamError::Io`（无用户态缓冲，`std::fs::File` 无数据丢失，此接线只是把延迟写错误显式浮出，不静默丢弃）。非 file-backed 路径（进程 stdout/stderr 通道）不变。

> 注：`[resource] output-stream#dtor` 的 file-backed flush 在 STEP-0727 初版已接线，本轮只补齐 `flush` 方法。

## 10. 后续 STEP 清单（本作用域不能修，不假装做了）

以下各项本轮均无法在本 mission 作用域内闭合；登记为后续 STEP，写明缺什么、为何本轮不能做、需要哪个 crate 进入作用域。

| # | 缺什么 | 为何本轮不能做 | 需要哪个 crate 进入作用域 |
|---|---|---|---|
| **P2-2** | `link_fs_dir` 的 **component 级端到端**（经 wasmtime ABI 跑 guest 调用 `fs-dir@1.2.0`） | 编译器侧无 fs-dir 导入路径：`sico-codegen-wasm/src/canonical.rs:17` 嵌入的 WIT 为 v0（无 `fs-dir`），`sico-package` 的五臂能力接线亦未接 fs-dir；两者都在本 mission 作用域外（scope 明确只含 `runner/sico-runner/src/{fs_host,grants,limits,lib}.rs`、`tests/fs_dir_corpus.rs`、`docs/evidence/m27/**`） | `crates/sico-codegen-wasm` + `crates/sico-package`（+ WIT `script-profile-v1` 的 fs-dir 接线，需 owner 批准动 WIT） |
| **P2-3** | guest **RSS** / `streams.pump` 下的 bounded RSS 测量（> 8 MiB 文件的 guest 侧有界性） | 缺 component 级路径（同 P2-2），无法让 guest 真正流式读 9 MiB 文件并测其 RSS；但 **`streams.pump` 的 file-backed 接线缺陷已修（§11）**——component 级路径一旦可用，测得的 RSS 即反映真实流式读数（不再经错误的 stdin/stdout 通道）。现有证据只到 host 侧峰值缓冲 64 KiB | 同 P2-2（`sico-codegen-wasm` + `sico-package`） |
| 矩阵行 | 条目名**非 UTF-8** → `io`（整调用拒绝） | Windows 上无法可靠构造非 UTF-8 文件名（FAT 之外的代码点/代理项），测试会因 fixture 构造失败而虚假通过 | 无需 crate 进入作用域；需一个 Linux 原生 runner 环境（M27 plan §4 Phase H5）或 host 侧用 `OsStr` 直写 fixture |
| 矩阵行 | **目录中途消失** → `io` | 竞态不可确定性复现（删除发生在 `read_dir` 之后、读取条目之前）；静态 fixture 只能钉住消失**后**的拒绝 | 无（需接受概率性/多线程 fixture，或登记为已知未钉行） |
| 矩阵行 | **跨设备 `rename`** → `io` | 通过 no-follow 授予根**结构上不可达**（与非 UTF-8 路径那一行同类）：`rename` 把两个端点都解析在同一个**首个授予写根**之下并走 `walk_nofollow`，任何段的 reparse point 被拒为 `escape`；跨卷目标须在根内安放挂载点/junction，先被 `escape` 挡住，`EXDEV` 到不了 `std::fs::rename`。唯一能到 `io` 的方式是外部角色在 `walk_nofollow` 与 `rename` 之间安放 reparse point（已披露的字面竞态，§7），非确定性夹具可构造。（本机实际存在 `D:`/`E:`/`F:` 可写卷，但结构事实与卷数无关。） | 无（结构事实，非待办） |
| RFC §6 行 | **非 UTF-8 路径 → `invalid-input`** | **结构上不可达**：WIT `string` 强制 UTF-8，host 侧 `scope_path_dir` 的输入是 `&str`，其 `to_str()` 永不失败，故该分支在 `&str` 入口下不可触发；实现保留了 `part.to_str().ok_or(InvalidInput)` 作为防御分支（对未来非 `&str` 入口不静默放宽） | 无（结构事实，非待办） |

> 环境所限的矩阵行（非 UTF-8 条目名、目录中途消失）在 §3 已标注为「未钉」；跨设备 `rename` 一行现按**结构不可达**归类（同非 UTF-8 路径行），均本轮**不**写成已证据。

## 11. 复审 r2 可修 P2（本轮并入）

### P2-1 — `streams.pump` 忽略 file-backed 句柄

**发现**：`link_streams` 的 `"pump"` 闭包原先**无条件**调用 `io.read_stdin(MAX_STREAM_READ, …)` 与 `io.write_output(stderr_channel, …)`，从不看 `HostInputStream.file` / `HostOutputStream.file`。后果：

- `pump(open-read("large.log"), stdout)` 读的是**进程 stdin** 而非文件；
- `pump(stdin, open-write("out"))` 把 stdout 写到进程 stdout，`out` 保持空（`open-write` 已 truncate 它）却返回 `Ok(total)`；
- 两者皆**无类型化拒绝**：RFC-0060 验收项 #5 与 WIT 冻结语义（`read chunks from input, write to output until EOF`）要求 pump 在两个 file-backed 句柄之间搬字节。静默错误数据路径。

**修复**（本轮，`lib.rs`）：把 pump 闭包体提取为 `pub(crate) fn pump_streams(store, input, output) -> Result<(Result<u64, HostStreamError>,), wasmtime::Error>`，`"pump"` 闭包改为单行委托（stdio 行为逐字不变）；`pump_streams` **按句柄分发**：

- 输入 file-backed → `crate::fs_host::read_file_chunk(file, MAX_STREAM_READ, &cancel)`（空读 = EOF，置 `terminal` 并 `break Ok(total)`；`DirError::Cancelled`/`ResourceLimit`/其它 → `HostStreamError::Cancelled`/`ResourceLimit`/`Io`）；
- 输出 file-backed → `crate::fs_host::write_file_chunk(file, &chunk, &cancel)`，同样映射；
- 否则走既有 `io.read_stdin` / `io.write_output`（stdio 路径不变）；
- 单一循环（无复制粘贴），`top_up_stream_budgets` 仍在循环前调用一次，每轮后 `set_fuel`/`set_hostcall_fuel`。

### 三个分发用例（`lib.rs` `mod tests`，mock `StreamTransport` 注入）

测试用 `MockStreamTransport`（RFC-0030 既有注入缝：`stdin: Mutex<Vec<u8>>`、`stdin_reads: Arc<Mutex<usize>>`、`written: Arc<Mutex<Vec<(bool, Vec<u8>)>>>`）构造 `RunState` + `Store`（`set_fuel(10_000_000)` 使循环内 `set_fuel` 生效），push 出 file-backed 句柄后直接调 `pump_streams`。**每个用例都断言具体字节，不是只断言 `Ok`**：

| 用例 | 输入 / 输出 | 断言 |
|---|---|---|
| `pump_moves_file_bytes_to_the_output_file_and_never_reads_stdin` | file `b"payload data"` → file | `total == 12`；输出文件内容 == `b"payload data"`；输入句柄 EOF 后置 `terminal`；`stdin_reads == 0`；`written` 为空（文件字节不泄漏到进程 stdout） |
| `pump_moves_file_bytes_to_the_output_transport` | file `b"hello pump"` → `file: None`（进程 stdout 通道） | `total == 10`；`written == [(false, b"hello pump")]`；`stdin_reads == 0`（stdin 未被读取） |
| `pump_moves_stdin_bytes_into_the_output_file` | `file: None`（mock stdin = `b"from stdin"`）→ file | `total == 10`；输出文件内容 == `b"from stdin"`（**非空**——缺陷下该文件保持 truncate 后的空状态）；`written` 为空（stdin 字节不重复到进程 stdout）；`stdin_reads == 2`（内容读 + EOF 空读） |

三个用例在旧（修复前）实现下均**必然失败**：用例 1/3 的输出文件保持空（`std::fs::read` 返回 `b""` ≠ 期望字节），用例 2 的 `stdin_reads` 变为 1（≠ 0）且 `written` 的字节来自 stdin。
