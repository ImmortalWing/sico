//! RFC-0062 `sico:script/env@1.2.0` host provider (M27 gate 2, H2a).
//!
//! Read-only allowlisted environment plus the canonical host tag and the
//! monotonic clock contract. The operation functions below are the typed,
//! directly-testable security surface: every bound is checked before the
//! value is copied (ADR-0021 D8), every refusal is a typed `EnvError` code,
//! and every message is a bounded class string — never a key, never a value,
//! never host text — which is what keeps environment values out of
//! observability events structurally rather than by string filtering.
//!
//! `link_env` delegates to those operations through the WIT ABI.

use std::env::VarError;
use std::ffi::OsString;
use std::time::Instant;

use wasmtime::component::{ComponentType, Linker, Lower};

use crate::RunState;
use crate::grants::{EnvError, EnvGrants};
use crate::limits::{MAX_ENV_KEY_BYTES, MAX_ENV_VALUE_BYTES};

/// WIT `os` (closed deterministic platform tag; ADR-0021/RFC-0062 §Platform
/// tag). Derived from the runner's compiled target, never an ambient variable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnvOs {
    Windows,
    Linux,
    Macos,
    Unknown,
}

impl EnvOs {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            EnvOs::Windows => "windows",
            EnvOs::Linux => "linux",
            EnvOs::Macos => "macos",
            EnvOs::Unknown => "unknown",
        }
    }
}

/// WIT `arch`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnvArch {
    X86_64,
    Aarch64,
    Unknown,
}

impl EnvArch {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            EnvArch::X86_64 => "x86-64",
            EnvArch::Aarch64 => "aarch64",
            EnvArch::Unknown => "unknown",
        }
    }
}

/// WIT `platform-tag`: `{ os, cpu }`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlatformTag {
    pub os: EnvOs,
    pub cpu: EnvArch,
}

/// The run-local monotonic clock (RFC-0062 §Clock contract).
///
/// `epoch` is an arbitrary but fixed run-local instant captured once per
/// prepared generation, so `now_monotonic_ms` values are comparable **within**
/// a run and are never derived from wall text, a locale, a timezone, an NTP
/// step or a host clock skew. `elapsed_ms` is 0 at the first call and then
/// increases: a run-local age measured from that first call. Two successive
/// reads with no intervening progress may return the same value (monotonic,
/// not strictly increasing, in the idle case).
/// The `Mutex` field keeps `first_call` shared across Store clones, so the
/// clock is intentionally not `Clone`: a run-local clock belongs to exactly
/// one prepared generation.
pub struct EnvClockState {
    epoch: Instant,
    /// The instant of this run's first clock call (`None` until then).
    first_call: std::sync::Mutex<Option<Instant>>,
}

fn saturating_millis(millis: u128) -> u64 {
    millis.try_into().unwrap_or(u64::MAX)
}

impl EnvClockState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
            first_call: std::sync::Mutex::new(None),
        }
    }

    /// Monotonic milliseconds since the run-local arbitrary epoch. Never
    /// backward within a run.
    #[must_use]
    pub fn now_monotonic_ms(&self) -> u64 {
        saturating_millis(self.epoch.elapsed().as_millis())
    }

    /// 0 at the first call in this run, then increasing: a run-local age
    /// measured from that first call on the same monotonic source. The first
    /// call pins `first_call` to `Instant::now()` — NOT the run epoch — so the
    /// first read is exactly 0 and the age is measured from the first call.
    #[must_use]
    pub fn elapsed_ms(&self) -> u64 {
        let mut guard = self
            .first_call
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match *guard {
            None => {
                *guard = Some(Instant::now());
                0
            }
            Some(first) => saturating_millis(first.elapsed().as_millis()),
        }
    }
}

impl Default for EnvClockState {
    fn default() -> Self {
        Self::new()
    }
}

/// Decodes one raw host environment value into the contract result, checked
/// before the value is copied anywhere (ADR-0021 D8):
///
/// - longer than `MAX_ENV_VALUE_BYTES` → `resource-limit` (never a silent
///   truncation);
/// - not representable as UTF-8 → `Ok(None)` (never a lossy conversion that
///   could alias two values). The fact is not yet recorded in the
///   diagnostics — an explicit residual, see the M27 evidence doc §7.2.
///
/// Split out from `EnvHostProvider::get` so the non-UTF-8 and over-bound
/// paths are testable against the real decode without `unsafe`
/// (`std::env::set_var` is unsafe in edition 2024 and the workspace forbids
/// `unsafe_code`).
#[must_use]
pub fn decode_env_value(
    raw: std::result::Result<OsString, VarError>,
) -> Result<Option<String>, EnvError> {
    match raw {
        Ok(value) => match value.into_string() {
            Ok(text) if text.len() > MAX_ENV_VALUE_BYTES => Err(EnvError::ResourceLimit),
            Ok(text) => Ok(Some(text)),
            // A non-UTF-8 host value: surfaced as `none`, never a lossy replacement
            // character that could alias two values.
            Err(_) => Ok(None),
        },
        Err(VarError::NotPresent) => Ok(None),
        // Defensive: the runner never constructs a non-present-but-Unicode
        // failure, but a future host source must not alias it onto `Ok(None)`
        // silently — it is the same "no value" shape, recorded as `none`.
        Err(VarError::NotUnicode(_)) => Ok(None),
    }
}

