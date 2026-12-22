use std::path::{Component as PathComponent, Path, PathBuf};

use crate::limits::MAX_FS_PATH_BYTES;
use crate::parse_endpoint;

/// Host-granted scoped filesystem roots (STEP-0083, RFC-0029 storage.read /
/// storage.write). Roots are canonicalized by the caller before the run;
/// guest paths are relative and resolved strictly inside a granted root.
/// Empty means the capability is not granted and every call fails closed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FsGrants {
    pub read_roots: Vec<PathBuf>,
    pub write_roots: Vec<PathBuf>,
}

/// Exact per-invocation HTTP endpoint grants (STEP-0089 / RFC-0031).
/// Empty means no network. v0 accepts ASCII DNS names and canonical IPv4
/// literals only; every endpoint includes a non-zero port.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NetGrants {
    pub endpoints: Vec<(String, u16)>,
    /// Scheme-aware grants backing `sico:script/http@0.2.0` (RFC-0037):
    /// `https://`, `http://` and `https+private://` spellings, canonicalized
    /// once through the provider's strict authority parser.
    pub secure_endpoints: Vec<SecureEndpoint>,
}

/// One scheme-aware endpoint grant identity (RFC-0037 §2).
#[derive(Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub struct SecureEndpoint {
    pub scheme: String,
    pub host: String,
    pub port: u16,
}

impl NetGrants {
    /// Adds one exact `host:port` grant after strict v0 validation.
    ///
    /// # Errors
    ///
    /// Returns a bounded diagnostic without resolving or opening a socket.
    pub fn grant(&mut self, endpoint: &str) -> Result<(), String> {
        let parsed = parse_endpoint(endpoint)?;
        if !self.endpoints.contains(&parsed) {
            self.endpoints.push(parsed);
            self.endpoints.sort();
        }
        Ok(())
    }

    /// Adds one scheme-aware `scheme://host[:port]` grant (RFC-0037).
    /// Canonicalization happens exactly once; ambiguous or non-canonical
    /// authorities are refused before any grant exists.
    ///
    /// # Errors
    ///
    /// Returns a bounded diagnostic without resolving or opening a socket.
    pub fn grant_secure(&mut self, endpoint: &str) -> Result<(), String> {
        use sico_http_provider::authority::{Endpoint as ProviderEndpoint, Scheme};
        let canonical: ProviderEndpoint = sico_http_provider::authority::canonicalize_url(endpoint)
            .map_err(|error| format!("authority: {error}"))?;
        let scheme_text = match canonical.scheme {
            Scheme::Http => "http",
            Scheme::HttpPrivate => "http+private",
            Scheme::Https => "https",
            Scheme::HttpsPrivate => "https+private",
        };
        let secure = SecureEndpoint {
            scheme: scheme_text.to_owned(),
            host: canonical.host,
            port: canonical.port,
        };
        if !self.secure_endpoints.contains(&secure) {
            self.secure_endpoints.push(secure.clone());
            self.secure_endpoints.sort();
        }
        Ok(())
    }

    pub(crate) fn allows(&self, host: &str, port: u16) -> bool {
        self.endpoints
            .iter()
            .any(|(allowed_host, allowed_port)| allowed_host == host && *allowed_port == port)
    }

    /// Builds the exact provider endpoint set this Store may contact for
    /// `http@0.2.0`: the 0.1.0 `host:port` grants map to plain `http`
    /// endpoints (0.1.0 grants remain valid), plus every scheme-aware
    /// grant. Empty means default-deny.
    pub(crate) fn http2_endpoint_set(&self) -> Vec<sico_http_provider::authority::Endpoint> {
        use sico_http_provider::authority::{Endpoint as ProviderEndpoint, Scheme};
        let mut set: Vec<ProviderEndpoint> = self
            .endpoints
            .iter()
            .map(|(host, port)| ProviderEndpoint {
                scheme: Scheme::Http,
                host: host.clone(),
                port: *port,
            })
            .collect();
        for secure in &self.secure_endpoints {
            let Some(scheme) = Scheme::parse(&secure.scheme) else {
                continue;
            };
            set.push(ProviderEndpoint {
                scheme,
                host: secure.host.clone(),
                port: secure.port,
            });
        }
        set
    }
}

/// Host-side HTTP policy frozen into one prepared runner generation
/// (RFC-0037 §3/§6): the explicit trust-root set and the Host-owned secret
/// registry. Secret values never enter guest-visible memory.
#[derive(Clone, Default)]
pub struct HttpPolicy {
    /// PEM trust roots for the pinned-roots trust mode. Empty means every
    /// TLS handshake fails closed (no insecure fallback exists).
    pub trust_roots_pem: Vec<u8>,
    /// Host-owned opaque secrets; `None` means an empty registry.
    pub secrets: Option<std::sync::Arc<sico_http_provider::secrets::SecretStore>>,
}

