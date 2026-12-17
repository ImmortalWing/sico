> [English](./README.en.md) · [中文](./README.md)

# Sico User Guide

This directory describes the modular user workflows that are actually available on Sico `main` today. The current version takes the `[workspace.package] version` of the workspace manifest [`Cargo.toml`](../../Cargo.toml) as its single source of truth; at runtime, `sico --version` is authoritative, and this page does not reprint the version number. The released `v0.0.1` and its monolithic CLI are preserved in the tag and archive branches.<!-- sico-version-single-source: authoritative=Cargo.toml [workspace.package] version; runtime=sico --version; do not hardcode the current version here -->

## Suggested reading order

1. [Installation and Building](./INSTALLATION.en.md): install the Windows SDK, or build `sico`, `sico-app`, `sico-lsp` and `sico-ai-tool` from source.
2. [Getting Started in Five Minutes](./GETTING-STARTED.en.md): use `sico run` to go straight to running your first program, then check, format, build, inspect the package, and write tests with `sico test`.
3. [Language Basics and the Runnable Subset](./LANGUAGE-BASICS.en.md): the current syntax and the compiler/Runtime support boundary.
4. [CLI Arguments](./CLI.en.md): all commands, arguments, input/output and exit codes.
5. [Compile, Pack and Run](./BUILD-RUN.en.md): source code, Component, `.sapp`, Wasmtime and capability authorization.
6. [Packages, Signatures and Trust](./PACKAGES-AND-TRUST.en.md): unsigned development, development signing and local trust.
7. [Editor and LSP](./EDITOR.en.md): the stdio integration of `sico-lsp` and its feature limits.
8. [AI tools](./AI-TOOLS.en.md): the compiler-backed inspect/fix JSON protocol.
9. [Troubleshooting](./TROUBLESHOOTING.en.md): common errors, exit codes and how to fix them.
10. [Limitations and platform status](./LIMITATIONS.en.md): capabilities that are not implemented or lack evidence.
11. [Native UI library current capability (M24 §8.6.1)](./NATIVE-UI.en.md): what `ui@1` in M24 §8.6.1 can do today and what it does not yet provide (Windows x64 interactive desktop only).
12. [Language v1 migration notes (batch 1–4)](./LANGUAGE-V1-MIGRATION.en.md): the migration history of batch 1–4 (RFC-0044/0046/0048/0049/0056) — which programs change behavior, which start to fail, the diagnostic-code ledger and the matrix row reconciliation conclusions.

## Documentation conventions

- Command examples for SDK users can be run from any directory; source-development commands use the repository root as the current directory.
- Windows is currently the only runtime-verified Desktop Host platform; the Linux runner already has native runtime evidence (STEP-0126/0141), but the Linux Desktop Host and installer do not yet exist.
- The terminal installer persistently configures PATH; `target/release/sico.exe` and `sico-app.exe` from a source build can also be invoked by short name after temporarily adding them to PATH.
- The distribution format for user applications is `.sapp`; the language CLI only produces WebAssembly Components.
- "Signature valid" is not the same as "trusted on this machine", and a development key is not the same as a production publisher.
- The single authoritative answer to "which language features actually run" is the [application-profile-v0](../../tests/language-matrix/application-profile-v0.json) matrix; both [Language Basics](./LANGUAGE-BASICS.en.md) and [Limitations and platform status](./LIMITATIONS.en.md) point to it.

To contribute to Sico development itself, see the [development manual](../development/README.md).
