//! Unix containment residual driver (M28 gate 3 residual proof, STEP-0738).
//!
//! Drives the real `cfg(unix)` containment path — `sico_process_provider::
//! spawn` with its `setpgid(0,0)` `pre_exec`, `Spawned::terminate_tree`
//! (`kill(-child-pgid)`), the `Drop for Spawned` backstop, and the inherited
//! pipe semantics the runner's capture-finish and stdin joins rely on —
//! against `unix_setsid_helper` on a real Linux host. It answers the
//! step-0730 §9.1/§9.2/§9.6(d) residual:
//!
//!   1. Does `kill(-child-pgid)` actually reach a descendant that **stayed**
//!      in the group (zero-orphan tree teardown, proven by a `/proc`
//!      liveness probe)?
//!   2. When a descendant **leaves** the group (`setsid`) — the RFC-0061
//!      escape — do the two joins the runner relies on stay bounded?
//!        a. the stdin write + join (`run_capture` joins the stdin writer
//!           after the tree teardown, with no deadline);
//!        b. the captured read (EOF only when every inherited write handle
//!           closes).
//!   3. Does `Drop for Spawned` (the Unix run-level backstop) tear the tree
//!      down when the child is still live?
//!
//! Each phase runs under a wall-clock watchdog; the verdict is `bounded` vs
//! `HANG`.
//!
//! Scope note: this harness deliberately stops at the **provider** level
//! because `sico-runner` does not currently compile on Linux
//! (`process_host.rs:585` uses `ExitStatusExt::signal` without the trait in
//! scope in the `cfg(unix)` branch), so the runner-level
//! `run_captured_for_corpus` path cannot be driven here. The provider level is
//! the mechanism the runner wraps; the runner-level consequence (an unbounded
//! `join.join()` / a never-EOF captured read when an escaped descendant holds
//! the pipes) is reasoned in the evidence file.

use std::collections::HashSet;
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use sico_process_provider::{RunScope, SpawnOptions, Spawned, spawn};

/// The watchdog: if an IO phase has not completed by then, it is a hang.
const WATCHDOG: Duration = Duration::from_secs(8);
/// 256 KiB, above the Linux pipe buffer (~64 KiB): the stdin writer blocks,
/// so the stdin join is genuinely exposed to a descendant holding the read end.
const STDIN: &[u8] = &[b'x'; 256 * 1024];

fn helper_bin() -> PathBuf {
    let exe = std::env::current_exe().expect("driver exe path");
    exe.parent()
        .expect("driver exe directory")
        .join("unix_setsid_helper")
}

fn options(
    argv: Vec<String>,
    stdin: Stdio,
    stdout: Stdio,
    stderr: Stdio,
) -> SpawnOptions {
    SpawnOptions {
        program: helper_bin(),
        argv,
        cwd: None,
        env: Vec::new(),
        stdin,
        stdout,
        stderr,
        hidden_window: true,
    }
}

/// Spawns the helper through the real provider path (the `setpgid(0,0)`
/// `pre_exec`), with the given pipes. The child leads its own process group.
fn spawn_child(scope: &RunScope, argv: Vec<String>, stdin: Stdio, stdout: Stdio) -> Spawned {
    spawn(options(argv, stdin, stdout, Stdio::null()), scope).expect("provider spawn")
}

/// Runs one closure under a wall-clock watchdog, reporting `bounded` (with the
/// elapsed ms) or `HANG`.
fn bounded_or_hang<F, T>(tag: &str, phase: &str, f: F)
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let start = Instant::now();
        let value = f();
        let _ = tx.send((start.elapsed(), value));
    });
    match rx.recv_timeout(WATCHDOG) {
        Ok((elapsed, _value)) => println!("[{tag}] {phase}: bounded ({}ms)", elapsed.as_millis()),
        Err(_) => println!("[{tag}] {phase}: HANG (> {}ms)", WATCHDOG.as_millis()),
    }
}

// ---------------------------------------------------------------------------
// OS-level setup probe: does the pgid arrangement actually hold?
// ---------------------------------------------------------------------------

/// Spawns the helper with `--sleep-ms 50 --print-pgid` through the provider,
/// reads its `pgid=<n>` line. Returns (child_pid, child_pgid).
fn child_pgid_probe() -> Option<(u32, u32)> {
    let scope = RunScope::create().expect("run scope");
    let mut spawned = spawn_child(
        &scope,
        vec!["--sleep-ms".to_owned(), "50".to_owned(), "--print-pgid".to_owned()],
        Stdio::null(),
        Stdio::piped(),
    );
    let pid = spawned.child.id();
    let mut stdout = spawned.child.stdout.take().expect("stdout pipe");
    let mut text = String::new();
    let _ = stdout.read_to_string(&mut text);
    let _ = spawned.child.wait();
    let pgid = text
        .lines()
        .find_map(|line| line.strip_prefix("pgid=").and_then(|v| v.parse().ok()));
    pgid.map(|value| (pid, value))
}

