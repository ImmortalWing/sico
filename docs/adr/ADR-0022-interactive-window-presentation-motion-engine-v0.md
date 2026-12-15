# ADR-0022: Interactive Window Presentation and Toggleable Motion Engine v0

> - status: **accepted** (owner directive 2026-12-15「两套都接受」; M27 Phase H0 入口门 5 合同冻结 / M28 Phase U0 入口门 3 合同冻结)
> - date: 2026-12-15
> - owners: autonomous-agent
> - supersedes: -
> - superseded-by: -
> - depends: ADR-0018 (renderer home, drawing stack, determinism contract, authority), ADR-0020 (Prism v1 token set), RFC-0052 + Amendment A1 (`ui@1` host-provider surface), RFC-0052 Amendment A3 (the accepted `select` narrowing), M28 plan `docs/plans/M28-native-ui-interaction-motion-controls.md` §1–§4
> - pairs: RFC-0064 (`wait-event` extension and dropdown popup semantics), RFC-0065 (roles, focus, disabled, extended controls)

## Context

M24 delivered a deterministic offscreen Direct2D/DirectWrite renderer, a Win32 window shell and event pump, and the default-deny `sico:script/ui@1.0.0` surface. The renderer invariant that makes the frame corpus trustworthy is that **a frame is a byte-identical pure function of the UI tree plus the frozen token table** (ADR-0018 §3), re-freeze-authorized as the Prism v1 set (ADR-0020). That invariant is enforceable only because the offline render path reads nothing about the real world: no wall-clock, no system theme, no live DPI scale, no animation timer.

M28 closes the four platform-base gaps an authored desktop application hits today (M28 plan §1). Two of them are presentational — interactive feedback/motion (hover/pressed state, 120–180 ms easing) and the dropdown popup — and one is a window-lifecycle gap:

1. **Motion needs a clock; determinism forbids one.** Hover/pressed colour interpolation, the 160 ms panel expand and the 180 ms overlay fade all need time to vary. Putting any time read into the offline path would silently change the frozen frame digests and turn the corpus into a host-clock-dependent artefact. The clock therefore needs a home that is isolated from the offline render path by construction, not by discipline.
2. **Windows are created hidden.** `crates/sico-ui-renderer-d2d/src/shell/win.rs` calls `CreateWindowExW` with no `WS_VISIBLE` and never calls `ShowWindow`; a granted UI run therefore creates a real OS window that is never shown. This is deliberate for headless test isolation (the `ui_*` corpus and the `ScriptedUi` parity fixtures all run against a hidden window), but it means a double-clicked `.sapp` UI application launches with no visible window at all. The `.sapp` → `sico-desktop-host open` → in-process Script runner path (`crates/sico-desktop-host/src/lib.rs` `open_command` / `requires_ui_runner` / `resolve_ui_runner`) already reaches the runner for a granted `script.ui` package; what is missing is an explicit visibility decision at that boundary.
3. **Reduced-motion accessibility.** Desktop users who disable animation in Windows settings must not be shown motion. The platform exposes that preference through `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)`; the runner/renderer today never consult it.

These are decisions about *where* behaviour lives, not about what the guest can call: the guest-visible surface (`wait-event`, the dropdown popup event, roles, focus, disabled, new widget kinds) is frozen by RFC-0064 and RFC-0065. This ADR freezes only the presentation-layer architecture those RFCs rely on.

## Decision drivers

- **Determinism**: the offline frame/layout/event corpora must remain pure functions of `(tree, client-size, token-set)`; a motion clock in the offline path is a silent corpus breaker.
- **Accessibility**: reduced-motion preference must degrade animation to instant state switching, without weakening any contract.
- **Honesty / no guessing** (M28 plan §3.4): interactive visibility must be an explicit, typed switch — never inferred from a TTY, an environment variable, a handle id or the label text of a control.
- **Safety**: all Win32/D2D `unsafe` stays inside `crates/sico-ui-renderer-d2d/src/{render,shell}/`; the shell's thread affinity stays pinned by an explicit `!Send`/`!Sync` marker (STEP-0585), not by an accidental field.
- **Non-interference** (M28 plan §2 gate 4): M28 must not delay or alter the M25 v1.0 release gates; headless behaviour must stay bit-for-bit identical for existing consumers.

## Considered options

### Option A — one clock everywhere, feature-flagged

