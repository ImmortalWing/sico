# STEP-0741 — 证据：env@1.2.0 S1 时钟片（now-monotonic-ms / elapsed-ms）从编译源可达

日期：2026-12-16。任务：M40（worktree `wt-40`，分支 `feat/env-s1-clock-intrinsics-make-sico-env-no`，base `dev`）。
实现 `docs/reports/m27-host-reachability-audit.md` §4 S1（:187-192）——RFC-0062 §Clock contract
（`wit/script-env-v0/env.wit:86-100`）的时钟对。**只做时钟对**：S2 list-keys / S3 get / S4 platform
不启动，三个函数保持类型化拒绝（绝不静默不导入，绝不用文本别名）。

> **继承范围漂移说明（r3）**：`env.wit:86-99` 的范围继承自任务上下文与审计 §4 S1（`:189`），
> 而 `now-monotonic-ms` 实际在 `:92`、`elapsed-ms` 在 `:100`，故扩展为 `:86-100`。审计 `:189`
> 引用的 `env.wit:86-99` 同样短一行——**审计不在本片文件范围内，未改动**；其独立修正应另行排期
> （本片仅在本证据文档中校正并记录，链条单独修复）。

**塔台裁定背景**（STEP-0739 §1）：`env.get` 原生绑定为 `Result[Option[Text], EnvError]`；
扁平化为 `Text`（`""`-as-`none`）被拒绝（语义漂移）。本片无参、无 option、无 record，无需形状门。

---

## 1. 改动（逐文件，file:line）

### `crates/sico-semantics/src/checker.rs`

- **infer_stdlib_call（arm @3372-3375）**：`sico.env.now_monotonic_ms`（@3374）/ `sico.env.elapsed_ms`
  （@3375）并入 `([], named("U64"))` 臂。与既存 `sico.arena.enter_scratch`/`exit_scratch` 臂同体
  （clippy `match_same_arms` 合并，各自注释保留）。**未实现**的 `get`/`list_keys`/`platform` 不入表 →
  回落 `E2031 UNRESOLVED_CALL_TARGET`（@2794-2801，`push_diagnostic` 调用）类型化拒绝。
- **`#[cfg(test)] mod tests`（@3887-3925）**：`env_clock_pair_types_as_u64`（@3899，两函数 → `U64`）、
  `unimplemented_env_functions_stay_typed_refusals`（@3915，get/list_keys/platform/bogus → `None`）。

### `crates/sico-ir/src/lib.rs`

- **intrinsic_signature（arm @1544-1547）**：同两名字并入 `([], Type::U64)` 臂（与 arena 臂合并，
  clippy 同因）。未实现三函数保持 `None` → 类型化拒绝（lowering 无静默非导入）。
- **`#[cfg(test)] mod env_clock_tests`（@2186-2222）**：`env_clock_pair_signature_is_u64`（@2193）、
  `unimplemented_env_functions_stay_typed_refusals`（@2208）。

### `crates/sico-codegen-wasm/src/canonical.rs`

- `ENV_INTERFACE = "sico:script/env@1.2.0"`（@175）。
- `ENV_IMPORTS`（@523-536）：两个 `StreamImport`，wire `now-monotonic-ms`/`elapsed-ms`，
  `core_params: &[]`、`core_results: &[Flat::I64]` —— canonical ABI 对单平坦 `u64` 结果**直接返回**
  （`() -> i64`，无 caller-allocated return area；与 picker/http2 的 retptr 形态不同，后者结果非平坦）。
- `env_instance()`（@1714-1725）：`now-monotonic-ms`/`elapsed-ms` 两个 `func() -> u64` 导出，
  索引空间 0/1。镜像 `runner/sico-runner/tests/env_corpus.rs:456 env_instance_type()` 的宽度子类型模式，
  但只含时钟两函数（`env-error`/`option`/`platform-tag` 属 S2/S3/S4，不在此片）。
