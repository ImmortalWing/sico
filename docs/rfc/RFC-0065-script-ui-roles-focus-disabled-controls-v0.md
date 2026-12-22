# RFC-0065: Component Roles, Focus/Disabled States, and Extended Controls v0

> - status: **accepted** (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)
> - date: 2026-12-15
> - authors: autonomous-agent
> - amends: [`RFC-0052`](./RFC-0052-native-ui-source-binding-v0.md) §2/§3 (surface form, event vocabulary, typed refusal set), [`RFC-0052 Amendment A1`](./RFC-0052-amendment-A1-host-provider-ui-surface.md) (host-provider home)
> - extends: [`RFC-0064`](./RFC-0064-script-ui-event-wait-and-dropdown-v0.md) (the `wait-event` extension and the host-owned dropdown popup this surface builds on)
> - pairs: [`ADR-0022`](../adr/ADR-0022-interactive-window-presentation-motion-engine-v0.md) (presentation-layer overlay: hover/pressed/focus, reduced-motion degradation), [`ADR-0020`](../adr/ADR-0020-prism-v1-token-set.md) (Prism v1 tokens: `color.accent`/`accent-border`/`surface`/`control-border`, `border.focus`, `radius.panel`)
> - target: `sico:script/ui@1.1.0` (roles, focus, disabled, `wait-event` — additive) → `sico:script/ui@2.0.0` (extended widget primitives)
> - evidence basis: executable evidence only; every `file:line` anchor was re-verified against the worktree at commit `25b16a0` (re-anchored 2026-12-15) and will drift under concurrent agent edit — the **symbol names** (`UiNode`, `accepts_children`, `NodeKind`, `layout.rs`, `tokens.rs`) are the stable identity, and an implementer MUST re-anchor before relying on a line number (RFC-0052 A3 §citation caveat)

## Summary

Two gaps a guest hits in M28 Phases U2/U3. First, the `ui@1` control set is closed at **8 node kinds** (`window`/`column`/`row`/`text`/`button`/`dropdown`/`image_preview`/`progress` — `NodeKind` at `crates/sico-ui-renderer-d2d/src/tree.rs:27`, exactly 8 variants), so common desktop workflows (text entry, boolean controls, a numeric range, grouping, scrolling, tabbed views) have no primitive. Second, there is **no typed role, disabled state, or keyboard accessibility**: every button renders identically (a guest cannot express a primary action except by label text — which M28 §3.4 forbids), no control can be disabled, and there is no Tab focus traversal, focus ring or Enter/Space activation. This RFC freezes the `ui@1.1` → `ui@2.0` contract: explicit `primary`/`secondary` button roles, `set-enabled`, keyboard focus traversal with a 2px focus ring, Enter/Space activation, and 8 new widget primitives, with `MAX_TEXT_BYTES` and a complete `limit+1` refusal matrix.

## Problem

### P1 — No primary/secondary semantics, no disabled state

- `button: func(parent, label)` (`wit/script-ui-v1/ui.wit:70`) creates a control with a single visual identity; there is no role parameter and no role-typed constructor. The design system defines a primary role (`color.accent` + `accent-border` vs `color.surface` + `control-border`, ADR-0020 decision 2), but the renderer has no way to select it — every button is drawn from the same tokens.
- The state-op surface is closed at `set-text`/`set-progress`/`draw-image` (`ui.wit:76-80`); there is **no** `set-enabled`. A guest cannot mark a control inactive; a disabled-looking control is only possible by re-labelling it, which is inference-by-label and loses the activation semantics.

### P2 — No keyboard accessibility

- The shell message vocabulary is closed at `Close / Resize / Paint / LeftButtonDown` (`crates/sico-ui-renderer-d2d/src/events.rs:38-51`); there is **no** keyboard message, no focus model, no Tab traversal. A keyboard-only user cannot navigate the UI.
- There is no focus ring token in use (the token exists — `FOCUS_BORDER_WIDTH = 2.0`, `tokens.rs:70` — but no draw call consumes it; ADR-0020 consequences: frozen constants with no draw call must not be read as delivered states).

### P3 — Missing foundational controls

Only the 8 kinds above exist. `text-input`, `checkbox`/`toggle`, `slider`, `card`/`divider`, `scroll`, `tabs` are absent (M28 §1.4). The dropdown's `select` gap is closed separately by RFC-0064 (host-owned popup); this RFC covers the **widget primitives** and the roles/focus/disabled machinery.