Keep a single `AnimationClock` inside the renderer core and read it from both the offline render pass and the interactive shell, guarding the offline reads behind a `motion_enabled` flag.

Rejected: the guard is discipline, not structure. A frame digest that depends on a flag the caller must remember to pass is exactly the kind of silent corpus drift the frozen digest exists to prevent, and it makes the "clock-free offline frame" rule unauditable by inspection of the offline path.

### Option B — animation state in the guest-visible tree model

Give `UiNode` a `selected` / `hovered` / `pressed` / `focused` field and let the guest set it (an explicit model-extension posture, the A2 option of RFC-0052 Amendment A3). The frame then still is a pure function of the tree, with motion as a guest-driven state.

Rejected for this ADR: it forces guest-visible churn (a new state op, a new event producer, a tree-model change and a frame-corpus re-freeze for the new states) in order to solve what is a host-side presentation problem, and it makes the offline corpus depend on the *user's pointer*, which is not a tree input. The A3 amendment already accepted the narrower A1 posture for `select`; RFC-0064 carries the dropdown popup back as a host-owned overlay rather than a model field. Presentation-layer state belongs to the presentation layer.

### Option C — presentation-layer overlay with an isolated clock (chosen)

A host-side presentation overlay — hovered/pressed handle, open dropdown popup, keyboard focus, and the motion clock — sits between the guest tree and the frame that is presented to an interactive window. Offline rendering never sees it. Interactive rendering is a pure function of `(tree, presentation-overlay, client-size, token-set)`.

Adopted: the overlay keeps the guest tree (and hence the offline corpus) untouched, motion is structurally impossible in the offline path, and a disabled overlay degrades the interactive path back to the exact offline frame.

## Decision

1. **Presentation-layer animation clock isolation.** All motion state — the hover/pressed colour interpolation (120 ms ease-out), the panel expand (160 ms) and the overlay fade (180 ms) — lives exclusively in the **interactive window-shell presentation loop** (`crates/sico-ui-renderer-d2d/src/shell/`), driven by a single presentation-owned clock. That clock is read only inside the interactive presentation loop; the offline render path (`D2dUiBackend::render_frame`, layout, hit-testing, frame and event corpora) contains **no** time read, so offline frames remain clock-free pure functions of `(tree, width, height, token-set)` as ADR-0018 §3 and ADR-0020 require. Motion is toggleable: with motion off, the interactive loop applies each state change instantly.
2. **Interactive frames may depend on the overlay; offline frames must not.** The presented interactive frame is a pure function of `(tree, presentation-overlay, client-size, token-set)`, where the overlay is host-side (hovered handle, pressed handle, open popup and its open progress, keyboard focus, caret/selection for a text input). The overlay never enters the guest tree, never becomes a guest-visible state field, and is never consulted by `render_frame`; an offline call with an empty overlay reproduces the frozen offline frame byte-for-byte.
3. **Reduced-motion degradation.** At interactive shell initialisation the host queries the system animation preference once via `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)`. A `false` result (reduced motion requested) degrades every transition to an **instant state switch** — hover/pressed colour, panel expand and overlay fade all apply with zero interpolation, so the final pixel state is identical to motion-enabled. A failed query degrades to the same instant path (fail-safe accessible): a broken preference read must never force animation on a user who asked for none. The result is cached for the shell's lifetime, is presentation-only, and never feeds an offline frame.
4. **Interactive vs headless window visibility switch.** Window creation stays hidden by default, exactly as today (`CreateWindowExW` without `WS_VISIBLE`, no `ShowWindow`), preserving headless corpus isolation. A new explicit, typed `PresentationMode { headless, interactive }` decides visibility at the runner/host boundary and defaults to `headless`: only `interactive` calls `ShowWindow(SW_SHOW)` after the window is created. Interactive presentation is requested by `sico-runner --grant-ui --show-window`, and by `sico-desktop-host open` for a granted `script.ui` `.sapp` package, so a **double-clicked `.sapp` shows its window** while every headless `ui_*` corpus test and `ScriptedUi` fixture stays hidden with zero change. The mode is never inferred from a TTY, an environment variable, a handle or a label (M28 plan §3.4).
5. **No new guest-visible state.** This ADR adds no WIT member and no tree-model field; every change it describes is host-side. The guest-visible additions are frozen by RFC-0064 and RFC-0065, which are wire-compatible appends on the existing append-only `ui@1` surface and must therefore keep every existing discriminant and signature.

