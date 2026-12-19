# M28 execution plan: Native UI interaction, motion engine and extended controls

> - status: `in progress`（U0 合同集 ADR-0022 + RFC-0064/0065 已由 owner 2026-12-15 追认；WP2 `ui@1.1` 已实现，U3/U4 与整体出口未完成）
> - scope: core native UI mechanism track (`sico-ui-renderer-d2d` / `sico-runner` / `sico-desktop-host` / `wit/script-ui-*`; does **not** block M25 v1.0 release gate)
> - step reservation: **no STEP numbers reserved** (allocated only when entry gates and accepted RFC/ADR contracts are satisfied)
> - repository boundary: **`sico` is the standalone language and UI base** — it owns widget primitives, interactive state machines, event waiting, window presentation, and the toggleable motion engine; **`Sico Prism`** is an external consumer repository owning design-system parameters (`DESIGN.md`), reference applications (`apps/gallery`, `apps/converter`), and visual reference frames, with zero reverse dependency from `sico` to `Sico Prism`
> - evidence discipline: offline frame/layout corpora remain strictly pure functions of `(tree, client-size, token-set)` with zero clock reads; interactive motion, hover/pressed feedback, and real double-click `.sapp` launch must be proven with real Windows x64 runner evidence

---

## 1. Mission and target positioning

M24 established the minimal native UI foundation (`sico:script/ui@1`, deterministic offscreen Direct2D/DirectWrite rendering, Win32 window shell, point→handle hit-testing, and default-deny UI authority). However, real desktop applications authored on top of Sico (such as `Sico Prism` Gallery and Converter) currently hit four concrete platform-base gaps:

1. **Interactive event loop & window visibility**: `poll_event()` is strictly non-blocking (causing busy-spin loops to exhaust fuel and burn CPU), and windows default to hidden (`CreateWindowExW` without `ShowWindow`) for headless test isolation.
2. **Interactive feedback & motion**: Buttons and dropdowns have no hover/pressed state machine, no dropdown popup menu or `select` dispatch, and no smooth color/panel transitions (120ms–180ms ease-out).
3. **Component roles & keyboard accessibility**: No explicit primary/secondary button semantics, no disabled state, and no keyboard Tab focus traversal or visible focus ring.
4. **Missing foundational controls**: Only 8 node kinds exist (`window`, `column`, `row`, `text`, `button`, `dropdown`, `image_preview`, `progress`). Common desktop workflows require `text_input`, `checkbox`/`toggle`, `slider`, `card`/`divider`, `scroll`, and `tabs`.

M28 closes these gaps cleanly inside the `sico` base while preserving every M24 safety, determinism, and module-boundary invariant.

---

## 2. Entry gate

Implementation work in M28 may start only when the following entry conditions hold:

| # | Condition | Current status |
|---|---|---|
| 1 | M24 core renderer (`sico-ui-renderer-d2d`), `ui@1` runner wiring, and deterministic layout/frame/event corpora green | **satisfied** (`verify.ps1 -Scope ui` green) |
| 2 | Unidirectional base boundary enforced (`sico` has zero reverse dependency on `Sico Prism`) | **satisfied** (2026-12-14) |
| 3 | M28 architecture ADR (toggleable presentation-layer motion + interactive window mode) and per-phase WIT RFCs accepted by owner | **satisfied**（ADR-0022 + RFC-0064/0065，owner 2026-12-15 追认） |
| 4 | Non-interference invariant: M28 does not delay or alter M25 v1.0 release gates | **active policy** |

Contract drafting (Phase U0) and non-breaking renderer/runner ergonomics may proceed in parallel with M24/M25 without expanding the v1.0 release gate.

---

## 3. Architectural boundaries and invariants

All M28 deliverables must obey the repository layering and Win32/D2D safety rules (`tools/validate-module-boundaries.ps1`, `sico-m24-win32-ui`):