## Goals and non-goals

### Goals

1. **Typed roles.** An explicit `primary`/`secondary` button role, declared via a typed WIT parameter/constructor — never inferred from label text, position or handle id (M28 §3.4).
2. **Disabled state.** `set-enabled(handle, enabled)`; a disabled control refuses pointer and keyboard activation, is skipped by Tab traversal, and renders with a deterministic disabled identity.
3. **Keyboard accessibility.** Tab/Shift+Tab moves focus among focusable, enabled controls in **visual reading order**; the focused control draws a **2px focus ring**; Enter/Space activates the focused control.
4. **Extended controls.** 8 new widget primitives (`text-input`, `checkbox`, `toggle`, `slider`, `card`, `divider`, `scroll`, `tabs`), each with bounded semantics and a typed refusal path.
5. **`MAX_TEXT_BYTES` and `limit+1` refusal matrices.** Every text-bearing op and every bounded control refuses at `limit+1` before allocation — never truncates, never silently clamps.
6. **Non-breaking.** Every addition is append-only on the existing surface; `button(parent, label)` keeps its v1 signature and meaning; `wit/script-ui-v1/ui.wit` is untouched.
7. **Determinism preserved.** Guest-declared state (`enabled`, `checked`, `value`, `scroll_offset`, `active_tab`) lives in the tree model and renders deterministically offline; host-derived presentation state (focus, hover, pressed, popup) lives in the overlay and never enters an offline frame (ADR-0022 decision 2).

### Non-goals

- No decorative looping animation, no physics/spring engine, no 3D/GPU shaders (M28 §5).
- No native OS control host (Win32 combobox, edit control) — the ADR-0018 renderer is a self-draw Direct2D adapter.
- No multi-line rich text, no IME composition surface beyond single-line UTF-8/CJK entry.
- No drag-and-drop reordering, no guest-visible dropdown selection model (RFC-0064 keeps it host-owned).
- No macOS/Linux/Android parity claim (M28 §5).
- No change to `button(parent, label)`, `poll-event`, `run`, or the existing error discriminants.

## Semantics

### S1 — Button roles (`primary` / `secondary`)

```wit
enum ui-role { primary, secondary }

/// v1 surface, unchanged: secondary (the v1 default).
button: func(parent: ui-handle, label: string) -> result<ui-handle, ui-error>;
/// ui@1.1 additive: an explicitly-typed role.
button-role: func(parent: ui-handle, label: string, role: ui-role) -> result<ui-handle, ui-error>;
```

- **Typed, no inference.** The role is a typed WIT parameter. There is no rule that reads label text, position or handle id to guess a role; an untyped `button(parent, label)` is **secondary** by declaration (the v1 identity is preserved as the default).
- **Rendering (frozen tokens, ADR-0020).** Primary = `color.accent` fill (`ACCENT #007C83`) + `accent-border` stroke (`ACCENT_BORDER #006A70`), text `color.on-accent` (`TEXT_ON_ACCENT #FFFFFF`). Secondary = `color.surface` fill (`SURFACE/CONTROL_FILL #FFFFFF`) + `control-border` stroke (`CONTROL_BORDER #C9CDD0`), text `color.text-primary` (`TEXT_PRIMARY #1D232A`). Both use the frozen control geometry (`CONTROL_HEIGHT 32`, `CONTROL_PADDING_H 12`, `CORNER_RADIUS 4`). Hover/pressed apply the ADR-0022 overlay interpolation on top (120 ms ease-out, reduced-motion ⇒ instant).
- **Role validation.** A role value outside `{primary, secondary}` is a typed `wrong-role` refusal — never silently coerced to secondary.

### S2 — Disabled state

```wit
set-enabled: func(handle: ui-handle, enabled: bool) -> result<bool, ui-error>;
```

