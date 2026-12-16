# STEP-0737 — M28 证据：`sico:script/process@1.2.0` 真实 WIT Lift/Lower 证明（linked component 走 `func_wrap`）

日期：2026-12-16。任务：STEP-0737（分支 `feat/process-abi-proof-real-wit-lift-lower-pr`，worktree `wt-36`，base `dev` = `f6475f8`）。本轮交付 **RFC-0061 `process@1.2.0` 的 ABI 之上证明**：一个**直接编码的 Program Component** 通过真实 `func_wrap` 链接，经 wasmtime 的**真实 Lift**（`capture-options` 记录）与**真实 Lower**（`exit-status` 记录 + `process-error` 枚举）驱动 `process.run`，并以 7 条实跑测试钉住类型化行为：正向 `run` 的退出码与捕获 stdout 逐字节跨界、`denied`/`not-found`/`escape`/`resource-limit` 四个**精确判别式**拒绝、以及两条「ABI 路径不可泄漏」证明。

**`run_captured_for_corpus` 在本证明中一次都未被调用**——它是 M27 的 typed 之下驱动；本证明全部走 linked-component 的 ABI。M27 的 `step-0730-process-1-allowlisted-subprocess-provider.md` §9.6(c) 残余（「WIT ABI 只由 `run_captured_for_corpus` 在 ABI 之下驱动，无任何 linked component 走 `func_wrap` 的真实 Lift/Lower」）**由此闭合**。

**`runner/sico-runner/src/process_host.rs` 与分支 base 逐字节相同**（判别性双周期临时改动已全部还原）；本轮新增仅：新测试文件 `runner/sico-runner/tests/process_abi_proof.rs` 与本文档。

## 0. 为什么必须「ABI 之上」

M27 的 provider 语料（`process_corpus.rs`）驱动的是 `run_captured_for_corpus(store, config, fs, env, options)`——一个直接吃 `CaptureOptionsWit` 的 typed 助手。它**绕过** wasmtime 的 Lift/Lower：`func_wrap` 闭包、组件 import 解析、canonical 参数布局、retptr 传递都不被触及。§9.6(c) 因此记下残余：ABI 本身（指针/长度/判别式/退出记录在共享内存中的真实编码）没有被证明。`sico-package` 能力臂（STEP-0731）落地后，含 `sico:script/process@1.2.0` import 的组件**可以**被 runner 链接，本步骤用这个链接面补上 ABI 之上的证明。

## 1. 技术：直接编码 Program Component（与 `env@1.2.0`/`http@0.2.0` 夹具同技）

编译器前端尚无 `sico.process` 源绑定，故测试直接构造组件字节（`wasm-encoder`，与 `tests/env_corpus.rs` 同技）：

- **类型面**（`process_instance_type`，`process_abi_proof.rs`）：导入实例 `sico:script/process@1.2.0`，宽度子类型只含 `run`。`capture-options` 记录六字段按 WIT 顺序（`alias`、`argv`、`cwd`、`env`、`timeout-ms`、`stdin`），`exit-status` 六字段（`code`、`signal`、`stdout`、`stderr`、`wall-ms`、`timed-out`），`process-error` 八判别式。
- **共享运输核**（`transport_module`）：32 页内存 + bump `realloc`（起始 `EMPTY_LIST_PTR = 8192`），既是 `run` 提升的规范内存，也是 `process.run` 降低的规范内存——Lift/Lower 共用同一内存。
- **访客核**（`guest_module` + `run_body`，`process_abi_proof.rs:472`）：核心函数索引 1 = 降低后的 `process.run`（签名 `[i32×11, i64] → []`，记录展开为 `(alias p,l) (argv p,l) (cwd p,l) (env p,l) (timeout-ms i64) (stdin p,l)`，非平面 `result` 走 retptr），索引 2 = 提升后的 `run`（`[i32×4] → [i32]`，`script-input` = `arguments: list<string>` + `stdin: list<u8>`）。
- **访客把 `script-input.arguments` 映射为 `capture-options`**：`arguments[0]`=别名，`arguments[1]`=cwd，`arguments[2]`=env 键名（空=无），`arguments[3]`=「大 argv 标志」（非空=内部 `MAX_PROCESS_ARGV_SLOTS + 1` slot 表），`arguments[4..]`=argv slots。**六个记录字段全部跨界**。
- **信封**（访客 stdout，固定偏移）：`tag@0`、`err digit@1`、`code i64 LE@2..10`、`timed-out@10`、哨兵 `0xFF@11`、`stdout len u32 LE@12..16`、`stdout 字节@16..`。测试的 `decode_envelope` 校验哨兵与长度一致性。

