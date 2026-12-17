> [English](./INSTALLATION.en.md) · [中文](./INSTALLATION.md)

# Installation and Building

The current development line ships terminal install scripts for the Windows SDK, but does not yet provide a graphical installer or a package-manager release. The current version takes the `[workspace.package] version` of the workspace manifest [`Cargo.toml`](../../Cargo.toml) as its single source of truth; at runtime, `sico --version` is authoritative, and this page does not reprint the version number. The release tag `v0.0.1` keeps the old monolithic CLI; this page describes the modular commands on `main`.<!-- sico-version-single-source: authoritative=Cargo.toml [workspace.package] version; runtime=sico --version; do not hardcode the current version here -->

## Currently verified environments

- Windows x86_64;
- Rust `1.100.0-x86_64-pc-windows-gnu`;
- PowerShell;
- Wasmtime `46.0.1`.

macOS/Linux have only contract evidence; Android and HarmonyOS/OpenHarmony are not yet usable install targets. See [Limitations and platform status](./LIMITATIONS.md).

## Installing with the EXE (recommended)

Download the `sico-init-v<VERSION>-x86_64-pc-windows-gnu.exe` matching your system architecture from Release and double-click to run. It is an offline, self-contained user-level installer that:

- installs to `%LOCALAPPDATA%\Programs\Sico`;
- permanently adds the current user's PATH;
- verifies the compiler and the bundled Wasmtime;
- shows the result on completion, without opening a terminal;
- requires no administrator rights and no pre-installed Rust/Cargo.

After installation, open a new PowerShell or CMD to verify:

```powershell
sico --version
sico-app --version
```

The current EXE is not yet Windows Authenticode-signed, so Windows may show “Unknown Publisher” or a SmartScreen prompt. Download only from the project's GitHub/GitCode Release and verify the digest against `SHA256SUMS`.

## Updating Sico

There is currently no background auto-update service. Download a newer `sico-init-*.exe` and double-click it again to update; the installer verifies the new version, replaces the existing Sico files, and keeps only one install directory on PATH.

When using the SDK ZIP, extract the new version and re-run:

```powershell
.\install-windows.cmd
```

An update does not delete the user's `.sico` sources or project directories. There is currently no separate entry point for downgrading a release; to downgrade, uninstall first, then install the target version.

## Installing from the Windows SDK (advanced)

Download and extract `sico-sdk-v<VERSION>-x86_64-pc-windows-gnu.zip`, open PowerShell in the extracted directory, then run:

```powershell
.\install-windows.cmd
```

It installs to `%LOCALAPPDATA%\Programs\Sico` by default and permanently adds its `bin` directory to the **current user's PATH**. Close and reopen the terminal, then verify:

```powershell
sico --version
sico-app --version
sico-dev .\hello.sico
```

Re-running the script safely updates an existing Sico installation and does not add a duplicate PATH entry.

If you genuinely need all users on this machine to use it, open PowerShell as administrator first, then run:

```powershell
.\install-windows.cmd -Scope Machine
```

Machine-level installs live at `%ProgramFiles%\Sico` by default. For an ordinary personal computer, the default user-level install is recommended, to avoid unnecessary administrator rights.

When uninstalling, you must use the same scope as the install:

```powershell
# User-level uninstall
powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\Sico\install-windows.ps1" -Action Uninstall

# Machine-level uninstall (administrator terminal)
powershell -ExecutionPolicy Bypass -File "$env:ProgramFiles\Sico\install-windows.ps1" -Action Uninstall -Scope Machine
```

The uninstaller only removes directories carrying the Sico install marker, and removes the corresponding PATH entry at the same time.

## Getting the source

```powershell
git clone https://github.com/ImmortalWing/sico.git
cd sico
```

GitCode mirror:

```powershell
git clone https://gitcode.com/ImmortalWings/sico.git
cd sico
```

To reproduce the previously published workflow:

```powershell
git checkout v0.0.1
```

## Installing the Rust toolchain

```powershell
rustup toolchain install 1.100.0-x86_64-pc-windows-gnu --profile minimal --component clippy,rustfmt
```

## Building the user tools

```powershell
cargo build --locked --release `
  -p sico-cli `
  -p sico-app-cli `
  -p sico-language-server `
  -p sico-ai-tools
```

Main artifacts:

```text
target/release/sico.exe
target/release/sico-app.exe
target/release/sico-lsp.exe
target/release/sico-ai-tool.exe
```

Verify:

```powershell
.\target\release\sico.exe --version
.\target\release\sico-app.exe --version
```

## Preparing the Runtime

```powershell
$env:SICO_WASMTIME = & .\tools\ensure-wasmtime.ps1
& $env:SICO_WASMTIME --version
```

You can also put a compatible `wasmtime` on `PATH`, or pass `--runtime <PATH>` to `sico-app run`. Automated run evidence currently covers only Wasmtime `46.0.1`.

Optionally add the tools to the current session:

```powershell
$env:PATH = "$PWD\target\release;$env:PATH"
sico --help
sico-app --help
```

Do not mistake the development builds in `target/` for the official signed installer.
