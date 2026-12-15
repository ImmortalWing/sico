# RFC-0064: Interactive Event Wait & Dropdown Popup Semantics v0

> - status: **accepted** (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)
> - date: 2026-12-15
> - authors: autonomous-agent
> - amends: [`RFC-0052`](./RFC-0052-native-ui-source-binding-v0.md) §2/§3 (surface form, event vocabulary, typed refusal set), [`RFC-0052 Amendment A1`](./RFC-0052-amendment-A1-host-provider-ui-surface.md) (host-provider home), [`RFC-0052 Amendment A3`](./RFC-0052-amendment-A3-ui-selection-model.md) (the accepted `select` narrowing)
> - pairs: [`ADR-0022`](../adr/ADR-0022-interactive-window-presentation-motion-engine-v0.md) (presentation-layer animation clock isolation, interactive vs headless window visibility, reduced-motion degradation)
> - target: `sico:script/ui@1.1.0` **non-breaking** extension (`wait-event` lands in the reserved minor `ui@1.1.0`, additive on the frozen 1.0.0 surface; `select` delivery); the `ui@2.0.0` surface (roles/focus/disabled/widgets) is frozen by RFC-0065
> - evidence basis: executable evidence only; every `file:line` anchor below was re-verified against the worktree at commit `25b16a0` (re-anchored 2026-12-15) and will drift under concurrent agent edit — the **symbol names** (`poll_event`, `RawMessage`, `WindowEvent`, `UiNode`, `NodeKind`, `route_click_event`) are the stable identity, and an implementer MUST re-anchor before relying on a line number (RFC-0052 A3 §citation caveat)

## Summary

Two gaps a guest hits in M28 Phase U1. First, `poll-event` is strictly non-blocking, so an interactive guest that loops `{ poll_event(); run(); }` busy-spins, burns fuel at 100% CPU and can never idle. Second, `select` is **declared but never produced**: RFC-0052 Amendment A3 (ACCEPTED — A1) recorded that the model has no selection state and the shell produces no selection message, so a guest never receives a `select(ui-selection)` it was promised. This RFC closes both, non-breaking: an **optional `wait-event`** (a bounded, non-spinning host wait) and **host-owned bounded dropdown popup semantics** that deliver `select(handle, index)`.

## Problem

### P1 — `poll-event` cannot wait, so an interactive guest busy-spins

The contract surface is `poll-event: func() -> option<ui-event>` (`wit/script-ui-v1/ui.wit:83`; `runner/sico-runner/src/ui.rs` `link_ui`). It pumps the OS queue **once** and returns `none` immediately when nothing is pending — a design that keeps the offline/headless corpus deterministic (no blocking read in the renderer). But an interactive desktop guest has no way to *wait* for input: the only loop it can write is a busy-poll that re-presents frames and re-pumps as fast as the host allows, which (a) spins a core to 100% while the user thinks, (b) exhausts the fuel budget, and (c) defeats the "idle near 0% CPU" budget of M28 §6.2. The shell's message vocabulary today has no "wait for input" primitive: `RawMessage` is closed at `Close / Resize / Paint / LeftButtonDown` (`crates/sico-ui-renderer-d2d/src/events.rs:38-51`), and the `WndProc` handles exactly `WM_NCCREATE / WM_CLOSE / WM_SIZE / WM_PAINT / WM_LBUTTONDOWN / WM_NCDESTROY` (`shell/win.rs:356-437`). There is no `MsgWaitForMultipleObjects`/`WaitMessage` block anywhere in the crate.

### P2 — `select` is declared but never produced

RFC-0052 A3 §1.6 (verified, lower bound): the contract declares `select(ui-selection)` and the dropdown **has** items (the `index` domain exists), but the model cannot express "which index is selected" — no selection-state field, no settable-selection op, no per-option hit geometry (the dropdown is a single leaf box: `layout.rs:425-430,466-472`), and no OS selection message. The accepted posture (A3 §2.1, ACCEPTED) is the **documentation-only narrowing**: `select` is declared-but-not-produced. This RFC is the resolution the A3 record anticipated: it does **not** take the deferred A2 model extension (a `selected` field + `set-selected` op + per-option geometry); it takes the **host-owned overlay** posture that keeps the model selection-free (A3 §2.3, ADR-0022 Option C).

