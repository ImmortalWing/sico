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
    let clean = scope_path("storage.read", path)?;
    for root in roots {
        let candidate = root.join(&clean);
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
/// directory must already exist inside the root (no symlink escape).
pub(crate) fn resolve_write(roots: &[PathBuf], path: &str) -> Result<PathBuf, String> {
    let Some(root) = roots.first() else {
        return Err("storage.write not granted".to_owned());
    };
    let clean = scope_path("storage.write", path)?;
    let candidate = root.join(&clean);
    let parent = candidate
        .parent()
        .ok_or_else(|| "storage.write: path escapes the granted scope".to_owned())?;
    let canonical = parent
        .canonicalize()
        .map_err(|error| format!("io: {error}"))?;
    if !canonical.starts_with(root) {
        return Err("storage.write: path escapes the granted scope".to_owned());
    }
    Ok(candidate)
}
