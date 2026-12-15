# ADR-0021: Harness-AI host isolation and process-group containment v0

> - status: **accepted** (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)
> - date: 2026-12-15
> - owners: autonomous-agent
> - supersedes: -
> - superseded-by: -
> - depends: AGENTS.md §3 (layering, default-deny, typed refusal), ADR-0009 (Script adapter / in-process runner boundary), ADR-0003 (reparse-safe storage roots), RFC-0029 (Script profile v0), RFC-0030 (M9 streams), RFC-0031/RFC-0037 (scoped HTTP + Host-owned opaque secrets), `runner/sico-runner/src/grants.rs`, `runner/sico-runner/src/fs_host.rs`, `runner/sico-runner/src/limits.rs`, `runner/sico-runner/src/lib.rs`

## Context

M27 (`docs/plans/M27-harness-ai-script-orchestration.md`) makes Sico the first-choice language for AI-authored harnesses. The concrete capability gap that keeps Sico from replacing `.ps1`/`.py`/`.mjs` glue is a bounded set of host services: directory traversal, scoped shell-free subprocess orchestration, explicit environment/clock contracts, and harness stdlib ergonomics.

Those services do not exist today. The current `sico:script@0.1.0` surface is deliberately small:

- `fs-read@0.1.0` exposes only `read(path)` and `exists(path)` (`wit/script-profile-v0/world.wit:30-36`);
- `fs-write@0.1.0` exposes only `write(path, content)`;
- both are capped at one 8 MiB buffer (`MAX_FS_FILE_BYTES == MAX_CHANNEL_BYTES == 8 MiB`, `runner/sico-runner/src/limits.rs:9,16`).

Everything that does exist is default-deny and bounded, and the new M27 surface must extend that posture rather than redefine it:

- **Filesystem**: `FsGrants` holds canonicalized read/write root lists; an empty list means the capability is not granted and every call fails closed (`grants.rs:10-14`). Guest paths are relative-only and are rejected if any component is not `Normal` (`CurDir` alone is tolerated), or contains `:` or `\`, or leaves the granted root after canonicalization (`grants.rs:159-223`). Directory traversal is therefore already refused, but the host still has no listing, `stat`, walk, `mkdir`, `remove` or `rename` operation at all.
- **Network/secrets**: `HttpPolicy` freezes the trust-root set and the Host-owned secret registry per prepared generation; secret values never enter guest-visible memory (`grants.rs:115-146`), and guest output crosses a mandatory `EventRedactor` before it enters the observability queue (`lib.rs:515-554`).
- **Run lifecycle**: a per-Store `CancelToken` is consulted at every epoch tick; the runner already distinguishes `RunOutcome::Timeout`, `Cancelled`, `HostProviderFailure`, and carries `CancellationSource::{Timer, Signal, Client, Debugger, Host}` (`RunOutcome` `lib.rs:77-104`, `CancellationSource` `lib.rs:735-741`, `CancelToken` `lib.rs:809-856`). Deterministic non-termination is bounded by fuel and by a per-hostcall fuel rate (`limits.rs:22-45`).
- **Streaming**: M9 `streams@0.1.0` already provides bounded, cancel-aware `input-stream`/`output-stream` resources (Host clamps reads to 64 KiB, writes to 1 MiB, backpressure blocks and never drops) plus a `pump` that forwards bytes without growing guest memory (`wit/script-profile-v0/world.wit:43-80`).

The decision this ADR must make is the *isolation and containment model* for the three new host capabilities that RFC-0060/0061/0062 will specify. Once the model is frozen, per-interface semantics follow; this ADR deliberately decides only the cross-cutting policy, threat coverage, and platform containment mechanism.

### Threat model

Every threat below is one that an AI-authored harness can plausibly produce *without intent* — either because the model writes a wrong string, or because it ingests untrusted repository data (log lines, JSON, filenames, issue text) and forwards it into a host call. AI-generated code is treated as untrusted input in exactly the same sense as external text, package metadata, and model assets (AGENTS.md §3).

| ID | Threat | Concrete payload shape | Required outcome |
|---|---|---|---|
| T1 | **Symlink / reparse-point escape** | `../../secrets/ssh` resolved through a symlink planted inside a granted root, or a Windows reparse point, so `canonicalize().starts_with(root)` is satisfied before the link is followed | Typed refusal, never a read of the target |
| T2 | **Command injection** | an AI writes `process.run("git", "status --help; rm -rf /")` expecting shell semantics, or constructs `argv[0]` from issue text | No shell is ever consulted; metacharacters are literal bytes |
| T3 | **Argument smuggling** | the *argv* vector itself is fine, but an argument carries a leading `-`, a NUL, a newline, a path separator, or a `-e`/`--exec`-style flag that changes the tool's behavior | Arguments are literal bytes (NUL-free, per-slot-bounded); the host never re-tokenizes or re-parses them, and the vector is never re-interpreted as options or paths. The residual — that a tool itself may parse a leading `-` as an option — is a **tool-side** concern recorded in the child's exit-status diagnostic (D3), not a host re-parse |
| T4 | **Environment / secret leakage** | the host passes `AWS_SECRET_ACCESS_KEY` into a subprocess, or echoes it in a diagnostic, or lets a guest read `PATH` and use it to find an interpreter | Env is an explicit allowlist; secrets stay Host-owned opaque handles; every emitted byte is redacted |
| T5 | **Orphan processes** | the guest run is cancelled or times out while a child (and its own children) is still running | The whole child tree is terminated and no handle is left open (on Unix, for every process that **stayed in a child's group**; a descendant that `setsid`/`setpgid`s itself into its own group — daemonization — escapes the group kill, and v0 accepts that residual as a known boundary rather than claiming an invariant it cannot deliver) |
| T6 | **Fork bomb** | a child spawns a child per directory entry found by the harness, or a harness loops on `walk` and spawns per entry | Process count, wall clock, fuel and byte budgets all bound the blast radius |
| T7 | **ReDoS** | an AI writes `(a+)+b` to scan a log file | Linear-time NFA only; backtracking constructs are a typed refusal at parse time |

### Platform containment question

On Unix, a child started in a new process group can be killed as a tree with `kill(-pgid)`. On Windows there is no equivalent POSIX primitive: the only supported mechanism for "terminate every descendant when I am done with it" is a **Job Object** with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` (plus `JOB_OBJECT_LIMIT_BREAKAWAY_OK` off, and `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`/breakaway protection so the child cannot escape the job). Every descendant that the child spawns is a member of the same job by inheritance, so closing the job handle kills the entire tree.

