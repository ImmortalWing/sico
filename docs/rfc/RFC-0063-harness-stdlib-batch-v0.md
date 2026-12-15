# RFC-0063: Harness standard library batch v0 (`json`, `path-glob`, `regex-lite`, `digest-diff`)

> - status: accepted (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)
> - date: 2026-12-15
> - authors: autonomous-agent
> - target language/platform version: M27 draft (pure-Sico packages, zero host authority)
> - supersedes: nothing (additive; no host surface, no WIT identity)
> - depends: ADR-0021 (D7 linear-time regex, D8 bounded-before-allocation), RFC-0029 (Script profile v0), RFC-0038 (application profile value domains), RFC-0045 (stdlib batch 2 byte/text/collections idiom), RFC-0052-A1 (the `sico:user/<name>@<version>` package-identity convention), RFC-0047 (record types), RFC-0056 (payload enums)

## Summary

Freeze the four pure-Sico harness standard-library packages that make Sico a first-choice harness language once the host capabilities of RFC-0060/0061/0062 exist: `json` (typed parse, pointer/path lookup, canonical emit), `path-glob` (cross-platform normalized relative paths and deterministic glob matching), `regex-lite` (a fixed linear-time NFA subset with a typed refusal at compile time for every construct that needs backtracking), and `digest-diff` (SHA-256 verification and structured line-diff/summary). All four are pure packages: they import no host authority, hold no ambient filesystem or environment access, and **narrow, never widen** (AGENTS.md §3).

## Problem

M27's premise is that an AI can *repair* a harness from a typed refusal. The host interfaces of RFC-0060/0061/0062 supply authority; they do not supply ergonomics. A harness still needs to:

- parse and emit JSON deterministically (harness reports, `--json` summaries, MCP-style records);
- normalize and match paths/globs across Windows and Unix (`src/**/*.sico`, `build/out/*.log`);
- scan logs and build output with a regex that *cannot* be made exponential by an adversarial input;
- verify a digest and produce a structured diff/summary.

Today an AI reaches for a host regex engine or hand-rolled scanning — one of which is the ReDoS vector (ADR-0021 T7) and the other is unbounded (ADR-0021 D8). The batch is what turns "can call the host" into "writes harnesses correctly".

## Goals and non-goals

Goals:

- A deterministic, locale-independent JSON subset with canonical emission and typed parse refusals.
- Cross-platform, normalized relative-path and glob handling with no host wildcard expansion (glob is a *matcher*, not a *directory enumerator* — enumeration stays in `fs-dir@1.2.0`, RFC-0060).
- A regex subset that is guaranteed linear in the input, with every backtracking construct a **typed refusal at pattern-compile time**, never a slow match.
- SHA-256 verification and a bounded, structured line-diff/summary.

Non-goals:

- **No arbitrary-regex engine.** Full PCRE/RE2/regex crate semantics are out of scope by construction; `regex-lite` refuses unsupported constructs rather than approximating them.
- **No network, no filesystem, no clock, no random.** The packages are pure; any host effect must come from the RFC-0060/0061/0062 interfaces.
- **No YAML/XML/TOML.** JSON is the harness interchange format.
- **No numeric beyond the Sico value domains** (RFC-0038): no arbitrary-precision decimals, no lossy float formatting tricks.
- **No unbounded memory**: every parse/scan is bounded before allocation (ADR-0021 D8).

## Package identities

The M27 plan writes `sico/json`, `sico/path-glob`, `sico/regex-lite`, `sico/digest-diff`. Following the repository's existing package-identity convention (exact three-component names, e.g. `sico:script/ui@1.0.0`, `crates/sico-package/src/lib.rs:91`; and the `sico:user/<name>@<version>` convention, RFC-0052-A1/RFC-0053), the normative v0 identities are:

| Plan shorthand | Normative identity | Kind |
|---|---|---|
| `sico/json` | `sico:user/json@1.0.0` | pure package |
| `sico/path-glob` | `sico:user/path-glob@1.0.0` | pure package |
| `sico/regex-lite` | `sico:user/regex-lite@1.0.0` | pure package |
| `sico/digest-diff` | `sico:user/digest-diff@1.0.0` | pure package |