impl HttpPolicy {
    /// Builds a policy trusting exactly `trust_roots_pem`.
    #[must_use]
    pub fn with_trust_roots(trust_roots_pem: Vec<u8>) -> Self {
        Self {
            trust_roots_pem,
            secrets: None,
        }
    }

    /// Attaches a Host-owned secret registry.
    #[must_use]
    pub fn with_secrets(
        mut self,
        secrets: std::sync::Arc<sico_http_provider::secrets::SecretStore>,
    ) -> Self {
        self.secrets = Some(secrets);
        self
    }
}

impl std::fmt::Debug for HttpPolicy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HttpPolicy")
            .field("trust_roots_bytes", &self.trust_roots_pem.len())
            .field("secrets_registered", &self.secrets.as_ref().is_some())
            .finish()
    }
}

/// drive/verbatim prefixes, no backslash or colon inside components.
pub(crate) fn scope_path(capability: &str, path: &str) -> Result<PathBuf, String> {
    if path.is_empty() || path.len() > MAX_FS_PATH_BYTES {
        return Err(format!("{capability}: path is empty or exceeds 4 KiB"));
    }
    let mut clean = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            PathComponent::Normal(part) => {
                let part = part
                    .to_str()
                    .ok_or_else(|| format!("{capability}: path is not UTF-8"))?;
                if part.contains([':', '\\']) {
                    return Err(format!("{capability}: path escapes the granted scope"));
                }
                clean.push(part);
            }
            PathComponent::CurDir => {}
            _ => return Err(format!("{capability}: path escapes the granted scope")),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("{capability}: empty path"));
    }
    Ok(clean)
}

/// Resolves a read-side path: the first granted root containing the file;
/// symlink escapes are denied through canonical containment checks.
pub(crate) fn resolve_read(roots: &[PathBuf], path: &str) -> Result<PathBuf, String> {
    if roots.is_empty() {
        return Err("storage.read not granted".to_owned());
    }
    if path.is_empty() || path.len() > MAX_FS_PATH_BYTES {
        return Err("storage.read: path is empty or exceeds 4 KiB".to_owned());
    }
    let absolute = PathBuf::from(path);
    let clean = if absolute.is_absolute() {
        None
    } else {
        Some(scope_path("storage.read", path)?)
    };
    for root in roots {
        let candidate = clean
            .as_ref()
            .map_or_else(|| absolute.clone(), |clean| root.join(clean));
        if let Ok(canonical) = candidate.canonicalize() {
            return if canonical.starts_with(root) {
                Ok(canonical)
            } else {
                Err("storage.read: path escapes the granted scope".to_owned())
            };
        }
    }
    Err("io: not found below any granted read root".to_owned())
}

/// Resolves a write-side path below the first granted write root; the parent
/// directory must already exist inside the root, and — closing the archived
/// T1 symlink-escape finding — the FINAL component is checked without
/// following: a no-follow `symlink_metadata` stat refuses an existing
/// symlink/reparse point in any segment (including the last) as a typed
/// `escape` rather than a followed write (ADR-0021 D6).
pub(crate) fn resolve_write(roots: &[PathBuf], path: &str) -> Result<PathBuf, String> {
    let Some(root) = roots.first() else {
        return Err("storage.write not granted".to_owned());
    };
    if path.is_empty() || path.len() > MAX_FS_PATH_BYTES {
        return Err("storage.write: path is empty or exceeds 4 KiB".to_owned());
    }
    let absolute = PathBuf::from(path);
    let candidate = if absolute.is_absolute() {
        absolute
    } else {
        root.join(scope_path("storage.write", path)?)
    };
    let parent = candidate
        .parent()
        .ok_or_else(|| "storage.write: path escapes the granted scope".to_owned())?;
    let canonical = parent
        .canonicalize()
        .map_err(|error| format!("io: {error}"))?;
    if !canonical.starts_with(root) {
        return Err("storage.write: path escapes the granted scope".to_owned());
    }
    // Final-segment no-follow: if the target already exists as a symlink or
    // reparse point, refuse instead of following it.
    if std::fs::symlink_metadata(&candidate).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err("storage.write: path escapes the granted scope".to_owned());
    }
    Ok(candidate)
}

/// RFC-0060 `fs-dir` typed refusal (closed enum with a stable code). `code()`
/// is the exact WIT `dir-error` discriminant a guest matches on; `message()`
/// is a bounded class string, never a path and never host text (ADR-0021 D8).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirError {
    Denied,
    Escape,
    NotFound,
    NotDirectory,
    Exists,
    InvalidInput,
    ResourceLimit,
    Cancelled,
    Io,
}

