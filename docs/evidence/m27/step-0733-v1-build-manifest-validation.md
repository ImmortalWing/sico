# STEP-0733 — M32 证据：`build_script_v1` 校验它所发射的 manifest，构建与 verify 不再分歧

日期：2026-12-16。任务：M32（分支 `feat/sapp-v1-build-validate-build-script-v1-m`，worktree `wt-32`，base `dev`）。修复 tower 登记的发现（`.tower/comms/findings/20261216-tower-improve-v1-build-never-validates-the-manifest-it-emits-so-v1-package.md`）：`build_script_v1` 从不调用 `validate_manifest`，只有 `verify` 调用，因此 v1 组件导入 `sico:script/http@0.1.0`、`fs-read@0.1.0`、`fs-write@0.1.0` 或 `http@0.2.0` 能**干净地构建**成一个 `verify` 永远拒绝的 `.sapp`（`UnknownCapability(storage.read / storage.write / network.connect)`）。

**本轮只动 `crates/sico-package/**`（`src/lib.rs` + `tests/package.rs`）+ 本文档。`wit/`、`runner/`、`Cargo.toml`/`Cargo.lock`、其他 crate 均未改变。**

## 0. 裁决（tower 本轮裁定，记录在任务上下文）

取**选项 (b) fail-fast**：构建必须拒绝 `verify` 会拒绝的同一类 manifest。**不**放宽 v1 能力闭包（选项 (a)）——那是 owner 门控的契约变更，超出本任务范围。因此本 STEP **不**把 `storage.read` / `storage.write` / `network.connect` 等加进 v1 manifest 链；链保持 STEP-0731 的 `script.args` / `script.stdio` / `script.ui` + `storage.dir` / `process.spawn` / `env.read`。

## 1. 实现（`crates/sico-package/src/lib.rs`）

1. `build_script_v1` 在 `canonical_manifest` **之前**调用 `validate_manifest(&manifest)?`（`lib.rs:514`），使构建跑与 `verify` 相同的 manifest 门。`validate_manifest` 是 `verify` 使用的同一私有函数（`lib.rs:883`），因此两个门的判定**逐字节一致**：一个 manifest 若通过 `verify` 的 manifest 门，必也通过构建门；反之一个 v1 包若派生出的能力落在 v1 链之外，就在编码前被拒绝。
2. **不新增错误码**：拒绝原样复用 `PackageError::UnknownCapability`（以及 `PackageError::Manifest` / `InvalidIdentity` 等 `validate_manifest` 已返回的既有变体）。
3. 文档注释更新：`build_script_v1` 的 `# Errors` 补充 "a manifest outside the v1 capability chain (`UnknownCapability`)"，并注明该函数保证返回的 `.sapp` 的 **manifest** 不会是 `verify` 的 **manifest 门**会拒绝的那个——provenance 门不在此列（见 §5）。

`build_unsigned`（v0）**未改**：v0 manifest 的能力链检查在 `validate_manifest` 中只在 `schema == MANIFEST_SCHEMA_V1` 分支生效（`lib.rs:933`），v0 无此问题，且发现只针对 v1。

## 2. 测试（`crates/sico-package/tests/package.rs`）

- **新增** `script_v1_build_refuses_exactly_what_verify_refuses`（判别测试，探针 `wasi:clocks/*` ⇒ `clock.read`）：
  - 断言 1：`build_script_v1` 返回 `Err(PackageError::UnknownCapability("clock.read"))`——构建在编码前拒绝。
  - 断言 2：`capabilities_for_imports` 对该 import 恰得 `["clock.read"]`；**基线 manifest 取自 `build_script_v1` 真实发射的一个包**（`in_chain_manifest`：无组件导入的组件 ⇒ 空能力集，包确实通过 `verify`），再**只替换** `capabilities` / `source_effects` 为 `["clock.read"]`、并按探针组件重算组件摘要/长度（`sha256_hex`），其余字段就是构建自身的盖章。`archive` 按 `encode_archive` 的布局成帧为一个资源无关的 `.sapp`。替换后的 manifest 与构建的盖章**逐字段同源**，故一次盖章变化不会让断言继续拿漂移副本去比较错误值。
  - 断言 3：`verify` 对该包返回 `Err(PackageError::UnknownCapability("clock.read"))`。
  - 断言 4（**错误同一性**）：`assert_eq!(verify_error, build_error)`——两个门返回**同一个** `PackageError` 值，而非仅仅"都失败"。`verify` 在到达 manifest 门之前先过 canonical-JSON 检查（`lib.rs:584`），得到 `UnknownCapability` 而非 `NonCanonicalManifest`，恰好证明成帧字节就是一份**规范** manifest。
  - 注：`verify` 一半的包必须手工成帧，因为 `build_script_v1` 现在拒绝发射它——这正是不变量"构建绝不发射 **manifest 门**会拒绝的包"的体现（provenance 门不在此列，见 §5）。
