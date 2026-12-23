# Sico Native Direct2D UI, Harness Grants, and MCP

## Native Direct2D UI (`ui@2.0.0`, Windows x64)

Sico renders native Win32 + Direct2D UIs with zero WebView/Electron and deterministic offline frames (`--dump-frame`).

### Available Themes (`--theme <NAME>`)

- **Recommended (`prism-v2`, `Noto Sans SC` + `Cascadia Mono`)**:
  - `cobalt-mica` — clean cool neutral Mica paper, quartic calm motion (`140/180/200 ms`)
  - `cobalt-prism` — crisp optical Prism with chromatic edges & diamond knobs, quintic snap (`75/110/120 ms`)
  - `cobalt-glass` — 16px frosted ice-mist Liquid Glass with pill controls, underdamped spring (`220/260/240 ms`)
  - `terracotta-mica` / `terracotta-prism` / `terracotta-glass` — warm stone variants
- **Frozen v1 baseline**: `v1` / `prism-v1.1`

### Core Launch Commands

```powershell
# Interactive window
"" | sico-runner --grant-ui --show-window --fuel 100000000000 --theme cobalt-glass app.wasm

# Deterministic offscreen BGRA8 frame dump (no OS window)
"" | sico-runner --grant-ui --theme cobalt-mica --fuel 8000000000 --dump-frame out.bgra app.wasm

# Default-deny check (without --grant-ui exits 121)
"" | sico-runner --json app.wasm
```

### `ui@2.0.0` Key Capabilities

- **Containers & layout**: `window`, `column`, `row`, `card`, `divider` (horizontal, adaptive vertical inside `row`/`split`), `scroll`, `tabs`, `split` (max 2 children, `80..=640px`), `spacer`.
- **Controls**: `text` (+ `set_text_role` 0..4), `button` (+ `ui_role`), `dropdown`, `checkbox`, `toggle`, `slider`, `text_input`, `badge` (0..4 tones), `radio_group`, `nav_list`, `image_preview`, `progress`.
- **Runtime theme switch**: `sico.ui.set_theme("cobalt-glass")`.
- **9 typed `ui_event` variants**: `click(id)`, `select(handle, index)`, `closed`, `focus(id)`, `text_change(text)`, `text_submit(text)`, `toggle(id)`, `slider_change(value)`, `tab_change(index)`.
- **Idle event loop**: Always wait with `sico.ui.wait_event(U64.literal(1000))` to stay near 0% CPU while idle.

## Harness Host Grants (`sico-runner`)

| Flag | Purpose |
|---|---|
| `--fs-read-root <DIR>` | Grant read root (`fs`, `fs-dir@1`, streaming read) |
| `--fs-write-root <DIR>` | Grant write root (`fs`, `fs-dir@1`, streaming write) |
| `--allow-net <HOST:PORT>` | Grant exact outbound HTTP endpoint |
| `--allow-env <KEY>` | Allow read-only access to one environment variable |
| `--allow-exec <ALIAS>=<PATH>` | Allow shell-free execution of one binary alias |
| `--exec-sha256 <ALIAS> <HEX>` | Optional SHA-256 pin for `--allow-exec` |
| `--timeout-ms <MS>` | Hard run wall-clock timeout (max 7,200,000 ms) |
| `--fuel <N>` | Deterministic execution fuel ceiling |

Note: On Windows, launching PowerShell child processes via `process@1` requires forwarding `SystemRoot`, `WINDIR`, `TEMP`, `TMP`, `PATHEXT`, `COMSPEC`, `SystemDrive`, and `PATH` in both `--allow-env` and the guest's `env` list.

## `sico-mcp-server` (6 stdio MCP Tools)

- `inspect` — diagnostics + semantic index without executing code
- `validate_fix` — verify one candidate edit against original digest & diagnostics
- `plan_execution` — emit direct-argv execution plan without spawning
- `summarize_execution` — summarize bounded execution logs
- `harness_check` — syntax + static-semantics check of inline Sico source
- `harness_run` — execute inline Sico script with explicit `grants` (or `dry_run: true` to compile only); missing/empty `grants` fails closed with `harness_grant_missing`

```json
{
  "mcpServers": {
    "sico": {
      "command": "sico-mcp-server",
      "args": []
    }
  }
}
```