impl DirError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            DirError::Denied => "denied",
            DirError::Escape => "escape",
            DirError::NotFound => "not-found",
            DirError::NotDirectory => "not-directory",
            DirError::Exists => "exists",
            DirError::InvalidInput => "invalid-input",
            DirError::ResourceLimit => "resource-limit",
            DirError::Cancelled => "cancelled",
            DirError::Io => "io",
        }
    }

    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            DirError::Denied => "fs-dir: capability not granted",
            DirError::Escape => "fs-dir: path escapes the granted scope",
            DirError::NotFound => "fs-dir: no such entry below the granted root",
            DirError::NotDirectory => "fs-dir: expected a directory",
            DirError::Exists => "fs-dir: target already exists",
            DirError::InvalidInput => "fs-dir: invalid input",
            DirError::ResourceLimit => "fs-dir: entry count or path bound exceeded",
            DirError::Cancelled => "fs-dir: cancelled",
            DirError::Io => "fs-dir: io",
        }
    }
}

/// One entry's host kind (RFC-0060 `entry-kind`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryKind {
    File,
    Directory,
    Link,
}

impl EntryKind {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            EntryKind::File => "file",
            EntryKind::Directory => "directory",
            EntryKind::Link => "symlink",
        }
    }
}

/// RFC-0060 path grammar item 2 for `fs-dir`: the single character `.`
/// addresses the granted root itself and survives normalization (it is NOT an
/// empty path). Returns an EMPTY `PathBuf` for the root spelling; a non-empty
/// result is the cleaned relative path below the root. The whole guest path
/// is bounded by `MAX_FS_PATH_BYTES` before any component is touched (D8).
pub(crate) fn scope_path_dir(path: &str) -> Result<PathBuf, DirError> {
    if path.is_empty() {
        return Err(DirError::InvalidInput); // "" is not the root spelling
    }
    if path.len() > MAX_FS_PATH_BYTES {
        return Err(DirError::ResourceLimit); // 4 KiB path bound
    }
    // A backslash is the host separator on Windows, so inside the guest
    // `/`-separated grammar it is ambiguous: the host would reinterpret the
    // component. Refuse it as `escape` rather than letting the host split it.
    if path.contains('\\') {
        return Err(DirError::Escape);
    }
    let mut clean = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            PathComponent::Normal(part) => {
                let part = part.to_str().ok_or(DirError::InvalidInput)?;
                if part.contains([':', '\\']) {
                    return Err(DirError::Escape);
                }
                clean.push(part);
            }
            PathComponent::CurDir => {}
            _ => return Err(DirError::Escape),
        }
    }
    Ok(clean)
}

/// One no-follow write resolution result below a granted root.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedWrite {
    /// Absolute target path: `root.join(clean)`, every existing segment of
    /// which is a verified non-symlink inside the root.
    pub path: PathBuf,
    /// Whether the final component already exists on disk.
    pub exists: bool,
    /// The final component's kind when `exists`.
    pub kind: EntryKind,
}

/// Walks every component of `clean` below `root`, refusing (ADR-0021 D6,
/// no-follow) the first symlink/reparse point in ANY segment — including the
/// final one — as a typed `escape`.
///
/// `require_parents`: when true every intermediate component must already
/// exist (open-write / remove-file / rename); when false missing parents are
/// tolerated so `mkdir-all` can create them.
pub(crate) fn walk_nofollow(
    root: &Path,
    clean: &Path,
    require_parents: bool,
) -> Result<ResolvedWrite, DirError> {
    let components: Vec<&std::ffi::OsStr> = clean
        .components()
        .map(|component| component.as_os_str())
        .collect();
    if components.is_empty() {
        // The granted-root spelling `.`: the root itself. It was canonicalized
        // by the caller at grant time, so it is not a reparse point.
        let meta = std::fs::symlink_metadata(root).map_err(|_| DirError::Io)?;
        let kind = if meta.is_dir() {
            EntryKind::Directory
        } else if meta.is_file() {
            EntryKind::File
        } else {
            return Err(DirError::Io);
        };
        return Ok(ResolvedWrite {
            path: root.to_path_buf(),
            exists: true,
            kind,
        });
    }
    let count = components.len();
    let mut prefix = root.to_path_buf();
    let mut last_exists = false;
    let mut last_kind = EntryKind::File;
    for (index, component) in components.iter().enumerate() {
        prefix.push(component);
        let meta = match std::fs::symlink_metadata(&prefix) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if index + 1 != count && require_parents {
                    return Err(DirError::NotFound);
                }
                last_exists = false;
                last_kind = EntryKind::File;
                continue;
            }
            Err(_) => return Err(DirError::Io),
        };
        if meta.file_type().is_symlink() {
            return Err(DirError::Escape); // no-follow at every segment
        }
        let kind = if meta.is_dir() {
            EntryKind::Directory
        } else if meta.is_file() {
            EntryKind::File
        } else {
            return Err(DirError::Io);
        };
        last_exists = true;
        last_kind = kind;
    }
    Ok(ResolvedWrite {
        path: prefix,
        exists: last_exists,
        kind: last_kind,
    })
}