- **改写** `script_v1_chain_still_refuses_a_network_capability`（STEP-0731 边界测试）：由"构建成功、`verify` 拒绝"改为"`build_script_v1` 自身以 `UnknownCapability("network.connect")` 拒绝"——fail-fast 生效后 `verify` 处的边界被前移到构建门。

两个助手：`in_chain_manifest`（从 `build_script_v1` 真实发射的无导入包取 manifest，供调用者替换能力列表与组件摘要）与 `archive`（`magic + version + count + [manifest.json, app.component.wasm]` 的规范布局）。其余 21 条 package 测试未改动语义，全部保持通过（`script_v1_chain_still_refuses_a_network_capability` 在本轮被改写）。

## 3. 验证命令与结果（Windows，`1.100.0-x86_64-pc-windows-msvc`，cwd 仓库根，仅 worktree）

| 命令 | 结果 |
|---|---|
| `cargo test -p sico-package`（基线，改动前） | **62 passed / 0 failed**（lib 21 + binary_carrying 1 + package 22 + provenance_budget 3 + provenance_fixture 6 + provenance_install 5 + security_properties 4），EXIT=0 |
| `cargo test -p sico-package`（改动后） | **63 passed / 0 failed**（package.rs 23，新增 1 条），EXIT=0 |
| `cargo test -p sico-app-cli` | EXIT=0（cli.rs 9 passed） |
| `cargo test -p sico-runtime` | EXIT=0（lib 12 + memory_ceiling 5 + ui_runner 3 = 20 passed） |
| `cargo test -p sico-desktop-host` | EXIT=0（platform_parity 3 + ui_runner_open 1 + windows_host 4 = 8 passed） |
| `cargo fmt -p sico-package -- --check` | 干净，EXIT=0 |

既有的正构建调用点（`sico-app-cli` / `sico-runtime` / `sico-desktop-host` / `sico-package::provenance_install` / `runner::sico-runner::provenance_runtime`）的组件都只派生链内能力（WASI-CLI+UI 世界 ⇒ args/stdio/ui；或无组件导入 ⇒ 空集），故新门不拒绝任何既有合法包——上述三套 caller 套件全绿确认。

## 4. Revert-red 证据（round 纪律要求：删除修复 → 测试变红；恢复 → 变绿）

判别测试 `script_v1_build_refuses_exactly_what_verify_refuses`。round 2 编辑后已重跑，结论与 round 1 一致（断言位仍 `tests/package.rs:660:46`）。

**红（删除 `validate_manifest(&manifest)?;` 后）**——命令：

```
cargo test -p sico-package --test package script_v1_build_refuses_exactly_what_verify_refuses -- --exact --nocapture
```

输出（摘录，完整输出见执行记录；断言 1 在 `tests/package.rs:660:46` 失败）：

```
running 1 test
thread 'script_v1_build_refuses_exactly_what_verify_refuses' panicked at crates\sico-package\tests\package.rs:660:46:
called `Result::unwrap_err()` on an `Ok` value: [83, 65, 80, 80, 13, 10, 26, 10, 1, 0, ... ]
test script_v1_build_refuses_exactly_what_verify_refuses ... FAILED
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 22 filtered out
error: test failed, to rerun pass `-p sico-package --test package`
```

退出码 `101`。`Ok` 值是以 `SAPP\r\n\x1a\n` 开头的 `.sapp` 归档；其内嵌 manifest JSON 可见 `"source_effects":["clock.read"],"capabilities":["clock.read"]`——**正是** `verify` 永远拒绝的那份 manifest。删除修复后构建"成功"，测试因此变红，证明该测试确实判别这条不变量（而非恒绿）。

**绿（恢复 `validate_manifest(&manifest)?;` 后）**——同命令：

```
running 1 test
test script_v1_build_refuses_exactly_what_verify_refuses ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 22 filtered out
```

退出码 `0`。

## 5. 诚实边界

