//! RFC-0061 `sico:script/process@1.2.0` host provider (M28, H2b).
//!
//! Allowlisted, shell-free subprocess orchestration behind the `process.spawn`
//! capability (ADR-0021 D1–D8). The operation surface is the typed,
//! directly-testable security surface: every bound is checked before the
//! process is created (D8), every refusal is a typed [`ProcessError`] code,
//! every message is a bounded class string (never a path, never host text,
//! never a secret value). The actual spawn and containment live in
//! `sico-process-provider` (the architecture-sanctioned unsafe home); this
//! module stays `forbid(unsafe_code)` and composes only safe operations.
//!
//! Literal argv: `argv` slots are passed verbatim through
//! [`std::process::Command::arg`], which never consults a shell and never
//! re-tokenizes — `;`, `&&`, `|`, backticks, `$()`, backslashes and embedded
//! newlines are data. There is no `cmd /c`, `powershell -Command` or `sh -c`
//! reachable from Sico source (ADR-0021 D1).
//!
//! Containment: one per-run scope (a Job Object on Windows with
//! `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; a per-run child-handle registry on
//! Unix) and one per-child nested scope, created suspended and resumed only
//! after assignment, so timeout and cancellation terminate the whole child
//! subtree with zero orphans among processes that stay in the child's group
//! (RFC-0061 §Timeout, cancellation and tree teardown). The capability is
//! probed at prepare time and refused (fail-closed) if the platform cannot
//! create the run scope — it never silently degrades to run-level teardown.

use std::io::{Read, Write as _};
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};
use wasmtime::AsContextMut as _;
use wasmtime::component::{ComponentType, Lift, Linker, Lower, Resource, ResourceType};

use crate::stream_provider::StreamTransportFactory as _;

use crate::grants::{
    EnvGrants, ExecEntry, ExecGrants, FsGrants, ProcessError, resolve_process_cwd,
    resolve_process_env, validate_exec_alias,
};
use crate::limits::{
    DEFAULT_CHILD_TIMEOUT_MS, DEFAULT_MAX_CHILD_PROCS, MAX_CHILD_CAPTURE_BYTES,
    MAX_PROCESS_ARGV_BYTES, MAX_PROCESS_ARGV_SLOTS, MAX_PROCESS_ARGV_TOTAL_BYTES,
};
use crate::{HostInputStream, HostOutputStream, RunState};

/// Read chunk size for the drain threads (the M9 stream read clamp).
const STREAM_CHUNK: usize = 64 * 1024;
/// Bounded backpressure queue depth for streamed child output. At 64 KiB per
/// chunk at most ~512 KiB is in flight per channel — the backpressure that
/// bounds a child writing faster than the guest reads (RFC-0030 "blocks on
/// backpressure, never drops").
const STREAM_CHANNEL_DEPTH: usize = 8;

/// Maximum per-run `process-*` event records retained on [`ProcessRunState`].
pub const MAX_PROCESS_EVENTS: usize = 256;

/// One bounded, pre-redacted `process-*` M10 observability record emitted by
/// `sico:script/process@1.2.0` (`process-spawn`, `process-exit`, `process-kill`,
/// `process-error`). Never carries `argv` contents, `cwd`, or env values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessEventRecord {
    pub kind: &'static str,
    pub cause: &'static str,
    pub message: String,
}

/// The frozen per-run `process@1.2.0` policy (default-deny: an empty
/// `--allow-exec` list means the capability is not granted and every call
/// fails closed with `denied`).
#[derive(Clone, Debug)]
pub struct ProcessHostConfig {
    /// The `--allow-exec` alias allowlist.
    pub exec: ExecGrants,
    /// `--max-child-procs`: the maximum concurrently live children of one run.
    pub max_child_procs: usize,
    /// `--child-timeout-ms`: the per-child wall-clock default (applied when a
    /// `timeout-ms` of 0 is supplied).
    pub default_timeout_ms: u64,
    /// High-integrity mode (`Replan §5`): enforces `--exec-sha256` pins on all
    /// allowlisted aliases unless explicitly opted into `--trusted-host-tool`.
    pub high_integrity: bool,
    /// Explicit `--trusted-host-tool <ALIAS>` opt-ins permitted without
    /// `--exec-sha256` in high-integrity mode.
    pub trusted_host_tools: std::collections::BTreeSet<String>,
}

impl Default for ProcessHostConfig {
    fn default() -> Self {
        Self {
            exec: ExecGrants::default(),
            max_child_procs: DEFAULT_MAX_CHILD_PROCS,
            default_timeout_ms: DEFAULT_CHILD_TIMEOUT_MS,
            high_integrity: false,
            trusted_host_tools: std::collections::BTreeSet::new(),
        }
    }
}

impl ProcessHostConfig {
    /// Validates high-integrity pin policy (`--exec-sha256` required on
    /// allowlisted aliases unless opted in via `--trusted-host-tool`).
    ///
    /// # Errors
    ///
    /// Returns a typed message when `--trusted-host-tool` names an invalid
    /// alias or when high-integrity mode encounters an unpinned alias without
    /// an explicit `--trusted-host-tool` opt-in.
    pub fn validate_integrity(&self) -> Result<(), String> {
        for alias in &self.trusted_host_tools {
            validate_exec_alias(alias).map_err(|error| {
                format!("invalid --trusted-host-tool '{alias}': {}", error.message())
            })?;
        }
        if self.high_integrity {
            for entry in &self.exec.entries {
                if entry.sha256.is_none() && !self.trusted_host_tools.contains(&entry.alias) {
                    return Err(format!(
                        "high-integrity mode requires --exec-sha256 for allowlisted alias '{}' (or explicit --trusted-host-tool {})",
                        entry.alias, entry.alias
                    ));
                }
            }
        }
        Ok(())
    }

    /// Probes the platform containment primitive at prepare time (RFC-0061
    /// fail-closed startup precondition). An empty allowlist needs no
    /// containment, so it probes successfully (default-deny).
    ///
    /// # Errors
    ///
    /// A typed message when the platform cannot create the run scope — the
    /// caller refuses `process.spawn` at startup rather than degrading.
    pub fn probe(&self) -> Result<(), String> {
        self.validate_integrity()?;
        if self.exec.entries.is_empty() {
            return Ok(());
        }
        sico_process_provider::RunScope::create()
            .map(|_| ())
            .map_err(|error| format!("process containment unavailable: {error}"))
    }

    /// Probes containment and pin policy eagerly at runner startup (`ADR-0021 §D5`).
    /// When process capability/flags are enabled (`force == true`), `RunScope`
    /// is probed unconditionally before execution rather than waiting for the
    /// first spawn.
    ///
    /// # Errors
    ///
    /// Returns a typed failure if high-integrity policy fails or nested
    /// containment (`RunScope::create`) is unavailable.
    pub fn probe_startup(&self, force: bool) -> Result<(), String> {
        self.validate_integrity()?;
        if !force
            && self.exec.entries.is_empty()
            && !self.high_integrity
            && self.trusted_host_tools.is_empty()
        {
            return Ok(());
        }
        sico_process_provider::RunScope::create()
            .map(|_| ())
            .map_err(|error| format!("process containment unavailable: {error}"))
    }
}

/// Per-Store process state: the run containment scope (lazily created on the
/// first spawn) and the bounded child-handle registry (RFC-0061: the per-run
/// teardown primitive on Unix; on Windows the run Job Object is the primitive
/// and this registry is the cancel-observation index).
#[derive(Default)]
pub(crate) struct ProcessRunState {
    pub(crate) scope: Option<sico_process_provider::RunScope>,
    /// Live child resource reps (the registry), bounded by `max_child_procs`.
    pub(crate) registry: Vec<u32>,
    pub(crate) max_child_procs: usize,
    pub(crate) default_timeout_ms: u64,
    /// The run's wall-clock budget in run-local monotonic milliseconds
    /// (RFC-0061 §Grant surface): a blocking host call must never outlive the
    /// run clock, so every child deadline is `min(child, remaining)`. `None`
    /// when no run budget was supplied (the typed corpus).
    pub(crate) run_budget_ms: Option<u64>,
    /// Bounded per-run M10 `process-*` observability events.
    pub(crate) events: Vec<ProcessEventRecord>,
}

impl ProcessRunState {
    /// A per-Store state pre-loaded from the frozen run policy (the
    /// `--max-child-procs` and `--child-timeout-ms` bounds). The scope is
    /// still created lazily on the first spawn.
    #[must_use]
    pub(crate) fn with_config(config: &ProcessHostConfig) -> Self {
        Self {
            scope: None,
            registry: Vec::new(),
            max_child_procs: config.max_child_procs,
            default_timeout_ms: config.default_timeout_ms,
            run_budget_ms: None,
            events: Vec::new(),
        }
    }

    pub(crate) fn push_event(&mut self, kind: &'static str, cause: &'static str, message: String) {
        if self.events.len() < MAX_PROCESS_EVENTS {
            self.events.push(ProcessEventRecord {
                kind,
                cause,
                message,
            });
        }
    }

