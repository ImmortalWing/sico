# STEP-0729 — M27 H2a 证据：RFC-0062 `env@1.2.0` allowlisted 只读环境 provider + guest-visible 端到端

日期：2026-12-16。任务：M27 H2a（分支 `feat/m27-h2a-env-1-allowlisted-environment-pr`，worktree `wt-27`，base `dev`）。本轮交付 RFC-0062 的 `sico:script/env@1.2.0` **allowlisted 只读环境 host provider**：一条 `env.read` 能力、四个类型化 `env-error` 拒绝、`list-keys`/`platform`/单调时钟表面，并用真实 `Runner` 跑通**三条经 canonical ABI 的 guest-visible 端到端**（经 wasmtime linker 真接线的 Program Component）。

**任何门值、`wit/script-profile-v1/world.wit`、`Cargo.toml`、`crates/*` 均未改变**；本轮只动 `runner/sico-runner/` 的四个源文件 + 一个新语料 + 本 WIT 包 + 本文档。

## 0. 契约与常量

| 项 | 值 | 出处 |
|---|---|---|
| 精确 import 字符串 | `sico:script/env@1.2.0` | RFC-0062（`env@1` 是简写，裸 `env@1` 不是合法 import 串） |
| 能力名 | `env.read`（冻结，单复数统一） | ADR-0021 D4 |
| 时钟能力 | **不**引入 `clock.read` | 本表面读不到墙钟，`clock.read` 会过度声明 |
| 逐调用拒绝 | `enum env-error { denied, invalid-input, resource-limit, io }` | RFC-0062 |
| 诊断纪律 | 有界类名，**绝不回显 key/值/host 文本** | ADR-0021 D8 |
| `MAX_ENV_KEY_BYTES` | `256`（+1 → `invalid-input`） | `limits.rs:31` |
| `MAX_ENV_VALUE_BYTES` | `65536`（+1 → `resource-limit`，**从不静默截断**） | `limits.rs:34` |
| `MAX_ENV_LIST_KEYS` | `1024`（第 +1 个 grant 为类型化 `Limit`，**从不静默合并**） | `limits.rs:38` |

冻结在 WIT 侧的镜像：`wit/script-env-v0/env.wit`（`package sico:script@1.2.0` + `interface env`），与 `wit/script-profile-v1/world.wit:337` 的 `interface env` 块逐字段一致，跟随 `wit/script-http2-v0/http2.wit` 的单接口规格产物惯例。

## 1. 本轮钉住的六处 ABI / 接线根因

前三处发生在实现阶段（WIT 类型镜像与实例类型编码），第四处是首轮**唯一卡点**，用一枚临时字节探针（`dump_guest.rs`，已删）定案，见 §2；第五、六处是 r2 复审轮补做 guest-visible `platform` 夹具时钉住的根因。

### 根因 1 — 实例类型组合索引空间错位

`instance.ty().defined_type()` 与 `instance.export(..., Type(Eq(n)))` **共享同一个类型索引空间**：`export("env-error", Type(Eq(0)))` 本身**占用一个索引**，后续每个索引整体后移。修正后的 `env_instance_type()`（`tests/env_corpus.rs`）索引空间为：`0` enum `env-error`、`1` `env-error` 导出别名、`2` `option<string>`、`3` `result<option<string>, env-error>`、`4` `get` 函数；`get.result(Some(Type(3)))`、`export("get", Func(4))`（`Func` 导出自身不占类型索引，故 `get` 是 `Func(4)` 而非 `Func(5)`）。

### 根因 2 — `result` 的 `err` 必须引用**导出别名**而非原始 enum id

`result(ok = Type(2), err = Type(1))`：`err` 用别名 `1`，**不是** enum `0`。否则 wasmparser validator 报 `instance not valid to be used as import`。与 `http2.rs` 的 `result(Some(Type(14)), Some(Type(8)))` 模式一致。

### 根因 3 — host 侧 WIT 镜像必须是 `#[component(enum)]` 而非 `#[component(variant)]`

`EnvErrorWit` / `OsWit` / `ArchWit` 原先写成 `#[component(variant)]`，链接期 typecheck 报 `expected 'variant' found 'enum'` → `instance export 'get' has the wrong type` → `component imports instance 'sico:script/env@1.2.0', but a matching implementation was not found in the linker`。三者全部改为 `#[component(enum)]` + `#[repr(u8)]`（照抄 `http2.rs` 的 `HttpError`）。**这是 host 侧实现，不是测试夹具**——WIT `enum` 与 `variant` 在 canonical ABI 里是不同类型。

