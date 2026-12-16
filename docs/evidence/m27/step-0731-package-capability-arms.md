# STEP-0731 — M27 H2c 证据：`sico:script@1.2.0` 五条能力臂在 `sico-package` 落地

日期：2026-12-16。任务：M27 H2c（分支 `feat/m27-h2c-five-sico-script-1-2-0-capabilit`，worktree `wt-30`，base `dev`）。修复 M27/M28 复审登记的已知缺陷：`crates/sico-package` 缺少 `sico:script` 1.2.0 谱系的五条能力臂，导致任何导入 `fs-dir@1.2.0` / `process@1.2.0` / `env@1.2.0` / `streams@0.1.0` / `http@0.2.0` 的组件在**两个门**都被 `UnknownCapability` 拒绝，两个 provider 的正常编译路径端到端不可达。

**本轮只动 `crates/sico-package/**`（`src/lib.rs` + `tests/package.rs`）+ 本文档。`wit/`、`runner/`、`Cargo.toml`/`Cargo.lock`、既有冻结能力名与能力词汇表均未改变。**

## 0. 契约（冻结源：`wit/script-profile-v1/world.wit:40-44`）

| import 字符串（精确） | 能力名 | 出处 | 本轮状态 |
|---|---|---|---|
| `sico:script/streams@0.1.0` | `script.stdio`（既有名） | world.wit:40 | ✅ 新增精确臂 |
| `sico:script/http@0.2.0` | `network.connect`（既有名） | world.wit:41 | ✅ 新增精确臂（`http@0.1.0` 臂只匹配 0.1.0，0.2.0 来自**独立** http 包 `wit/script-http2-v0`，不是 0.1.0 谱系） |
| `sico:script/fs-dir@1.2.0` | `storage.dir`（冻结） | world.wit:42 | ✅ 新增精确臂 + 新常量 |
| `sico:script/process@1.2.0` | `process.spawn`（冻结） | world.wit:43 | ✅ 新增精确臂 + 新常量 |
| `sico:script/env@1.2.0` | `env.read`（冻结） | world.wit:44 | ✅ 新增精确臂 + 新常量 |

既有臂不变：`fs-read@*`/`fs-write@*` 前缀臂 → `storage.read`/`storage.write`、精确 `http@0.1.0`、精确 `types@0.1.0`、`SCRIPT_UI_INTERFACE_V1` → `script.ui`、WASI 臂。`types@0.1.0` 与 `wasi:io/error@0.2.12` 继续零权威 `continue`。**无前缀猜测**：每条新臂都是 `import == "..."` 精确串。

## 1. 实现（`crates/sico-package/src/lib.rs`）

1. **三个新常量**（`lib.rs:95-104`，`SCRIPT_UI_CAPABILITY` 之后）：`SCRIPT_STORAGE_DIR_CAPABILITY = "storage.dir"`、`SCRIPT_PROCESS_SPAWN_CAPABILITY = "process.spawn"`、`SCRIPT_ENV_READ_CAPABILITY = "env.read"`，均 `pub`，跟随 `SCRIPT_ARGS_CAPABILITY` 等的 `SCRIPT_<X>_CAPABILITY` 命名风格。**接口字符串常量未引入**——既有映射臂（`fs-read@`、`fs-write@`、`http@0.1.0`、`types@0.1.0`）都用字面量，本轮保持同一风格。
2. **五条臂**（`capabilities_for_imports`，`lib.rs:823-840`）：`streams@0.1.0 → SCRIPT_STDIO_CAPABILITY`、`http@0.2.0 → "network.connect"`、`fs-dir@1.2.0 → SCRIPT_STORAGE_DIR_CAPABILITY`、`process@1.2.0 → SCRIPT_PROCESS_SPAWN_CAPABILITY`、`env@1.2.0 → SCRIPT_ENV_READ_CAPABILITY`。`streams@0.1.0` 与 `http@0.2.0` 映射到**既有**能力名（`script.stdio`、`network.connect`），不新增名；三条新名以新常量返回。
3. **`is_supported_capability`**（`lib.rs:850-867`）：接纳三个新名。这是 `authorize` 的 host-grant 门（`lib.rs:745`）。
4. **manifest v1 链**（`validate_manifest`，`lib.rs:908-919`）：`capabilities` 与 `source_effects` 的每项现在允许 `SCRIPT_STORAGE_DIR_CAPABILITY | SCRIPT_PROCESS_SPAWN_CAPABILITY | SCRIPT_ENV_READ_CAPABILITY`。无此门则新臂的映射在包校验/授权层不可见（仍是 `UnknownCapability`）。

**两个调用 `capabilities_for_imports` 的门**：
- **v1 build 门**：`build_script_v1`，`lib.rs:472`——从组件 import 闭包派生 `capabilities` 并盖章进 `capabilities` 与 `source_effects`。
- **v1 verify/authorize 门**：`authorize`，`lib.rs:753`——重算 import 闭包并断言 `imported == manifest.capabilities`，再加 `script.is_some()` 时的 `script.args` 必含检查。

