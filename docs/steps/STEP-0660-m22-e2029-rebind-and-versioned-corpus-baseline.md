# STEP-0660: M22 E2029 same-name rebinding repair and versioned Script corpus baseline

> - status: implementation + local verification complete; W3-b remains open
> - date: 2026-11-27
> - phase: M22 W3-b prerequisite repair and corpus governance
> - evidence level: internal-fixture (Windows x64 MSVC)
> - gate impact: none; M22 overall NO-GO, gate 2 PARTIAL, gates 3/6/7 NO-GO
> - authorization: user requested execution of the repair/rebasing recommendations; no commit/push authorization

## 1. Objective

Repair the false E2029 rejection of `tests/end-to-end/for-loop-collections.sico`, re-run the complete 235-entry Script build corpus, and establish a reproducible versioned baseline without overwriting the frozen v0 manifest.

This step does not claim W3-b closure. It separates a real Rust semantic defect from the independent guest-component parity work and preserves the historical frozen oracle.

## 2. Diagnosis

The failing use was not a read after `end for`. It was the body of a second, independent loop that reused the same binding name:

```sico
for k in m3:
  ...
end for

for k in s2:
  set out = sico.text.concat(out, k)
end for
```

The pre-fix CLI reported:

```text
E2029 tests/end-to-end/for-loop-collections.sico:44:37 name k is not in scope after its for-loop end; bind into an outer variable with set before the loop closes
```

RFC-0059 requires the second loop's `k` to be in scope. The implementation retained closed names in `escaped_for_bindings: BTreeSet<String>` but did not clear the old marker when a later loop reused the name. The earlier conclusion that this source was a legitimate scope refusal was therefore incorrect.

## 3. Implementation

### 3.1 Scoped binding stack

`crates/sico-semantics/src/lib.rs` now tracks active for bindings as `BTreeMap<String, Vec<Option<Type>>>`. Each stack entry records the outer local shadowed by that loop binding.

- Entering a `for` clears a stale escaped marker only when no same-name loop is active, then pushes the shadowed local type.
- Closing a `for` restores the shadowed outer local when one exists.
- If no outer local exists, closing removes the local and marks the name escaped.
- A later ordinary `let` or pending `let` clears a stale escaped marker when no loop of that name is active.

This preserves the original E2029 read-after-end rejection and the RFC-0059 for-only scope refinement. The IR lowering channel already removed loop cells correctly and was not changed.

### 3.2 Regression pins

`crates/sico-semantics/tests/semantic_properties.rs` adds:

- `sequential_for_bindings_can_reuse_the_same_name`
- `let_can_rebind_a_name_after_its_for_loop_closed`

Both failed with E2029 before the implementation change. Existing pins continue to cover:

- reading a for binding after `end for` is rejected;
- copying a loop value into an outer variable with `set` remains legal;
- if/while `let` cells remain visible after their region.

## 4. Full-corpus replay

The replay enumerated the same 235 paths frozen by v0. For every source it checked canonical-LF source SHA, ran `sico build --profile script-v0`, repeated every accepted build, and compared verdicts, diagnostic IDs, diagnostic hashes, and Component hashes with v0.

| Measurement | Result |
|---|---:|
| Entries | 235 |
| Accepted before / after | 42 / 42 |
| Verdict equal to v0 | 235 / 235 |
| Diagnostic IDs equal to v0 | 177 / 235 |
| Diagnostic hashes equal to v0 | 158 / 235 |
| Diagnostic ID changes | 58, all existing `LEXICAL -> E1013` |
| Accepted Component SHA equal to v0 | 0 / 42 |
| Accepted Component SHA changed | 42 / 42 |

The replay report is `target/tmp/step0660/current-all235-final.json`. Its aggregate `frozen_equal_count=193` is not a Component-match count: refused entries have `null` on both sides and must not be counted as artifact equality.

The repaired real source now checks and builds successfully:

```text
check ok: tests/end-to-end/for-loop-collections.sico (syntax + semantics)
built target/tmp/step0660/for-loop-collections.component.wasm
SHA-256: 86578cbc52975c4e24e63f209497d4f83034bc977e08b9cef603a706c455f041
```

## 5. Versioned v1 baseline

### 5.1 New tooling

