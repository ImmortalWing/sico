> [English](./README.en.md) · [中文](./README.md)

# Sico User Manual

<p align="center">
  <img src="./assets/brand/woodpecker/app-icon.png" alt="Sico" width="140" />
</p>

<p align="center">Sico (Simple Coding) is a programming language for AI to understand, generate, check and repair code.</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-0.1.0-07162f" alt="version 0.1.0" />
  <img src="https://img.shields.io/badge/rust-1.100.0-21dce5" alt="Rust 1.100.0" />
  <img src="https://img.shields.io/badge/license-BSD--3--Clause-ffb547" alt="license BSD-3-Clause" />
  <img src="https://img.shields.io/badge/platform-Windows_x86__64_%7C_Linux_x64-16bfcb" alt="Windows x86_64 | Linux x64" />
</p>

| Status | Content |
|---|---|
| Current development version | `0.1.0` |
| Archived version | `v0.0.1` |
| runtime-verified platforms | Windows x86_64 and Linux x64 (the runner is evidenced on both platforms: STEP-0126 WSL2 Ubuntu-24.04 full-corpus re-run, STEP-0127 M12 full GO with Windows x64 + Linux x64 native runtime evidence, STEP-0141 Linux 14/14 suite) + Wasmtime 46.0.1 |
| Not yet runtime-verified | Android, HarmonyOS/OpenHarmony and Linux Desktop Host |

> A verified Linux runner does not mean that a Linux Desktop Host exists.

`main` uses an OpenJDK-like modular single repository: the language compiler, the application Runtime and the platform Host are developed in the same repository but keep independent dependency boundaries, commands and artifacts.

To reproduce the original development flow of `v0.0.1`, check out the tag `v0.0.1` or the branch `archive-v0.0.1-history`. The documentation below describes current `main`.

## Quick start

Regular users download `sico-init-v<VERSION>-x86_64-pc-windows-gnu.exe` from the Release; a double-click completes installation and user PATH configuration, with no administrator rights and no Rust/Cargo. Reopen the terminal after installation:

```powershell
sico --version
```

The SDK ZIP still keeps `install-windows.cmd/.ps1` for automation, machine-level installation and uninstallation. See [Installation and building](./docs/user-guide/INSTALLATION.en.md).

When developing from source, install Git, Rust `1.100.0` and PowerShell, then run at the repository root:

```powershell
cargo build --locked --release -p sico-cli -p sico-app-cli
$env:SICO_WASMTIME = & .\tools\ensure-wasmtime.ps1
$env:PATH = "$PWD\target\release;$env:PATH"
```

Create `hello.sico`:

```sico
function main() returns Int:
  return 40 + 2
end function
```

During development, a single command performs the temporary compile, pack and run:

```powershell
sico-app dev .\hello.sico
```

The command uses an explicit local unsigned development trust and deletes the temporary Component and `.sapp` after the run; it calls the standalone `sico` compiler directly and does not change the module boundary between `sico`, `sico-app` and the Runtime.

Use this to run in a separate window and keep it open until you have seen the result:

```powershell
.\tools\sico-dev.ps1 .\hello.sico -Pause
```

Do compile, pack, check and run explicitly:

```powershell
sico check hello.sico
sico format --check hello.sico
sico build -o hello.component.wasm hello.sico
sico-app pack --app-id dev.example.hello --app-version 0.0.2 -o hello.sapp hello.component.wasm
sico-app inspect --json hello.sapp
sico-app run --allow-unsigned-dev hello.sapp
```

Expected run output:

```text
42
```

`--allow-unsigned-dev` applies only to local development packages that you built yourself and that come from a trusted source.

## Command ownership

| Command | Responsibility |
|---|---|
| `sico check` | Checks syntax and static semantics |
| `sico format` | Prints, checks or writes canonical formatting |
| `sico outline` | Prints top-level declarations |
| `sico build` | Compiles source to a WebAssembly Component |
| `sico-app pack` | Packs a Component and optionally signs it as `.sapp` |
| `sico-app inspect` | Validates and inspects a `.sapp` without executing it |
| `sico-app run` | Runs a `.sapp` through the trust/capability gate |
| `sico-app dev` | Runs local source in one command through the standalone compiler and the same trust/Runtime gates |
| `sico-desktop-host` | Installs, opens and manages the desktop application lifecycle |
| `sico-registry` | Read-only provision of the already-signed registry transport tree (operator tool) |

`sico` does not depend on the Runtime or the Host; `sico-app` does not compile source implicitly. This explicit boundary keeps language checking, application trust and platform permissions from being mixed into one operation.

## Detailed manual