### 根因 4 — PATH 端到端（本轮唯一卡点）：是**夹具**逻辑反了，不是 host 写错

`guest_visible_granted_value_crosses_the_abi` 断言 stdout = `"0" + PATH + "2"`，实测得 `stdout = [48, 50]` = `"02"`（digit1=0 判定为 some，但**拷贝了 0 字节**）。§2 的探针证明 host 完全正确，根因在夹具的拷贝守卫。

### 根因 5 — record 形状的 func 结果必须引用**导出别名**而非原始 record id（r2）

`platform_instance_type()` 的 func `platform` 结果原本引用原始 record id（`Type(4)`），validator 报 `instance not valid to be used as import`。原因是 canonical validator 里 `Record`/`Enum`/`Variant`/`Flags` **永不允许匿名**（`type_named_type_id`）：func 结果必须落在 `imported_types` 集合中，而只有**导出别名**进该集合——与根因 2 的 `result.err` 同一条规则。改为引用别名 `Type(5)` 即通过。

### 根因 6 — 双字段 record 返回必走 **retptr**，lower 必带 canonical `memory`（r2）

`platform: func() -> platform-tag` 的返回值扁平后是**两个** i32 结果，超过 canonical ABI 的 `MAX_FLAT_FUNC_RESULTS = 1`，于是改走 retptr 路径：lower 后核心函数签名是 `(retptr: i32) -> ()`，且 lower **必须**携带 `CanonicalOption::Memory`（否则 `canonical option 'memory' is required`）。guest 侧把 `SCRATCH` 当 retptr 传入，host 把 `os`/`cpu` 各按一个字节写入 `retptr + 0`/`+1`，guest stdout 即为 `[os, cpu]`。

## 2. 根因 4 的证据：原始字节探针

临时探针把 `get` 结果区 `AREA_GET1[0..40]` **原样** `memory.copy` 到 stdout，`grant("PATH")` 后驱动真实 `prepare_program_with_env`，得到 40 字节：

```
00 00 00 00 | 01 00 00 00 | 0c 20 00 00 | 66 05 00 00 | 00 ...（余 24 字节全零）
   tag=0        opt=1         ptr=0x200c    len=0x566
   ok          some          =8204        =1382
```

结论：`result<option<string>, env-error>` 的 canonical 内存布局**恰是** `tag@0, opt@4, ptr@8, len@12`（`tag`/`opt` 为 i32 判别字节域，字符串为 `(ptr: i32, len: i32)`，整对齐 4），且 `option` 判别约定是 **`1 = some`、`0 = none`**。夹具读取偏移 `0/4/8/12` 与 `opt != 0 → some` 的判定**原本都是对的**；host 侧返回值（含 1382 字节 PATH 与其在 guest 内存中的地址 8204）也完全正确。

**真正的缺陷**在夹具的拷贝守卫（`push_get_digit`，`tests/env_corpus.rs`）：

```rust
// 修复前：`if tag != 0` 才进拷贝块 —— 反了，ok 分支（tag == 0）整块跳过
Instruction::LocalGet(tag_local),
Instruction::If(BlockType::Empty),
Instruction::LocalGet(opt_local),
Instruction::If(BlockType::Empty),
```

同一函数上方的 **digit 判定用了 `If/Else`（正确）**，所以数字是对的（`some` → `0`）；拷贝块却用**无 `Else` 的 `If` 且判定写成 `tag != 0`**，于是 ok 分支永远不会拷贝值。修复为拷贝 `If` 前置 `I32Eqz`（`tag == 0` 才进），单行改动：

```rust
Instruction::LocalGet(tag_local),
Instruction::I32Eqz,          // ← 修复
Instruction::If(BlockType::Empty),
```

**这不是放宽断言**：断言仍是逐字节相等（`stdout == b"0" + PATH + b"2"`）。断言修好后一次通过，且 `PATH` 为 host 真实多值串，逐字节相等即证明值经 canonical ABI 完整穿越。

## 3. host provider 行为（`EnvHostProvider`，真实 host，MSVC）