This ADR decides which containment mechanism is the contract, and therefore which evidence the M27 exit gate (gate 3) requires.

## Decision drivers

- **Correctness**: the containment mechanism must terminate *descendants*, not just the direct child. A harness whose `cargo test` spawns a test binary that spawns a worker is the representative case.
- **Safety**: default-deny, explicit minimum authority, no ambient shell escape hatch, no hidden fallback (AGENTS.md §3).
- **Cross-platform**: Windows x64 is the required platform; Linux x64 and macOS are claimed only with native runner evidence (M27 plan §4 Phase H5).
- **Determinism**: identical inputs must produce identical diagnostics and exit records, so the containment layer must not depend on scheduling or host clock skew.
- **Cost**: containment must be a single OS facility per platform, configured once per run, not a watchdog that walks a process table.
- **Verifiability**: every refusal must be a typed, bounded diagnostic with a stable code, so that an AI can read the reason and repair its script.

## Considered options

### Option A — OS job / process-group containment, one per child nested in a per-run boundary

Unix: wrap the guest run in **one** process group (`setpgid(0, 0)`) as the outer, run-level boundary, then start **each child** in its own new process group (`setpgid(0, 0)` applied to the child), so a per-child timeout or `child.kill` signals exactly that subtree with `kill(-pgid)`. POSIX process groups are **flat** — a process belongs to exactly one group — so once a child is in its own group it is no longer a member of the run group and `kill(-run-pgid)` cannot reach it or its descendants. The **run-level teardown primitive on Unix is therefore the per-run child handle registry**: a bounded (at most `--max-child-procs` entries), deterministically-closed map of the run's live child handles, iterated on run cancellation to issue `kill(-child-pgid)` for every live child before the handles are closed. This is a registry of handles the runner itself created, not the process-table scan Option B rejects. Windows: create **one** run-level Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` (+ `JOB_OBJECT_LIMIT_PROCESS_MEMORY` when the child-memory grant exists) as the outer boundary, and give each child its own **nested** Job Object (Windows 8+ supports nested jobs) created under it, with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; the child is created **suspended** (`CREATE_SUSPENDED`), assigned with `AssignProcessToJobObject`, and then resumed — so there is no spawn-to-assign window in which a child could fork before it is contained. Close the per-child handle when that child is reaped, and close the run-level handle deterministically when the run finishes. If a platform cannot create a nested job, the runner refuses to enable the process capability at startup with a typed error — it never silently degrades to run-level teardown. The Windows floor is Windows 8+.