- **Guest-declared model state.** `enabled: bool` on `UiNode` (default `true`), set by `set-enabled`. It is guest-declared like `text`/`progress`, so the disabled identity renders **deterministically in the offline frame** (a disabled control is a frozen, corpus-covered state — U2 exit evidence), distinct from host-derived presentation state (focus/hover/pressed/popup — ADR-0022 overlay).
- **Activation refusal.** A disabled control refuses pointer and keyboard activation by producing no event; Tab traversal skips it. `not-enabled` is declared but has no producer because the event APIs return `option<ui-event>` without an error channel (S5).
- **Rendering.** Disabled = a deterministic dim of the frozen identity — a frozen disabled fill/text pair derived from the token table (e.g. `SURFACE_SUBTLE`/`TEXT_SECONDARY`), **not** alpha-blending the live control against the live background (which would be host-dependent and break determinism). The disabled identity is a pure function of the tokens, so it is byte-stable offline.
- **Validity.** `set-enabled` on an unknown handle → `unknown-handle`; on a non-interactive kind (`text`, `divider`, `card`) → `wrong-parent-kind` (a text run cannot be enabled/disabled). Invalid targets are refused, never silently accepted.

### S3 — Keyboard focus traversal

- **Focus is host presentation state** (ADR-0022 decision 2): the tree carries no focus field. The interactive shell owns a single focused handle in the presentation overlay, driven by keyboard input; offline rendering never draws a focus ring (empty overlay ⇒ the frozen offline frame is byte-identical).
- **Traversal order.** Tab moves focus to the next, Shift+Tab to the previous **focusable, enabled** control in **visual reading order** (top-to-bottom, then left-to-right). The order is derived from the frozen layout (the same deterministic layout that produces the frame), so it matches what the user sees and is cross-machine deterministic. Disabled controls are skipped; non-interactive kinds (`text`, `divider`, `card`, `image-preview`) are not focusable.
- **Focus ring.** The focused control draws a **2px focus ring** — `border.focus` (`FOCUS_BORDER_WIDTH = 2.0`, `tokens.rs:70`) at a 2px offset outside the control edge, in the frozen accent color. This is the first consumer of the frozen `FOCUS_BORDER_WIDTH` constant (ADR-0020 consequence: now a delivered state, corpus-covered).
- **Activation.** Enter/Space on a focused control activates it exactly as a pointer click would: `click` for `button`/`button-role`, `select` for `dropdown` (via the RFC-0064 popup), `toggle` for `checkbox`/`toggle`, `text-submit` for `text-input`, `tab-change` for `tabs`. A disabled control produces no event; `not-enabled` remains declared-but-unproduced (S5).
- **Guest observability.** A new additive `focus(ui-handle)` event variant reports that focus moved to `handle` (the guest can render custom focus-dependent content). `set-focus(handle)` moves focus programmatically (additive; `unknown-handle`/`wrong-parent-kind` on an invalid or non-focusable target).

### S4 — Widget primitives (`ui@2`)

All are additive constructors; all accept children only where a container semantics demands it (a leaf refuses children with `wrong-parent-kind`, M28 §3.5). Every bounded input is `limit+1`-refused before allocation.

| Kind | Constructor | Model state | Events | Notes |
|---|---|---|---|---|
| `text-input` | `text-input(parent, placeholder)` | `text: string` (reuse `set-text`), `caret/selection` (host overlay) | `text-change(text)`, `text-submit(text)` | single-line UTF-8/CJK; placeholder in `color.text-secondary` when empty; `MAX_TEXT_BYTES` refusal |
| `checkbox` | `checkbox(parent, label)` | `checked: bool` (default false) | `toggle(handle)` | bordered box + check mark; label beside it; focus/disabled support |
| `toggle` | `toggle(parent, label)` | `checked: bool` (default false) | `toggle(handle)` | on/off track + thumb; focus/disabled support |
| `slider` | `slider(parent, min, max, value)` | `value: s64` (`min <= value <= max`) | `slider-change(value)` | pointer drag + keyboard arrow stepping; `out-of-range` refusal |
| `card` | `card(parent)` | — (grouping) | — | `color.surface` fill, `PANEL_RADIUS 6`, 1px border; accepts children |
| `divider` | `divider(parent)` | — (separator) | — | 1px line in `control-border` |
| `scroll` | `scroll(parent, width, height)` | `scroll_offset` | — (scrollbar wheel) | clips children to viewport; hit-test coordinate translation; `out-of-range` on offset beyond extent |
| `tabs` | `tabs(parent)` | `active_tab: u64` (default 0) | `tab-change(index)` | structured multi-view container; `set-active-tab(handle, index)` |

