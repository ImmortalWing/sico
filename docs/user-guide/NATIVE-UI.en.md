> [English](./NATIVE-UI.en.md) · [中文](./NATIVE-UI.md)

# Native UI library current capability (M24 §8.6.1)

> Status: **current capability, not a production claim**. This page states only what is **already executable** today — what you can do now, what
> you can observe, what is **not yet** provided. It writes no "planned support" / "coming soon"; every conclusion has a corresponding
> STEP document and a reproducible test entry (see "Re-checkable entries").
>
> Evidence levels are kept honestly separate: `runtime-verified` (a real OS window path) and `internal-fixture`
> (a hand-encoded guest component through the real Runner). Both are **not** pilot-level, **not** production claims.
> Platform scope: Windows x64 interactive desktop (see "Platform and evidence scope").

## Overview: what can / cannot be done

| Capability | Current state | Basis (honest narrowing) |
|---|---|---|
| Create a real OS window (`window()`) | **available** (G1 achieved) | guest calls `window()` and gets `Ok(handle)`, host `window_title()` is `Some` |
| Trigger presentation (`run()`) | **available, narrowed basis** (G2 achieved) | **guest triggers + host reads back to verify**; `ui@1` has no guest-visible frame read-back channel (guest cannot read frame bytes) |
| Close event (`poll-event` delivers `closed`) | **available, narrowed basis** (G3 achieved) | **guest's own `poll-event` observes `closed`, but the close is triggered by host/user**; `ui@1` has no guest-visible `close` |
| Click event (`poll-event` delivers `click(handle)`) | **available, narrowed basis** (G4a achieved) | **coordinates are injected by the host**; only the OS `WM_LBUTTONDOWN` + `translate` is bypassed (a purely deterministic mapping, covered by the frozen event corpus). **Not "real mouse click verified"** |
| Selection event (`poll-event` delivers `select`) | **not deliverable** (G4b gap) | contract/model gap: the contract does have `select(ui-selection{handle,index})` and dropdown has `options`, but the model has no selected-state field, no op to set a selection, no per-option hit geometry, and the shell produces no select event |
| Frame determinism (same tree rendered N times) | **available, scoped** (G5 achieved) | N=6 completely independent (Store, backend, OS window) generations render the same tree, frames byte-for-byte + digest identical, anchored on the frozen `text` scenario. **Scoped**: single platform, single tree, single token set, not generalised |
| Image preview rendering (`image-preview` + `draw-image`) | **available, narrowed basis** (STEP-0717) | the box is fixed once by `image-preview(w,h)`; `draw-image` only supplies the payload and the byte length must be `w*h*4`; the payload is **aspect-fit centred, never stretched**, letterboxing with an explicit placeholder colour; the preview is clipped to a 6px rounded rect (`PANEL_RADIUS`) + 1px rounded border (`BORDER_WIDTH`); the empty state draws a placeholder icon + `选择图片后在此预览` ("preview image here after selecting") (`Caption` role); downscaling uses linear interpolation |
| clean-room pilot app (gate 5) | **not provided** (G6 not achieved) | belongs to M24 gate 5; `#3 JPEG` is an external gate, not yet resolved |

**Overall verdict**: guest-visible UI capability = **G1 ∧ G2 ∧ G3 ∧ G4** (STEP-0590 §6 definition). Currently
G1/G2/G3 achieved, G4 **not achieved as a whole** (G4a `click` achieved, G4b `select` gap), G5 achieved (with
sub-items), G6 not achieved ⇒ **"guest-visible UI capability" is still not achieved as a whole**. This page does not claim any M24 §3 gate
flip, nor that the capability as a whole is achieved.

## Prerequisites

- Runs on a **Windows x64** interactive desktop (with a real `CreateWindowExW` window path). On a non-Windows host,
  `D2dUiRenderer::new()` → typed `no-window`; on a headless/no-interactive-desktop, window creation fails → the guest
  gets a typed `ui-error` (the test prints `ENV_LIMIT`, does not fake "presented").
- Authority default-deny: `ui@1` without authority → every call gets typed `authority-denied` and the renderer is **zero-touched**;
  without a backend `ui@1` is **not advertised** (a guest that imports it fails to instantiate).
- The `ui@1` surface available to you (guest) is 13 functions: `window` / `column` / `row` / `text` / `button` /
  `dropdown` / `image-preview` / `progress` / `set-text` / `set-progress` / `draw-image` /
  `poll-event` / `run` (`wit/script-ui-v1/ui.wit:66-85`).

