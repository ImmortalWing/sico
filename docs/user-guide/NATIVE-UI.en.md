> [English](./NATIVE-UI.en.md) · [中文](./NATIVE-UI.md)

# Current native UI capabilities

Platform: Windows x64. Headless is the default. This capability summary is not an M24/M28 overall GO or production claim.

## Available

| Surface | Capabilities |
|---|---|
| `ui@1.0` | Window, columns/rows/text, button, dropdown, image preview, progress, state/image operations, poll-event and run; existing ABI remains compatible |
| `ui@1.1` | Appends `button-role`, `set-enabled`, `set-focus`, `wait-event` and the `focus` event |
| Interaction | Popup `select(handle,index)`, Tab/Shift+Tab, Enter/Space, Escape dismissal and a 2px focus ring |
| Visibility | Hidden by default; explicit `--show-window` or the desktop-host UI open path shows the window |

A Sico module using a new intrinsic imports `ui@1.1` and declares `ui_role` (primary/secondary) plus the four-case `ui_event`; old modules keep importing 1.0. See `wit/script-ui-v1.1/ui.wit` and `tests/end-to-end/script-ui-1-1.sico`.

## Boundaries

- UI authority is default-deny; denied calls return `authority-denied`, and no backend means no advertised interface.
- The tree owns role/enabled. Focus/popup are host presentation state; offline frames read no clock and draw neither focus ring nor popup.
- Disabled controls emit no activation and are skipped by Tab. Invalid handles/kinds and limit+1 inputs fail closed.
- There is still no separate guest-reachable render-failed error surface. Frame read-back and input injection are host audit facilities.
- U3 widgets, motion and cross-platform native UI are outside this slice.

## Re-check

```powershell
.\tools\verify.ps1 -Scope ui
cargo test --offline -p sico-ui-renderer-d2d
```

Key tests: `ui_source`, `ui_click_routing`, `ui_idle_wait`, `frame_corpus`, `layout_corpus`, and `real_backend_routes_dropdown_and_keyboard_focus`. Prism converter acceptance is a separate nine-case suite.
