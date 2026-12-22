# M27 execution plan: Harness-AI script and orchestration profile

> - status: `planned` (registered 2026-12-14 per owner directive: "做计划写入里程碑，让它成为harness-ai第一语言选择")
> - scope: core language/runtime/host capability track (not an external `PRJ-xxxx` app; does **not** block M25 v1.0 release gate)
> - step reservation: **no STEP numbers reserved** (allocated only when entry gates and accepted RFC/ADR contracts are satisfied)
> - evidence discipline: every capability claim must be backed by real `sico` + `sico-runner` execution on named platforms; `contract-verified` is never equated with runtime support, and live-model benchmarks remain owner-credential-gated

---

## 1. Mission and target positioning

Make Sico the **first-choice language for AI-authored and AI-operated harnesses** (build/test orchestration, repository static auditing, deterministic data/log pipelines, tool plugins, and bounded agent execution loops), replacing ad-hoc PowerShell (`.ps1`), Python (`.py`), and Node.js (`.mjs`) glue scripts where safety, determinism, and low AI repair cost matter.

Sico already outperforms general scripting languages on **default-deny authority**, **fuel/timeout/memory ceilings**, **typed exit-code mapping**, and **structured JSON diagnostics** (M8–M12). What prevents Sico from replacing `.ps1`/`.py`/`.mjs` in real harnesses today is a concrete, bounded set of missing host capabilities and script-ergonomics primitives:

1. **Directory and filesystem traversal** (`fs-read`/`fs-write` currently support single-file `read`/`exists`/`write` with an 8 MiB cap only).
2. **Scoped, shell-free subprocess orchestration** (no `process` host interface to run `cargo`, `git`, `wasmtime`, or test binaries with captured outputs and exit codes).
3. **Explicit environment-variable / clock / working-directory contracts** (no scoped read/pass-through for toolchains such as `RUSTUP_TOOLCHAIN` or `SOURCE_DATE_EPOCH`).
4. **Harness standard-library ergonomics** (structured JSON query/emit, path/glob utilities, linear-time regex subset, streaming large files, diff/digest helpers) and **low-friction single-command source execution**.

---

## 2. Entry gate

Implementation work in M27 may start only when the following entry conditions hold:

| # | Condition | Current status |
|---|---|---|
| 1 | M8/M9 Script Profile (`sico:script@0.1.0`, streams, `sico-runner`) GO | **satisfied** (STEP-0084 / STEP-0094) |
| 2 | M10/M11 observability, cancellation tree, and bounded structured concurrency GO | **satisfied** (STEP-0102 / STEP-0110) |
| 3 | M12 secure HTTP provider (`http@0.2.0`, opaque secrets, exact endpoint grants) GO | **satisfied** (STEP-0127) |
| 4 | M14/M21/M23 application-ready language & DX baseline GO | **satisfied** (STEP-0141 / STEP-0177 / STEP-0500) |
| 5 | M27 threat model ADR and per-interface WIT RFCs accepted by owner before corresponding implementation | **pending** (Phase H0) |
| 6 | Non-interference invariant: M27 does not delay or alter M25 v1.0 release gates (M23 + M24 native UI mechanism) | **active policy** |

Planning, threat-model drafting, and RFC authoring (Phase H0) may proceed in parallel with M24/M25 without blocking v1.0 release.

---

## 3. Architectural boundaries and security invariants

All M27 deliverables must obey the repository layering rules (`tools/validate-module-boundaries.ps1`):

1. **Pure compiler core**: `sico-lexer`, `sico-parser`, `sico-semantics`, `sico-ir`, `sico-codegen-wasm`, and `sico-cli` must never depend on OS process spawning, filesystem traversal, or host policy crates. They only know versioned WIT imports, types, effects, and capabilities.
2. **Isolated host provider**: Process execution, directory traversal, and environment mediation live in `runner/sico-runner` (or a dedicated host provider crate) behind default-deny grants.
3. **No ambient shell escape hatch**: Subprocess execution **forbids** implicit shell invocation (`cmd /c`, `powershell -Command`, `sh -c`). Every executable must be explicitly allowlisted (`--allow-exec <alias>=<canonical-path>` or digest-pinned binary), invoked via typed `argv: list<string>`, with an explicit `cwd` inside a granted root and an explicit allowlisted environment map.
4. **Bounded everything (fail-closed)**:
   - Directory walks enforce max entries, max depth, and symlink-escape rejection.
   - Subprocesses enforce wall-clock timeout, unified M10/M11 cancellation-token propagation, max stdout/stderr byte budgets, and process-group/job-object teardown (no orphan child processes on Windows or Linux).
   - Secrets remain host-owned opaque handles (extending M12 `HttpPolicy` / secret redaction) and never leak into guest memory, logs, or subprocess diagnostics.
5. **Stdlib narrows, never widens**: Harness standard-library helpers are pure Sico packages or thin typed wrappers over granted WIT capabilities; they can never mint authority.

---

## 4. Phased work breakdown

### Phase H0: Threat model ADR and WIT/stdlib RFC freeze

