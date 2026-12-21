# M25 Release v1.0 — platform breadth, completion audit and product exit

> Status: planned (owner session directive 「继续完成sico，M22-M25」, 2026-09-17); no STEP numbers reserved
> Governance amendment: owner 2026-11-19 — milestones track language core only; GUI format converter and M26 PDF tool are external `PRJ-xxxx` projects and are not v1.0 release gates

## 1. Objective

Deliver two explicit verdicts over the M14–M24 evidence chain: whether the
versioned v1.0 release is ready, and whether the whole project satisfies
AGENT_GOAL §13. A completed audit is not itself either GO verdict:

1. **Language v1 freeze**: batches 1–3 (RFC-0044/0046 + M23) incorporated
   into a versioned language release — spec, corpus, diagnostics and
   formatter mutually consistent, with migration notes and the frozen
   application/Script profiles declared against it.
2. **§13 completion audit refresh**: the M20 per-item table re-issued
   with M21–M24 evidence links, every item GO or explicitly deferred
   with its external gate named (owner credentials, runners, public
   identity, devices).
3. **M19 residual closure where inputs allow**: full-scope install →
   run → upgrade → uninstall signed drill; registry deployment
   rehearsal repeated against the v1.0 bundle; public rollout remains
   owner-gated and is NOT claimed by this milestone.
4. **Platform breadth per available runners**: macOS/Linux parity
   corpora executed where the owner supplies runners (contract-verified
   where not); Android per the M20 two-path exit (device validation or
   explicit deferral with the external gate named).
5. **v1.0 release bundle**: reproducible composition through the M19
   pipeline (two independent builds byte-identical), signed, with
   release notes whose every claim traces to executed evidence.

## 2. Entry gate

- M23 exit audit explicit (GO or NO-GO with residuals recorded); M23 GO is
  required for **v1.0 release GO** because batch 3 is part of its freeze.
- M24 native UI library mechanism gate explicit (GO or NO-GO with residuals
  recorded); the native UI library mechanism is required for **v1.0 release
  GO**. The GUI format converter is an external `PRJ-xxxx` project and is not
  a release gate. M17 acceleration and external-adoption verdicts remain
  separately named.
- M22 dual-implementation row explicit: M22 overall is **currently NO-GO**
  and is **explicitly decoupled from the v1.0 release gate** — a
  parallel/post-v1.0 self-host track, not a release gate. The row must carry
  the current M22 verdict (NO-GO) and must never be described as self-host
  GO; M22 self-host progress is recorded in the dual-implementation register
  but neither gates nor blocks this audit.
  > Owner 2026-12-03 (STEP-0706 O1) declared M22 stop-loss with Route-B
  > re-baseline; owner 2026-12-15 (STEP-0728) **cancelled the permanent
  > stop-loss** and reopened M22 as an ordinary milestone (eight gate values
  > unchanged; M22 overall remains NO-GO). The revoked permanent stop-loss
  > verdict is no longer a dependence of this gate — the row now rests on
  > M22's current NO-GO status and its explicit decoupling from the release
  > gate.
- M19 CI/release engineering green and current (run-ci green on the
  release candidate).
- Owner inputs for production/external items either provided or
  explicitly declared deferred — the audit may not convert missing
  inputs into implied success.

## 3. Exit gates

1. §13 per-item audit published: every item linked to evidence and given
   GO, NO-GO or named external deferral. Publish **separate** `v1.0 release
   GO/NO-GO` and `project §13 completion GO/NO-GO` verdicts. Project
   completion is GO only when every §13 condition is actually met; a
   deferral is never renamed completion.
2. For v1.0 release GO, M23 batch 3 is GO and the language v1 freeze has a
   versioned spec/corpus/diagnostics snapshot,
   formatter idempotence, matrix rows consistent, migration notes for
   everything batch 1–3 changed; the freeze re-runs the full frozen
   corpus byte-exact.
3. For v1.0 release GO, the M24 native UI library mechanism is GO and the
   v1.0 bundle reproducibility gate passes: two independent clean builds
   byte-identical; bundle installs and runs on a clean Windows host;
   upgrade/uninstall drill signed and recorded. The external GUI format
   converter is not part of this gate.

   **2026-12-15 方向闭合**：「native UI library mechanism」门 3 指 **G1–G6 机制面**
   （STEP-0706 O3 裁决）；交互/无障碍/控件残余（roles、focus、disabled、`select` 事件、
   真双击桌面证据）属 **M28 U1/U2**，不属 M25 门 3。v1.0 release notes 须显式写出
   后续 WP2 已在 `ui@1.1` 交付 `select`；旧 `ui@1.0` ABI 不变，正式发布仍以完整候选证据裁决。