| 操作 | 行为 | 类型化 `env-error` |
|---|---|---|
| `get(key)` | **唯一**判定是 `EnvGrants::allows`（精确、区分大小写）；无通配、无子串、无前缀、无折叠 | 未授权 → `denied`（**能力缺口**，不是"未设置"）；`KEY` 在 Host 自有 secret 注册表 → `denied`（RFC-0037 注册表优先）；空键 / 键超 256B → `invalid-input` |
| `get` 命中 | 已授权且已设置 → `some(v)` | 已授权但未设置 → `none`（**不是** `denied`）；值超 `MAX_ENV_VALUE_BYTES` → `resource-limit`（从不截断）；host 读失败 → `io` |
| `get` 非 UTF-8 值 | 表面为 `none` | 从不做有损转换（两个不同值不可能别名）；事实**尚未**记入 diagnostics（残余见 §7.2） |
| `list-keys()` | 已授权名，字节序排序去重 | 空 allowlist → `[]`（**无 ambient 泄漏**） |
| `platform()` | 闭集 host 标签，取自编译期 target，与运行时 target 一致且冻结 | `unknown` 是**一等值**而非错误 |
| `now-monotonic-ms()` | 同一 run-local epoch 起的单调毫秒 | 单调不回退；非墙钟、非本地化、不受时区/NTP/时钟漂移影响 |
| `elapsed-ms()` | 从本 run 首次调用起算 | 首调为 `0`，随后递增；两次无进展的读可同值（单调 ≠ 严格递增） |

**拒绝消息**（`EnvGrantError`/`EnvError` 的 `message()`）为有界类名串，例如 `env: key is empty`、`env: allowlist bound exceeded`——**不含 key、不含值、不含 host 文本**。

## 4. 拒绝矩阵覆盖（RFC-0062 → 语料用例）

| 矩阵行 | 语料用例 | 证据 |
|---|---|---|
| 未授权键 → `denied` | `ungranted_key_is_denied` | ✅ |
| 通配 / 子串 / 前缀 / 折叠**不**扩展 | `wildcard_attempt_is_denied_not_expanded`、`case_sensitivity_is_exact` | ✅ |
| 授权名 `KEY=VALUE` / 含 `*` / `?` / NUL / U+FFFD / locale 键 → 授权侧 `Unknown`（拒收，不存） | `grant_refusals_are_typed_and_never_store` | ✅ |
| 大小写变体（`LANG`/`lang`/`lAnG`/`TZ`/`LC_ALL` 等 11 变体）在授权侧一律拒收（禁大小写绕过） | `case_variant_of_forbidden_key_is_refused_at_grant` | ✅ |
| 重复键 → `Duplicate`（只精确重复幂等，**静默合并从不发生**） | `grant_refusals_are_typed_and_never_store` | ✅ |
| 空键 → `Empty`（授权侧）/ `invalid-input`（`get` 侧） | `grant_refusals_are_typed_and_never_store`、`empty_key_is_invalid_input` | ✅ |
| 键超 `MAX_ENV_KEY_BYTES` → `invalid-input` | `key_over_bound_is_invalid_input` | ✅ |
| 已授权但未设置 → `none`（**非** `denied`） | `granted_unset_is_none_not_denied` | ✅ |
| 已授权且已设置 → `some(v)` | `granted_set_is_some` | ✅ |
| 值超 `MAX_ENV_VALUE_BYTES` → `resource-limit`（不截断） | `value_over_bound_is_resource_limit_never_truncated` | ✅ |
| 非 UTF-8 值 → `none`，无别名 | `non_utf8_value_is_none_with_no_alias` | ✅ |
| `MAX_ENV_LIST_KEYS + 1` 个 grant → `Limit`（类型化拒收） | `allowlist_bound_limit_plus_one_is_a_typed_refusal` | ✅ |
| Host secret 注册表优先于 allowlist → `denied`（**精确拼写**口径） | `secret_registry_wins_over_allowlist` | ✅ |
| Host secret 注册表优先于 allowlist → `denied`（**大小写变体**口径：`SECRET_KEY` 注册 + 授权 `secret_key`/`Secret_Key` 仍拒；**非 ASCII** 语料：`TÖKEN` 注册 + 授权 `töken`，`töken`/`TÖKEN` 亦拒；**Unicode 大写折叠**，匹配 Windows 上 host 自身的 env-var 查找） | `case_variant_of_registered_secret_is_denied` | ✅ |
| secret 名在 `list-keys` 中可见但读值仍 `denied` | `secret_names_are_granted_names_but_value_read_still_denies` | ✅ |
| `list-keys` 空 allowlist → `[]`（无 ambient 泄漏） | `empty_allowlist_list_keys_is_empty_and_never_ambient` | ✅ |
| `platform()` 与编译 target 一致且冻结 | `platform_tag_matches_compiled_target_and_is_frozen` | ✅ |
| `elapsed-ms` 首调 `0`、随后递增；`now-monotonic-ms` 单调 | `clock_is_monotonic_and_elapsed_starts_at_zero` | ✅ |
| 诊断消息**永不**回显 key 或值（observability 事件不可见值） | `refusal_messages_never_echo_key_or_value` | ✅ |
| **guest-visible**：空 allowlist 下一切 `get` 为 `denied`（无 ambient 泄漏在 WIT 边界） | `guest_visible_empty_allowlist_is_all_denied`（经真实 linker + `run_program_with_env`） | ✅ |
| **guest-visible**：授权且已设置的值逐字节穿越 ABI | `guest_visible_granted_value_crosses_the_abi`（同上；断言 stdout 逐字节 == `"0"+PATH+"2"`） | ✅ |
| **guest-visible**：`platform` 返回 **record** `platform-tag { os, cpu }`（非 tuple），判别字节穿越 ABI 且与编译 target 一致 | `platform_import_is_a_record_with_os_cpu`（经真实 linker + `run_program_with_env`；断言 stdout == `[os, cpu]`） | ✅ |

