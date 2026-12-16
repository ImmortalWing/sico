//! Unix containment fixture helper (M28 gate 3 residual proof, STEP-0738).
//!
//! Spawned only by `unix-containment-driver` (never reachable from Sico
//! source, not part of any grant). Modes:
//!
//! - `--sleep-ms <ms>`: sleep then exit; with `--print-pgid`, print
//!   `pgid=<n>` first (the process-group probe target).
//! - `--in-group-grandchild <ms> [--print-pgid]`: spawn a grandchild
//!   (`<self> --sleep-ms <ms>`) with a plain `Command` so it **stays in this
//!   process's process group**, then exit without waiting. The grandchild
//!   inherits this process's stdout/stderr/stdin handles, so a captured `run`
//!   sees the parent exit while the grandchild still holds the pipe — the
//!   capture-finish / stdin-join repro. `kill(-child-pgid)` must reach it.
//! - `--setsid-grandchild <ms> [--print-pgid]`: same, but the grandchild
//!   calls `setsid()` in a `pre_exec` hook so it **leaves the process group**
//!   (the RFC-0061-declared daemonization escape). `kill(-child-pgid)` cannot
//!   reach it; whether the joins stay bounded is what is under proof.
//! - `--in-group-grandchild-wait <ms>` / `--setsid-grandchild-wait <ms>`:
//!   as above, but this process **waits** for the grandchild, so it is still
//!   live when the caller drops the `Spawned` — the `Drop for Spawned`
//!   backstop probe (a dropped-but-unreaped child must be torn down).
//!
//! No shell anywhere: no `sh -c`, no `setsid` CLI dependency. The escape uses
//! the `libc::setsid` syscall in the grandchild's `pre_exec`.

use std::os::unix::process::CommandExt;
use std::process::Command;

fn sleep_ms(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

fn print_pgid() {
    let pgid = unsafe { libc::getpgrp() };
    println!("pgid={pgid}");
}

fn arg(args: &[String], index: usize) -> u64 {
    args.get(index).and_then(|text| text.parse().ok()).unwrap_or(0)
}

fn wants_print_pgid(args: &[String]) -> bool {
    args.iter().any(|argument| argument == "--print-pgid")
}

/// Spawns `<self> --sleep-ms <ms>` and returns once it is running. With
/// `wait` the helper stays alive until the grandchild dies; without it the
/// helper exits and the grandchild survives (the pipe-holding repro).
fn spawn_grandchild(ms: u64, escape: bool, wait: bool, print_pgid: bool) {
    let Ok(exe) = std::env::current_exe() else {
        std::process::exit(3);
    };
    let mut command = Command::new(&exe);
    command.arg("--sleep-ms").arg(ms.to_string());
    if print_pgid {
        command.arg("--print-pgid");
    }
    if escape {
        // RFC-0061 §Containment: a descendant that daemonizes (`setsid`) out
        // of the child's process group escapes `kill(-child-pgid)`. This is
        // the exact arrangement under proof: the grandchild leaves the group
        // but keeps this process's stdio handles.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => std::process::exit(3),
    };
    if wait {
        // Stay live until the grandchild dies, so a dropped `Spawned` must
        // tear the tree down for this process to exit.
        let _ = child.wait();
    }
    // `wait = false`: no `wait`. The grandchild must survive this process's
    // exit and keep the inherited pipes open (the capture-finish /
    // stdin-join boundedness repro).
    std::process::exit(0);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("");
    match mode {
        "--sleep-ms" => {
            if wants_print_pgid(&args) {
                print_pgid();
            }
            sleep_ms(arg(&args, 1));
        }
        "--in-group-grandchild" => {
            spawn_grandchild(arg(&args, 1), false, false, wants_print_pgid(&args))
        }
        "--setsid-grandchild" => {
            spawn_grandchild(arg(&args, 1), true, false, wants_print_pgid(&args))
        }
        "--in-group-grandchild-wait" => {
            spawn_grandchild(arg(&args, 1), false, true, wants_print_pgid(&args))
        }
        "--setsid-grandchild-wait" => {
            spawn_grandchild(arg(&args, 1), true, true, wants_print_pgid(&args))
        }
        _ => {
            eprintln!("unix_setsid_helper: unknown mode");
            std::process::exit(2);
        }
    }
}
