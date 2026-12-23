# Sico Syntax, Script-v0 ABI, and Pitfalls

## Canonical `script-v0` Entrypoint

Every runnable script or UI app must declare these exact ABI types:

```sico
record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record

record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record

enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum

record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode("ok"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
```

## Essential Primitives

- **Typed literals**: `I64.literal(n)`, `U64.literal(n)`.
- **Checked integer math**: `I64.checked_add`, `I64.checked_sub`, `I64.checked_mul`, `I64.checked_div` (return `Result[I64, ...]`); comparisons `I64.equal`, `I64.less_than`, `U64.equal`, `U64.less_than`.
- **Text & Bytes**: `sico.text.encode(t)`, `sico.text.concat(a, b)`, `sico.text.length(t)`, `sico.text.compare(a, b)`, `sico.text.join(list, sep)`, `sico.bytes.equal(a, b)`, `sico.i64.to_text(n)`.
- **Lists**: `sico.list.length(xs)`, `sico.list.get(xs, U64.literal(i))` (returns `Result`).
- **Control flow**: `if ...: ... end if`, `while ...: ... end while`, `for x in xs: ... end for`, `match expr: case ok(v): ... case error(e): ... end match`.
- **State mutation**: Use `let name = ...` and `set name = ...` (do not rely on record field mutation).

## Top Pitfalls for AI Authors

1. **No unchecked `+`**: Numeric `+` fails with `E2001`; string `+` fails during lowering. Always use `I64.checked_*`/`U64.checked_*` and `sico.text.concat`.
2. **Avoid nested `if/else` and `let` inside `else`**: Prefer sequential `if` blocks and declare `let` bindings before branching.
3. **Keep user function signatures scalar**: Return `Text`, `I64`, `U64`, `Bool`, or `Bytes` from helpers instead of records, enums, or `Option`.
4. **`for` loop bindings are loop-scoped (`E2029`)**: Reading a `for` variable after `end for` is rejected. Copy values into an outer `let` binding with `set` inside the loop.
5. **Non-interactive stdin**: `sico-runner` reads stdin to EOF before running `main`. Pass `"" | sico run ...` in PowerShell or redirect `< NUL` in automation.
6. **Diagnostic hints**: Run `sico explain <code>` for registered fix hints (`E1001`–`E1016`, `E2025`–`E2027`).

## Packaging `.sapp`

```powershell
sico build --profile script-v0 -o app.wasm app.sico
sico-app pack --script --app-id dev.example.app --app-version 0.1.0 --dev-sign app.wasm -o app.sapp
sico-app inspect app.sapp
```
