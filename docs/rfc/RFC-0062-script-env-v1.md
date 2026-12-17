# RFC-0062: `sico:script/env@1.2.0` read-only allowlisted environment and clock contract

> - status: accepted (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)
> - date: 2026-12-15
> - authors: autonomous-agent
> - target language/platform version: M27 draft (package `sico:script@1.2.0`; exact import string `sico:script/env@1.2.0`)
> - supersedes: nothing (additive; `sico:script@0.1.0` untouched)
> - depends: RFC-0029 (Script profile v0), RFC-0037 (Host-owned opaque secrets), ADR-0021 (D4 explicit env allowlist, D8 bounded-before-allocation), RFC-0061 (`process@1` uses the same `--allow-env` set), `crates/sico-http-provider/src/secrets.rs`

## Summary

Freeze the M27 environment and clock mediation as the `env` interface of `sico:script@1.2.0` (exact import string `sico:script/env@1.2.0`): a harness may **read** an environment variable only when it is explicitly allowlisted (`--allow-env KEY`), may discover the canonical host platform/arch as a closed deterministic tag, and may read a monotonic clock that never goes backward within a run and is never derived from locale-formatted host text. Locale, timezone and language variables are neither readable nor pass-through, so no formatting-dependent behavior can leak between hosts (ADR-0021 D4).

## Problem

A harness needs a small, closed set of environment inputs to orchestrate toolchains — `RUSTUP_TOOLCHAIN`, `SOURCE_DATE_EPOCH`, `CARGO_HOME`, `USERPROFILE`, a `CI`/`GITHUB_ACTIONS` detector — and a monotonic clock to measure wall time and timeouts. Today none of that is representable in `sico:script@0.1.0`: the surface has no env access at all (`wit/script-profile-v0/world.wit` exposes `fs-read`, `fs-write`, `streams`, `http` only), so a harness must either hard-code platform text, or shell out to `echo $VAR`/`date` — which M27 forbids for non-allowlisted executables and which is non-deterministic and locale-dependent anyway.

The gap must be closed without reopening the two leaks that make environment mediation dangerous:

- **Ambient inheritance**: a harness reads `PATH`, `LD_PRELOAD`, `DYLD_*`, or a secret that happens to be in the environment, and either forwards it into a child or echoes it in a diagnostic (ADR-0021 T4).
- **Locale/timezone drift**: a harness formats a timestamp or parses a number using the host's locale, so the same source produces different output on different machines.

And without minting a clock that can lie: a monotonic clock contract is what makes the RFC-0061 `wall-ms` comparable and the M27 gate 3 "deterministic JSON diagnostics" claim true.

## Goals and non-goals

Goals:

- Read-only access to an explicit allowlist of environment keys, with a closed refusal for ungranted keys.
- A canonical, deterministic host platform/arch tag.
- A monotonic clock that never goes backward within a run, with an explicit resolution/epoch contract.
- No locale/timezone/language leakage into either reads or child pass-through.

Non-goals:

- **No write access, ever.** `env` is read-only in v0; there is no `set`/`unset`/`export`.
- **No ambient iteration.** There is no "list everything the host has" and no "inherit everything"; only the grant allowlist is enumerable.
- **No secret materialization.** Secret values stay Host-owned opaque handles (M12 registry); the guest never sees a value that was registered as a secret.
- **No wall-clock text, no local time, no timezone formatting.** Only the monotonic clock is exposed; `date`, `TZ`-dependent formatting and `localtime` are not.
- **No platform-conditional compilation in the language**; the tag is data, not a compile-time switch.

## Semantics

### Grant surface

The `--allow-env <KEY>` flag freezes one environment key into the per-generation allowlist (the same set RFC-0061 uses for child pass-through). An empty allowlist means the capability is not granted and every *value* read (`get`) fails closed. `list-keys` is not a value read: with an empty allowlist it returns `[]` — the granted set is empty, which is no ambient leak — while `get` on any key still fails closed with `denied`. A key is matched by exact, case-sensitive name; no prefix or wildcard matching exists. `MAX_ENV_KEY_BYTES` (256) and `MAX_ENV_VALUE_BYTES` (64 KiB) are **new host constants the implementation STEP adds to `runner/sico-runner/src/limits.rs`** — they do not exist in the tree today.

