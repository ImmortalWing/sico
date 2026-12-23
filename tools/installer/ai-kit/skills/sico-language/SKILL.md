---
name: sico-language
description: >-
  Use this skill when the user asks to write, check, format, compile, debug,
  package, or run Sico (.sico) source files, Sico Harness automation scripts,
  .sapp application packages, or Sico native Direct2D UI applications (ui@1.1 / ui@2.0.0).
---

# Sico Language & SDK Workflow

Sico is a statically typed, deterministic, capability-secure language compiled to WebAssembly Components (`sico:script/program@0.1.0`) and executed by `sico-runner`.

## Core Workflow (Never Skip Runtime Verification)

Always verify changes through the full pipeline — `sico check` passing does **not** guarantee `build` or `run` succeeds:

1. **Static check**: `sico check <file.sico>`
2. **Format**: `sico format --write <file.sico>`
3. **Compile**: `sico build --profile script-v0 -o <file.wasm> <file.sico>`
4. **Run with empty stdin** (prevents `sico-runner` from blocking on EOF in non-interactive shells):
   - PowerShell: `"" | sico run <file.sico>`
   - With JSON summary (harness profile): `"" | sico run --profile harness --json <file.sico>`
   - Direct runner (UI / subprocess / env grants): `"" | sico-runner --json --grant-ui --show-window --theme cobalt-glass <file.wasm>`
5. **Inspect error codes**: `sico explain <E-code>` (also exposed by `sico-lsp` in `data.actionHint`).

## Authority & Safety Rules

- **Default-deny**: Every capability (filesystem, network, env, subprocess, UI) fails closed unless explicitly granted on the CLI (`--fs-read-root`, `--fs-write-root`, `--allow-net`, `--allow-env`, `--allow-exec`, `--grant-ui`).
- **No implicit shell**: Never build `cmd /c`, `powershell -Command`, or `sh -c` strings. Pass allowlisted executable aliases and explicit `argv` lists.
- **Keep secrets out of guest code**: Never hardcode tokens or print ambient environment dumps.

## Detailed References (Load On Demand)

- Syntax, `script-v0` ABI template, checked arithmetic, pitfalls, and diagnostic codes:
  [syntax-and-pitfalls.md](./references/syntax-and-pitfalls.md)
- Native Direct2D UI (`ui@2.0.0`), themes (`cobalt`/`terracotta` × `mica`/`prism`/`glass`), Harness host capabilities, and `sico-mcp-server` 6-tool config:
  [native-ui-and-harness.md](./references/native-ui-and-harness.md)
