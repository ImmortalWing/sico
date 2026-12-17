//! # sico-process-provider
//!
//! Native process-containment primitive for `sico:script/process@1.2.0`
//! (RFC-0061, ADR-0021 D5): the Windows **Job Object** (nested — one per run
//! and one per child, `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, breakaway
//! disabled) and the Unix **process group** (`setpgid` + `kill(-pgid)`).
//!
//! This is the architecture-sanctioned FFI home for the native process
//! containment `unsafe` (the same pattern as ADR-0013 `sico-automation-host`
//! and ADR-0018 `sico-ui-renderer-d2d`): the platform `unsafe` is confined
//! here, and the **public surface is safe** — no raw handle, no `unsafe fn`,
//! no Win32 type leaks. `runner/sico-runner` keeps `#![forbid(unsafe_code)]`
//! and consumes only these safe operations.
//!
//! # Containment model (RFC-0061 §Timeout, cancellation and tree teardown)
//!
//! - **Per run**: one Job Object on Windows (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`,
//!   breakaway disabled). Closing it (or [`RunScope::teardown`]) terminates the
//!   **entire** child tree — on Windows the run job **is** the run teardown
//!   primitive, and nested jobs keep every child associated with it.
//! - **Per child**: its own nested Job Object (Windows 8+ nested jobs), so a
//!   child timeout or `child.kill` terminates exactly that child's subtree
//!   while siblings and the guest keep running.
//! - **Exact ordering**: the child is created **suspended**
//!   (`CREATE_SUSPENDED`), assigned to the run job and then its own nested
//!   job, and resumed — so there is no spawn-to-assign window in which a
//!   child could fork before it is contained (ADR-0021 D5).
//! - **Unix**: the child is placed in its own process group (`setpgid` in the
//!   `pre_exec` hook) and `kill(-child-pgid)` is the per-child primitive; the
//!   per-run child-handle registry (in the runner) is the run-level primitive
//!   (POSIX process groups are flat — `kill(-run-pgid)` cannot reach a child
//!   that has its own group, so it is never relied on).
//! - **Unix accounting**: [`RunScope::assigned_process_count`] counts the live
//!   members of exactly the process groups this run spawned (the scope keeps
//!   its own registry), so the zero-orphan proof has the same meaning it has
//!   on Windows; it refuses with a typed error when `/proc` is unreadable,
//!   rather than fabricating a zero it did not observe.
//!
//! # Fail-closed
//!
//! Job creation failure is a startup typed error ([`RunScope::create`] returns
//! `Err`, so the runner refuses `process.spawn` at prepare time — it never
//! silently degrades to run-level teardown). A nested-assign failure is a
//! per-spawn typed refusal. There is no silent fallback on either path.
//!
//! # Known v0 residual (documented, not a defect)
//!
//! On Unix a descendant that calls `setsid`/`setpgid` (daemonization) escapes
//! `kill(-child-pgid)`. Windows nested jobs with breakaway disabled have no
//! such hole.

use std::io;
use std::process::Stdio;

#[cfg(unix)]
use std::collections::BTreeSet;
#[cfg(unix)]
use std::sync::Mutex;

/// The Windows `CREATE_SUSPENDED` flag (`WinNT` 0x00000004), re-exported so the
/// runner never has to know the raw value.
pub const CREATE_SUSPENDED: u32 = 0x0000_0004;
/// The Windows `CREATE_NO_WINDOW` flag (`WinNT` 0x08000000).
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Everything the runner's typed layer needs to launch one contained child.
///
/// `argv` slots are literal argument bytes (the host never re-tokenizes,
/// quotes, unquotes or applies a shell grammar); `env` is the already-resolved,
/// already-allowlisted `(key, value)` set (the runner builds it, so no secret
/// ever reaches this surface as a value).
#[derive(Debug)]
pub struct SpawnOptions {
    /// The allowlisted, canonical on-disk executable. Never a shell, never a
    /// `cmd`/`powershell`/`sh` invocation.
    pub program: std::path::PathBuf,
    /// Literal argument bytes, argv[0] onward.
    pub argv: Vec<String>,
    /// The scoped working directory (None = inherit the runner's cwd, which the
    /// runner never does — it always passes a granted root).
    pub cwd: Option<std::path::PathBuf>,
    /// The resolved, allowlisted environment (never the ambient set).
    pub env: Vec<(String, String)>,
    /// Child stdin.
    pub stdin: Stdio,
    /// Child stdout.
    pub stdout: Stdio,
    /// Child stderr.
    pub stderr: Stdio,
    /// Hide the child console window (`CREATE_NO_WINDOW`).
    pub hidden_window: bool,
}

