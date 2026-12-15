# RFC-0061: `sico:script/process@1.2.0` allowlisted, shell-free subprocess orchestration

> - status: accepted (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)
> - date: 2026-12-15
> - authors: autonomous-agent
> - target language/platform version: M27 draft (package `sico:script@1.2.0`; exact import string `sico:script/process@1.2.0`)
> - supersedes: nothing (additive; `sico:script@0.1.0` untouched)
> - depends: RFC-0029 (Script profile v0), RFC-0030 (M9 streams), RFC-0034 (1 MiB log budget, client cancellation), RFC-0037 (Host-owned opaque secrets), ADR-0021 (D1–D8, especially D1 no ambient shell, D2 alias allowlist + digest pin, D3 literal argv, D4 explicit env allowlist, D5 per-child nested containment, D8 bounded-before-allocation), `runner/sico-runner/src/grants.rs`, `runner/sico-runner/src/limits.rs`, `runner/sico-runner/src/lib.rs` (`CancelToken`, `CancellationSource`, `RunOutcome`), `crates/sico-http-provider/src/secrets.rs`

## Summary

Freeze the M27 scoped-subprocess host interface as the `process` interface of `sico:script@1.2.0` (exact import string `sico:script/process@1.2.0`): a harness may start an executable **only** as a Host-allowlisted alias with an optional SHA-256 pin, with a typed `argv: list<string>`, an explicit cwd inside a granted root, an explicit environment allowlist, a bounded capture or streaming stdio, a typed exit-status record, a per-child wall-clock timeout, and teardown wired into the existing M10/M11 cancellation tree. There is **no host call that accepts a command string**: `cmd /c`, `powershell -Command` and `sh -c` are not reachable from Sico source, under any flag and as no fallback (ADR-0021 D1).

## Problem

A harness cannot orchestrate the tools that make it a harness — `cargo`, `git`, `wasmtime`, a test binary — because no subprocess interface exists in `sico:script@0.1.0` (its whole surface is `fs-read`, `fs-write`, `streams`, `http`: `wit/script-profile-v0/world.wit:30-91`). The only way an AI-authored harness reaches a tool today is to leave the language and write `.ps1`/`.py`/`.mjs`, which is exactly what M27 replaces (`docs/plans/M27-harness-ai-script-orchestration.md` §1).

The gap must be closed without reintroducing the two failure modes that make shell glue dangerous:

- **Command injection**: a model writes `process.run("git status --help; rm -rf /")` expecting shell semantics, or builds a command string from an issue title. Today the whole string would be a sink (ADR-0021 T2).
- **Argument smuggling**: even a clean argv can carry a leading `-`, a NUL, a newline, or a `-e`-style flag that changes the tool's behavior (ADR-0021 T3).

And without leaking authority:

- **Environment/secret leakage**: passing `PATH` or `AWS_SECRET_ACCESS_KEY` into a child, or echoing a secret in a diagnostic (ADR-0021 T4).
- **Orphans and fork bombs**: a child still alive when the run is cancelled or times out, or a harness that spawns one child per walked directory entry (ADR-0021 T5, T6).

## Goals and non-goals

Goals:

- Start only allowlisted executables by alias, optionally digest-pinned, resolved **before** the run begins.
- Invoke them with a typed argv of literal bytes, a scoped cwd, and an explicit environment allowlist.
- Capture output under a bounded ceiling, or stream it through M9 `streams` so large tool output does not grow guest memory.
- Return a typed exit-status record and a stable refusal taxonomy, including `limit + 1`.
- Wire teardown into the existing `CancelToken`/`CancellationSource` tree so cancellation and timeout terminate the whole child subtree (ADR-0021 D5).

Non-goals:

- **No command-string path, ever.** No `cmd /c`, `powershell -Command`, `sh -c`, no quoting/unquoting, no metacharacter interpretation, no flag hiding one behind another.
- **No PATH resolution.** A harness must never pick up whatever interpreter happens to be first on the machine.
- **No stdin-from-guest-string** other than the explicit `input-stream`/byte arguments below; interactive TTY/PTY emulation is out of scope (M27 plan §5).
- **No child confinement inside the Sico filesystem grants.** A native child is started with the OS authority of the user that runs the runner; `process` grants the *harness* the right to start a binary, not a sandbox for the binary. This is stated as a known v0 boundary, not an accident (see §Security and privacy).
- **No process signalling beyond `kill`/tree teardown, no waitpid-style polling, no background detach.**
- **No concurrent-children batching primitive.** Concurrency is structured (`task` scopes, RFC-0036); child count is bounded by `--max-child-procs`.