    /// Like [`Self::with_config`], plus the run's wall-clock budget in
    /// run-local monotonic milliseconds (`RunnerLimits::timeout`).
    #[must_use]
    pub(crate) fn with_run_budget(config: &ProcessHostConfig, run_budget_ms: u64) -> Self {
        Self {
            run_budget_ms: Some(run_budget_ms),
            ..Self::with_config(config)
        }
    }

    /// Ensures the per-run containment scope exists (created on the first
    /// spawn; the capability was already probed at prepare).
    fn ensure_scope(&mut self) -> Result<(), ProcessError> {
        if self.scope.is_none() {
            self.scope =
                Some(sico_process_provider::RunScope::create().map_err(|_| ProcessError::Io)?);
        }
        Ok(())
    }

    fn live_children(&self) -> usize {
        self.registry.len()
    }
}

// ---------------------------------------------------------------------------
// Typed validation (bounded before any process is created, ADR-0021 D8).
// ---------------------------------------------------------------------------

/// A fully validated, ready-to-spawn request.
struct Prepared {
    entry: ExecEntry,
    argv: Vec<String>,
    cwd: Option<PathBuf>,
    env: Vec<(String, String)>,
    timeout: Duration,
}

/// Validates alias identity, digest pin, argv bounds, cwd scope and env
/// allowlist. Returns the typed refusal without creating any process.
#[allow(clippy::too_many_arguments)]
fn validate(
    exec: &ExecGrants,
    default_timeout_ms: u64,
    fs: &FsGrants,
    env_grants: &EnvGrants,
    alias: &str,
    argv: &[String],
    cwd: &str,
    env: &[String],
    timeout_ms: u64,
    run_budget_ms: Option<u64>,
    now_ms: u64,
) -> Result<Prepared, ProcessError> {
    // Identity is a grant lookup, not a path: an ungranted alias or a
    // path-shaped alias is `denied` (RFC-0061 §Executable identity item 1).
    let entry = exec.resolve(alias).ok_or(ProcessError::Denied)?;
    validate_exec_alias(alias).map_err(|_| ProcessError::Denied)?;
    // The allowlisted path must still resolve.
    if !entry.path.is_file() {
        return Err(ProcessError::NotFound);
    }
    // Digest pin: re-hash the on-disk file immediately before spawn. A
    // mismatch is `pin-mismatch`, never `io` and never a silent spawn. The
    // file is hashed as a stream over a fixed buffer (ADR-0021 D8): it is
    // never read into memory whole, since every `run`/`spawn` re-hashes it.
    if let Some(pin) = &entry.sha256 {
        let mut handle = match std::fs::File::open(&entry.path) {
            Ok(file) => file,
            Err(_) => return Err(ProcessError::NotFound),
        };
        let mut hasher = Sha256::new();
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            match handle.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => hasher.update(&buffer[..count]),
                Err(_) => return Err(ProcessError::NotFound),
            }
        }
        if !hex_digest(&hasher.finalize()).eq_ignore_ascii_case(pin) {
            return Err(ProcessError::PinMismatch);
        }
    }
    // Literal argv: empty or NUL is `invalid-input`; a bound over the maximum
    // is `resource-limit` (never a silent truncation).
    if argv.is_empty() {
        return Err(ProcessError::InvalidInput);
    }
    if argv.len() > MAX_PROCESS_ARGV_SLOTS {
        return Err(ProcessError::ResourceLimit);
    }
    let mut total = 0_usize;
    for slot in argv {
        if slot.contains('\0') {
            return Err(ProcessError::InvalidInput);
        }
        if slot.len() > MAX_PROCESS_ARGV_BYTES {
            return Err(ProcessError::ResourceLimit);
        }
        total = total.saturating_add(slot.len());
        if total > MAX_PROCESS_ARGV_TOTAL_BYTES {
            return Err(ProcessError::ResourceLimit);
        }
    }
    // Scoped cwd: write-scoped (a working directory is where the child
    // writes); empty = the granted write root itself.
    let cwd_path = resolve_process_cwd(&fs.write_roots, cwd)?;
    // Explicit env allowlist (names only; values Host-resolved).
    let env_resolved = resolve_process_env(env_grants, env)?;
    // RFC-0061 §Grant surface: a blocking host call must never outlive the
    // run clock, so the child deadline is `min(child, remaining run budget)`.
    // A run clock already exhausted at the pre-check is a typed
    // `resource-limit`, never a silent spawn.
    let timeout = {
        let child = Duration::from_millis(if timeout_ms == 0 {
            default_timeout_ms
        } else {
            timeout_ms
        });
        match run_budget_ms {
            Some(budget) => {
                let remaining = budget.saturating_sub(now_ms);
                if remaining == 0 {
                    return Err(ProcessError::ResourceLimit);
                }
                child.min(Duration::from_millis(remaining))
            }
            None => child,
        }
    };
    Ok(Prepared {
        entry: entry.clone(),
        argv: argv.to_vec(),
        cwd: Some(cwd_path),
        env: env_resolved,
        timeout,
    })
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

// ---------------------------------------------------------------------------
// Per-channel child stdio state.
// ---------------------------------------------------------------------------

enum StreamDest {
    /// A file-backed (fs-dir `open-write`) output stream.
    File(std::fs::File),
    /// The runner's own process stdout/stderr channel.
    Process { stderr: bool },
}

enum ChildChannel {
    /// The captured `run` form: a bounded buffer returned in the exit record;
    /// an over-bound sets `overflow` and the run refuses with `resource-limit`
    /// (the exit record is not returned and nothing is truncated).
    Captured {
        rx: mpsc::Receiver<Vec<u8>>,
        overflow: Arc<AtomicBool>,
    },
    /// Streaming form with an ABSENT handle (CAPTURED-BUT-DISCARDED): drain to
    /// EOF counting bytes; an over-bound sets `overflow` (typed
    /// `resource-limit`, never a silent truncation).
    Discard {
        overflow: Arc<AtomicBool>,
        done: Arc<AtomicBool>,
    },
    /// Streaming form with a PRESENT handle: drain to a bounded backpressure
    /// channel; `wait` writes each chunk to the destination.
    Stream {
        rx: mpsc::Receiver<Vec<u8>>,
        dest: StreamDest,
    },
}

impl ChildChannel {
    fn has_overflow(&self) -> bool {
        match self {
            ChildChannel::Captured { overflow, .. } | ChildChannel::Discard { overflow, .. } => {
                overflow.load(Ordering::Relaxed)
            }
            ChildChannel::Stream { .. } => false,
        }
    }

    /// Blocks until a CAPTURED-BUT-DISCARDED channel's reader reached EOF, so
    /// its overflow flag is final before the wait path decides `resource-limit`.
    /// A `Stream` channel has no bound and its reader is released by draining
    /// (backpressure), so this is a no-op for it. A `Captured` channel is
    /// finalized by [`read_captured`]'s blocking `recv`, so it is a no-op too.
    fn drain_done(&self) {
        if let ChildChannel::Discard { done, .. } = self {
            while !done.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Moves a `Stream` channel out (leaving a `Discard` placeholder), so the
    /// destination can be drained without holding the resource-table borrow.
    fn take_stream(&mut self) -> Option<(mpsc::Receiver<Vec<u8>>, StreamDest)> {
        let placeholder = ChildChannel::Discard {
            overflow: Arc::new(AtomicBool::new(false)),
            done: Arc::new(AtomicBool::new(false)),
        };
        if let ChildChannel::Stream { rx, dest } = std::mem::replace(self, placeholder) {
            Some((rx, dest))
        } else {
            None
        }
    }
}

/// One channel drain thread that reads `reader` to EOF, buffering under
/// `MAX_CHILD_CAPTURE_BYTES` and setting `overflow` (and keeping the pipe
/// drained so the child never blocks) when the bound is exceeded. Returns the
/// [`ChildChannel::Captured`] state the captured `run` path reads. The final
/// `tx.send(bytes)` blocks the reader until [`read_captured`] consumes it, so
/// the caller observes the exact buffered prefix.
fn drain_captured(mut reader: impl Read + Send + 'static) -> ChildChannel {
    let (tx, rx) = mpsc::channel();
    let overflow = Arc::new(AtomicBool::new(false));
    let overflow_writer = overflow.clone();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buffer = vec![0_u8; STREAM_CHUNK];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    if !overflow_writer.load(Ordering::Relaxed) {
                        if bytes.len() + count > MAX_CHILD_CAPTURE_BYTES {
                            overflow_writer.store(true, Ordering::Relaxed);
                            // Keep draining (discard) so the child never
                            // blocks; the run refuses resource-limit and the
                            // exit record is not returned.
                        } else {
                            bytes.extend_from_slice(&buffer[..count]);
                        }
                    }
                }
                Err(_) => break,
            }
        }
        let _ = tx.send(bytes);
    });
    ChildChannel::Captured { rx, overflow }
}