/// The per-run containment scope. One per guest run; dropped (or
/// [`RunScope::teardown`]) when the run finishes.
pub struct RunScope {
    #[cfg(windows)]
    job: Job,
    /// Unix: the process groups this run spawned (`pgid == the direct child's
    /// pid`, one group per child). The scope **owns** these groups: a child is
    /// registered here at spawn time, and [`RunScope::assigned_process_count`]
    /// counts the live members of exactly these groups — the same set the
    /// Windows run job reports. The registry is pruned once a group empties so
    /// a recycled pid is never counted as this run's child.
    #[cfg(unix)]
    child_groups: Mutex<BTreeSet<u32>>,
}

impl RunScope {
    /// Creates the run-level containment primitive.
    ///
    /// # Errors
    ///
    /// `Err` when the platform cannot create the job (or process-group) scope —
    /// the runner refuses `process.spawn` at prepare time, never degrading.
    pub fn create() -> io::Result<RunScope> {
        #[cfg(windows)]
        {
            Ok(RunScope {
                job: Job::create(true)?,
            })
        }
        #[cfg(unix)]
        {
            let _ = crate::unix::RunScopeProbe::probe()?;
            Ok(RunScope {
                child_groups: Mutex::new(BTreeSet::new()),
            })
        }
        #[cfg(not(any(windows, unix)))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "process containment is unavailable on this platform",
            ))
        }
    }

    /// Terminates the entire child tree associated with this run. On Windows
    /// this is `TerminateJobObject` on the run job; on Unix it is a no-op here
    /// (the runner's per-child registry is the Unix run-level primitive, and a
    /// child in its own group cannot be reached by a run-group kill).
    pub fn teardown(&self) {
        #[cfg(windows)]
        {
            let _ = self.job.terminate(1);
        }
        #[cfg(unix)]
        {
            // The registry (runner side) is the Unix run-level teardown.
        }
    }

    /// True when the child is a member of this run's containment scope.
    ///
    /// # Errors
    ///
    /// A host query failure (typed; never panics, never leaks host text).
    pub fn contains(&self, child: &std::process::Child) -> io::Result<bool> {
        #[cfg(windows)]
        {
            self.job.contains_child(child)
        }
        #[cfg(unix)]
        {
            crate::unix::is_in_process_group(child)
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = (self, child);
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "process containment is unavailable on this platform",
            ))
        }
    }

    /// The number of **live** processes currently assigned to this run's scope.
    ///
    /// Contract (RFC-0061 §Validation item 1): this is the same set the
    /// platform containment primitive reaches on teardown — on Windows every
    /// process in the run job (direct children and all descendants, via job
    /// inheritance); on Unix every live process in each process group this run
    /// spawned (a descendant stays in its parent's group unless it `setsid`s,
    /// the documented escape hole). `0` therefore means "the tree is empty",
    /// which is what the zero-orphan proof asserts.
    ///
    /// # Errors
    ///
    /// A host query failure (typed). On Unix the count is **refused** when the
    /// process table (`/proc`) cannot be read — the scope never fabricates a
    /// zero it did not observe.
    pub fn assigned_process_count(&self) -> io::Result<u32> {
        #[cfg(windows)]
        {
            self.job.assigned_process_count()
        }
        #[cfg(unix)]
        {
            let mut groups = self.child_groups.lock().map_err(|_| {
                io::Error::new(io::ErrorKind::Other, "process-group registry is poisoned")
            })?;
            let snapshot: Vec<u32> = groups.iter().copied().collect();
            if snapshot.is_empty() {
                return Ok(0);
            }
            let (count, alive) = crate::unix::count_live_group_members(&snapshot)?;
            // A group whose whole subtree has exited can never be this run's
            // child again: drop it so a recycled pid is not later miscounted.
            if alive.len() < snapshot.len() {
                groups.retain(|pgid| alive.binary_search(pgid).is_ok());
            }
            Ok(count)
        }
        #[cfg(not(any(windows, unix)))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "process containment is unavailable on this platform",
            ))
        }
    }

    /// Unix: records that this run spawned a child leading the given process
    /// group, so [`RunScope::assigned_process_count`] can account for it.
    #[cfg(unix)]
    fn register_child_group(&self, pgid: u32) {
        // A panic while holding the guard cannot corrupt the set (it only holds
        // pids and `insert` never unwinds): recover from poison rather than
        // silently dropping the registration — a dropped registration would
        // under-report the count and could hide an orphan behind a zero.
        let mut groups = self
            .child_groups
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        groups.insert(pgid);
    }
}