组件经 `ComponentBuilder` 组装：导入 `script-types`/`process` 实例 → 降低 `process.run`（UTF8 + 运输内存 + realloc）→ 实例化访客 → 提升访客 `run`（UTF8 + 访客内存 + `cabi_realloc` + `cabi_post_run`）→ 导出 `run`。

## 2. ABI 边界与编码（测试与实现逐项核对）

| 项 | 编码 | 依据 |
|---|---|---|
| 访客 `arguments` 列表 | `base + i*8` = `(ptr, len)`；`arguments[i].ptr`@`base+i*8`、`.len`@`base+i*8+4` | canonical `list<string>` |
| 别名 | `arguments[0]`（`base+0`） | 与 `ExecGrants::resolve` 的别名身份一致 |
| cwd | `arguments[1]`（`base+8`） | `resolve_process_cwd`（write-root 作用域） |
| env 键名 | `arguments[2]` 的**键名**（`base+16`）；非空时访客在 `ENV_KEYS=6144` 构造单条目描述符 `[key_ptr, key_len]`，传 `(ENV_KEYS, 1)` | WIT `env: list<string>`（键名；值由 Host 解析） |
| 大 argv 标志 | `arguments[3]`（`base+24`）；非空 → 访客构造 `MAX_PROCESS_ARGV_SLOTS+1` 条目表并指向之 | ABI 级 `resource-limit` |
| argv | `arguments[4..]`（`base+32`，长度 `n-4`） | WIT `argv: list<string>` |
| `process-error` 判别式 | `denied`0 `not-found`1 `pin-mismatch`2 `invalid-input`3 `escape`4 `resource-limit`5 `cancelled`6 `io`7 | `ProcessErrorWit` 的 `#[component(enum)]` 序 |
| `result<exit-status, process-error>` retptr | `tag@0`（8 对齐）、payload`@8`：ok=`exit-status` 记录（`code`@8、`signal`@16/24、`stdout` 列表`@32/+36`、`stderr`@40/+44、`wall-ms`@48、`timed-out`@56），err=判别式`@8` | canonical `result` 布局 |

`script-types` 与 `script-input`/`script-output`/`script-result` 类型直接照搬 `tests/env_corpus.rs` 的权威技术（`sico:script/types`、`TRANSPORT_INSTANCE`、`MEMORY_PAGES=32`、`EMPTY_LIST_PTR=8192`）。

## 3. 七条证明（`runner/sico-runner/tests/process_abi_proof.rs`）

| 测试 | 断言（ABI 之上） | 行 |
|---|---|---|
| `granted_alias_run_lifts_and_lowers_captured_stdout_and_exit_status` | `probe` 别名授权；argv=`["a; rm -rf /", "x && y", "\`whoami\`"]`（字面注入 token）跨界 → 子进程退出码 0、信封 `tag=0`、`code=0`、`!timed_out`、捕获 stdout 与期望**逐字节相等**（`1:11:a; rm -rf /\n2:6:x && y\n3:8:\`whoami\`\n`），guest stderr 空 | 1031 |
| `abi_refusal_ungranted_alias_is_denied` | 未授权别名 → 信封 `tag=1` 且 `err_digit=0`（`denied`），payload 空 | 1072 |
| `abi_refusal_deleted_grant_is_not_found` | 已授权但路径被删 → `tag=1` 且 `err_digit=1`（`not-found`） | 1102 |
| `abi_refusal_argv_slot_overflow_is_resource_limit` | `arguments[3]` 非空 → 访客构造 `MAX+1` slot 表 → `tag=1` 且 `err_digit=5`（`resource-limit`），无进程被创建 | 1132 |
| `abi_refusal_cwd_escape_is_escape` | cwd=`../outside`（离开授权 write root）→ `tag=1` 且 `err_digit=4`（`escape`） | 1162 |
| `abi_path_never_leaks_argv_cwd_or_env_into_emitted_bytes` | 拒绝路径：`denied` 精确判别式、payload 空、无 argv/cwd token 泄漏；正向路径：argv 达子进程（预期数据通路）但 cwd 文本与信封头部（哨兵之前）绝不出现任何 emitted byte | 1195 |
| `granted_env_value_never_leaks_into_emitted_bytes` | 授权 `env=["PATH"]`；子进程运行且 argv 回显，但 PATH **值**绝不出现于 guest stdout/stderr | 1269 |

