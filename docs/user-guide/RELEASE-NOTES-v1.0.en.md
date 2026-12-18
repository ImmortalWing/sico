> [English](./RELEASE-NOTES-v1.0.en.md) · [中文](./RELEASE-NOTES-v1.0.md)

# v1.0 release notes (candidate; not yet released)

> status: **candidate / release NO-GO until a clean-host drill and the full regression are recorded** (2026-12-03)
> workspace version: `0.1.0` (owner ruling O6: bump to `1.0.0` only on release GO)
> authority: [STEP-0706](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0706-m25-owner-decisions-o1-o6.md), [M25 plan §3](../plans/M25-release-v1-completion.md), [STEP-0697 §3](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0697-m25-release-gate-adjudication.md)

## Freeze scope (O2)

- v1.0 freezes the **52 【确认】 (confirmed)** rules of `SEMANTICS.md`.
- The **21 【草案】 (draft)** rules are not v1.0 specification: they are listed as v1.1 freeze candidates; their 16 oracle corpus groups (16 positive / 12 negative) stay in the separate `draft_bucket_c_groups` key of `semantic-cases/manifest.json`, not merged into the formal v1.0 `groups`.
- The breaking changes and migration notes of batch 1–4 are in [LANGUAGE-V1-MIGRATION](./LANGUAGE-V1-MIGRATION.md); `for` / `in` / `some` / `none` are the only in-service breaking keyword introduction.
- Fixed-width `I64`/`U64` is the v1.0 numeric subset; arbitrary-precision `Int`/`Decimal` are an explicit limitation (RFC-0003 stays `proposed`), see [LIMITATIONS](./LIMITATIONS.md).

## Native UI mechanism (O3)

- v1.0 delivers the Sico native UI library mechanism surface G1–G6: real OS window, guest-observable byte-exact frames, the `closed` event (honest degraded basis), click routing to node handles, cross-process deterministic frames, and a clean-room-consumer real source × real window.
- **The `ui@1` `select` event is not produced in v1.0.** G4 is judged achieved on the gate text's original click basis; `select` is deferred to the v1.1 contract extension, and RFC-0052 Amendment A3 is only a draft.
- The M24 overall M17 roster and gates 6/7 are still NO-GO, and must not be claimed as overflow from this mechanism surface.

## Platform and external gating (O5)

| Platform | v1.0 claim | Evidence / gating |
|---|---|---|
| Windows x64 | the only natively supported platform | install/upgrade/uninstall D1–D3 (currently temp directory + current user); sandbox clean-host drill still to run |
| Linux x86_64 | executable at the runner layer; no Desktop Host / installer | WSL2 Ubuntu-24.04 runner all green (STEP-0126) |
| macOS | not claimed | no native runner, named deferral |
| Android | not claimed | no authorised device, named deferral |
| HarmonyOS | not claimed | M6 external gate, named deferral |

The four external gates are deferred once, by name, **and are not success evidence**: live-model credentials, public publisher identity, macOS runner, Android authorised device. Public rollout is not within this release's claim.

## Dual-implementation status (O1)

- The Rust oracle is the single authoritative implementation, **and must not be retired**.
- The M22 compiler bootstrap was declared by the owner on 2026-12-03 as an exceptional stop-loss + Route-B re-baseline; the pre-registered R3 condition (4 consecutive STEPs with zero frontier progress) was measured to have never been met, so this is an exceptional ruling rather than a condition being reached. That permanent stop-loss was **cancelled** by the owner on 2026-12-15 ([STEP-0728](../evidence/m22/step-0728-m22-stop-loss-cancelled-and-milestone-reopened.md)): M22 is an ordinary milestone again (reachable GO via the seven gates + R6 exit audit), the R3 four-STEP window rule no longer applies, and routes A/B/C/D are back in scope; the gate values are unchanged (gates 1/5 GO, gate 2 PARTIAL, gates 3/6/7 NO-GO, gate 4 not carried as GO), and M22 overall remains **NO-GO**.
- M22 overall stays NO-GO; currently **3/9 files** of `selfhost/` are whole-file byte-exact (`formatter`/`parser`/`compiler_lexer`, re-measured 2026-12-16, [STEP-0735](../evidence/m22/step-0735-w5-frontier-after-c1.md)), and the `B == C` fixed point is not reached. The 2026-12-03 snapshot was 2/8 (8-file whole-file-pin classification, with `parser.sico` covered separately by its 511-site / 129-group ledger, STEP-0697); the two denominators differ (8 files vs 9 files) and **must not be conflated**. This release must not write self-host as GO.

## Release and trust

- The v1.0 Windows bundle has no Authenticode signature (explicit deferral by the 2026-11-29 owner ruling); package-level `--sign-key` is at a different layer from Authenticode and the two cannot stand in for each other.
- The version number is still `0.1.0`; only when the v1.0 release is judged GO, in the same change, bump to `1.0.0` and re-run `tools/validate-v1-version-single-source.ps1`.

## Reproducible-build requirement

- Two independent clean builds of `sico.exe` / `sico-app.exe` have been measured byte-identical, provided `SOURCE_DATE_EPOCH` is fixed. That value is already pinned in `.cargo/config.toml` (`1700000000`), no manual export needed; SHA256: `3afed5a7…` / `0a76af39…`, evidence in [STEP-0707](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0707-m25-gate3-gate6-verification.md).

## Currently open gates

1. The D1–D3 drill inside a clean Windows host (Windows Sandbox) has not been run (the feature is enabled, `RestartNeeded=True`; the reboot point is pending owner scheduling).
2. The M0–M24 regression has not yet gone green from a single command: root workspace `-Scope core` `cargo clippy` fails because the environment lacks `gcc.exe` (`ring v0.17.14`), which is an external blocker (needs owner-authorised installation); the only runner-side red item `selfhost_local_bounds` (`parser.scalar_ir`/`general_while_function_ir` at 252 locals each, guard ≤248) has been closed by [STEP-0711](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0711-m22-local-bounds-extract-helpers.md) (252→245, `selfhost_local_bounds` direct run 1 passed, and the whole `parser.sico` module IR is byte-identical with the Rust oracle), so the only remaining gate-6 blocker is the `gcc.exe` above.
3. The two rulings `v1.0 release GO/NO-GO` and `project §13 completion GO/NO-GO` have not been published yet.