### Interface shape

The `env` interface is additive in `sico:script@1.2.0`, imported by the exact three-component string `sico:script/env@1.2.0`. `capabilities_for_imports` maps imports by **exact** import string (`crates/sico-package/src/lib.rs:800-819`), so the plan's `env@1` shorthand is shorthand for `sico:script/env@1.2.0` and a bare `env@1` is **not** a valid import string. The capability name is frozen as **`env.read`** (ADR-0021; `crates/sico-package/src/lib.rs:778-819` + `:823-837`). Monotonic time is covered here and is deliberately **not** `clock.read`: this surface cannot read wall-clock time, so `clock.read` would over-state it. The implementation STEP must add the `env.read` arm to `capabilities_for_imports` and `is_supported_capability`, as one of the **full five-string arm set** the world's import closure requires (enumerated in §Component/WIT mapping); until then the import is refused as `UnknownCapability` (default-deny, RFC-0017).

```wit
interface env {
  enum os { windows, linux, macos, unknown }
  enum arch { x86-64, aarch64, unknown }
  record platform-tag { os: os, cpu: arch }

  enum env-error {
    denied,          // the key is not in the --allow-env set (or env is not granted)
    invalid-input,   // empty key, non-UTF-8 key, key over the bound
    resource-limit,  // a granted value exceeds MAX_ENV_VALUE_BYTES
    io,              // host environment read failure (typed, no host text leaked)
  }

  // Read one allowlisted key. `denied` for an ungranted key (an explicit
  // capability gap, not "the variable is unset"); `none` for a granted key
  // that is currently unset.
  get: func(key: string) -> result<option<string>, env-error>;

  // The granted key names, sorted and de-duplicated; never the ambient set.
  list-keys: func() -> list<string>;

  // Canonical host tag, frozen once per run.
  platform: func() -> platform-tag;

  // Monotonic milliseconds since an arbitrary but fixed run-local epoch.
  // Never goes backward within a run; two successive reads never yield the
  // same value after any progress. Not wall-clock time; not locale-formatted.
  now-monotonic-ms: func() -> u64;

  // 0 at the first call in this run, then increasing: a run-local age measured
  // from that first call on the monotonic source. NOT elapsed since run start
  // (which would make the first call non-zero); never wall-clock, never
  // locale-formatted.
  elapsed-ms: func() -> u64;
}
```

### Env reads are allowlisted

1. `get(key)`:
   - `key` empty, non-UTF-8, or over `MAX_ENV_KEY_BYTES` (256) → `invalid-input`.
   - `key` not in the `--allow-env` set → `denied`. This is deliberate: an ungranted key is a *capability* gap, not "the variable is unset", so an AI can repair by granting the key rather than misreading a `none` as a missing value.
   - `key` granted but unset in the host → `none`.
   - `key` granted and set → `some(value)`. The value is UTF-8 on the guest side; a non-UTF-8 host value is surfaced as `none` with the fact recorded in the diagnostics (never a lossy conversion that could alias two values).
2. `list-keys()` returns the granted names sorted (byte-wise UTF-8) and de-duplicated. It never returns a key that was not granted, so a harness cannot probe the host environment.
3. A key registered in the M12 Host-owned secret registry (`crates/sico-http-provider/src/secrets.rs:64`) is **never** returned by `get` even if it is also allowlisted — the secret registry wins, and the read is `denied`. This keeps a secret value out of guest-visible memory by construction (ADR-0021 D4, RFC-0037).

### Platform tag