## Goals and non-goals

### Goals

1. **Non-spinning wait.** A guest can block until an event arrives (or a bounded timeout elapses) without busy-spinning; an idle interactive guest stays near 0% CPU.
2. **Host-owned bounded dropdown popup.** Clicking a dropdown opens a bounded option-list overlay; clicking an option row dispatches `select(handle, index)`.
3. **Model stays selection-free.** No `selected` field, no `set-selected` op, no guest-visible selection state (RFC-0052 A3 A2 posture is explicitly **not** taken). The popup is host presentation state (ADR-0022 Option C).
4. **Non-breaking.** Existing `ui@1` discriminants, payloads, signatures and error codes are unchanged; `wit/script-ui-v1/ui.wit` is untouched.
5. **Determinism preserved.** `wait-event` and the popup add **no** time read and **no** model state to the offline path; offline frames stay pure functions of `(tree, client-size, token-set)` (ADR-0018 §3, ADR-0020, ADR-0022 decision 1/2).

### Non-goals

- No guest-visible dropdown selection **model** field or `set-selected` op (that is RFC-0052 A3 A2, deferred; if a guest needs to *drive* selection deterministically, that is a separate model-capability contract and corpus re-freeze).
- No new node kind, no `accepts_children` change, no new state op beyond `wait-event` (those are RFC-0065).
- No focus/keyboard traversal, no role/disabled semantics (RFC-0065).
- No decorative animation, no native OS combobox/dropdown control (ADR-0018 renderer is a self-draw Direct2D adapter).
- No macOS/Linux/Android interactive parity claim (M28 §5).

## Semantics

### S1 — `wait-event` (additive, non-breaking)

```wit
/// Blocks until at least one event is pending or `timeout-ms` elapses.
/// Returns the next event, or `none` on timeout. `timeout-ms = 0` performs
/// exactly one non-blocking pump, identical to `poll-event`.
wait-event: func(timeout-ms: u64) -> option<ui-event>;
```

