# RFC-0066: Data array and dataframe contract v0 (`ndarray`, `dataframe`, `csv-io`)

> - status: accepted（owner 授权裁决 2026-12-22；does not reserve `M`/`STEP` numbers and does not block M25 v1.0 release gate；`f64`/`mean`/`std` 仍诚实保留为 reserved/deferred 直至编译器支持 `Float64`）
> - date: 2026-12-22
> - authors: autonomous-agent
> - target language/platform version: external data-ecosystem v0 (pure-Sico packages, zero host authority)
> - supersedes: nothing
> - superseded-by: -
> - depends: RFC-0029 (Script profile v0), RFC-0038 (application profile value domains), RFC-0039 (user-WIT flat value set E8017), RFC-0045 (stdlib batch 2 byte/text/collections), RFC-0063 (pure-Sico harness stdlib batch idiom)

## Summary

Freeze the deterministic, bounded, zero-authority wire formats, operator semantics, and typed refusal vocabularies for Sico's versioned data-ecosystem packages: `sico:user/ndarray@1.0.0` (Phase D1, implemented for `i64`/`u64`/`bool`), `sico:user/dataframe@1.0.0` (Phase D2 contract), and `sico:user/csv-io@1.0.0` (Phase D2 contract). All public surfaces stay strictly within the frozen v0 scalar user-WIT value set (RFC-0039 / E8017) with zero compiler or runtime patches.

## Problem

AI agents and desktop tools routinely need numeric array transformations and tabular data processing (ETL, benchmark summaries, log aggregation, statistics). Reusing general-purpose scripting runtimes brings implicit I/O authority, dynamic `object`-column coercion, silent integer overflow or `NaN` propagation, implicit broadcasting bugs, and nondeterministic floating-point reduction orders. Sico needs pure, deterministic, bounded-before-allocation data packages that fail closed with typed class strings.

## Goals and non-goals

Goals:

- Canonical, locale-independent, deterministic wire formats for `ndarray` (`SND1`) and `dataframe` (`SDF1`).
- Explicit `dtype` (`i64`, `u64`, `bool`; `f64` reserved until compiler `Float64` codegen exists), explicit shapes, and explicit `validity` bitmaps (distinguishing `null` from empty text).
- Zero host authority: callers read bytes explicitly and pass them to pure packages.
- Pre-allocation overflow and `limit+1` checks for dimensions, element counts, rows, columns, and bytes.
- Reproducible read-only Python `numpy` / `pandas` oracle verification with explicit tolerance tags (`exact-int` for v0 integer/bool operations).

Non-goals:

- No core language syntax changes, keywords, or compiler/runtime patches.
- No implicit broadcasting, silent dtype promotion, or in-place chained mutation.
- No ambient filesystem, network, clock, random, or C/DLL dependencies.
- No `f64` / `mean` / `std` runtime claim in `ndarray@1.0.0` v0 while `sico-codegen-wasm` does not emit `Float64`; `f64` is explicitly reserved and refused with `ndarray.unsupported-dtype`.

## Package identities

| Ecosystem role | Normative identity | Phase | Status |
|---|---|---|---|
| Numeric array core | `sico:user/ndarray@1.0.0` | D1 | Implemented for `i64`/`u64`/`bool` (`exact-int`); `f64` refused |
| Columnar table core | `sico:user/dataframe@1.0.0` | D2 | Contract proposed; implementation pending |
| Strict RFC 4180 CSV | `sico:user/csv-io@1.0.0` | D2 | Contract proposed; implementation pending |

## Semantics

### 1. `sico:user/ndarray@1.0.0` canonical wire format (`SND1`)

Every array value crosses the v0 flat user-WIT boundary as `Bytes` encoded with exact LF (`\n`) newlines, no trailing whitespace, and no trailing newline:

```text
SND1
dtype=<i64|u64|bool>
shape=<d0,d1,...>
data=<v0,v1,...>
```

Rules:

- **Magic line**: exactly `SND1`.
- **Dtype line**: `i64`, `u64`, or `bool`. `f64` is refused with `ndarray.unsupported-dtype`; any other token is `ndarray.invalid-input`.
- **Shape line**: comma-separated canonical unsigned base-10 integers (no leading zeros except `"0"`, no `+`/`-`), row-major order. `1 <= ndim <= MAX_NDIM`. `prod(shape)` is computed with checked multiplication before allocating or filling data.
- **Data line**: comma-separated values in row-major order (`data=` when element count is `0`).
  - `i64`: canonical signed base-10 (`0`, positive without leading zeros, negative `-...`, never `-0`), range `[-9223372036854775808, 9223372036854775807]`.
  - `u64`: canonical unsigned base-10, range `[0, 18446744073709551615]`.
  - `bool`: strictly `0` or `1`.