未映射字符串仍走默认拒绝（`else` → `UnknownCapability`，RFC-0017），两条近失配测试各钉一条。

## 2. 测试（`crates/sico-package/tests/package.rs`，新增 4 条）

| 测试 | 断言 |
|---|---|
| `script_1_2_import_mapping_maps_each_frozen_arm_exactly_once` | 每条新 import 串 → **恰一个**能力集；五个并集的合并闭包 → 五名集合；`types@0.1.0` 零权威 |
| `script_1_2_import_mapping_refuses_near_miss_versions` | 8 条近失配串（`streams@0.2.0`、`http@0.2.1`/`0.1.1`、`fs-dir@1.3.0`/`1.2.1`、`process@1.1.0`/`2.0.0`、`env@1.1.0`）全部 `UnknownCapability` |
| `script_v1_package_derives_the_script_1_2_capabilities_from_the_component_imports` | manifest v1：组件导入 `streams@0.1.0` + 三条新接口 + 基础 WASI 命令闭包，`build_script_v1` + `verify`（经 v1 链）成功，`capabilities == source_effects` 恰为 `{env.read, process.spawn, script.args, script.stdio, storage.dir}`；`authorize` 以完全闭包成功；多给未导入的 `storage.read` 不扩展闭包（granted 集不变） |
| `script_v1_chain_still_refuses_a_network_capability` | **边界**：`network.connect` 被臂映射并被 `is_supported_capability` 接纳，但 v1 链只允许 args/stdio/ui + 三条新名，故导入 `http@0.2.0` 的 v1 包在 `verify` 处被类型化拒绝 `UnknownCapability("network.connect")`，**绝不静默放宽** |

既有否定测试全部保持通过：未知 import 仍 `UnknownCapability`（`script_import_mapping_is_exact_and_fails_closed` 含 7 条），`script.ui-v2` manifest 授权仍被拒（`granting_the_ui_capability_without_the_import_is_refused`）。

## 3. 验证命令与结果（Windows，`1.100.0-x86_64-pc-windows-msvc`，cwd 仓库根）

| 命令 | 结果 |
|---|---|
| `cargo test -p sico-package` | **62 passed / 0 failed**（lib 21 + `binary_carrying` 1 + `package` 22 + `provenance_budget` 3 + `provenance_fixture` 6 + `provenance_install` 5 + `security_properties` 4 + doc 0） |
| `cargo check --all-targets -p sico-package` | Finished `dev` profile，无 error 新增 |
| `git diff --check dev...HEAD` | 干净 |

## 4. 诚实边界（两条限制）

- **授权 `sico:script/process@1.2.0` 在此不**provision**运行时**：本轮只把该 import 映射为 `process.spawn` 并在两个门接纳它；真正的 runtime provider（process host）随 **M28** 落地。因此直到 M28 合并，一个声明了 `process.spawn` 的包在运行层会**失败关闭**（instantiation 失败），而不是拿到 process 能力——这正是本 STEP 修复"编译路径可达"的边界：**可达** ≠ **可运行**。`storage.dir` / `env.read` 同理：映射与门已通，provider 证据见 STEP-0727 / STEP-0729。
- **`network.connect` 只在 grant/映射层被接纳，不在 v1 清单链**：v1 链仍只允许 args/stdio/ui + 三条新名（STEP-0731 的明确范围）。因此导入 `sico:script/http@0.2.0` 的 v1 包仍被 `verify` 以 `UnknownCapability("network.connect")` 类型化拒绝（测试 `script_v1_chain_still_refuses_a_network_capability` 钉住），`streams@0.1.0 → script.stdio` 则在 v1 链完全可达。这是既有 v1 策略，非本轮回归，也不属本 STEP 的扩展范围。
- **能力词汇表未扩展**：三个新名（`storage.dir`、`process.spawn`、`env.read`）是 `wit/script-profile-v1/world.wit` 已冻结的既有词，本轮仅把它从"未映射"变为"已接纳"，未改任何既有名，未加新名。
- **脚本身份未动**：manifest 仍记录 `script-v0` / `sico:script/program@0.1.0` / `sico:script@0.1.0`（既有常量），world.wit 的 `1.2.0` 是 RFC 谱系声明，不属于本 crate 的打包身份字段。

## 5. 收口数据

- 变更文件：`crates/sico-package/src/lib.rs`、`crates/sico-package/tests/package.rs`、`docs/evidence/m27/step-0731-package-capability-arms.md`（本文档）。
- 分支：`feat/m27-h2c-five-sico-script-1-2-0-capabilit`（worktree `wt-30`），未 push、未合并。
- 未跑：全 workspace 套件与 selfhost 二进制（任务 2 小时墙钟上限，不属本 STEP 范围）。