## Consequences

- **Positive.** The clock-free offline invariant survives motion by construction, so the frozen frame/layout/event corpora and the runner G5 digest do not change on motion code landing; reduced-motion users get an instant, contract-identical result; and a `.sapp` double-click finally presents a visible window.
- **Negative / cost.** Interactive rendering becomes a two-input function `(tree, overlay)`, so interactive frame evidence must be captured through the interactive loop and cannot be asserted against the offline corpus; the overlay introduces an interactive-only state machine (open/close of a popup, focus ring) that needs its own, separately labelled evidence rather than being merged into the offline corpus.
- **Evidence-host rule.** Frame corpora remain evidence-host local (ADR-0018 §3, STEP-0716). Interactive motion evidence is **real Windows x64 runner evidence** (M28 plan §1): hover/pressed/popup/reduced-motion and the idle-CPU budget are proven on a real window, never by an offline digest. The offline determinism claim and the interactive motion claim are distinct evidence classes and are never substituted for one another.
- **Non-claims of this ADR.** No `wait-event`, no dropdown popup semantics, no button role, focus, disabled or new widget primitive is delivered or claimed here; those are RFC-0064/RFC-0065 and land in later STEPs. No implementation is implied by acceptance of this ADR.

## Validation

- **Offline determinism preserved**: `verify.ps1 -Scope ui` green with motion code compiled in; the `ui_frame_determinism` and frame/layout corpora byte-identical, since the offline path performs no time read.
- **Interactive mode**: real-window test on Windows x64 verifying hover/pressed/dropdown-open behaviour, an instant switch under reduced motion (`SPI_GETCLIENTAREAANIMATION` = `false`), and idle CPU near 0% while waiting for input.
- **Safety invariants intact**: explicit `!Send`/`!Sync` compile-time negative assertions on the shell survive; no unhandled Win32 error, no leaked GDI/COM/window handle, clean exit 0.
- **Non-interference**: `verify.ps1 -Scope runner` / `-Scope core` / `-Scope docs` green; `sico` remains 100% independent of `Sico_Prism`.

## Revisit conditions

- A request to author motion from *guest-visible* state (for example a guest-driven timeline or a deterministic animated frame corpus) would reopen Option B and require a new model-capability ADR plus a corpus re-freeze.
- Supporting macOS/Linux/Android interactive UI would change the reduced-motion query and the visibility switch from a Windows-specific call into a platform adapter surface.
- Any plan to expose the animation clock to the offline path, or to read system dark-mode/accent into a deterministic frame, is explicitly out of scope (M28 plan §5) and would require a fresh ADR.

## Links

- [`ADR-0018`](./ADR-0018-native-renderer-fluent-subset-v0.md) — renderer home, Direct2D/DirectWrite stack, determinism contract, default-deny authority.
- [`ADR-0020`](./ADR-0020-prism-v1-token-set.md) — Prism v1 token set (supersedes the ADR-0018 §2 token table only).
- [`RFC-0052`](../rfc/RFC-0052-native-ui-source-binding-v0.md) + [Amendment A1](../rfc/RFC-0052-amendment-A1-host-provider-ui-surface.md) — the `ui@1` host-provider surface.
- [`RFC-0052 Amendment A3`](../rfc/RFC-0052-amendment-A3-ui-selection-model.md) — accepted `select` narrowing this work builds on.
- [`RFC-0064`](../rfc/RFC-0064-script-ui-event-wait-and-dropdown-v0.md) — `wait-event` and dropdown popup semantics.
- [`RFC-0065`](../rfc/RFC-0065-script-ui-roles-focus-disabled-controls-v0.md) — roles, focus, disabled, extended controls.
- `docs/plans/M28-native-ui-interaction-motion-controls.md` §2 gate 3, §3 invariant 3, §4 Phase U0.
- `crates/sico-ui-renderer-d2d/src/shell/win.rs` (hidden window, event pump), `src/tokens.rs` (`FOCUS_BORDER_WIDTH` 2, `PANEL_RADIUS` 6), `runner/sico-runner/src/ui.rs` (`ui@1` binding), `crates/sico-desktop-host/src/lib.rs` (`.sapp` open path).