Advantages: on Windows a subtree's termination is inherited by all descendants for free (the nested Job Object); no process-table scanning, no polling, no race between "is the child dead" and "has the guest observed cancellation"; the mechanism is one OS call per child plus one handle per child nested in one handle per run, and on Unix one `kill(-child-pgid)` per live child in the bounded, deterministically-closed registry. Orphan avoidance (T5) and the fork-bomb blast radius (T6) become properties of the OS plus that bounded registry rather than invariants the harness must maintain.

Cost: two platform branches behind one seam; the Windows side needs a thin, minimal adapter crate and `unsafe` confined there (the same pattern as ADR-0013 / ADR-0018).

### Option B — Process-tree walk with a watchdog thread

Track child PIDs in a registry, poll `QueryFullProcessImageName` / `/proc` for children of children, and kill whatever is still present on cancellation.

Advantages: no Windows-specific handle lifetime reasoning.

Disadvantages: it is a polling loop with a genuine race window (a grandchild can spawn and exit between polls, leaving orphans), it requires re-entrancy on the run thread that the runner deliberately avoids (`RunState` is single-Store, single guest-worker thread), and on Windows it needs `NtQueryInformationProcess` class walking that is not available through the stable API surface. It does not answer T5 by construction. Rejected.

### Option C — No containment; document that harness authors must clean up

Rejected outright. The M27 mission is AI-authored harnesses; the failure mode that would make Sico unsafe to recommend to a model is exactly "the tool may leave processes behind that nobody will kill".

## Decision

**Adopt Option A** as the M27 containment contract, with the following policy decisions frozen at v0 (each maps to a threat above).

### D1 — Ambient shell is not a capability

There is no host call that accepts a command string. Subprocess execution takes `argv: list<string>` and an *alias* for an allowlisted executable. `cmd /c`, `powershell -Command`, and `sh -c` are not reachable from Sico source, not as a fallback and not under a flag. Any argument that *looks* like a shell expression is therefore just bytes: T2 is closed by the absence of the sink.

### D2 — Executables are allowlisted by alias with an optional digest pin

An executable is reachable only as `--allow-exec <alias>=<canonical-path>`, optionally pinned with `--exec-sha256 <alias> <hex-digest>`. The **alias allowlist** is checked at grant time — the runner validates the path (and that it is not a directory or reparse point) before the run begins. The **digest pin is re-hashed immediately before each spawn** (the frozen per-spawn policy): a tool replaced between grant and spawn fails closed at spawn as `pin-mismatch`, never as `io` and never as a silent spawn. The pin is a best-effort integrity check against **non-concurrent** replacement, not a guarantee: the hash and the spawn are two separate OS operations, so a concurrent swap between them is not detected (and handle-based exec is not implemented in v0, so there is no atomic hash-and-exec). PATH resolution is not performed (a harness must not be able to pick up whatever interpreter happens to be first on the machine — T4 and T6 both depend on this).

### D3 — Arguments are literal bytes, not text to be parsed

`argv` slots are literal. The host never re-tokenizes, never quotes/unquotes, and never applies a shell grammar. NUL bytes, arguments exceeding the per-argument byte budget, and an argv count over the bound are typed refusals. The leading `-` of a slot is not treated specially: whether the *tool* interprets it is the tool's business, and the contract records that in the exit-status diagnostic rather than trying to police it (T3 is closed at the boundary, not by guessing).

### D4 — Environment is an explicit allowlist, read-only, never ambient

A subprocess inherits **no** environment except keys explicitly granted with `--allow-env KEY`; a harness cannot ask for "the environment". Reading env from guest source is likewise restricted to the same allowlist (RFC-0062). Locale, timezone and language variables are never passed through and never readable, so no formatting-dependent behavior can leak between hosts. Secrets remain Host-owned opaque handles extending the M12 `HttpPolicy` registry; they are never materialized into an argv slot, an env value, or a diagnostic string, and every byte that leaves the run crosses the mandatory redactor (T4).

### D5 — Containment is per child, nested inside a per-run boundary

The outer boundary is one Job Object per guest run on Windows and one process group per guest run on Unix (the run-level wall clock). Inside it, every spawned child owns its **own** Job Object (Windows **nested** jobs, Windows 8+) and its **own** process group (Unix `setpgid`), so that:

- a wall-clock timeout of one child terminates **exactly that child's subtree** and leaves the guest free to continue or to observe a typed `timeout`;
- `child.kill` terminates that child's subtree without touching siblings;
- cancellation of the guest run terminates the *entire* child tree (T5): on Windows by closing the run-level Job Object (nested jobs keep every child associated), and on Unix by iterating the **per-run child handle registry** and issuing `kill(-child-pgid)` for every live entry before closing the handles. **`kill(-run-pgid)` is not a mechanism on Unix**: POSIX process groups are flat, so a child moved into its own group has left the run group and the run-level group signal cannot reach it — killing the guest without the registry loop would orphan the tree. The registry is bounded by `--max-child-procs` and holds handles the runner itself created, so it is not the process-table scan Option B rejects. On Unix the registry reaches every process that **stayed in a child's group**; a descendant that `setsid`/`setpgid`s itself into its own group (daemonization) leaves that group and escapes the tree kill, and v0 accepts that residual as a known boundary rather than claiming an invariant it cannot deliver;
- `--max-child-procs <N>` is enforced at spawn, and exceeding it is a typed refusal so a loop cannot silently fork-bomb (T6).

Two outcomes stay distinct: a child timeout yields `exit-status { timed-out: true }` for that child; the run-level wall clock being exhausted (before or without a spawn) is a run-level `resource-limit`.

Fail closed: if the platform cannot create a nested job, the runner MUST refuse to enable the process capability **at startup** with a typed error. This is a startup precondition, **not** a new per-spawn error variant. The Windows floor is **Windows 8+** (nested Job Objects); below it the capability is unavailable.

### D6 — Directory access is canonical containment plus explicit no-follow

The existing root-canonicalization discipline of `resolve_read`/`resolve_write` (`grants.rs:187-223`) is extended, not replaced: every new path operation re-canonicalizes and re-checks containment **after** each path component it traverses, and any symlink or reparse point that resolves outside the granted root is a typed refusal (T1). **Containment is enforced by the open itself, not only by a pre-check**: for an operation whose target does not exist at check time (create-if-missing `open-write`, `mkdir-all`), only the parent chain can be canonicalized, so the OS open MUST be no-follow on the final component (or open-then-verify, or reparse-safe create) — a link/reparse point planted at the final component after the parent check is a typed `escape`, never a write. `walk` refuses to follow symlinks by default and exposes an explicit `follow-symlinks: bool` opt-in that the Host still verifies component by component.

### D7 — Regex is linear-time only

`regex-lite` (RFC-0063) accepts a fixed NFA subset and refuses, at pattern-parse time, every construct that requires backtracking: backreferences, lookaround, possessive/atomic quantifiers, and unbounded quantifier nesting. The match itself is bounded by a state/step budget and reports a typed `resource-limit` rather than hanging (T7).

### D8 — Everything is bounded before allocation

Entry counts, path bytes, argv bytes, stdout/stderr bytes, concurrent child count, run wall clock and the stdlib JSON nesting depth (`MAX_HARNESS_JSON_DEPTH`, RFC-0063) are all checked **before** the buffer or the process is allocated, and `limit + 1` is a distinct typed refusal, consistent with the repository's existing limit discipline (AGENTS.md §3, and the `resource-limit: file exceeds 8 MiB` refusal already in `fs_host.rs:25-26`) — **except `walk` `max-depth`, which is a guest-specified stop condition, not an input bound, and has no `limit + 1` refusal at all** (a directory at `max-depth` is listed and not descended; see RFC-0060's bounds table).

## Consequences

Positive:

- The M27 surface inherits the runner's existing evidence surface: `CancelToken`, `CancellationSource`, the epoch deadline, fuel and per-hostcall fuel, and the `RunOutcome`/exit-code taxonomy. No new lifecycle mechanism is needed for cancellation, timeout, or typed failure.
- The WIT surface stays a small number of interfaces in one package version (`sico:script@1.2.0`), matching the existing `sico:script@0.1.0` layout, so the compiler core gains no OS dependency and ADR-0009's process boundary is preserved. `sico:script@1.1.0` is deliberately **skipped**: it is reserved for the M28 U0 additive-minor `ui@1.1.0` package, which materialises as `sico:script@1.1.0` containing `interface ui` — two packages cannot share one id with different interface sets, so this profile's additive minor is `1.2.0` and the gap is intentional, not a typo. The frozen capability names are `storage.dir` (fs-dir), `process.spawn` (process) and `env.read` (env).
- Every refusal is a stable typed code an AI can act on, which is the property that makes Sico repairable by a model.

Negative / cost:

- Two platform containment branches must be implemented and evidenced behind one seam. Windows evidence is required; Linux and macOS are explicitly not claimed until native runner evidence exists (M27 plan §4 Phase H5).
- Digest-pinned aliases are unfriendly to hand-edits of a toolchain: a pin forces a deliberate re-grant. That is intentional.
- No-follow-by-default `walk` changes behavior versus what most shell tools do, so harness scripts ported from `.ps1` may need an explicit `follow-symlinks: true`.