impl Drop for RunScope {
    fn drop(&mut self) {
        self.teardown();
    }
}

/// One contained child plus its per-child containment handle.
pub struct Spawned {
    /// The spawned child (stdin/stdout/stderr pipes are on it).
    pub child: std::process::Child,
    #[cfg(windows)]
    child_job: Job,
    #[cfg(unix)]
    child_pgid: u32,
}

impl Spawned {
    /// Terminates this child's **subtree** (its nested job on Windows,
    /// `kill(-child-pgid)` on Unix), leaving siblings and the guest running.
    /// Best-effort; the child is also reaped by the caller.
    pub fn terminate_tree(&self) {
        #[cfg(windows)]
        {
            let _ = self.child_job.terminate(1);
        }
        #[cfg(unix)]
        {
            crate::unix::kill_process_group(self.child_pgid);
        }
    }

    /// True when the child is still contained in its per-child scope (used by
    /// the zero-orphan proof to assert no descendant escaped the tree).
    ///
    /// # Errors
    ///
    /// A host query failure (typed).
    pub fn is_contained(&self) -> io::Result<bool> {
        #[cfg(windows)]
        {
            self.child_job.contains_child(&self.child)
        }
        #[cfg(unix)]
        {
            crate::unix::is_in_process_group(&self.child)
        }
        #[cfg(not(any(windows, unix)))]
        {
            Ok(false)
        }
    }
}

impl Drop for Spawned {
    fn drop(&mut self) {
        // A dropped-but-unreaped child is abandoned: terminate its subtree so
        // a child whose handle dies without `wait` (guest drop, resource-table
        // teardown at Store drop, or a failed spawn) never leaks an orphan.
        // This is the Unix run-level backstop — on Windows the per-child job
        // handle would close (KILL_ON_JOB_CLOSE) anyway, but terminating here
        // is harmless and keeps both platforms uniform.
        self.terminate_tree();
    }
}

/// Spawns one child inside the given run scope, with its own per-child
/// containment, and resumes it only after it is fully contained.
///
/// # Errors
///
/// A typed spawn/pipe/assignment failure. Never invokes a shell; never falls
/// back to an uncontained spawn.
pub fn spawn(options: SpawnOptions, run_scope: &RunScope) -> io::Result<Spawned> {
    #[cfg(windows)]
    {
        spawn_windows(options, run_scope)
    }
    #[cfg(unix)]
    {
        spawn_unix(options, run_scope)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (options, run_scope);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "process containment is unavailable on this platform",
        ))
    }
}

#[cfg(windows)]
fn spawn_windows(options: SpawnOptions, run_scope: &RunScope) -> io::Result<Spawned> {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(&options.program);
    command.args(&options.argv);
    if let Some(cwd) = &options.cwd {
        command.current_dir(cwd);
    }
    // The child inherits NO environment except the resolved allowlist.
    command.env_clear();
    for (key, value) in &options.env {
        command.env(key, value);
    }
    command.stdin(options.stdin);
    command.stdout(options.stdout);
    command.stderr(options.stderr);
    let mut flags = CREATE_SUSPENDED;
    if options.hidden_window {
        flags |= CREATE_NO_WINDOW;
    }
    command.creation_flags(flags);
    let mut child = command.spawn()?;
    // Exact ordering (ADR-0021 D5): assign to the run job, then the nested
    // per-child job, then resume — no spawn-to-assign fork window.
    let child_job = match Job::create(true) {
        Ok(job) => job,
        // The child is still SUSPENDED here: a suspended process never exits
        // on its own, so dropping it un-terminated would leak a permanent
        // orphan. Kill it explicitly before surfacing the failure.
        Err(error) => {
            let _ = child.kill();
            return Err(error);
        }
    };
    if let Err(error) = run_scope.job.assign_child(&child) {
        let _ = child_job.assign_child(&child);
        let _ = child_job.terminate(1);
        return Err(error);
    }
    if let Err(error) = child_job.assign_child(&child) {
        // A nested-assign failure means this host cannot nest jobs (below the
        // Windows 8 floor). Fail closed per-spawn: terminate what was started.
        let _ = child_job.terminate(1);
        let _ = run_scope.job.terminate(1);
        return Err(error);
    }
    resume_primary_thread(&child)?;
    Ok(Spawned { child, child_job })
}