- `wrap_script_component` 参数 `env: bool`（@1881）；import 分支（@1940-1943，`if env` 块）；
  transport 条件含 `env`（@1965）；lower wiring（@2082-2101，`lower_func` 逐 `ENV_IMPORTS`）。
- **`#[cfg(test)] mod tests` 追加**：`env_clock_source_produces_env_import_that_validates`（@2311）
  与 `env_clock_wire_names_match_the_wit_and_host_registration`（@2464）。

### `crates/sico-codegen-wasm/src/script_emit.rs`

- `ScriptEmit` 字段 `env: bool` / `env_indices`（@73/@75）；局部 `let mut env = false`（@120）。
- 扫描臂（@158）：`sico.env.now_monotonic_ms` | `sico.env.elapsed_ms` → `env = true`。
- `import_count`（build_script @302-324 与 build_script_core @523-552）：首项含 `env`、
  追加 `ENV_IMPORTS.len() * u32::from(env)`（@321-323 / @544-547；transport realloc 由首项覆盖，不再加 1）。
- `env_indices` 分配（@389-397）；`ScriptEmit` 构造（@452-453）；`wrap_script_component` 传 `env`（@473）。
- import type 声明（@653-674，**core_results 也映射**——初版误写 `[]` 被 validator 捕获后修正）
  与 import section（@1058-1067）。
- transport 相关 5 处条件均含 `emit.env`（@530、@559、@791、@873、@902）——初版漏 3 处导致
  "exported function index out of bounds" 后补齐。
- `emit_env_clock_call`（@3712-3739）：`Call(import)`（@3736）+ `LocalSet(result)`（@3737），无 alloc/retptr。
  分派臂（@4424-4428）。

## 2. 测试命令与计数（MSVC 1.100.0，worktree 独立 workspace）

```
cargo clippy -p sico-codegen-wasm -p sico-semantics -p sico-ir --all-targets -- -D warnings   # 通过，0 告警
cargo fmt -p sico-codegen-wasm -p sico-semantics -p sico-ir -- --check                        # 通过
cargo test -p sico-ir --all-targets        # 55 passed, 0 failed
cargo test -p sico-semantics --all-targets # 24 passed, 0 failed
cargo test -p sico-codegen-wasm --all-targets # 26 passed, 1 ignored(既有), 0 failed
```

合计 **105 passed / 1 ignored（既有）/ 0 failed**。新增测试：

- `checker::tests::env_clock_pair_types_as_u64`、`checker::tests::unimplemented_env_functions_stay_typed_refusals`
- `env_clock_tests::env_clock_pair_signature_is_u64`、`env_clock_tests::unimplemented_env_functions_stay_typed_refusals`
- `canonical::tests::env_clock_source_produces_env_import_that_validates`、
  `canonical::tests::env_clock_wire_names_match_the_wit_and_host_registration`

退出测试核心断言（`env_clock_source_produces_env_import_that_validates`）：构造调两时钟 intrinsic 的
Script IR → `compile_script_program` → 组件通过真实 `wasmparser::Validator`，且**恰好** import
`sico:script/env@1.2.0`（无其它 `sico:script/env*`）。`env_clock_wire_names_*` 断言 wire 名
`now-monotonic-ms`/`elapsed-ms` 与 `env_host.rs:407`+ 的 `link_env` 注册名一致（guest 调达 host 的结构保证）。

## 3. Revert-red 表（每层一证；记录精确失败）

| 移除的 arm | 覆盖测试 | 结果（精确失败） | 恢复后 |
|---|---|---|---|
| checker `sico.env.*` arm | `env_clock_pair_types_as_u64` | `assertion left == right failed` `left: Some(Named("U64"))` `right: None` | ✅ green |
| sico-ir `sico.env.*` arm | `env_clock_pair_signature_is_u64` | `assertion left == right failed` `left: None` `right: Some(([], U64))` | ✅ green |
| script_emit 扫描臂 | `env_clock_source_produces_env_import_that_validates` | `Unsupported { function: "run", feature: "env clock import layout" }`（类型化拒绝，非静默） | ✅ green |
| script_emit 分派臂 | `env_clock_source_produces_env_import_that_validates` | `Unsupported { function: "run", feature: "stdlib intrinsic" }`（类型化拒绝） | ✅ green |