These four identities use the existing `sico:user/<name>@<version>` convention, which needs **zero compiler or runtime patches**: package resolution, `use` and `.sapp` verification already accept `sico:user` package names, so the packages are consumable today. That claim is only true because the **public signatures are flattened to the frozen v0 user-WIT value set** (RFC-0039; `crates/sico-semantics/src/resolver.rs:520-560`, E8017): a versioned `sico:user/<name>@<version>.0.0` interface accepts only scalar parameters (`Bool`/`I64`/`U64`/`Text`/`Bytes`) or one level of `List[Text]`, and returns that are level-1, `Unit`, or `Result[level1|Unit|Bool, scalar]`; records, enums, resources and enum-typed errors are refused (E8017, `resolver.rs:277-289`). The frozen v0 surfaces are therefore scalar-in/scalar-out: every structured value crosses the boundary as a **canonical packed `Bytes` value**, and every refusal is a **bounded `Text` class string** from a closed vocabulary. Records and enums remain **internal representation details**, never part of a public signature — the same repair RFC-0050 A1 made for the record/enum-outside-the-value-set defect (accepted, STEP-0330) and RFC-0052 A1 applied by withdrawing `sico:user/ui@1`. The plan's `sico:stdlib` namespace is a **future option only**: introducing it requires a named compiler/runtime change (new namespace handling in package resolution plus `.sapp` manifest acceptance), and this RFC deliberately does not claim it. `sico:stdlib` and a new `sico:harness` are both listed as **owner-ratification items** in §Validation and acceptance criteria, item 6.

## Semantics

Every public signature below is scalar-in/scalar-out and within the frozen v0 user-WIT value set (E8017, `resolver.rs:520-560`): parameters are scalar or one level of `List[Text]`, and a return is level-1, `Unit`, or `Result[level1|Unit|Bool, scalar]`. Structured values cross the boundary as a canonical packed `Bytes` value; every refusal is a bounded `Text` class string from the closed vocabulary in §Negative matrix. No record, enum, resource or compiled-pattern type is part of a public signature — those are internal representation details, exactly as RFC-0050 A1 froze the record/enum surfaces to scalars.

### `sico:user/json@1.0.0`

- **Parse**: `parse(data: Bytes) -> Result[Bytes, Text]` — a strict JSON subset (object, array, string, number-as-`Int`, `bool`, `null`) over raw bytes; ok = the canonical packed value, err = a bounded class string (e.g. `json.invalid-input`) carrying the byte offset as text, never a truncated-then-guessed value.
- **Boundedness (ADR-0021 D8)**: input bytes, nesting depth, and key count are all checked **before** allocation; the depth bound and `limit + 1` are distinct class strings (`json.resource-limit`), never a silent truncation, never a stack overflow on 100000 nested brackets.
- **Number discipline**: JSON numbers are accepted only if they round-trip exactly into the Sico `Int` domain (RFC-0038); a number that cannot be represented is `json.invalid-input` at that byte offset. No lossy widening, no exponent surprise.
- **Canonical emit**: `emit(value: Bytes) -> Result[Bytes, Text]` — stable key ordering (byte-wise UTF-8 on object keys), deterministic separators, no floating-point formatting, so the same packed value always emits the same bytes. This is what makes harness `--json` summaries reproducible (M27 gate 3 "deterministic JSON diagnostics") and locale-independent by construction (RFC-0062).
- **Pointer/path lookup**: `get(data: Bytes, pointer: Text) -> Result[Bytes, Text]` over `/a/b/0/c` style JSON pointer segments. A missing segment is `json.pointer-missing` and a malformed pointer is `json.pointer-malformed` — both class strings, never a `none` (which would conflate missing with absent) and never a panic on a wrong depth.

### `sico:user/path-glob@1.0.0`

- **Normalize**: `normalize(path: Text) -> Result[Text, Text]` — cross-platform relative-path normalization (`.` dropped, `..` resolved within the input, separators unified to `/`). Absolute-path and separator-escape input is `path-glob.invalid-input`, matching the `fs-dir@1.2.0` scoped discipline (RFC-0060).
- **Glob match**: `matches(pattern: Text, path: Text) -> Result[Bool, Text]` — `*`, `**`, `?`, and `[...]` against a normalized relative path, returning `Bool`. Matching is **deterministic and bounded**, and `**` never implies a host directory walk: it is a pure string matcher over a path string, so a harness must enumerate with `fs-dir.walk` (RFC-0060) and then match — authority and matching stay separated, and globbing can never escape the grant.
- Deterministic in the same ordering contract as RFC-0060 (byte-wise UTF-8), so the same path set matches identically on every host.
- Non-goals: no `Path.exists`, no `Path.read`, no symlink awareness — those are `fs-dir@1.2.0` concerns.