/// Resolves a read-side path below the read roots with component-wise
/// containment (ADR-0021 D6). A symlink/reparse point is followed only when
/// its resolution stays inside the granted root; one that escapes is `escape`.
pub(crate) fn resolve_read_dir(roots: &[PathBuf], path: &str) -> Result<PathBuf, DirError> {
    if roots.is_empty() {
        return Err(DirError::Denied);
    }
    let clean = scope_path_dir(path)?;
    for root in roots {
        let candidate = if clean.as_os_str().is_empty() {
            root.clone()
        } else {
            root.join(&clean)
        };
        if let Ok(canonical) = candidate.canonicalize() {
            return if canonical.starts_with(root) {
                Ok(canonical)
            } else {
                Err(DirError::Escape)
            };
        }
    }
    Err(DirError::NotFound)
}

/// Raw no-follow write open (no reparse-point follow in the final segment via
/// Windows `FILE_FLAG_OPEN_REPARSE_POINT`). Returns the OS error so callers
/// can shape their own message; `truncate` selects truncate-existing,
/// otherwise the file is created atomically with `create_new` (never follows).
pub(crate) fn open_nofollow_file(path: &Path, truncate: bool) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: the open never follows a reparse
        // point, so the final segment is no-follow at the OS level.
        options.custom_flags(0x0020_0000);
    }
    if truncate {
        options.truncate(true);
        options.open(path)
    } else {
        options.create_new(true).open(path)
    }
}

/// Typed no-follow write open used by fs-dir `open-write`. The final segment
/// is opened without following a symlink/reparse point, so a link planted
/// after the containment check cannot redirect the write out of the granted
/// root. `truncate` selects truncate-existing; otherwise the file is created
/// atomically with `create_new` (which never follows a link).
pub(crate) fn open_write_target(path: &Path, truncate: bool) -> Result<std::fs::File, DirError> {
    let file = open_nofollow_file(path, truncate).map_err(|error| {
        if !truncate && error.kind() == std::io::ErrorKind::AlreadyExists {
            DirError::Escape // a link/file appeared: no-follow create refused
        } else {
            DirError::Io
        }
    })?;
    // open-then-verify for the truncate-existing case: refuse if the path is
    // (still) a reparse point after the open.
    if truncate && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(DirError::Escape);
    }
    Ok(file)
}

// ---------------------------------------------------------------------------
// RFC-0062 `env@1.2.0`: read-only allowlisted environment (ADR-0021 D4).
//
// The allowlist is the SAME `--allow-env KEY` set RFC-0061 uses for child
// pass-through. Empty means the capability is not granted and every `get`
// fails closed with `denied`; `list-keys` returns `[]` (no ambient leak).
// Keys are matched by exact, case-sensitive name; no prefix or wildcard
// matching exists. Locale/timezone/language keys (LC_*, LANG, LANGUAGE, TZ)
// are never grantable, so no formatting-dependent behavior can leak.
// ---------------------------------------------------------------------------

/// Host-granted read-only environment allowlist. Sorted and de-duplicated by
/// the `grant` API; the `secret_names` set carries the Host-owned opaque
/// secret names that must never materialize into guest memory even when a key
/// is also allowlisted (RFC-0037 registry wins, RFC-0062 §Semantics item 3).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EnvGrants {
    /// The granted key names, sorted byte-wise (UTF-8), never ambient.
    pub keys: Vec<String>,
    /// Registered Host-owned secret names; a name here is `denied` even if it
    /// is also allowlisted. Populated by the caller from the secret registry.
    pub secret_names: Vec<String>,
}

/// One `--allow-env KEY` grant-time refusal (typed, stable code). A key that
/// reaches `EnvGrants::grant` is validated before it is stored (D8).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnvGrantError {
    /// Empty key string.
    Empty,
    /// The key is already granted (duplicate `--allow-env`).
    Duplicate,
    /// Not a grantable environment key name: a NUL byte, a `=` (the key/value
    /// separator, so `KEY=VALUE` is refused), a wildcard/glob metacharacter, a
    /// non-UTF-8 name, or a locale/timezone/language key (LC_*, LANG,
    /// LANGUAGE, TZ) that the contract says is never readable or pass-through.
    Unknown,
    /// The allowlist would exceed `MAX_ENV_LIST_KEYS` (the limit+1-th grant).
    Limit,
}

impl EnvGrantError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            EnvGrantError::Empty => "empty",
            EnvGrantError::Duplicate => "duplicate",
            EnvGrantError::Unknown => "unknown",
            EnvGrantError::Limit => "limit",
        }
    }

    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            EnvGrantError::Empty => "env: key is empty",
            EnvGrantError::Duplicate => "env: key already granted",
            EnvGrantError::Unknown => "env: key is not a grantable environment key name",
            EnvGrantError::Limit => "env: allowlist bound exceeded",
        }
    }
}