正向路径（`granted_alias_run...`）是唯一**真实 spawn 并跨回捕获字节**的证明：别名查找 → `validate`（字面 argv / 作用域 cwd / 显式 env）→ `spawn_contained` → `argv_probe.exe` 子进程回显每个 argv slot → 捕获 stdout 经 `exit-status.stdout` **lower 回共享内存** → 访客复制进信封 → 测试逐字节解码。这是 `run_captured_for_corpus` 从未触碰的完整 ABI 圆环。

## 4. 判别性（revert-red）——两周期，均实跑

「一个测试在修复被移除时仍绿，不算证明」。两个状态都以**行级临时还原**实测变红，随即恢复：

### 周期 A：移除 `run` 链接

临时注释掉 `process_host.rs::link_process` 的 `instance.func_wrap("run", …)`（组件 import `sico:script/process@1.2.0` 无 provider）：

```
test result: FAILED. 0 passed; 7 failed
```
全部 7 条失败于 `expected guest output, got Launch("component imports instance \`sico:script/process@1.2.0\`, but a matching implementation was not found in the linker")`（`process_abi_proof.rs:1018`）。→ 证明测试**确实需要**链接的 `func_wrap`，不是空转通过。

### 周期 B：放宽 argv slot 上界

临时把 `validate()` 的 `argv.len() > MAX_PROCESS_ARGV_SLOTS` 改为 `if false`（过界 argv 被 spawn 而非拒绝）：

```
test result: FAILED. 6 passed; 1 failed
abi_refusal_argv_slot_overflow_is_resource_limit ... FAILED  (tag: left 0, right 1)
```
其余 6 条仍绿；过界测试变红于 `assert_eq!(envelope.tag, 1)`（`left: 0` = 子进程被真实 spawn，`tag=0`）。→ 证明该测试钉住的是**精确 `resource-limit` 判别式**，不是「调用失败」。

### 恢复

还原两处后：

```
test result: ok. 7 passed; 0 failed; finished in 0.55s
```

## 5. 实跑命令与结果

环境：Windows 主机（MSVC `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`），`runner/sico-runner/` 为独立 Cargo workspace。

| 命令 | 结果 |
|---|---|
| `cargo build -p sico-process-provider --bins`（worktree 根，GNU 1.100.0） | OK；`target/debug/argv_probe.exe`、`process_helper.exe` 就位（首次 8.17s） |
| `cargo test --test process_abi_proof`（msvc） | 首轮完整构建 227s（wasmtime + sico-runner）；增量重跑 4–9s |
| 修复访客 argv/env/cwd 三处后 | **7 passed; 0 failed**（0.40s / 0.55s） |
| 周期 A（移链接） | **0 passed; 7 failed**（0.04s） |
| 周期 B（放宽上界） | **6 passed; 1 failed**（0.71s） |
| 恢复后 | **7 passed; 0 failed**（0.55s） |

测试的 `fixture_bin` 自 `manifest/../../target/debug` 找到夹具（与 `provider_corpus.rs` 同技）。

## 6. 夹具构建期修复（属证明自身，非产品）

把 7 条测试跑到绿，访客三处编码错误被定位并修正（**均只在测试文件**，`process_host.rs` 未动）：