## Semantics

### Grant surface (CLI / runner flags)

The grant is frozen once per prepared runner generation, alongside the existing `HttpPolicy` (`grants.rs:115-146`) and `FsGrants` (`grants.rs:10-14`):

- `--allow-exec <alias>=<canonical-path>` — registers one executable by a short alias. Repeated flags register several. The path is canonicalized and, for Windows, must not be a directory or a reparse point.
- `--exec-sha256 <alias> <hex-digest>` (exactly two arguments: the alias, then the 64-hex-char digest) — pins one alias to a digest. When present, the Host re-hashes the on-disk file **immediately before each spawn** (the frozen per-spawn policy, ADR-0021 D2) and the child is only spawned if the bytes hash to that digest. **Residual (v0-accepted): the pin is a best-effort integrity check against non-concurrent replacement, not a guarantee** — the hash and the spawn are separate OS operations, so a writer that replaces the file between the hash and the exec can make the spawned bytes differ from the pin. Closing that window requires a handle-based exec (open without write sharing, hash and execute the same file object), which is deliberately not implemented in v0.
- `--allow-env <KEY>` — adds one environment key to the process allowlist (RFC-0062 uses the same set for guest reads).
- `--max-child-procs <N>` — max concurrently live children of one run (ADR-0021 D5).
- `--child-timeout-ms <MS>` — default per-child wall-clock bound.

The `MAX_PROCESS_*` constants referenced below (`MAX_PROCESS_ALIAS_BYTES`, `MAX_PROCESS_ARGV_SLOTS`, `MAX_PROCESS_ARGV_BYTES`, `MAX_PROCESS_ARGV_TOTAL_BYTES`) and `MAX_CHILD_CAPTURE_BYTES` are **new host constants the implementation STEP adds to `runner/sico-runner/src/limits.rs`** — they do not exist in the tree today, and their values follow the existing style of `limits.rs:6-8` (`MAX_ARGUMENTS`, `MAX_ARGUMENT_BYTES`, `MAX_TOTAL_ARGUMENT_BYTES`).

An empty allowlist means the capability is not granted and every call fails closed, exactly as an empty `FsGrants` read root list does today (`grants.rs:187-191`).

### Interface shape

The `process` interface is additive in `sico:script@1.2.0`, imported by the exact three-component string `sico:script/process@1.2.0`. `capabilities_for_imports` maps imports by **exact** import string (`crates/sico-package/src/lib.rs:800-819`), so the plan's `process@1` shorthand is shorthand for `sico:script/process@1.2.0` and a bare `process@1` is **not** a valid import string; WIT carries no per-interface version, so the package version is the version carrier (same convention as RFC-0060 `fs-dir`). The capability name is frozen as **`process.spawn`** (ADR-0021; `crates/sico-package/src/lib.rs:778-819` + `:823-837`). The implementation STEP must add the `process.spawn` arm to `capabilities_for_imports` and `is_supported_capability`, as one of the **full five-string arm set** the world's import closure requires (enumerated in §Component/WIT mapping); until then the import is refused as `UnknownCapability` (default-deny, RFC-0017).