### `sico:user/regex-lite@1.0.0`

- **Compile**: `compile(pattern: Text) -> Result[Bytes, Text]` — parse the pattern into the packed NFA representation (ok = `Bytes`). A construct that requires backtracking is refused **before any input is scanned** with `regex-lite.unsupported-construct`. The packed NFA is an internal value, never a public type.
- **Match**: `matches(re: Bytes, input: Bytes) -> Result[Bool, Text]` — run the packed NFA over the input bytes and return `Bool`.
- **Linear-time NFA subset (ADR-0021 D7)**: concatenation, alternation, `.` (excluding a newline by default), bounded `*`/`+`/`?`, **bounded repetition `{n}` / `{n,}` / `{n,m}`** (`{n}` and `{n,m}` have their repeat count ≤ 4096 — a pure-Sico constant in the `regex-lite` package; `{n,}` bounds only its **lower** count `n` ≤ 4096, its upper side being a plain loop like `+`), character classes, anchors `^`/`$`, and grouping. Bounded repetition is **not** backtracking: it expands to a fixed chain of NFA states at compile time, so it stays linear (the positive corpus `^error: E[0-9]{4}$` is this form). A quantifier nested inside another quantifier still counts toward the unbounded-nesting refusal: `(a{0,}){0,}` is refused for the **nesting**, not for the `{0,}`. The engine is an explicit NFA with a work queue over the pattern states and the input positions, bounded by an explicit state/step budget.
- **Complexity contract**: matching is **O(n · m)** in input length `n` and pattern state count `m`, with `m` fixed at compile time. There is no exponential path because no backtracking exists.
- **Typed refusal at compile time** for every construct that requires backtracking (the frozen corpus for M27 gate 4 / ADR-0021 T7):

| Refused construct | Shape | Reason |
|---|---|---|
| Backreferences | `\1`…`\9`, `\g<name>` | requires backtracking over prior matches |
| Lookaround | `(?=…)`, `(?!…)`, `(?<=…)`, `(?<!…)` | requires non-local look |
| Possessive / atomic quantifiers | `*+`, `++`, `?+`, `.*+`, `(?|…)` | backtracking control |
| Unbounded quantifier nesting | `(a+)+`, `(a*)*`, `(a{0,}){0,}` | exponential blowup — the **nesting** of quantifiers is refused; bounded repetition `{n}`/`{n,}`/`{n,m}` on its own (`{n}`/`{n,m}` counts ≤ 4096, `{n,}` lower count ≤ 4096) is in the accepted subset, §Semantics |
| Conditionals / code / recursion | `(?(…)…)`, `(?R)`, `(?1)` | backtracking/non-local |
| Named-group capture with reuse | `\k<name>` | backreference semantics |

- A pattern that fails the subset is refused **before any input is scanned**, with the `regex-lite.unsupported-construct` class string naming the offending construct class — so an AI repairs the *pattern*, not the input (ADR-0021 T7: "an AI writes `(a+)+b` to scan a log file").
- The step/state budget is an additional runtime bound: a pattern that is expressible but would exceed the budget reports `regex-lite.resource-limit` rather than hanging. The hostile `(a+)+b` pattern cannot be expressed at all.
- No capture-group-count guarantee beyond the pattern's own groups; no submatch back-reference, no substitution engine.

### `sico:user/digest-diff@1.0.0`

- **SHA-256 verification**: `sha256(data: Bytes) -> Result[Text, Text]` — the SHA-256 digest as a 64-hex-char `Text`, checked by the harness against a known digest. The digest is computed in the guest (pure), so verification needs no host authority — this is the same primitive that pins content-addressed caches and that RFC-0061's `--exec-sha256` pin uses host-side.
- **Structured line-diff / summary**: `diff(a: Bytes, b: Bytes) -> Result[Bytes, Text]` — a deterministic, bounded LCS-based line diff over two inputs, returning the canonical packed diff (ok = `Bytes`, carrying the `{ added, removed, common, hunks }` shape as an internal packed value) under an explicit line-count and total-byte bound (bounded before allocation; `limit + 1` is `digest-diff.resource-limit`).
- Deterministic: identical inputs produce identical diffs on every host; no host timestamp, no locale, no line-ending normalization surprise (CRLF vs LF is a deliberate, documented decision: both are normalized to LF before diffing, so a CRLF-authored file and its LF twin diff identically).
- No binary diff, no semantic diff: v0 is line-oriented and bounded.

