# RFC-0060: `sico:script/fs-dir@1.2.0` scoped directory and streaming file contract

> - status: accepted (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)
> - date: 2026-12-15
> - authors: autonomous-agent
> - target language/platform version: M27 draft (package `sico:script@1.2.0`; exact import string `sico:script/fs-dir@1.2.0`)
> - supersedes: nothing (extends `sico:script@0.1.0` fs-read/fs-write/streams compatibly)
> - depends: RFC-0029 (Script profile v0), RFC-0030 (M9 streams), ADR-0021 (host isolation and containment D1–D8), `runner/sico-runner/src/grants.rs` `scope_path`/`resolve_read`/`resolve_write`, `runner/sico-runner/src/limits.rs` `MAX_FS_PATH_BYTES`/`MAX_FS_FILE_BYTES`/`MAX_CHANNEL_BYTES`

## Summary

Freeze the M27 scoped-directory host interface as the `fs-dir` interface of `sico:script@1.2.0` (exact import string `sico:script/fs-dir@1.2.0`): scoped directory listing, `stat`, `mkdir-all`, `remove-file`, `rename`, a bounded recursive `walk`, and streaming file `open-read`/`open-write` handles that reuse the M9 `streams` resources to lift the 8 MiB single-buffer ceiling without unbounded guest RAM. Every operation re-uses the existing default-deny, canonical-containment, symlink-escape-refusal posture of `sico:script@0.1.0` fs grants (ADR-0021 D1–D8) and adds typed `limit + 1` refusals.

## Problem

An AI-authored harness needs to audit a repository tree, summarize logs, or stage build output. The current surface cannot do it:

- `fs-read` has only `read`/`exists`; `fs-write` has only `write` (`wit/script-profile-v0/world.wit:30-41`).
- Every file is read into one `Vec<u8>` capped at `MAX_FS_FILE_BYTES == 8 MiB` (`fs_host.rs:25-26`), so a 40 MiB build log or a 20 MiB corpus cannot be processed at all, and no `stat` exists to discover that before attempting the read.
- There is no way to enumerate a directory, so a harness must shell out to `ls`/`find` — which M27 explicitly forbids for non-allowlisted executables and which is non-deterministic and platform-specific anyway.
- A harness cannot create a directory tree, remove a stale file, or rename a file, so "prepare and clean a work area" has to go through a shell.

The interface must close this gap while keeping every byte and every path below a granted root, deterministically ordered, and bounded before allocation.

## Goals and non-goals

Goals:

- Scoped, deterministic directory enumeration and metadata under the existing read/write root grants.
- Recursive walk with explicit entry-count and depth bounds and symlink-escape refusal.
- Streaming file read and write handles through M9 `streams`, so volumes above 8 MiB process under bounded guest RSS.
- Typed refusal classes for every negative case, including `limit + 1`.

Non-goals:

- No ambient full-filesystem access, no `..`-escape, no absolute paths, no path search, no wildcard expansion in the host (glob is a stdlib concern, RFC-0063).
- No file *content* mutation beyond `open-write`/`remove-file`/`rename`; no advisory locking, no permissions/chmod, no mtime writing, no directory *deletion* (no `remove-dir`/`remove-tree`) in v0 — deleting a tree is deliberately out of scope because it is the most destructive operation and has no v0 consumer.
- No cross-root rename, no rename into a root that is not granted, no symlink *creation*.
- No follow of symlinks out of the granted root; no hidden escape hatch.
- No `Path`/`glob`/`regex` in the host — those stay in the stdlib.

## Semantics

### Interface shape