## Re-checkable entries

| Fact | Test file | Reproducible function/entry |
|---|---|---|
| G1 real window | `runner/sico-runner/tests/ui_guest_visible.rs` | `guest_run_presents_a_real_frame_byte_identical_to_offscreen_oracle` (guest observes handle 1); `runner/sico-runner/tests/ui_authority.rs` (real backend e2e) |
| G2 presented frame (narrowed basis) | `runner/sico-runner/tests/ui_guest_visible.rs` | `guest_run_presents_a_real_frame_byte_identical_to_offscreen_oracle` |
| G3 `closed` (narrowed basis) | `runner/sico-runner/tests/ui_guest_visible.rs` | `guest_poll_event_delivers_closed_after_host_close` |
| G4a `click(handle)` | `runner/sico-runner/tests/ui_click_routing.rs` | `guest_observes_click_on_the_button_child`; `guest_observes_click_on_the_root_when_no_child_covers_the_point`; `a_click_outside_the_window_is_a_skip_not_a_delivery`; `denied_guest_is_typed_authority_refusal_with_zero_backend_touch` |
| G4b `select` gap | (no delivery test) `docs/steps/STEP-0599-m24-ui-select-deliverability.md` | judged a contract/model gap; amendment `docs/rfc/RFC-0052-amendment-A3-ui-selection-model.md` (**ACCEPTED — A1 contract narrowing**) |
| G5 frame determinism | `runner/sico-runner/tests/ui_frame_determinism.rs` | `same_guest_tree_renders_n_byte_identical_frames`; `guest_frame_digest_matches_across_processes`; `same_tree_presented_repeatedly_on_one_backend_is_byte_identical` |
| Renderer corpus | `crates/sico-ui-renderer-d2d/tests/` | `frame_corpus.rs` (4 frozen frames + 2 image probes: `image_payload_is_aspect_fit_and_never_stretched`, `empty_image_preview_draws_glyph_and_caption`), `event_corpus.rs` (3 frozen events), `layout_corpus.rs` (4 scenario layouts/hits) |

These entries are all `cargo test --offline --test <name> -- --test-threads=1` (runner is a separate workspace,
toolchain `1.100.0-x86_64-pc-windows-gnu`). The renderer crate's real-window lifecycle test is opt-in
`#[ignore]` (`real_window_lifecycle_via_windowed_backend`); headless does not open a real window.

## Known limitations (honest narrowing)

- **`select` is not deliverable**: the contract declares `select(ui-selection{handle,index})` (`ui.wit:53-56,59-63`),
  dropdown has an `options` list (the index domain exists), but the current model has **no selected-state field** (the `UiNode` field set is
  `kind/parent/children/text/options/image/progress`, no `selected`), **no op to set a selection**
  (the state op closed set is `set-text`/`set-progress`/`draw-image`), **no per-option hit geometry** (dropdown
  has no child nodes, layout is a single leaf box), **the shell produces no select event** (the window event closed set is
  `Close/Resize/Paint/LeftButtonDown`). ⇒ guest polling `poll-event` **never sees `select`**, and cannot
  distinguish "the user did not select" from "the user selected but it is not deliverable". Of the three amendments (A1 contract narrowing / A2 model extension /
  A3 host-side event), **the owner ruled A1 (contract narrowing) on 2026-11-07**: `ui@1` now uses
  **"`select` is declared but not produced"** as its established basis (an honest narrowing at the documentation level, without changing WIT/source/tests;
  the `select` discriminant in the WIT is retained, append-only and wire-compatible), A2/A3 not adopted, suspended.
  This page only states the current state and claims no gate flip — **G4b is still not delivered**.
- **A click is "host delivers coordinates → guest observes `click(handle)`", not a real mouse click**: `ui@1` has no
  guest injection path for clicks; the shell only captures from the real `WM_LBUTTONDOWN` (`HWND` private), and `SendInput` requires the window
  to be foreground/focused and CI is nondeterministic. The only difference from a real user click is that OS capture + `translate` (a purely deterministic
  mapping) is bypassed; this page does not claim "real user click verified".