- **Deliverables**:
  - `ADR` — *Harness-AI Host Isolation, Process-Group Containment, and Default-Deny Policy*: threat model covering symlink escape, command injection, argument smuggling, environment/secret leakage, orphan processes, fork bombs, and ReDoS.
  - `RFC` — `sico:script/fs-dir@1`: scoped directory listing, `stat`, `mkdir-all`, `remove-file`, `rename`, bounded recursive walk, and streaming file open (reusing M9 `streams` to lift the 8 MiB single-buffer ceiling without unbounded guest RAM).
  - `RFC` — `sico:script/process@1`: allowlisted executable aliases, typed `argv`, scoped `cwd`, explicit `env` allowlist, bounded capture + streaming stdio, exit-status record, timeout, and cancellation-tree wiring.
  - `RFC` — `sico:script/env@1`: read-only access to explicitly allowlisted environment variables (`--allow-env KEY`), canonical host platform/arch tag (deterministic, no implicit locale/timezone leakage), and monotonic/explicit clock contract.
  - `RFC` — *Harness Standard Library Batch*: JSON parse/query/format, path normalization + glob matching, linear-time regex subset (NFA, guaranteed $O(n \cdot m)$), SHA-256/content digest, and line-diff / report-summary helpers.
- **Exit evidence**: All contracts reviewed and accepted; negative/limit+1 refusal matrices frozen before code.

### Phase H1: Scoped directory & streaming filesystem (`fs-dir@1`)

- **Deliverables**:
  - Host implementation in `runner/sico-runner` extending `FsGrants` with explicit read/write root checks, canonical path containment, symlink-escape refusal, and bounded entry/depth limits.
  - Streaming file read/write handles wired to M9 `streams` so large logs/artifacts (> 8 MiB) process under bounded RSS.
  - Compiler/WIT binding and guest-visible end-to-end tests (`fs_dir_authority`, `fs_dir_traversal`, `fs_dir_streaming`).
- **Exit evidence**: Positive + hostile corpus (path traversal `..`, symlink escape, `limit+1` entry count, denied write root, > 8 MiB streaming under bounded RSS) green on real runner.

### Phase H2: Allowlisted subprocess & environment mediation (`process@1`, `env@1`)

- **Deliverables**:
  - CLI/runner flags: `--allow-exec <alias>=<path>` (optional `--exec-sha256`), `--allow-env <KEY>`, `--max-child-procs <N>`, `--child-timeout-ms <MS>`.
  - Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and Unix process-group containment so cancelling or timing out a guest run cleanly terminates the entire child tree.
  - Structured observability events (M10) recording alias, argv count, exit code, wall time, and byte counts with mandatory secret redaction.
  - Negative/security corpus: ungranted executable refused, shell metacharacters treated strictly as literal argv bytes, ungranted `cwd` refused, ungranted `env` key absent, timeout/cancel kills nested child processes with zero leaked handles.
- **Exit evidence**: Real subprocess orchestration tests (invoking real host binaries such as `git`, `cargo`, and fixture helper binaries) passing with zero orphan processes and deterministic JSON diagnostics.

### Phase H3: Harness standard library and single-command AI DX

- **Deliverables**:
  - Versioned pure-Sico harness packages:
    - `sico/json`: typed parse, pointer/path lookup, canonical emit;
    - `sico/path-glob`: cross-platform normalized relative paths and deterministic glob matching;
    - `sico/regex-lite`: linear-time NFA regex subset with explicit complexity/state budget (typed refusal on unsupported backtracking constructs);
    - `sico/digest-diff`: SHA-256 verification and structured text diff/summary.
  - Ergonomic single-command execution: `sico run --profile harness <script.sico> [-- ARGS...]` with content-addressed compile cache (target warm rerun latency <= 50 ms — **superseded**, see the renegotiated two-part budget in gate 4 below: in-CLI `wall_ms` median <= 150 ms and process wall clock median <= 400 ms, both on a cache hit) and machine-readable `--json` execution summary for AI agents.
  - Compiler/LSP/MCP integration: `sico-mcp-server` exposes harness-profile check/run with explicit grant declarations so AI agents can author, check, dry-run, and execute harness scripts in one loop. **What actually ships (2026-12-22, STEP-0761, M103):** the two delivered MCP tools are `harness_check` — syntax + static semantics only, nothing executed, and a clean result does **not** imply the script is executable under the harness profile — and `harness_run`, which executes under the harness profile with explicit grants and returns `sico.run.summary.v0`, or, with `dry_run`, compiles under the harness profile (`sico build --profile script-v0`, which runs the script-profile ABI gate) and returns without executing anything. So "author, check, dry-run, and execute" is delivered as two tools — not four verbs: "author" is the agent writing the inline `source` (no disk handshake), "check" is `harness_check`, "dry-run" is `harness_run` with `dry_run`, and "execute" is `harness_run`. `harness_check` is **not** a harness-profile dry-run, and the dry-run is **not** a partial execution. The wording above is retained as the Phase H3 intent; this sentence records the delivered mapping.
