# Sico harness scripting guide (script-v0 profile)

This guide documents the Sico **script profile** used by the harness suite. Every harness
reference script compiles and runs against the real `sico` compiler and `sico-runner` at the
tip, so the shapes and intrinsics below are the ones the host actually accepts.

## Entry point

A harness script defines one entry point:

```sico
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  ...
end function
```

- `ScriptInput`, `ScriptOutput`, `ScriptError`, `ScriptErrorCode` are pinned host shapes
  (see below) and must be declared exactly as shown.
- Return `ok(ScriptOutput(...))` on success and `error(ScriptError(...))` on a hard failure.
  A hard failure is only for invalid *script* inputs (for example a missing argument); a
  typed host refusal is reported on stdout with `exit_code: I64.literal(1)`, not as an error.

## Declarations

- `record Name:` … indented `field name: Type` lines … `end record`.
- `enum Name:` … indented `case Variant` lines … `end enum`.
- `function name(params) returns ReturnType:` … indented body … `end function`.
- Construct a record with `Name(field: value, ...)`. Construct a `Result` with `ok(value)`
  or `error(value)`. Numeric literals use `U64.literal(n)` / `I64.literal(n)`.
- Every declaration is closed with its own `end` keyword (`end record`, `end enum`,
  `end function`). There is no semicolon; each statement is one line.

## Control flow

- `match expr:` with indented `case Pattern:` arms, closed by `end match`. Result patterns
  are `case ok(x):` and `case error(e):`; option patterns are `case some(x):` and
  `case none:`; enum patterns qualify the variant: `case EntryKind.File:`.
- `if cond:` … `elif cond:` … `else:` … `end if`.
- `for item in items:` … `end for`.
- Bind with `let name = expr` and rebind with `set name = expr`. A name is bound once with
  `let` and only rebound with `set`. You cannot re-`let` the same name, and you cannot place
  a `let` inside an `else` branch.

## Pinned host shapes

These shapes are defined by the host. You must declare them with exactly these fields and
variant names, or the compiler rejects the source (E2028).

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
```

Filesystem shapes (declare the ones you use):

```sico
enum EntryKind:
  case File
  case Directory
  case Symlink
end enum

enum DirError:
  case Denied
  case Escape
  case NotFound
  case NotDirectory
  case Exists
  case InvalidInput
  case ResourceLimit
  case Cancelled
  case Io
end enum

record ListOptions:
  field max_entries: U64
end record

record DirEntry:
  field name: Text
  field kind: EntryKind
end record

record FileInfo:
  field kind: EntryKind
  field size: U64
end record

record WalkOptions:
  field max_entries: U64
  field max_depth: U64
  field follow_symlinks: Bool
end record

record WalkEntry:
  field relative_path: Text
  field kind: EntryKind
  field size: U64
end record
```

Subprocess shapes (declare the ones you use):

```sico
enum ProcessError:
  case Denied
  case NotFound
  case PinMismatch
  case InvalidInput
  case Escape
  case ResourceLimit
  case Cancelled
  case Io
end enum

record CaptureOptions:
  field alias: Text
  field argv: List[Text]
  field cwd: Text
  field env: List[Text]
  field timeout_ms: U64
  field stdin: Bytes
end record

record ExitStatus:
  field code: I64
  field signal: Option[U64]
  field stdout: Bytes
  field stderr: Bytes
  field wall_ms: U64
  field timed_out: Bool
end record
```

Environment shape:

```sico
enum EnvError:
  case Denied
  case InvalidInput
  case ResourceLimit
  case Io
end enum
```

## Intrinsics

- `sico.fs_dir.list_entries(path, ListOptions) -> Result[List[DirEntry], DirError]`
- `sico.fs_dir.stat(path) -> Result[FileInfo, DirError]`
- `sico.fs_dir.walk(path, WalkOptions) -> Result[List[WalkEntry], DirError]`
- `sico.fs.read(path) -> Result[Bytes, Text]`
- `sico.env.get(name) -> Result[Option[Text], EnvError]`
- `sico.bytes.utf8_decode(Bytes) -> Text`, `sico.bytes.length(Bytes) -> U64`
- `sico.text.split_lines(Text) -> List[Text]`, `sico.text.concat(Text, Text) -> Text`,
  `sico.text.contains(Text, Text) -> Bool`, `sico.text.starts_with(Text, Text) -> Bool`,
  `sico.text.encode(Text) -> Bytes`
- `sico.u64.to_text(U64) -> Text`, `sico.i64.to_text(I64) -> Text`
- `sico.list.length(List[Text]) -> U64`, `sico.list.append(List[Text], Text) -> List[Text]`,
  `sico.list.get(List[Text], U64) -> Result[Text, _]`
- `sico.json.get(Text, Text) -> Text` (returns the raw JSON value: quoted string for a
  string, bare digits for a number), `sico.json.has(Text, Text) -> Bool`,
  `sico.json.is_valid(Text) -> Bool`
- `sico.process.run(CaptureOptions) -> Result[ExitStatus, ProcessError]`
- `sico.process.spawn(opts, none, none, none)` (spawn a subprocess; observe the handle)
- `sico.http2.request(method, url, Bytes) -> Result[Http2Response, Text]` (the error is a
  case-name Text)

## Hard constraints

These are real compiler/host limits verified against the tip. Follow them or the script will
not build or run.

- **No `+` on `Text`.** Concatenate with `sico.text.concat(a, b)`.
- **No `+` or `-` on numbers.** Use `U64.checked_add` / `I64.checked_add`, which return a
  `Result` you must `match`.
- **A name is bound once.** Use `let` for the first binding and `set` for every rebinding.
- **No `let` inside an `else` branch.**
- **No `==` on an enum.** Compare with `match kind:` and `case Enum.Variant:`.
- **`sico.list.length` accepts only `List[Text]`.** To count entries, append each entry's
  `relative_path` (or `name`) to a `List[Text]` and take its length.
- **A user function returning `Result` cannot be `match`ed at the call site**, and record
  fields of a user-function result cannot be projected. Return plain types with sentinels
  instead of `Result` from helper functions.
- **`sico.text.replace` type-checks but does not emit** — avoid it.
- **Build a `List[Text]` from `sico.text.split_lines("")`** (the empty list) and append with
  `sico.list.append`.

## Canonical layout

Expected sources are compared byte-for-byte, so layout matters:

- indent with exactly 2 spaces per level; never tabs;
- exactly one blank line between top-level declarations; no blank lines inside a body;
- no comments, no trailing whitespace; the file ends with a single newline;
- keep the exact declaration, field, and match-arm order the task requires.

## Skeleton example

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
  if sico.list.length(input.arguments) == 0:
    return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing-argument"))
  end if
  match sico.list.get(input.arguments, U64.literal(0)):
    case ok(first):
      return ok(ScriptOutput(stdout: sico.text.encode(first), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(_):
      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing-argument"))
  end match
end function
```