/// The RFC-0062 `env@1.2.0` host provider, exposed so the M27 gate-3 corpus
/// can drive the exact host-side security surface (typed refusals, bounds,
/// no value leakage) against a real host environment. Each method delegates
/// to the typed operation; `link_env` uses the same operations through the
/// WIT ABI.
#[derive(Clone, Copy, Debug, Default)]
pub struct EnvHostProvider;

impl EnvHostProvider {
    /// `get(key)`: read one allowlisted key.
    ///
    /// - empty / non-UTF-8 / over-bound key → `invalid-input`;
    /// - key not in the `--allow-env` set → `denied` (a capability gap, not
    ///   "the variable is unset");
    /// - key granted but unset in the host → `none`;
    /// - key granted and set → `some(value)`, `resource-limit` when the value
    ///   exceeds `MAX_ENV_VALUE_BYTES`, `none` for a non-UTF-8 value;
    /// - key present in the Host-owned secret registry → `denied` even if it is
    ///   also allowlisted (the secret registry wins).
    pub fn get(&self, grants: &EnvGrants, key: &str) -> Result<Option<String>, EnvError> {
        self.get_from(grants, key, |key| match std::env::var(key) {
            Ok(value) => Ok(OsString::from(value)),
            // `VarError::NotUnicode` carries the non-UTF-8 OsString, which
            // `decode_env_value` maps onto `Ok(None)`.
            Err(error) => Err(error),
        })
    }

    /// [`EnvHostProvider::get`] with an injected host lookup, so the non-UTF-8
    /// and over-bound value paths are exercisable without `unsafe`.
    pub fn get_from<F>(
        &self,
        grants: &EnvGrants,
        key: &str,
        lookup: F,
    ) -> Result<Option<String>, EnvError>
    where
        F: FnOnce(&str) -> std::result::Result<OsString, VarError>,
    {
        // Every bound is checked before the value is copied (D8).
        if key.is_empty() {
            return Err(EnvError::InvalidInput);
        }
        if key.len() > MAX_ENV_KEY_BYTES {
            return Err(EnvError::InvalidInput);
        }
        // The secret registry wins over the allowlist: a secret name is never
        // materialized into guest-visible memory.
        if grants.is_secret(key) {
            return Err(EnvError::Denied);
        }
        if !grants.allows(key) {
            return Err(EnvError::Denied);
        }
        decode_env_value(lookup(key))
    }

    /// `list-keys()`: the granted names, sorted and de-duplicated. With an
    /// empty allowlist this returns `[]` — the granted set is empty, which is
    /// no ambient leak — while `get` on any key still fails closed with
    /// `denied`. Never returns a key that was not granted.
    #[must_use]
    pub fn list_keys(&self, grants: &EnvGrants) -> Vec<String> {
        // `grant` keeps the set sorted and de-duplicated, so the caller's
        // list is already the reportable form.
        grants.keys.clone()
    }

    /// `platform()`: the canonical host tag, frozen once per prepared
    /// generation and derived from the runner's compiled target.
    #[must_use]
    pub fn platform(&self) -> PlatformTag {
        PlatformTag {
            os: if cfg!(windows) {
                EnvOs::Windows
            } else if cfg!(unix) {
                if cfg!(target_os = "macos") {
                    EnvOs::Macos
                } else if cfg!(target_os = "linux") {
                    EnvOs::Linux
                } else {
                    EnvOs::Unknown
                }
            } else {
                EnvOs::Unknown
            },
            cpu: if cfg!(target_arch = "x86_64") {
                EnvArch::X86_64
            } else if cfg!(target_arch = "aarch64") {
                EnvArch::Aarch64
            } else {
                EnvArch::Unknown
            },
        }
    }

    /// `now-monotonic-ms`: monotonic milliseconds on the run-local epoch.
    #[must_use]
    pub fn now_monotonic_ms(&self, clock: &EnvClockState) -> u64 {
        clock.now_monotonic_ms()
    }

    /// `elapsed-ms`: 0 at the first call in this run, then increasing.
    #[must_use]
    pub fn elapsed_ms(&self, clock: &EnvClockState) -> u64 {
        clock.elapsed_ms()
    }
}