/// Spawns the helper with `<mode> 300 --print-pgid` through the provider,
/// reads the **grandchild's** `pgid=<n>` line. Returns (child_pid,
/// grandchild_pgid).
fn grandchild_pgid_probe(mode: &str) -> Option<(u32, u32)> {
    let scope = RunScope::create().expect("run scope");
    let mut spawned = spawn_child(
        &scope,
        vec![mode.to_owned(), "300".to_owned(), "--print-pgid".to_owned()],
        Stdio::null(),
        Stdio::piped(),
    );
    let pid = spawned.child.id();
    let mut stdout = spawned.child.stdout.take().expect("stdout pipe");
    let mut text = String::new();
    let _ = stdout.read_to_string(&mut text);
    let _ = spawned.child.wait();
    let pgid = text
        .lines()
        .find_map(|line| line.strip_prefix("pgid=").and_then(|v| v.parse().ok()));
    pgid.map(|value| (pid, value))
}

fn probe() {
    if let Some((pid, pgid)) = child_pgid_probe() {
        println!("[probe] child_pid={pid} child_pgid={pgid} setpgid(0,0)={}", pid == pgid);
    } else {
        println!("[probe] child_pgid: UNREADABLE");
    }
    if let Some((pid, pgid)) = grandchild_pgid_probe("--in-group-grandchild") {
        println!("[probe] in-group grandchild_pgid={pgid} shares_child_group={}", pid == pgid);
    } else {
        println!("[probe] in-group grandchild_pgid: UNREADABLE");
    }
    if let Some((pid, pgid)) = grandchild_pgid_probe("--setsid-grandchild") {
        println!("[probe] setsid grandchild_pgid={pgid} escaped_group={}", pid != pgid);
    } else {
        println!("[probe] setsid grandchild_pgid: UNREADABLE");
    }
}

// ---------------------------------------------------------------------------
// The four residual phases.
// ---------------------------------------------------------------------------

/// Phase A (residual §9.1(a) + tree teardown): does `kill(-child-pgid)`
/// reach a descendant that stayed in the group? Verified by `/proc`.
fn phase_tree_teardown_in_group(tag: &str) {
    let scope = RunScope::create().expect("run scope");
    let leak = LeakTracker::new();
    let mut spawned = spawn_child(
        &scope,
        vec!["--in-group-grandchild".to_owned(), "30000".to_owned()],
        Stdio::null(),
        Stdio::null(),
    );
    let child_pid = spawned.child.id();
    let _ = spawned.child.wait();
    spawned.terminate_tree();
    let _ = spawned.child.wait();
    let survivor = process_surviving(&spawned.child);
    let alive = process_alive(child_pid);
    println!(
        "[{tag}] child_pid={child_pid} child_pgid={child_pid} child_alive_after_teardown={alive} descendant_survivor={survivor:?}",
        // (the survivor set is reported by the phase-scan below)
    );
    tail_report(tag, Duration::from_millis(1500), &leak);
}

/// Phase B (residual §9.6(d) stdin-join): a descendant that inherited the
/// child's stdin read end and never reads it. `terminate_tree` must close the
/// read end (in-group) for the 256 KiB write to unblock; an escaped
/// descendant keeps it open and the join hangs.
fn phase_stdin_join(tag: &str, mode: &str) {
    let scope = RunScope::create().expect("run scope");
    let leak = LeakTracker::new();
    let mut spawned = spawn_child(
        &scope,
        vec![mode.to_owned(), "30000".to_owned()],
        Stdio::piped(),
        Stdio::null(),
    );
    // The write handle must be taken out *before* `wait()`: `Child::wait` drops
    // any nonblocking stdio it still owns, so a post-`wait` `take()` is `None`.
    let mut stdin = spawned.child.stdin.take().expect("stdin write end");
    let _ = spawned.child.wait();
    spawned.terminate_tree();
    bounded_or_hang(tag, "stdin-join 256KiB write", move || {
        let _ = stdin.write_all(STDIN);
    });
    let _ = spawned.child.wait();
    tail_report(tag, Duration::from_millis(1500), &leak);
}