- [User manual index](./docs/user-guide/README.en.md)
- [Installation and building](./docs/user-guide/INSTALLATION.en.md)
- [Getting started in five minutes](./docs/user-guide/GETTING-STARTED.en.md)
- [Language basics and the runnable subset](./docs/user-guide/LANGUAGE-BASICS.en.md)
- [CLI arguments](./docs/user-guide/CLI.en.md)
- [Compile, pack and run](./docs/user-guide/BUILD-RUN.en.md)
- [Packages, signatures and trust](./docs/user-guide/PACKAGES-AND-TRUST.en.md)
- [Editor and LSP](./docs/user-guide/EDITOR.en.md)
- [AI tools](./docs/user-guide/AI-TOOLS.en.md)
- [Troubleshooting](./docs/user-guide/TROUBLESHOOTING.en.md)
- [Limitations and platform status](./docs/user-guide/LIMITATIONS.en.md)

## Developing Sico

- [Development manual](./docs/development/README.md)
- [Module boundaries](./docs/development/MODULE-BOUNDARIES.md)
- [Windows manual release](./docs/development/RELEASING.md)
- [Registry origin deployment](./deploy/registry-origin/README.md)
- [Full architecture and design](./DEVELOPMENT.md)
- [Project status and audit records](./docs/README.en.md)

The root README and the user guide describe only the executable surface of current `main`; read historical design and old commands from the archive branch.

## Brand and visual assets

The brand mark uses the woodpecker scheme under [assets/brand/woodpecker/](./assets/brand/woodpecker/README.md): an icon system and a set of mascot poses generated with the existing desktop icon as the colour reference. The palette and the file inventory follow that directory's README.

### Colour palette

| Role | Colour value |
| --- | --- |
| Midnight Navy | `#07162F` |
| Electric Cyan | `#21DCE5` |
| Bright Teal | `#16BFCB` |
| Diagnostic Gold | `#FFB547` |
| Warm White | `#FFFFFF` |

### File groups

- Overview (2 images): `sico-woodpecker-icon-system.png` (six icons), `sico-woodpecker-mascot-sheet.png` (six poses and five expressions);
- Icons (6): `app-icon.png`, `avatar.png`, `diagnostics.png`, `code-repair.png`, `runtime-package.png`, `monochrome-mark.png`;
- Mascot (7): `mascot-hero.png`, `mascot-bug-hunt.png`, `mascot-code-check.png`, `mascot-success.png`, `mascot-thinking.png`, `mascot-avatar.png`, `mascot-expressions.png`.

> Honesty note: these files are raster drafts from the brand concept phase; they are concept design, not the final identity. Before a formal release, it is recommended to redraw them as SVG from these geometric outlines, unifying the curves, grid, whitespace and small-size pixel alignment.

## Common terms

The terms themselves stay in English (they are stable public identifiers); the explanations are given in short English prose.

### Product concepts

- **Sico** — Simple Coding, a programming language for AI to understand, generate, check and repair code.
- **Component** — the runnable unit of the WebAssembly Component model and the compilation product of Sico.
- **WIT** — WebAssembly Interface Types, the language that defines component interfaces.
- **`.sapp`** — the Sico application package: a packed runnable application containing the Component, the signature and the metadata.
- **Runtime** — the runtime that executes Components; it manages Store lifetime, limits, scheduling and cancellation.
- **Host** — the process side that provides external capabilities (storage, HTTP, UI, input and so on); authorization is explicit, least-privilege and default-deny.
- **`sico` / `sico-app`** — the compiler command / the application pack-and-execute command; the two have different module boundaries.
- **authorization (capability)** — explicit authorization for external effects; a standard-library helper can only narrow or compose, never widen or bypass the underlying provider.

### Development and project concepts

- **Milestones M0–M26** — project phases. M0–M13 are the language foundation (complete); M14+ is the host/application layer. From 2026-11-19, applications such as the GUI format converter and the M26 PDF tool moved to a separate `PRJ-xxxx` numbering (outside the repository) and do not occupy the milestone sequence.
- **STEP-xxxx** — a single-step execution record, uniquely numbered per step; non-trivial work must map to a unique STEP and a reproducible verifier.
- **RFC** — Request for Comments, the proposal and freeze contract for language / WIT / diagnostic contracts.
- **ADR** — Architecture Decision Record, the record of cross-component / cross-platform architecture decisions.
- **exit gate** — the per-gate criterion for milestone completion; every gate needs evidence and an explicit GO / NO-GO audit.
- **oracle (baseline implementation)** — the reference implementation (Rust frontend / IR validator / backend); guest output is compared byte-for-byte against it.
- **self-host / bootstrap** — compiling Sico with Sico (M22); the goal is the `A == B == C` fixed point.
- **IR / canonical IR** — the typed intermediate representation; canonical IR is the normalised form used for byte-for-byte comparison.
- **HIR** — the untyped structural intermediate representation with source mapping.
- **ledger** — the frozen site/word coverage record, judged site by site.
- **corpus** — the frozen language test set (currently 235 cases, all strict).
- **census** — the census tooling and its frozen artifacts.
- **waiver** — a registered deviation (such as `DIVERGENCE_WAIVER`); it must be explicitly registered and is never implied.
- **fuel** — execution fuel, used for budget accounting; the M22 exit is not ratified by raising the limit.
- **evidence grades** — `internal-fixture` / `clean-room-consumer` / `external-pilot` / `production`, four non-interchangeable grades.