```wit
interface process {
  use sico:script/streams@0.1.0.{input-stream, output-stream};

  record spawn-options {
    alias: string,                 // an --allow-exec alias; not a path, not a shell
    argv: list<string>,           // literal argument bytes, argv[0] onward
    cwd: string,                  // root-relative; empty = the granted root itself
    env: list<string>,            // key NAMES from --allow-env; values are Host-resolved
    timeout-ms: u64,              // 0 = the --child-timeout-ms default
  }

  record capture-options {
    alias: string,
    argv: list<string>,
    cwd: string,
    env: list<string>,
    timeout-ms: u64,
    stdin: list<u8>,   // bounded by MAX_CHILD_CAPTURE_BYTES (1 MiB), checked before allocation
  }

  record exit-status {
    code: s64,          // the child's own exit status; NOT a guest Script exit code
    signal: option<u64>,// some(n) = killed by signal n (WTERMSIG, 1..=64) and `code` is UNUSED (0);
                        // none = normal exit, `code` = the exit status
    stdout: list<u8>,   // captured, bounded; empty when the streaming form captured-but-discarded that channel
    stderr: list<u8>,
    wall-ms: u64,       // measured on the run's monotonic clock, never wall-clock text
    timed-out: bool,    // true when the wall bound fired before the child reaped
  }

  enum process-error {
    denied,           // alias ungranted OR not a valid alias (identity is a lookup,
                      // not a path); cwd names a root that is not granted (an
                      // empty write-root grant); env names a key outside
                      // --allow-env; env would materialize a registered Host secret
    not-found,        // allowlisted path no longer resolves
    pin-mismatch,     // --exec-sha256 present and the on-disk digest differs
    invalid-input,    // empty argv, NUL byte, non-UTF-8
    escape,           // cwd leaves the granted root
    resource-limit,   // argv count/bytes, capture bytes, child count; a spawn whose
                      // RUN clock is already exhausted at the pre-check (a run clock
                      // exhausted DURING the run is a run-level resource-limit
                      // through RunOutcome, never a process-error)
    cancelled,        // the run cancellation token fired
    io,               // host spawn/pipe failure (typed, no host text leaked)
  }

  // Captured form: bounded stdout/stderr, returns the exit record.
  run: func(options: capture-options) -> result<exit-status, process-error>;

  // Streaming form: returns an owned child handle; the harness drives stdio
  // through M9 streams so output volume never grows guest memory. The three
  // stream parameters are borrowed (option<borrow<...>>) and are part of the
  // call signature, NOT fields of spawn-options. Absent `stdout`/`stderr`
  // handles mean CAPTURED-BUT-DISCARDED: the runner drains the channel into a
  // bounded buffer (over `MAX_CHILD_CAPTURE_BYTES` is a typed
  // `resource-limit`, never a silent truncation) and discards the bytes, and
  // `wait` returns empty `stdout`/`stderr` for that channel. Absent `stdin`
  // means the child reads empty stdin. There is no third behaviour.
  spawn: func(
    options: spawn-options,
    stdin: option<borrow<input-stream>>,
    stdout: option<borrow<output-stream>>,
    stderr: option<borrow<output-stream>>,
  ) -> result<child, process-error>;

  resource child {
    // Reap the child and return its exit record. Blocking, cancel-aware: on
    // run cancellation the whole subtree is torn down and this returns
    // `cancelled`.
    wait: func() -> result<exit-status, process-error>;
    // Terminate this child and its descendants. On Windows the nested job
    // carries every descendant; on Unix `kill(-child-pgid)` reaches every
    // descendant that stays in the child's process group (a daemonizing
    // descendant that calls `setsid`/`setpgid` escapes — see the teardown
    // section).
    kill: func() -> result<_, process-error>;
  }
}
```

### Executable identity (ADR-0021 D2)

1. The guest supplies an **alias**, never a path. `alias` must be non-empty, contain no path separator or NUL, and be ≤ `MAX_PROCESS_ALIAS_BYTES` (64 bytes). A violation is `denied` (never `invalid-input`): an alias identity is a **grant lookup**, not a path, so a path-shaped alias is a capability/grant mismatch — the same code the gate-3 matrix assigns to `"C:\bin\git.exe"` (identity is not a path).
2. The Host maps alias → canonical path at grant time. A missing alias is `denied` at spawn; the guest cannot probe the filesystem by trying paths.
3. If `--exec-sha256` pins the alias, the Host re-hashes the on-disk file **immediately before spawn** and a mismatch is `pin-mismatch`, never `io` and never a silent spawn (ADR-0021 §Consequences). A replaced-in-place tool therefore fails closed with a diagnostic that names the pin, not a filesystem error.
4. PATH is never consulted. The on-disk binary at the pinned path is the only reachable executable.

### Arguments are literal bytes (ADR-0021 D3)

