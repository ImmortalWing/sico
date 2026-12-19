> [English](./LIMITATIONS.en.md) · [中文](./LIMITATIONS.md)

# Limitations and platform status

The current version of `main` is `0.1.0`; it is not a cross-platform production release. The published `v0.0.1` is unchanged.

## Current platform status

| Platform | Status | What may be claimed |
|---|---|---|
| Windows x86_64 | runtime-verified | compiler, Wasmtime, development `.sapp`, Desktop Host test path |
| macOS | contract-verified | association contract; no native runner |
| Linux | runner runtime-verified (no Desktop Host) | the runner level has been re-run on WSL2 Ubuntu-24.04 (Linux x64 native) with the whole provider/runner/http2 corpus green (STEP-0126), and the M14 Linux 14/14 suite green (STEP-0141); still no Linux Desktop Host and no installer |
| Android | blocked-not-implemented | shared core/Kotlin contract; no complete Gradle/JNI/APK/device path |
| HarmonyOS/OpenHarmony | proposed-not-implemented | developer handbook; platform selection, project, HAP/Node-API/runner not done |

## Language and Runtime limitations

- the language front end covers more than Component codegen; for the exact per-feature check/build/run outcome, the [application-profile-v0](../../tests/language-matrix/application-profile-v0.json) matrix is the single authoritative source;
- **Numeric representation (explicit v1.0 limitation; RFC-0003 stays `proposed`)**: arbitrary-precision `Int` and `Decimal` are **not implemented** (RFC-0003 line 162 self-reports "arbitrary runtime `Int` conversion remains unimplemented"). What v1.0 freezes is the **fixed-width `I64`/`U64` subset**: explicit literal construction in range is available, checked add/sub produce typed `NumericError.overflow`/`underflow`, and fixed-width comparison preserves signedness through the IR and Wasm. This gap is registered by name as `unbounded-int-at-abi` in the matrix `refused` section (refusal message `unbounded Int parameter`). The owner ruled **option A** on 2026-11-29 (register it as an explicit v1.0 limitation; do not advance RFC-0003 to accepted);
- the Script Profile has validated the aggregate `ScriptInput/ScriptOutput/Error`, bounded args/stdin and streaming resources;
- task scopes execute sequentially (parallelism-1); M11's bounded scheduler, downward cancellation tree and race/select are in the runner, but first-class Task/Future/Stream values are still typed refusals;
- `sico watch` accepts only a single file and buffered empty stdin; streaming stdin cannot be replayed;
- source-level debugging implements a minimal DAP v0 subset (12 supported requests, 20 typed refusals, 6 events, Windows runtime-verified); there is no published editor extension and manual configuration is required, see [Editor and LSP](./EDITOR.md);
- `sico-app` only accepts a Component or a `.sapp`; it does not compile source implicitly;
- **v1.0 language freeze scope (2026-12-03 owner ruling)**: v1.0 freezes only the 52 【确认】 (confirmed) rules of `SEMANTICS.md`; the 21 【草案】 (draft) rules are listed as v1.1 freeze candidates, and their 16 oracle corpus groups stay in the separate `draft_bucket_c_groups` key of `semantic-cases/manifest.json`, not merged into the formal v1.0 `groups`;
- **UI version boundary**: existing ui@1.0 components keep their three-event ABI; ui@1.1 delivers popup `select`, roles, disabled state, focus and `wait-event`. Disabled activation emits no event; `not-enabled` has no producer yet (RFC-0065 S5). Popup/focus remain interactive presentation state and do not enter offline deterministic frames. M24/M28 overall still require independent exit audits.
- local source execution uses `sico run`; persistent single-file recompilation uses `sico watch`.

## Tool limitations

- no official editor extension; only a generic stdio LSP binary;
- the LSP has no rename, semantic tokens, workspace watcher or persistent index;
- `sico-ai-tool` does not call a model; it only checks and validates structured input;
- `sico test` is available (STEP-0140): it discovers `NAME.sico` + `NAME.test.json` test pairs and runs them through the real `sico-runner` under the default bounded limits; the manifest fields `stdin`/`args`/`expect_exit`/`expect_stdout` are all optional and unknown fields are refused, see the [CLI reference](./CLI.md);
- Component compilation, application packaging and Runtime execution must use different commands.

## Release and trust limitations

- **The v1.0 Windows bundle has no Authenticode signature (explicitly deferred, 2026-11-29 owner ruling)**: the packager sets `CAB_ResvCodeSigning=0`, and there is no `signtool`/certificate anywhere in the repository; the only signature is Sico's **package-level** `--sign-key` (the `.sapp` component layer), which is at a **different layer** from Windows Authenticode and the two cannot stand in for each other. Certificate procurement and CI signing steps are **external dependencies**, so v1.0 defers them explicitly to a separate release-engineering milestone, without blocking the language v1 freeze. Measured basis: [STEP-0668 §13/§13.3](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0668-m25-section13-inventory-and-bundle-manifest.md) (evidence level `internal-fixture`);
- no production installer;
- the Windows zip is only a smoke distribution;
- a development signature is not a production identity;
- the local publisher policy/registry/update is a verification fixture, not a public service;
- no production key custody, transparency service or independent third-party pilot evidence.

## AI evidence boundary

One authoritative live-model evaluation has been completed (STEP-0128, report [ai-eval-live-model-v1](../reports/ai-eval-live-model-v1.md)): DeepSeek `deepseek-chat`, 2880 real calls, actual cost USD 0.78, overall 0.909544 (2245/2880 fully correct), meeting the revised ADR-0012 target of ≥ 0.900. Registered gap: B-repair 0.833. This score is bound only to the model, prompt, corpus and budget above; it is not a general model score; and neither an offline compiler oracle, a synthetic harness nor a fixed task set may be read as accuracy, latency, token or cost scores for other models.

Authoritative status: [project status](../STATUS.md), [M7 exit audit](../reports/m7-exit-audit.md) and [platform developer handbook](../platforms/README.md).