**Model-state writers (ui@2, append-only) — no-event convention.** Each declared model field has a settable writer that refuses `unknown-handle`/`wrong-parent-kind` on an invalid or non-matching handle and `out-of-range` on a value outside the declared domain (never clamped): `set-checked(handle, checked)` for `checkbox`/`toggle`; `set-active-tab(handle, index)` for `tabs` (refuses `index >= children` with `out-of-range`); `set-value(handle, value)` for `slider` (declared `[min, max]`); `set-scroll-offset(handle, x, y)` for `scroll` (content extent). **Programmatic model-state setters never emit widget events — the widget events stay user-driven**: `set-checked` produces no `toggle`, `set-active-tab` produces no `tab-change`, `set-value` produces no `slider-change` (a `slider-change` fires only on a user drag/arrow step), `set-scroll-offset` produces no event (scroll has none). A guest must not re-set a model field from its own event handler.

- **`text-input`.** The content bound is the **renderer** `MAX_TEXT_BYTES = 64 * 1024` (65536) at `crates/sico-ui-renderer-d2d/src/tree.rs:19` — the same bound already governing `set-text` content (`tree.rs:241`) and dropdown option bytes (`tree.rs:268`), asserted `limit+1`-refused in `crates/sico-ui-renderer-d2d/tests/frame_corpus.rs:206`. Keystroke content exceeding it → typed `text-too-long` at `limit+1`, refused before allocation, never truncated. `text-change(text)` fires on a commit-worthy edit; `text-submit(text)` on Enter. Placeholder is rendered only when `text` is empty.
  - **`text-too-long` is scoped to the new `text-input` kind; v1 `set-text` is unchanged.** `set-text` is reused for `text-input`, so the outcome is node-kind dependent and is stated explicitly rather than left to inference:
    - `set-text` on a **`text-input`** node over the bound → `text-too-long` (a **new**, append-only discriminant — RFC-0065 §S5 row).
    - `set-text` on a **v1 `text`** node over the same bound → the **existing** `limit`. Live: `UiTree::set_text` refuses with `UiBackendError::Limit { which: "text-bytes" }` (`crates/sico-ui-renderer-d2d/src/tree.rs:241-244`), the runner folds every `Limit { .. }` onto `UiError::Limit` (`runner/sico-runner/src/ui.rs:261`), and `crates/sico-ui-renderer-d2d/tests/frame_corpus.rs:206` already pins that refusal as `Limit { which: "text-bytes" }`. That pin stays **unchanged**.
    - **No v1-visible semantic change and no re-coding of the v1 refusal.** Reusing `text-too-long` for a v1 `text` node would be a v1-visible semantic change requiring owner acceptance plus a `frame_corpus.rs:206` update; this RFC does **not** propose it. The implementation STEP must supply the distinguishing signal (a `text-input`-scoped refusal) without altering the v1 fold or the corpus pin.
  - **Not conflated.** The host-core constant `MAX_TEXT_BYTES = 4 * 1024` (4096) at `crates/sico-host-core/src/ui.rs:8` is a **different, same-named** constant governing the host-core Input event-text surface; it is **not** the text-input node bound and the two values are not interchangeable. If a ui@2 `text-change`/`text-submit` payload must traverse that host-core bound, the implementation STEP must reconcile the two bounds (and re-freeze the affected corpus). This RFC proposes **no change** to a live renderer or host-core constant; the host-core `UiNodeKind` (`crates/sico-host-core/src/ui.rs:14`, 7 variants including `Input`/`Status`) is a separate enum from the renderer `NodeKind` and is **not** the 8-kind set this RFC extends.
- **`checkbox`/`toggle`.** Boolean model state `checked`; the `toggle(handle)` event fires on pointer click or Space (keyboard activation via S3). Rendered from frozen tokens (box/border/check; track/thumb), focusable and disableable.
- **`slider`.** Bounded range `[min, max]`; constructor and `set-value` refuse a value outside the range with `out-of-range` (never clamped). Pointer drag and Left/Right arrow keys step the value within bounds; `slider-change(value)` fires on a committed step.
- **`card`/`divider`.** Visual grouping surface and 1px separator. `card` accepts children (a grouping container, so `accepts_children` extends to it); `divider` is a leaf.
- **`scroll`.** A bounded viewport that clips its children; wheel/scrollbar navigation and hit-test coordinate translation so a pointer resolves to the correct child after scrolling. `scroll_offset` is clamped to the content extent (typed `out-of-range` on a `set-scroll-offset` that would exceed it — no silent clamp). Hit-testing translates the point by the offset before routing.
- **`tabs`.** A structured multi-view container: it accepts page children (each a container), the active page index is `active_tab`, `set-active-tab(handle, index)` selects a page (typed `out-of-range` if `index >= children`), and `tab-change(index)` fires when the user clicks a tab header. Only the active page renders; the inactive pages are laid out but not presented (deterministic).