## 5. 验证命令与结果（Windows，`1.100.0-x86_64-pc-windows-msvc`，cwd `runner/sico-runner/`）

| 命令 | 结果 |
|---|---|
| `cargo test --test env_corpus` | **23 passed / 0 failed**（19 host 侧 + 3 guest-visible 端到端 + 1 spawn 级 CLI 守卫） |
| `cargo test --lib` | **54 passed / 0 failed** |
| `cargo test --bin sico-runner` | **5 passed / 0 failed**（`--allow-env` 解析 + secret 接线单测） |
| `cargo check --all-targets` | Finished，无 error/warning 新增 |
| `cargo fmt --check` | 本步 7 个文件干净；workspace 仍有 `fs_host`/`grants`/`lib`/`fs_dir_corpus` 的 base 既有 hunk（非本步引入，见 §6） |

三条端到端（`get` 两条 + `platform` 一条）都走**真实 `Runner`**：`Runner::new()` → `run_program_with_env(component, input, limits, cancel, fs, net, http, env)`，程序是一个**直接编码**的 Program Component（`ComponentBuilder` 手写 `sico:script/env@1.2.0` 导入 + transport 模块 + guest core 模块 + canonical `lower_func`/`lift_func`），与 `sico:script/http@0.2.0` 的 runner 夹具同一技术路径。`--allow-env` 的 CLI 层另经 shipped 二进制实测（见 §7.1）。

## 6. 未改变（诚实边界）

- **`wit/script-profile-v1/world.wit` 字节未变**：`git diff --stat -- wit/script-profile-v1/world.wit` 为空。`env.wit` 是新增的规格镜像产物，不改既有世界包。
- **`Cargo.toml`、`crates/*` 零改动**：无编译器侧 env 导入路径在本作用域内。
- **编译器前端无 `sico.env` 源码绑定**：`crates/sico-package` 的 `capabilities_for_imports` 尚未把 `sico:script/env@1.2.0` 映射为 `env.read`，故在 compiler 侧该 import 现仍按 RFC-0017 默认拒绝（`UnknownCapability`）。这是 `wit/script-env-v0/env.wit` 头部明写的**不是实现声明**，也是端到端证据必须用直接编码 Program Component 的原因。
- **无写、无 ambient 迭代、无 mint、无静默截断**：`env` 是 names-only 表面，值由 Host 解析；超界即类型化拒绝。

## 7. 残余与未证据（不粉饰）

### 7.1 `--allow-env` CLI 入口（本轮补入，实测）

`runner/sico-runner/src/main.rs` 新增 `--allow-env KEY`（可重复；**裸 `KEY` 只**，`KEY=VALUE` 拒收），经新增的 `parse_env_grant` → `EnvGrants::grant` 类型化解析，随后穿过 `prepare_program_with_debug_packages` / `run_program_with_policy_and_packages` / `watch_program`（三者均新增 `env: &EnvGrants` 参数）→ `prepare_program_inner(..., env, ...)` 进运行路径，与 `FsGrants` 同一模式。`prepare_program_with_packages`（被 `tests/package_*` 使用）签名未动。**默认拒绝**：不给 `--allow-env` 则 `EnvGrants` 为空，一切 `get` 为 `denied`。