- **Element count**: must equal `prod(shape)` exactly.

Bounds (checked before allocation or iteration):

| Constant | Value | Overrun refusal |
|---|---|---|
| `MAX_NDIM` | `8` | `ndarray.resource-limit` |
| `MAX_ELEMENTS` | `65536` | `ndarray.resource-limit` |
| `MAX_BYTES` | `1048576` (1 MiB) | `ndarray.resource-limit` |

Exported functions (all return `Result[Bytes, Text]` or `Result[Text, Text]`):

- **Constructors / inspection**: `zeros(dtype, shape_csv)`, `ones(dtype, shape_csv)`, `arange(start, stop, step)` (1D `i64`), `from_csv(dtype, shape_csv, data_csv)`, `validate(arr)` → `"<dtype>;<shape_csv>;<count>"`.
- **Views / indexing**: `reshape(arr, new_shape_csv)`, `transpose(arr)` (2D only), `slice_1d(arr, start, stop)` (1D half-open `[start, stop)`).
- **Elementwise (no implicit broadcasting, exact same dtype & shape)**: `add`, `sub`, `mul`, `div` (truncating toward zero), `eq` (returns `bool`), `lt` (returns `bool`; refuses `bool` input).
- **Reductions & linear algebra (deterministic left-to-right row-major accumulation)**: `sum` (`"0"` on empty), `min` (refuses empty), `max` (refuses empty), `dot` (1D equal length), `matmul` (2D `(m,k) × (k,n)` with checked `m * n <= MAX_ELEMENTS`).

### 2. `sico:user/dataframe@1.0.0` canonical wire format (`SDF1`, Phase D2 contract)

Immutable columnar table encoded with exact LF newlines:

```text
SDF1
rows=<N>
cols=<M>
col=<name>|<dtype>|<validity_bits>|<escaped_values>
```

- `validity_bits`: length-`N` string of `1` (valid) / `0` (null), explicitly separating `null` from empty text `""` and numeric `0`.
- Column names must be unique, non-empty UTF-8 strings without `|`, `\r`, or `\n`.
- Pre-allocation bounds: `MAX_ROWS = 65536`, `MAX_COLS = 256`, `MAX_CELL_BYTES = 65536`, `MAX_BYTES = 1048576`.
- Reserved operators: `select`, `filter`, `with_column`, `sort`, `group_by` (`count`/`sum`/`min`/`max`; `mean` deferred with `f64`), `join` (`inner`/`left`), `drop_null`, `fill_null`.

### 3. `sico:user/csv-io@1.0.0` (Phase D2 contract)

- Strict RFC 4180 parser/encoder operating purely on `Bytes`: rejects invalid UTF-8, unclosed quotes, inconsistent column counts, oversized single cell (`> MAX_CELL_BYTES`), and oversized total payload (`> MAX_BYTES`).
- Emits deterministic LF-delimited CSV output with canonical quoting only when a cell contains `,`, `"`, `\r`, or `\n`.

## Syntax candidates

- **Candidate A (adopted)**: pure-Sico versioned `sico:user/<name>@1.0.0` packages using flat scalar/bytes/text signatures (`RFC-0039` E8017) and human-auditable canonical `SND1` / `SDF1` payloads. Zero compiler/runtime changes required.
- **Candidate B (rejected for v0)**: binary Arrow/IPC wire framing or new compiler built-in `NDArray`/`DataFrame` syntax. Rejected because it would introduce compiler/runtime ABI churn and break zero-patch consumer isolation before real workloads demand it.

## Positive and negative cases

Positive (`ndarray@1.0.0`, `exact-int` tolerance):

- `zeros("i64", "2,3")` produces a 2×3 array with six `0` entries; `ones("u64", "2,2")` produces four `1` entries.
- `arange(-3, 5, 2)` produces `[-3, -1, 1, 3]`; `arange(5, -1, -2)` produces `[5, 3, 1]`; `arange(5, 2, 1)` produces empty `shape=0`.
- `div` truncates toward zero matching `np.trunc(a / b).astype(np.int64)` for `i64` and `a // b` for `u64`.
- `matmul` on `(2,3)` × `(3,2)` matches `np.matmul` bit-for-bit on `i64` and `u64`.

Negative / refusal matrix (`ndarray@1.0.0`, exact class string on `error(...)`):

