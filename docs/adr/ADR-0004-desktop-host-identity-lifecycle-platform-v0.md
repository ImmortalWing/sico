# ADR-0004: Desktop Host identity, lifecycle and platform boundary v0

> - status: accepted
> - date: 2026-07-16
> - authors: autonomous-agent
> - scope: M5 Desktop Host
> - supersedes: -
> - superseded-by: -

## Context

M4 can verify, trust, authorize and limit `.sapp`, but a Desktop Host adds mutable shell paths, persistent installs, permission decisions, concurrent opens, windows and process lifecycle. Using only `app.id` as identity would let another development signer inherit storage or permission records; executing the originally selected path would leave a TOCTOU window.

Platform association mechanisms also differ. Windows exposes per-user file type registration under `HKEY_CURRENT_USER\Software\Classes`; macOS declares supported document UTIs through bundle `CFBundleDocumentTypes`; Linux desktops use MIME desktop entries and `mimeapps.list`. These mechanisms are adapters, not new trust roots.

Official references accessed 2026-07-16:

- [Microsoft File Types](https://learn.microsoft.com/en-us/windows/win32/shell/fa-file-types)
- [Apple CFBundleDocumentTypes](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundledocumenttypes)
- [freedesktop MIME Applications 1.0.1](https://specifications.freedesktop.org/mime-apps/latest-single/)

## Decision

### Immutable identities

- `AppIdentityKey = SHA-256("SICO-DESKTOP-APP-ID-V0\\0" || app-id || NUL || trust-identity)`；
- `RevisionDigest = SHA-256(exact canonical .sapp bytes)`；
- `CapabilityFingerprint = SHA-256(canonical sorted authorized capabilities)`；
- persistent install requires a cryptographically valid locally trusted development signer；unsigned development packages may run ephemerally but cannot create persistent app/permission/association state。

The install store is `root/apps/<AppIdentityKey>/revisions/<RevisionDigest>/app.sapp`. Metadata is canonical JSON installed with create-new temporary + atomic rename. Every open rereads the installed package, verifies its digest, strict package/signature trust and capability closure, then passes only `AuthorizedPackage` onward.

### Lifecycle

v0 uses one supervised guest per immutable app identity. A second open becomes a bounded host event; it never creates an unsupervised duplicate. States are `Installed → Starting → Running/Background → Closing → Exited|Crashed|TimedOut|Cancelled`. Terminal transitions audit temporary files and storage. Graceful close is bounded; expiry kills the guest process tree.

### Platform evidence

Shared Rust core owns install/trust/permission/lifecycle semantics. Platform adapters may only translate shell/open/window/dialog operations. Windows is the M5 measured platform. macOS/Linux can be marked `contract-verified` or `compile-verified` only when their adapter/corpus is checked; neither label equals runtime-verified.

Association registration advertises Open With support but does not silently become the user's default. Shell commands use an executable path and `%1`/platform equivalent as distinct arguments; package paths are never concatenated into a shell string.

## Alternatives

1. App ID alone: rejected because signer collision inherits authority.
2. Package digest alone: rejected because every revision loses stable app/storage identity.
3. Execute the selected external path after verification: rejected due to TOCTOU.
4. One process per open: rejected because it creates unbounded duplicate guests and ambiguous permission/lifecycle ownership.

## Consequences

Updates retain app identity only for the same signer but have distinct revision digest. Capability changes require a new permission fingerprint. Production publisher identity and migration/revocation remain M7 decisions; this ADR does not promote development trust into production identity.

## Links

- [`STEP-0046`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0046-desktop-host-threat-lifecycle-contract.md)
- [`M5 plan`](../plans/M5-desktop-host.md)
- [`threat matrix`](../../tests/desktop-host/threat-matrix.json)

## Addendum (2026-11-20, STEP-0640): pre-install trust prompt shape

> Status: accepted as an addendum; the original decision text above is preserved unchanged. This addendum registers one new prompt **shape**; it does not alter identity, lifecycle, or trust-root semantics.

### Motivation

STEP-0048 introduced the permission prompt for an already-installed, already-opened package (`OpenedPackage`). STEP-0640 closes a real double-click gap: the `.sapp` shell association invokes a bare `open "%1"` with no `--trusted-key`, so a validly-signed-but-untrusted package previously hit a typed refusal with **no interactive path** to trust the signer — the association "looked registered" but double-click always failed for that class of package.

### New prompt shape: pre-install trust prompt

A **pre-install trust prompt** is presented when `open` is given no `--trusted-key` and verification resolves to `TrustStatus::Development { public_key }` (a cryptographically valid signature from a signer not yet locally trusted). It is built from the `verified.package.manifest` plus `capability_fingerprint` and the exact package digest, and reuses the existing native permission dialog. It is a distinct shape from STEP-0048's `OpenedPackage` prompt, which requires the package to be installed first.

### Invariant (unchanged, restated)

The dialog adjudicates **only** whether to trust an **already-verified** signer; it never bypasses signature verification. An unsigned or malformed package is refused with a typed error and **no dialog is shown**. Deny ⇒ typed refusal with zero install and zero partial state. Accept ⇒ the signer's public key is injected into the local trusted set, then the normal `install_bytes` → `open_installed` → `apply_permissions` gates run unchanged.

- **allow-once** = session-only trust injection; the next double-click re-prompts.
- **allow-persistent** (or explicit `--trusted-key`) = durable trust.

This is consistent with the Decision above: persistent install still requires a cryptographically valid trusted development signer, and production publisher identity remains an M7 decision. The pre-install prompt does not promote development trust into production identity.