/// Locale/timezone/language keys that must never be readable or pass-through
/// (RFC-0062 §No locale/timezone leakage). The check is on the ASCII
/// uppercase form of the spelling: Windows host lookups fold case, so a
/// differently-cased spelling such as `lang` or `lc_all` would otherwise read
/// the host `LANG`/`LC_*` value — every such variant is refused at grant time.
#[must_use]
pub(crate) fn is_forbidden_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    upper == "LANG" || upper == "LANGUAGE" || upper == "TZ" || upper.starts_with("LC_")
}

impl EnvGrants {
    /// Adds one `--allow-env KEY` grant with typed refusal:
    ///
    /// - empty key → [`EnvGrantError::Empty`];
    /// - duplicate key → [`EnvGrantError::Duplicate`];
    /// - `KEY=VALUE`, a wildcard/glob metacharacter, a NUL byte, or a
    ///   locale/timezone/language key → [`EnvGrantError::Unknown`];
    /// - the `MAX_ENV_LIST_KEYS + 1`-th grant → [`EnvGrantError::Limit`].
    ///
    /// The set stays sorted and de-duplicated (the same rule `list-keys`
    /// reports), so a grant is idempotent only for an exact repeat — a
    /// duplicate spelling is a typed refusal, never a silent merge.
    ///
    /// # Errors
    ///
    /// Returns the typed refusal without storing anything.
    pub fn grant(&mut self, key: &str) -> Result<(), EnvGrantError> {
        if key.is_empty() {
            return Err(EnvGrantError::Empty);
        }
        if key.len() > crate::limits::MAX_ENV_KEY_BYTES {
            // A key over the bound is an unknown/non-grantable shape; the
            // contract's over-bound key case is a `get`-side `invalid-input`,
            // while a grant-time over-bound key is refused as `unknown`.
            return Err(EnvGrantError::Unknown);
        }
        if key.contains('\0') || key.contains('=') || key.contains('*') || key.contains('?') {
            return Err(EnvGrantError::Unknown);
        }
        if !key.is_ascii() && key.chars().any(|c| c == '\u{fffd}') {
            // A replacement character is the lossy-conversion artifact: never
            // a grantable name (the name is matched byte-exact).
            return Err(EnvGrantError::Unknown);
        }
        if is_forbidden_env_key(key) {
            return Err(EnvGrantError::Unknown);
        }
        if self.keys.contains(&key.to_owned()) {
            return Err(EnvGrantError::Duplicate);
        }
        if self.keys.len() >= crate::limits::MAX_ENV_LIST_KEYS {
            return Err(EnvGrantError::Limit);
        }
        self.keys.push(key.to_owned());
        self.keys.sort();
        Ok(())
    }

    /// True when `key` is in the allowlist (exact, case-sensitive). This is
    /// the ONLY lookup the provider uses — no prefix, no wildcard, no case
    /// folding.
    #[must_use]
    pub(crate) fn allows(&self, key: &str) -> bool {
        self.keys.iter().any(|granted| granted == key)
    }

    /// True when `key` is a registered Host-owned secret name (RFC-0037
    /// registry wins: the read is `denied` even if the key is allowlisted).
    /// Compared with Unicode uppercase folding, because the host's own
    /// `std::env::var` lookup folds case on Windows by Unicode, not by ASCII:
    /// an exact or ASCII-only comparison would let a case-variant grant read
    /// the real secret value instead of `denied` (folding only ever
    /// over-rejects — `to_uppercase` may expand, e.g. `ß` to `SS`, which is
    /// still the safe side).
    #[must_use]
    pub(crate) fn is_secret(&self, key: &str) -> bool {
        self.secret_names
            .iter()
            .any(|secret| secret.to_uppercase() == key.to_uppercase())
    }
}

/// RFC-0062 `env-error`: the typed, closed per-call refusal. `code()` is the
/// exact WIT `env-error` discriminant a guest matches on; `message()` is a
/// bounded class string — never a key, never a value, never host text
/// (ADR-0021 D8), which is what keeps environment values out of
/// observability events structurally.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnvError {
    /// The key is not in `--allow-env` (or env is not granted), or the key is
    /// a registered Host secret.
    Denied,
    /// Empty / non-UTF-8 / over-bound key.
    InvalidInput,
    /// A granted value exceeds `MAX_ENV_VALUE_BYTES`.
    ResourceLimit,
    /// Host environment read failure (typed, no host text leaked). Reserved
    /// but not currently produced by any path — an explicit residual, see the
    /// M27 evidence doc §7.2.
    Io,
}