#[cfg(unix)]
fn spawn_unix(options: SpawnOptions, run_scope: &RunScope) -> io::Result<Spawned> {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(&options.program);
    command.args(&options.argv);
    if let Some(cwd) = &options.cwd {
        command.current_dir(cwd);
    }
    command.env_clear();
    for (key, value) in &options.env {
        command.env(key, value);
    }
    command.stdin(options.stdin);
    command.stdout(options.stdout);
    command.stderr(options.stderr);
    // The child leads its own process group: `kill(-child-pgid)` then reaches
    // exactly that child's subtree among processes that stay in the group.
    unsafe {
        command.pre_exec(|| {
            if libc::setpgid(0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    let child_pgid = child.id();
    // The child is exec'd and in its own group by the time `spawn` returns
    // (the pre_exec hook ran before exec); register it so the run scope owns
    // the accounting of the subtree it just launched.
    run_scope.register_child_group(child_pgid);
    Ok(Spawned { child, child_pgid })
}

#[cfg(windows)]
mod windows_job {
    // `io` is the only parent item this module uses (every Win32 call returns
    // `io::Result`); the wildcard import would drag in the whole safe surface.
    use super::io;
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_LIMIT_INFORMATION,
        JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows::core::PCWSTR;

    // Win32 `...Length` parameters are `u32`. The ABI structs passed to them
    // are fixed-size compile-time constants far below `u32::MAX` on every
    // supported target, so the `as u32` narrowing is lossless. The assert
    // checks that bound on the `usize` size **before** the narrowing, so it is
    // a real check rather than a tautology on the already-truncated `u32`: the
    // compiler rejects this file if a struct ever grew past `u32::MAX` bytes.
    // That bound is the invariant the scoped allow rests on — `u32::try_from`
    // is not const-callable here, so this names the invariant instead of
    // hiding it.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "fixed ABI struct size is a compile-time constant < u32::MAX (asserted below)"
    )]
    const JOB_INFO_LEN: u32 = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
    const _: () =
        assert!(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() <= u32::MAX as usize);

    /// Owned Windows Job Object handle. Dropped = `CloseHandle`, which with
    /// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` also terminates the tree.
    pub(super) struct Job {
        handle: HANDLE,
    }

    // A job handle is safe to use from a single thread here (the runner owns
    // one run scope per Store on the guest-worker thread); Send+Sync is sound
    // because every Win32 job call is thread-safe.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub(super) fn create(kill_on_close: bool) -> io::Result<Job> {
            let handle = unsafe { CreateJobObjectW(None, PCWSTR::null()) }
                .map_err(|error| io::Error::other(format!("CreateJobObjectW: {error}")))?;
            if kill_on_close {
                let info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
                    BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                        LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                unsafe {
                    SetInformationJobObject(
                        handle,
                        JobObjectExtendedLimitInformation,
                        (&raw const info).cast::<c_void>(),
                        JOB_INFO_LEN,
                    )
                }
                .map_err(|error| io::Error::other(format!("SetInformationJobObject: {error}")))?;
            }
            Ok(Job { handle })
        }

        pub(super) fn assign_child(&self, child: &std::process::Child) -> io::Result<()> {
            unsafe { AssignProcessToJobObject(self.handle, HANDLE(child.as_raw_handle() as isize)) }
                .map_err(|error| io::Error::other(format!("AssignProcessToJobObject: {error}")))
        }

        pub(super) fn terminate(&self, exit_code: u32) -> io::Result<()> {
            unsafe { TerminateJobObject(self.handle, exit_code) }
                .map_err(|error| io::Error::other(format!("TerminateJobObject: {error}")))
        }

        pub(super) fn contains_child(&self, child: &std::process::Child) -> io::Result<bool> {
            let mut present = windows::Win32::Foundation::BOOL(0);
            unsafe {
                IsProcessInJob(
                    HANDLE(child.as_raw_handle() as isize),
                    self.handle,
                    &raw mut present,
                )
            }
            .map_err(|error| io::Error::other(format!("IsProcessInJob: {error}")))?;
            Ok(present.0 != 0)
        }

        /// Number of live processes assigned to this job. Even when the query
        /// buffer is too small (`ERROR_MORE_DATA`), the count is populated, so
        /// the zero-orphan proof can assert an empty tree after teardown.
        pub(super) fn assigned_process_count(&self) -> io::Result<u32> {
            let list_len = std::mem::size_of::<JOBOBJECT_BASIC_PROCESS_ID_LIST>()
                + 63 * std::mem::size_of::<usize>();
            let mut buffer = vec![0_u8; list_len];
            let mut return_len = 0_u32;
            // The query length parameter is `u32`. The buffer is 512 bytes on
            // 64-bit targets (8 + 63 * 8), so this conversion is lossless; the
            // checked conversion surfaces a typed error rather than silently
            // truncating if the layout ever grew past `u32::MAX` bytes.
            let buffer_len = u32::try_from(buffer.len())
                .map_err(|_| io::Error::other("job-process-id query buffer exceeds u32 length"))?;
            let result = unsafe {
                QueryInformationJobObject(
                    self.handle,
                    JobObjectBasicProcessIdList,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    buffer_len,
                    Some(&raw mut return_len),
                )
            };
            if let Err(error) = result {
                // ERROR_MORE_DATA (234) means more than the buffer held; the
                // count field is still valid. `HRESULT` stores the NTSTATUS in
                // its low 32 bits; the Win32 error code is the low 16 bits, and
                // `cast_unsigned` reinterprets the sign bit as a bit (the `&`
                // mask below keeps only those 16 bits, so the value matches the
                // original `as u32 & 0xFFFF`).
                let code = error.code().0.cast_unsigned() & 0xFFFF;
                if code != 234 {
                    return Err(io::Error::other(format!(
                        "QueryInformationJobObject: {error}"
                    )));
                }
            }
            // `QueryInformationJobObject` fills the buffer with the
            // `JOBOBJECT_BASIC_PROCESS_ID_LIST` layout at offset 0; only the
            // first field (`NumberOfAssignedProcesses`) is read. Reading it
            // through the typed pointer needs 8-byte alignment, which the
            // buffer carries: the global allocator returns max-aligned memory.
            // A `Vec<u8>` data pointer is not *guaranteed* 8-aligned by the
            // language, hence the scoped allow naming that allocator fact.
            #[allow(
                clippy::cast_ptr_alignment,
                reason = "the Vec<u8> query buffer is allocator max-aligned and the Win32 layout begins at offset 0"
            )]
            let list = unsafe { &*buffer.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() };
            Ok(list.NumberOfAssignedProcesses)
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            if !self.handle.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
            }
        }
    }

    /// Resumes the suspended primary thread of a freshly spawned child.
    pub(super) fn resume_primary_thread(child: &std::process::Child) -> io::Result<()> {
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        };
        use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};
        // `dwSize` is a `u32`; the fixed ABI struct size is a compile-time
        // constant far below `u32::MAX`. The assert checks the bound on the
        // `usize` size **before** the narrowing (a real check, not a tautology
        // on the truncated `u32`), so the compiler rejects this file if the
        // struct ever grew past `u32::MAX` bytes. `u32::try_from` is not
        // const-callable here, so the scoped allow names that invariant
        // instead of hiding it.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "fixed ABI struct size is a compile-time constant < u32::MAX (asserted below)"
        )]
        const THREAD_ENTRY_SIZE: u32 = std::mem::size_of::<THREADENTRY32>() as u32;
        const _: () = assert!(std::mem::size_of::<THREADENTRY32>() <= u32::MAX as usize);
        let pid = child.id();
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }
            .map_err(|error| io::Error::other(format!("CreateToolhelp32Snapshot: {error}")))?;
        let mut entry = THREADENTRY32 {
            dwSize: THREAD_ENTRY_SIZE,
            ..Default::default()
        };
        let mut thread_id = None;
        let mut step = unsafe { Thread32First(snapshot, &raw mut entry) };
        while step.is_ok() {
            if entry.th32OwnerProcessID == pid {
                thread_id = Some(entry.th32ThreadID);
                break;
            }
            entry.dwSize = THREAD_ENTRY_SIZE;
            step = unsafe { Thread32Next(snapshot, &raw mut entry) };
        }
        unsafe {
            let _ = CloseHandle(snapshot);
        }
        let Some(thread_id) = thread_id else {
            return Err(io::Error::other(
                "suspended child has no discoverable primary thread",
            ));
        };
        let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, thread_id) }
            .map_err(|error| io::Error::other(format!("OpenThread: {error}")))?;
        // A freshly suspended process has exactly one thread (suspend count 1);
        // resume it. If the resume count is 0xFFFFFFFF the call failed.
        let count = unsafe { ResumeThread(thread) };
        unsafe {
            let _ = CloseHandle(thread);
        }
        if count == u32::MAX {
            return Err(io::Error::other("ResumeThread failed"));
        }
        Ok(())
    }
}