恢复后全量复跑：codegen `env_clock` 2 passed、semantics `env_clock` 1 passed、ir `env_clock` 2 passed；
三 crate `--all-targets` 105 passed / 0 failed。

> 说明：checker/IR 层的 revert-red 由对应 crate 的单测证明（codegen 退出测试直接构造 IR，不经过前端
> 签名表，故不覆盖 checker/IR 臂）；完整 compiled-from-source 端到端（S6 风格，`runner/sico-runner` +
> `tests/end-to-end/script-env.sico`）属 S6 片，不在本片文件范围内（见 §5）。

## 4. 诚实性：未实现函数保持类型化拒绝

`get`/`list_keys`/`platform` 与未知名 `sico.env.bogus`：
- checker `infer_stdlib_call` 返回 `None` → `E2031 UNRESOLVED_CALL_TARGET`（@2794-2801，稳定诊断码）。
- sico-ir `intrinsic_signature` 返回 `None` → lowering 拒绝。
- 两者均非静默非导入、非文本别名。`env_clock_wire_names_*` 之外的任何 `sico.env.*` 扫描臂不存在，
  故 codegen 不会为它们生成 import。

## 5. 仍不可达 / 后续片（如实陈述）

- **S2 `list_keys`**（`List[Text]`）、**S3 `get`**（`Result[Option[Text], EnvError]`）、
  **S4 `platform`**（os/arch 记录）——本片不启动，保持类型化拒绝。
- **S6 compiled-from-source e2e**（`tests/end-to-end/script-env.sico` + `runner/sico-runner/tests/env_source.rs`，
  含 `elapsed-ms` 首调 0、单调不回退断言）——需要 runner workspace 与 end-to-end 夹具，属 S6 片，
  超出本片文件范围。本片以 codegen 结构断言（import `env@1.2.0` + wire 名与 `link_env` 一致）闭环
  "guest 调达 host" 的可达性主张。
- **S5 能力臂 + S7 后端拒绝语料/支持矩阵**——S5 已有零改动（`crates/sico-package/src/lib.rs:856-857` 臂已落地）；
  S7 语料测试在 S1-S4 落地时同步（审计 §S7），本片未新增拒绝语料测试（`sico.env.*` 未知名拒绝
  已由 checker/IR 单测覆盖）。

## 6. stdlib 支持表面记录（"find or say none"）

**结论：没有在我文件范围内、记录 `sico.env.*` 的 check/build/run 支持矩阵的文件。** 最近似者：

- `docs/rfc/RFC-0062-script-env-v1.md` §"Implementation status"（append-only，2026-12-16 追加）——
  **唯一**逐函数记录源绑定形态与切片序的文件；其行 `Current status: no function of this interface
  has a source binding today.` 在 S1 落地后**已过时**（时钟对已有源绑定）。该文件不在本片文件范围内，
  其更新属文档一致性更新（STEP-0739 裁定项 3：非合同变更，不需 owner 门），**已作为后续项上报**；
  该后续项于 2026-12-17 由 M61 落地（`RFC-0062` §Implementation status 追加状态注释：时钟对可达，
  其余三函数保持 E2031 类型化拒绝）。
- `docs/reports/m27-host-reachability-audit.md` §4 S1——工作订单（点审计报告，非支持矩阵）。
- `docs/reports/script-standard-library-v0.md`——Script stdlib v0 历史报告；枚举 bytes/list/text 等，
  **不含 env 域**（先于 M27 env）。
- `docs/reports/m22-support-surface-t1/t2-*`——M22 自举 T1/T2 单 intrinsic 支持面，与 script 域无关。

机器可读的权威表面是 intrinsic 表本身（`checker.rs` + `sico-ir/lib.rs`），本片已更新。