The `fs-dir` interface is additive in `sico:script@1.2.0` (exact import string `sico:script/fs-dir@1.2.0`; the plan's `fs-dir@1` is shorthand for it). It does **not** replace `fs-read@0.1.0`/`fs-write@0.1.0`/`streams@0.1.0`; those identities stay valid and unmodified (the compatibility profile). `sico:script@1.2.0` re-uses the `@0.1.0` `streams` resources for the streaming handles, so `fs-dir` never redefines a stream type.

The `sico:script@1.1.0` slice is deliberately **skipped**: it is reserved for the M28 U0 additive-minor `ui@1.1.0` package (M28 branch), which materialises as `sico:script@1.1.0` containing `interface ui`. Two WIT packages cannot share one id with different interface sets, so this profile's additive minor is `1.2.0` — the gap is intentional, not a typo.

The capability name is **frozen** as `storage.dir` (ADR-0021; mapped by exact import string in `crates/sico-package/src/lib.rs:778-819` `capabilities_for_imports`, admitted by `:823-837` `is_supported_capability`). It subsumes the reads `open-read` performs inside the granted roots, so a guest holding `storage.dir` does not additionally need `storage.read`. The implementation STEP must add the `storage.dir` arm to both functions, as one of the **full five-string arm set** the world's import closure requires (enumerated in §Component/WIT mapping); until then the import is refused as `UnknownCapability` (default-deny, RFC-0017).

```wit
// package sico:script@1.2.0
interface fs-dir {
  use sico:script/streams@0.1.0.{input-stream, output-stream};
  enum entry-kind { file, directory, symlink }
  record dir-entry { name: string, kind: entry-kind }

  record list-options { max-entries: u64 }

  record file-info {
    kind: entry-kind,
    size: u64,
  }

  record walk-options {
    max-entries: u64,
    max-depth: u64,
    follow-symlinks: bool,   // default false; Host still verifies containment
  }
  record walk-entry {
    relative-path: string,   // relative to the walk root, '/' separated
    kind: entry-kind,
    size: u64,
  }

  // Errors: see the refusal matrix; every failure is a bounded typed code.
  list-entries: func(dir: string, options: list-options) -> result<list<dir-entry>, dir-error>;
  stat: func(path: string) -> result<file-info, dir-error>;
  mkdir-all: func(path: string) -> result<_, dir-error>;
  // Directories are never removed in v0; a directory target (empty or not)
  // is `not-directory`, so the empty-directory case has a code.
  remove-file: func(path: string) -> result<_, dir-error>;
  rename: func(from-path: string, to-path: string) -> result<_, dir-error>;
  walk: func(root: string, options: walk-options) -> result<list<walk-entry>, dir-error>;

  // Streaming handles reuse M9 streams (bounded read ≤ 64 KiB, write ≤ 1 MiB,
  // backpressure, cancel-aware). open-read on a path above the grant root or
  // a symlink that escapes is a typed refusal before any handle exists.
  open-read: func(path: string) -> result<input-stream, dir-error>;
  // open-write is create-if-missing + truncate-existing, never append; a
  // directory target is `not-directory`.
  open-write: func(path: string) -> result<output-stream, dir-error>;
}
```

### Path grammar and resolution

`fs-dir` extends the **accepted** RFC-0029 path grammar (relative, no parent components, no drive letters, no backslashes, 4 KiB limit) to subdirectories, and it does not change `fs-read`/`fs-write` semantics: `fs-dir` is a scoped superset *inside* the granted root, and every path it accepts would also be expressible for `fs-read`/`fs-write`.

Every path is resolved by the same rule as `fs_read`/`fs_write` today (`grants.rs:159-223`):

1. Empty path or path longer than `MAX_FS_PATH_BYTES` (4 KiB, `limits.rs:15`) → typed refusal. The bound applies to the whole guest-supplied path string, before any component is touched. An empty path is `invalid-input` and is **not** the root spelling.
2. **The granted root spelling is `.`** for every operation. A path of exactly `.` addresses the granted root itself: a bare `.` lists or walks the root's own children, `stat(".")` reports the root, and `open-read(".")` is `not-directory` because the root is a directory. On the write operations `.` means the root as source/target: `mkdir-all(".")` is idempotent success (the root already exists), `remove-file(".")` is `not-directory` (it is a directory, and v0 removes no directory), and `rename(".", x)` takes the root as the source. So `.` survives normalization and never collapses to an empty path, which means the frozen positive case `list-entries(".", { max-entries: 100 })` resolves to the granted read root rather than being refused. `.` and `""` are therefore different inputs with different outcomes.
3. Split the remaining components; any component that is not `Normal` (i.e. `..` is a refusal, `RootDir`/`Prefix` are refusals) → typed refusal; an interior `.` is tolerated and dropped (`build/sub/./deep.log` ≡ `build/sub/deep.log`). **No parent components, no drive letters, no absolute paths.**
4. **Separators**: the guest writes `/` as the only separator. The Host normalizes it to the native separator before the OS call, so `build/sub` and `build/sub/deep.log` work on every platform. A `\` *inside* a component is refused (it is a Windows separator and therefore an escape vector); `:` is refused likewise. Both refusals are the RFC-0029 discipline, not a new rule.
5. The cleaned relative path is joined below a granted root; the candidate is canonicalized and must `starts_with(root)`.
6. A symlink/reparse point that makes the canonical path land outside the granted root → typed refusal (ADR-0021 T1, D6). `walk` verifies this component by component.
7. **Containment is enforced by the open itself, not only by a pre-check.** For a create-if-missing `open-write` (or any operation whose target does not exist at check time) the final component cannot be canonicalized — only the parent chain can — so the OS open MUST be **no-follow on the final component** (or open-then-verify, or a reparse-safe create): a link/reparse point planted at the final component after the parent check cannot redirect the write out of the root. A check-then-open window is a typed `escape` refusal, never a write (ADR-0021 T1). `mkdir-all` resolves its final component no-follow the same way.

`list-entries`/`stat`/`walk` use the **read** roots; `mkdir-all`/`remove-file`/`rename`/`open-write` use the **write** roots. `rename` resolves its paths against the **first** granted write root (`resolve_write` uses `roots.first()`, `grants.rs:208`) — the same rule `fs-write` uses today; multi-root addressing is not a new behavior. An empty grant list means the capability is not granted and the call fails closed with the existing `not granted` class. `fs-read.read`/`exists` and `fs-write.write` keep their exact current semantics, including the `resource-limit: file exceeds 8 MiB` / `content exceeds 8 MiB` refusals (`fs_host.rs:25-26,43-44`).

### Payload and entry bounds

| Bound | Value | Source | `limit + 1` outcome |
|---|---|---|---|
| Path length | 4 KiB | `MAX_FS_PATH_BYTES`, `limits.rs:15` | `resource-limit` (or `invalid-input` for empty) |
| Buffered read/write payload | 8 MiB | `MAX_FS_FILE_BYTES == MAX_CHANNEL_BYTES`, `limits.rs:9,16` | `resource-limit` (buffered profile unchanged) |
| `list-entries`/`walk` entries | `min(options.max-entries, MAX_FS_DIR_ENTRIES)` | guest-specified, absolutely capped at `MAX_FS_DIR_ENTRIES` = 4096 (added to `runner/sico-runner/src/limits.rs` by the implementation STEP — the constant does not exist there today) so a walk cannot grow without bound | `resource-limit`, never a truncation |
| `walk` depth | `options.max-depth` | guest-specified | **none** — a directory at `max-depth` is listed but not descended; the walk succeeds (a normal stop, not a refusal) |
| `walk` relative-path length | 4 KiB | `MAX_FS_PATH_BYTES` | `resource-limit` |
| Streaming read chunk | ≤ 64 KiB per call | M9 `streams`, `world.wit:58-61` | Host clamps; never a refusal |
| Streaming write chunk | ≤ 1 MiB per call | M9 `streams`, `world.wit:64-68` | Host clamps; backpressure blocks |

Nothing is allocated before its bound is checked (ADR-0021 D8), so `limit + 1` is a distinct typed refusal rather than a silent truncation — **except `walk` `max-depth`, which is a guest-specified stop condition, not an input bound, and has no `limit + 1` refusal at all** (a directory at `max-depth` is listed and not descended; see the `walk` depth row above).

### Determinism

- `list-entries` returns entries ordered by the (byte-wise, UTF-8) `name`; `walk` returns entries ordered lexicographically by `relative-path` so the same tree yields the same result on every run and on every platform. A directory entry whose host name is not representable as UTF-8 (possible on Unix; unpaired surrogates on Windows) is a typed `io` refusal for the whole call — never a lossy replacement character, never a partial listing — so the listing is deterministic across hosts.
- A `walk` never re-reads the directory while it iterates: the entry snapshot is taken once per directory level, then sorted. This keeps a concurrent mutation from producing a non-reproducible ordering (the result may still be a typed `io` error if a directory disappears, never a partial or shuffled listing).
- `file-info.size` is the plain file length in bytes; `stat` on a directory returns `size: 0` (a directory's size is filesystem-dependent and deliberately not surfaced). No mtime, atime, ctime, uid/gid or permissions are exposed in v0 — those are non-deterministic across hosts and have no v0 consumer.

### `walk` bounds

- `max-entries`: the total number of entries returned across the whole walk. At `max-entries + 1`, the walk stops and returns a typed `resource-limit` refusal — it never truncates silently (ADR-0021 D8, repository limit discipline). The host also caps the total absolutely at `MAX_FS_DIR_ENTRIES` (4096; added to `limits.rs` by the implementation STEP — the constant does not exist there today), so a guest cannot request an unbounded walk.
- `max-depth`: number of directory levels below the walk root. Level 0 is the root's direct children; a directory at `max-depth` is listed but **not** descended, and the walk succeeds — this is a normal stop, not a refusal (a deeper tree does not change the outcome).
- `follow-symlinks: false` (default): a symlink is reported as `kind: symlink`, but is never followed and never yields a `walk-entry` for its target. With `follow-symlinks: true`, each symlink target is resolved component by component; the walk **fails closed** on the first entry that escapes the granted root or is unreadable, returning a typed `dir-error` — never a silent skip and never a partial listing.
- Path length: every produced `relative-path` is ≤ `MAX_FS_PATH_BYTES`; a path that would exceed it is a typed refusal.

### Streaming open

- `open-read` returns an M9 `input-stream`; the path resolution and containment check happen at `open` time, so an escaping path is `dir-error::escape` at open and no handle exists. The returned stream reads without re-checking containment (`stream-error` has no `escape` class). Each `read` is bounded (Host clamps to 64 KiB) and cancel-aware, and EOF is an empty list, never an error.
- `open-write` returns an M9 `output-stream`; the write root and parent containment are checked at `open` time, and the parent must already exist (no implicit directory creation — `mkdir-all` is the explicit primitive). `open-write` is **create-if-missing + truncate-existing**, never append; a directory target is `dir-error::not-directory`. Writes are bounded at 1 MiB per call with backpressure; a single write CALL is all-or-error (a refusal returns the typed code and no partial bytes for that call).
- **`open-write` is NOT atomic across its lifetime.** The truncate happens at `open`, so a stream that fails mid-way leaves a partially written file. "All-or-error" describes a single write call, not the stream. A harness that needs an all-or-nothing file writes to a temporary path and then `rename`s it over the target (same volume: atomic); `rename` is the documented all-or-error primitive, and `open-write` is deliberately the unbuffered one.
- The 8 MiB single-buffer ceiling of `fs-read.read`/`fs-write.write` is **not** removed: the buffered profile stays the compatibility surface, and the streaming handles are the way to move volumes above it. A harness that needs > 8 MiB uses `open-read`/`open-write` (and `streams.pump`), never an enlarged buffer.

### Error taxonomy

`dir-error` is a closed enum with a bounded message:

```wit
enum dir-error {
  denied,        // the capability (read/write root) is not granted
  escape,        // path leaves the granted scope (.., absolute, `:`/`\`, symlink out)
  not-found,     // no such file/directory below the granted root
  not-directory, // a path expected to be a directory is a file, or vice versa
  exists,        // rename/mkdir target already exists where the contract forbids it
  invalid-input, // empty path, non-UTF-8 path, bad option value
  resource-limit,// entry count / path length / size bound exceeded (incl. limit+1);
                 // max-depth is a normal stop, never a refusal
  cancelled,     // the run cancellation token fired during a blocked host call
  io,            // host IO failure (typed, no host text leaked)
}
```

- The message is a short bounded diagnostic (≤ 64 KiB, consistent with `MAX_ERROR_MESSAGE_BYTES`), never a path and never host text.
- `cancelled` and `io` mirror the M9 stream error taxonomy (`streams` `stream-error`), and `resource-limit` mirrors the existing `resource-limit: file exceeds 8 MiB` refusal shape.

## Syntax candidates

No Sico syntax is proposed. The interface is a host-capability surface reached through the existing effect/resource/capability mechanism (RFC-0010, RFC-0017) and the Script profile. The two candidate shapes for how a harness script reaches it are:

- **Candidate A (adopted, existing idiom)**: the `sico:script/fs-dir@1.2.0` imports are declared as a granted capability in the `.sapp` manifest / run grant, and the script calls the functions through the standard effect dispatch, exactly as `fs-read`/`http` are consumed today. **Zero new syntax** — that is syntax-only: the *authority* is a new, explicitly-granted capability per interface (here `storage.dir`), not an extension of an existing one.
- Candidate B: new `scope`/`dir` sugar that hides the grant. Rejected: it adds syntax and hides the authority boundary, which is the opposite of what a harness-authoring model needs.

## Positive and negative cases

Positive:

- `list-entries(".", { max-entries: 100 })` returns the sorted direct children of the granted read root.
- `mkdir-all("build/sub")` creates `build` and `build/sub` below the write root; a second call is a no-op success (idempotent, matching `mkdir -p`), not an error.
- `stat("log.txt")` returns `{ kind: file, size: 42 }`.
- `walk("src", { max-entries: 1000, max-depth: 8, follow-symlinks: false })` returns the sorted bounded tree.
- `open-read("large.log")` then `streams.pump(input, output)` moves a 40 MiB file without guest RSS growth and without a `resource-limit`.
- `remove-file("stale.tmp")` and `rename("a.tmp", "b.tmp")` succeed below the write root.

Negative / refusal matrix (each is a typed, stable code — this is the frozen corpus for gate 2):

| Case | Shape | Code |
|---|---|---|
| No read/write grant | empty grant list | `denied` |
| `../etc/passwd` | parent escape | `escape` |
| `/absolute/path` | absolute path | `escape` |
| `sub\file` or `sub:file` | Windows separator / colon | `escape` |
| Symlink inside root → outside | canonical containment | `escape` |
| Link/reparse planted at the final component after the parent check (`open-write`) | create-if-missing final-component swap | `escape` |
| Non-UTF-8 path byte sequence | invalid input | `invalid-input` |
| Empty path | empty string | `invalid-input` |
| `.` (granted-root spelling) | the root itself | no error — `list-entries`/`stat`/`walk` address the root; `open-read(".")` is `not-directory` |
| `mkdir-all(".")` | the root already exists | idempotent success (no error) |
| `remove-file(".")` | the root is a directory | `not-directory` (v0 removes no directory) |
| `open-write(".")` | the root is a directory | `not-directory` (a directory target is `not-directory`) |
| `rename(".", x)` | the root as source | the root resolves as the source (a target that exists is `exists`; cross-device is `io`) |
| `list-entries` on a file, or `stat` on a missing path | wrong kind / missing | `not-directory` / `not-found` |
| `mkdir-all` where a file exists | kind conflict | `exists` |
| `remove-file` on a directory (empty or not) | v0 forbids dir deletion | `not-directory` |
| `rename` to an existing path | target exists | `exists` |
| `walk` with `max-entries = N` on an `N + 1` entry tree | entry bound | `resource-limit` |
| `walk` deeper than `max-depth` | normal stop | no error — the directory at `max-depth` is listed and not descended |
| Path longer than 4 KiB | path bound | `resource-limit` |
| Directory entry whose name is not representable as UTF-8 (Unix; unpaired surrogates on Windows) | `dir-entry.name: string` cannot represent it | `io` (whole call refused; never a replacement char) |
| Cancellation during a blocked `read` | M10/M11 token | `cancelled` |
| Directory disappears mid-walk | race | `io` |

The `limit + 1` entries are distinct cases, not off-by-one variants: `max-entries: N` must produce `N` entries and refuse only when the tree actually has more; the refusal must not truncate.

## AST and IR

No AST or IR change. The interface is a host capability consumed through the existing effect/resource path; it introduces no new value representation, no new `Int` semantics, and no new lowering rule. The compiler core sees only the versioned WIT import and never the host implementation (AGENTS.md §3 layering).

## Component/WIT mapping

- New WIT identity: the `fs-dir` interface in `sico:script@1.2.0`, imported by the exact three-component string `sico:script/fs-dir@1.2.0`. This matches the repository's accepted convention — `capabilities_for_imports` maps imports by **exact** import string (`crates/sico-package/src/lib.rs:800-819`), and the existing `sico:script/ui@1.0.0` is the same shape (`lib.rs:91`). The plan's `fs-dir@1` is shorthand for `sico:script/fs-dir@1.2.0`; a bare `fs-dir@1` would never match `capabilities_for_imports` and is **not** a valid import string. WIT has no per-interface version, so the package version is the version carrier.
- Capability mapping (frozen): `sico:script/fs-dir@1.2.0` → `storage.dir`, added to `capabilities_for_imports` (`lib.rs:778-819`) and admitted by `is_supported_capability` (`lib.rs:823-837`) by the implementation STEP. Until that STEP lands, the import returns `UnknownCapability` (default-deny, RFC-0017) — this RFC claims no implementation.
- **Full five-string arm set**: the world's import closure is `{fs-read@0.1.0, fs-write@0.1.0, streams@0.1.0, http@0.2.0, fs-dir@1.2.0, process@1.2.0, env@1.2.0, types@0.1.0}`. `fs-read`/`fs-write` already have `sico:script/fs-read@`/`fs-write@` prefix arms (`storage.read`/`storage.write`) and `types@0.1.0` is a types-only `continue` arm, so the implementation STEP adds **five** arms, one per remaining string: `streams@0.1.0` → `script.stdio` (capability NAME exists, `lib.rs:89`; the `streams@0.1.0` string has NO arm today), `http@0.2.0` → `network.connect` (capability NAME exists; only `http@0.1.0` is mapped, `lib.rs:794`; the `http@0.2.0` string has NO arm today), `fs-dir@1.2.0` → `storage.dir`, `process@1.2.0` → `process.spawn`, `env@1.2.0` → `env.read`. All five are **new** arms — none of the five strings is mapped by `capabilities_for_imports` today, so an implementer who adds only the three new interfaces still leaves the world refusing as `UnknownCapability` at both gates. Both gates that call `capabilities_for_imports` (`lib.rs:462` v1 build, `:743` v1 verify) refuse an unmapped string, and `fs-dir`'s `use sico:script/streams@0.1.0.{input-stream, output-stream}` pulls the streams instance into every component that consumes it, so the streams arm is needed even for an fs-dir-only harness. The frozen mapping is stated once in the `wit/script-profile-v1/world.wit` header.
- The buffered `fs-read`/`fs-write` and the `streams` resources remain at `@0.1.0` identities; `fs-dir` imports the `@0.1.0` `streams` resource types rather than redefining them, so a `streams` value flows unchanged between `fs-dir.open-read` and `streams.pump`.
- The adapter (ADR-0009) links the host functions; every host call re-checks the grants and fails closed with a typed message, exactly as `fs_host.rs` does for `fs-read`/`fs-write` today.

## AI evaluation

The interface is evaluated by whether an AI can repair a harness script from a typed refusal alone. The acceptance probes:

- Given `../etc/passwd` and a `escape` refusal, an AI must produce a root-relative path without reading host docs.
- Given a `resource-limit` on a 41-entry walk at `max-entries: 40`, an AI must either raise the bound or narrow the walk, not guess at truncation.
- Given a `denied` on `remove-file`, an AI must recognize the capability is ungranted and request it, not fall back to `process.run("rm", ...)` (which is itself ungranted).

## Compatibility

- Additive in `sico:script@1.2.0` (exact import `sico:script/fs-dir@1.2.0`); `sico:script@0.1.0` components continue to link and run unchanged.
- The 8 MiB buffered cap is retained; streaming is the only way to exceed it, and only with an explicit open.
- No change to `.sapp` verification, cache identity, or the Script v0 entry/exit contract.

## Security and privacy

- Default-deny: empty grants fail closed; nothing ambient is reachable (ADR-0021 D6).
- Symlink escape is refused at each component, not just at the final canonical path, so a `walk` cannot be redirected mid-iteration (ADR-0021 T1).
- Paths are never echoed in diagnostics; the `dir-error` message is a bounded class string.
- Entry counts, path bytes and file sizes are all bounded before allocation (ADR-0021 D8); `limit + 1` is a typed refusal, never a silent truncation — **except `walk` `max-depth`, which is a guest-specified stop condition, not an input bound, and has no `limit + 1` refusal at all** (a directory at `max-depth` is listed and not descended; the walk succeeds).
- No mtime/permissions are exposed, so two hosts with different clocks or ACLs still produce identical results for the same tree.

## Alternatives

- **Ambient directory access** (host resolves any path): rejected — the entire M27 premise is that an AI-authored harness must not hold ambient filesystem authority (M27 plan §5 non-goals).
- **Shelling out to `ls`/`find`/`xargs`**: rejected — it reintroduces command injection (ADR-0021 T2) and non-determinism, and is not allowlisted by default.
- **A single `read-dir` returning one flattened snapshot**: rejected — a harness needs `stat`, `mkdir`, `remove`, `rename`, and streaming, and a single call cannot bound a large tree without a depth/entry contract.
- **Raising the buffered cap instead of streaming**: rejected — it trades bounded RSS for convenience and would let a guest allocate arbitrarily (ADR-0021 D8).
- **`remove-tree`/recursive delete in v0**: rejected — no v0 consumer, and it is the highest-blast-radius operation on this surface.

## Validation and acceptance criteria

1. `list-entries`/`stat`/`mkdir-all`/`remove-file`/`rename`/`walk` all pass against the real `sico-runner` on a fixture tree below a granted read/write root (positive corpus).
2. The hostile corpus in §Positive and negative cases passes with the exact typed codes, on Windows x64 (required) — and Linux x64 only with native runner evidence (M27 plan §4 Phase H5).
3. The `limit + 1` corpus (41-entry walk at `max-entries: 40`) refuses with `resource-limit` and never truncates; a walk deeper than `max-depth` succeeds by listing the directory at `max-depth` and stopping.
4. The symlink-escape corpus (Windows reparse point; Unix symlink where claimed) refuses with `escape`.
5. The streaming corpus moves a > 8 MiB file under bounded RSS with `streams.pump` and produces no `resource-limit`.
6. Determinism: two runs over the same fixture tree produce byte-identical listings and walks.

## Links

- ADR-0021 (host isolation and containment D1–D8), RFC-0030 (M9 streams), RFC-0029 (Script profile v0), ADR-0009 (adapter/runner boundary).
- M27 plan §4 Phase H0/H1 and §6 gate 2.
- Draft WIT: `wit/script-profile-v1/world.wit` (`sico:script@1.2.0` `fs-dir`, exact import `sico:script/fs-dir@1.2.0`) — a contract draft, not an implementation claim.
- Grounding: `runner/sico-runner/src/{grants,fs_host,limits}.rs`, `wit/script-profile-v0/world.wit`.