- `platform()` returns a `platform-tag` record `{ os: <os>, cpu: <arch> }`: `os` is one of `{windows, linux, macos, unknown}` and `cpu` is one of `{x86-64, aarch64, unknown}`. The tag is frozen once per prepared generation, so every call in a run returns the same value (determinism).
- `unknown` is reserved for a host that the runner cannot classify into the closed set; it is a first-class value, not an error, so a harness that supports only `windows`/`linux` matches on the two it knows and refuses the rest with its own typed diagnostic.
- The tag is derived from the runner's own compiled target (`std::env::consts`), never from a host environment variable, so an attacker or a stale `TARGET` cannot change what a harness believes the platform is.

### Clock contract

- `now-monotonic-ms` is **monotonic**: within one run, successive reads never return a smaller value, and any read after observable progress (a host call, a yield, a sleep) returns a strictly greater value. It is never derived from `SystemTime` wall text, never locale-formatted, and never affected by the host's timezone, NTP step, or clock skew.
- `elapsed-ms` is 0 at the first call and increases: a run-local age measured from that first call on the same monotonic source. It is deliberately NOT "elapsed since run start" — that would make the first call non-zero and break determinism tests that key on it. Two successive reads with no intervening progress may return the same value (monotonic, not strictly increasing, in the idle case).
- Resolution: both return whole milliseconds on a source that has at least millisecond resolution.
- The epoch is run-local and arbitrary: a harness must treat the value as an **interval** (subtract two reads), never as an absolute timestamp. `now-monotonic-ms` values are not comparable across runs.
- The RFC-0061 `exit-status.wall-ms` and any `--child-timeout-ms` accounting use this same monotonic source, so child wall time and harness time share one clock (ADR-0021 D5 "not depend on host clock skew").

### No locale / timezone leakage

- `LC_*`, `LANG`, `LANGUAGE`, `TZ` are not readable and not enumerable, and RFC-0061 forbids passing them to a child. A harness therefore cannot make its own behavior locale-dependent through `env`.
- Number/date formatting in the harness stdlib (RFC-0063 `sico/json` canonical emit) is locale-independent by construction; the `env` contract simply makes it impossible to *reintroduce* locale dependence through the environment.

### Bounds

Every refusal is checked before the value is copied into guest memory (ADR-0021 D8): key length ≤ `MAX_ENV_KEY_BYTES` (256), value length ≤ `MAX_ENV_VALUE_BYTES` (64 KiB) with a `resource-limit` refusal when a granted value exceeds it (a value larger than that is a typed `resource-limit`, never a silent truncation), and `list-keys` bounded by the allowlist size (≤ 1024 keys).

## Syntax candidates

No Sico syntax is proposed; the surface is a host capability reached through the existing effect/resource mechanism. Two shapes were considered:

- **Candidate A (adopted)**: `get(key) -> result<option<string>, env-error>` with a closed `env-error`. The three-way distinction (`denied` / `none` / `some`) is exactly what an AI needs to repair a harness: a `denied` names the missing grant, a `none` names an unset variable, a `some` is the value.
- Candidate B: `get(key) -> string` with a sentinel for "unset" and a separate `denied` boolean. Rejected: it conflates "unset" with "missing authority", which is the two-reasons-one-code failure mode that makes AI repair guesswork.

## Positive and negative cases

Positive:

- `get("RUSTUP_TOOLCHAIN")` returns `some("1.100.0-x86_64-pc-windows-gnu")` when allowlisted.
- `get("CI")` returns `none` when allowlisted but unset in the host.
- `list-keys()` returns the sorted allowlisted set, never ambient keys.
- `platform()` returns `{ os: windows, cpu: x86-64 }` on the required host; `now-monotonic-ms()` never goes backward across a run.

Negative / refusal matrix (each is a typed, stable code — this is the frozen corpus for M27 gate 3):