- **Bounded, non-spinning.** The host waits on the interactive window's message queue via `MsgWaitForMultipleObjects` (or an equivalent single bounded `WaitMessage`-style block) so the thread sleeps until real input, a posted message, or the timeout. It never busy-polls and never wakes at a fixed timer interval.
- **`timeout-ms = 0`** is exactly one non-blocking pump, so a guest can switch from a `poll-event` loop to `wait-event` with no behavior change at the first iteration (a compatibility bridge, not a separate semantic).
- **Default-deny.** Ungranted UI capability returns `none` immediately, exactly like `poll-event` (the default-deny gate leaks no event — RFC-0052 A1 §2).
- **No backend.** With no UI backend present the runner does not link `ui@1` at all (`runner/sico-runner/src/ui.rs:12-13`); `wait-event` is part of the same linked surface, so it is absent with it.
- **Placement.** `wait-event` is a host-side blocking primitive; it is **never** called in the offline render path (`D2dUiBackend::render_frame`, layout, hit-testing, frame/event corpora), so it cannot introduce a clock or a blocking read into a deterministic frame.
- **Interleaving.** A wait is bounded and drains `WM_PAINT`/`WM_SIZE` that arrive during it (the shell's re-present path on `WM_PAINT`, `shell/win.rs:216,381-420`); a wait never defers a resize/paint indefinitely.

### S2 — Dropdown popup (host-owned overlay)

Clicking a dropdown (a `LeftButtonDown` resolved to the dropdown leaf box) opens a **host-owned popup overlay** in the interactive presentation loop (ADR-0022 Option C). The popup is **presentation state**, not model state:

- **Open state.** The shell records "dropdown `h` is open" in the host presentation overlay (alongside hovered/pressed/focus — ADR-0022 decision 2). The guest tree has no open/selected field; no `set-open`/`set-selected` op exists.
- **Option rows.** Each `options[i]` (the dropdown's frozen `Vec<String>`, `tree.rs:105`, set at creation `backend.rs:170`) is laid out as one row directly below the dropdown box, using the frozen token table (`SPACING`, `CONTROL_HEIGHT`, `PANEL_RADIUS`, `CONTROL_BORDER`, `CONTROL_FILL`, `ACCENT`/`ACCENT_HIGHLIGHT` for the hovered row — ADR-0020). The row geometry is derived from the same frozen tokens as the dropdown box itself (`layout.rs:466-472`), so row hit-testing is cross-machine deterministic.
- **Bounds.** The popup height is bounded: `min(options.len() * option_row_height, viewport_bottom - dropdown_bottom)`. When the option list exceeds the visible viewport, the popup scrolls within that bound (bounded; the scroll viewport semantics of RFC-0065 U3 apply). The option count is already `limit+1`-refused at dropdown construction (`limit` in `ui-error`), so the popup never exceeds a host-controlled row count.
- **Dispatch.** Clicking an option row dispatches `select(handle, index)` where `handle` is the dropdown's `ui-handle` and `index` is the row's 0-based offset into `options`. The `ui-selection` record and `select` discriminant already exist (`ui.wit:53-63`); their wire values are unchanged. The event is produced by the runner's `poll_event`/`wait-event` path (route via the existing `route_click_event` machinery, `runner/sico-runner/src/ui.rs:309`), so the guest observes it through the same channel as `click`.
- **Dismiss.** Clicking outside the popup, pressing `Escape`, or the window losing focus closes the popup and dispatches **no** event — a dismiss is not a selection (a guest cannot mistake "user dismissed" for "user selected option 0").
- **`click` unchanged.** A click on the dropdown's collapsed box still produces `click(handle)` (the existing behavior, `layout.rs` leaf box + `route_click_event`). Opening the popup does not consume or replace the `click` event.
- **Interactive-only.** The popup is rendered only by the interactive presentation loop. Offline rendering never draws it: an offline call with an empty overlay reproduces the frozen offline frame byte-for-byte (ADR-0022 decision 2/3). The popup is therefore **not** part of the offline frame/layout corpus; it is real-window interactive evidence (ADR-0022 Consequences / evidence-host rule).

### S3 — Determinism of the delivered index

The index is a deterministic function of the popup geometry: option row `i` occupies the `i`-th row below the dropdown box, and the row rectangle is derived from frozen tokens (S2), so the same pointer position yields the same index across machines. The event is a **host event** (like `closed`/`click`), not a derived model value — this is exactly the RFC-0052 A3 §2.3 (host-side event) posture, now taken as the resolution to the A1 narrowing.

## Positive and negative cases

### Positive

- Dropdown click → popup opens; option row 2 click → `select(dropdown_handle, 2)`.
- `wait-event(0)` returns immediately with a pending event, `none` if none — identical to one `poll-event`.
- `wait-event(large)` blocks and returns the first real event (a `click`, a `closed`, a `select`); during the wait the process idles near 0% CPU.
- Dropdown click still yields `click(handle)`; the popup is an additional, separate presentation.

### Negative

- Click outside the popup / `Escape` / window focus loss → popup closes, **no** event dispatched.
- `wait-event` with ungranted UI capability → `none` (no event leak, default-deny).
- `select` on a dropdown with no options → impossible (no rows to hit; the popup has zero height).
- A `select` for an index `>= options.len()` cannot be produced — the row geometry has no such row (the index domain is the frozen option list).
- `wait-event` is never reachable in the offline/headless path (no UI backend ⇒ surface not linked).

## Component/WIT mapping

- **`wait-event`** is an **additive append** to the `sico:script/ui@1.1.0` interface (additive on the frozen `1.0.0` surface, consistent with the reserved minor): a new function, no existing discriminant, payload, signature or error code changes. Under the append-only rule (`ui.wit:25-26`) this is wire-compatible.
- **`select` delivery** changes **no WIT text**: the `select` discriminant and `ui-selection` payload already exist and keep their wire values. The change is that `select` becomes *produced* (it was declared-but-unproduced under RFC-0052 A3 A1).
- **No new event variant, no new error code** in this RFC. A guest pinning the `ui-event` shape (RFC-0056, the `E2028` host-surface enum rule) does **not** need to change its declaration to observe `select` — `select` is already in the declared shape.
- The draft target surface is `wit/script-ui-v2/ui.wit` (`ui@2.0.0`, which also carries RFC-0065); it declares **29 functions** (13 v1 + 16 appended). The `ui@1.0.0` file `wit/script-ui-v1/ui.wit` is **untouched**. The WIT file is a spec artifact, not an implementation claim.

## Reconciliation with RFC-0052 v0 and the frozen `select` surface

- **No new event surface.** The `select` discriminant and `ui-selection` payload are **already frozen in `ui@1` WIT** (`wit/script-ui-v1/ui.wit:53-63`); RFC-0052 Amendment A3 records it as declared-but-not-produced. M28 adds **no new `select`-related WIT member** — no variant, no payload field, no error code.
- **What M28 actually adds.** Precisely: (a) **per-option hit geometry** derived from the frozen token table (the same tokens that lay out the dropdown box, `layout.rs:466-472`), so an option row yields a deterministic index; (b) **OS-level event production** — the host-owned popup dispatches the already-declared `select` from the shell's interactive loop; (c) the **selected-state** — which lives in the **host presentation overlay** (ADR-0022 Option C), **not** a model field.
- **Code truth.** `UiNode` (`crates/sico-ui-renderer-d2d/src/tree.rs:95-115`) has **no** `selected` field; the renderer `NodeKind` (`crates/sico-ui-renderer-d2d/src/tree.rs:27-44`) has exactly 8 variants (`Root`/`Column`/`Row`/`Text`/`Button`/`Dropdown`/`ImagePreview`/`Progress`). The dropdown is a leaf box with a `Vec<String>` option list (`tree.rs:105`), so the selection index is derived from row geometry, never stored in the tree.
- **Owner adjudication (2026-12-15).** The owner adjudicated the dropdown selection posture: RFC-0064 adopts the **host-owned presentation overlay** (ADR-0022 Option C) — the selected value lives in the host presentation overlay, the guest `ui` model stays selection-free, and `ui_event.select(handle, index)` is produced by the host popup. RFC-0052 A3 option A2 (the model extension: a `selected` field + `set-selected` op + per-option layout/frame corpus re-freeze) is **explicitly not taken** and remains deferred to a separate model-capability contract. This fixes the chosen posture only; at the time of that adjudication the RFC status stayed `proposed` — that adjudication alone did not ratify the whole RFC (the whole RFC was ratified later the same day, owner 2026-12-15「两套都接受」). Honest consequence: **no guest can deterministically drive a dropdown selection today**, so deterministic selection corpora require the deferred model contract.

## Compatibility

- **Wire/ABI:** fully additive. No existing discriminant, payload, signature or error code changed; no field renamed (identifiers stay English, AGENTS §7).
- **Observable semantic change:** `select` transitions from declared-but-unproduced to produced. A guest that polls `poll-event` may now see `select` for the first time. This is the **intended** closure of the A3 narrowing, not a regression; the A3 A1 narrowing is lifted by this RFC for the interactive path. A guest that never handles `select` is unaffected — it simply continues to see `click`/`closed`.
- **`poll-event` behavior unchanged:** still strictly non-blocking. `wait-event` is opt-in; a guest that keeps its busy loop keeps exactly today's behavior (and the fuel/CPU cost).
- **Corpus impact:** none required by the *semantics*. `wait-event` and the popup add no offline time read and no model state, so the frozen frame/layout/event corpora and the runner G5 digest do not change on this RFC's landing. The popup adds **interactive-only** evidence (real Windows x64 window), which is a separate evidence class from the offline corpus (ADR-0022).

## Security and privacy

- **Bounded, host-owned allocation.** The popup allocates at most `options.len()` row records (already `limit+1`-refused at construction) and a viewport-bounded render region; it never allocates per-frame guest-controlled memory, never reads guest pointers, and never grows with an unbounded input.
- **Default-deny unchanged.** Ungranted UI capability → no popup, no `select`, `wait-event` returns `none`. The UI capability still grants no capture/input/clipboard/credential/process authority (ADR-0018 §4).
- **No new information flow.** The popup renders only frozen-token geometry and the guest's own option strings; no host path, diagnostic text or file path crosses the boundary (RFC-0052 header).
- **Determinism / no clock.** `wait-event`'s blocking and the popup's open animation are presentation-only; the reduced-motion degradation (ADR-0022 decision 3) applies to the popup's open/close transition.

## Alternatives

- **A2 model extension** (`selected: Option<u64>` field + `set-selected` op + per-option geometry): rejected for this slice. It is the RFC-0052 A3 A2 posture (deferred by the owner) and the ADR-0022 Option B posture — it puts presentation state in the guest tree, forces a model-capability ADR, a WIT append and a frame/layout corpus re-freeze, and makes the offline corpus depend on a user pointer. It remains the correct choice if a guest must *drive* selection deterministically, and would need its own contract.
- **Guest-side sleep loop** (`sleep` then `poll-event`): rejected. It moves the non-spinning burden into every guest and still burns CPU between waits; the wait belongs in the host (one place, one contract).
- **Fixed-timer shell polling:** rejected. A timer wakes the shell at a fixed interval even when idle (nonzero CPU), while `MsgWaitForMultipleObjects` wakes only on real input — the M28 §6.2 idle budget needs the latter.
- **Native OS dropdown/combobox control** (RFC-0052 A3 §2.3): rejected for this slice. The ADR-0018 renderer is a self-draw Direct2D adapter with no native control host; a host-owned overlay keeps the drawing stack, the determinism contract and the default-deny authority model intact, and avoids a native-control dependency in the shell.

## Validation and acceptance criteria

All on real Windows x64 runner evidence unless noted (M28 §1 evidence discipline):

1. **Popup + select.** Real-window test: dropdown click opens the popup; option row click dispatches `select(handle, index)`; the index matches the clicked row; the same pointer yields the same index across two runs.
2. **Dismiss.** Outside click, `Escape`, and window focus loss each close the popup and dispatch no event.
3. **Idle wait.** A guest using `wait-event` idles near 0% CPU over a 10 s idle window (`< 1%` is **this RFC's stricter threshold**; M28 §6.2 records only the qualitative goal "idle wait eliminates fuel exhaustion / CPU spin", no numeric bound); `wait-event(0)` equals one `poll-event` for an empty queue (both return `none`).
4. **Non-interference.** `verify.ps1 -Scope ui` green with `wait-event` and the popup compiled in; `ui_frame_determinism` and the frame/layout corpora byte-identical (the offline path performs no time read and no popup draw).
5. **Default-deny.** Without `--grant-ui`, no `select` is produced and `wait-event` returns `none` (no event leak).
6. **Negative/limit+1.** Option-count `limit+1` at dropdown construction refused before allocation (unchanged from `ui@1`); popup height never exceeds the viewport bound.

## Acceptance criteria for owner ratification

- A1/A2 (the two gaps) closed on the interactive path with the model selection-free.
- `wait-event` non-breaking and opt-in; `poll-event` untouched.
- `select` delivery is wire-compatible (no discriminant/payload/signature change) and requires no guest `ui-event` shape change.
- Offline determinism invariant intact (ADR-0018 §3, ADR-0020, ADR-0022): zero clock reads, zero model-state additions, offline corpus byte-identical.
- All positive/negative cases above pass on real Windows x64 evidence.

## Links

- [`RFC-0052`](./RFC-0052-native-ui-source-binding-v0.md) — the `ui@1` host-provider surface this extends.
- [`RFC-0052 Amendment A1`](./RFC-0052-amendment-A1-host-provider-ui-surface.md) — host-provider home.
- [`RFC-0052 Amendment A3`](./RFC-0052-amendment-A3-ui-selection-model.md) — the `select` gap; this RFC is its A3/ACCEPTED-A1 resolution.
- [`ADR-0022`](../adr/ADR-0022-interactive-window-presentation-motion-engine-v0.md) — presentation-layer overlay, clock isolation, reduced motion, window visibility.
- [`RFC-0065`](./RFC-0065-script-ui-roles-focus-disabled-controls-v0.md) — roles, focus, disabled, extended controls (`ui@2`).
- `wit/script-ui-v1/ui.wit` — the untouched `ui@1.0.0` surface; `wit/script-ui-v2/ui.wit` — the draft `ui@2.0.0` target.
