> [English](./EDITOR.en.md) · [中文](./EDITOR.md)

# Editor and LSP

`sico-lsp` is a local stdio Language Server. The repository currently publishes no VS Code, JetBrains, Zed or other editor extension, so a generic editor LSP client must be configured by hand.

## Build

```powershell
cargo build --locked --release -p sico-language-server
```

Program path:

```text
target/release/sico-lsp.exe
```

## Generic client configuration

Fill in the editor's generic LSP configuration with:

| Field | Value |
|---|---|
| command | `E:\path\to\sico\target\release\sico-lsp.exe` |
| transport | stdio |
| language id | `sico` |
| file extension | `.sico` |
| initialization options | no required fields |

Do not assemble a source path through a shell command string; the client must pass the executable and the argument array separately.

## Implemented capabilities

- UTF-16 editor positions;
- full-document synchronization;
- push/pull diagnostics;
- document symbols;
- completion;
- hover;
- definition;
- bounded references;
- whole-document formatting;
- `sico.check`, `sico.run`, `sico.watch` and `sico.repl` editor commands.

These commands return the shared `sico.execution-plan.v0`: a fixed `sico` executable, argument array, `shell: false`, `cwd: null`, client capture capped at 1 MiB, process-tree cancellation responsibility, and the compile-only source coordinate boundary. The LSP server itself does not start the program.

When a client executes a plan it must invoke the executable/arguments directly and must not re-assemble them into a shell string; capture beyond the plan limit must be truncated and marked. Cancellation is done by the client terminating the direct child tree, but that termination must not be misreported as a runner typed exit 123.

## Not implemented

- rename;
- incremental synchronization;
- workspace diagnostics;
- semantic tokens;
- file watcher/background index;
- published editor extensions (a generic LSP client must currently be configured by hand).

## Debugging (DAP v0)

The runner implements a minimal DAP subset (12 supported requests, 20 typed refusals, 6 events; real breakpoints, suspension, nested stacks and scalar locals, Windows runtime-verified, M10 GO). The LSP does not embed a debugger: the `sico.debug` command takes a launch descriptor (`component`/`debugMap`/`debugIdentity`/`source`/`documentId`) and returns a data-only `sico.debug-launch-plan.v0`, and the editor is responsible for starting the `sico-dap` adapter process. The `runtime_locations`/`debug_adapter` of an ordinary execution plan remain false; an ordinary run must not be wrapped up as "debugging".

## Resource limits

- at most 1 MiB per message or per document;
- at most 8 KiB of headers in total;
- at most 128 open documents;
- at most 8 MiB of total session source;
- at most 4 KiB per file URI.

Exceeding a limit, a duplicate `Content-Length`, an invalid encoding or a wrong lifecycle order all fail closed.

See [RFC-0027](../rfc/RFC-0027-language-server-editor-protocol-v0.md) for protocol-level details.