- `tools/freeze-m22-script-build-corpus.py` freezes or verifies v1 over exactly the paths in v0.
- `tools/m22-wasm-validate/` is an independent Cargo workspace pinned to `wasmparser =0.253.0`.
- `tools/validate-step-0660.ps1` runs the focused semantic, runner, formatting, lint, corpus, and whitespace checks.

The generator fails on source drift, missing artifacts, artifacts left by refusals, non-reproducible accepted builds, validator rejection, and stale output. It binds compiler version/SHA, rustc version, host, toolchain channel, source corpus SHA, previous manifest SHA, validator version, and per-entry Component bytes/status.

### 5.2 Frozen identities

| Item | Value |
|---|---|
| v0 SHA-256 | `dd0104978e955673b3b5f29210961320b48e79428999ea84ab03b6059bbb87c9` |
| v1 SHA-256 | `c78d9472c0825e8b772104bdb1a7cca635acbb7144db7ab46ef9f51ae095db9c` |
| compiler SHA-256 | `2dc3921153bfd0d439254328cfcb809fdd4d3c7569ff0cff8536fe8b8e7112d5` |
| compiler version | `sico 0.1.0` |
| rustc | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| host | `x86_64-pc-windows-msvc` |
| source corpus SHA-256 | `7ff05ff4eace76537021bbcb7fd3e1fffbb0857db5c790fce355a07819cb8ad4` |
| validator | `wasmparser 0.253.0` |

`selfhost/script-build-corpus-v1.json` contains 235 entries: 42 accepted and 193 refused. All 42 accepted Components are byte-reproducible across two builds, total 186,277 bytes, and pass `wasmparser::Validator`.

The v0 file is unchanged. The 42 accepted Component hashes all differ between v0 and v1, so v1 is a versioned local baseline, not a silent replacement for the frozen W3-b oracle. Adopting v1 as the authoritative W3-b reference remains an owner decision; strict equality against v0 remains 0/42.

## 6. Verification

Executed on Windows x64 MSVC with repository-pinned Rust 1.100.0:

```text
cargo test --locked --offline -p sico-semantics
  6 unit + 16 semantic-property tests passed; 0 failed

cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test language_batch2 for_loops_iterate_lists_maps_and_sets_in_frozen_order -- --exact --nocapture
  1 passed; 0 failed

cargo clippy --locked --offline -p sico-semantics --all-targets -- -D warnings
  exit 0

cargo fmt --all -- --check
  exit 0

python tools/freeze-m22-script-build-corpus.py --check
  M22_SCRIPT_BUILD_CORPUS_V1_CURRENT entries=235 accepted=42 refused=193 validator=42
  v0_verdict_changes=0 v0_diagnostic_id_changes=58 v0_diagnostic_sha_changes=77 v0_accepted_component_changes=42

git diff --check
  required by the STEP validator
```

The first clippy run found one redundant closure in the new stack pop. It was replaced with `Vec::pop`, formatted, and the clean rerun passed.

The complete M0–M21 workspace battery was not run because this is a scoped semantic/corpus repair and the worktree contains extensive parallel changes. No selfhost hot source, fuel limit, memory limit, timeout, WIT, or runtime policy was changed.

## 7. Documentation synchronization

Updated:

- `docs/STATUS.md`
- `docs/ROADMAP.md`
- `docs/plans/M22-compiler-self-host.md`
- `docs/steps/README.md`
- `docs/rfc/RFC-0059-scope-exit-binding-resolution-v0.md` §9.5
- `tools/validate-step-0659.ps1` (retain historical registration after STEP-0660 becomes current)
- `docs/steps/STEP-0642-m22-w3b-component-parity-measurement.md`
- `docs/reports/m22-w3b-component-parity-measurement-2026-11-20.md`

The earlier records now identify the E2029 case as an implementation false positive rather than an owner-contract conflict.

## 8. Remaining boundaries

- Independent Windows GNU CI was not run. It requires a unique committed candidate SHA and explicit commit/push authorization.
- The 42-entry guest Component parity set must be re-measured against the repaired Rust oracle; this step does not infer guest parity from the Rust-only replay.
- W3-b remains open. No gate changes and no M22 GO claim.
- No commit, push, publication, dependency installation, permission grant, or external credential use was performed.

## 9. Reproduce

```powershell
.\tools\validate-step-0660.ps1
```

The validator rebuilds nothing implicitly beyond Cargo's normal checked dependencies and invokes the versioned corpus generator in `--check` mode. A failure at any stage is fatal.
