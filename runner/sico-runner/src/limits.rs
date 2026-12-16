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

/// RFC-0061 `process@1.2.0` alias bound: one `--allow-exec` alias is at most
/// 64 bytes (UTF-8). An alias over the bound is not a valid alias identity
/// (`denied`, never `invalid-input` — identity is a grant lookup, not a path,
/// RFC-0061 §Executable identity item 1).
pub const MAX_PROCESS_ALIAS_BYTES: usize = 64;
/// RFC-0061 argv slot count bound, matching `MAX_ARGUMENTS` (the Script v0
/// bound): `MAX_PROCESS_ARGV_SLOTS + 1` slots is a typed `resource-limit`,
/// never a silent truncation (ADR-0021 D8).
pub const MAX_PROCESS_ARGV_SLOTS: usize = 1_024;
/// RFC-0061 per-slot bound, matching `MAX_ARGUMENT_BYTES` (64 KiB).
pub const MAX_PROCESS_ARGV_BYTES: usize = 64 * 1024;
/// RFC-0061 total argv bound, matching `MAX_TOTAL_ARGUMENT_BYTES` (1 MiB).
pub const MAX_PROCESS_ARGV_TOTAL_BYTES: usize = 1024 * 1024;
/// RFC-0061 captured-channel bound, the RFC-0034 1 MiB log budget: each of
/// stdout and stderr is capped here, and `MAX_CHILD_CAPTURE_BYTES + 1` is a
/// typed `resource-limit` — the exit record is not returned and nothing is
/// truncated. A harness that needs more output uses the streaming form.
pub const MAX_CHILD_CAPTURE_BYTES: usize = 1024 * 1024;
/// `--max-child-procs` default: the maximum concurrently live children of one
/// run. The `N + 1`-th concurrent spawn is a typed `resource-limit`, so a
/// loop cannot fork-bomb (ADR-0021 T6).
pub const DEFAULT_MAX_CHILD_PROCS: usize = 8;
/// `--child-timeout-ms` default: the per-child wall-clock bound applied when a
/// `spawn-options.timeout-ms` is 0.
pub const DEFAULT_CHILD_TIMEOUT_MS: u64 = 60_000;

/// `--allow-exec` allowlist bound: at most 256 registered aliases, so the
/// grant itself is bounded before any allocation (ADR-0021 D8) and a `--allow-exec`
/// beyond it is a typed grant-time refusal. Not an RFC-0061 frozen constant —
/// a bounded-grant guard consistent with `MAX_ENV_LIST_KEYS`.
pub const MAX_EXEC_ALIASES: usize = 256;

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
