use std::time::Duration;

use sico_package::provenance::Budgets;

/// RFC-0029 Script v0 bounds enforced by the runner before execution.
pub const MAX_ARGUMENTS: usize = 1_024;
pub const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
pub const MAX_TOTAL_ARGUMENT_BYTES: usize = 1024 * 1024;
pub const MAX_CHANNEL_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_ERROR_MESSAGE_BYTES: usize = 64 * 1024;
pub const MAX_GUEST_EXIT: i64 = 119;

/// Per-call fs bounds: path text and file payload stay inside the Script v0
/// channel budget so fs cannot smuggle past the 8 MiB boundary.
pub const MAX_FS_PATH_BYTES: usize = 4 * 1024;
pub const MAX_FS_FILE_BYTES: usize = MAX_CHANNEL_BYTES;
/// RFC-0060 absolute cap on `list-entries`/`walk` returned entries, added by
/// the M27 fs-dir implementation STEP (the constant does not exist upstream).
/// `min(options.max-entries, MAX_FS_DIR_ENTRIES)` is the effective bound; a
/// tree with more entries than the effective bound is a typed
/// `resource-limit`, never a silent truncation (ADR-0021 D8).
pub const MAX_FS_DIR_ENTRIES: usize = 4096;
pub const MAX_HTTP_URL_BYTES: usize = 8 * 1024;
pub const MAX_HTTP_HEADER_BYTES: usize = 64 * 1024;
pub const MAX_HTTP_BODY_BYTES: usize = MAX_CHANNEL_BYTES;

/// RFC-0062 `env@1.2.0` key bound: one allowlisted environment key name is at
/// most 256 bytes (UTF-8). Checked before the name is matched against the
/// allowlist (ADR-0021 D8, bounded before allocation); `MAX_ENV_KEY_BYTES + 1`
/// is the typed `invalid-input` refusal.
pub const MAX_ENV_KEY_BYTES: usize = 256;
/// RFC-0062 `env@1.2.0` value bound: a granted value longer than 64 KiB is a
/// typed `resource-limit`, never a silent truncation (ADR-0021 D8).
pub const MAX_ENV_VALUE_BYTES: usize = 64 * 1024;
/// RFC-0062 `env@1.2.0` allowlist bound: at most 1024 granted keys, so
/// `list-keys` is bounded by the grant itself, never the ambient set. The
/// `MAX_ENV_LIST_KEYS + 1`-th `--allow-env` grant is a typed refusal.
pub const MAX_ENV_LIST_KEYS: usize = 1024;

/// Runtime limits applied per call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunnerLimits {
    /// Deterministic non-termination bound (Wasm fuel units).
    pub fuel: u64,
    /// Wall-clock bound enforced through the epoch deadline.
    pub timeout: Duration,
    /// Guest linear-memory ceiling in bytes.
    pub memory_bytes: usize,
    /// Per-hostcall fuel cost in Wasm fuel units charged on each host call
    /// (RFC-0051 Amendment A2 C1-a: a per-call *rate*, not a call count).
    /// Wasmtime charges this rate through [`wasmtime::Store::set_hostcall_fuel`].
    pub hostcall_fuel: usize,
}

impl Default for RunnerLimits {
    fn default() -> Self {
        Self {
            fuel: 10_000_000,
            timeout: Duration::from_secs(10),
            memory_bytes: 2560 * 1024 * 1024,
            hostcall_fuel: 128 << 20,
        }
    }
}

impl RunnerLimits {
    /// RFC-0051 property 3 (runtime half, STEP-0578): narrows these limits by a
    /// provenance asset budget, mapped one-to-one onto the existing limit kinds
    /// (never a second ceiling path):
    ///
    /// ```text
    /// max_memory_bytes → memory_bytes
    /// max_wall_ms      → timeout (as a Duration)
    /// max_hostcalls    → hostcall_fuel (per-hostcall fuel cost, A2 C1-a)
    /// ```
    ///
    /// Each mapped field takes the minimum, so the result can only **narrow**,
    /// never widen (AGENTS.md §helpers narrow, never widen). The deterministic
    /// wasm `fuel` bound is deliberately untouched: the budget carries no
    /// fuel field — `max_hostcalls` is the per-hostcall fuel *rate*, and the
    /// non-termination bound stays at the caller's own ceiling.
    ///
    /// The caller must have already enforced the A1.3 install-time subset
    /// (`ProvenanceManifest::check_budgets_within` against the package ceiling)
    /// before applying this; it is a pure narrowing, not a second validation.
    #[must_use]
    pub fn narrowed_by(&self, budgets: &Budgets) -> RunnerLimits {
        let memory_bytes = usize::try_from(budgets.max_memory_bytes)
            .map_or(usize::MAX, |value| self.memory_bytes.min(value));
        let timeout = self.timeout.min(Duration::from_millis(budgets.max_wall_ms));
        let hostcall_fuel = usize::try_from(budgets.max_hostcalls)
            .map_or(usize::MAX, |value| self.hostcall_fuel.min(value));
        RunnerLimits {
            fuel: self.fuel,
            timeout,
            memory_bytes,
            hostcall_fuel,
        }
    }
}

/// Input bound violation detected before any guest execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InputViolation {
    ArgumentCount(usize),
    ArgumentBytes(usize),
    TotalArgumentBytes(usize),
    ChannelBytes(usize),
}