/// Host payload behind a `child` resource handle.
pub(crate) struct HostChild {
    spawned: Option<sico_process_provider::Spawned>,
    stdout: ChildChannel,
    stderr: ChildChannel,
    /// The stdin writer thread. The write runs off the host call so a child
    /// that never reads stdin cannot block the host past its timeout/cancel.
    /// The join in `wait` / the resource drop runs AFTER the tree teardown and
    /// is bounded on Windows, where the job teardown closes every pipe handle
    /// a descendant inherited; on Unix a descendant that escaped the process
    /// group (`setsid`) can keep the read end open, so the join is not bounded
    /// there (needs a Unix-host proof, §9).
    stdin_join: Option<std::thread::JoinHandle<()>>,
    /// The child's absolute deadline (spawn + effective timeout, clamped by the
    /// run clock). Saved at spawn so a late `wait` cannot re-base the timeout
    /// on its own call time.
    spawn_deadline: Instant,
    start_ms: u64,
    alias: String,
    /// The cached wait result, so `wait` is idempotent (a second `wait` on a
    /// reaped child returns the same record / the same typed refusal).
    outcome: Option<Result<ExitStatusWit, ProcessError>>,
}

impl HostChild {
    fn terminate_tree(&self) {
        if let Some(spawned) = &self.spawned {
            spawned.terminate_tree();
        }
    }

