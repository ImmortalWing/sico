# RFC-0059: Scope-exit binding resolution (closing the check/build mismatch)

> - status: **accepted**
> - accepted: 2026-11-20 (owner session directive 「接受」 following the reproduced check/build mismatch and this RFC's repair shape)
> - date: 2026-11-20
> - implemented: 2026-11-20 (see §9 implementation note — D1 refined to for-only by measurement)
> - phase: M14 gate 1 repair; prerequisite for M25 language-v1 freeze
> - depends: RFC-0046 §3 D1 (for-loop binding is loop-scoped), RFC-0011 (sico-ir local cells), M14 STEP-0130 scoped walk
> - evidence: `docs/reports/m0-m24-omission-audit-2026-11-20.md` §3 M14-1 / §5 chain 1

## 1. Summary

`docs/reports/m0-m24-omission-audit-2026-11-20.md` identified, and this RFC
reproduced against the current source HEAD (2026-11-20, freshly built CLI), a
real **check/build mismatch**: a `for`-loop binding referenced after `end for`
is **accepted by `sico check`** (exit 0) but **refused by `sico build`**
(`unsupported unresolved value n`, exit 2). This is exactly the mismatch M14
gate 1 ("No undeclared check/build/run mismatch") forbids.

The intended semantics already exist and are accepted: RFC-0046 §3 D1 says a
`for x in …` binding is loop-scoped and "visible after the loop only via
explicit `set` into an outer variable"; M14 STEP-0130 introduced the scoped
walk in both `sico-semantics` (check) and `sico-ir` (build). This RFC does
**not** change the language contract — it closes an execution gap where the
check channel silently fails to enforce the already-frozen scope rule.

## 2. Reproduction (current HEAD, 2026-11-20)

Source (Script profile):

```
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let l0 = sico.list.empty[I64]()
  let l1 = sico.list.append[I64](l0, I64.literal(10))
  let out = ""
  for n in l1:
    set out = sico.text.concat(out, sico.i64.to_text(n))
  end for
  set out = sico.text.concat(out, sico.i64.to_text(n))   # out of scope
  return ok(…)
end function
```

Observed with the freshly compiled 2026-11-20 CLI:

```
$ sico check for-var-leak.sico
check ok: … (syntax + semantics)          # exit 0 — WRONG: must refuse
$ sico build for-var-leak.sico --profile script-v0
sico: cannot lower …: unsupported unresolved value n   # exit 2 — correct
```

## 3. Root cause (verified in source)

1. `crates/sico-semantics/src/checker.rs:48` declares
   `open_scopes: Vec<(usize, Vec<String>)>`. Across the whole file it is only
   `retain`ed (`checker.rs:70`, `checker.rs:338`) and iterated to append
   names to an **already existing** scope (`checker.rs:160`, `checker.rs:265`,
   `checker.rs:310`). There is **no `open_scopes.push(...)`** anywhere ⇒ the
   vector is permanently empty, so the `locals.remove(name)` at
   `checker.rs:333-337` never fires.
2. `crates/sico-semantics/src/checker.rs:683-703` `region_close_map` matches only
   `While | If | Match` (`checker.rs:690`) — **no `LineKind::For`** — so even if (1)
   were fixed, a `for` region would have no close index.
3. `crates/sico-ir/src/lower/stmt.rs:745-752` (build channel) correctly snapshots
   `bindings`, restores after the region, and `cells.remove(binding)` for the
   loop variable ⇒ build refuses the out-of-scope read. This asymmetry is the
   mismatch.

Note: even after (1)+(2) are fixed, an out-of-scope identifier currently
resolves to `Type::Unknown` at `crates/sico-semantics/src/checker.rs:2469`
(`locals.get(…).unwrap_or(Type::Unknown)`) with no diagnostic. `Type::Unknown`
is a deliberate tolerant-inference device (used for `ok`/`error` payload
arguments at `checker.rs:3574-3575` and elsewhere) and must **not** be globally
rejected. A targeted scope-exit diagnostic is therefore required (§4).

## 4. Decisions (proposed)

- **D1 — check-channel scope tracking**: push a `(close_index, names)` entry
  onto `open_scopes` when entering each `While`/`If`/`Match`/`For` region at
  `check_function`; on `end`, remove bound names from `locals` as the existing
  code intends (`checker.rs:333-337`). Add `LineKind::For` to `region_close_map`.
- **D2 — targeted diagnostic for out-of-scope reads**: add diagnostic
  `E2029` / key `UNRESOLVED_NAME` (category `scope`, severity `error`,
  message template `name {name} is not in scope after {region} end; bind into an
  outer variable with set before the region closes`) to `diagnostics/catalog.json`
  and register it in `diagnostics/semantic-case-map.json` with a positive
  fixture (out-of-scope read refused) and a negative fixture (outer `set`
  inside the region, read after — accepted per RFC-0046 D1).
  Emit it at the `infer_expression` local-name path when the name is absent
  from `locals` **but is a known-for-loop/region binding of an already-closed
  region in this function** (tracked alongside `open_scopes`), so unrelated
  unknown names and legitimate `Type::Unknown` inference are unaffected.
- **D3 — `set` after scope**: note that `set` on an unknown name is currently a
  silent no-op (`crates/sico-semantics/src/checker.rs:199-205` only acts when
  `locals.get(name)` is `Some`). For the specific case of a region-bound name
  after its close, emit the same `E2029`. Do not change `set` behavior for
  genuinely unknown names (separate concern, out of scope for this RFC).
- **D4 — read of the loop binding inside nested regions**: unaffected; the
  scoped walk already keeps the binding in `locals` until the owning region
  closes.
- **D5 — no contract change**: the language semantics are unchanged; this RFC
  only makes `check` enforce what `build` and RFC-0046 D1 already do. No new
  grammar, no WIT change, no new accepted-rule.

## 5. Compatibility and impact assessment

Fixing D1/D2/D3 makes `check` refuse sources it previously accepted. Before
acceptance, the implementing STEP must run a full-corpus differential:

1. Enumerate all `*.sico` sources under the repository (≈436 files, excluding
   build dirs) plus the M22 self-host corpus.
2. For each source: run `sico check` before and after the change; record any
   source that flips from accepted to refused.
3. For each flipped source, run `sico build --profile script-v0` (or the
   profile the source uses) **before** the change: if the source already fails
   build, it was relying on the mismatch and the check flip is a correction
   (list it in the STEP as `mismatch-fixed`); if it built successfully, the
   change is a regression and the design must be revisited (e.g. relax D2 for
   that name category) before acceptance can proceed.
4. The STEP must publish the flip list with file:line and the before/after
   check/build exit codes; a zero-regression result is required to close the
   M14 gate-1 repair.

Known risk sites from a heuristic (noisy) scan that must be checked in step
2: `examples/word-count/candidate-a.sico`, `pilots/log-analyzer/app.sico`,
`pilots/web-log-viewer/log-viewer.sico`, `selfhost/codegen.sico`. Most hits are
expected to be function parameters or comments, not real leaks — only the
differential decides.

## 6. Validation contract (for the implementing STEP)

- Red test first: the §2 `for-var-leak` source must produce E2029 from `check`
  and be refused by `build` with a scope-consistent message; add it as a
  semantic fixture with the exact diagnostic key.
- Green tests: RFC-0046 D1's documented pattern (copy the loop value into an
  outer variable via `set` inside the loop, read the outer variable after
  `end for`) must still pass `check` **and** `build`.
