> [English](./PACKAGES-AND-TRUST.en.md) · [中文](./PACKAGES-AND-TRUST.md)

# Packages, Signatures and Trust

## Three distinct concepts

1. **Structurally valid**: `.sapp` framing, hash, manifest, and Component pass verification;
2. **Signature valid**: the development signature verifies against the public key in the package;
3. **Local trust**: the caller explicitly supplies the same public key as trust input.

A valid signature does not automatically produce local trust; a development signature is not a production publisher identity either.

## unsigned development

```powershell
sico build -o demo.component.wasm app.sico
sico-app pack -o demo.sapp demo.component.wasm
sico-app inspect demo.sapp
sico-app run --allow-unsigned-dev demo.sapp
```

Do not use `--allow-unsigned-dev` on a package of unknown origin.

## Creating a development seed

The seed file must contain exactly 64 lowercase hex characters, with at most one trailing newline. Create it with the operating system's CSPRNG; do not copy the repository test seed:

```powershell
$bytes = New-Object byte[] 32
$rng = [Security.Cryptography.RandomNumberGenerator]::Create()
$rng.GetBytes($bytes)
$rng.Dispose()
$hex = -join ($bytes | ForEach-Object { $_.ToString('x2') })
[IO.File]::WriteAllText(
  (Join-Path $PWD 'development-seed.hex'),
  "$hex`n",
  [Text.UTF8Encoding]::new($false)
)
```

Restrict the file's permissions, and do not commit it to Git.

## Signing and extracting the public key

```powershell
sico build -o demo.component.wasm app.sico
sico-app pack `
  --sign-key development-seed.hex `
  -o signed-demo.sapp `
  demo.component.wasm
$info = sico-app inspect --json signed-demo.sapp | ConvertFrom-Json
$publicKey = $info.trust.public_key
[IO.File]::WriteAllText(
  (Join-Path $PWD 'trusted-public-key.hex'),
  "$publicKey`n",
  [Text.UTF8Encoding]::new($false)
)
```

Without `--trusted-key`, the inspect result should be `development-valid-untrusted`.

## Running with local public-key trust

```powershell
sico-app inspect --trusted-key trusted-public-key.hex signed-demo.sapp
sico-app run --trusted-key trusted-public-key.hex signed-demo.sapp
```

Execution must be refused whenever the public key, app ID, version, package digest, or capability closure does not match.

## Source package imports (RFC-0039, STEP-0147)

Source can import signed precompiled Component packages:

```sico
use pkg <name> version <n> expose <Interface>
```

Resolution locks versions and digests via `sico-lock.json` (a missing entry, digest mismatch, or failed signature verification yields a typed refusal such as E8013 respectively); an in-package `interface <Name> version <n>` becomes the `sico:user/<name>@<n>` import identity, and a qualified `<package>.<function>` call becomes a Component import. The v0 value set is restricted (amendment A7: scalars, one level of List, and Result with scalar errors); a package must be a pure, zero-authority Component — a package carrying its own imports is refused (E8021); the exports shape is gated by the producer stamp digest check (E8016); at most 16 packages at a time (E8015).

## Supervised Process Execution and Filesystem Policy (ADR-0021)

- **Default-deny, shell-free process execution**: `sico.process.*` denies all execution by default. Guest source references only allowlisted aliases from `--allow-exec ALIAS=PATH` (never raw paths or shell command strings); `argv` slots pass verbatim with no shell tokenization (`;`, `&&`, `|`, `$()` are literal data), `cwd` is confined inside `--fs-write-root`, and child `env` passes only `--allow-env` key names (secrets are never materialized).
- **Digest pin policy and high-integrity mode**: `--exec-sha256 ALIAS HEX` re-hashes the target executable via bounded streaming before every `run`/`spawn` and rejects drift with `PinMismatch`. Under `--high-integrity`, all allowlisted aliases require `--exec-sha256` unless explicitly opted into `--trusted-host-tool ALIAS` (failing closed at runner startup otherwise).
- **Nested containment and Unix daemonization boundary**: When process capability or flags are active, `sico-runner` eagerly probes containment at startup (nested Job Objects with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` on Windows) and fails closed before execution if unavailable. Windows nested Jobs cover the full child subtree; Unix relies on process groups (`kill(-child-pgid)`), so a descendant that daemonizes via `setsid`/`setpgid` leaves that process group and is excluded from the zero-orphan guarantee.
- **No-follow symlink default**: `fs-dir` (`WalkOptions.follow_symlinks`) defaults to `false`; symlinks/reparse points are reported as `EntryKind.Symlink` and never followed outside granted roots.

## Security boundaries

- a development seed must not be reused as a production key;
- fixture keys are for testing only;
- `sico-app inspect` does not execute the guest, but still treats the package as untrusted input;
- a seed, token, or credential must never enter source, package resources, logs, or an AI prompt;
- production publisher identity, key custody, revocation, and a public registry are still limited by an external evidence gate.