| Case | Shape | Code |
|---|---|---|
| `get` on a key not in `--allow-env` | ungranted key | `denied` |
| `get` on an empty key | empty string | `invalid-input` |
| `get` on a key over 256 bytes | `MAX_ENV_KEY_BYTES + 1` | `invalid-input` |
| `get` on a key that is a registered Host secret | secret registry wins | `denied` |
| `get` on a granted key whose value is > 64 KiB | `MAX_ENV_VALUE_BYTES + 1` | `resource-limit` |
| `get` on a non-UTF-8 host value | lossy conversion refused | `none` (fact recorded in diagnostics, no alias) |
| `list-keys` when env is not granted | empty allowlist | returns `[]` (no ambient leak) |
| `platform`/`now-monotonic-ms` on an unclassifiable host | closed-set fallback | `unknown` tag / monotonic still guaranteed |

## AST and IR

No AST or IR change. The interface is a host capability consumed through the existing effect/resource path; it introduces no new value representation and no new lowering rule. The compiler core sees only the versioned WIT import and never the host implementation (AGENTS.md §3 layering; ADR-0009 adapter/runner boundary).

## Component/WIT mapping

- New WIT identity: the `env` interface in `sico:script@1.2.0`, exact import string `sico:script/env@1.2.0` (`wit/script-profile-v1/world.wit`, a draft contract — not an implementation claim).
- Capability mapping (frozen): `sico:script/env@1.2.0` → `env.read`, added to `capabilities_for_imports` (`lib.rs:778-819`) and admitted by `is_supported_capability` (`lib.rs:823-837`) by the implementation STEP. Until that STEP lands, the import returns `UnknownCapability` (default-deny, RFC-0017) — this RFC claims no implementation.
- **Full five-string arm set**: the world's import closure is `{fs-read@0.1.0, fs-write@0.1.0, streams@0.1.0, http@0.2.0, fs-dir@1.2.0, process@1.2.0, env@1.2.0, types@0.1.0}`. `fs-read`/`fs-write` already have `sico:script/fs-read@`/`fs-write@` prefix arms (`storage.read`/`storage.write`) and `types@0.1.0` is a types-only `continue` arm, so the implementation STEP adds **five** arms, one per remaining string: `streams@0.1.0` → `script.stdio` (capability NAME exists, `lib.rs:89`; the `streams@0.1.0` string has NO arm today), `http@0.2.0` → `network.connect` (capability NAME exists; only `http@0.1.0` is mapped, `lib.rs:794`; the `http@0.2.0` string has NO arm today), `fs-dir@1.2.0` → `storage.dir`, `process@1.2.0` → `process.spawn`, `env@1.2.0` → `env.read`. All five are **new** arms — none of the five strings is mapped by `capabilities_for_imports` today, so an implementer who adds only the three new interfaces still leaves the world refusing as `UnknownCapability` at both gates. Both gates that call `capabilities_for_imports` (`lib.rs:462` v1 build, `:743` v1 verify) refuse an unmapped string, and `fs-dir`'s `use sico:script/streams@0.1.0.{input-stream, output-stream}` pulls the streams instance into every component that consumes it, so the streams arm is needed even for an fs-dir-only harness. The frozen mapping is stated once in the `wit/script-profile-v1/world.wit` header.
- The `env` grant set is the **same** `--allow-env` set that RFC-0061 uses for child pass-through, so one flag governs both read and inherit; a harness cannot grant a key for reading and be surprised it is (or is not) inherited.
- The adapter (ADR-0009) links the host functions; every call re-checks the allowlist and fails closed with a typed message.

## AI evaluation

- Given a `denied` on `get("DATABASE_URL")`, an AI must add `--allow-env DATABASE_URL` (or drop the read) — the refusal names the exact grant gap, so the repair is one flag.
- Given `none` on a granted key, an AI must treat it as "unset on this host" and branch, not retry with another spelling.
- Given the platform tag, an AI must match on `windows`/`linux` and refuse `unknown` with its own typed diagnostic rather than assume `else` is one of the two.

## Compatibility

- Additive in `sico:script@1.2.0` (exact import `sico:script/env@1.2.0`); `sico:script@0.1.0` components continue to link and run unchanged.
- The new flag is optional and defaults to "not granted", so an existing run is unaffected.
- No change to `.sapp` verification, cache identity, or the Script v0 entry/exit contract.