1. **Pure compiler core**: `sico-lexer`, `sico-parser`, `sico-semantics`, `sico-ir`, `sico-codegen-wasm`, and `sico-cli` never depend on Win32, Direct2D, or runner crates.
2. **Isolated platform `unsafe`**: All Win32/Direct2D/DirectWrite `unsafe` code remains strictly confined to `crates/sico-ui-renderer-d2d/src/{render,shell}/`; every handle-owning type stays explicitly `!Send` / `!Sync` with compile-time negative assertions.
3. **Deterministic offline vs. interactive presentation split**:
   - Offline rendering (`D2dUiBackend::render_frame`, frame/layout corpora) **never** reads wall-clock time, system theme, live DPI, or animation timers; every frame is a byte-identical pure function of `(tree, width, height, token-set)`.
   - Motion interpolation (120ms hover/pressed, 160ms panel expand, 180ms overlay) lives exclusively in the interactive window-shell presentation loop, can be toggled off, and degrades to instant state switching when reduced motion (`SPI_GETCLIENTAREAANIMATION` = false) is requested.
4. **Explicit semantics, zero guessing**: Primary/secondary button roles, disabled states, and widget kinds must be declared via typed WIT/API parameters — never inferred from label text, position, or handle IDs.
5. **Typed fail-closed everywhere**: Unknown handles, wrong parent/node kinds, `limit+1` budgets (nodes, depth, text bytes, options, scroll bounds), and ungranted capabilities fail before allocation or OS side effects.
6. **Unidirectional consumer relationship**: `sico` never imports files or tests from `Sico Prism`; `Sico Prism` consumes `sico` binaries and contracts from the sibling repository.

---

## 4. Phased work breakdown

### Phase U0: Motion ADR and extended UI WIT RFC freeze

- **Deliverables**:
  - `ADR` — *Interactive Window Presentation, Event Waiting, and Toggleable Motion Engine*: defines the presentation-layer animation clock isolation, reduced-motion degradation, and interactive-vs-headless window visibility switch (including `.sapp` double-click via `sico-desktop-host`).
  - `RFC` — *Interactive Event Wait & Dropdown Popup Semantics* (non-breaking `ui@1` behavior + optional `wait-event` extension).
  - `RFC` — *Component Roles, Focus/Disabled States, and Extended Controls (`ui@1.1` / `ui@2`)*: explicit button role (`primary` / `secondary`), `set-enabled`, keyboard focus traversal contract, and new widget primitives (`text-input`, `checkbox`, `toggle`, `slider`, `card`, `divider`, `scroll`, `tabs`).
- **Exit evidence**: Contracts reviewed and accepted; negative/limit+1 refusal matrices frozen before production code changes.

### Phase U1: Interactive feel, non-spinning event loop, and motion v0

- **Deliverables**:
  - **Non-spinning event loop**: host-side bounded wait/sleep on empty `poll-event` (or `wait-event` using `MsgWaitForMultipleObjects`) so interactive desktop apps idle near 0% CPU and do not exhaust fuel while waiting for user input.
  - **Interactive window visibility**: explicit interactive presentation flag (`sico-runner --grant-ui --show-window` and `sico-desktop-host open` for `script.ui` `.sapp` packages) while keeping headless tests hidden by default.
  - **Hover / pressed state & 120ms color transitions**: shell-level pointer tracking (`WM_MOUSEMOVE`, `WM_MOUSELEAVE`, `WM_LBUTTONDOWN`/`UP`) driving smooth 120ms ease-out color interpolation on buttons and dropdowns in interactive mode.
  - **Dropdown popup & `select` dispatch**: clicking a dropdown opens a bounded option list overlay (160ms expand in interactive mode) and dispatches `ui_event.select(handle, index)` on item click.
- **Exit evidence**: Real window tests verifying hover/pressed/dropdown-select behavior, zero CPU busy-spin during idle wait, and byte-identical offline frame/layout corpora unaffected by motion code.

### Phase U2: Component roles, disabled state, and keyboard accessibility

