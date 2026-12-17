# STEP-0743 — 证据：runner 测试对 `wrap_script_component` 的 arity 断裂修复（E0061）

日期：2026-12-17。任务：M66（worktree `wt-66`，分支 `feat/runner-arity-fix-repair-the-two-runner-t`，base `dev`）。
背景：`dev` 上 runner workspace 测试目标编译失败（E0061）而无人察觉；M63 的 worker 自查时发现，
tower 静态确认 `runner/sico-runner/tests/provider_crash_isolation.rs:253` 与
`runner/sico-runner/tests/provenance_runtime.rs:172` 以 9 参数调用 `wrap_script_component`，而
`crates/sico-codegen-wasm/src/canonical.rs:1871` 现声明 10 参数——M40 的 STEP-0741 时钟工作
（commit `c594ff8`）新增了 `env: bool` 参数。

> **范围裁定（tower，r1）**：M66 初版范围仅两测试文件 + `docs/evidence/m27/step-0743-*`；现场排查发现
> **第三个同形调用点** `runner/sico-runner/tests/runner.rs:2049`（属 M62 的 `runner/sico-runner/tests/**`
> 范围）。tower 澄清后裁定**方案 (a)：扩展 M66 范围包含 `runner.rs`**，理由——任务目标是让 runner
> workspace 可编译，留下三处之一仍红会把 `--all-targets` 与 `-Scope runner` 的红传给下一人。

---

## 1. 断裂根因与成因 commit

- **签名**：`wrap_script_component(core, fs, streams, http, http2, picker, ui, env, user_imports, heap_base)`
  （`canonical.rs:1871-1884`）。STEP-0741（RFC-0062 §Clock contract）在 `ui` 与 `user_imports` 之间
  插入 `env: bool`（`canonical.rs:1879-1881`，注释注明"程序调用 `sico.env.*` 时钟 intrinsic"）。
- **成因 commit**：`c594ff8`（M40，`feat(m27): S1 env clock intrinsics`，2026-12-16）。
- **未同步的调用点（全部三处，均已修复）**：
  - `runner/sico-runner/tests/provider_crash_isolation.rs:253`
  - `runner/sico-runner/tests/provenance_runtime.rs:172`
  - `runner/sico-runner/tests/runner.rs:2049`
  编译器报 `E0061: this function takes 10 arguments but 9 arguments were supplied /
  argument #8 of type bool is missing`。

## 2. 修复（逐文件，file:line）

三处调用点在 `false, false, false, false, &[], 0` 序列的第四个 `false`（即 `ui` 参数）之后、
`&[]` 之前插入 `env` 参数：

```rust
        false,
        false,
        // env (STEP-0741 clock intrinsics): this guest calls none.
        false,
        &[],
        0,
```

- `runner/sico-runner/tests/provider_crash_isolation.rs:260-261`（`fn grow_past_one_mib()`）
- `runner/sico-runner/tests/provenance_runtime.rs:180-181`（`fn minimal_guest()`）
- `runner/sico-runner/tests/runner.rs:2056-2057`（`fn malformed_component()`）

取值依据（未猜测）：三处均为**手工构造的最小 guest**，不调用任何 `sico.env.*` 时钟 intrinsic，
也不声明任何用户 import——故 `env = false` 是诚实表达。生产调用方
`crates/sico-codegen-wasm/src/script_emit.rs:465-476` 传的是 emitter 实际扫描到的 `env` 值；手写
guest 无该 intrinsic，对应 `false`。每个 `false` 参数上方已带简短注释说明其语义（本次新增 `env`
一档），避免同类 arity 断裂再发。

## 3. 测试命令与计数（MSVC 1.100.0，worktree 独立 workspace）

| 运行 | 命令 | 结果 |
|---|---|---|
| A（基线，修复前） | `cargo check --locked --offline --all-targets`（`runner/sico-runner`） | **EXIT 101**：`E0061` @ `tests\provider_crash_isolation.rs:253:5` |
| B（两处本片点修复后，runner.rs 未修） | 同命令 | **EXIT 101**：`E0061` @ `tests\runner.rs:2049:5` |
| C（两处本片点测试） | `cargo test --locked --offline --test provider_crash_isolation --test provenance_runtime` | **EXIT 0**：`provenance_runtime` 6/0；`provider_crash_isolation` 4/0 |
| D（两处本片点回退，全量） | 同 A 命令（stash 回退两文件） | **EXIT 101**：三处 `E0061`——`provider_crash_isolation.rs:253`、`provenance_runtime.rs:172`、`runner.rs:2049` |
| E（根 workspace） | `cargo check --locked --offline --workspace --all-targets --all-features`（根） | **EXIT 0**：无其它红 |
| F（三处全部修复后） | 同 A 命令 | **EXIT 0**：`Finished dev profile` |
| G（runner.rs 单点回退） | 同 A 命令（stash 回退 runner.rs 一处） | **EXIT 101**：`E0061` @ `tests\runner.rs:2049:5`（单点回退即复红） |
| H（runner 全量测试套件，串行） | `cargo test --locked --offline --no-fail-fast -- --test-threads=1` | 见 §4 |
| I（fixture 构建后重跑受影响目标） | `cargo build -p sico-process-provider --bins`（根）后 `cargo test --locked --offline --lib --test process_corpus --test process_abi_proof -- --test-threads=1` | **EXIT 0**：lib 60/0、`process_abi_proof` 7/0、`process_corpus` 24/0 |