**拒绝矩阵（实测，shipped `sico-runner.exe`，MSVC）**：

| 输入 | 退出码 | `detail` |
|---|---|---|
| `--allow-env PATH --allow-env PATH` | 121 | `invalid --allow-env 'PATH': env: key already granted` |
| `--allow-env LANG` | 121 | `invalid --allow-env 'LANG': env: key is not a grantable environment key name` |
| `--allow-env PATH=secret` | 121 | `invalid --allow-env 'PATH': env: key is not a grantable environment key name`（值 `=secret` **永不回显**，P2-4） |
| `--allow-env ""` | 121 | `invalid --allow-env '': env: key is empty` |
| 先 `MAX_ENV_LIST_KEYS` 个键，再 `--allow-env OVERFLOW`（`limit+1`） | 121 | `invalid --allow-env 'OVERFLOW': env: allowlist bound exceeded` |

五条均为 `{"class":"cli","exit":121}`（`EXIT_TOOL_ERROR`）、**无 panic**、stderr 唯一输出、`detail` 命名具体键（且对 `KEY=VALUE` 只命名 `=` 之前的**键名**，值永不回显）。`limit+1`、裸键大小写精确、`KEY=VALUE` 拒收另由 `main.rs` 内 `#[cfg(test)]` 5 条单测钉住（`cargo test --bin sico-runner` → 5 passed），其中一条专断言 `--allow-env PATH=secret` 的 `detail` 含 `PATH` 而**不含** `secret`。

**guest-visible 实测（shipped 二进制 + 真实 Program Component，字节精确）**：

| 命令 | 退出码 | guest stdout（hex） | 含义 |
|---|---|---|---|
| `FOO=bar sico-runner --allow-env FOO <cmp> -- FOO SICO_ENV_E2E_NOT_GRANTED` | 0 | `3062617232` = `0bar2` | 授权键 `some("bar")` 逐字节穿越 + 未授权键 `denied` |
| `FOO=bar sico-runner <cmp> -- FOO SICO_ENV_E2E_NOT_GRANTED` | 0 | `3232` = `22` | 未给 `--allow-env` → 默认拒绝，两键皆 `denied` |

授权键可读（值经 canonical ABI 完整）与未授权键被拒在**运行层**另由三条端到端（`guest_visible_granted_value_crosses_the_abi` 逐字节 == `"0"+PATH+"2"`、`guest_visible_empty_allowlist_is_all_denied`、`platform_import_is_a_record_with_os_cpu`）钉住；CLI 与这三条走**同一** `prepare_program_inner(..., env, ...)` 路径。

**`--secret-file` 接线（P1-2，r3 提前到任何 prepare 之前）**：`load_secret_store` 在**任何 prepare 之前**（`--debug-map` 的 `prepare_program_with_debug_packages` 与 `--watch` 的 `watch_program` 之前）把 `--secret-file` 读**一次**，返回注册表与名字；名字随即 `env.secret_names.extend(...)`，注册表以 `Arc<SecretStore>` 传给 `build_http_policy`（后者不再自行读文件）。这使 RFC-0037「Host secret 注册表优先于 allowlist」的判定在 CLI 层**所有**运行路径真实生效——此前名字只在普通 run 路径的 `build_http_policy` 里压入，`--watch`/`--debug-map` 提前返回、**从不**填 `secret_names`，`--allow-env SECRET_KEY` 会直接读到宿主值。单测 `secret_file_names_are_wired_into_env_grants` 钉住：`load_secret_store` 返回 `["SECRET_KEY"]`，`policy.secrets` 为 `Some`。