impl EnvError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            EnvError::Denied => "denied",
            EnvError::InvalidInput => "invalid-input",
            EnvError::ResourceLimit => "resource-limit",
            EnvError::Io => "io",
        }
    }

    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            EnvError::Denied => "env: key not granted (--allow-env)",
            EnvError::InvalidInput => "env: invalid key",
            EnvError::ResourceLimit => "env: value exceeds 64 KiB",
            EnvError::Io => "env: io",
        }
    }
}

// ---------------------------------------------------------------------------
// RFC-0061 `process@1.2.0`: allowlisted, shell-free subprocess orchestration
// (ADR-0021 D1/D2/D3/D4/D8).
//
// The executable identity is a GRANT LOOKUP: the guest supplies an alias, never
// a path, and the Host maps alias -> canonical path at grant time. PATH is
// never consulted. argv is a list of literal bytes; the Host never re-tokenizes
// and never consults a shell. cwd is scoped inside the granted write roots. env
// is names-only from --allow-env (values are Host-resolved) and the Host-owned
// secret registry wins. Every bound is checked before allocation.
// ---------------------------------------------------------------------------

/// One granted executable: alias -> canonical path plus an optional SHA-256
/// pin (RFC-0061 §Executable identity; ADR-0021 D2).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecEntry {
    /// The short alias the guest names (never a path, never a command).
    pub alias: String,
    /// The canonical on-disk path (canonicalized at grant time).
    pub path: std::path::PathBuf,
    /// 64-hex-char SHA-256 pin; `None` means unpinned.
    pub sha256: Option<String>,
}

/// RFC-0061 `--allow-exec` allowlist. Empty means the capability is not
/// granted and every `run`/`spawn` fails closed with `denied` (exactly as an
/// empty `FsGrants` read root list does today).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExecGrants {
    /// Sorted by alias; every entry is grant-validated.
    pub entries: Vec<ExecEntry>,
}

impl ExecGrants {
    /// Adds one `--allow-exec <alias>=<path>` grant with typed refusal.
    ///
    /// - empty / over-64-byte / separator-containing / NUL-containing alias →
    ///   [`ExecGrantError::InvalidAlias`] (an alias identity is a lookup, not
    ///   a path — a path-shaped alias is a capability mismatch);
    /// - a path that does not exist, is a directory, or is a reparse point →
    ///   [`ExecGrantError::InvalidPath`] (Windows: must not be a directory or
    ///   a reparse point, RFC-0061 §Grant surface);
    /// - duplicate alias → [`ExecGrantError::Duplicate`];
    /// - the `MAX_EXEC_ALIASES + 1`-th grant → [`ExecGrantError::Limit`].
    ///
    /// # Errors
    ///
    /// Returns the typed refusal without storing anything.
    pub fn grant(&mut self, alias: &str, path: &str) -> Result<(), ExecGrantError> {
        validate_exec_alias(alias)?;
        if path.is_empty() {
            return Err(ExecGrantError::InvalidPath);
        }
        let canonical = std::fs::canonicalize(path).map_err(|_| ExecGrantError::InvalidPath)?;
        // Windows: the allowlisted path must not be a directory or a reparse
        // point (a directory "executable" is never startable; a reparse point
        // could redirect the spawn outside the grant).
        let metadata =
            std::fs::symlink_metadata(&canonical).map_err(|_| ExecGrantError::InvalidPath)?;
        if metadata.is_dir() {
            return Err(ExecGrantError::InvalidPath);
        }
        if metadata.file_type().is_symlink() {
            return Err(ExecGrantError::InvalidPath);
        }
        if self.entries.iter().any(|entry| entry.alias == alias) {
            return Err(ExecGrantError::Duplicate);
        }
        if self.entries.len() >= crate::limits::MAX_EXEC_ALIASES {
            return Err(ExecGrantError::Limit);
        }
        self.entries.push(ExecEntry {
            alias: alias.to_owned(),
            path: canonical,
            sha256: None,
        });
        self.entries.sort_by(|a, b| a.alias.cmp(&b.alias));
        Ok(())
    }

    /// Pins an existing alias to a SHA-256 digest (`--exec-sha256 <alias>
    /// <hex>`). The digest must be exactly 64 lowercase-or-uppercase hex chars.
    /// The Host re-hashes the on-disk file immediately before each spawn and a
    /// mismatch is `pin-mismatch` (never `io`, never a silent spawn).
    ///
    /// # Errors
    ///
    /// Unknown alias → [`ExecGrantError::InvalidAlias`]; malformed digest →
    /// [`ExecGrantError::InvalidDigest`].
    pub fn pin(&mut self, alias: &str, digest: &str) -> Result<(), ExecGrantError> {
        if !is_hex_sha256(digest) {
            return Err(ExecGrantError::InvalidDigest);
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.alias == alias)
            .ok_or(ExecGrantError::InvalidAlias)?;
        entry.sha256 = Some(digest.to_ascii_lowercase());
        Ok(())
    }