// ---------------------------------------------------------------------------
// WIT ABI. The enums below mirror the frozen WIT `env-error` / `os` / `arch`;
// `link_env` registers the `sico:script/env@1.2.0` instance and delegates to
// the typed provider above.
// ---------------------------------------------------------------------------

/// WIT `env-error` discriminant.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
enum EnvErrorWit {
    #[component(name = "denied")]
    Denied,
    #[component(name = "invalid-input")]
    InvalidInput,
    #[component(name = "resource-limit")]
    ResourceLimit,
    #[component(name = "io")]
    Io,
}

impl From<EnvError> for EnvErrorWit {
    fn from(error: EnvError) -> Self {
        match error {
            EnvError::Denied => EnvErrorWit::Denied,
            EnvError::InvalidInput => EnvErrorWit::InvalidInput,
            EnvError::ResourceLimit => EnvErrorWit::ResourceLimit,
            EnvError::Io => EnvErrorWit::Io,
        }
    }
}

/// WIT `os` discriminant.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
enum OsWit {
    #[component(name = "windows")]
    Windows,
    #[component(name = "linux")]
    Linux,
    #[component(name = "macos")]
    Macos,
    #[component(name = "unknown")]
    Unknown,
}

impl From<EnvOs> for OsWit {
    fn from(os: EnvOs) -> Self {
        match os {
            EnvOs::Windows => OsWit::Windows,
            EnvOs::Linux => OsWit::Linux,
            EnvOs::Macos => OsWit::Macos,
            EnvOs::Unknown => OsWit::Unknown,
        }
    }
}

/// WIT `arch` discriminant.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
enum ArchWit {
    #[component(name = "x86-64")]
    X8664,
    #[component(name = "aarch64")]
    Aarch64,
    #[component(name = "unknown")]
    Unknown,
}

impl From<EnvArch> for ArchWit {
    fn from(arch: EnvArch) -> Self {
        match arch {
            EnvArch::X86_64 => ArchWit::X8664,
            EnvArch::Aarch64 => ArchWit::Aarch64,
            EnvArch::Unknown => ArchWit::Unknown,
        }
    }
}

/// WIT `platform-tag` record `{ os: os, cpu: arch }`. The frozen interface
/// spells `platform: func() -> platform-tag`, and `platform-tag` is a
/// **record**, not a tuple. A Rust `(OsWit, ArchWit)` tuple lowers to a
/// component **tuple**, whose type is a different component type than the
/// record — the linker then fails closed with
/// `a matching implementation was not found in the linker`, so the record
/// shape is the only one that links.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ComponentType, Lower)]
#[component(record)]
struct PlatformTagWit {
    os: OsWit,
    cpu: ArchWit,
}

type EnvGetOutcome = Result<(Result<Option<String>, EnvErrorWit>,), wasmtime::Error>;
type EnvListOutcome = Result<(Vec<String>,), wasmtime::Error>;
type EnvPlatformOutcome = Result<(PlatformTagWit,), wasmtime::Error>;
type EnvClockOutcome = Result<(u64,), wasmtime::Error>;

/// Wires the `sico:script/env@1.2.0` host functions (RFC-0062). The instance
/// always exists so a component built with env imports links; every call
/// re-checks the grants and fails closed with a typed code. The outer
/// `wasmtime::Result` is the host trap channel; the inner
/// `Result<_, EnvErrorWit>` is the WIT `result<_, env-error>` the guest
/// matches on. The `EnvGrants` are frozen into this prepared generation.
pub(crate) fn link_env(
    linker: &mut Linker<RunState>,
    env: &EnvGrants,
) -> Result<(), wasmtime::Error> {
    let mut instance = linker.instance("sico:script/env@1.2.0")?;
    let grants = env.clone();
    instance.func_wrap("get", move |_store, (key,): (String,)| -> EnvGetOutcome {
        let outcome = EnvHostProvider
            .get(&grants, &key)
            .map_err(EnvErrorWit::from);
        Ok((outcome,))
    })?;
    let grants = env.clone();
    instance.func_wrap("list-keys", move |_store, (): ()| -> EnvListOutcome {
        Ok((EnvHostProvider.list_keys(&grants),))
    })?;
    instance.func_wrap("platform", |_store, (): ()| -> EnvPlatformOutcome {
        let tag = EnvHostProvider.platform();
        Ok((PlatformTagWit {
            os: tag.os.into(),
            cpu: tag.cpu.into(),
        },))
    })?;
    instance.func_wrap(
        "now-monotonic-ms",
        |store: wasmtime::StoreContextMut<'_, RunState>, (): ()| -> EnvClockOutcome {
            Ok((store.data().env.now_monotonic_ms(),))
        },
    )?;
    instance.func_wrap(
        "elapsed-ms",
        |store: wasmtime::StoreContextMut<'_, RunState>, (): ()| -> EnvClockOutcome {
            Ok((store.data().env.elapsed_ms(),))
        },
    )?;
    Ok(())
}