**secret 判定的大小写折叠（r3 起 ASCII，r4 改 Unicode）**：`EnvGrants::is_secret` 改为 Unicode 大写折叠比较（`to_uppercase`）。原因：Windows 上 host 自身的 `std::env::var(key)` 按 **Unicode** 折叠大小写，而 r2 的 `is_secret` 是 `secret == key` 精确比较、r3 的 `eq_ignore_ascii_case` 又只折叠 ASCII——于是 `--secret-file` 注册 `TÖKEN`、`--allow-env töken` 授权变体时，guest 的 `get("töken")` 会拿到**真实 secret 值**而非 `denied`（正是 P1-2 要闭掉的那条保证）。Unicode 大写折叠的语义是**大小写变体只多拒、绝不少拒**：`to_uppercase` 可能展开（如 `ß` → `SS`），只会把本可放行的名字误判成 secret，而不会漏掉已注册的 secret 名。语料 `case_variant_of_registered_secret_is_denied` 钉住：授权 `secret_key`/`Secret_Key` + 已注册 `SECRET_KEY`，三拼写（含精确）全部 `denied`；授权 `töken` + 已注册 `TÖKEN` 的**非 ASCII 语料**同样 `denied`。此前两条 secret 语料的授权名与 secret 名拼写完全相同，抓不到该绕过。

**`platform` record 端到端（P1-1，guest-visible）**：`platform_import_is_a_record_with_os_cpu` 以直接编码 Program Component 导入**精确** record 形状 `platform-tag { os, cpu }`，经真实 wasmtime linker 实例化并运行，两个判别字节穿越 ABI，stdout == `[os, cpu]` 且与编译 target 一致（Windows→0、macos→2、linux→1；x86-64→0、aarch64→1、unknown→2）。该用例同时钉住 host 侧实现必须是 `#[component(record)] struct PlatformTagWit { os, cpu }`：host 的 tuple 形状在**同型**实例类型上会以 `a matching implementation was not found in the linker` 失败（reviewer 用 wit-parser/wasmtime 0.253.0 的独立 /tmp 验证；本语料钉住的是 record 形状**可链接且判别字节正确**，tuple 形状的失败未在本仓库复刻）。

夹具侧另有两个 P1-1 的直接根因，见 §1 的**根因 5**（func 结果必须引用导出别名，否则 `not valid to be used as import`）与**根因 6**（双字段 record 扁平后超 canonical 单结果上限，lower 必走 retptr 且必带 canonical `memory`）。

### 7.2 其余残余

- **`list-keys` / `now-monotonic-ms` / `elapsed-ms` 的 guest-visible 端到端未做**：三条端到端压 `get`（两条）与 `platform`（一条）；`platform` 的 guest-visible 证据由 §7.1 的 `platform_import_is_a_record_with_os_cpu` 补上。其余三操作在 host 侧（§3 的 19 条用例）有直接驱动证据，但**未经 canonical ABI 端到端**。CLI 层同理：`--allow-env` 只把 grant 集传入运行路径，端到端证据仍在 `get`/`platform`。
- **非 UTF-8 值的「事实记入 diagnostics」尚未接线（P2-5）**：`decode_env_value` 对非 UTF-8 返回 `Ok(None)`（行为正确、无别名），但**事实本身尚未记入 diagnostics**——当前 diagnostics 事件不记录它。`env_host.rs` 的 `decode_env_value` 文档与 `wit/script-env-v0/env.wit` 的 `get` 文档已同步改为明确残余（"The fact is not yet recorded in the diagnostics — an explicit residual, see the M27 evidence doc §7.2"），不再声称记录。
- **`EnvError::Io` 保留但当前不可产生（P2-5）**：`EnvGrants`/`EnvError` 的 `Io` 变体为契约保留，`grants.rs` 文档明写 "Reserved but not currently produced by any path — an explicit residual, see the M27 evidence doc §7.2"；`EnvHostProvider` 内当前不构造该变体。
- **`sico:script/env@1.2.0` 的 component 级 import 仍按默认拒绝**：同 §6，需 `crates/sico-package` 的能力映射 + 编译器侧 `sico.env` 源码绑定。
- **`env-error` 的 `invalid-input` / `resource-limit` / `io` 三个 guest-visible 分支未压**：端到端只压了 `some` 与 `denied`（后者经未授权键）。三个 host 侧拒绝在 `EnvHostProvider` 层有直接证据，但 guest 侧未观察到判别字节。
- **值恰为 `MAX_ENV_VALUE_BYTES` 边界的 guest 侧穿越未做**：`value_over_bound_is_resource_limit_never_truncated` 压的是 `+1` 字节 → `resource-limit`。
- **非 Windows 平台未验证**：`platform()` 的 `linux`/`macos`/`unknown` 分支在本机（Windows）未实测，只验证了 `windows`；`unknown` 分支按闭集结构可达但无原生环境证据。

## 8. 收口数据