- `argv` slots are literal. The Host never re-tokenizes, never quotes or unquotes, and never applies a shell grammar. `;`, `&&`, `|`, backticks, `$()`, backslashes and embedded newlines are all **data**.
- A leading `-` is not treated specially by the Host: whether the *tool* parses it as an option is the tool's business, and the contract records that in the child's exit status rather than trying to police it (ADR-0021 D3).
- Refusals, checked **before** any process is created (ADR-0021 D8): empty `argv` or any NUL byte → `invalid-input`; an argv count above `MAX_PROCESS_ARGV_SLOTS` (1024, matching `MAX_ARGUMENTS`, `limits.rs:6`), a slot over `MAX_PROCESS_ARGV_BYTES` (64 KiB, matching `MAX_ARGUMENT_BYTES`, `limits.rs:7`), or total argv over `MAX_PROCESS_ARGV_TOTAL_BYTES` (1 MiB, matching `MAX_TOTAL_ARGUMENT_BYTES`, `limits.rs:8`) → `resource-limit` (never a silent truncation). An alias that is not a valid alias (empty, contains a separator or NUL, over 64 bytes) is `denied`, not `invalid-input` (see §Executable identity).

### Scoped cwd

- `cwd` is resolved by the same relative-only, canonical-containment rule as `fs-read`/`fs-write` (`grants.rs:159-223`): empty means the granted root itself; `..`, absolute paths, `:` and `\` are `escape`; a symlink that leaves the root is `escape`.
- The cwd root set is the granted **write** roots: a working directory is where the child writes, so it is write-scoped. An empty write-root grant is `denied`.
- `cwd` must exist at spawn time; a missing directory is `not-found`, never an implicit `mkdir`.

### Explicit environment allowlist (ADR-0021 D4)

- A child inherits **no** environment except keys explicitly granted by `--allow-env KEY`. There is no "inherit everything" and no ambient pass-through.
- The guest supplies **key names only** (`env: list<string>`); the Host resolves each value from the host environment at spawn time. The guest therefore cannot mint an environment value — and, critically, cannot mint a secret.
- Every name in `env` must be in the `--allow-env` set; an ungranted name is `denied` **before** spawn.
- Locale, timezone and language variables (`LC_*`, `LANG`, `TZ`, `LANGUAGE`) are never passed through, so no formatting-dependent behavior can leak between hosts (ADR-0021 D4; RFC-0062 pins the same rule for guest reads).
- Secrets stay Host-owned opaque handles, extending the M12 registry (`grants.rs:115-146`, `crates/sico-http-provider/src/secrets.rs:64`): a secret value is never materialized into an argv slot, an env value, or a diagnostic string. Every byte that leaves the run still crosses the mandatory redactor (`lib.rs:515-553` takes a `&R: EventRedactor`, so no un-redacted path exists).

### Bounded capture and streaming stdio

- **Captured form (`run`)**: stdout and stderr are each capped at `MAX_CHILD_CAPTURE_BYTES` (1 MiB, the RFC-0034 log budget). One behaviour only: exceeding the bound is a typed `resource-limit` refusal — the exit record is **not** returned and no stream is truncated. A harness that needs more output uses the streaming form.
- **Streaming form (`spawn`)**: the harness supplies M9 `output-stream` handles for stdout/stderr and/or stdin `input-stream` handles, so tool output of any volume flows without growing guest memory (`wit/script-profile-v0/world.wit:43-80`: Host clamps reads to 64 KiB, writes to 1 MiB, backpressure blocks and never drops). `streams.pump` is the intended bulk idiom.
- A child that writes more than the bound while a stream handle is attached blocks on backpressure; its timeout (below) is what bounds that case.

### Exit-status record

- `exit-status.code` is the child's own OS exit status, surfaced verbatim as `s64`. It is **not** remapped onto the guest Script exit-code space: valid Script v0 guest exits are 0..=119 and host/tool outcomes 120..=127 (`wit/script-profile-v0/world.wit:20-21`). A harness that wants a non-zero guest exit must decide that itself from the record; conflating the two would let a tool's exit code silently become a harness failure class.
- **Signal encoding (`exit-status.signal`; M27 plan §4 Phase H5 / Unix)**. `exit-status` carries a `signal: option<u64>` field alongside `code`. A Unix child that exits normally has `signal = none` and `code` = the exit status. A Unix child killed by a signal has no exit status: `signal = some(n)` (n = the signal number, `WTERMSIG`, 1..=64) and `code` is UNUSED (frozen as `0`). `timed-out: true` is reserved for the per-child wall bound firing, when both `code` and `signal` are meaningless. This is what makes killed-by-SIGTERM distinct from a normal `exited-15`, which a single `code` field could not express. On the required Windows floor a signal-killed child does not occur, so `signal` is `none` there.
- `wall-ms` comes from the run's monotonic clock (RFC-0062 `clock` contract), so it is comparable and deterministic in ordering, and is never derived from host wall text or a locale-formatted timestamp.
- A child killed for timeout reaps with `timed-out: true` and the code it reaped with; the *run* additionally records a cancellation/timeout outcome through the existing `RunOutcome` taxonomy (`lib.rs:77-104`), so a timeout is never silently swallowed.

### Timeout, cancellation and tree teardown (ADR-0021 D5)

Containment is **per child**, nested inside a per-run outer boundary (ADR-0021 §Decision D5 / Option A):

- Outer boundary (per run): one Job Object per guest run on Windows (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, breakaway disabled) and one process group per guest run on Unix (`setpgid(0, 0)` at run start). On Windows the Job Object **is** the run teardown primitive: nested jobs keep every child associated with it, so closing the run job handle terminates the **entire** child tree. **On Unix the run process group is NOT the teardown primitive.** POSIX process groups are flat — a process belongs to exactly one group, so once a child is moved into its own group it is no longer a member of the run group and `kill(-run-pgid)` cannot reach it or its grandchildren; relying on it would orphan the tree when the guest is killed (ADR-0021 T5). The Unix teardown primitive is the **per-run child handle registry** instead: a bounded, deterministically-closed map of live `child` handles for the run (one per spawned child, at most `--max-child-procs` entries). Run cancellation (any `CancellationSource::{Timer, Signal, Client, Debugger, Host}`, `lib.rs:735-741`) iterates that registry and issues `kill(-child-pgid)` for **every live entry** before closing the handles, which terminates the **entire** child tree among processes that stayed in a child's group — a descendant that `setsid`/`setpgid`s itself into its own group (daemonization) escapes the group kill, and v0 accepts that residual as a known boundary, not a defect; an outstanding `wait` returns `cancelled`. This is a registry of **owned handles the runner itself created**, not the process-table scan Option B rejects, and it is already implied by Option A — `--max-child-procs` bounds the registry, so it is bounded before allocation (ADR-0021 D8).
- Inner boundary (per child): every spawned child gets its **own** Job Object (Windows **nested** jobs, Windows 8+) and its **own** process group (Unix `setpgid`). A per-child wall-clock timeout (`timeout-ms`, 0 = the `--child-timeout-ms` default, checked **before** spawn against the run's remaining wall clock) and `child.kill` terminate **exactly that child's subtree** — the nested job handle on Windows, `kill(-child-pgid)` on Unix — and siblings and the guest keep running. The `--max-child-procs` count is enforced at spawn, and `N + 1` is a typed `resource-limit` — a loop cannot fork-bomb (ADR-0021 T6). No direct child is ever left detached: on Windows the nested job carries its descendants, and on Unix the registry holds one `kill(-child-pgid)` per live child until it is reaped or torn down. A descendant that `setsid`/`setpgid`s itself into its own group is not a direct child and escapes that per-child kill — the Unix residual v0 accepts (ADR-0021 T5). **`kill(-run-pgid)` is never relied on to reach children on Unix** — it cannot, and the registry is what closes that gap.
- Fail closed: if the platform cannot create a nested job, the runner MUST refuse to enable the process capability **at startup** with a typed error — never silently degrade to run-level teardown. This is a startup precondition, **not** a new per-spawn error variant. The Windows floor is **Windows 8+** (nested Job Objects); below it the capability is unavailable, so no Windows 7-era behaviour is ever claimed.
- Two outcomes stay distinct: a child that exceeds its per-child `timeout-ms` reaps with `exit-status { timed-out: true }` and only its subtree is torn down; the run-level wall clock being exhausted (before or without a spawn) is a run-level `resource-limit`, surfaced through the `RunOutcome` taxonomy (`lib.rs:77-104`), so a timeout is never silently swallowed.
- Cancellation-tree wiring reuses the existing M10/M11 primitives verbatim: the child lifecycle does not introduce a second cancellation channel; it only adds a teardown callback to the same token.

### Determinism

- The exit record, argv, alias and cwd are all plain typed values with no host timestamps, paths, or locale text embedded, so the same harness and same child behavior produce the same JSON diagnostic across hosts (M27 gate 3 "deterministic JSON diagnostics").
- Diagnostics are bounded class strings (≤ `MAX_ERROR_MESSAGE_BYTES`, 64 KiB, `limits.rs:10`) and never contain a host path, a host error message, or a secret value.
- Ordering of `env` names is canonicalized (sorted, de-duplicated) before spawn, so two spellings of the same intent yield the same child environment.

## Syntax candidates

No Sico syntax is proposed; the surface is a host capability reached through the existing effect/resource/capability mechanism (RFC-0010, RFC-0017). Two shapes for how the harness names the executable were considered:

- **Candidate A (adopted)**: a separate `alias: string` field plus a typed `argv: list<string>`. The executable identity is a grant lookup, structurally separated from the argument vector, so a tool identity cannot be smuggled into an argument slot and vice versa.
- Candidate B: `argv[0] == alias` — a single vector whose first slot doubles as identity. Rejected: it makes identity and arguments the same syntactic class, so a wrong argv length silently changes *which program runs*, and it has no typed error slot for "identity not granted but the bytes look like a path".

The streaming/captured split is also candidate-shaped: Candidate C — a single `spawn` returning a child with no captured convenience — was rejected only because a harness cannot express "run one small tool and read its exit code" without allocating its own capture buffers. Candidate D — capture-only, no streams — was rejected because large tool output would grow guest memory, which M27 gate 3's streaming requirement explicitly forbids.

## Positive and negative cases

Positive:

- `run({ alias: "git", argv: ["-C", "repo", "status", "--porcelain"], cwd: "repo", env: ["RUSTUP_TOOLCHAIN"], timeout-ms: 0, stdin: [] })` returns `exit-status` with the child's code and bounded stdout/stderr.
- `spawn({...}, None, Some(stdout_stream), Some(stderr_stream))` then `wait()` streams a multi-hundred-MiB build log without guest RSS growth and without a `resource-limit`.
- A pinned alias whose on-disk bytes changed since the pin was recorded refuses with `pin-mismatch` and the run continues to a typed refusal.
- A child that spawns its own grandchild is torn down with its parent on run cancellation: zero orphans among processes that stayed in the child's group (ADR-0021 Validation item 1; a grandchild that `setsid`/`setpgid`s itself into its own group — daemonization — is the Unix residual v0 accepts).

Negative / refusal matrix (each is a typed, stable code — this is the frozen corpus for M27 gate 3):

| Case | Shape | Code |
|---|---|---|
| Alias not in `--allow-exec` | `"python"` unregistered | `denied` |
| Alias field looks like a path (`"C:\\bin\\git.exe"`) | identity is not a path | `denied` |
| Alias resolves to a path no longer present | deleted/moved binary | `not-found` |
| Digest pin differs from on-disk file | tampered/replaced tool | `pin-mismatch` |
| `argv` empty | no arguments at all | `invalid-input` |
| argv slot contains a NUL | binary smuggling | `invalid-input` |
| argv count `> 1024` | `MAX_PROCESS_ARGV_SLOTS + 1` | `resource-limit` |
| slot `> 64 KiB` | `MAX_PROCESS_ARGV_BYTES + 1` | `resource-limit` |
| total argv `> 1 MiB` | `MAX_PROCESS_ARGV_TOTAL_BYTES + 1` | `resource-limit` |
| shell metacharacters in a slot (`"; rm -rf /"`) | literal bytes, no shell consulted | runs as **data** (no error); asserted literal in the corpus |
| `cwd: "../outside"` | parent escape | `escape` |
| `cwd` absolute or containing `\`/`:` | absolute / Windows separator | `escape` |
| `cwd` when no write root is granted | empty write-root grant | `denied` |
| `env` names an ungranted key (`"AWS_SECRET_ACCESS_KEY"`) | env not allowlisted | `denied` |
| Env value would leak a registered secret | secret materialization | `denied` |
| Captured stdout `> 1 MiB` | `MAX_CHILD_CAPTURE_BYTES + 1` | `resource-limit` |
| Child count `> --max-child-procs` | `N + 1` concurrent spawn | `resource-limit` |
| Child exceeds its timeout | wall bound fired | `exit-status { timed-out: true }` + subtree teardown |
| Run wall clock exhausted before or without a spawn | outer run-level wall bound fired | run-level `resource-limit` |
| Run cancelled during a blocked `wait` | `CancellationSource::*` | `cancelled` |
| Host spawn/pipe failure | OS-level failure | `io` |

The `limit + 1` rows are distinct cases, not off-by-one variants: a bound of `N` must allow exactly `N` and refuse the `(N + 1)`-th, and a captured refusal must never truncate silently.

## AST and IR

No AST or IR change. The interface is a host capability consumed through the existing effect/resource path; it introduces no new value representation and no new lowering rule. The compiler core sees only the versioned WIT import and never the host implementation (AGENTS.md §3 layering; ADR-0009 adapter/runner boundary).

## Component/WIT mapping

- New WIT identity: the `process` interface in `sico:script@1.2.0`, exact import string `sico:script/process@1.2.0` (`wit/script-profile-v1/world.wit`, a draft contract — not an implementation claim).
- Capability mapping (frozen): `sico:script/process@1.2.0` → `process.spawn`, added to `capabilities_for_imports` (`lib.rs:778-819`) and admitted by `is_supported_capability` (`lib.rs:823-837`) by the implementation STEP. Until that STEP lands, the import returns `UnknownCapability` (default-deny, RFC-0017) — this RFC claims no implementation.
- **Full five-string arm set**: the world's import closure is `{fs-read@0.1.0, fs-write@0.1.0, streams@0.1.0, http@0.2.0, fs-dir@1.2.0, process@1.2.0, env@1.2.0, types@0.1.0}`. `fs-read`/`fs-write` already have `sico:script/fs-read@`/`fs-write@` prefix arms (`storage.read`/`storage.write`) and `types@0.1.0` is a types-only `continue` arm, so the implementation STEP adds **five** arms, one per remaining string: `streams@0.1.0` → `script.stdio` (capability NAME exists, `lib.rs:89`; the `streams@0.1.0` string has NO arm today), `http@0.2.0` → `network.connect` (capability NAME exists; only `http@0.1.0` is mapped, `lib.rs:794`; the `http@0.2.0` string has NO arm today), `fs-dir@1.2.0` → `storage.dir`, `process@1.2.0` → `process.spawn`, `env@1.2.0` → `env.read`. All five are **new** arms — none of the five strings is mapped by `capabilities_for_imports` today, so an implementer who adds only the three new interfaces still leaves the world refusing as `UnknownCapability` at both gates. Both gates that call `capabilities_for_imports` (`lib.rs:462` v1 build, `:743` v1 verify) refuse an unmapped string, and `fs-dir`'s `use sico:script/streams@0.1.0.{input-stream, output-stream}` pulls the streams instance into every component that consumes it, so the streams arm is needed even for an fs-dir-only harness. The frozen mapping is stated once in the `wit/script-profile-v1/world.wit` header.
- The `spawn`/`child` streaming form re-uses the `@0.1.0` `input-stream`/`output-stream` resources by `use`, so a stream value flows unchanged between `streams.pump`, `fs-dir.open-read` (RFC-0060) and `process.spawn` without a redefinition.
- The adapter (ADR-0009) links the host functions; every host call re-checks the grants and fails closed with a typed message, exactly as `fs_host.rs` does for `fs-read`/`fs-write` today.
- The Windows Job Object and Unix process-group work lives behind one seam in `runner/sico-runner` (or a dedicated host provider crate), with platform `unsafe` confined there — the same pattern as ADR-0013/ADR-0018 for native automation and rendering.

## AI evaluation

- Given a `denied` on an unregistered alias, an AI must register the alias (or drop the call), not try to pass a raw path: the interface has no path field, so the repair is discoverable from the refusal alone.
- Given a `resource-limit` on a 1.5 MiB captured stdout, an AI must switch to the streaming form rather than raising the bound blindly.
- Given a `pin-mismatch`, an AI must report the tool changed on disk, not retry spawn in a loop.
- Given the hostile-argv corpus, the correct Sico repair is unchanged — the bytes are already literal — which is the property that makes the refusal class empty for the injection case (there is no error to repair because there is no sink).

## Compatibility

- Additive in `sico:script@1.2.0` (exact import `sico:script/process@1.2.0`); `sico:script@0.1.0` components continue to link and run unchanged.
- No change to `.sapp` verification, cache identity, or the Script v0 entry/exit contract. A child's exit code is a record field, so it cannot collide with the guest exit-code taxonomy.
- The new CLI flags are all optional and default to "not granted", so an existing run is unaffected.

## Security and privacy

- Default-deny: an empty `--allow-exec` list fails closed; no executable is reachable by default (ADR-0021 D2).
- **No shell is ever consulted.** The injection surface is closed by the absence of the sink, not by filtering strings (ADR-0021 D1/T2).
- Arguments are literal bytes, NUL-free, per-slot-bounded, and never re-parsed (ADR-0021 D3/T3).
- Environment is an explicit allowlist of Host-resolved values; the guest cannot supply values or read ungranted keys; secrets remain Host-owned opaque handles and every emitted byte crosses the mandatory redactor (ADR-0021 D4/T4).
- Containment is per child, nested inside the per-run boundary: each child's own Job Object / process group teardown guarantees zero orphans for that subtree on timeout and on cancellation, and `--max-child-procs` refuses at `N + 1` so a loop cannot fork-bomb (ADR-0021 D5/T5/T6). That guarantee is exact on Windows (nested Job Object carries the whole subtree) and carries a Unix residual: the registry's `kill(-child-pgid)` reaches only processes that stayed in the child's group, so a descendant that `setsid`/`setpgid`s itself into its own group (daemonization) escapes the tree kill — v0 accepts that residual as a known boundary, not a defect.
- Everything is bounded before allocation, and every bound has a typed `limit + 1` refusal (ADR-0021 D8).

**Known v0 boundary (not a defect, needs owner awareness):** `process` authorizes the harness to *start* a binary; it does not confine that binary's own filesystem, network, or privilege use to the Sico grants, because a native child is not a Sico Store. Child-side confinement (a real OS sandbox: Windows restricted token / job isolation, Unix namespaces) is out of scope for v0 and is recorded as a revisit condition rather than silently assumed away.

## Alternatives

- **A command-string host call (`shell: func(cmd: string)`)**: rejected — it is the command-injection sink that the whole M27 security posture exists to avoid (ADR-0021 D1, T2). Not as a fallback, not behind a flag.
- **PATH-resolved execution (`"git"` found by the OS)**: rejected — non-deterministic across machines, and the way a harness picks up whatever interpreter happens to be first on the machine (ADR-0021 D2/T4).
- **Detached/background children with a detach handle**: rejected — it reintroduces orphans by construction and defeats D5.
- **Capture-only, no streaming**: rejected — large tool output would grow guest memory, contradicting M27 gate 3 and ADR-0021 D8.
- **One unified `spawn` for both forms**: rejected — the streaming form needs to hand out stream handles before the child is reaped, which the captured form's exit record cannot express.

## Validation and acceptance criteria

1. Real subprocess orchestration against host binaries (`git`, `cargo`, and a fixture helper that spawns a grandchild), asserting **zero orphan processes** and no leaked handles on timeout and on cancellation, on Windows x64 (required).
2. The hostile-argv corpus of §Positive and negative cases: `;`, `&&`, `|`, `` ` ``, `$()`, backslash-quoted strings, a leading `-`, a newline, and a NUL — each asserted to be treated as literal bytes with no shell consulted.
3. The ungranted-alias, missing-alias, ungranted-env-key, and cwd-escape corpora refuse with the exact typed codes above.
4. The `limit + 1` corpus (argv slots, slot bytes, total argv bytes, captured bytes, concurrent child count) refuses with `resource-limit` and never truncates.
5. The env-leakage corpus asserts an ungranted key is absent from the child's environment, absent from guest reads, and absent from every emitted observability byte after redaction.
6. A pinned alias whose file was replaced refuses with `pin-mismatch` (not `io`, not a silent spawn).
7. Determinism: two runs of the same harness over the same child produce byte-identical exit records and diagnostics.
8. Linux x64 / macOS only with native runner evidence (M27 plan §4 Phase H5).

## Links

- ADR-0021 (host isolation and containment D1–D8), RFC-0029 (Script profile v0), RFC-0030 (M9 streams), RFC-0034 (1 MiB logs, client cancellation), RFC-0037 (Host-owned opaque secrets), RFC-0062 (`env@1` allowlist), ADR-0009 (adapter/runner boundary), ADR-0013/ADR-0018 (minimal native adapter pattern).
- M27 plan §3 invariant 3 (no ambient shell), §4 Phase H2, §6 gate 3.
- Draft WIT: `wit/script-profile-v1/world.wit` (`sico:script@1.2.0` `process`, exact import `sico:script/process@1.2.0`) — a contract draft, not an implementation claim.
- Grounding: `runner/sico-runner/src/{grants,limits,fs_host,lib}.rs`, `crates/sico-http-provider/src/secrets.rs`, `wit/script-profile-v0/world.wit`.