### S5 — `limit+1` refusal matrix (complete)

Each row is a typed refusal, checked before any allocation or OS side effect (M28 §3.5); no path silently defaults, truncates or clamps.

| Condition | Typed refusal |
|---|---|
| Op on a freed/never-created handle | `unknown-handle` |
| Child attached to a leaf; op on a node of the wrong kind (e.g. `set-enabled` on `text`) | `wrong-parent-kind` |
| Node count or tree depth exceeded; a renderer backend limit/range error folded by the runner (`text-bytes`, `option-count`, `InvalidArgument`/range) | `limit` |
| `run`/`render` with no created window | `no-window` |
| Event queue bound exceeded | `event-overflow` |
| UI capability not granted (default-deny) | `authority-denied` |
| Activation of a disabled control | `not-enabled` |
| Index/value outside the declared domain (slider range, scroll offset, tab index) | `out-of-range` |
| A `text-input` node's content exceeds the renderer `MAX_TEXT_BYTES` (64*1024, `crates/sico-ui-renderer-d2d/src/tree.rs:19`); a v1 `text` node over the same bound keeps the existing `limit` (`tree.rs:241-244`, `frame_corpus.rs:206` pin unchanged) | `text-too-long` (text-input only) |
| Role value not in `{primary, secondary}` | `wrong-role` |
| Op targeting a closed popup/overlay | `closed-overlay` |

**Declared-but-unproduced / declared-defensive rows.** `closed-overlay` and `event-overflow` have **no reachable producer today** (`not-enabled` now has a live tested producer on `set-focus` targeting a disabled control in `ui@1.1` / `ui@2.0`, 2026-12-22: `runner/sico-runner/src/ui.rs` `D2dUiRenderer::set_focus` + `set_focus_on_disabled_control_returns_not_enabled_in_v11_and_v2`; pointer/keyboard activation of a disabled control still emits no event because `poll-event`/`wait-event` have no error channel). `closed-overlay`: no op in the frozen 29-function surface targets a popup/overlay (all ops take `ui-handle`/`parent`/scalars), and RFC-0064 §S2 states the popup is host presentation state with no guest op; it is kept as a **declared** refusal — the `closed-overlay` discriminant is appended to `ui-error` under the append-only rule — and is **exempt from criterion 5** until an op can target an overlay. `event-overflow` (a **v1** discriminant, not an append): `ShellState::push` sets a bool flag and returns nothing (`crates/sico-ui-renderer-d2d/src/shell/win.rs:98-142`), no code constructs `UiError::EventOverflow` (only the enum case at `runner/sico-runner/src/ui.rs:58` and its discriminant test at `:753`), and `poll-event` has no error channel (`wit/script-ui-v1/ui.wit:83`; the draft `poll-event` in `wit/script-ui-v2/ui.wit` likewise returns `option<ui-event>`); it is **exempt from criterion 5** until a producer exists. `wrong-role` is **declared-defensive**: `button-role` takes `role: ui-role`, a closed WIT enum, so an out-of-set value is not expressible at the typed component boundary; the only in-scope producer is host-side hand-encoded binding validation that bypasses the enum-typed binding, and the row is the typed-surface backstop. These rows follow the RFC-0052 Amendment A2 §1.2 (C-B), line 87 posture — a declared discriminant with no producer is stated explicitly rather than left implicit.

The `ui-error` enum is append-only (`ui.wit:25-26`): the six existing discriminants keep their order and wire values; the five new ones (`not-enabled`, `out-of-range`, `text-too-long`, `wrong-role`, `closed-overlay`) are appended. `text-too-long` is **scoped to the new `text-input` kind** — a v1 `set-text` on a `text` node over the bound keeps the existing `limit` (corpus-pinned at `frame_corpus.rs:206`), so **no v1 refusal is re-coded**.

## Positive and negative cases

### Positive