- **Deliverables**:
  - Explicit primary/secondary button role API and rendering (`color.accent` + `accent-border` vs. `color.surface` + `control-border`).
  - Disabled state (`set-enabled`) preventing pointer and keyboard activation with distinct visual rendering.
  - Keyboard Tab / Shift+Tab focus order matching visual reading order, visible 2px focus ring (`border.focus` with 2px offset), and Enter/Space activation.
  - Reduced-motion check (`SPI_GETCLIENTAREAANIMATION`) degrading all transitions to instant state changes.
- **Exit evidence**: Deterministic corpus coverage for primary/secondary/focused/disabled states, `ScriptedUi` vs. real Direct2D guest-observable parity tests, and visually audited PNGs.

### Phase U3: Foundational desktop widget primitives

- **Deliverables**:
  - `text_input`: single-line UTF-8/CJK text entry, caret, selection, placeholder, `change`/`submit` events, `MAX_TEXT_BYTES` and `limit+1` refusal.
  - `checkbox` & `toggle`: boolean state controls with `toggle` event and focus/disabled support.
  - `slider`: bounded numeric range control with pointer drag and keyboard arrow stepping.
  - `card` & `divider`: visual grouping surface (`color.surface`, 6px panel radius, 1px border) and 1px separator.
  - `scroll`: bounded vertical/horizontal viewport clipping with wheel/scrollbar navigation and hit-test coordinate translation.
  - `tabs`: structured multi-view switching container.
- **Exit evidence**: Each new widget ships with layout/hit corpus, deterministic offline frame corpus, negative/limit+1 refusal tests, and `ScriptedUi` parity tests.

### Phase U4: Verification, budgets, and exit audit

- **Deliverables**:
  - Full `sico-ui-renderer-d2d` + `verify.ps1 -Scope ui` / `-Scope runner` / `-Scope core` / `-Scope docs` green with zero `ENV_LIMIT`.
  - Measured interactive budgets: idle CPU < 1% while waiting for events, bounded memory/handle count across 1,000+ frames and window open/close cycles, clean teardown with exit code 0.
  - Consumer compatibility confirmation: external `Sico Prism` apps (`gallery`, `converter`) build and run cleanly on the upgraded `sico` base with zero compiler/runtime patches.
  - M28 exit audit report.

---

## 5. Non-goals

M28 explicitly does **not** include:

- Moving `Sico Prism` design docs, reference apps (`converter`, `gallery`), or cross-repo tests back into the `sico` repository.
- Decorative looping animations, physics/spring particle engines, 3D/GPU shader pipelines, or reading system dark-mode/accent/clock into deterministic offline frames.
- Replacing `sico-ui-renderer-d2d` with Electron, WebView2, WinUI 3 / Windows App SDK runtime, or any external GUI framework.
- Claiming macOS, Linux, or Android native UI parity without real native runner evidence on those platforms.

---

## 6. Exit gates

M28 is GO only when all gates below pass with verifiable evidence:

1. **Contracts frozen**: Phase U0 ADR and WIT RFCs accepted; zero undocumented ABI or semantic drift.
2. **Interactive & motion discipline**: Idle wait eliminates fuel exhaustion / CPU spin; hover/pressed/dropdown/reduced-motion verified on real Windows x64 windows; offline frame/layout corpora remain 100% deterministic and clock-free.
3. **Accessibility & roles**: Primary/secondary buttons, disabled controls, and keyboard focus order/ring pass automated tests and visual audit.
4. **Extended controls**: All Phase U3 widgets pass layout, hit-test, frame determinism, `limit+1`, and `ScriptedUi` parity suites.
5. **Win32/D2D safety**: Zero unhandled Win32 errors, zero leaked GDI/COM/window handles, explicit `!Send`/`!Sync` negative compile assertions intact, clean process exit 0.
6. **Regression & boundary**: `tools/validate-module-boundaries.ps1`, `verify.ps1 -Scope ui|runner|core|docs` green, and `sico` remains 100% independent of `Sico Prism`.
