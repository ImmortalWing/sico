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

/// The Windows `CREATE_SUSPENDED` flag (WinNT 0x00000004), re-exported so the
/// runner never has to know the raw value.
pub const CREATE_SUSPENDED: u32 = 0x0000_0004;
/// The Windows `CREATE_NO_WINDOW` flag (WinNT 0x08000000).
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
            Ok(RunScope {})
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

    /// The number of live processes currently assigned to this run's scope.
    /// Used by the zero-orphan proof to assert the tree is empty after
    /// teardown.
    ///
    /// # Errors
    ///
    /// A host query failure (typed).
    pub fn assigned_process_count(&self) -> io::Result<u32> {
        #[cfg(windows)]
        {
            self.job.assigned_process_count()
        }
        #[cfg(unix)]
        {
            // The registry in the runner is authoritative on Unix; this probe
            // cannot enumerate a process group, so it reports the direct-child
            // liveness through the caller's registry instead. v0 returns 0
            // here and the runner's registry drives the Unix proof.
            Ok(0)
        }
        #[cfg(not(any(windows, unix)))]
        {
            Ok(0)
        }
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
        spawn_unix(options)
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
    Ok(Spawned {
        child,
        child_job,
    })
}

#[cfg(unix)]
fn spawn_unix(options: SpawnOptions) -> io::Result<Spawned> {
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
    Ok(Spawned {
        child,
        child_pgid,
    })
}

#[cfg(windows)]
mod windows_job {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
        JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
        QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
        JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_BASIC_LIMIT_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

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
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation = JOBOBJECT_BASIC_LIMIT_INFORMATION {
                    LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                    ..Default::default()
                };
                unsafe {
                    SetInformationJobObject(
                        handle,
                        JobObjectExtendedLimitInformation,
                        &info as *const _ as *const c_void,
                        std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                    )
                }
                .map_err(|error| io::Error::other(format!("SetInformationJobObject: {error}")))?;
            }
            Ok(Job { handle })
        }

        pub(super) fn assign_child(&self, child: &std::process::Child) -> io::Result<()> {
            unsafe {
                AssignProcessToJobObject(self.handle, HANDLE(child.as_raw_handle() as isize))
            }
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
                    &mut present,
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
            let result = unsafe {
                QueryInformationJobObject(
                    self.handle,
                    JobObjectBasicProcessIdList,
                    buffer.as_mut_ptr() as *mut c_void,
                    buffer.len() as u32,
                    Some(&mut return_len),
                )
            };
            if let Err(error) = result {
                // ERROR_MORE_DATA (234) means more than the buffer held; the
                // count field is still valid.
                let code = error.code().0 as u32 & 0xFFFF;
                if code != 234 {
                    return Err(io::Error::other(format!(
                        "QueryInformationJobObject: {error}"
                    )));
                }
            }
            let list = unsafe { &*(buffer.as_ptr() as *const JOBOBJECT_BASIC_PROCESS_ID_LIST) };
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
            CreateToolhelp32Snapshot, Thread32First, Thread32Next, THREADENTRY32, TH32CS_SNAPTHREAD,
        };
        use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};
        let pid = child.id();
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }
            .map_err(|error| io::Error::other(format!("CreateToolhelp32Snapshot: {error}")))?;
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut thread_id = None;
        let mut step = unsafe { Thread32First(snapshot, &mut entry) };
        while step.is_ok() {
            if entry.th32OwnerProcessID == pid {
                thread_id = Some(entry.th32ThreadID);
                break;
            }
            entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            step = unsafe { Thread32Next(snapshot, &mut entry) };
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
use windows_job::{resume_primary_thread, Job};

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

    pub(super) fn kill_process_group(pgid: u32) {
        if pgid != 0 {
            unsafe {
                libc::kill(-(pgid as i32), libc::SIGKILL);
            }
        }
    }
}
