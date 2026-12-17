> [English](./BUILD-RUN.en.md) · [中文](./BUILD-RUN.md)

# Compile, Pack and Run

The current modular pipeline is explicitly split into three steps:

```text
source.sico
    │ sico run                                            (direct Script path, via the standalone sico-runner)
    ▼
Wasmtime (sico-runner)

source.sico
    │ sico build [--profile component-v0|script-v0]
    ▼
WebAssembly Component
    │ sico-app compose (optional: Program → command Component)
    │ sico-app pack [--script]
    ▼
.sapp
    │ sico-app run / sico-desktop-host open
    ▼
Wasmtime / platform Host
```

## Quick development run

After installing the SDK, one command temporarily compiles, packs and runs the source:

```powershell
sico-app dev .\demo.sico
```

This command is only suitable for running local source you created yourself and whose origin you trust. It creates a unique temporary working directory, runs with unsigned development trust, and deletes the Component and `.sapp` on exit. The compiler is still invoked as a separate process, and `sico-app` does not gain a dependency on the compiler crate.

To launch from a separate PowerShell window or a shortcut, and wait for confirmation after the result, run:

```powershell
sico-app dev .\demo.sico
```

To launch from the file manager and pause the window, the compatibility script `tools/sico-dev.ps1 -Pause` can still be used.

To keep the intermediate artifacts for troubleshooting, run:

```powershell
sico-app dev .\demo.sico --keep-artifacts
```

When capability grants are needed, you can keep passing development arguments:

```powershell
sico-app dev .\demo.sico `
  --grant storage.read-write `
  --storage-root .\app-storage
```

The quick command belongs to the `sico-app` application tool, not a `sico` compiler subcommand, and it does not make the compiler depend on package, Runtime, or Host.

## Compiling a Component

```powershell
sico build -o demo.component.wasm app.sico
```

The same source and compiler version produce a deterministic Component. The language CLI does not read signing keys, does not choose a Runtime, and does not create an application cache.

## Building an application package

```powershell
sico-app pack `
  --app-id dev.example.demo `
  --app-version 0.0.2 `
  -o demo.sapp `
  demo.component.wasm
```

`.sapp` contains the canonical manifest, Component, resources, hash, and an optional development signature. The same inputs and configuration produce deterministic package bytes. Writing uses a temporary file and refuses to overwrite an existing artifact.

## Running an application package

unsigned development package:

```powershell
sico-app run --allow-unsigned-dev demo.sapp
```

development-signed package:

```powershell
sico-app run --trusted-key trusted-public-key.hex demo.sapp
```

The Runtime lookup order is `--runtime`, `SICO_WASMTIME`, the installed SDK's bundled Runtime, then `PATH`.

## Two explicit execution paths

`main` provides two execution paths that do not imply each other:

1. **Direct Script**: `sico run app.sico` compiles the source into a Script Profile Program Component and executes it directly through the standalone `sico-runner`; provider grants (`--fs-read-root`/`--fs-write-root`/`--allow-net`) are given explicitly on the command line;
2. **Component → `.sapp` → Host**: `sico build` + `sico-app pack` + `sico-app run`, aimed at application distribution with trust and capability declarations.

These explicit steps make the following boundaries auditable:

- the compiler does not gain signing keys or Host permissions;
- the Runtime/runner does not implicitly grant capabilities;
- on the `.sapp` path, the package is the only application trust input;
- a platform Host only consumes packages that have already been verified and authorized.

The monolithic source-run/cache workflow of `v0.0.1` is preserved in the tag and archive branch.

## stdout, stderr and exit codes

- guest stdout/result is forwarded to stdout;
- guest stderr and Host/tool errors use stderr;
- Runtime stdin is currently disabled;
- non-empty application arguments are currently refused;
- timeouts, resource overruns, and traps use stable non-zero exit codes.

## Capability grants

```powershell
sico-app run `
  --allow-unsigned-dev `
  --grant storage.read-write `
  --storage-root .\app-storage `
  demo.sapp
```

A Host grant cannot create a capability the package did not request. First inspect the verified requests with `sico-app inspect --json`; a storage grant without `--storage-root` is refused.

HTTP authorization for the direct Script path is provided by the runner: endpoint grants, TLS trust roots, and secret injection are given explicitly via `--allow-net`/`--allow-endpoint`, `--http-trust-roots`, and `--secret-file` respectively, denying all outbound requests by default; see the `sico-runner` section of the [CLI reference](./CLI.md) for details.