- **Two layouts coexist**: hit testing uses the **frozen token-derived extent layout** (measurement reads only the token table, deterministic across
  machines); while **render drawing** still uses the old path (DirectWrite measurement + container 0×0 cell). ⇒ the **hit grid and the
  visual grid may disagree** (text width is the token-derived proxy `utf16 code unit count × BODY_SIZE`, not a glyph-exact
  advance). Unifying requires switching the render path ⇒ **the frame bytes change ⇒ the frame corpus must be re-frozen** (owner-authorised item).
- **Window creation is hidden**: `window()` creates a real window but does **not show** it (showing is the host's choice).
- **Presentation assumes frame size = client size, no resize re-render**: when the window is enlarged it draws at the frame size; in the gap after a resize with
  no re-render, the hit grid (shell real-time `GetClientRect`) and the displayed frame (tree-declared initial size) may
  be transiently misaligned. This is **pre-existing behaviour**, not introduced by this page.
- **The `ui-error` closed set has no render-failure discriminant**: render/present/window-creation failures are lossily folded into typed `no-window`,
  so the guest cannot distinguish "window does not exist / platform unsupported / render·create-window·present failed"; the `event-overflow` discriminant
  is declared but has **no guest-reachable producer** (`poll-event` returns `option<ui-event>`, no error channel).
- **`skipped_click_count` is a host-side observation** (clicks outside the window), **not a guest contract member**; the guest still gets `none` through the closed set.
- **Limits**: window title 256 UTF-8 bytes; event queue 256 (pre-allocated, merged by type, over-limit reports a typed
  overflow).

## Platform and evidence scope

- **Platform**: Windows x64 (interactive desktop) is the only runtime-verified path; non-Windows is a typed
  refusal (`UnsupportedPlatform` → `no-window`).
- **Evidence level**: G1/G2/G3/G5 are `runtime-verified window + internal-fixture guest`; G4a is
  `internal-fixture` (a real guest component through the real `Runner` + production `WindowedUiBackend`).
  Both are **not** pilot-level, **not** production claims.
- **G5 scope**: single platform (Windows x64), single tree (frozen `text` scenario), N=6, single token set
  (`prism-v1`, STEP-0716 / ADR-0020); **not** generalised to arbitrary tree/arbitrary platform/cross-host rasterisation (the corpus itself notes
  evidence-host local). The STEP-0717 re-freeze only moves the `controls` frame summary (the only scenario containing image-preview);
  `text`/`empty`/`row` unchanged.
- **Image preview semantics (STEP-0717)**: `image-preview(w,h)` fixes the node box, `draw-image` only supplies the payload (byte length
  must be `w*h*4`, else typed `limit`); the payload is aspect-fit centred and not stretched; the preview is clipped to 6px rounded + 1px rounded border;
  the empty state (no payload) draws a placeholder icon + `选择图片后在此预览` ("preview image here after selecting") (`Caption` role); downscaling uses linear interpolation. When the payload and the box
  sizes differ the box is not rewritten, and on decode failure the preview region size is kept (Sico Prism DESIGN.md §6.5).
- **Line-number drift note**: the source symbols referenced on this page (`route_click_event`, `layout_input`,
  `classify_window_event`, `UiNode`, `UiTree::set_options`) are stable identities; `runner` and
  `crates/sico-ui-renderer-d2d` are under concurrent edits, so source `file:line` references drift and implementers must re-anchor
  to a committed snapshot. This page uses STEP documents as its primary reference to avoid depending on drifting line numbers.

## Related documents

- Acceptance terms and contract gaps: `docs/steps/STEP-0590-m24-ui-contract-amendments-draft.md` (G4 has been split into
  G4a/G4b, see that file's 2026-11-07 addendum).
- Sub-item evidence: `STEP-0581` (wiring), `STEP-0591` (G2/G3), `STEP-0592` (layout+hits),
  `STEP-0595` (G5), `STEP-0597` (G4a `click`), `STEP-0599` (G4b `select` judgement),
  `STEP-0716` (prism-v1 token freeze), `STEP-0717` (image engine: aspect-fit + rounded clipping + empty state).
- Amendments: `docs/rfc/RFC-0052-amendment-A2-*.md` (PROPOSED, read-only, independent judgement),
  `docs/rfc/RFC-0052-amendment-A3-ui-selection-model.md` (**ACCEPTED — A1 contract narrowing**,
  2026-11-07).
- Contract and architecture: `docs/rfc/RFC-0052-native-ui-source-binding-v0.md` (accepted),
  `docs/adr/ADR-0018-native-renderer-fluent-subset-v0.md` (accepted).