- A/D/G 证明"修复前/任一单点回退后同一命令以 E0061 失败"；F 证明三处修复后 `--all-targets` 全绿；
  C 证明两处本片测试二进制全绿；E 证明根 workspace 无其它红。

## 4. 全量测试套件（H）结果与失败归因

`cargo test --no-fail-fast -- --test-threads=1` 串行运行，在 45 个测试目标后于自举（selfhost）
字节精确目标处中止（单测耗时分钟级，M22 轨，与 M66 无关）。已完成目标中 **3 个目标 14 个测试失败**，
全部为同一原因，且**均不在本片改动文件内**：

- `process_host::tests::spawn_without_stdin_closes_the_write_end_and_exits_zero`（lib，1 fail）
- `tests/process_abi_proof.rs`：6 个测试（`abi_path_never_leaks_*`、`abi_refusal_*`、`granted_alias_*`、`granted_env_*`）
- `tests/process_corpus.rs`：7 个测试（`capture_overflow_*`、`empty_stdin_*`、`env_leak_*`、
  `grandchild_*`、`large_stdin_*`、`literal_argv_*`、`stdin_write_*`）

**归因**：全部 panic 于 `fixture {name} not built; run cargo build -p sico-process-provider --bins
first`（`process_corpus.rs:58`、`process_abi_proof.rs:937`、`process_host.rs:1432`）——`process_helper.exe`
与 `argv_probe.exe` 夹具二进制未构建（worktree 根 `target/debug/` 无此二文件）。这是测试自身声明的
**前置条件**，非缺陷、非本片引入。CI 经 `run-ci.ps1` 的 `test (workspace)`（根 workspace
`--all-targets`，构建夹具）先于 `test (runner suite)` 运行，故 CI 不触发；直接对 runner workspace
单独 `cargo test` 时需先构建夹具。**I 运行证明**：构建夹具后上述三目标全绿（lib 60/0、
`process_abi_proof` 7/0、`process_corpus` 24/0），14 项失败全部消解。

**未观察到的尾部**：selfhost_* / m22_* 等自举目标在 H 中被慢速字节精确测试阻塞，未运行至末尾；
它们不调用 `wrap_script_component`，与 M66 无关（属 M22 轨）。故本片**不声称** `cargo test
--all-targets` 全绿；仅声称：本片改动目标全绿、观察到的失败全部归因并消解、`--all-targets` 编译检查
全绿（F）。

## 5. 相关调用点全量清点（grep `wrap_script_component`，全仓）

- `crates/sico-codegen-wasm/src/script_emit.rs:465`——生产唯一调用方，传真实 `env`，**正常**。
- `runner/sico-runner/tests/provider_crash_isolation.rs:253`、`provenance_runtime.rs:172`、
  `runner.rs:2049`——**三处均已修复**（`--all-targets` 全绿，见 F）。
- `selfhost/codegen.sico:69`——仅注释提及，非调用点。
- `docs/**`——仅文档提及。
- **无第四个调用点**（全仓 `grep -rn wrap_script_component` 仅上述源文件命中；其余命中均为
  `target/` 构建产物或文档）。

## 6. CI 覆盖缺口（本片发现）

- `.github/workflows/linux-build.yml`（dev/main push 门）只跑 `cargo check --locked --workspace`
  （libs+bins），**无 `--all-targets`**，不编译 runner 测试目标。其注释（:12-16）明说
  `--all-targets` 因"test-code-only compile break"（`ui_click_routing` 需 `WindowedUiBackend: Debug`，
  非 Windows 后端变体不实现 `Debug`）被**刻意排除**——即 gate 作者已知测试目标未被覆盖。
- `.github/workflows/m22-w1-ci.yml`（`windows-gnu` job）跑 `tools/run-ci.ps1`，其中
  `clippy (runner)`（`--all-targets`）与 `test (runner core)` / `test (runner suite)`（`cargo test`）
  **确实编译 runner 测试目标**；但其 push 触发器是 `codex/m22-w2` 分支，**`dev` 不在 push 集**，
  故 `dev` 上的 runner 测试目标断裂不被任何工作流捕获。
- **结论：没有任何 CI 工作流在 `dev`/`main` 上编译 runner 测试目标**，这正是本断裂静默合入的机制。
- 相关既有红：runner workspace 的 `--all-targets` 在 Linux 上还因 `ui_click_routing` 的
  `WindowedUiBackend: Debug` 约束而红（gate 注释已记载）；该问题与本片无关，不在本片范围。

## 7. `-Scope runner` 与 `--all-targets` 状态（如实陈述）

- **`cargo check --locked --offline --all-targets`（runner workspace）：EXIT 0**（F）。
- **`tools/verify.ps1 -Scope runner`**：在无显示/无夹具的本机直接跑会有两类已知噪音——
  (1) `run-ci.ps1:81-107` 记载该套件 RSS/句柄预算断言按**进程级**测量，默认并行线程下测得确定性
  83 MB 假增长，CI 因此强制 `--test-threads=1`；`-Scope runner` 未传该参数，用默认并行。
  (2) 需先构建 process-provider 夹具（见 §4），否则 14 项夹具前置失败。
  故本片**不声称** `-Scope runner` 在本机为绿；改用与 CI 一致的串行调用（H/I）验证，并如实报告。
- **根 workspace `cargo check --workspace --all-targets --all-features`：EXIT 0**（E）。