## Syntax candidates

No Sico syntax is proposed. These are packages consumed through the existing source-module/`use` mechanism (RFC-0039), exactly as the other `sico:user/<name>@<version>.0.0` packages are consumed (RFC-0052-A1) — zero syntax growth, zero compiler-core change, and therefore no new host dependency in the compiler crates (AGENTS.md §3 layering, ADR-0009).

- **Candidate A (adopted)**: four separate small packages with narrow, typed surfaces. The harness language stays composable: a harness uses `json` without taking on `regex-lite`.
- Candidate B: one umbrella package (`sico:user/stdlib@1.0.0`) holding all four interfaces. Rejected: it couples a fast-changing regex subset to a stable JSON contract, forces consumers to import the whole surface, and violates the repository's existing small-package convention (RFC-0045, RFC-0050, RFC-0052).

## Positive and negative cases

Positive:

- `json.parse(r#"{\"a\":[1,2],\"b\":null}"#.bytes())` returns a packed value whose `emit` is byte-identical on every host.
- `path-glob.matches("src/**/*.sico", "src/a/b/c.sico")` is `true`; `path-glob.matches("src/*.sico", "src/a/b.sico")` is `false`.
- `regex-lite.compile("^error: E[0-9]{4}$")` returns a packed NFA; matching a hostile log is linear.
- `digest-diff.sha256(bytes) == digest` verifies; the diff of two 1000-line files returns a bounded packed value under the line bound.

Negative / refusal matrix (the frozen corpus for M27 gate 4; each refusal is a bounded `Text` class string, not an enum):

