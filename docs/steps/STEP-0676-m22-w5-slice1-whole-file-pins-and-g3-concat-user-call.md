# STEP-0676 — M22 W5 slice 1: whole-file self-compile pins (W5-0) + G3 general-while concat user-call argument fix (W5-1)

> Track: M22 compiler self-host, mainline ② W5 minimal self-compile subset (2026-11-28 owner pruning).
> Evidence class: `internal-fixture`. Date: 2026-12-01. No gate flipped; M22 overall stays NO-GO.

## 1. What landed

**W5-0 (zero production change)**: seven whole-file self-compile tests added to
`runner/sico-runner/tests/selfhost_compiler.rs`, each pinned (fail-closed) at the
current typed-refusal identity for the corresponding `selfhost/` file. This is the
missing exposure: none of these files had a whole-file compile test, so their
not-yet-lowered shapes were invisible. Pins now make the W5 frontier observable.

| Test | File | Pin identity |
|---|---|---|
| `sico_compiler_lowers_full_compiler_sico_byte_exactly` | `compiler.sico` | `ERR:E-SH-IR-EXPRESSION` |
| `sico_compiler_lowers_full_codegen_sico_byte_exactly` | `codegen.sico` | `ERR:E-SH-IR-CALL-ARGUMENT` (was `@gtc`, see §2) |
| `sico_compiler_lowers_full_compiler_lexer_sico_byte_exactly` | `compiler_lexer.sico` | `ERR:E-SH-IR-CALL-SHAPE` |
| `sico_compiler_lowers_full_compiler_parser_sico_byte_exactly` | `compiler_parser.sico` | `ERR:E-SH-IR-EXPRESSION` |
| `sico_compiler_lowers_full_compiler_semantics_sico_byte_exactly` | `compiler_semantics.sico` | `ERR:E-SH-IR-CALL-TARGET` |
| `sico_compiler_lowers_full_checker_sico_byte_exactly` | `checker.sico` | `ERR:E-SH-IR-CALL-TARGET` |
| `sico_compiler_lowers_full_parser_driver_sico_byte_exactly` | `parser_driver.sico` | `ERR:E-SH-IR-GWPACK-OTHER` |

**W5-1 (only `selfhost/parser.sico`, +16 lines)**: fixed **G3** — the general-while
concat-argument machine (`while_call_rhs_packed`, :2903) refused a *user call whose
argument is a fixed-op intrinsic* (`cg_hex_byte(U64.bit_or(low, U64.literal(128)))`)
in `codegen.sico` `cg_leb_hex` (:44-61). The fix widens receiver detection for the
user-call argument path: a `sico` receiver, or a `U64`/`I64` receiver followed by a
`.fixed-op` shape, is now accepted through the existing `gw_rhs_packed` machinery.
Language surface unchanged; no new RFC (RFC-0033 satisfied).

## 2. Evidence

- **8/8 green** in one run: the seven W5-0 pins + `sico_compiler_lowers_full_formatter_byte_exactly`
  (the already-self-compiling `formatter.sico`, regression guard). `test result: ok. 8 passed; 0 failed`.
- **9/9 regression green**: the 0672 CALL-SHAPE ×3, 0673 six-family (A×2/B×1/C×2/D×1),
  and `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly` /
  `sico_guest_arena_accommodates_full_parser_selfhost_input` all still byte-exact.
- **G3 confirmed fixed by probe**: after the fix, `cg_leb_hex` lowers to full IR (exit 0).
  The *whole* `codegen.sico` module body still refuses, but now at a **different** shape —
  a **nested `sico.text.concat(...)` used as an argument** in `cg_transport_core_hex`
  (codegen.sico:103-108), emitted as plain `ERR:E-SH-IR-CALL-ARGUMENT` (no `@gtc` suffix).
  The codegen pin was therefore updated from `@gtc` to plain `CALL-ARGUMENT` with the new
  frontier named — an honest identity correction, not a silence.

## 3. Honest scope / not done

- Only G3 is fixed. The other five files remain pinned at their refusal identities:
  G2 (`compiler.sico` cell+return user call), G4 (`compiler_lexer.sico` match-arm nested
  intrinsic), G5 (`parser_driver.sico` match CFG shape), G6 (`compiler_semantics.sico`
  condition left-operand intrinsic), G1 (cross-module link unit — the largest, separate).
- No gate flipped (gates 1/5 GO, 2 PARTIAL, 3/6/7 NO-GO unchanged); M22 overall NO-GO.
- Not run: full `selfhost_compiler` suite, `tools/validate-m22-s5-dev.ps1` battery, whole
  workspace, exit battery, independent CI. Only targeted tests were run (single-instance).
- No fuel/memory limit changed; no frozen corpus, gate, ADR-0015 `A==B==C`, or Rust oracle
  semantics touched. `git diff --check` clean; only `selfhost/parser.sico` +
  `runner/sico-runner/tests/selfhost_compiler.rs` changed on this track.

## 4. Next

W5-2 (G2) / W5-3 (G4) / W5-4 (G6) / W5-5 (G5) — small single-machine arm widenings,
then W5-6 (G1 cross-module link unit, largest), then W5-7 closure. Each flips its
whole-file pin from refusal identity to LOWERED byte-exact.

## 5. Post-completion cleanup (2026-12-01, same STEP)

The in-flight test file left two pieces of temporary instrumentation that are
**not** pins and carry no assertions: `tmp_probe_count_byte` (four `eprintln!`
variant probes) and one `eprintln!("PROBE_OUTCOME=…")` inside the
`compiler_semantics.sico` pin. Both were removed without touching any assertion,
pin identity, or production source. Re-run from the runner workspace with
`cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1`:
**8 passed / 0 failed / 301 filtered**, all seven W5-0 pins plus the
`formatter.sico` regression guard still green. No gate flip; M22 stays NO-GO.