| Refusal class | Trigger examples |
|---|---|
| `ndarray.invalid-input` | Wrong magic, missing/extra line, malformed integer, leading zeros, `-0`, `step == 0`, `bool` outside `0`/`1`, element count mismatch |
| `ndarray.invalid-shape` | Empty shape, empty dimension segment, non-digit dimension |
| `ndarray.unsupported-dtype` | `dtype=f64`; `lt`/`sum`/`min`/`max`/`dot`/`matmul`/`add`/`sub`/`mul`/`div` on `bool` |
| `ndarray.dtype-mismatch` | Binary op combining `i64` and `u64` (no silent promotion) |
| `ndarray.shape-mismatch` | Binary op with unequal shapes (no implicit broadcasting); `reshape` changing element count; `transpose`/`matmul` on non-2D or incompatible inner dim; `slice_1d`/`dot` on non-1D |
| `ndarray.resource-limit` | `ndim > 8`, `prod(shape) > 65536`, `arr.len() > 1048576`, `arange` length `> 65536` |
| `ndarray.overflow` | Checked `i64`/`u64` overflow/underflow in `shape` product, `arange`, `add`, `sub`, `mul`, `div` (`I64::MIN / -1`), `sum`, `dot`, `matmul` |
| `ndarray.div-by-zero` | Zero divisor in `div` |
| `ndarray.out-of-bounds` | `slice_1d` with `start < 0`, `stop < start`, or `stop > len` |
| `ndarray.empty-reduction` | `min` or `max` on a zero-element array |

## AST and IR

None. All packages compile through the unmodified `sico` frontend, `sico-ir::lower_core`, and `sico-codegen-wasm::compile_package_component`.

## Component/WIT mapping

Every exported function stays inside the RFC-0039 E8017 flat value set (`Bool`, `I64`, `U64`, `Text`, `Bytes`, and `Result[Bytes|Text, Text]`). Structured arrays and tables remain canonical packed `Bytes` payloads; refusals remain bounded `Text` class strings.

## AI evaluation

- Typed refusal class strings distinguish shape errors, dtype mismatches, overflow, division by zero, and resource limits without requiring host-text parsing.
- Deterministic row-major accumulation and canonical serialization allow reproducible cross-run comparison against read-only Python `numpy` / `pandas` oracles.

## Compatibility

- Additive external packages; does not touch `wit/script-*`, frozen `sico-lock.json`, `selfhost/`, or M25 v1.0 release gates.
- `f64` is explicitly reserved in the `dtype` slot so a future `ndarray@1.x` or `2.0` can enable `Float64` once compiler codegen lands without breaking `i64`/`u64`/`bool` consumers.

## Security and privacy

- Zero host authority (no `fs`, `net`, `env`, `clock`, `random`, or `process` imports).
- All byte lengths, dimension counts, element counts, and checked arithmetic bounds execute before allocation or large output construction.

## Alternatives

- Implicit broadcasting and automatic `i64 -> u64 -> f64` promotion were rejected because they hide shape and signedness bugs that AI-authored harnesses should surface immediately.
- Unchecked wrapping arithmetic was rejected in favor of checked `i64`/`u64` operations returning `ndarray.overflow`.

## Validation and acceptance criteria

1. Deterministic compilation: compiling `packages/ndarray/ndarray.sico` twice produces byte-identical Component Wasm.
2. Packaging & consumer build: `.sapp` verifies under `sico_package::verify`, and `tests/end-to-end/data-ndarray-consumer.sico` compiles cleanly via `sico build --profile script-v0` against a lockfile with zero compiler patches.
3. Runtime & oracle verification: `tools/verify-ndarray-numpy-oracle.py` validates positive and hostile/limit+1 matrices on real `sico-runner` against read-only `numpy` (`tolerance=exact-int`).
4. Accepted under owner delegation on 2026-12-22 (`f64`/`mean`/`std` remain explicitly reserved and refused until `sico-codegen-wasm` emits `Float64`).

## Links

- Plan: [`docs/plans/data-array-dataframe-ecosystem.md`](../plans/data-array-dataframe-ecosystem.md)
- Precedent: [`docs/rfc/RFC-0063-harness-stdlib-batch-v0.md`](./RFC-0063-harness-stdlib-batch-v0.md)
- Implementation: `packages/ndarray/ndarray.sico`, `tests/end-to-end/data-ndarray-consumer.sico`, `crates/sico-cli/tests/ndarray_package.rs`, `tools/verify-ndarray-numpy-oracle.py`