| Package | Case | Refusal class |
|---|---|---|
| `json` | truncated object, missing brace | `json.invalid-input` at the byte offset |
| `json` | nesting depth `> MAX_HARNESS_JSON_DEPTH` (frozen 256, a pure-Sico constant homed in the `json` package) | `json.resource-limit` (`limit + 1`, no stack overflow) |
| `json` | trailing data after a complete value | `json.invalid-input` (unknown/trailing refused) |
| `json` | number not representable as `Int` | `json.invalid-input` (no lossy widening) |
| `json` | duplicate/unknown-key handling | `json.invalid-input` (stable), never silent |
| `json` | pointer segment missing | `json.pointer-missing` (never conflated with absent) |
| `json` | malformed pointer | `json.pointer-malformed` |
| `path-glob` | absolute path input | `path-glob.invalid-input` (matches `fs-dir@1.2.0` scoped discipline) |
| `path-glob` | `\` separator or `:` in a path | `path-glob.invalid-input` |
| `regex-lite` | `\1` backreference | `regex-lite.unsupported-construct` at compile time |
| `regex-lite` | `(?=…)` lookaround | `regex-lite.unsupported-construct` |
| `regex-lite` | `(a+)+` nested quantifier | `regex-lite.unsupported-construct` (ADR-0021 T7) |
| `regex-lite` | expressible pattern over a huge input exceeding the step budget | `regex-lite.resource-limit` (never a hang) |
| `digest-diff` | input line count `> MAX_DIFF_LINES` (frozen 8192, a pure-Sico constant homed in the `digest-diff` package) | `digest-diff.resource-limit` (`limit + 1`) |

Both frozen values are pure-Sico constants homed in their own packages (`sico:user/json@1.0.0`, `sico:user/digest-diff@1.0.0`); they add no runner change and no host constant — consistent with §Package identities, where a runner-side home would contradict the pure-package claim.

## AST and IR

No AST or IR change. These are pure packages with no new public value representation beyond scalars, lists and the canonical packed `Bytes` value; records and enums remain internal implementation details and are never part of a public signature (RFC-0047 records and RFC-0056 payload enums exist in the language, but this surface deliberately does not expose them across the versioned-interface boundary — the frozen v0 user-WIT value set refuses them, E8017). The compiler core gains no dependency and no host access; consuming them changes nothing about lowering or the boundary validator (AGENTS.md §3).

## Component/WIT mapping

- **No WIT identity.** These are pure-Sico packages: no host interface, no adapter, no runner change, no grant. That is deliberate — a stdlib helper that minted authority would break the "helpers narrow, never widen" rule (AGENTS.md §3).
- Where a package needs bytes from or to the host, it composes the RFC-0060 `fs-dir@1.2.0` interface (`open-read`/`open-write` + `streams.pump`) rather than importing any filesystem access of its own.
- Consequently the package consumer tests are zero-compiler-patch: the M27 gate 4 "consumed cleanly" criterion is satisfiable with no compiler or runtime change.

## AI evaluation

- Given a `json` refusal at a byte offset, an AI must fix the *input* (a missing brace), not the parser.
- Given a `regex-lite` refusal on `(a+)+b`, an AI must restructure the pattern into the supported subset (the refusal names the construct class, so the repair is discoverable), and must not fall back to a host regex engine.
- Given a `digest-diff.resource-limit` on a large file, an AI must stream through `fs-dir@1.2.0` instead of loading both files.
- The repair loop is the property: every refusal in these packages points at a construct or a bound, never at an ambiguous runtime state.

## Compatibility

- Additive: new packages, no change to existing packages, no change to `sico:script@0.1.0`, no change to the compiler core, and no change to `.sapp` verification or cache identity.
- Versioned independently (`@1.0.0`), so a future `regex-lite` subset change can bump without moving `json`.

## Security and privacy

- **ReDoS is closed at compile time**: every backtracking-capable construct is a typed refusal, and the runtime step budget is a backstop (ADR-0021 D7/T7). The adversarial `(a+)+b` case cannot be expressed and cannot hang.
- **Bounded before allocation**: JSON depth, key counts, argv-style string bounds, diff line counts and digest bounds are all checked before allocation; `limit + 1` is a distinct typed refusal (ADR-0021 D8).
- **No authority**: the packages read nothing from the host, write nothing, and touch no environment, so they cannot leak a secret or escape a grant.
- **Deterministic emission**: canonical JSON and normalized paths are locale- and host-independent, so two runs on two hosts produce byte-identical output (M27 gate 3).

## Alternatives

- **Embedding a full regex crate in the host**: rejected — it reintroduces ReDoS via a host engine the harness cannot reason about, and gives the compiler/host a dependency the language contract does not need (ADR-0021 D7).
- **A single umbrella package holding all four interfaces**: rejected (see §Syntax candidates) — coupling a fast-changing subset to a stable contract is the wrong blast radius.
- **Glob as a directory enumerator**: rejected — it would fuse matching with enumeration and let a pattern implicitly reach the host; `fs-dir.walk` + `path-glob.matches` keeps authority and matching separate (RFC-0060).
- **Full JSON number fidelity (floats, exponents)**: rejected in v0 — it reintroduces locale-dependent formatting and non-determinism; `Int`-only with a typed refusal is the honest bound.

## Validation and acceptance criteria

1. Consumer tests for all four packages run with **zero compiler or runtime patches** (M27 gate 4 "published/consumed cleanly").
2. The ReDoS adversarial corpus rejects the backtracking constructs at pattern-compile time and reports the correct construct class; and an expressible-but-budget-exceeding scan returns `regex-lite.resource-limit` rather than hanging.
3. The JSON corpus (truncated, deep-nested, trailing, non-`Int` number) refuses with the exact typed codes and never overflows the stack on `MAX_HARNESS_JSON_DEPTH + 1` nesting (frozen 256, a pure-Sico constant homed in the `json` package).
4. The path-glob corpus asserts determinism across a Windows-authored and a Unix-authored path set (same matches, same order).
5. The digest-diff corpus asserts byte-identical diffs and emits on two hosts over the same inputs.
6. **Owner ratification items**:
   - the v0 namespace is fixed to the existing `sico:user/<interface>@<version>.0.0` (zero compiler/runtime patches); `sico:stdlib` and a new `sico:harness` are future options only, each requiring a named compiler/runtime change, so ratification is needed only if the owner wants that change now;
   - the closed `regex-lite` subset table (which constructs are refused and which are accepted), since it is the frozen line between "expressible" and "refused";
   - the JSON number policy (`Int`-only, refuse non-representable).

## Links

- ADR-0021 (D7 linear-time regex, D8 bounded-before-allocation), RFC-0029 (Script profile v0), RFC-0038 (value domains), RFC-0045 (stdlib batch idiom), RFC-0047 (records), RFC-0052/0053 (`sico:user/<name>@<version>` identity convention), RFC-0060 (`fs-dir@1.2.0` for the bytes these packages consume), RFC-0039 (source modules / `use`).
- M27 plan §4 Phase H3, §6 gate 4.
- Note: this RFC introduces **no** WIT identity, so it has no entry in `wit/script-profile-v1/world.wit`; it is pure Sico package surface.