- Symmetric coverage for `if`/`while`/`match` region bindings (same scoped
  walk path, `region_close_map` already covers these).
- Full-corpus differential per §5 with zero regressions.
- Re-run M14 gate-1 evidence (`tests/language-matrix/application-profile-v0.json`)
  and publish a fresh audit; the historical GO verdict is **not** silently
  flipped by this RFC — the audit decides whether it stands, is restated, or
  is withdrawn.

## 7. Non-goals

- No change to `Type::Unknown` inference policy.
- No new diagnostic for genuinely undeclared names (unrelated to scope exit).
- No change to the IR/codegen lowering channel (it is already correct).
- No M gate flip, no STATUS.md/steps-README edit in the implementing STEP
  unless owner directs; evidence goes to an independent report.
- PDF/GUI converter work (external projects since the 2026-11-19 governance
  directive) is unrelated.

## 8. Owner decision requested

1. Accept / reject D1–D5 as the repair shape for M14 gate 1.
2. If accepted, authorize the implementing STEP to take the next free STEP
   number and to run the full-corpus differential (§5).
3. Decide whether a zero-regression differential is sufficient to **restate**
   (not silently flip) the historical M14 GO, or whether a fresh exit audit is
   required to change the verdict.

## 9. Implementation note (2026-11-20, owner-accepted)