- 变更文件：`runner/sico-runner/src/env_host.rs`（新增）、`grants.rs`、`limits.rs`、`lib.rs`、`main.rs`、`runner/sico-runner/tests/env_corpus.rs`（新增）、`wit/script-env-v0/env.wit`（新增）、`docs/evidence/m27/step-0729-env-1-allowlisted-environment-provider.md`（本文档）。
- 分支：`feat/m27-h2a-env-1-allowlisted-environment-pr`（worktree `wt-27`），未 push、未合并。
- 临时探针（`tests/dump_guest.rs`、`tests/dump_walk.rs`）已删除；`link_env` 的临时 `eprintln!` 已移除；`lib.rs` 无残留临时改动。
- **r2 复审修复轮**（本 commit）：改 `env_host.rs`（`platform` 返回 `#[component(record)] PlatformTagWit`，非 tuple）、`grants.rs`（`is_forbidden_env_key` 改 ASCII 大写判定，禁大小写绕过）、`lib.rs`（`pub use` 排序 + 删多余空行）、`main.rs`（`build_http_policy` 把 `--secret-file` 名字压入 `env.secret_names`；`parse_env_grant` 对 `KEY=VALUE` 只命名键名、值永不回显）、`tests/env_corpus.rs`（新增 `platform_import_is_a_record_with_os_cpu` 与 `case_variant_of_forbidden_key_is_refused_at_grant`；临时 `dump_platform_component_bytes` 及其 `target/*.wasm` 产物已删）、`wit/script-env-v0/env.wit`（`env-error` 注释移到变体上方；`get` 文档删除"记入 diagnostics"声称）、本文档。
- **r3 复审修复轮**（本 commit）：改 `grants.rs`（`is_secret` 改 ASCII 大小写折叠，闭掉 secret 大小写绕过）、`main.rs`（新增 `load_secret_store`，把 `--secret-file` 的读取与 secret 名收集**提前到任何 prepare 之前**，`build_http_policy` 改收 `Arc<SecretStore>`，使 `--watch`/`--debug-map` 路径也真实生效）、`tests/env_corpus.rs`（新增 `case_variant_of_registered_secret_is_denied`；`platform_run_body` 调用前把 `SCRATCH` 预填 `0xFF`，使 host 未写可被观察）、本文档。
- **r4 复审修复轮**（本 commit）：`is_secret` 的折叠从 ASCII（`eq_ignore_ascii_case`）改为 **Unicode 大写折叠**（`to_uppercase`），闭掉非 ASCII 变体绕过（Windows host 查找按 Unicode 折叠：注册 `TÖKEN`、授权 `töken` 时 `get` 会读到真实值）；把 `run()` 的 `env.secret_names.extend(names)` 接线抽成 `apply_secret_names(&mut EnvGrants, Vec<String>)`，由 `run()` 调用、bin 单测经它断言 `env.secret_names == ["SECRET_KEY"]`（**仅**验证 helper 自身接线；当时尚未跨 `run()` 守卫——见 r5）；`case_variant_of_registered_secret_is_denied` 追加非 ASCII 语料（`töken`/`TÖKEN` 对已注册 `TÖKEN` 全部 `denied`，测试数不变）；三处陈述（`grants.rs`、`tests/env_corpus.rs`、§7.1）统一改为「Unicode 大写折叠、大小写变体只多拒」口径；§7.2 计数改为「§3 的 19 条用例」。
- **r5 复审修复轮**（本 commit）：证据 §4 矩阵「大小写变体」行由「ASCII 折叠」改为 **Unicode 大写折叠**并补非 ASCII 语料（与代码、§7.1 一致，闭 P2-1）；`main.rs` `apply_secret_names` 注释改为准确口径（不再声称单测守卫 `run()` 调用）；**新增 spawn 级测试** `run_wires_registered_secret_names_before_any_prepare`：临时 `--secret-file` 注册 `TÖKEN`、`--allow-env töken` 授权变体、运行 `env_fixture_component` 的 shipped 二进制，断言 guest 对 `töken`/`TÖKEN` 两拼写均读 `denied`（stdout `22`）——若删除 `run()` 内的 `apply_secret_names` 调用，授权 `töken` 会读未设 host 变量为 `none`（stdout `12`），测试即红，从而**真正跨 `run()` 守卫** P2-2；§5 计数更新为「23 passed（19 host 侧 + 3 guest-visible + 1 spawn 级 CLI 守卫）」，§7.2 的「§3 的 19 条」不变。