- **不变量只覆盖 manifest 门（round 2 复审 P2 的修正）**：`verify` 还跑 `provenance::verify_provenance_in_package`（`lib.rs:640`），两个 builder 都不跑，因此一个**带 provenance manifest** 的包仍能在 `build_script_v1` 成功构建后被 `verify` 以 `PackageError::Manifest` 拒绝。反例本就存在且通过：`tests/provenance_install.rs:182-215`（`a_script_package_with_budget_below_the_memory_floor_is_refused`）。文档注释与本文档已把不变量限定到 manifest 门，避免误导。provenance 侧由 tower 另立 finding，**本 STEP 不做**。
- **未放宽 v1 能力闭包（明确 NOT-done）**：`storage.read` / `storage.write` / `network.connect` 等仍**不在** v1 manifest 链（STEP-0731 范围），因此导入 `http@0.2.0` / `fs-read` / `fs-write` 的 v1 包仍被 `UnknownCapability` 拒绝——现在在**构建门**拒绝，而非等到 `verify`。把它们纳入 v1 链是 owner 门控的契约变更，**仍待 owner 裁决**，本 STEP 不做。
- **`sico-app` CLI 的 `pack --script` 行为变化**：此前能"构建"出不可验证的 `.sapp` 的输入，现在在构建处以类型化错误（`sico-app: cannot build package: capability is unknown: ...`）失败关闭。这是本 STEP 的目的（fail-fast），不是回归。
- **`cargo fmt --check`（全 workspace）非零**：`crates/sico-process-provider/**` 存在 rustfmt 差异（`git diff` 确认该 crate 本轮**未修改**，差异来自 base 树既有代码与当前 rustfmt 版本的排版差异），**非本 STEP 引入，不在范围**；`cargo fmt -p sico-package -- --check` 对本 crate 干净。
- **`runner/sico-runner` 独立 workspace 未重跑**：其唯一的 `build_script_v1` 调用点（`provenance_runtime.rs:367`）组件为手写 core 模块、无组件导入 ⇒ 派生空能力集，必过新门（与 `memory_ceiling` 的组件同类）；该 workspace 为独立 Cargo workspace，重跑成本高且不在任务 4 的 caller 清单内。
- **未跑**：全 workspace 套件与 `tools/verify.ps1`（其 repoRoot 硬编码主 checkout，会测错树；由 tower 在合并后于 dev 上跑）。

## 6. 复审（round 2）回应

- **P2（doc overclaim）修正**：`build_script_v1` 的文档注释（`lib.rs:441-443`）原写 "can never return a `.sapp` that `verify` would refuse"，现已被限定为 manifest 门，并点名 `provenance::verify_provenance_in_package`（`lib.rs:640`）不在任何 builder 的覆盖内。行为零改动（仅注释）。
- **测试质量 nit 修正**：删除手写盖章副本 `v1_manifest`，改为 `in_chain_manifest`——基线 manifest 取自 `build_script_v1` 真实发射的无导入包，只替换 `capabilities`/`source_effects` 与组件摘要（`sha256_hex`）；盖章漂移不会再让断言拿漂移副本比较错误值。
- **证据行号刷新**：`lib.rs:514`（build 侧 `validate_manifest` 调用）、`lib.rs:883`（`validate_manifest` 定义）、`lib.rs:933`（v1 能力链分支）、`lib.rs:584`（`verify` 的 canonical-JSON 检查）、`lib.rs:640`（provenance 门）。
- **文案 nit 修正**：§2 的 "既有 22 条" → "其余 21 条"（`script_v1_chain_still_refuses_a_network_capability` 在本轮被改写）。
- **重跑（本轮编辑后）**：判别测试与 revert-red 各重跑一次（红 exit 101 / 绿 exit 0，同一断言位 `tests/package.rs:660:46`，见 §4）；`cargo test -p sico-package` 复绿 **63 passed / 0 failed**；`cargo fmt -p sico-package -- --check` exit 0。三套 caller 套件本轮**未重跑**——本轮只改注释、测试内部与证据文件，未动 `sico-package` 公共 API 或构建行为，不影响它们。

## 7. 收口数据

- 变更文件：`crates/sico-package/src/lib.rs`、`crates/sico-package/tests/package.rs`、`docs/evidence/m27/step-0733-v1-build-manifest-validation.md`（本文档）。
- 分支：`feat/sapp-v1-build-validate-build-script-v1-m`（worktree `wt-32`），未 push、未合并。
- 残留阻塞：无（v1 闭包放宽待 owner 裁决，为后续 STEP，非本任务阻塞）。
