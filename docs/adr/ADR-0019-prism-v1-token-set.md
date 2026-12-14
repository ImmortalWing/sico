# ADR-0019: Prism v1 token set — Sico Prism design-system freeze (supersedes fluent-subset-v0)

> - status: **Accepted by tower sign-off (delegated from owner 2026-12-14 direction), pending owner ratification**
> - date: 2026-12-14
> - owners: autonomous-agent
> - supersedes: ADR-0018 §2 token table (`fluent-subset-v0` — the renderer architecture, the drawing stack, the determinism contract and the authority model of ADR-0018 §1/§3/§4 are **unaffected**)
> - superseded-by: -
> - depends: ADR-0018 (renderer home, Direct2D/DirectWrite stack, determinism contract, authority), RFC-0052 (`ui@1` surface), Sico Prism DESIGN.md §3–§5, Sico Prism STEPS.md Task 1/2/4, STEP-0716

## Context

ADR-0018 froze the *Fluent-subset* token table (`TOKEN_SET_VERSION = "fluent-subset-v0"`) as the v0 renderer contract: the Fluent light-theme colour ramp, the Windows 11 accent blue, 4px corner radius and Fluent control geometries (`SPACING` 8 / `WINDOW_PADDING` 16) and a four-role type ramp. Sico Prism — the named design system for the Sico native UI (DESIGN.md, STEPS.md) — replaces that table: a Prism teal accent ramp, a warm-paper background, the `space`/`radius`/`border` geometry set and a seven-role type ramp (`display` 28/36, `title` 24/32, `section` 18/26, `body` 14/22, `label` 13/20, `caption` 12/18, `code` 13/20).

Sico Prism STEPS.md Task 1 Step 4 requires the `fluent-subset-v0` → `prism-v1` relationship to be recorded by an accepted contract **before** production code changes, and Task 4 Step 5 requires the accepted contract number in the frame-corpus evidence. This ADR is that record. It authorises nothing beyond the token table: the renderer architecture, drawing stack, determinism contract and authority model stay exactly as ADR-0018 §1/§3/§4 decided them.

## Decision

1. **`prism-v1` supersedes `fluent-subset-v0` as the frozen token set.** `crates/sico-ui-renderer-d2d/src/tokens.rs` is the single source of the Prism constants (the exact values in Sico Prism STEPS.md Task 2 Step 3, plus the DESIGN.md §3/§5 roles `radius.panel`, `border.focus`, the full 4px `space` grid and the `display`/`label`/`code` type roles). The `0xRRGGBB` packed representation, `to_color_f`, `TextRole` and every public node/render signature are unchanged; a token change remains a new renderer version.
2. **What changed (and only this):** the colour ramp (`ACCENT` `#007C83`, `ACCENT_BORDER`/`ACCENT_HOVER` `#006A70`, `ACCENT_PRESSED` `#00585E`, `ACCENT_HIGHLIGHT` `#18B7B0`, `BACKGROUND` `#F5F4F0`, `SURFACE_SUBTLE` `#ECEBE6`, `CONTROL_BORDER` `#C9CDD0`, `TEXT_PRIMARY` `#1D232A`, `TEXT_SECONDARY` `#56616C`, `WARNING` `#8A4B00`, `ERROR` `#B3261E`, `SUCCESS` `#237A57`); the geometry (`SPACING` 8→12, `WINDOW_PADDING` 16→24, `MIN_BUTTON_WIDTH` 64→80, plus `PANEL_RADIUS` 6, `FOCUS_BORDER_WIDTH` 2 and `space.1/2/4/5/8` = 4/8/16/20/32); the type ramp (`TITLE_SIZE` 20→24 with line height 28→32, `SUBTITLE_SIZE` 16→18 with 22→26, `BODY_LINE_HEIGHT` 20→22, `CAPTION_LINE_HEIGHT` 16→18, plus `DISPLAY` 28/36, `LABEL` 13/20, `CODE` 13/20). No rendering rule, layout algorithm, node kind, capability or error path changed.
3. **Re-freeze authorisation:** the change to the token table invalidates both the frame corpus (`tests/frame_corpus.rs`) and the token-dependent layout/hit corpus (`tests/layout_corpus.rs`), plus the runner G5 guest evidence (`runner/sico-runner/tests/ui_frame_determinism.rs`). All three are re-frozen in STEP-0716 from live output of `examples/frame_digest.rs`, `examples/layout_digest.rs` and the runner test, verified identical across two separate processes. No digest was hand-edited and no assertion was relaxed, ignored or widened.
4. **Evidence-host rule:** the frame corpus is evidence-host local (ADR-0018 §3). The 2026-11-20 freeze (STEP-0678, owner-approved option B) had pinned the `controls` digest to the CI `windows-2025` host and accepted a local mismatch. STEP-0716 moves the evidence host **back to the local machine** for all four scenes; the CI `windows-2025` host must re-freeze and register its own values on its next run, otherwise `tools/run-ci.ps1` goes red there. The evidence JSON records the host identity (Windows build + machine name) with each freeze.
5. **Alternatives rejected:** keep `fluent-subset-v0` and add a Prism *overlay* token module (two competing frozen sets in one crate, breaking the "single source of tokens" rule of STEPS.md Task 2); a new crate for Prism tokens (splits the frozen contract across crates for no isolation benefit); renaming the `TextRole` variants to the DESIGN.md role names (a public API change that ADR-0018 does not authorise and that no task requires).

## Consequences

- The layout and frame corpora, and the runner G5 digest, change together; a digest change here is a deliberate re-freeze, never a regression signal to chase.
- Hosts that rasterise glyphs differently from the evidence host report a frame mismatch; that is the expected evidence-host-local behaviour ADR-0018 §3 scoped, not a rendering defect.
- Component work still owed (DESIGN.md §6/§8: primary/secondary button roles, focus ring, disabled/hover states, status colours) has no production consumer yet; those colours and radii are frozen constants with no draw call, and must not be read as delivered states.