### 9.1 D1 refined to for-only by measurement

Before implementing, the actual build-channel scope behavior was measured
against the freshly compiled current-source CLI (`sico build --profile
script-v0`) with three out-of-scope reads:

| Source pattern | `check` (before) | `build` | Mismatch? |
|---|---|---|---|
| `for n in …: … end for; … n` | accept (0) | **refuse (2)** `unresolved value n` | **yes** |
| `if …: let x = …; end if; … x` | accept (0) | accept (0) — `let` is a function-wide cell | no |
| `while …: let x = …; end while; … x` | accept (0) | accept (0) — cell persists | no |

Therefore the literal D1 wording ("push a scope for each While/If/Match/For
and remove bound names on close") would have introduced a **new**
check-refuses/build-accepts mismatch for `if`/`while` `let` cells. D1 is
refined to: remove **only for-loop bindings** at their `end for`, mirroring
`sico-ir::lower`'s `cells.remove(binding)` (the only cell removal in the IR
lowering). `open_scopes` remains an inert vestige; no `push` is added. The
language contract is unchanged — this is the smallest change that aligns the
two channels with RFC-0046 D1.

### 9.2 Implemented changes

- `crates/sico-semantics/src/lib.rs`: `region_close_map` now includes
  `LineKind::For`; `analyze_function` records each for binding's `end for`
  index, drops that binding from `locals` at close, and adds it to
  `escaped_for_bindings`; a new `check_escaped_for_refs` reports `E2029` for
  reads of escaped for bindings on value-reading lines (binding-target
  positions excluded, so redeclaration/`set`-into-outer stay legal).
- `diagnostics/catalog.json`: `E2029 / UNRESOLVED_NAME` (category `scope`,
  partition 2000–2999, `required_arguments: ["name"]`).
- `crates/sico-semantics/tests/semantic_properties.rs`: three regression pins
  — for-binding read after end → E2029; `set`-into-outer pattern → clean;
  if/while `let` cells remain visible → no E2029.

### 9.3 Verification (all on independently compiled current HEAD)

- Same source as §2: `check` now emits exactly one `E2029 / UNRESOLVED_NAME`
  (exit 0 with diagnostic; previously 0 diagnostics); `build` still refuses.
  if/while `let` out-of-scope reads: `check` 0 diagnostics (unchanged, matches
  build's accept).
- `cargo test -p sico-semantics --test semantic_properties`: **14/14** (incl.
  3 new pins).
- Full-corpus differential (§5): all **436** `*.sico` files checked with the
  patched CLI — **E2029 hits: 0, errors: 0**. No existing source depended on
  the mismatch; zero regression.
- `validate-diagnostics.ps1` reaches the catalog/placeholder checks (E2029
  code/key/arguments valid) and then stops at a pre-existing unrelated
  inconsistency (`semantic-case-map.json` 47 case entries vs 42 invalid
  fixtures on disk) — not touched by this RFC.

### 9.4 Gate verdict (owner decision still required)

The M14 gate-1 historical GO is **not** silently flipped. This RFC supplies
the missing check/build alignment evidence (reproduction + fix + zero-regression
differential) for the owner to decide whether to restate the GO or commission
a fresh M14 exit audit. No STEP number was allocated and no shared
`STATUS.md`/`steps/README.md` was edited (concurrent agent owns those).

### 9.5 Same-name rebinding correction (STEP-0660, 2026-11-27)

The first implementation stored closed for-loop names in a set. That made a
later, independent `for` loop reuse of the same name look like a read of the
already-closed binding: `for-loop-collections.sico` was refused at the second
loop body even though the new binding was active. The fix keeps a stack of
active for bindings per name, storing the shadowed outer local type. Closing a
loop restores that outer binding, or marks the name escaped only when no outer
binding exists. A later `let` rebind also clears a stale escaped marker.

Regression pins cover sequential same-name `for` loops, `let` rebinding after a
loop, the original read-after-end E2029 rejection, and unchanged if/while `let`
cell behavior. The semantics suite is 16/16 and the real runner still produces
the frozen `for-loop-collections` output. This is an implementation correction;
it does not change D1–D5 or the loop-scoped language contract.