## Security and privacy

- Read-only, allowlist-only: no ambient environment is reachable, and no key can be written (ADR-0021 D4/T4).
- Secrets are excluded by construction (M12 registry wins over the allowlist), so a secret value never enters guest-visible memory, an argv slot, an env value, or a diagnostic string.
- Locale/timezone/language keys are never readable and never passed to a child, so no formatting-dependent behavior can leak between hosts.
- Every refusal is a bounded typed code (≤ 64 KiB message, `limits.rs:10`) that never echoes a host value or a host path.

## Alternatives

- **Ambient env inheritance** (a child or guest sees the whole host environment): rejected — it is the exact leak the M27 posture forbids, and it lets a harness find `PATH`/`LD_PRELOAD`/secrets by iteration (ADR-0021 T4).
- **`get` returning `option<string>` with no `denied`** (ungranted key reads as `none`): rejected — it hides the capability gap as a data value, which makes an AI report "variable missing" instead of "grant missing" and guess at the wrong repair.
- **Exposing wall-clock/local time**: rejected — non-deterministic across hosts and timezones, contradicting M27 gate 3 determinism; the monotonic contract is the only clock a deterministic harness needs.
- **Compile-time platform conditional**: rejected — it puts host identity in the type system, which the compiler core must never depend on (AGENTS.md §3 layering); a runtime tag is the correct boundary.

## Validation and acceptance criteria