- `button-role(parent, "OK", primary)` renders the accent fill + accent border; `button(parent, "Cancel")` renders the surface fill + control border (secondary default).
- `set-enabled(handle, false)` makes a control refuse activation, renders its disabled identity, and Tab traversal skips it.
- Tab / Shift+Tab move focus in visual reading order; the focused control draws the 2px focus ring; Enter/Space activates it (`click`/`toggle`/`select`/`text-submit`/`tab-change`).
- `text-input` fires `text-change` on edit and `text-submit` on Enter; `checkbox`/`toggle` fire `toggle`; `slider` fires `slider-change` on drag/arrow step; `tabs` fires `tab-change` on a header click and presents only the active page.
- `set-active-tab(handle, 1)` selects page 1; `set-focus(handle)` moves focus and emits `focus(handle)`.

### Negative

- Role value outside the set → `wrong-role` (no silent default to secondary).
- `set-text` with content > the renderer `MAX_TEXT_BYTES` (64*1024, `tree.rs:19`): on a `text-input` node → `text-too-long`; on a v1 `text` node → the existing `limit` (never truncated in either case).
- Slider value outside `[min, max]` at construction or via `set-value` → `out-of-range` (never clamped).
- Tab index `>= children` via `set-active-tab` → `out-of-range`; `set-scroll-offset` beyond extent → `out-of-range`.
- `set-checked` on a non-`checkbox`/`toggle` handle (e.g. `text`) → `wrong-parent-kind`; on an unknown handle → `unknown-handle`. `set-checked` produces no `toggle` event (the `toggle` event is user-driven).
- `set-value` on a non-`slider` handle, or `set-scroll-offset` on a non-`scroll` handle → `wrong-parent-kind`.
- Activation of a disabled control produces **no** `click`/`toggle`/`select` (the event APIs have no error channel); `set-focus` targeting a disabled control returns typed `not-enabled` (`ui@1.1` / `ui@2.0`, 2026-12-22).
- `set-enabled` on a leaf (`text`) → `wrong-parent-kind`; on an unknown handle → `unknown-handle`.
- Child under a leaf (e.g. `button`) → `wrong-parent-kind`; node count `limit+1` → `limit` (before allocation).
- A disabled control is skipped by Tab and never focused; a non-focusable leaf is never focused.

## Component/WIT mapping