1. **argv 分支嵌套**：原结构 `if (n>=4) { if (len(arguments[3])>0) {大表} else { if (n>=5) {argv=arguments[4..]} } }` 的 `else`/`Block`/`Loop` 嵌套使普通 `argv=arguments[4..]` 永不生效（访客传 `argv=[]`，宿主 lift 为空 → `invalid-input`）。经宿主侧临时 `eprintln`（`run_capture`）定位：`alias="probe" argv=[] cwd="../outside" env=[]`。重写为两个平铺独立条件（默认空 → `n>=5` 设 `arguments[4..]` → `n>=4 && len(arguments[3])>0` 设大表）。
2. **env 描述符**：原结构把 `list<string>` 直接指向**键名字节**而非 `(ptr,len)` 描述符列表 → 宿主把键名字节当描述符读取。改为在 `ENV_KEYS=6144` 构造单条目 `[key_ptr, key_len]`，传 `(ENV_KEYS, 1)`。
3. **cwd write-root 规范化**：夹具 `write_root()` 传未规范化的 `temp_dir()/sico-abi-root-<pid>`；`resolve_process_cwd` 的 `canonical.starts_with(root)` 在 Windows 上因大小写/前缀差异失败 → 任何非空 cwd 都 `Escape`。改为 `root.canonicalize()`（与真实调用方「roots 由调用方在运行前规范化」一致，`grants.rs` 头部注释）。
4. **期望字符串**：正向断言原期望 `1:10:…/2:5:…/3:7:…` 为手算位数错误；`argv_probe` 真实字节长 `11/6/8`。改期望。

这三处是**夹具编码错误**，不是宿主缺陷；宿主 `validate`/`resolve_process_cwd`/`resolve_process_env` 逐条被这些测试以**精确判别式**证实。

## 7. 未证明的残余（如实记录）

1. **Unix 包含/进程组拆除**：`cfg(unix)` 的 `kill(-child-pgid)` 与 `setsid` 逃逸在本机（MSVC Windows）不可运行。RFC-0061 已声明 Unix 侧一个脱离子进程组的后代可逃逸；Windows 嵌套 job 无此逃逸。需 Linux/CI 主机复证（外部依赖，非本轮可完成）。M27 §9.1 已记同项。
2. **M10 `process-*` 事件**：本证明不发射 M10 事件（零事件即安全）；专项事件为后续，M27 §7 已登记。
3. **`spawn`/`child` 流式面**：本证明只走 `run`（捕获面）；`spawn` 的 `child.wait`/`kill` 与 M9 流经 ABI 未在此组件驱动（M27 的 typed 语料覆盖其语义；ABI 之上的流式证明属后续 `sico-package` 能力臂批次）。
4. **`wall-ms`/`timed-out` 的 `run` 路径**：本证明断言 `!timed_out` 与 `code`；`wall-ms` 值未逐字节断言（monotonic 时钟，RFC-0062）。`run_budget_ms` 预检的时钟路径未在正向断言中单独触发（`validate` 的 `resource-limit` 已由周期 B 语义证明，但「run 时钟耗尽」分支未单测）。
5. **全 workspace / 自举轨**：本轮只跑 `runner/sico-runner` 的 `process_abi_proof` 目标与 provider 夹具构建；根 workspace 与 `selfhost_compiler` 不属本轮范围。

## 8. 文件清单（本轮提交）

新增：`runner/sico-runner/tests/process_abi_proof.rs`、`docs/evidence/m28/step-0737-process-abi-lift-lower-proof.md`。
未改：`runner/sico-runner/src/process_host.rs`（与 base 逐字节相同）、`wit/**`、`crates/sico-package/**`、`docs/evidence/m27/**`（M27 §9.6(c) 的措辞改动经 `tower.send` 处理，本文件不编辑之）。

## 9. 与 mission 六项的对账

| mission 任务 | 交付 |
|---|---|
| 构造 linked-component 证明，ABI 之上 | §1–§3；`run_captured_for_corpus` 零调用 |
| 正向 `run`：退出码 + 捕获 stdout 跨界 | `granted_alias_run_lifts_and_lowers_captured_stdout_and_exit_status`（`code=0`、逐字节 stdout、`!timed_out`） |
| 类型化拒绝：精确判别式 | `denied`/`not-found`/`resource-limit`/`escape` 四判别式钉住 |
| 判别性（revert-red） | §4 两周期 |
| 证据文档 | 本文件 |
| 残余（Unix 包含、M10） | §7 如实记录 |