1. `get`/`list-keys` against a real host with a real `--allow-env` set: granted keys return values, ungranted keys return `denied`, and `list-keys` never contains an ungranted key, on Windows x64 (required).
2. The secret-exclusion corpus: a key registered in the M12 secret registry is never returned by `get`, even when also allowlisted.
3. The locale corpus: `LC_*`, `LANG`, `LANGUAGE`, `TZ` are not readable, not enumerable, and never appear in a child environment (verified jointly with RFC-0061's env-leakage corpus).
4. The monotonic corpus: across a run that does real work (host calls, sleeps), `now-monotonic-ms` never goes backward and `elapsed-ms` starts at 0.
5. The platform corpus: the tag is frozen per run and matches the compiled target, never an ambient variable.
6. Linux x64 / macOS only with native runner evidence (M27 plan §4 Phase H5).

## Links

- ADR-0021 (D4 explicit env allowlist, D8 bounded-before-allocation), RFC-0037 (Host-owned opaque secrets), RFC-0061 (`process@1` shares the `--allow-env` set), RFC-0029 (Script profile v0), ADR-0009 (adapter/runner boundary).
- M27 plan §1 gap 3 (env/clock contracts), §4 Phase H2, §6 gate 3.
- Draft WIT: `wit/script-profile-v1/world.wit` (`sico:script@1.2.0` `env`, exact import `sico:script/env@1.2.0`) — a contract draft, not an implementation claim.
- Grounding: `crates/sico-http-provider/src/secrets.rs`, `runner/sico-runner/src/limits.rs`, `runner/sico-runner/src/lib.rs` (`CancellationSource`, monotonic epoch deadline).

## Implementation status (append-only clause, added 2026-12-16)

This clause records **implementation status only**. It adds no contract, changes no
semantic, and freezes nothing new: RFC-0062 remains accepted exactly as recorded at the
header above (owner directive 2026-12-15), and §"AST and IR" (`:151-154`) and
§"Syntax candidates" (`:122-127`) remain true. The ruling it transcribes was
**delegated by the owner to the tower on 2026-12-16** and recorded by the tower
(audit trail: [`docs/evidence/m27/step-0739-env-source-binding-ruling.md`](../evidence/m27/step-0739-env-source-binding-ruling.md)).

**Current status: no function of this interface has a source binding today.** The tiers
below are the target implementation order, not an implementation claim; every function
is still unreachable from compiled Sico source (the capability arm `env.read` and the
runner's `link_env` registration exist, but no `.sico` source can produce the import —
see `docs/reports/m27-host-reachability-audit.md`, pending merge, tip `12a1e62`).

> **Status annotation, added 2026-12-17.** The "no function ... today" sentence above
> was accurate when written on 2026-12-16 and is kept verbatim; it is **superseded for
> the clock pair** since M40 (STEP-0741) landed. Two of the five functions now have a
> source binding: a real `.sico` source calling `sico.env.now_monotonic_ms` and
> `sico.env.elapsed_ms` passes `sico check` and `sico build --profile script-v0`, and
> the produced Component validates and imports exactly `sico:script/env@1.2.0` with the
> two wire functions `now-monotonic-ms` and `elapsed-ms`, each `func() -> u64`
> (evidence: [`docs/evidence/m27/step-0741-env-s1-clock-intrinsics.md`](../evidence/m27/step-0741-env-s1-clock-intrinsics.md);
> the reachability audit it implements is merged at
> `docs/reports/m27-host-reachability-audit.md` §4 S1). The other three —
> `get` / `list-keys` / `platform` — remain **typed refusals** (`E2031
> UNRESOLVED_CALL_TARGET`), so the interface is **partly reachable**, not wholly
> unreachable: the clock pair is bound from source, the other three are not. This
> annotation records implementation status only: it adds no contract, changes no
> semantic, re-numbers nothing, and leaves the RFC accepted exactly as recorded at
> the header above.

### Source bindings: no flattening, sequence around RFC-0056

`option<string>` is **not** flattened to `Text` with `""` = `none` (the RFC-0055 picker
precedent). `wit/script-env-v0/env.wit:67-96` defines `none` as "granted key currently
unset" while the empty string is a legal environment value, so aliasing them is
semantic drift (AGENTS.md §3, 禁止语义漂移降级). The `env-error` enum comment makes the
same distinction normative: `denied` is a capability gap, `none` is "unset on this
host". `get` therefore binds natively as `Result[Option[Text], EnvError]` with the
`env-error` enum declared in source with the pinned shape — exactly the RFC-0056 D5
precedent (`runner/sico-runner/tests/ui_source.rs:1-30`).

No function is blocked on RFC-0056: `Option[T]`, `some(expr)`, `none` and
`case some(x)` / `case none` are **source constructs today** (RFC-0056 D4/D5,
implemented by STEP-0632) — evidence at `tests/end-to-end/script-ui-window.sico:121-132`
(`case some(ev)` / `case none` on `sico.ui.poll_event()`),
`crates/sico-semantics/src/checker.rs:3546-3561` (`some(x) -> Option[payload]`),
`crates/sico-codegen-wasm/src/script_emit.rs:1544-1571` and `:2337-2360` (Option
layout), `runner/sico-runner/tests/ui_source.rs:1-30` (compiled-from-source,
end-to-end).

### Per-function source-binding tier and slice order

| Slice | Function | Source binding form | Slice exit test (compiled-from-source e2e) |
|---|---|---|---|
| S1 | `now-monotonic-ms`, `elapsed-ms` | `U64` (u64; smallest of the five) | monotonic never goes backward across a run; `elapsed-ms` is 0 at the first call and increases; S1 also establishes the canonical `env_instance()` + import wiring pattern the later slices reuse |
| S2 | `list-keys` | `List[Text]` | sorted granted set returned; `[]` with an empty allowlist; never an ungranted key |
| S3 | `get` | `Result[Option[Text], EnvError]` (pinned-shape `env-error` enum, RFC-0056 D5) | `denied` ungranted / secret-registry key; `none` granted-but-unset and non-UTF-8 value; `some(value)` granted-and-set — highest-value function |
| S4 | `platform` | record of enums (`os` / `cpu`) — the implementer must first confirm the source declaration shape for enum-typed record fields | tag frozen per run and matching the compiled target; `unknown` is a first-class value, never a silent alias |

Every slice needs a compiled-from-source end-to-end test. While a function is
unimplemented the frontend gives a **typed refusal** — never a silent non-import and
never a text alias.