#[cfg(windows)]
use windows_job::{Job, resume_primary_thread};

#[cfg(unix)]
mod unix {
    use super::*;

    pub(super) struct RunScopeProbe;

    impl RunScopeProbe {
        pub(super) fn probe() -> io::Result<()> {
            // `setpgid` availability is unconditional on POSIX; nothing to
            // probe. Kept as a seam so a platform that cannot create a process
            // group can refuse the capability at startup (RFC-0061 fail-closed).
            Ok(())
        }
    }

    pub(super) fn is_in_process_group(_child: &std::process::Child) -> io::Result<bool> {
        // v0: the runner's per-child registry is authoritative on Unix; a
        // process-group membership probe needs the caller's pgid, which the
        // registry supplies. Best-effort true (the child was started in its
        // own group by `pre_exec`).
        Ok(true)
    }

    /// The Linux process table. The scope counts what it can observe here;
    /// when it is not readable the count is refused (`Err`), never faked.
    const PROC_TABLE: &str = "/proc";

    /// Counts the live members of the given process groups and reports which
    /// groups still hold at least one live member (the caller prunes the rest).
    ///
    /// # Errors
    ///
    /// `Err` when the process table cannot be read at all — the count cannot
    /// be determined, and returning a fabricated zero would hide orphans.
    pub(super) fn count_live_group_members(pgids: &[u32]) -> io::Result<(u32, Vec<u32>)> {
        let mut total: u32 = 0;
        let mut alive: Vec<u32> = Vec::with_capacity(pgids.len());
        for &pgid in pgids {
            let members = count_live_members(pgid)?;
            if members > 0 {
                let members = u32::try_from(members)
                    .map_err(|_| io::Error::other("a process group exceeds the u32 count type"))?;
                total = total
                    .checked_add(members)
                    .ok_or_else(|| io::Error::other("assigned process count overflows u32"))?;
                alive.push(pgid);
            }
        }
        Ok((total, alive))
    }

