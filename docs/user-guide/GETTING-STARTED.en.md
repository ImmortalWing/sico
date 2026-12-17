> [English](./GETTING-STARTED.en.md) · [中文](./GETTING-STARTED.md)

# Getting Started in Five Minutes

After completing [Installation and building](./INSTALLATION.md), create `hello.sico` as UTF-8 (no BOM) in an empty directory:

```sico
function main() returns Int:
  return 40 + 2
end function
```

The following commands assume the Sico SDK is installed, or that `target/release` has been added to the current session's `PATH`.

The simplest way to run — source directly, no packaging:

```powershell
sico run .\hello.sico
```

Expected stdout is `42`. `sico run` compiles the source into a Script Profile and executes it through the standalone `sico-runner`.

You can also do “compile + temporary pack + run” in one line:

```powershell
sico-app dev .\hello.sico
```

To write tests for a Script: place `hello.test.json` next to the source (fields `stdin`/`args`/`expect_exit`/`expect_stdout` all optional), then run `sico test .`; see the [CLI reference](./CLI.md).

This command calls the standalone `sico build`, the internal pack, and the Runtime in sequence, and cleans up temporary artifacts after success or failure. Add `--keep-artifacts` when you need to inspect intermediate artifacts. `tools/sico-dev.ps1` in the repository remains as the legacy script compatibility entry point.

## 1. Check and format

```powershell
sico check hello.sico
sico check --json hello.sico
sico format --check hello.sico
sico format --write hello.sico
```

## 2. View the top-level structure

```powershell
sico outline hello.sico
sico outline --json hello.sico
```

## 3. Compile a Component

```powershell
sico build -o hello.component.wasm hello.sico
```

`sico build` only compiles the language source; it does not create signatures, trust, or Runtime state. It refuses to overwrite an existing target.

## 4. Pack a `.sapp`

```powershell
sico-app pack `
  --app-id dev.example.hello `
  --app-version 0.0.2 `
  -o hello.sapp `
  hello.component.wasm
```

## 5. Inspect a package without executing

```powershell
sico-app inspect hello.sapp
sico-app inspect --json hello.sapp
```

## 6. Explicitly run a local development package

```powershell
$env:SICO_WASMTIME = & .\tools\ensure-wasmtime.ps1
sico-app run --allow-unsigned-dev hello.sapp
```

Expected stdout:

```text
42
```

`--allow-unsigned-dev` is only suitable for local packages you built yourself and whose origin you trust. When you need a repeatable development-signing workflow, read [Packages, signing and trust](./PACKAGES-AND-TRUST.md).

## Next steps

- [Language support boundaries](./LANGUAGE-BASICS.md)
- [CLI arguments](./CLI.md)
- [Compile, pack and run](./BUILD-RUN.md)