- **Exit evidence**: Package consumer tests (zero compiler/runtime patches), ReDoS adversarial corpus rejected/bounded, warm-cache latency budget measured, MCP tool end-to-end test green.

### Phase H4: Repository dogfooding — real replacement of `tools/` scripts

Prove harness viability on **this repository's own scripts** (dual-run parity against existing `.py`/`.ps1` before any deprecation):

1. **Python static-audit replacement**: Port `tools/validate-selfhost-comment-discipline.py` (or equivalent multi-file static scanner) to Sico using `fs-dir@1`; verify exact parity on positive and injected-violation corpora.
2. **PowerShell doc-contract replacement**: Port `tools/validate-step-0124.ps1` and `tools/validate-v1-version-single-source.ps1` to Sico; verify exact parity including `-SelfTest` negative-mutation cases.
3. **PowerShell multi-tool orchestrator replacement**: Implement a Sico harness driver covering `tools/verify.ps1 -Scope docs` and `-Scope core` (orchestrating `cargo fmt`, `cargo clippy`, `cargo test`, `git diff --check`) via `process@1`; verify structured JSON report, exit-code mapping, and cancellation cleanup.

- **Exit evidence**: Side-by-side parity report (`internal-fixture` + `clean-room-consumer` evidence) recording identical verdicts, wall time, peak RSS, and zero shell-injection surface.

### Phase H5: Harness-AI comparative benchmark and exit audit

- **Deliverables**:
  - Offline, reproducible Harness-AI task suite (12–20 tasks across file-tree auditing, subprocess orchestration, log/JSON extraction, HTTP+JSON checks, and authority-boundary negative tasks) with deterministic graders.
  - Comparative evaluation protocol measuring Sico vs PowerShell vs Python on: first-pass compile/run rate, repair rounds, unauthorized-action block rate, and cross-run determinism.
  - Live-model evaluation (owner-credential-gated; offline grader + fixture runs delivered independently without fabricating model scores).
  - M27 exit audit report and updated support matrix (Windows x64 required; Linux x64 / macOS claimed only with native runner evidence).

---

## 5. Non-goals

M27 explicitly does **not** include:

- Unrestricted interactive shell execution (`cmd.exe`, `powershell.exe`, `/bin/sh` arbitrary command strings) or ambient full-filesystem / full-environment inheritance.
- Replacing heterogeneous cross-engine verification scripts whose purpose is specifically to test non-Wasmtime engines (e.g., `tools/validate-core-wasm-runtime.mjs` running on Node/V8).
- General-purpose data-science / ML ecosystems (NumPy/PyTorch equivalents) or full POSIX terminal/PTY emulation.
- Browser/DOM scripting replacement (covered by M15) or GUI automation (covered by M16/M24).
- Blocking or modifying M25 v1.0 release criteria.

---

## 6. Exit gates

M27 may be declared **GO** only when every gate below has recorded, reproducible evidence:

1. **Contract gate**: Threat model ADR and `fs-dir@1` / `process@1` / `env@1` / harness-stdlib RFCs accepted and frozen.
2. **Filesystem & streaming gate**: `fs-dir@1` positive + hostile security corpus (path escape, symlink escape, `limit+1`, > 8 MiB streaming RSS) passing on real `sico-runner`.
3. **Subprocess & containment gate**: `process@1` and `env@1` passing positive + hostile security corpus (ungranted binary, shell metacharacters as literal argv, secret non-leak, Windows Job Object / child-tree cleanup on timeout & cancel).
4. **Stdlib & DX gate** (three clauses): `sico/json`, `sico/path-glob`, `sico/regex-lite` (ReDoS-safe), `sico/digest-diff` published/consumed cleanly; `sico run --profile harness` warm-cache budget met; `sico-mcp-server` integration verified. **Status: CLOSED (2026-12-22, STEP-0761, M103)** — the three clauses are recorded individually as 4a/4b/4c below with one status each, and all three are now CLOSED with executable evidence. The earlier "gate 4 CLOSED" wording (2026-12-21 amendment, closed citing only clause (b)) is **superseded** by the gate-4 correction note at the end of this section; the correction note's "PARTIAL, 4a/4c OPEN" statement is in turn **superseded** by the dated closure line at the end of this section (2026-12-22), which closes the gate on all three clauses with executable evidence.
   - **4a. RFC-0063 packages published/consumed cleanly — Status: CLOSED (2026-12-22, STEP-0761, M103)**. STEP-0753 (M96) wired the four package sources (`packages/{json,path-glob,regex-lite,digest-diff}/*.sico`, source at `443dd98`) as consumers: `tests/end-to-end/sico-lock.json` (four `sico:source-lock:v0` entries, each sha256 = its `pkgs/*.sapp`), the committed `tests/end-to-end/pkgs/*.sapp` development-signed artifacts (deterministic rebuild == committed bytes), the end-to-end consumer script `tests/end-to-end/m27-stdlib-packages-consumer.sico` (a real consumer outside the package tests), and the runner consumer test `harness_stdlib_packages_consumer` (`four_rfc0063_packages_are_published_and_consumed_cleanly`: artifact freshness + lock integrity + consumability with `sico build` then `prepare_program_with_packages` link/instantiate + op matrix + refusal surface + ReDoS bound). The lockfile/manifest references, the outside-the-tests consumer, the STEP evidence, and the host-level verification are all now present. **Host-level verification (2026-12-22, M103):** `cargo test --manifest-path runner/sico-runner/Cargo.toml --test harness_stdlib_packages_consumer` on the MSVC runner toolchain passes (recorded in STEP-0761 §3, table A); the earlier "cannot build on this host without MinGW" objection is void because the package tests build under the MSVC runner workspace (GNU fails on `ring`, not on these package tests — see STEP-0753 §5). The MSVC-host evidence satisfies 4a: the 4a wording carries no toolchain requirement, the subject under test is a deterministic Wasm component, and the Windows GNU clean-host obligation belongs to gate 7 (tower decision 1, recorded verbatim in STEP-0761 §7).
   - **4b. Warm-cache budget — Status: CLOSED**. Met under the renegotiated measurable budget recorded in the note under this gate list and the amendment below; the original `<= 50 ms` target is **superseded** (see the amendment at the end of this section). The M90 decision stands, with its numbers.
   - **4c. MCP integration — Status: CLOSED (2026-12-22, STEP-0761, M103)**. STEP-0754 (M97) exposed `harness_check` and `harness_run` on `sico-mcp-server` with explicit grant declarations, default-deny grants (absent or empty `grants` → the same `harness_grant_missing` typed refusal, no execution), a compile-only dry-run shape (`dry_run`, `sico.mcp.harness_dry_run.response.v0`, compiled via `sico build --profile script-v0`, nothing executed), Windows reserved-device-name refusal, and bounded inputs/response. `crates/sico-mcp-server/src/lib.rs:34-41` `TOOL_NAMES` is now six tools: `inspect`/`validate_fix`/`plan_execution`/`summarize_execution`/`harness_check`/`harness_run`. Integration test `cargo test --manifest-path crates/sico-mcp-server/Cargo.toml --test harness_mcp` passes on this host (recorded in STEP-0761 §3, table B; the mission's `runner/sico-runner/Cargo.toml` manifest-path form of this command is corrected here because `harness_mcp` lives in the root workspace, not the runner workspace).
5. **Dogfood parity gate**: All three repository harness ports (Python scanner, PowerShell validator, PowerShell multi-step verifier) achieve 100% verdict parity with existing scripts, including negative/mutation self-tests. **Status: PARTIAL (2026-12-22, STEP-0763)** — the Python scanner (STEP-0746, `comment_discipline_parity.rs`) and the PowerShell doc-contract validators (STEP-0748, `doc_contract_parity.rs`) are merged and parity-tested; the PowerShell multi-step verifier (STEP-0763, driver `tests/end-to-end/m27-verify-orchestrator.sico`, `verify_orchestrator_parity.rs` 4/4) achieves verdict parity on `-Scope docs` **and now on `-Scope core`** plus typed timeout/launch-failure paths. Round 2 unblocked the core arm: `sico-runner` gained a typed, bounded run-budget knob `--timeout-ms` (default 10 s unchanged; ceiling `MAX_RUN_TIMEOUT_MS = 7_200_000` ms = 2 h with the reason documented in code — the longest legitimate step is `-Scope core` ≈ 19 min, so 2 h ≈ 6× headroom; `0`/negative/non-numeric/above-ceiling are refused typed at exit 121 with stable messages, never silently clamped; fuel and memory untouched; listed in `--help`), and the driver's child env allowlist now also forwards the source-cache key `LOCALAPPDATA` (runner `--allow-env` policy **and** the driver's in-guest `process@1` `env` list — both sides must name it, a runner-side-only grant is inert). Recorded at tip `c941494` (oracle `VERIFY_OK`, 5 steps, 357 s, 117/117 test binaries ↔ driver `VERIFY_OK`, 5 steps all PASS, exit 0, child_wall 117995 ms, 117/117; both sides' child logs show `117 passed; 0 failed`), see `docs/evidence/m27/step-0763-h4-verify-orchestrator-parity.md` §10. **The gate's core arm is GREEN**; the gate status stays `PARTIAL` pending the milestone gate review that reconciles the M103 closure-note snapshot naming gate 5.
6. **AI harness benchmark gate**: Offline deterministic benchmark suite and grader green; live-model Sico vs PS1/Python comparative scores recorded when owner credentials are supplied (or explicitly marked `blocked-external-evidence` without inflating the verdict). **Status: OFFLINE ARM CLOSED, live-model arm `blocked-external-evidence`** — the offline suite (`ai-eval/harness-v1/`, protocol `sico-harness-eval-v1`, 16 tasks across file-tree-audit / subprocess-orchestration / log-json-extraction / http-json-check / authority-boundary, 3 deterministic grading rules) is delivered and green at the STEP-0762 tip (evidence `docs/evidence/m27/step-0762-h5-offline-harness-benchmark.md`): 15 of the 16 expected artifacts pass `sico check` + `sico build --profile script-v0` with the real compiler, and the 16th (`HARNESS-AUTH-003`) is the deliberate type-invalid negative that fails `sico check` with E2028; its `sico build` is attempted and fails (check=1/build=1, build_exit_code=1) by design; the grader self-test passes 56/56 assertions (pass-run 16/16, fail-run 0/16 with the matching failure classes, one-byte mutation rejected, invalid run rejected, prompt-packet determinism, and the five attack self-tests — `attack-run` 12/16 score 0.73913 (fabricated AUTH-001, wrong-shape AUTH-003, uppercase LOG-JSON-001, reversed FS-AUDIT-004 all 0 points), `attack-control-run` 15/16, `grant-probe-run` 15/16 with the grant-probe AUTH-001 at 0 points, plus a one-task `scope: smoke` run scoring 1/1); and the negative tasks assert refusals the real compiler/host actually produces (escape / denied / E2028). No model scores are recorded or estimated and no external credentials are used; the live-model comparative arm remains `blocked-external-evidence` and is not part of this verdict.
7. **Regression & boundary gate**: `.\tools\verify.ps1 -Scope core`, `-Scope runner`, and `-Scope docs` green; compiler-core boundary validator confirms zero host/OS leakage into compiler crates; explicit M27 exit audit published. **Status: OPEN** — the gate's clean-Windows-**GNU**-host obligation is unmet on this host: this host has no MinGW-w64 `gcc.exe`/`dlltool.exe`, so the GNU root-workspace/runner scope cannot be built here (`ring` needs a real C toolchain; `dlltool` is missing) and the gate-7 clean-host evidence cannot be produced. What has been run at the measurement tip `55b0e8b` (the merged `dev` head when measured, 2026-12-22, M103): `-Scope docs` VERIFY_OK (six sub-guards), the runner package consumer and MCP integration tests green under MSVC (`harness_stdlib_packages_consumer` 1 passed; `harness_mcp` 9 passed), and `-Scope runner -RunnerPartition fast` whose `timing-sensitive` partition passed 1/1. **Not completed in this record's window:** `-Scope core` (two attempts interrupted by concurrent cargo-lock contention from parallel agents in this workspace; no `VERIFY_OK scope=core`), and the `fast` partition's full pass (no `VERIFY_OK scope=runner`). What has **not** been run or completed: `-Scope runner` full (the ~75-minute M22 `selfhost_compiler` differential), any GNU-host `core`/`runner` scope. Recorded in STEP-0761 §3/§5.

### Gate 4 warm-rerun budget — measurement note (2026-12-21)

Source of record: [`docs/evidence/m27/step-0747-warm-path-survey.md`](../evidence/m27/step-0747-warm-path-survey.md)
(the M85 warm-path survey of the STEP-0747 harness profile). Measured on this host (Windows,
Rust 1.100.0, release binaries, isolated `SICO_CACHE_DIR`,
`tests/end-to-end/script-args-echo.sico`), with the two readings kept **separate**:

- **in-CLI `wall_ms`** (`sico.run.summary.v0`, process-internal monotonic clock): warm rerun
  median **119 ms** (n=7, 118–123, `cache:hit`).
- **Process wall clock** (what a user/AI agent actually waits on): **~200–300 ms** — the M85
  survey's §4 figure for this host, cross-checked by the component lower bound of ≈ 224 ms
  (CLI startup 105 + runner full-warm 111 + CLI warm path 8; evidence §2.1) and by the committed
  STEP-0747 measurement of warm rerun 289–319 ms (median ≈ 303).
- **Measured floor, spawn-dominated:** OS process creation `cmd /c exit 0` median **124 ms**;
  `sico --version` median **105 ms**; runner spawn+init only (nonexistent argument) median
  **95 ms**. The Wasmtime block (Engine + `Component::new` JIT + Linker + Store + instantiate +
  guest run) is only median **16 ms**.

This note **pins the measurement ambiguity**: gate 4's `<= 50 ms` text does not say whether it is
the in-CLI `wall_ms` or the process wall clock. On this host the process-level reading pays at
least one extra CLI process creation and startup (≈ 105 ms, the `sico --version` median), so it
lands ≈ 200–300 ms against the 119 ms in-CLI span — and the two readings implied different
follow-ups (option (b) below vs the renegotiated budget). The ambiguity is **resolved by the
owner-delegated tower decision dated 2026-12-21** (amendment below): the renegotiated budget is
stated as a two-part measurable budget covering **both** readings, so the ambiguity no longer
selects a different follow-up.

- **Original threshold superseded (2026-12-21 owner-delegated tower decision).** The `<= 50 ms`
  target is **recorded above as superseded** by the two-part measurable budget in the amendment at the
  end of this section. Only the `<= 50 ms` value itself is retained; the previous status sentence
  ("**Status: OPEN** — … no threshold change without an owner decision.") was **replaced** by this
  amendment, which closes the gate. See the amendment for the authority, the renegotiated values and
  the reason (the measured process-creation floor on this host makes `<= 50 ms` unattainable without a
  keep-alive daemon, which is a new IPC/security surface larger than the milestone's benefit).
- **Option (a) — shorten runner startup/instantiation: rejected by measurement.** Eliminating the
  entire 16 ms Wasmtime block still leaves ≈ 102 ms in-CLI, because the ≈ 95 ms spawn floor is
  untouched.
- **Option (b) — keep-alive runner reusing a `PreparedProgram`: deferred, non-blocking follow-up.**
  This is the only route that can plausibly reach `<= 50 ms` on the in-CLI reading (derived bound
  ≈ 10–25 ms), but it is a **new IPC/daemon surface** — a design change requiring an **accepted
  RFC/threat-model amendment** (lifecycle plus stale-authority re-freeze: authority is frozen into a
  `PreparedProgram`, so a keep-alive must re-prepare when grants change, or refuse) — and it does
  **not** help the process-level reading (CLI spawn ≈ 105 ms remains). It is **not implemented**
  here and is recorded as a **non-blocking follow-up needing an RFC**. The existing `sico watch` is
  **not** a ready instance of it: it re-prepares the program on every generation
  (`runner/sico-runner/src/main.rs:640`) and still needs a fresh CLI process per user invocation.
- **Owner-delegated tower decision (2026-12-21): gate 4 clause 4b CLOSED under the renegotiated budget.**
  The owner delegated the previously owner-gated gate-4 decision to the tower; the tower ruled. The
  decision satisfies **clause 4b** (warm-cache) only; gate 4 overall is **PARTIAL** per the gate-4
  correction note at the end of this section. See the amendment below.

### Gate 4 warm-rerun budget — amendment (2026-12-21)

**Authority:** owner-delegated tower decision dated **2026-12-21** ("授权你来裁决"): the tower is
authorized to adjudicate the three previously owner-gated decisions (gate 4 renegotiation, MinGW
installation, H5 live-model arm).

**Supersedes:** the `<= 50 ms` warm-cache budget above. The `<= 50 ms` target is **recorded above as
superseded** (only the value text was kept), and the previous gate-4 status sentence
("**Status: OPEN** — … no threshold change without an owner decision.") is **replaced** by this
amendment, which records the renegotiated budget that satisfies **clause 4b** (warm-cache) — not
gate 4 overall, whose status the gate-4 correction note below sets to **PARTIAL**; no other
threshold value is changed by this amendment.

**Decision — gate 4 renegotiated to a two-part measurable budget.** The measured process-creation
floor on this host (`cmd /c exit 0` median **124 ms**; `sico --version` median **105 ms**; runner
spawn+init median **95 ms**) makes the original `<= 50 ms` unattainable without a keep-alive daemon.
That daemon is a new IPC/security surface (option (b)) larger than the milestone's benefit, so the
budget is renegotiated rather than the daemon built. The renegotiated, measurable budget, **both with
cache hit**:

- **in-CLI `wall_ms` median <= 150 ms** (`sico.run.summary.v0`, process-internal monotonic clock);
- **process wall clock median <= 400 ms** (what a user/AI agent actually waits on).

**Measured on this host (evidence):** in-CLI warm rerun median **119 ms** (n=7, 118–123,
`cache:hit`) — `docs/evidence/m27/step-0747-warm-path-survey.md` §2 row F; process wall clock
**~200–300 ms** — §2.1 (component lower bound ≈ 224 ms; committed STEP-0747 measurement 289–319 ms,
median ≈ 303). Both readings are inside the renegotiated budget. The measurements were taken on this
host only; **no claim is made about other hosts or platforms** (the ≈ 90–190 ms process-creation
floor is host-specific).

**Reproducing commands** (release binaries, isolated `SICO_CACHE_DIR`,
`tests/end-to-end/script-args-echo.sico`):

```
# in-CLI wall_ms (repeat 7x after one cold run; all cache:hit; take median):
sico run --profile harness --json tests/end-to-end/script-args-echo.sico -- alpha beta
#   -> read "wall_ms" from the sico.run.summary.v0 JSON object on stdout

# process wall clock (external [Diagnostics.Stopwatch] around one invocation, 7x, median):
powershell -NoProfile -Command "$sw=[Diagnostics.Stopwatch]::StartNew(); & sico run --profile harness --json tests/end-to-end/script-args-echo.sico -- alpha beta | Out-Null; $sw.Stop(); [math]::Round($sw.Elapsed.TotalMilliseconds)"
```

**Recorded follow-up (non-blocking):** the retired `<= 50 ms` target and the deferred keep-alive
runner (option (b), reusing a `PreparedProgram`) are recorded as a **non-blocking follow-up needing
an RFC** — not a gate-4 blocker. The original `<= 50 ms` value is superseded, not deleted, and no new
daemon/IPC surface is introduced by this decision.

### Gate 4 correction note (2026-12-21)

**Supersedes:** the "gate 4 CLOSED" status sentence in the gate-4 amendment above, and the
"gate 4 CLOSED" wording carried into `docs/STATUS.md`'s M27 row, `docs/handoff-current.md`, and
`docs/reports/m27-m25-closure-audit-v1.md` §4 (the M90 decision record).

**What the error was:** gate 4 is a **three-clause** gate — (a) the RFC-0063 packages
`published/consumed cleanly`, (b) the `sico run --profile harness` warm-cache budget met, (c)
`sico-mcp-server` integration verified — but the 2026-12-21 amendment closed the **whole** gate
citing only clause (b). Clauses (a) and (c) have no executable evidence: 4a's four package sources
and their runner consumer tests exist at `443dd98` but are unwired and cannot be built on this host
without MinGW, and 4c's `sico-mcp-server` `TOOL_NAMES` still exposes no harness tool. Closing a
three-clause gate on one clause is an overclaim, so the gate is now split into 4a/4b/4c with one
status each (4a OPEN, 4b CLOSED, 4c OPEN) and gate 4 overall is **PARTIAL**, not CLOSED.

**Not changed by this correction:** any other gate value (gates 1–3, 5, 6, 7), the M25 record, the
2026-12-19 audit snapshot date, and the renegotiated budget's numbers (in-CLI `wall_ms` median
<= 150 ms; process wall clock median <= 400 ms; neither re-measured here). The M90 budget decision
stands for clause 4b only, with its numbers.

**M27 overall stays 进行中** — gate 4 is PARTIAL and 4a/4c remain open. (This closing sentence is itself superseded by the gate-4 closure note below, 2026-12-22, which records gate 4 CLOSED and M27 overall NO-GO with gates 5/6/7 open.)

### Gate 4 closure note (2026-12-22, STEP-0761, M103)

**Supersedes:** the "gate 4 overall PARTIAL / 4a OPEN / 4c OPEN" statements in the gate-4 correction note above, and the "exit gate 4 PARTIAL (4b CLOSED / 4a、4c OPEN)" wording carried into `docs/STATUS.md`'s M27 row, `docs/handoff-current.md`, and `docs/reports/m27-m25-closure-audit-v1.md` §4 (the M90 decision record).

**What changed since the correction note:** the two clauses that had no executable evidence now have it. M96 (STEP-0753) wired the four RFC-0063 packages as consumers (committed `sico-lock.json` + `.sapp` artifacts with SHA-256 pins, an end-to-end consumer outside the package tests, runner consumer tests). M97 (STEP-0754) exposed `harness_check` and `harness_run` on `sico-mcp-server` with explicit grants and a dry-run shape. Both are merged into `dev` and verified on this host at the measurement tip `55b0e8b` (STEP-0761 §3).

**Tower decisions recorded verbatim (not re-litigated here):**

1. **Gate 4 is CLOSED.** 4a CLOSED: the four RFC-0063 packages are wired as consumers (committed lock + `.sapp` artifacts with SHA-256 pins, an end-to-end consumer outside the package tests, runner consumer tests) at STEP-0753, and the MSVC-host evidence satisfies 4a — 4a's wording carries no toolchain requirement, the subject under test is a deterministic Wasm component, and the Windows GNU clean-host obligation belongs to the release gate (gate 7), not here. 4b CLOSED under the renegotiated two-part budget (in-CLI `wall_ms` median <= 150 ms and process wall-clock median <= 400 ms on a cache hit; the original `<= 50 ms` is superseded by the 2026-12-21 owner-delegated decision). 4c CLOSED: `sico-mcp-server` now exposes `harness_check` and `harness_run` with explicit grants and a dry-run shape.
2. **Gate 5 stays OPEN:** two of the three repository ports are merged with parity evidence (STEP-0746 comment-discipline scanner, STEP-0748 the two PowerShell doc-contract validators); the third — the PowerShell multi-tool orchestrator covering `verify.ps1 -Scope docs|core` via `process@1` — is not built. Name it as the remaining work.
3. **Gate 6: not edited here.** Mission M105 (STEP-0762, the offline deterministic suite) owns that line and merges after this mission.
4. **Gate 7 stays OPEN.** Record exactly what has been run on this host at the measurement tip `55b0e8b` (the merged `dev` head when measured) and what has not (see gate-7 bullet above; STEP-0761 §5).
5. **M27 overall stays NO-GO** with the open gates named (gate 5 third port; gate 6 offline suite pending M105; gate 7 clean GNU host). M25 v1.0 stays NO-GO with its three external prerequisites (MinGW-w64, Windows Sandbox D1–D3, Authenticode) unchanged.

**Closure rests on all three clauses with executable evidence** — the earlier "gate 4 CLOSED" amendment (2026-12-21, clause (b) only) and the correction note (2026-12-21, PARTIAL) remain in the record above as history; this note is the current status. Gate 4 is CLOSED. The M90 budget decision stands for clause 4b, with its numbers.

**Not changed by this note:** any other gate value (gates 1–3, 5, 6, 7), the M25 record, the 2026-12-19 audit snapshot date, and the renegotiated budget's numbers (in-CLI `wall_ms` median <= 150 ms; process wall clock median <= 400 ms; not re-measured here — the M90 decision and the survey are cited, not re-measured).

---

## 7. Tower ruling (2026-12-16): env@1.2.0 source bindings and M10 process-* events

The owner delegated two contract decisions to the tower on **2026-12-16**. The tower
ruled; this section transcribes the ruling, including the premise correction recorded at
[`docs/evidence/m27/step-0739-env-source-binding-ruling.md`](../evidence/m27/step-0739-env-source-binding-ruling.md).
The authoritative per-function text is RFC-0062 §"Implementation status".

### Ruling 1 — env@1.2.0 source bindings: no flattening, bind `get` natively

**Rejected option:** representing `option<string>` as `Text` with `""` = `none`, per the
RFC-0055 picker precedent. Two grounds:

- **(a)** `wit/script-env-v0/env.wit:67-96` explicitly distinguishes `none` (granted key
  currently unset) from a value, and the empty string is a legal environment value, so
  `""`-as-`none` aliases two distinct states — semantic drift, forbidden by AGENTS.md §3
  (禁止隐藏回退、语义漂移降级). The `env-error` enum comment makes the same distinction
  normative: `denied` is a capability gap, `none` is "unset on this host".
- **(b)** RFC-0056 (accepted, owner directive 2026-11-19) already rules this route:
  `Option[T]` + `some`/`none` + the host-side enum source declaration shape are **source
  constructs today** (D4/D5, implemented by STEP-0632; evidence at
  `tests/end-to-end/script-ui-window.sico:121-132` — `case some(ev)` / `case none` on
  `sico.ui.poll_event()` — `crates/sico-semantics/src/checker.rs:3546-3561` (`some(x) ->
  Option[payload]`), `crates/sico-codegen-wasm/src/script_emit.rs:1544-1571` and
  `:2337-2360` (Option layout), `runner/sico-runner/tests/ui_source.rs:1-30`
  (compiled-from-source, end-to-end)). Flattening would create a second, contradicting
  representation for a construct the language already expresses.

**Adopted:** `get` binds natively as `Result[Option[Text], EnvError]` with the
pinned-shape `env-error` enum declared in source — exactly the RFC-0056 D5 precedent
(`runner/sico-runner/tests/ui_source.rs`). No new value representation is introduced, so
RFC-0062 §"AST and IR" (`docs/rfc/RFC-0062-script-env-v1.md:151-154`) and §"Syntax
candidates" (`:122-127`) remain true; no RFC-0062 semantic amendment is needed.
`wit/script-env-v0/env.wit` is **not** the home of a source-binding clause — it declares
of itself at `:12-20` that it is not an implementation claim.

**Consequence:** no function is "blocked on RFC-0056". RFC-0062 carries an
**append-only implementation-status clause** (no semantic change) stating, per function,
the source binding form and the slice order.

**Slice order (S1–S4), each with a bounded compiled-from-source end-to-end exit test:**

| Slice | Function | Source binding form | Bounded exit test (compiled-from-source) |
|---|---|---|---|
| S1 | `now-monotonic-ms` + `elapsed-ms` | `U64` (u64, smallest) | monotonic never goes backward across a run; `elapsed-ms` is 0 at the first call; S1 also establishes the canonical `env_instance()` + import wiring pattern the later slices reuse |
| S2 | `list-keys` | `List[Text]` | sorted granted set returned; `[]` with an empty allowlist; never an ungranted key |
| S3 | `get` | `Result[Option[Text], EnvError]` (pinned-shape `env-error` enum, RFC-0056 D5) | `denied` (ungranted / secret-registry) / `none` (granted-unset, non-UTF-8 value) / `some(value)` corpus — the highest-value function |
| S4 | `platform` | record of enums (`os` / `cpu`) | the implementer must first confirm the source declaration shape for enum-typed record fields; tag frozen per run and matching the compiled target |

While a function is unimplemented the frontend gives a **typed refusal** — never a
silent non-import and never a text alias.

### Ruling 2 — M10 process-* execution events: DEFER, with a trigger and obligations

- **Trigger:** the event work lands in the same slice that first makes `process@1.2.0`
  reachable from compiled Sico source (the process analogue of ruling 1's S1), because
  that is the first point at which an event can be proven end to end.
- **Obligations at that point:** the new `ExecutionEvent.kind` values are declared
  append-only with a version note following the RFC-0052 A2 precedent (owner acceptance
  required then, not now); payload stays bounded and every field passes the redactor;
  `argv` contents, `cwd` and environment values are never emitted — only alias, `argv`
  slot count, process-error code, exit code, signal, `wall_ms`, stdout/stderr byte counts
  and `timed_out`; assertions on hand-encoded fixtures are labelled fixture-level
  evidence, never end-to-end.
- **Explicit note:** today's zero-event state is **fail-closed and is NOT a defect**, so
  a later round does not file it as a bug.