/// Phase C (residual §9.6(d) capture-finish): a descendant that inherited the
/// child's stdout write end. `terminate_tree` must close it (in-group) for
/// the captured read to reach EOF; an escaped descendant keeps it open and
/// the read never EOFs.
fn phase_capture_finish(tag: &str, mode: &str) {
    let scope = RunScope::create().expect("run scope");
    let leak = LeakTracker::new();
    let mut spawned = spawn_child(
        &scope,
        vec![mode.to_owned(), "30000".to_owned()],
        Stdio::null(),
        Stdio::piped(),
    );
    // Take the read end out before `wait()` for the same reason as the stdin
    // phase: `Child::wait` drops the stdio it still owns.
    let mut stdout = spawned.child.stdout.take().expect("stdout read end");
    let _ = spawned.child.wait();
    spawned.terminate_tree();
    bounded_or_hang(tag, "capture read to EOF", move || {
        let mut sink = Vec::new();
        let _ = stdout.read_to_end(&mut sink);
        sink.len()
    });
    let _ = spawned.child.wait();
    tail_report(tag, Duration::from_millis(1500), &leak);
}

/// Phase D (residual §9.2 Drop backstop): a dropped-but-unreaped child must
/// be torn down by `Drop for Spawned` → `terminate_tree`.
fn phase_drop_backstop(tag: &str, mode: &str) {
    let scope = RunScope::create().expect("run scope");
    let leak = LeakTracker::new();
    let child_pid = {
        let spawned = spawn_child(
            &scope,
            vec![mode.to_owned(), "30000".to_owned()],
            Stdio::null(),
            Stdio::null(),
        );
        let pid = spawned.child.id();
        // Let the child run far enough to fork its grandchild *before* the
        // Drop fires, so the backstop is tested against a descendant that is
        // already live (a too-fast Drop would kill the child pre-fork and the
        // phase would only prove teardown of an empty tree).
        std::thread::sleep(Duration::from_millis(400));
        // Drop the `Spawned` WITHOUT reaping: the Drop backstop must tear the
        // tree down (in-group) so the child's `wait()` returns and it exits.
        drop(spawned);
        pid
    };
    let deadline = Instant::now() + WATCHDOG;
    let mut exited = false;
    while Instant::now() < deadline {
        if !process_alive(child_pid) {
            exited = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("[{tag}] child_pid={child_pid} exited_within_watchdog={exited}");
    tail_report(tag, Duration::from_millis(1500), &leak);
    let _ = scope.teardown();
}

/// A descendant still alive after teardown, found by `/proc` (comm is
/// truncated to 15 bytes, so match the truncated prefix). Reports pid +
/// state + pgid. Zombies are not survivors: a `Z`/`X` entry still has a
/// `/proc/<pid>` directory but has exited.
fn process_surviving(_child: &std::process::Child) -> Vec<String> {
    live_helper_processes()
}

/// Reads the kernel process state from `/proc/<pid>/stat` (field 3), i.e.
/// the first character after the parenthesized `comm` (which may itself
/// contain spaces and `)`).
fn proc_state(pid: u32) -> Option<char> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = stat.rfind(')')?;
    Some(stat[close + 1..].trim_start().chars().next()?)
}

/// True when `/proc/<pid>` is a live process. A zombie (`Z`) or dead (`X`)
/// entry still has a `/proc/<pid>` directory, so liveness is judged from the
/// state field rather than the entry's existence.
fn process_alive(pid: u32) -> bool {
    match proc_state(pid) {
        Some('Z') | Some('X') => false,
        Some(_) => true,
        None => false,
    }
}

/// `(pid, state, pgid)` for every `unix_setsid_helper` entry in `/proc`.
fn helper_entries() -> Vec<(u32, char, i32)> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return found;
    };
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
        if comm.trim().starts_with("unix_setsid_h") {
            let state = proc_state(pid).unwrap_or('?');
            let pgid = unsafe { libc::getpgid(pid as i32) };
            found.push((pid, state, pgid));
        }
    }
    found
}

fn format_entries(entries: &[(u32, char, i32)]) -> Vec<String> {
    entries
        .iter()
        .map(|(pid, state, pgid)| format!("pid={pid} state={state} pgid={pgid}"))
        .collect()
}

/// Live (non-zombie) `unix_setsid_helper` processes.
fn live_helper_processes() -> Vec<String> {
    format_entries(&helper_entries().into_iter().filter(|(_, s, _)| *s != 'Z' && *s != 'X').collect::<Vec<_>>())
}