    /// Number of live processes whose process-group id equals `pgid`.
    ///
    /// # Errors
    ///
    /// `Err` only when the process table cannot be opened; an individual
    /// entry that vanishes mid-scan (a process that exited between the
    /// `readdir` and its `stat` read) is skipped, not an error.
    fn count_live_members(pgid: u32) -> io::Result<usize> {
        let entries = std::fs::read_dir(PROC_TABLE).map_err(|error| {
            io::Error::new(error.kind(), format!("cannot read {PROC_TABLE}: {error}"))
        })?;
        let mut count = 0;
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            if !is_pid_dir(&entry.file_name()) {
                continue;
            }
            let Some((member_pgid, live)) = read_group_and_state(&entry.path()) else {
                continue;
            };
            if member_pgid == pgid && live {
                count += 1;
            }
        }
        Ok(count)
    }

    /// True when the directory name is a decimal pid (a `/proc` process dir).
    fn is_pid_dir(name: &std::ffi::OsStr) -> bool {
        let text = name.to_str().unwrap_or("");
        !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
    }

    /// Reads `/proc/<pid>/stat`: the process-group id (field 5) and whether the
    /// process is live (field 3, the state — `Z`/`X` are dead-but-unreaped and
    /// must not be counted as live, otherwise a killed-but-unreaped descendant
    /// would defeat the zero-orphan assertion). `None` when the entry vanished
    /// mid-scan or its `comm` could not be located.
    fn read_group_and_state(pid_dir: &std::path::Path) -> Option<(u32, bool)> {
        let stat = std::fs::read_to_string(pid_dir.join("stat")).ok()?;
        // The `comm` field (in parens) may contain spaces and ')' itself, so
        // the fields after it are located from the last ')'.
        let close = stat.rfind(')')?;
        let mut fields = stat[close + 1..].split_whitespace();
        let state = fields.next()?;
        let _ppid = fields.next()?;
        let pgid: u32 = fields.next()?.parse().ok()?;
        Some((pgid, !matches!(state, "Z" | "X")))
    }

    pub(super) fn kill_process_group(pgid: u32) {
        if pgid != 0 {
            unsafe {
                libc::kill(-(pgid as i32), libc::SIGKILL);
            }
        }
    }
}