    fn join_channels(&mut self) {
        if let Some(join) = self.stdin_join.take() {
            let _ = join.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Spawn + wait primitives.
// ---------------------------------------------------------------------------

fn provider_options(
    prepared: &Prepared,
    stdin: Stdio,
    stdout: Stdio,
    stderr: Stdio,
) -> sico_process_provider::SpawnOptions {
    sico_process_provider::SpawnOptions {
        program: prepared.entry.path.clone(),
        argv: prepared.argv.clone(),
        cwd: prepared.cwd.clone(),
        env: prepared.env.clone(),
        stdin,
        stdout,
        stderr,
        hidden_window: true,
    }
}

fn spawn_contained(
    state: &mut ProcessRunState,
    prepared: &Prepared,
) -> Result<
    (
        sico_process_provider::Spawned,
        std::process::ChildStdout,
        std::process::ChildStderr,
    ),
    ProcessError,
> {
    state.ensure_scope()?;
    let scope = state.scope.as_ref().ok_or(ProcessError::Io)?;
    let options = provider_options(prepared, Stdio::piped(), Stdio::piped(), Stdio::piped());
    let mut spawned = sico_process_provider::spawn(options, scope).map_err(|_| ProcessError::Io)?;
    let stdout = spawned.child.stdout.take().ok_or(ProcessError::Io)?;
    let stderr = spawned.child.stderr.take().ok_or(ProcessError::Io)?;
    Ok((spawned, stdout, stderr))
}

/// The outcome of [`wait_child`]. `Exited` carries the reaped status verbatim:
/// a timeout kill still reaps, so the record surfaces `timed-out: true` with
/// the code the OS reported (RFC-0061 §Exit-status record).
enum WaitOutcome {
    Exited {
        status: std::process::ExitStatus,
        timed_out: bool,
    },
    /// The run cancellation token fired.
    Cancelled,
    /// A host reap failure (typed, no host text leaked).
    Io,
}

/// The child's absolute deadline (RFC-0061 §Timeout/cancellation): now plus
/// the effective per-child timeout, clamped by the run clock. Saved with the
/// `child` handle at spawn so a late `wait` never re-bases the timeout on its
/// own call time, and so a blocking `wait` cannot run past the run clock.
fn child_deadline(
    store: &wasmtime::StoreContextMut<'_, RunState>,
    effective_timeout: Duration,
) -> Instant {
    let child_deadline = Instant::now() + effective_timeout;
    match store.data().process.run_budget_ms {
        Some(budget) => {
            let remaining = budget.saturating_sub(store.data().env.now_monotonic_ms());
            let run_deadline = Instant::now() + Duration::from_millis(remaining);
            child_deadline.min(run_deadline)
        }
        None => child_deadline,
    }
}

/// Blocks until the child exits, the per-child timeout fires, or the run is
/// cancelled. On timeout or cancel the subtree is torn down FIRST (nested job
/// on Windows, `kill(-child-pgid)` on Unix) and the child is reaped, so no
/// live orphan and no un-reaped child remains.
fn wait_child(
    child: &mut sico_process_provider::Spawned,
    cancel: &crate::CancelToken,
    timeout: Duration,
) -> WaitOutcome {
    let deadline = Instant::now() + timeout;
    loop {
        match child.child.try_wait() {
            Ok(Some(status)) => {
                return WaitOutcome::Exited {
                    status,
                    timed_out: false,
                };
            }
            Ok(None) => {}
            Err(_) => return WaitOutcome::Io,
        }
        if cancel.is_cancelled() {
            child.terminate_tree();
            let _ = child.child.wait();
            return WaitOutcome::Cancelled;
        }
        if Instant::now() >= deadline {
            child.terminate_tree();
            match child.child.wait() {
                Ok(status) => {
                    return WaitOutcome::Exited {
                        status,
                        timed_out: true,
                    };
                }
                Err(_) => return WaitOutcome::Io,
            }
        }
        // The 2 ms cancel-check loop keeps a blocked reap interruptible,
        // matching the M10 stream worker loop.
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Finalises one captured channel. The drain thread reaches EOF only when
/// every inherited write handle closes, so the caller tears the subtree down
/// first; even then this never blocks past the run cancellation token — a run
/// cancelled while its capture is being finalised reports `cancelled` (a typed
/// refusal) rather than hanging the worker thread (ADR-0021 D8: bounded before
/// allocation, never an unbounded wait).
fn read_captured(channel: &ChildChannel, cancel: &crate::CancelToken) -> (Vec<u8>, bool, bool) {
    match channel {
        ChildChannel::Captured { rx, overflow } => {
            let is_overflow = || overflow.load(Ordering::Relaxed);
            loop {
                match rx.recv_timeout(Duration::from_millis(2)) {
                    Ok(bytes) => return (bytes, is_overflow(), false),
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return (Vec::new(), is_overflow(), false);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if cancel.is_cancelled() {
                            return (Vec::new(), is_overflow(), true);
                        }
                    }
                }
            }
        }
        _ => (Vec::new(), false, false),
    }
}

/// The WIT `signal` field (RFC-0061 §Exit-status record): `some(n)` when a
/// Unix child died by signal `n`; `none` on the Windows floor (a signal-killed
/// child does not occur there).
fn signal_of(status: &std::process::ExitStatus) -> Option<u64> {
    #[cfg(unix)]
    {
        status.signal().map(|signal| signal as u64)
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

// ---------------------------------------------------------------------------
// WIT ABI types.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, ComponentType, Lift, Lower)]
#[component(record)]
struct SpawnOptionsWit {
    alias: String,
    argv: Vec<String>,
    cwd: String,
    env: Vec<String>,
    #[component(name = "timeout-ms")]
    timeout_ms: u64,
}

#[derive(Clone, Debug, ComponentType, Lift, Lower)]
#[component(record)]
struct CaptureOptionsWit {
    alias: String,
    argv: Vec<String>,
    cwd: String,
    env: Vec<String>,
    #[component(name = "timeout-ms")]
    timeout_ms: u64,
    stdin: Vec<u8>,
}

#[derive(Clone, Debug, ComponentType, Lift, Lower)]
#[component(record)]
struct ExitStatusWit {
    code: i64,
    signal: Option<u64>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    #[component(name = "wall-ms")]
    wall_ms: u64,
    #[component(name = "timed-out")]
    timed_out: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
enum ProcessErrorWit {
    #[component(name = "denied")]
    Denied,
    #[component(name = "not-found")]
    NotFound,
    #[component(name = "pin-mismatch")]
    PinMismatch,
    #[component(name = "invalid-input")]
    InvalidInput,
    #[component(name = "escape")]
    Escape,
    #[component(name = "resource-limit")]
    ResourceLimit,
    #[component(name = "cancelled")]
    Cancelled,
    #[component(name = "io")]
    Io,
}

impl From<ProcessError> for ProcessErrorWit {
    fn from(error: ProcessError) -> Self {
        match error {
            ProcessError::Denied => ProcessErrorWit::Denied,
            ProcessError::NotFound => ProcessErrorWit::NotFound,
            ProcessError::PinMismatch => ProcessErrorWit::PinMismatch,
            ProcessError::InvalidInput => ProcessErrorWit::InvalidInput,
            ProcessError::Escape => ProcessErrorWit::Escape,
            ProcessError::ResourceLimit => ProcessErrorWit::ResourceLimit,
            ProcessError::Cancelled => ProcessErrorWit::Cancelled,
            ProcessError::Io => ProcessErrorWit::Io,
        }
    }
}

impl From<ProcessErrorWit> for ProcessError {
    fn from(error: ProcessErrorWit) -> Self {
        match error {
            ProcessErrorWit::Denied => ProcessError::Denied,
            ProcessErrorWit::NotFound => ProcessError::NotFound,
            ProcessErrorWit::PinMismatch => ProcessError::PinMismatch,
            ProcessErrorWit::InvalidInput => ProcessError::InvalidInput,
            ProcessErrorWit::Escape => ProcessError::Escape,
            ProcessErrorWit::ResourceLimit => ProcessError::ResourceLimit,
            ProcessErrorWit::Cancelled => ProcessError::Cancelled,
            ProcessErrorWit::Io => ProcessError::Io,
        }
    }
}

type ProcessOutcome<T> = Result<(Result<T, ProcessErrorWit>,), wasmtime::Error>;

/// Wires the `sico:script/process@1.2.0` host functions (RFC-0061). The
/// instance always exists so a component built with process imports links;
/// every call re-checks the grants and fails closed with a typed code. The
/// `--allow-exec` allowlist, the `fs` write roots and the env allowlist are
/// frozen into this prepared generation; the run scope is probed here
/// (fail-closed startup).
pub(crate) fn link_process(
    linker: &mut Linker<RunState>,
    config: &ProcessHostConfig,
    fs: &FsGrants,
    env: &EnvGrants,
) -> Result<(), wasmtime::Error> {
    config.probe().map_err(|message| {
        wasmtime::Error::msg(format!("process capability unavailable: {message}"))
    })?;
    let mut instance = linker.instance("sico:script/process@1.2.0")?;

    let run_config = config.clone();
    let run_fs = fs.clone();
    let run_env = env.clone();
    instance.func_wrap(
        "run",
        move |mut store: wasmtime::StoreContextMut<'_, RunState>,
              (options,): (CaptureOptionsWit,)|
              -> ProcessOutcome<ExitStatusWit> {
            run_capture(&mut store, &run_config, &run_fs, &run_env, options)
        },
    )?;

    let spawn_config = config.clone();
    let spawn_fs = fs.clone();
    let spawn_env = env.clone();
    type SpawnArgs = (
        SpawnOptionsWit,
        Option<Resource<HostInputStream>>,
        Option<Resource<HostOutputStream>>,
        Option<Resource<HostOutputStream>>,
    );
    instance.func_wrap(
        "spawn",
        move |mut store: wasmtime::StoreContextMut<'_, RunState>,
              (options, stdin, stdout, stderr): SpawnArgs|
              -> ProcessOutcome<Resource<HostChild>> {
            spawn_stream(
                &mut store,
                &spawn_config,
                &spawn_fs,
                &spawn_env,
                options,
                stdin,
                stdout,
                stderr,
            )
        },
    )?;

    instance.func_wrap(
        "[method]child.wait",
        |mut store: wasmtime::StoreContextMut<'_, RunState>,
         (rep,): (Resource<HostChild>,)|
         -> ProcessOutcome<ExitStatusWit> { child_wait(&mut store, &rep) },
    )?;
    instance.func_wrap(
        "[method]child.kill",
        |mut store: wasmtime::StoreContextMut<'_, RunState>,
         (rep,): (Resource<HostChild>,)|
         -> ProcessOutcome<()> { child_kill(&mut store, &rep) },
    )?;

    instance.resource("child", ResourceType::host::<HostChild>(), |mut cx, rep| {
        let state = cx.data_mut();
        let mut child = state.table.delete(Resource::<HostChild>::new_own(rep))?;
        // Drop = close. Terminate the subtree (best-effort) so no child is
        // left behind when the handle dies unreaped; the run scope (Store
        // drop) is the backstop.
        child.terminate_tree();
        child.join_channels();
        state
            .process
            .registry
            .retain(|registered| *registered != rep);
        Ok(())
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Captured `run`.
// ---------------------------------------------------------------------------

fn sanitize_event_alias(alias: &str) -> &str {
    if validate_exec_alias(alias).is_ok() {
        alias
    } else {
        "<invalid-alias>"
    }
}

fn process_error_code(error: ProcessError) -> &'static str {
    match error {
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

fn process_error_cause(error: ProcessError) -> &'static str {
    match error {
        ProcessError::Cancelled => "client",
        ProcessError::Io => "host",
        _ => "guest",
    }
}

fn push_process_error_event(
    store: &mut wasmtime::StoreContextMut<'_, RunState>,
    alias: &str,
    error: ProcessError,
) {
    let safe_alias = sanitize_event_alias(alias);
    let code = process_error_code(error);
    store.data_mut().process.push_event(
        sico_observability::PROCESS_EVENT_KIND_ERROR,
        process_error_cause(error),
        format!("alias={safe_alias} error={code}"),
    );
}

fn push_process_exit_event(
    store: &mut wasmtime::StoreContextMut<'_, RunState>,
    alias: &str,
    status: &ExitStatusWit,
    stdout_bytes: usize,
    stderr_bytes: usize,
) {
    let safe_alias = sanitize_event_alias(alias);
    let cause = if status.timed_out {
        "timeout"
    } else if status.signal.is_some() {
        "signal"
    } else {
        "guest"
    };
    let signal_text = status
        .signal
        .map_or_else(|| "none".to_owned(), |value| value.to_string());
    let exit_text = if status.timed_out || status.signal.is_some() {
        "none".to_owned()
    } else {
        status.code.to_string()
    };
    store.data_mut().process.push_event(
        sico_observability::PROCESS_EVENT_KIND_EXIT,
        cause,
        format!(
            "alias={safe_alias} exit={exit_text} signal={signal_text} wall_ms={} stdout_bytes={stdout_bytes} stderr_bytes={stderr_bytes} timed_out={}",
            status.wall_ms, status.timed_out
        ),
    );
}

fn run_capture(
    store: &mut wasmtime::StoreContextMut<'_, RunState>,
    config: &ProcessHostConfig,
    fs: &FsGrants,
    env_grants: &EnvGrants,
    options: CaptureOptionsWit,
) -> ProcessOutcome<ExitStatusWit> {
    let prepared = match validate(
        &config.exec,
        store.data().process.default_timeout_ms,
        fs,
        env_grants,
        &options.alias,
        &options.argv,
        &options.cwd,
        &options.env,
        options.timeout_ms,
        store.data().process.run_budget_ms,
        store.data().env.now_monotonic_ms(),
    ) {
        Ok(prepared) => prepared,
        Err(error) => {
            push_process_error_event(store, &options.alias, error);
            return Ok((Err(error.into()),));
        }
    };
    if options.stdin.len() > MAX_CHILD_CAPTURE_BYTES {
        push_process_error_event(store, &options.alias, ProcessError::ResourceLimit);
        return Ok((Err(ProcessErrorWit::ResourceLimit),));
    }
    if store.data().process.live_children() >= store.data().process.max_child_procs {
        push_process_error_event(store, &options.alias, ProcessError::ResourceLimit);
        return Ok((Err(ProcessErrorWit::ResourceLimit),));
    }
    let start_ms = store.data().env.now_monotonic_ms();
    let (mut spawned, stdout, stderr) =
        match spawn_contained(&mut store.data_mut().process, &prepared) {
            Ok(value) => value,
            Err(error) => {
                push_process_error_event(store, &options.alias, error);
                return Ok((Err(error.into()),));
            }
        };
    {
        let safe_alias = sanitize_event_alias(&options.alias).to_owned();
        let argv_count = options.argv.len();
        store.data_mut().process.push_event(
            sico_observability::PROCESS_EVENT_KIND_SPAWN,
            "guest",
            format!("alias={safe_alias} argv_count={argv_count}"),
        );
    }
    let cancel = store.data().cancel.clone();
    // The child's absolute deadline: a late reaping (or a blocking wait) must
    // never re-base the timeout, and the run clock stays an upper bound.
    let deadline = child_deadline(store, prepared.timeout);
    // Start the stdout/stderr drain threads BEFORE writing stdin (ADR-0021
    // D8): a child that writes stdout before reading stdin fills the pipe
    // buffer (~4 KiB on Windows) and would otherwise deadlock against a
    // blocking stdin write, with no timeout/cancel in effect yet.
    let stdout_channel = drain_captured(stdout);
    let stderr_channel = drain_captured(stderr);
    // Write stdin on its own thread, then close it (EOF). The write can block
    // indefinitely when the child never reads stdin (the pipe buffer is ~64
    // KiB), so it must not run inline before `wait_child` — timeout and cancel
    // are only evaluated there. It is joined after the reap, when the teardown
    // has closed the read end and the write has unblocked.
    let stdin_join = if !options.stdin.is_empty() {
        let stdin = spawned.child.stdin.take();
        Some(std::thread::spawn(move || {
            if let Some(mut stdin) = stdin {
                let _ = stdin.write_all(&options.stdin);
            }
        }))
    } else {
        // Empty stdin means the child reads EMPTY stdin (RFC-0061: "There is
        // no third behaviour."). The provider always pipes stdin, so a write
        // end that is neither written nor dropped stays open forever and a
        // child that reads to EOF (grep/cat/sort) blocks until its timeout.
        // Closing it here is what delivers the EOF.
        drop(spawned.child.stdin.take());
        None
    };
    let outcome = wait_child(
        &mut spawned,
        &cancel,
        deadline.saturating_duration_since(Instant::now()),
    );
    // Guarantee pipe EOF before the captured readers finalise: a descendant
    // that inherited the write ends keeps them open past the child's reap, so
    // the drain threads reach EOF only when every handle closes. The captured
    // run owns its whole subtree, so it is torn down now (idempotent on an
    // already-exited child; the nested job carries every descendant).
    spawned.terminate_tree();
    // The stdin writer unblocked once the teardown closed the read end; join
    // it so its resources are released before the capture is finalised.
    if let Some(join) = stdin_join {
        let _ = join.join();
    }
    let (stdout_bytes, stdout_overflow, capture_cancelled) =
        read_captured(&stdout_channel, &cancel);
    let (stderr_bytes, stderr_overflow, _) = read_captured(&stderr_channel, &cancel);
    let wall_ms = store.data().env.now_monotonic_ms().saturating_sub(start_ms);
    match outcome {
        WaitOutcome::Cancelled => {
            push_process_error_event(store, &options.alias, ProcessError::Cancelled);
            Ok((Err(ProcessErrorWit::Cancelled),))
        }
        WaitOutcome::Io => {
            push_process_error_event(store, &options.alias, ProcessError::Io);
            Ok((Err(ProcessErrorWit::Io),))
        }
        WaitOutcome::Exited { status, timed_out } => {
            if capture_cancelled {
                // The run was cancelled while the capture was being finalised
                // (a descendant that escaped the job held the pipe open): a
                // typed cancellation, never a hang.
                push_process_error_event(store, &options.alias, ProcessError::Cancelled);
                return Ok((Err(ProcessErrorWit::Cancelled),));
            }
            if stdout_overflow || stderr_overflow {
                // The exit record is not returned and nothing is truncated.
                push_process_error_event(store, &options.alias, ProcessError::ResourceLimit);
                return Ok((Err(ProcessErrorWit::ResourceLimit),));
            }
            let stdout_len = stdout_bytes.len();
            let stderr_len = stderr_bytes.len();
            let exit_status = ExitStatusWit {
                code: status.code().map_or(0, i64::from),
                signal: signal_of(&status),
                stdout: stdout_bytes,
                stderr: stderr_bytes,
                wall_ms,
                timed_out,
            };
            push_process_exit_event(store, &options.alias, &exit_status, stdout_len, stderr_len);
            Ok((Ok(exit_status),))
        }
    }
}

// ---------------------------------------------------------------------------
// Streaming `spawn` + `child.wait` / `child.kill`.
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn spawn_stream(
    store: &mut wasmtime::StoreContextMut<'_, RunState>,
    config: &ProcessHostConfig,
    fs: &FsGrants,
    env_grants: &EnvGrants,
    options: SpawnOptionsWit,
    stdin: Option<Resource<HostInputStream>>,
    stdout: Option<Resource<HostOutputStream>>,
    stderr: Option<Resource<HostOutputStream>>,
) -> ProcessOutcome<Resource<HostChild>> {
    let prepared = match validate(
        &config.exec,
        store.data().process.default_timeout_ms,
        fs,
        env_grants,
        &options.alias,
        &options.argv,
        &options.cwd,
        &options.env,
        options.timeout_ms,
        store.data().process.run_budget_ms,
        store.data().env.now_monotonic_ms(),
    ) {
        Ok(prepared) => prepared,
        Err(error) => {
            push_process_error_event(store, &options.alias, error);
            return Ok((Err(error.into()),));
        }
    };
    if store.data().process.live_children() >= store.data().process.max_child_procs {
        push_process_error_event(store, &options.alias, ProcessError::ResourceLimit);
        return Ok((Err(ProcessErrorWit::ResourceLimit),));
    }
    let start_ms = store.data().env.now_monotonic_ms();
    let (spawned, stdout_pipe, stderr_pipe) =
        match spawn_contained(&mut store.data_mut().process, &prepared) {
            Ok(value) => value,
            Err(error) => {
                push_process_error_event(store, &options.alias, error);
                return Ok((Err(error.into()),));
            }
        };
    // The stream destination is captured at spawn time (the resource may be
    // dropped before `wait`).
    let stdout_dest = stream_destination(store, stdout);
    let stderr_dest = stream_destination(store, stderr);
    // The child's absolute deadline (spawn + effective timeout, clamped by the
    // run clock), so a late `wait` cannot re-base the timeout.
    let spawn_deadline = child_deadline(store, prepared.timeout);
    let rep = match store.data_mut().table.push(HostChild {
        spawned: None,
        stdout: ChildChannel::Captured {
            rx: mpsc::channel().1,
            overflow: Arc::new(AtomicBool::new(false)),
        },
        stderr: ChildChannel::Captured {
            rx: mpsc::channel().1,
            overflow: Arc::new(AtomicBool::new(false)),
        },
        stdin_join: None,
        spawn_deadline,
        start_ms,
        alias: options.alias.clone(),
        outcome: None,
    }) {
        Ok(resource) => resource,
        Err(_) => {
            push_process_error_event(store, &options.alias, ProcessError::Io);
            return Ok((Err(ProcessErrorWit::Io),));
        }
    };
    {
        let child = match store.data_mut().table.get_mut(&rep) {
            Ok(child) => child,
            Err(_) => {
                push_process_error_event(store, &options.alias, ProcessError::Io);
                return Ok((Err(ProcessErrorWit::Io),));
            }
        };
        child.spawned = Some(spawned);
        child.stdout = route_channel(stdout_pipe, stdout_dest);
        child.stderr = route_channel(stderr_pipe, stderr_dest);
    }
    store.data_mut().process.registry.push(rep.rep());
    // Streaming stdin: pump the input stream source into the child (bounded).
    if let Some(input) = stdin {
        if let Err(error) = pump_stdin(store, &rep, input) {
            // A refusal must never leave a live child behind (ADR-0021 D5):
            // tear the subtree down, drop the handle, and refuse typed.
            store
                .data_mut()
                .process
                .registry
                .retain(|r| *r != rep.rep());
            if let Ok(child) = store.data_mut().table.get_mut(&rep) {
                child.terminate_tree();
            }
            let _ = store
                .data_mut()
                .table
                .delete(Resource::<HostChild>::new_own(rep.rep()));
            push_process_error_event(store, &options.alias, error);
            return Ok((Err(error.into()),));
        }
    } else {
        // No input stream: absent stdin means the child reads EMPTY stdin
        // (RFC-0061: "There is no third behaviour."), so the write end is
        // closed here — immediately, while `spawn` still returns. A
        // ChildStdin left in the `Spawned` would stay open until the child
        // is reaped, and a child that reads to EOF would block until its
        // timeout instead of seeing the EOF.
        if let Ok(child) = store.data_mut().table.get_mut(&rep)
            && let Some(spawned) = child.spawned.as_mut()
        {
            drop(spawned.child.stdin.take());
        }
    }
    {
        let safe_alias = sanitize_event_alias(&options.alias).to_owned();
        let argv_count = options.argv.len();
        store.data_mut().process.push_event(
            sico_observability::PROCESS_EVENT_KIND_SPAWN,
            "guest",
            format!("alias={safe_alias} argv_count={argv_count}"),
        );
    }
    Ok((Ok(rep),))
}

/// Resolves the M9 stream destination for a child channel at spawn time.
fn stream_destination(
    store: &mut wasmtime::StoreContextMut<'_, RunState>,
    handle: Option<Resource<HostOutputStream>>,
) -> Option<StreamDest> {
    let handle = handle?;
    let stream = store.data().table.get(&handle).ok()?;
    if let Some(file) = &stream.file
        && let Ok(shared) = file.try_clone()
    {
        return Some(StreamDest::File(shared));
    }
    Some(StreamDest::Process {
        stderr: stream.stderr,
    })
}

/// Routes a child pipe to its destination: present handle -> backpressure
/// channel; absent handle -> discard-with-bound.
fn route_channel(mut pipe: impl Read + Send + 'static, dest: Option<StreamDest>) -> ChildChannel {
    match dest {
        Some(dest) => {
            let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(STREAM_CHANNEL_DEPTH);
            std::thread::spawn(move || {
                let mut buffer = vec![0_u8; STREAM_CHUNK];
                loop {
                    match pipe.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(count) => {
                            if tx.send(buffer[..count].to_vec()).is_err() {
                                break; // destination dropped: stop draining
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
            ChildChannel::Stream { rx, dest }
        }
        None => {
            // CAPTURED-BUT-DISCARDED: drain to EOF, count bytes, and never
            // block the child. An over-bound sets `overflow`; `done` marks the
            // EOF so the wait path can read a final flag.
            let overflow = Arc::new(AtomicBool::new(false));
            let overflow_writer = overflow.clone();
            let done = Arc::new(AtomicBool::new(false));
            let done_writer = done.clone();
            std::thread::spawn(move || {
                let mut total = 0_usize;
                let mut buffer = vec![0_u8; STREAM_CHUNK];
                loop {
                    match pipe.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(count) => {
                            total = total.saturating_add(count);
                            if total > MAX_CHILD_CAPTURE_BYTES {
                                overflow_writer.store(true, Ordering::Relaxed);
                            }
                        }
                        Err(_) => break,
                    }
                }
                done_writer.store(true, Ordering::Relaxed);
            });
            ChildChannel::Discard { overflow, done }
        }
    }
}

/// Pumps the input-stream source into the child's stdin (bounded handoff).
///
/// # Errors
///
/// An input source over `MAX_CHILD_CAPTURE_BYTES` is a typed
/// `resource-limit` — never a silent truncation, consistent with argv and
/// capture (ADR-0021 D8).
fn pump_stdin(
    store: &mut wasmtime::StoreContextMut<'_, RunState>,
    rep: &Resource<HostChild>,
    input: Resource<HostInputStream>,
) -> Result<(), ProcessError> {
    let bytes = {
        let source = store
            .data()
            .table
            .get(&input)
            .ok()
            .and_then(|stream| stream.file.as_ref().and_then(|file| file.try_clone().ok()));
        match source {
            Some(mut file) => {
                let mut buffer = Vec::new();
                let mut chunk = vec![0_u8; STREAM_CHUNK];
                loop {
                    match file.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(count) => {
                            if buffer.len() + count > MAX_CHILD_CAPTURE_BYTES {
                                return Err(ProcessError::ResourceLimit);
                            }
                            buffer.extend_from_slice(&chunk[..count]);
                        }
                        Err(_) => break,
                    }
                }
                buffer
            }
            None => Vec::new(),
        }
    };
    // Take the child's stdin out BEFORE spawning the writer thread, so the
    // write_all cannot block this host call: the child may never read stdin,
    // and the write blocks past the ~64 KiB pipe buffer. `child_wait` joins
    // the thread after the reap, and the resource-drop hook joins it too —
    // bounded on Windows, where the job teardown closes every pipe handle a
    // descendant inherited; on Unix a `setsid`-escaped descendant can keep the
    // read end open and the join is not bounded there.
    let mut stdin = match store.data_mut().table.get_mut(rep).ok().and_then(|child| {
        child
            .spawned
            .as_mut()
            .and_then(|spawned| spawned.child.stdin.take())
    }) {
        Some(stdin) => stdin,
        None => return Ok(()),
    };
    let join = std::thread::spawn(move || {
        let _ = stdin.write_all(&bytes);
    });
    if let Ok(child) = store.data_mut().table.get_mut(rep) {
        child.stdin_join = Some(join);
    }
    Ok(())
}

/// Writes each streamed chunk to its spawn-time destination. Called after the
/// child is reaped, with no resource-table borrow held, so a destination write
/// can never deadlock against the resource table. A write failure is a typed
/// `io` (the chunk is dropped; the child is already reaped).
fn drain_streamed(
    store: &wasmtime::StoreContextMut<'_, RunState>,
    routes: Vec<(mpsc::Receiver<Vec<u8>>, StreamDest)>,
) -> Result<(), ProcessError> {
    for (rx, dest) in routes {
        match dest {
            StreamDest::File(mut file) => {
                while let Ok(chunk) = rx.recv() {
                    if file.write_all(&chunk).is_err() {
                        return Err(ProcessError::Io);
                    }
                }
            }
            StreamDest::Process { stderr } => {
                while let Ok(chunk) = rx.recv() {
                    let io = store.data();
                    if io.io.write_output(stderr, chunk, &io.cancel).is_err() {
                        return Err(ProcessError::Io);
                    }
                }
            }
        }
    }
    Ok(())
}

/// `child.wait`: reaps the child (tearing the subtree down first on
/// timeout/cancel), drains any streamed output to its destination, and returns
/// the exit record. Idempotent: a second `wait` returns the cached record.
fn child_wait(
    store: &mut wasmtime::StoreContextMut<'_, RunState>,
    rep: &Resource<HostChild>,
) -> ProcessOutcome<ExitStatusWit> {
    let cancel = store.data().cancel.clone();
    // Already reaped: return the cached record (wait is idempotent).
    if let Some(cached) = store
        .data()
        .table
        .get(rep)
        .ok()
        .and_then(|child| child.outcome.clone())
    {
        return Ok((cached.map_err(ProcessErrorWit::from),));
    }
    // Reap, then finalize the discard channels, then move the stream routes
    // out — all inside one short table borrow. `take_stream` leaves a
    // `Discard` placeholder so the stream reader is released only by
    // `drain_streamed`, never by the resource-table borrow.
    let (outcome, routes, discard_overflow, child_start_ms, child_alias, stdin_join) = {
        let child = match store.data_mut().table.get_mut(rep) {
            Ok(child) => child,
            Err(_) => {
                push_process_error_event(store, "<unknown>", ProcessError::Io);
                return Ok((Err(ProcessErrorWit::Io),));
            }
        };
        // wall-ms is measured from the child's SPAWN (RFC-0061 §Exit-status
        // record: the run's monotonic clock), not from the `wait` call, so a
        // streaming child that ran for a while reports its real duration.
        let child_start_ms = child.start_ms;
        let child_alias = child.alias.clone();
        let outcome = match child.spawned.take() {
            Some(mut spawned) => wait_child(
                &mut spawned,
                &cancel,
                // The absolute spawn deadline, not a fresh per-wait timeout: a
                // late `wait` must not re-base the per-child wall-clock bound,
                // and a blocking `wait` must not run past the run clock.
                child
                    .spawn_deadline
                    .saturating_duration_since(Instant::now()),
            ),
            // Already torn down by the resource drop (the guest dropped the
            // handle without `wait`): the run is gone, so report cancellation.
            None => WaitOutcome::Cancelled,
        };
        // The child is reaped (or its pipes closed by the teardown), so the
        // discard readers reach EOF and their overflow flags are final.
        child.stdout.drain_done();
        child.stderr.drain_done();
        let discard_overflow = child.stdout.has_overflow() || child.stderr.has_overflow();
        let stdout_route = child.stdout.take_stream();
        let stderr_route = child.stderr.take_stream();
        let stdin_join = child.stdin_join.take();
        (
            outcome,
            [stdout_route, stderr_route].into_iter().flatten().collect(),
            discard_overflow,
            child_start_ms,
            child_alias,
            stdin_join,
        )
    };
    // The stdin writer unblocked once the teardown closed the read end; join
    // it with no table borrow held so a blocked write cannot deadlock the
    // resource table.
    if let Some(join) = stdin_join {
        let _ = join.join();
    }
    // No table borrow is held during the destination writes.
    let drain_result = drain_streamed(store, routes);
    let wall_ms = store
        .data()
        .env
        .now_monotonic_ms()
        .saturating_sub(child_start_ms);
    let result = match outcome {
        WaitOutcome::Cancelled => Err(ProcessError::Cancelled),
        WaitOutcome::Io => Err(ProcessError::Io),
        WaitOutcome::Exited { status, timed_out } => {
            if let Err(error) = drain_result {
                Err(error)
            } else if discard_overflow {
                // CAPTURED-BUT-DISCARDED over its bound: typed refusal, never
                // a silent truncation.
                Err(ProcessError::ResourceLimit)
            } else {
                Ok(ExitStatusWit {
                    code: status.code().map_or(0, i64::from),
                    signal: signal_of(&status),
                    // Streaming: bytes went to the destination (or were
                    // discarded), so the record's buffers are empty (RFC-0061
                    // §Interface shape / streaming form).
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                    wall_ms,
                    timed_out,
                })
            }
        }
    };
    // Cache the whole outcome (record OR refusal) so a second `wait` returns
    // the SAME record or the SAME typed refusal (idempotent, RFC-0061 §
    // `child.wait`): the spawn was consumed by the first reap, so a second
    // `wait` must not degrade a typed refusal into a bare `cancelled`.
    if let Ok(child) = store.data_mut().table.get_mut(rep) {
        child.outcome = Some(result.clone());
    }
    // The child is reaped: it is no longer a live registry entry.
    store
        .data_mut()
        .process
        .registry
        .retain(|registered| *registered != rep.rep());
    match &result {
        Ok(status) => push_process_exit_event(store, &child_alias, status, 0, 0),
        Err(error) => push_process_error_event(store, &child_alias, *error),
    }
    Ok((result.map_err(ProcessErrorWit::from),))
}

/// `child.kill`: terminates this child's subtree (nested job / `kill(-pgid)`).
fn child_kill(
    store: &mut wasmtime::StoreContextMut<'_, RunState>,
    rep: &Resource<HostChild>,
) -> ProcessOutcome<()> {
    let alias = {
        let child = match store.data_mut().table.get(rep) {
            Ok(child) => child,
            Err(_) => {
                push_process_error_event(store, "<unknown>", ProcessError::Io);
                return Ok((Err(ProcessErrorWit::Io),));
            }
        };
        child.terminate_tree();
        child.alias.clone()
    };
    let safe_alias = sanitize_event_alias(&alias).to_owned();
    store.data_mut().process.push_event(
        sico_observability::PROCESS_EVENT_KIND_KILL,
        "guest",
        format!("alias={safe_alias}"),
    );
    Ok((Ok(()),))
}

// ---------------------------------------------------------------------------
// Typed, directly-testable corpus surface (RFC-0061 §Validation).
//
// The corpus drives the host side through the same typed path the WIT `run`
// function wires (`validate` -> spawn -> drain -> wait) and pins every refusal
// by its exact `process-error` code — the same technique `env_corpus.rs` and
// `fs_dir_corpus.rs` use for their host surfaces. These items are
// `#[doc(hidden)]`: they exist to prove the frozen negative corpus and are not
// part of the stable runner API.
// ---------------------------------------------------------------------------

/// A captured `run` request in the corpus-facing shape (the WIT
/// `capture-options` record; the WIT types themselves stay module-private).
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct CorpusSpawnRequest {
    pub alias: String,
    pub argv: Vec<String>,
    pub cwd: String,
    pub env: Vec<String>,
    pub timeout_ms: u64,
    pub stdin: Vec<u8>,
    /// When true, the run's cancellation token is fired BEFORE the spawn, so
    /// the blocked `wait` observes it and returns `cancelled`.
    pub pre_cancel: bool,
}

/// The captured exit record (the WIT `exit-status` record).
#[doc(hidden)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CorpusStatus {
    pub code: i64,
    pub signal: Option<u64>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub wall_ms: u64,
    pub timed_out: bool,
    /// The run scope's live process count after the run: the zero-orphan
    /// assertion (`0` = nothing leaked out of the run boundary).
    pub run_live_processes: u32,
}

/// Runs one captured `run` through the full typed path with a real Store, and
/// returns the exit record or the typed refusal, plus the run scope's live
/// process count afterwards (the zero-orphan proof). A `denied`/`escape`/
/// `resource-limit` refusal never creates a process, so the scope is empty.
#[doc(hidden)]
pub fn run_captured_for_corpus(
    config: &ProcessHostConfig,
    fs: &FsGrants,
    env_grants: &EnvGrants,
    request: &CorpusSpawnRequest,
) -> Result<CorpusStatus, ProcessError> {
    let engine = wasmtime::Engine::default();
    let mut store = wasmtime::Store::new(
        &engine,
        crate::RunState {
            memory_ceiling: crate::RunnerLimits::default().memory_bytes,
            denied: false,
            table: wasmtime::component::ResourceTable::new(),
            streams_live: 0,
            http_abandoned: false,
            cancel: crate::CancelToken::new(),
            io: crate::RealStreamTransportFactory.spawn_transport(),
            http2: crate::http2::Http2State::new(&crate::HttpPolicy::default()),
            ui: crate::ui::UiHost::default().state(),
            picker: crate::picker::PickerHost::default().state(),
            env: crate::EnvClockState::new(),
            process: ProcessRunState::with_config(config),
            scheduler: crate::SchedulerCore::new(crate::RunIdentity {
                run_id: "process-corpus".to_owned(),
                generation_id: 1,
            }),
            package_instances: Vec::new(),
            package_instances_capacity: 0,
        },
    );
    let options = CaptureOptionsWit {
        alias: request.alias.clone(),
        argv: request.argv.clone(),
        cwd: request.cwd.clone(),
        env: request.env.clone(),
        timeout_ms: request.timeout_ms,
        stdin: request.stdin.clone(),
    };
    if request.pre_cancel {
        store
            .data()
            .cancel
            .request(crate::CancellationSource::Client);
    }
    let live_after = |scope_store: &wasmtime::Store<RunState>| -> u32 {
        scope_store
            .data()
            .process
            .scope
            .as_ref()
            .and_then(|scope| scope.assigned_process_count().ok())
            .unwrap_or(0)
    };
    let outcome = run_capture(&mut store.as_context_mut(), config, fs, env_grants, options);
    // The live count is queried after the run returns, when the run scope
    // has already torn any timed-out subtree down: 0 is the zero-orphan proof.
    let live_now = live_after(&store);
    match outcome {
        Ok((Ok(status),)) => Ok(CorpusStatus {
            code: status.code,
            signal: status.signal,
            stdout: status.stdout,
            stderr: status.stderr,
            wall_ms: status.wall_ms,
            timed_out: status.timed_out,
            run_live_processes: live_now,
        }),
        Ok((Err(code),)) => Err(code.into()),
        Err(_) => Err(ProcessError::Io),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ping_exe() -> PathBuf {
        let system_root = std::env::var("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Windows"));
        system_root.join("System32").join("ping.exe")
    }

    /// The fixture helper bin (`process_helper`), resolved the way
    /// `runner/sico-runner/tests/process_corpus.rs` does: the provider crate's
    /// debug build, one directory above the runner workspace.
    fn helper_bin() -> PathBuf {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo_root = manifest
            .parent()
            .and_then(|parent| parent.parent())
            .expect("CARGO_MANIFEST_DIR is under the repo");
        let candidate = repo_root
            .join("target")
            .join("debug")
            .join(if cfg!(windows) {
                "process_helper.exe"
            } else {
                "process_helper"
            });
        assert!(
            candidate.exists(),
            "fixture process_helper not built; run `cargo build -p sico-process-provider --bins` first"
        );
        candidate
    }

    fn test_config(
        alias: &str,
        program: &std::path::Path,
        max_child_procs: usize,
    ) -> ProcessHostConfig {
        let mut exec = ExecGrants::default();
        exec.grant(alias, program.to_str().expect("utf-8 path"))
            .expect("grant");
        ProcessHostConfig {
            exec,
            max_child_procs,
            default_timeout_ms: 60000,
            ..ProcessHostConfig::default()
        }
    }

    fn test_fs() -> FsGrants {
        let root = std::env::temp_dir().join(format!("sico-process-lib-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&root);
        FsGrants {
            write_roots: vec![root],
            ..FsGrants::default()
        }
    }

    fn test_store(config: &ProcessHostConfig) -> wasmtime::Store<RunState> {
        test_store_with(config, None)
    }

    fn test_store_with(
        config: &ProcessHostConfig,
        run_budget_ms: Option<u64>,
    ) -> wasmtime::Store<RunState> {
        let process = match run_budget_ms {
            Some(budget) => ProcessRunState::with_run_budget(config, budget),
            None => ProcessRunState::with_config(config),
        };
        wasmtime::Store::new(
            &wasmtime::Engine::default(),
            RunState {
                memory_ceiling: crate::RunnerLimits::default().memory_bytes,
                denied: false,
                table: wasmtime::component::ResourceTable::new(),
                streams_live: 0,
                http_abandoned: false,
                cancel: crate::CancelToken::new(),
                io: crate::RealStreamTransportFactory.spawn_transport(),
                http2: crate::http2::Http2State::new(&crate::HttpPolicy::default()),
                ui: crate::ui::UiHost::default().state(),
                picker: crate::picker::PickerHost::default().state(),
                env: crate::EnvClockState::new(),
                process,
                scheduler: crate::SchedulerCore::new(crate::RunIdentity {
                    run_id: "process-lib-corpus".to_owned(),
                    generation_id: 1,
                }),
                package_instances: Vec::new(),
                package_instances_capacity: 0,
            },
        )
    }

    fn spawn_options_wit(alias: &str, argv: &[&str], timeout_ms: u64) -> SpawnOptionsWit {
        SpawnOptionsWit {
            alias: alias.to_owned(),
            argv: argv.iter().map(|s| (*s).to_owned()).collect(),
            cwd: String::new(),
            env: Vec::new(),
            timeout_ms,
        }
    }

    /// The `--max-child-procs` cap is a typed `resource-limit` at `N + 1`
    /// concurrent live children (RFC-0061 §Timeout, cancellation and tree
    /// teardown / ADR-0021 T6): a loop cannot fork-bomb.
    #[test]
    fn max_child_procs_cap_refuses_at_n_plus_one() {
        let config = test_config("ping", &ping_exe(), 1);
        let fs = test_fs();
        let env = EnvGrants::default();
        let mut store = test_store(&config);
        // One live child is already in the registry (a previous spawn that was
        // not yet reaped).
        store.data_mut().process.registry.push(7);
        let options = spawn_options_wit("ping", &["-n", "1", "127.0.0.1"], 0);
        let outcome = spawn_stream(
            &mut store.as_context_mut(),
            &config,
            &fs,
            &env,
            options,
            None,
            None,
            None,
        );
        // The N+1-th concurrent spawn is a typed refusal, never a silent drop.
        assert!(matches!(
            outcome,
            Ok((Err(ProcessErrorWit::ResourceLimit),))
        ));
    }

    /// A real streaming spawn registers its child in the run registry and a
    /// `wait` reaps it (registry returns to empty) — the bounded per-run
    /// child-handle registry lifecycle (RFC-0061).
    #[test]
    fn spawn_registers_and_wait_reaps() {
        let config = test_config("ping", &ping_exe(), 8);
        let fs = test_fs();
        let env = EnvGrants::default();
        let mut store = test_store(&config);
        let options = spawn_options_wit("ping", &["-n", "1", "127.0.0.1"], 0);
        let rep = match spawn_stream(
            &mut store.as_context_mut(),
            &config,
            &fs,
            &env,
            options,
            None,
            None,
            None,
        ) {
            Ok((Ok(rep),)) => rep,
            other => panic!("spawn failed: {other:?}"),
        };
        assert_eq!(
            store.data().process.registry.len(),
            1,
            "spawn registers the child"
        );
        let status = match child_wait(&mut store.as_context_mut(), &rep) {
            Ok((Ok(status),)) => status,
            other => panic!("wait failed: {other:?}"),
        };
        assert_eq!(status.code, 0, "ping -n 1 127.0.0.1 exits 0");
        assert!(!status.timed_out);
        assert_eq!(
            store.data().process.registry.len(),
            0,
            "wait reaps the child from the registry"
        );
    }

    /// RFC-0061 §Grant surface: a blocking host call must never outlive the run
    /// clock. A run whose wall budget is already exhausted at the pre-check is
    /// a typed `resource-limit` — never a silent spawn that would then run for
    /// the full child timeout.
    #[test]
    fn run_clock_exhausted_is_resource_limit() {
        let config = test_config("ping", &ping_exe(), 8);
        let fs = test_fs();
        let env = EnvGrants::default();
        // A 1 ms run budget: by the time the spawn pre-check runs, the run
        // clock is exhausted.
        let mut store = test_store_with(&config, Some(1));
        std::thread::sleep(Duration::from_millis(20));
        let options = CaptureOptionsWit {
            alias: "ping".to_owned(),
            argv: ["-n", "1", "127.0.0.1"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            cwd: String::new(),
            env: Vec::new(),
            timeout_ms: 0,
            stdin: Vec::new(),
        };
        let outcome = run_capture(&mut store.as_context_mut(), &config, &fs, &env, options);
        assert!(matches!(
            outcome,
            Ok((Err(ProcessErrorWit::ResourceLimit),))
        ));
        // No process was created by the refused pre-check.
        assert!(
            store
                .data()
                .process
                .scope
                .as_ref()
                .and_then(|scope| scope.assigned_process_count().ok())
                .unwrap_or(0)
                == 0
        );
    }

    /// P1-1 (r2): a `spawn` with a large stdin the child never reads must not
    /// hang the `spawn` call — the write runs off-thread, and the per-child
    /// timeout still fires and reaps (zero registry residue).
    #[test]
    fn spawn_large_stdin_never_read_is_timed_out_not_hung() {
        let config = test_config("ping", &ping_exe(), 8);
        let fs = test_fs();
        let env = EnvGrants::default();
        let mut store = test_store(&config);
        // A 256 KiB file-backed input stream (the child never reads it).
        let file = std::fs::File::create(std::env::temp_dir().join(format!(
                "sico-spawn-stdin-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_nanos())
            )))
        .expect("create stdin fixture");
        let mut writer = std::io::BufWriter::new(file);
        let chunk = [b'z'; 4096];
        for _ in 0..64 {
            writer.write_all(&chunk).expect("write fixture");
        }
        writer.flush().expect("flush fixture");
        let file = writer.into_inner().expect("into inner");
        let input = match store.data_mut().table.push(HostInputStream {
            terminal: false,
            file: Some(file),
        }) {
            Ok(resource) => resource,
            Err(_) => panic!("push input stream"),
        };
        // ping sleeps 30 s and never reads stdin; the 300 ms bound fires.
        let rep = match spawn_stream(
            &mut store.as_context_mut(),
            &config,
            &fs,
            &env,
            spawn_options_wit("ping", &["-n", "30", "127.0.0.1"], 300),
            Some(input),
            None,
            None,
        ) {
            Ok((Ok(rep),)) => rep,
            other => panic!("spawn failed: {other:?}"),
        };
        let status = match child_wait(&mut store.as_context_mut(), &rep) {
            Ok((Ok(status),)) => status,
            other => panic!("wait failed: {other:?}"),
        };
        assert!(status.timed_out, "the per-child wall bound fired");
        assert_eq!(
            store.data().process.registry.len(),
            0,
            "wait reaps the child from the registry"
        );
    }

    /// P1-1 (r3): a `spawn` with NO input stream must deliver EMPTY stdin to
    /// the child — the write end is closed at spawn, so a child that reads to
    /// EOF (`--echo-stdin`) sees the EOF and exits 0 instead of blocking until
    /// its timeout (RFC-0061: absent stdin reads empty stdin).
    #[test]
    fn spawn_without_stdin_closes_the_write_end_and_exits_zero() {
        let helper = helper_bin();
        let config = test_config("helper", &helper, 8);
        let fs = test_fs();
        let env = EnvGrants::default();
        let mut store = test_store(&config);
        let rep = match spawn_stream(
            &mut store.as_context_mut(),
            &config,
            &fs,
            &env,
            spawn_options_wit("helper", &["--echo-stdin"], 3000),
            None,
            None,
            None,
        ) {
            Ok((Ok(rep),)) => rep,
            other => panic!("spawn failed: {other:?}"),
        };
        let status = match child_wait(&mut store.as_context_mut(), &rep) {
            Ok((Ok(status),)) => status,
            other => panic!("wait failed: {other:?}"),
        };
        assert_eq!(status.code, 0, "reading to EOF on a closed stdin exits 0");
        assert!(!status.timed_out, "no timeout fired");
        assert!(status.stdout.is_empty(), "empty stdin echoes zero bytes");
        assert_eq!(
            store.data().process.registry.len(),
            0,
            "wait reaps the child from the registry"
        );
    }

    /// P2-1 (r3): the per-child deadline is anchored at SPAWN, not at the
    /// `wait` call. A late `wait` cannot spend a fresh timeout: with a 300 ms
    /// bound and a 500 ms gap before the `wait`, the wait returns immediately
    /// with a timed-out record (the wait-anchored implementation would block
    /// out another ~300 ms of its own).
    #[test]
    fn late_wait_cannot_rebase_the_spawn_deadline() {
        let config = test_config("ping", &ping_exe(), 8);
        let fs = test_fs();
        let env = EnvGrants::default();
        let mut store = test_store(&config);
        // ping sleeps 30 s: the child is still alive 500 ms after the spawn.
        let rep = match spawn_stream(
            &mut store.as_context_mut(),
            &config,
            &fs,
            &env,
            spawn_options_wit("ping", &["-n", "30", "127.0.0.1"], 300),
            None,
            None,
            None,
        ) {
            Ok((Ok(rep),)) => rep,
            other => panic!("spawn failed: {other:?}"),
        };
        // Let the absolute deadline lapse BEFORE the wait starts.
        std::thread::sleep(Duration::from_millis(500));
        let started = Instant::now();
        let status = match child_wait(&mut store.as_context_mut(), &rep) {
            Ok((Ok(status),)) => status,
            other => panic!("wait failed: {other:?}"),
        };
        let wait_elapsed = started.elapsed();
        assert!(
            status.timed_out,
            "the spawn-anchored deadline already lapsed"
        );
        assert!(
            wait_elapsed < Duration::from_millis(150),
            "the wait returned without spending a fresh timeout (elapsed {wait_elapsed:?})"
        );
        assert!(
            status.wall_ms >= 500,
            "the record reports the real wall time from the spawn (wall_ms {})",
            status.wall_ms
        );
        assert_eq!(
            store.data().process.registry.len(),
            0,
            "wait reaps the child from the registry"
        );
    }

    #[test]
    fn high_integrity_requires_digest_pin_or_trusted_host_tool_and_probe_startup_succeeds() {
        let mut config = test_config("ping", &ping_exe(), 4);
        assert!(config.probe_startup(true).is_ok());

        config.high_integrity = true;
        let err = config
            .validate_integrity()
            .expect_err("unpinned alias must fail closed in high-integrity mode");
        assert!(err.contains("high-integrity mode requires --exec-sha256"));
        assert!(config.probe_startup(true).is_err());

        config.trusted_host_tools.insert("ping".to_owned());
        assert!(config.validate_integrity().is_ok());
        assert!(config.probe_startup(true).is_ok());

        config.trusted_host_tools.clear();
        let digest = {
            let bytes = std::fs::read(ping_exe()).expect("ping binary readable");
            hex_digest(&Sha256::digest(&bytes))
        };
        config.exec.pin("ping", &digest).expect("valid pin");
        assert!(config.validate_integrity().is_ok());
    }
}