4. Platform matrix honest: declared platforms carry native or
   browser evidence; everything else is contract-verified or deferred
   with the gate named — no label laundering.
5. Dual-implementation register current (Rust oracle + self-host
   status), AI workflow protocol status recorded (live-model claims
   only from credentialed runs).
6. M0–M24 regression green from one command; documentation audit
   (docs vs executable behavior) passed; STATUS/ROADMAP consistent
   with the verdict.
7. Both verdicts issued against their respective gates, with the residual
   list and M22 self-host state explicit. The audit may finish while the
   v1.0 release is NO-GO; external platform or adoption deferrals may be
   listed, but cannot satisfy the project §13 completion gate.

## 4. Non-goals

- No new language surface in v1.0 (the freeze is the point).
- No public rollout, hosted registry or production identity claims
  without owner-provided inputs.
- No mobile/Harmony claims; M6 stays externally gated.
- No live-model claims without credentialed runs.
- No retirement of the Rust oracle or runner/Host native architecture
  (M22 non-goals carry forward).

## 5. Risks

- The §13 refresh can surface evidence gaps late. M23/M24 audits are
  explicit first. Internal M23 batch-3 or M24 native-UI-mechanism failures
  block v1.0 release GO; the external GUI converter and owner-gated
  externals are named separately and block project completion only where
  §13 requires them.
- Freeze discipline vs late fixes: any post-freeze language change
  re-runs the frozen corpus and gets a versioned amendment, not a
  silent patch.

## 6. Evidence classes

All release claims trace to `internal-fixture`/`clean-room-consumer`
evidence or name their external gate. `production` claims require
owner-supplied production inputs and are out of scope for the internal
verdict.

## 7. Decision record — v1.0 verdict and external prerequisites (2026-12-21)

**Authority:** owner-delegated tower decision dated **2026-12-21** ("授权你来裁决"): the tower is
authorized to adjudicate the three previously owner-gated decisions. This section records the M25
v1.0 decision; the gate-4 renegotiation and the H5 live-model arm are recorded in the M27 plan.

**Decision — v1.0 stays NO-GO.** Three external prerequisites remain unclosed on this host; none is
satisfied by this mission, and this mission installs no system toolchain and produces no release
asset:

1. **MinGW-w64 providing a real `gcc.exe` plus a working `dlltool.exe`** — rustup's self-contained
   `gcc.exe` is linker-only (its `GCC-WARNING.txt` states it cannot compile C), and its `dlltool.exe`
   fails with `CreateProcess` when rustc invokes it. This is required because the GNU target
   (`x86_64-pc-windows-gnu`) builds `ring`/`wasmtime` through `cc-rs` in the `core` and `runner`
   verification scopes. The gate already refuses before any long build with a typed
   `PREFLIGHT_GNU_C_MISSING` check (`tools/release-windows.ps1`).
2. **Windows Sandbox D1–D3** (install/run/upgrade/uninstall read-only sandbox evidence) — this host
   has no `WindowsSandbox.exe`.
3. **Authenticode signing** — owner-provided signing credentials.

**Owner-run path (no install performed here):** provide a real MinGW-w64 toolchain either by adding
its `bin` directory to `PATH` or by setting `SICO_MINGW_BIN`, then re-run the release gate without
skips:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools/release-windows.ps1 `
  -OutputRoot target/release-outputs/build-1 `
  -RuntimePath "<wasmtime-v46.0.1-x86_64-mingw>\wasmtime.exe"
```

**Source of the measurement and the named block:** `docs/evidence/m25/2026-12-21-clean-sha-release-candidate.md`
§10 (M83): the gate refused in ≈ 4.4 s with
`PREFLIGHT_GNU_C_MISSING tool=gcc.exe fix='install MinGW-w64 (gcc), add its bin to PATH, or set SICO_MINGW_BIN'`
on clean SHA `42c5288`. The GNU target contract (`release-windows.ps1` host check +
`validate-release-manifest.ps1` target check) is **kept**, not widened, and the target is not
switched to MSVC. The existing `PREFLIGHT_GNU_C_MISSING` gate in `tools/release-windows.ps1` is the
recorded point of refusal.

## 7. Kickoff requirement

First STEP is an inventory: diff the current §13 table (STEP-0170)
against the M21–M24 evidence chain, list every item's evidence link or
missing gate, and freeze the v1.0 bundle composition manifest — before
any release engineering lands.