- **`ui@1.0.0 → ui@1.1.0` (additive):** `set-enabled`, `set-focus`, `button-role` (with the `ui-role` enum), `wait-event` (RFC-0064 §S1), the `focus(ui-handle)` event variant, and the declared `not-enabled`/`wrong-role` error cases; the `enabled` model field (default `true`). `not-enabled` has no producer and `wrong-role` is defensive at the closed-enum boundary (S5). No existing discriminant, payload, signature or error code changes.
- **`ui@1.1.0 → ui@2.0.0`:** the 8 widget constructors, `set-active-tab` and the model-state writers `set-checked`/`set-value`/`set-scroll-offset`, the event variants `text-change(text)`/`text-submit(text)`/`toggle(handle)`/`slider-change(s64)`/`tab-change(u64)`, the model fields `checked`/`value`/`scroll_offset`/`active_tab` (each now guest-settable — `active_tab` via `set-active-tab`), and `accepts_children` extended to `card`/`scroll`/`tabs`. This is **13 v1 + 16 appended = 29 functions** on the draft `ui@2` surface.
- **Append-only discipline.** Event variants and error codes are appended in declaration order (`ui.wit:25-26`); existing wire values are untouched. The `ui-event`/`ui-error` enums are pinned by the guest declaration (RFC-0056, `E2028`): a guest must extend its pinned shape to observe new variants, but the v1 shape remains a valid observation of v1 events and needs no change to keep running.
- **Model growth.** `enabled`/`checked`/`value`/`scroll_offset`/`active_tab` are new `UiNode` fields; `accepts_children` grows. These are **new kinds and new state**, so the frame/layout corpora re-freeze in the implementation STEP is an **owner-authorized action** (ADR-0020 §3 re-freeze rule), not part of this RFC's acceptance.
- The draft target surface is `wit/script-ui-v2/ui.wit` (`ui@2.0.0`, which also carries RFC-0064's `wait-event`); it declares **29 functions** (13 v1 + 16 appended: 8 widget constructors + `button-role` + `set-enabled` + `set-focus` + `wait-event` + `set-active-tab` + `set-checked` + `set-value` + `set-scroll-offset`). `wit/script-ui-v1/ui.wit` is untouched. The WIT file is a spec artifact, not an implementation claim.

## Reconciliation with RFC-0052 v0 non-goals

- **Roles are not a styling API.** RFC-0052 v0 non-goals record "styling APIs (tokens are renderer-frozen)". The `primary`/`secondary` role is **semantics that select existing frozen tokens**, not a styling API: primary selects `color.accent` + `accent-border`, secondary selects `color.surface` + `control-border` — all already frozen in `crates/sico-ui-renderer-d2d/src/tokens.rs` (ADR-0020 decision 2). The guest never supplies a color, radius, type size or border-width parameter; the **token table stays renderer-frozen** and grows no guest-controlled token.
- **Focus/disabled are new state surfaces, not token changes.** Keyboard focus and the disabled state are introduced through a **new versioned interface** (`ui@1.1`/`ui@2`) and the corresponding host state surface, not by editing the renderer-frozen token model. The 2px focus ring consumes the already-frozen `FOCUS_BORDER_WIDTH` constant (`tokens.rs:70`); the disabled identity uses already-frozen surface/text tokens. Neither introduces a new token or a guest-stylable token.
- **Code truth.** `UiNode` (`crates/sico-ui-renderer-d2d/src/tree.rs:95-115`) has **no** `role`/`enabled`/`focused`/`selected` field; the renderer `NodeKind` (`crates/sico-ui-renderer-d2d/src/tree.rs:27-44`) has exactly 8 variants (`Root`/`Column`/`Row`/`Text`/`Button`/`Dropdown`/`ImagePreview`/`Progress`). The host-core `UiNodeKind` (`crates/sico-host-core/src/ui.rs:14`, 7 variants including `Input`/`Status`) is a **different** enum and is not the set this RFC extends. Every role/enabled/focus/widget declaration here is an **additive** declaration on the renderer's 8-kind set — the 8 kinds stay, and the new widget kinds are appended.

## Compatibility

- **Wire/ABI:** all additions are append-only. Existing discriminants, payloads, signatures and error codes are unchanged; no field renamed (identifiers stay English, AGENTS §7).
- **`button(parent, label)` unchanged:** it keeps its v1 signature and remains a secondary button. A guest that used it sees no change.
- **Existing guests run unmodified on `ui@2`:** the new constructors, ops and events are simply absent to them; the v1 surface is a strict subset of `ui@2`. Qualifier (RFC-0052 A2 §2.1): **only a guest that match-exhaustively on `ui-error`** must add the new cases; a guest that does not exhaustively match runs unmodified.
- **Observable additions** (`focus`, `text-change`, `text-submit`, `toggle`, `slider-change`, `tab-change`) require a guest to extend its pinned `ui-event` shape to receive them; guests that do not extend it keep receiving only the v1 events.
- **Corpus impact:** the new kinds and guest-declared states change the offline frame/layout corpora **only when they appear in a scene**; re-freezing is owner-authorized in the implementation STEP. The focus ring and hover/pressed are interactive-only and are **not** in the offline corpus (ADR-0022).

## Security and privacy

- **Typed fail-closed everywhere.** All new ops check `limit+1` before allocation or OS side effects (M28 §3.5); unknown handles, wrong kinds, out-of-range indices, over-long text and bad roles are refused, never defaulted.
- **Bounded inputs.** Text content is bounded by the renderer `MAX_TEXT_BYTES` (64*1024, `tree.rs:19`); option/label/placeholder strings are guest-owned and bounded; slider range, scroll extent and tab count are bounded by constructor parameters (themselves `limit+1`-checked).
- **No new authority.** The UI capability still grants no capture/input/clipboard/credential/process authority (ADR-0018 §4); focus/toggle/select events carry only handles and bounded scalars, no host path or diagnostic text crosses the boundary.
- **Determinism.** Guest-declared states are frozen values in the tree; disabled/focused rendering is a pure function of the tokens — no live system theme, dark-mode or accent is read into an offline frame (ADR-0022, M28 §5).

## Alternatives

- **Infer `primary`/`secondary` from label text, position or handle id:** rejected — M28 §3.4 forbids inference; a typed role parameter is the only honest form, and a guest that only ever calls `button` gets the v1 default (secondary) with no ambiguity.
- **Native OS controls** (Win32 combobox, edit control, trackbar): rejected — the ADR-0018 renderer is a self-draw Direct2D adapter; native controls would bypass the draw stack, the determinism contract and the default-deny authority model.
- **`enabled` as host overlay state (not model):** rejected — disabled rendering must be part of the deterministic offline corpus (U2 exit evidence) and is guest-declared like `text`/`progress`; putting it in the overlay would make the offline corpus unable to render a disabled control.
- **Guest-side focus traversal (no host Tab):** rejected — focus traversal is a host-presentation concern (ADR-0022); a guest cannot reliably implement "Tab order matches visual order" because it does not own the layout/hit geometry.
- **New widget kinds as separate versioned packages** (`ui-widgets@1`): rejected — the widget set is one cohesive `ui@2` surface; splitting it across packages would break the "one surface, one event queue, one default-deny grant" invariant.

## Validation and acceptance criteria

1. **Roles/disabled corpus.** Deterministic offline corpus coverage for primary/secondary/disabled states (each a frozen frame); `ScriptedUi` vs real Direct2D guest-observable parity; visually audited PNGs (M24 skill, evidence class `clean-room-consumer`).
2. **Focus order.** Real-window test: Tab/Shift+Tab visit focusable, enabled controls in visual reading order; disabled controls are skipped; the focused control renders the 2px focus ring.
3. **Activation.** Enter/Space on a focused button/dropdown/checkbox/toggle/text-input/tab produces the corresponding event; a disabled focused-eligible control produces no event. `not-enabled` is exempt under criterion 5 until an error channel exists.
4. **Widget suites.** Each of the 8 primitives passes layout/hit corpus, deterministic offline frame corpus, `limit+1` refusal tests and `ScriptedUi` parity (U3 exit evidence).
5. **Refusal matrix.** Every row of S5 has a negative test proving the typed refusal fires before allocation; no path truncates or clamps. **Exempt:** `closed-overlay` (no op can target an overlay today — declared-but-unproduced, RFC-0064 §S2), `event-overflow` (no producer exists: the overflow flag is host-side only and `poll-event` has no error channel — declared-but-unproduced), `not-enabled` (disabled activation emits no event because `poll-event`/`wait-event` have no error channel — declared-but-unproduced), and `wrong-role` (an out-of-set value is not expressible at the typed boundary — declared-defensive) are exempt from the per-row negative test until an op can produce them; the gap is stated explicitly (RFC-0052 Amendment A2 §1.2 (C-B), line 87 posture).
6. **Regression.** `verify.ps1 -Scope ui` / `-Scope runner` / `-Scope core` / `-Scope docs` green; `tools/validate-module-boundaries.ps1` green; `sico` remains 100% independent of `Sico Prism` (M28 §3.6).

## Acceptance criteria for owner ratification

- Roles are typed (`ui-role` param), never inferred; `button(parent, label)` is unchanged and secondary.
- `set-enabled` is a guest-declared model state with a deterministic offline disabled identity; activation refusal is typed.
- Focus traversal matches visual order; the 2px focus ring is a delivered state (ADR-0020 consequence cleared); Enter/Space activation works.
- All 8 widget primitives defined with bounded semantics and a typed `limit+1` refusal path; the text-input content bound is the renderer `MAX_TEXT_BYTES` (64*1024, `crates/sico-ui-renderer-d2d/src/tree.rs:19`), explicitly distinguished from the host-core `MAX_TEXT_BYTES` (4096, `crates/sico-host-core/src/ui.rs:8`), and the renderer/host-core constants are unchanged.
- `ui-error`/`ui-event` appends keep wire order; `wit/script-ui-v1/ui.wit` untouched; offline determinism invariant intact (ADR-0018 §3, ADR-0020, ADR-0022).
- All positive/negative cases pass with the evidence classes named above.

## Links

- [`RFC-0052`](./RFC-0052-native-ui-source-binding-v0.md) — the `ui@1` surface this extends.
- [`RFC-0052 Amendment A1`](./RFC-0052-amendment-A1-host-provider-ui-surface.md) — host-provider home.
- [`RFC-0064`](./RFC-0064-script-ui-event-wait-and-dropdown-v0.md) — `wait-event` and the host-owned dropdown popup (`select` delivery) this builds on.
- [`ADR-0022`](../adr/ADR-0022-interactive-window-presentation-motion-engine-v0.md) — presentation-layer overlay (focus/hover/pressed/popup), clock isolation, reduced motion.
- [`ADR-0020`](../adr/ADR-0020-prism-v1-token-set.md) — Prism v1 tokens the roles/disabled/focus rendering uses.
- `wit/script-ui-v1/ui.wit` — the untouched `ui@1.0.0` surface; `wit/script-ui-v2/ui.wit` — the draft `ui@2.0.0` target.
