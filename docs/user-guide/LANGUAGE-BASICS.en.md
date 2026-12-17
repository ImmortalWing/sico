> [English](./LANGUAGE-BASICS.en.md) · [中文](./LANGUAGE-BASICS.md)

# Language Basics and the Runnable Subset

Sico `main` (`0.1.0`) uses B Labeled Blocks syntax. The language front end can already check richer types and control flow than Runtime codegen supports, so you must distinguish “check passes” from “can be built and run”.

## Source file rules

- Extension: `.sico`;
- Encoding: strict UTF-8, no BOM;
- Line endings: LF or CRLF; bare CR is rejected;
- Identifiers: Unicode XID, with NFC normalization required;
- Blocks start with a colon and end explicitly with the matching `end ...`;
- The current canonical formatting is determined uniquely by `sico format`.

## Minimal program

```sico
function main() returns Int:
  return 42
end function
```

Only declarations are allowed at the top level. The executable entry point must be written as an explicit `function main(...)`; writing a top-level statement or a `script:` block directly produces E1013, and the compiler will not silently ignore those lines.

The entry point must be named `main`. The entry return types verified end to end through Wasmtime depend on the profile:

- `component-v0` (the `sico build` default): `Int`, `Bool`, `Unit`;
- `script-v0` (`sico run`/`sico build --profile script-v0`): in addition to the types above, it also supports a `Result[T, NumericError]` return — `?` error propagation requires the enclosing function to return that type, otherwise E3101 is reported at the check stage.

## Function form

```sico
function identity(value: Int) returns Int:
  return value
end function
```

Parameters use `name: Type`, and the return type is written after `returns`. Function declarations and general calls are executable end to end (user types across function boundaries and all-return match are both frozen); general recursion also runs, and on exhaustion yields a typed `RunOutcome::StackLimit` (exit code 125), with the runner remaining reusable. The precise item-by-item refusals are governed by the [application-profile-v0](../../tests/language-matrix/application-profile-v0.json) matrix; do not assume something is runnable just because `sico check` succeeded.

## Variables and control flow

The front end and static semantics cover `let`, `if`, `match`, records/enums and nominal types, `Result`/`Option`/`try`, capabilities/effects, resources, Task/Future/Stream, and revision dataflow. The subset of these that already has Runtime codegen and can run directly includes:

- `let` local bindings, `if`, `match` (all-return form), `while`, `for` iteration (List, Map keys, Set[Text], STEP-0175), `break`/`continue`, `set` mutable cells (STEP-0130);
- infix comparisons in conditions (`<` `<=` `>` `>=` `!=` `==`) and logical and `&&` (RFC-0048, STEP-0328), as well as let-bound statement-form `if`/`match` — `let x = if …:` … `end if`, `let x = match …:` … `end match` (RFC-0049, STEP-0329); end-to-end samples `tests/end-to-end/infix-comparisons.sico`, `tests/end-to-end/let-bind.sico`;
- record/enum: construction, dot field access (including chained) and `set` whole-record replacement (RFC-0047, STEP-0271..0273; typed refusal surface E2010–E2024); see the previous item for infix comparisons and logical and in conditions, and let-bound statement form (E2025–E2027); `List[record]` is still gated (E2031);
- record/enum: construction, dot field access (including chained) and `set` whole-record replacement (RFC-0047, STEP-0271..0273; typed refusal surface E2010–E2024); `List[record]` is still gated (E2031);
- `Map`/`Set` (STEP-0131, instantiated collections restricted) and `List[Text|I64|U64]`;
- sequential execution of task scopes (parallelism-1); first-class Task/Future/Stream values are still typed refusals;
- module/use (STEP-0143) and `use pkg` package imports (STEP-0147), string escapes (STEP-0139).

The complete and only authoritative item-by-item list is [application-profile-v0](../../tests/language-matrix/application-profile-v0.json). Unsupported forms get an explicit typed backend refusal, not an unverifiable artifact.

## Application profile (M14 runnable list)

The M14 exit audit (STEP-0141) confirmed that the application profile (`script-v0`) has no undeclared check/build/run gaps. Capabilities verified end to end with a real runner include:

- general control flow `while`/`if`/`break`/`continue`/`set` (STEP-0130);
- `Map`/`Set` (STEP-0131), bitwise operations (STEP-0132), `checked_mul`/`checked_div` (STEP-0134);
- a pure Sico-source xorshift64 PRNG (STEP-0135, its first 8 outputs pinned against the Python reference vector);
- bounded recursion with a typed `StackLimit` (STEP-0137), an offline block solver (STEP-0138, byte-identical to the frozen Python oracle);
- source-level `sico.http2.request` for http@0.2.0 (STEP-0136, including typed refusal for unauthorized endpoints);
- streaming stdin/stdout conversion, the capability state machine, and string escapes (STEP-0139);
- `for` loops and `?` error propagation (STEP-0175), module/use (STEP-0143), `use pkg` package imports (STEP-0147), record types (STEP-0271..0273).

Language items broadened after M14 that now have real runner evidence: infix comparison conditions and `&&` (STEP-0328), let-bound statement-form `if`/`match` (STEP-0329) — see the [M23 exit audit](../reports/m23-exit-audit-2026-09-30.md), whose item 3 is still deferred-external and does not mean M23 as a whole has closed.

The item-by-item check/build/run results, instantiated collections, and refusal surfaces take [tests/language-matrix/application-profile-v0.json](../../tests/language-matrix/application-profile-v0.json) as the only authoritative source; runnable end-to-end samples live in `tests/end-to-end/`.

Minimal runnable examples:

```sico
function main() returns Int:
  return 40 + 2
end function
```

```sico
function main() returns Bool:
  return true
end function
```

```sico
function main() returns Unit:
  return Unit
end function
```

It is recommended to run `sico check` first, then use `sico run` (or `sico build --profile script-v0`) to verify backend support. A failed build does not create or overwrite the target artifact.

## What the example directories mean

The root `examples/` holds language design history and compiler regression samples; some of those files use older candidate syntax and should not be copied directly as current applications. Positive and negative examples of the current B syntax live in `syntax-candidates/b/`, runnable end-to-end minimal samples in `tests/end-to-end/`, and the complete release workflow in `pilots/third-party-component/`.

Design-level descriptions of semantics and syntax are in the root `SEMANTICS.md` and `SYNTAX.md`; they are not the stable 1.0 specification.
