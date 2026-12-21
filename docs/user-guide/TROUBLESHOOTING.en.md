> [English](./TROUBLESHOOTING.en.md) · [中文](./TROUBLESHOOTING.md)

# Troubleshooting

## `sico` or `sico-app` not found

If you installed with the Windows SDK installer, close the terminal and reopen it, then check the persistent PATH:

```powershell
[Environment]::GetEnvironmentVariable('Path', 'User') -split ';' |
  Where-Object { $_ -like '*\Programs\Sico\bin' }
Test-Path "$env:LOCALAPPDATA\Programs\Sico\bin\sico.exe"
```

If there is no result, go back to the SDK extraction directory and run `.\install-windows.cmd` again.

When developing from source, run:

```powershell
cargo build --locked --release -p sico-cli -p sico-app-cli
.\target\release\sico.exe --version
.\target\release\sico-app.exe --version
```

Or add `target/release` to the current session's `PATH`.

## Runtime not found

The error occurs in `sico-app run`:

```powershell
$env:SICO_WASMTIME = & .\tools\ensure-wasmtime.ps1
Test-Path $env:SICO_WASMTIME
```

You can also pass `--runtime <wasmtime.exe>`.

## `source contract error InvalidUtf8`

Source must be UTF-8 (without BOM); it must not be ANSI, UTF-16 or UTF-8 with a BOM. Bare CR and forbidden control characters are also rejected.

## `refusing to overwrite`

Both `sico build` and `sico-app pack` refuse to overwrite an existing artifact. Decide whether the old file needs to be kept, then move, delete or choose a new output path by hand.

## `entry function main() is missing`

The currently runnable subset requires:

```sico
function main() returns Int:
  return 0
end function
```

## Backend refusal

`sico check` covers a wider language surface than the current codegen. records/enum, Result and general function calls are now executable; representative gaps still typed-refused: `sico.text.replace` (refused at check, E2031, registered by STEP-0203 and moved to check by STEP-0749), the checked-result ABI seam (script-profile build refused when a user function returns `Result` directly — do the checked match at the call site first), first-class Task/Future/Stream values, `try` expressions (check phase only), `List[record]` (E2031). For the item-by-item list see [language support boundaries](./LANGUAGE-BASICS.md) and `tests/language-matrix/application-profile-v0.json`.

## The `-` operator is refused

Binary `-` and unary `-` on anything but an integer literal are typed-refused at check (E2001 `TYPE_MISMATCH`, STEP-0752); the build channel refuses with the same diagnostic, so the construct no longer passes check and fails build. `return 5 - 3` reports `expected I64.checked_sub or U64.checked_sub, found the - operator`; same-width I64/U64 keep the RFC-0003 wording `expected I64.checked_sub, found unchecked -` / `expected U64.checked_sub, found unchecked -`. Use `I64.checked_sub` / `U64.checked_sub` instead; negative integer literals (`return -5`) still check and build.

## Package requires `--trusted-key`

```powershell
sico-app run --trusted-key trusted-public-key.hex app.sapp
```

An unsigned development package that you built yourself can be run with `--allow-unsigned-dev` explicitly.

## Capability denied

```powershell
sico-app inspect --json app.sapp
```

`--grant` can only grant capabilities that were already requested; storage also needs `--storage-root`.

## Source cache or `--raw-component` in older documentation

These belong to the integrated development flow of `v0.0.1`. The current formal subcommands of `main` include `sico run` (Script direct) plus `sico build`, `sico-app pack` and `sico-app run`; apart from the RFC-0029 compilation cache of `sico run`/`sico watch`, there is no implicit source-run cache. To reproduce the older behaviour, check out `v0.0.1` or an archive branch.

## Windows error 740

Some test executable file names can trigger the Windows installer-name heuristic. Repository verification scripts use `__COMPAT_LAYER=RunAsInvoker` when needed; it does not elevate privileges. Do not run an untrusted `.sapp` as administrator.

## Getting machine-readable output

```powershell
sico check --json app.sico
sico-app inspect --json app.sapp
```

Automation should use exit codes and schema fields; it should not parse the full natural-language text.