    /// Exact alias -> granted entry lookup (the ONLY executable identity
    /// resolution; PATH is never consulted). `None` = ungranted = `denied`.
    #[must_use]
    pub fn resolve(&self, alias: &str) -> Option<&ExecEntry> {
        self.entries.iter().find(|entry| entry.alias == alias)
    }

    /// True when the alias is granted (exact, case-sensitive).
    #[must_use]
    pub fn allows(&self, alias: &str) -> bool {
        self.resolve(alias).is_some()
    }
}

/// One `--allow-exec` / `--exec-sha256` grant-time refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecGrantError {
    /// Empty alias.
    Empty,
    /// Not a valid alias identity: contains a path separator, `:`, `\` or a
    /// NUL byte, is non-UTF-8, or exceeds `MAX_PROCESS_ALIAS_BYTES`. An alias
    /// is a grant lookup, not a path, so a path-shaped alias is refused here.
    InvalidAlias,
    /// The allowlisted path does not exist, is a directory, or is a reparse
    /// point.
    InvalidPath,
    /// The alias is already granted (duplicate `--allow-exec`).
    Duplicate,
    /// The digest is not exactly 64 hex characters.
    InvalidDigest,
    /// The allowlist would exceed `MAX_EXEC_ALIASES` (the limit+1-th grant).
    Limit,
}

impl ExecGrantError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            ExecGrantError::Empty => "empty",
            ExecGrantError::InvalidAlias => "invalid-alias",
            ExecGrantError::InvalidPath => "invalid-path",
            ExecGrantError::Duplicate => "duplicate",
            ExecGrantError::InvalidDigest => "invalid-digest",
            ExecGrantError::Limit => "limit",
        }
    }

    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            ExecGrantError::Empty => "process: alias is empty",
            ExecGrantError::InvalidAlias => "process: alias is not a valid executable identity",
            ExecGrantError::InvalidPath => "process: allowlisted path is not an executable",
            ExecGrantError::Duplicate => "process: alias already granted",
            ExecGrantError::InvalidDigest => "process: digest must be 64 hex characters",
            ExecGrantError::Limit => "process: allowlist bound exceeded",
        }
    }
}

/// Validates the alias identity grammar (RFC-0061 §Executable identity item 1).
/// Returns [`ExecGrantError::Empty`] or [`ExecGrantError::InvalidAlias`].
pub(crate) fn validate_exec_alias(alias: &str) -> Result<(), ExecGrantError> {
    if alias.is_empty() {
        return Err(ExecGrantError::Empty);
    }
    if alias.len() > crate::limits::MAX_PROCESS_ALIAS_BYTES {
        return Err(ExecGrantError::InvalidAlias);
    }
    if alias.contains('\0') || alias.contains(':') || alias.contains('\\') || alias.contains('/') {
        return Err(ExecGrantError::InvalidAlias);
    }
    Ok(())
}

fn is_hex_sha256(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// RFC-0061 `process-error`: the typed, closed per-call refusal. `code()` is
/// the exact WIT `process-error` discriminant a guest matches on; `message()`
/// is a bounded class string — never a path, never a host error message, never
/// a secret value (ADR-0021 D8).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessError {
    /// Alias ungranted OR not a valid alias (identity is a lookup, not a
    /// path); cwd names a root that is not granted (an empty write-root
    /// grant); env names a key outside `--allow-env`; env would materialize a
    /// registered Host secret.
    Denied,
    /// The allowlisted path no longer resolves (or the cwd is missing).
    NotFound,
    /// `--exec-sha256` present and the on-disk digest differs.
    PinMismatch,
    /// Empty argv, NUL byte in an argv slot, non-UTF-8 argv slot.
    InvalidInput,
    /// cwd leaves the granted root.
    Escape,
    /// argv count/bytes, capture bytes, child count; a spawn whose RUN clock
    /// is already exhausted at the pre-check.
    ResourceLimit,
    /// The run cancellation token fired.
    Cancelled,
    /// Host spawn/pipe failure (typed, no host text leaked).
    Io,
}

impl ProcessError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            ProcessError::Denied => "denied",
            ProcessError::NotFound => "not-found",
            ProcessError::PinMismatch => "pin-mismatch",
            ProcessError::InvalidInput => "invalid-input",
            ProcessError::Escape => "escape",
            ProcessError::ResourceLimit => "resource-limit",
            ProcessError::Cancelled => "cancelled",
            ProcessError::Io => "io",
        }
    }

    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            ProcessError::Denied => "process: capability not granted",
            ProcessError::NotFound => "process: no such executable or directory",
            ProcessError::PinMismatch => "process: digest pin mismatch",
            ProcessError::InvalidInput => "process: invalid input",
            ProcessError::Escape => "process: cwd escapes the granted scope",
            ProcessError::ResourceLimit => "process: resource bound exceeded",
            ProcessError::Cancelled => "process: cancelled",
            ProcessError::Io => "process: io",
        }
    }
}

