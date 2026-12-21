> [English](./CLI.en.md) · [中文](./CLI.md)

# CLI Arguments

Commands are split into the language tool `sico` and the application tool `sico-app`.

## `sico check`

```text
sico check [--json] <FILE|->
```

Runs syntax and static semantics. Exits `0` on success, `1` for source diagnostics, `2` for I/O or input-contract errors.

## `sico format`

```text
sico format [--check|--write] <FILE|->
```

With no option, outputs to stdout; `--check` does not modify the file; `--write` writes in place; the two are mutually exclusive.

## `sico outline`

```text
sico outline [--json] <FILE|->
```

Outputs top-level declarations in source order. The JSON schema is `sico.outline.v0`.

## `sico build`

```text
sico build [-o|--output <COMPONENT>] [--profile component-v0|script-v0] [--debug-info] <FILE|->
```

Compiles the source into a WebAssembly Component. `--profile` defaults to `component-v0`; `script-v0` produces a Script Profile Program Component (the form `sico run` uses). `--debug-info` generates a bounded debug map and build identity next to the Component, for DAP use. File input defaults to a same-named `.component.wasm`; stdin requires an explicit output path. It does not pack, sign, or execute.

## `sico run` and `sico watch`

```text
sico run [--json] [--profile script-v0|harness] [--fs-read-root PATH]... [--fs-write-root PATH]... [--allow-net HOST:PORT]... <FILE|-> [-- [ARG]...]
sico watch [--json] [--poll-ms 25] [--max-runs COUNT] [same provider grants] <FILE> [-- [ARG]...]
```

`run` compiles a Script Profile and executes it through the standalone `sico-runner`. `--profile` defaults to `script-v0`; `harness` is a **frozen preset** over that path (M27 H3): the compile path and the content-addressed compile cache (RFC-0029) are identical to `script-v0`, and authority stays explicit and default-deny (only `--fs-read-root`/`--fs-write-root`/`--allow-net` are forwarded, with no implicit or ambient grant) — suited to harness scripts orchestrated by AI agents. `watch` keeps a single runner process and only re-runs after new source compiles successfully and has been stable for 100 ms; invalid source does not replace the previous healthy generation. Each re-run has a fresh Store and resource table, and provider grants cannot be widened after process start.

With `--json`, after a successful compile and execution `sico run` prints a machine-readable `sico.run.summary.v0` execution summary on stdout: `exit_code`, `wall_ms`, `cache` (`hit`/`miss`), `stdout_bytes`/`stderr_bytes`, `stdout`/`stderr` content (capped at 1 MiB per stream, flagged by `stdout_truncated`/`stderr_truncated`, while the byte counts always reflect the true total), and `grants` (the explicit grant set). The summary carries **no** script arguments and **no** environment values; in `--json` mode guest stdout/stderr are captured into the summary instead of streaming to the terminal. Compile-time diagnostics still follow the existing rule as JSON on stderr.

Watch v0 monitors a single file using polling; it accepts no stdin source and also refuses streaming-stdin Components. `--max-runs` is primarily for automated verification and runs continuously by default.

## `sico repl`

```text
sico repl [--json]
```

Evaluates existing compile-time `Int` expressions line by line. Commands are `:history`, `:reset`, `:export PATH`, `:quit`. Each cell is at most 4 KiB, and a session holds at most 256 cells / 16 KiB of source history; failed cells do not enter the history. `:history` and `:export` recompile and re-validate all cells, and export only creates a new file, never overwriting an existing path.

REPL v0 does not support cross-cell declarations. The source top level accepts only declarations; use an explicit `function main(...)`. Unrestricted statements and `script:` blocks are refused with E1013.

## `sico test`

```text
sico test [--json] [PATH]
```

Discovers `NAME.sico` + `NAME.test.json` test pairs (recursive over directories, fixed path ordering), compiles them under the same cache identity as `sico run`, and executes them with the real `sico-runner` under default bounded limits. Every manifest field is optional, and unknown fields are rejected:

| Field | Default | Meaning |
|---|---|---|
| `stdin` | `""` | guest stdin |
| `args` | `[]` | guest arguments after `--` |
| `expect_exit` | `0` | expected exit code |
| `expect_stdout` | `""` | expected stdout bytes |

Any test failure exits `1`; a missing path, an invalid manifest, or an unavailable runner exits `2`. v0 covers the buffered profile: a Component importing `sico:script/streams@0.1.0` is judged a failure with a typed reason (the runner inherits the harness stdio).

## `sico eval`

```text
sico eval [--json] EXPR
```

Synthesizes a compile-time constant `Int` expression into a Script and evaluates it via `sico-runner`; a non-constant or invalid expression executes no code.

## `sico explain`

```text
sico explain <CODE>
```

Prints the action hint for a stable diagnostic code (e.g. `E1013`).

## `sico-runner`

A standalone runner binary (its own Cargo workspace). Called automatically by `sico run`/`sico watch`/`sico test`, and it can also execute a Program Component directly:

```text
sico-runner [--json] [--fs-read-root PATH]... [--fs-write-root PATH]... \
  [--allow-net HOST:PORT]... [--allow-endpoint scheme://HOST[:PORT]]... \
  [--allow-env KEY]... [--allow-exec ALIAS=PATH]... [--exec-sha256 ALIAS HEX]... \
  [--high-integrity] [--trusted-host-tool ALIAS]... \
  [--max-child-procs N] [--child-timeout-ms MS] \
  [--http-trust-roots FILE]... [--secret-file FILE] PROGRAM.component.wasm [-- ARGS...]
```

HTTP, environment, and subprocess capabilities deny by default; grant explicitly:

| Switch | Meaning |
|---|---|
| `--allow-net HOST:PORT` | grants one exact outbound HTTP endpoint (repeatable) |
| `--allow-endpoint scheme://HOST[:PORT]` | grants a secure endpoint (TLS trust roots apply) |
| `--allow-env KEY` | allows reading one exact environment key name (never ambient env or secrets) |
| `--allow-exec ALIAS=PATH` | grants one named executable alias (alias lookup only, shell-free literal argv) |
| `--exec-sha256 ALIAS HEX` | binds a 64-hex SHA-256 digest pin to an alias (re-hashed before every spawn) |
| `--high-integrity` | high-integrity mode: requires `--exec-sha256` on all `--allow-exec` aliases unless opted into `--trusted-host-tool` |
| `--trusted-host-tool ALIAS` | explicitly trusts an unpinned host tool alias under `--high-integrity` |
| `--max-child-procs N` | maximum concurrently live child processes per run |
| `--child-timeout-ms MS` | default per-child wall-clock timeout in milliseconds |
| `--http-trust-roots FILE` | PEM trust roots bundle, total ≤ 1 MiB (repeatable) |
| `--secret-file FILE` | secret injection registry (JSON, ≤ 64 KiB; values enter only via file, never argv) |

`sico run`/`sico watch` themselves only forward `--fs-read-root`/`--fs-write-root`/`--allow-net`; trust roots and secret injection require calling `sico-runner` directly. Guest stdin is the process stdin (≤ 8 MiB); any output other than guest stdout is machine-readable JSON diagnostics on stderr.

## `sico-app pack`

```text
sico-app pack [OPTIONS] <COMPONENT>
```

| Option | Meaning |
|---|---|
| `-o, --output <PACKAGE.sapp>` | output path |
| `--app-id <ID>` | app ID, default `dev.sico.app` |
| `--app-version <VERSION>` | app version, default `0.0.0` |
| `--sign-key <SEED_FILE>` | a file of lowercase hex for a 32-byte development seed |
| `--script` | packs as a strict-manifest v1 Script package (the composed command Component) |

## `sico-app inspect`

```text
sico-app inspect [--json] [--trusted-key <PUBLIC_KEY_FILE>] <PACKAGE.sapp>
```

Strictly verifies the package without executing it. A valid signature is shown as `development-valid-untrusted` when the matching key is not provided.

## `sico-app compose`

```text
sico-app compose [-o|--output <COMMAND.component.wasm>] <PROGRAM.component.wasm>
```

Composes a `sico:script/program@0.1.0` Program Component with a fixed-version Script Adapter into a WASI command Component; the composition is deterministic, and the output defaults to the program path with a `.command.wasm` extension. On success, stdout prints `composed <path>` and a `sico.script.compose.v0` JSON report (with SHA-256 and byte counts for adapter/program/command), and refuses to overwrite an existing artifact.

## `sico-app run`

```text
sico-app run [OPTIONS] <PACKAGE.sapp> [-- [ARG]...]
```

| Option | Meaning |
|---|---|
| `--trusted-key <FILE>` | trust the public key of a development-signed package |
| `--allow-unsigned-dev` | explicitly allow a local unsigned development package |
| `--grant <CAPABILITY>` | grant a capability the package requested, repeatable |
| `--storage-root <DIR>` | Host-owned root directory for the storage capability |
| `--runtime <WASMTIME>` | specify the Wasmtime |

Any non-empty `ARG` currently exits `2`; it is never silently dropped.

## `sico-app dev`

```text
sico-app dev [OPTIONS] <SOURCE.sico>
```

A one-command development entry point for locally trusted source. It launches the standalone `sico` compiler directly, generates a temporary Component and an unsigned development `.sapp`, then executes through the same trust/capability/Runtime gate.

| Option | Meaning |
|---|---|
| `--app-id <ID>` | temporary app ID |
| `--app-version <VERSION>` | temporary app version |
| `--compiler <SICO>` | explicit compiler path |
| `--runtime <WASMTIME>` | explicit Runtime path |
| `--grant <CAPABILITY>` | grant a requested capability, repeatable |
| `--storage-root <DIR>` | host root directory for the storage capability |
| `--keep-artifacts` | keep the temporary Component and `.sapp` |

The compiler lookup order is `--compiler`, `SICO_COMPILER`, `sico-app`'s own directory, then `PATH`. The Runtime lookup order is `--runtime`, `SICO_WASMTIME`, the installed SDK's `runtime/`, then `PATH`.

## Exit codes

`sico` language tools (`check`/`format`/`outline`/`build`/`repl` and so on):

| Code | Meaning |
|---:|---|
| 0 | success |
| 1 | source diagnostics |
| 2 | CLI, I/O, or input-contract error |

`sico-app` (`pack`/`inspect`/`run`/`dev`/`compose`):

| Code | Meaning |
|---:|---|
| 0 | success |
| 2 | CLI, I/O, package, trust, capability, or Host configuration error |
| 3 | typed domain error |
| 4 | lifecycle cancellation |
| 5 | timeout |
| 6 | resource limit or guest trap |

`sico run`/`sico test`/`sico-runner` (RFC-0029 mapping):

| Code | Meaning |
|---:|---|
| 0–119 | guest value |
| 120 | compilation diagnostics of `sico run`/`sico test` |
| 121 | CLI/IO failure |
| 122 | typed domain error (partial failure) |
| 123 | cancellation |
| 124 | timeout |
| 125 | resource limit or guest trap (including `StackLimit`) |
| 126 | launch failure |
| 127 | runner incompatibility (e.g. `sico-runner` not found) |