Migration: none — `sico:script@0.1.0` is untouched, and the new interfaces are additive in `sico:script@1.2.0`.

New risks:

- A pinned binary that is later replaced in place will fail closed (intended), but the diagnostic must make clear that this is a pin mismatch, not an IO error.
- Job Object semantics on Windows are version-sensitive; the adapter must be confined to a minimal crate and the platform behavior must be asserted by a real end-to-end test, not inferred from documentation.

## Validation

This ADR is a proposed design; no implementation claim is made by it. The evidence that will settle it (and that gate 3 of the M27 plan requires) is:

1. Real subprocess orchestration against host binaries (`git`, `cargo`, and a fixture helper that spawns a grandchild), asserting **zero orphan processes** and no leaked handles on timeout and on cancellation. The required Windows x64 evidence exercises the nested Job Object path; the Unix claim at M27 plan §4 Phase H5 must satisfy the **same** assertion using the per-run child handle registry — a child in its own process group is still torn down on run cancellation (`kill(-child-pgid)` per live registry entry), which is exactly the flat-group case `kill(-run-pgid)` cannot deliver.
2. A symlink-escape fixture inside a granted read root that resolves outside it, refusing with the typed escape code on Windows (reparse point) and, where claimed, on Unix (symlink).
3. A **swap-race** fixture: a create-if-missing `open-write` whose parent passes the containment check, then a symlink/reparse point is planted at the final component before the open — asserting the open itself refuses with `escape` (no-follow final component / open-then-verify / reparse-safe create) and never writes outside the root. This is the check-to-use race that a static-symlink fixture (item 2) does not exercise.
4. A hostile-argv corpus: `;`, `&&`, `|`, `$(...)`, backslash-quoted strings, a leading `-`, a newline, and a NUL — each asserted to be treated as literal bytes with no shell consulted.
5. A fork-bomb corpus in two shapes: (a) a guest loop that spawns a child per `walk` entry, proving `--max-child-procs` refuses at `N + 1` and the run still terminates; (b) a child-side fork bomb — one child spawning descendants of its own — proving the nested Job Object (Windows) / child process group (Unix) tears the tree down on the child's timeout, and that a child's own descendant count is bounded by OS containment, not by the guest-side counter.
6. An env-leakage corpus asserting that an ungranted key is absent from the child's environment, absent from guest reads, and absent from every emitted observability byte after redaction.
7. A ReDoS corpus asserting the backtracking constructs are refused at pattern-parse time and that a hostile `(a+)+b`-shaped pattern cannot be expressed in `regex-lite` at all.

Each item must run on the required platform (Windows x64) and record its exact command, matching the repository's evidence discipline; `contract-verified` WIT text is not evidence of runtime support.

## Revisit conditions

- Native Linux or macOS runner evidence appears, so the containment contract can be widened from Windows-only to a multi-platform claim.
- A harness legitimately needs an interactive PTY (today a non-goal), which would change the process-group/Job Object reasoning.
- Windows Job Object behavior changes across OS versions in a way that breaks D5, or a documented breakaway-safe mechanism replaces it.
- An owner decision permits ambient environment inheritance for a narrow, named use case (e.g. `RUSTUP_TOOLCHAIN` under a single `--allow-env-inherit` key).
- A harness legitimately needs a child confined in its own filesystem/network/privilege sandbox: today `process` only authorizes *starting* a binary (RFC-0061 §Security and privacy), and real child-side confinement (Windows restricted token / job isolation, Unix namespaces) is a named revisit rather than a silent assumption.

## Links

- M27 plan and Phase H0 scope: `docs/plans/M27-harness-ai-script-orchestration.md` §2 entry-gate item 5, §3, §4 Phase H0.
- RFC-0060 `sico:script/fs-dir@1.2.0` (scoped listing, `stat`, `mkdir-all`, `remove-file`, `rename`, bounded `walk`, streaming open).
- RFC-0061 `sico:script/process@1.2.0` (alias allowlist, digest pin, typed `argv`, scoped `cwd`, bounded capture, exit record, timeout, cancellation tree).
- RFC-0062 `sico:script/env@1.2.0` (allowlisted read-only env, canonical platform tag, clock contract).
- RFC-0063 harness stdlib batch (`sico/json`, `sico/path-glob`, `sico/regex-lite`, `sico/digest-diff`).
- Draft WIT: `wit/script-profile-v1/world.wit` (package `sico:script@1.2.0`) — a contract draft, not an implementation claim.
- Existing grounding: `wit/script-profile-v0/world.wit`, `runner/sico-runner/src/{grants,fs_host,limits,lib,stream_provider}.rs`.