/// Resolves a child working directory against the granted **write** roots
/// (RFC-0061 §Scoped cwd): a working directory is where the child writes, so
/// it is write-scoped.
///
/// - an empty `cwd` is the granted root itself;
/// - `..`, absolute paths, `:` and `\` are `escape`;
/// - a symlink that leaves the root is `escape`;
/// - the directory must exist at spawn time (a missing directory is
///   `not-found`, never an implicit `mkdir`);
/// - an empty write-root grant is `denied`.
pub(crate) fn resolve_process_cwd(
    write_roots: &[std::path::PathBuf],
    cwd: &str,
) -> Result<std::path::PathBuf, ProcessError> {
    if write_roots.is_empty() {
        return Err(ProcessError::Denied);
    }
    if cwd.len() > crate::limits::MAX_FS_PATH_BYTES {
        return Err(ProcessError::Escape);
    }
    // A backslash is the host separator on Windows, so inside the guest `/`
    // grammar it is ambiguous: refuse it as `escape` rather than letting the
    // host split the component. A `:` is a drive/ADS separator on Windows.
    if cwd.contains('\\') || cwd.contains(':') {
        return Err(ProcessError::Escape);
    }
    if cwd.is_empty() {
        // The granted root itself. It was canonicalized at grant time.
        let root = write_roots.first().ok_or(ProcessError::Denied)?.clone();
        if root.is_dir() {
            return Ok(root);
        }
        return Err(ProcessError::NotFound);
    }
    let clean = scope_path("process", cwd).map_err(|_| ProcessError::Escape)?;
    for root in write_roots {
        let candidate = root.join(&clean);
        if let Ok(canonical) = candidate.canonicalize() {
            if canonical.starts_with(root) {
                if canonical.is_dir() {
                    return Ok(canonical);
                }
                return Err(ProcessError::NotFound);
            }
            return Err(ProcessError::Escape);
        }
    }
    Err(ProcessError::NotFound)
}

/// Validates one guest-supplied env key NAME against the process contract
/// (RFC-0061 §Explicit environment allowlist; the same rule `EnvHostProvider`
/// applies):
///
/// - empty / over-`MAX_ENV_KEY_BYTES` → `invalid-input`;
/// - a registered Host-owned secret name → `denied` (the registry wins, even
///   if the key is also allowlisted);
/// - a key outside `--allow-env` → `denied`.
pub(crate) fn validate_process_env_key(env: &EnvGrants, key: &str) -> Result<(), ProcessError> {
    if key.is_empty() || key.len() > crate::limits::MAX_ENV_KEY_BYTES {
        return Err(ProcessError::InvalidInput);
    }
    if env.is_secret(key) {
        return Err(ProcessError::Denied);
    }
    if !env.allows(key) {
        return Err(ProcessError::Denied);
    }
    Ok(())
}

/// Canonicalizes and de-duplicates the guest-supplied env key names
/// (RFC-0061 §Determinism: two spellings of the same intent yield the same
/// child environment), then resolves each value from the host environment at
/// spawn time. An over-bound value is `resource-limit` (never a truncation).
pub(crate) fn resolve_process_env(
    env: &EnvGrants,
    keys: &[String],
) -> Result<Vec<(String, String)>, ProcessError> {
    let mut sorted = keys.to_vec();
    for key in &sorted {
        validate_process_env_key(env, key)?;
    }
    sorted.sort();
    sorted.dedup();
    let mut resolved = Vec::with_capacity(sorted.len());
    for key in sorted {
        // The key is allowlisted and not a secret; a missing value is simply
        // absent from the child environment (the key is not set on this host).
        if let Ok(value) = std::env::var(&key) {
            if value.len() > crate::limits::MAX_ENV_VALUE_BYTES {
                return Err(ProcessError::ResourceLimit);
            }
            resolved.push((key, value));
        }
    }
    Ok(resolved)
}

#[cfg(test)]
mod absolute_picker_tests {
    use super::*;

    #[test]
    fn picker_absolute_paths_are_contained_by_granted_roots() {
        let base = std::env::temp_dir().join(format!("sico-picker-fs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let input = root.join("input.png");
        std::fs::write(&input, b"png").unwrap();
        let input_text = input.to_string_lossy().into_owned();
        assert_eq!(
            resolve_read(std::slice::from_ref(&root), &input_text).unwrap(),
            input
        );

        let output = root.join("output.png");
        let output_text = output.to_string_lossy().into_owned();
        assert_eq!(
            resolve_write(std::slice::from_ref(&root), &output_text).unwrap(),
            output
        );

        let outside = base.join("outside.png");
        let outside_text = outside.to_string_lossy().into_owned();
        assert!(resolve_write(std::slice::from_ref(&root), &outside_text).is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
