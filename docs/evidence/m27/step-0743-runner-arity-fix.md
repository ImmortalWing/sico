# STEP-0743 — 证据：runner 测试对 `wrap_script_component` 的 arity 断裂修复（E0061）

日期：2026-12-17。任务：M66（worktree `wt-66`，分支 `feat/runner-arity-fix-repair-the-two-runner-t`，base `dev`）。
背景：`dev` 上 runner workspace 测试目标编译失败（E0061）而无人察觉；M63 的 worker 自查时发现，
tower 静态确认 `runner/sico-runner/tests/provider_crash_isolation.rs:253` 与
`runner/sico-runner/tests/provenance_runtime.rs:172` 以 9 参数调用 `wrap_script_component`，而
`crates/sico-codegen-wasm/src/canonical.rs:1871` 现声明 10 参数——M40 的 STEP-0741 时钟工作
（commit `c594ff8`）新增了 `env: bool` 参数。

---

## 1. 断裂根因与成因 commit

- **签名**：`wrap_script_component(core, fs, streams, http, http2, picker, ui, env, user_imports, heap_base)`
  （`canonical.rs:1871-1884`）。STEP-0741（RFC-0062 §Clock contract）在 `ui` 与 `user_imports` 之间
  插入 `env: bool`（`canonical.rs:1879-1881`，注释注明"程序调用 `sico.env.*` 时钟 intrinsic"）。
- **成因 commit**：`c594ff8`（M40，`feat(m27): S1 env clock intrinsics`，2026-12-16）。
- **未同步的调用点**：三个 runner 集成测试以 9 参数调用（漏掉 `env`），编译器报
  `E0061: this function takes 10 arguments but 9 arguments were supplied / argument #8 of type bool is missing`：
  - `runner/sico-runner/tests/provider_crash_isolation.rs:253`（本片范围）
  - `runner/sico-runner/tests/provenance_runtime.rs:172`（本片范围）
  - `runner/sico-runner/tests/runner.rs:2049`（**不在本片范围**，见 §5）

## 2. 修复（逐文件，file:line）

两处本片调用点在 `false, false, false, false, &[], 0` 序列的第四个 `false`（即 `ui` 参数）之后、
`&[]` 之前插入 `env` 参数：

```rust
        false,
        false,
        // env (STEP-0741 clock intrinsics): this guest calls none.
        false,
        &[],
        0,
```

- `runner/sico-runner/tests/provider_crash_isolation.rs:260-261`
- `runner/sico-runner/tests/provenance_runtime.rs:180-181`

取值依据（未猜测）：两处均为**手工构造的最小 guest**（`fn grow_past_one_mib()` /
`fn minimal_guest()`），不调用任何 `sico.env.*` 时钟 intrinsic，也不声明任何用户 import——故
`env = false` 是诚实表达。生产调用方 `crates/sico-codegen-wasm/src/script_emit.rs:465-476` 传的是
emitter 实际扫描到的 `env` 值；手写 guest 无该 intrinsic，对应 `false`。每个 `false` 参数上方已带
简短注释说明其语义（本次新增 `env` 一档），避免同类 arity 断裂再发。

## 3. 测试命令与计数（MSVC 1.100.0，worktree 独立 workspace）

| 运行 | 命令 | 结果 |
|---|---|---|
| A（基线，修复前） | `cargo check --locked --offline --all-targets`（`runner/sico-runner`） | **EXIT 101**：`E0061` @ `tests\provider_crash_isolation.rs:253:5`，`could not compile sico-runner (test "provider_crash_isolation")` |
| B（两处本片点修复后） | 同命令 | **EXIT 101**：`E0061` @ `tests\runner.rs:2049:5`（本片两文件已编译通过，仅剩越界第三点） |
| C（两处本片点测试） | `cargo test --locked --offline --test provider_crash_isolation --test provenance_runtime` | **EXIT 0**：`provenance_runtime` 6 passed / 0 failed；`provider_crash_isolation` 4 passed / 0 failed |
| D（修复回退，全量） | 同 A 命令（stash 回退两文件） | **EXIT 101**：三处 `E0061`——`provider_crash_isolation.rs:253`、`provenance_runtime.rs:172`、`runner.rs:2049` |
| E（根 workspace） | `cargo check --locked --offline --workspace --all-targets --all-features`（根） | **EXIT 0**：无其它红 |

- A/D 证明"修复前/回退后同一命令以 E0061 失败"；B 证明两处本片点修复后通过、剩余红仅为越界第三点；
  C 证明两处本片测试二进制全绿。
- 注意 A 的 cargo 在首个失败目标处中止（`build failed, waiting for other jobs to finish`），故基线
  运行只浮出 `provider_crash_isolation` 一处；D 用全量输出证明回退后三处全红。

## 4. CI 覆盖缺口（本片发现）

- `.github/workflows/linux-build.yml`（dev/main push 门）只跑 `cargo check --locked --workspace`
  （libs+bins），**无 `--all-targets`**，不编译 runner 测试目标。其注释（:12-16）明说
  `--all-targets` 因"test-code-only compile break"（`ui_click_routing` 需 `WindowedUiBackend: Debug`，
  非 Windows 后端变体不实现 `Debug`）被**刻意排除**——即 gate 作者已知测试目标未被覆盖。
- `.github/workflows/m22-w1-ci.yml`（`windows-gnu` job）跑 `tools/run-ci.ps1`，其中
  `clippy (runner)`（`--all-targets`）与 `test (runner core)` / `test (runner suite)`（`cargo test`）
  **确实编译 runner 测试目标**；但其 push 触发器是 `codex/m22-w2` 分支，**`dev` 不在 push 集**，
  故 `dev` 上的 runner 测试目标断裂不被任何工作流捕获。
- **结论：没有任何 CI 工作流在 `dev`/`main` 上编译 runner 测试目标**，这正是本断裂静默合入的机制。

## 5. 诚实性：仍红的越界第三点（不在本片文件范围）

`runner/sico-runner/tests/runner.rs:2049` 以相同 9 参数调用 `wrap_script_component`，同样 `E0061`。
该文件不在本片范围（本片范围仅两测试文件 + `docs/evidence/m27/step-0743-*`），且 `runner/sico-runner/tests/**`
属 M62 的共享范围（任务依赖链 M62 → M66），故**未改动、未擅自越界**。已作为 finding 上报并请 tower 裁定
归属（扩展 M66 范围或交 M62）。因此：

- **`cargo check --all-targets`（runner）在仅本片修复后仍为红**（`runner.rs:2049`）。
- **`tools/verify.ps1 -Scope runner`（`cargo test` 于 runner workspace，会编译全部测试目标）在仅本片
  修复后仍不能通过**，直到 `runner.rs:2049`（及 Linux 上 `ui_click_routing` 的 `Debug` 约束）落地。

本片交付为**范围内两处修复 + 证据**；"`-Scope runner` 全绿"依赖越界第三点的独立排期。

## 6. 相关调用点全量清点（grep `wrap_script_component`）

- `crates/sico-codegen-wasm/src/script_emit.rs:465`——生产唯一调用方，传真实 `env`，**正常**。
- `runner/sico-runner/tests/runner.rs:2049`——**越界第三点，仍 9 参数，红**。
- `runner/sico-runner/tests/provider_crash_isolation.rs:253`、`provenance_runtime.rs:172`——**本片已修复**。
- `selfhost/codegen.sico:69`——仅注释提及，非调用点。
- `docs/**`——仅文档提及。