/// Zombie `unix_setsid_helper` entries (exited but unreaped).
fn zombie_helper_processes() -> Vec<String> {
    format_entries(&helper_entries().into_iter().filter(|(_, s, _)| *s == 'Z' || *s == 'X').collect::<Vec<_>>())
}

/// Snapshots the `unix_setsid_helper` pid set at a phase's entry. A leaked
/// escaped descendant outlives the phase that created it and stays visible
/// to later phases, so the end-of-phase report must diff against this baseline
/// to attribute a survivor to the phase that spawned it.
struct LeakTracker {
    seen: HashSet<u32>,
}

impl LeakTracker {
    fn new() -> Self {
        let seen = helper_entries()
            .into_iter()
            .map(|(pid, _, _)| pid)
            .collect();
        LeakTracker { seen }
    }

    /// Live entries that did not exist when this phase started.
    fn new_live_survivors(&self) -> Vec<String> {
        let fresh = helper_entries()
            .into_iter()
            .filter(|(pid, state, _)| {
                *state != 'Z' && *state != 'X' && !self.seen.contains(pid)
            })
            .collect::<Vec<_>>();
        format_entries(&fresh)
    }

    /// Zombie entries created since this phase started (exited, not yet reaped).
    fn new_zombies(&self) -> Vec<String> {
        let fresh = helper_entries()
            .into_iter()
            .filter(|(pid, state, _)| {
                (*state == 'Z' || *state == 'X') && !self.seen.contains(pid)
            })
            .collect::<Vec<_>>();
        format_entries(&fresh)
    }
}

/// End-of-phase attribution: let a short-lived process finish, then report
/// what this phase alone left behind (live escapes vs reaped-exited zombies).
fn tail_report(tag: &str, settle: Duration, leak: &LeakTracker) {
    std::thread::sleep(settle);
    println!(
        "[{tag}] phase-scan live_escaped={:?} exited_unreaped={:?}",
        leak.new_live_survivors(),
        leak.new_zombies()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|argument| argument == "--probe") {
        probe();
        return;
    }
    // Isolated single-phase runs: each executes in its own process, so the
    // leak baseline is exactly the pre-existing container state and the
    // phase-scan attributes survivors unambiguously. The full run (no
    // argument) sequences all phases as one experiment.
    if let Some(phase) = args
        .iter()
        .find_map(|argument| argument.strip_prefix("--phase="))
    {
        run_phase(phase);
        return;
    }
    println!("=== pgid / tree-teardown (residual §9.1(a)) ===");
    phase_tree_teardown_in_group("in-group-tree-teardown");
    println!("=== stdin-join boundedness (residual §9.6(d)) ===");
    phase_stdin_join("in-group", "--in-group-grandchild");
    phase_stdin_join("setsid-escape", "--setsid-grandchild");
    println!("=== capture-finish boundedness (residual §9.6(d)) ===");
    phase_capture_finish("in-group", "--in-group-grandchild");
    phase_capture_finish("setsid-escape", "--setsid-grandchild");
    println!("=== Drop for Spawned backstop (residual §9.2) ===");
    phase_drop_backstop("in-group", "--in-group-grandchild-wait");
    phase_drop_backstop("setsid-escape", "--setsid-grandchild-wait");
    let leaked = live_helper_processes();
    let zombies = zombie_helper_processes();
    println!(
        "[leak] live surviving unix_setsid_helper processes: {}",
        if leaked.is_empty() { "none".to_owned() } else { leaked.join(", ") }
    );
    println!(
        "[leak] zombie (exited, unreaped) unix_setsid_helper entries: {}",
        if zombies.is_empty() { "none".to_owned() } else { zombies.join(", ") }
    );
}

/// Runs one phase in isolation (its own process), so the leak baseline is the
/// pre-existing container state and the phase-scan attributes every survivor to
/// that phase.
fn run_phase(phase: &str) {
    match phase {
        "tree" => phase_tree_teardown_in_group(phase),
        "stdin-in-group" => phase_stdin_join(phase, "--in-group-grandchild"),
        "stdin-setsid" => phase_stdin_join(phase, "--setsid-grandchild"),
        "capture-in-group" => phase_capture_finish(phase, "--in-group-grandchild"),
        "capture-setsid" => phase_capture_finish(phase, "--setsid-grandchild"),
        "drop-in-group" => phase_drop_backstop(phase, "--in-group-grandchild-wait"),
        "drop-setsid" => phase_drop_backstop(phase, "--setsid-grandchild-wait"),
        other => {
            eprintln!("unix-containment-driver: unknown --phase={other}");
            std::process::exit(2);
        }
    }
}
