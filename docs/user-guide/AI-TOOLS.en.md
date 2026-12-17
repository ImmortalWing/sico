> [English](./AI-TOOLS.en.md) · [中文](./AI-TOOLS.md)

# AI tools

`sico-ai-tool` is a compiler-backed JSON tool, not a model client. It does not touch the filesystem, start processes, go on the network or call a model.

## Build and invoke

```powershell
cargo build --locked --release -p sico-ai-tools
Get-Content request.json -Raw | .\target\release\sico-ai-tool.exe
```

It takes one UTF-8 JSON request on stdin and writes one JSON response to stdout. Do not mix logs into stdout.

## Inspect request

```json
{
  "schema": "sico.ai-tool.request.v0",
  "protocol_version": 0,
  "request_id": "inspect-1",
  "operation": "inspect",
  "budget": {
    "max_files": 16,
    "max_input_bytes": 1048576,
    "max_symbols": 256,
    "max_diagnostics": 100,
    "max_response_bytes": 1048576
  },
  "input": {
    "files": [
      {
        "uri": "file:///workspace/main.sico",
        "text": "function main() returns Int:\n  return 1\nend function\n"
      }
    ]
  }
}
```

The result contains source SHA-256/bytes, compiler diagnostics, Semantic Index symbols, snapshot quality and budget usage; it does not echo the input source back.

## Validate fix

`validate_fix` validates one candidate fix proposed by an editor, a user or a model. The request must bind:

- the URI;
- the original and the candidate;
- the exact original SHA-256;
- the original diagnostic-key multiset;
- `max_changed_bytes` in `1..=256`.

It succeeds only when all of the following hold: the original digest and diagnostics still match, the candidate has no syntax/semantic diagnostics, the difference can be expressed as one bounded contiguous edit, the canonical format still has no diagnostics, and the response does not exceed the budget.

The tool only describes an edit that has been verified; it never writes files automatically. The caller should still check the current buffer digest before applying the edit.

## Plan execution

`plan_execution` accepts `run`, `watch` or `repl`, optional program/guest arguments and `max_log_bytes` in `1..=1048576`. The result is the same `sico.execution-plan.v0` as the LSP's, containing only direct argv and the execution boundary; the tool does not start this plan.

Spaces, `;`, backticks and `$()` in paths and arguments are all kept as separate literal arguments, and `shell` is always false. The caller must execute the argument array, bound the log capture, and terminate the direct child tree per the plan.

## MCP server

`sico-mcp-server` exposes the four frozen `sico.ai-tool.v0` operations above as MCP tools with a 1:1 mapping, for agent frameworks that support MCP (STEP-0121). It is a transport shell around the same side-effect-free tool core: it adds no external dependency, does not touch the filesystem, does not start processes, does not go on the network and does not call a model.

```powershell
cargo build --locked --release -p sico-mcp-server
Get-Content frames.jsonl | .\target\release\sico-mcp-server.exe
```

- transport: JSON-RPC 2.0 over stdio, line-framed (MCP stdio framing), one JSON value per line;
- methods: `initialize` (protocol `2025-06-18`), `ping`, `tools/list`, `tools/call`; `notifications/*` are not replied to and any other method returns `-32601`;
- tools: `inspect`, `validate_fix`, `plan_execution`, `summarize_execution`, each with an `inputSchema` (`required: ["input"]`, `additionalProperties: false`); an unknown tool name or a missing `input` returns `-32602`, and a malformed frame returns `-32700`, neither of which crashes;
- budgets: `max_files 16`, `max_input_bytes 1 MiB`, `max_symbols 256`, `max_diagnostics 100` are fixed on the server side; the client **cannot widen** them; `schema`/`protocol_version`/`request_id`/`budget` are always filled in by the server, so the caller only controls `operation` and `input`;
- response: the JSON of `sico.ai-tool.response.v0` is returned verbatim as MCP text content, and `isError` mirrors its `ok`, so the summaries and diagnostics stay byte-comparable with calling `sico-ai-tool` directly.

Evidence level: a real in-repository stdio session round trip (initialize → tools/list → inspect → validate_fix) and a replay of the 512-entry frozen corpus over the MCP transport, which is `internal-fixture`; interoperability claims against specific third-party MCP clients require separate evidence.

## Evidence boundary

The repository's 54-source/12-fix/96-task data validates the toolchain and the evaluation protocol; it is not a model score. Tool protocol data likewise is not a model score.

The authoritative completed live-model evaluation (STEP-0128, report [ai-eval-live-model-v1](../reports/ai-eval-live-model-v1.md)): DeepSeek `deepseek-chat`, 2880 real calls, actual cost USD 0.78, overall 0.909544 (2245/2880 fully correct), meeting the revised ADR-0012 target of ≥ 0.900; registered gap B-repair 0.833. This score is bound to that specific model, prompt, corpus and budget, and must not be read as a general score on other models or tasks. Any later live-model claim still needs accurate model metadata, raw output, repeat counts, credentials and cost authorisation.

Full schemas and examples: [tooling protocol](../../ai-eval/tooling-protocol.md).
