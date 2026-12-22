//! `process_helper`: the M28 lifecycle fixture (RFC-0061 Validation item 1).
//!
//! A real child process for the containment corpus. It is spawned only by
//! tests — it is never reachable from Sico source and is not part of any
//! grant — and exists because the zero-orphan, timeout and cancellation
//! proofs need a child that actually has a lifecycle: it can sleep, exit with
//! a code, emit a bounded amount of stdout/stderr, echo its stdin, print one
//! environment value, print its cwd, or spawn a grandchild that stays in its
//! own job.
//!
//! The `--grandchild` mode is the one RFC-0061 §Validation item 1 calls for
//! ("a fixture helper that spawns a grandchild"): the grandchild is spawned
//! with a plain `std::process::Command`, so it inherits this child's job on
//! Windows and its process group on Unix. That is exactly the arrangement
//! ADR-0021 D5 must reach: the parent's per-child nested job (or process
//! group) carries the grandchild, so `terminate_tree` kills both.
//!
//! There is deliberately no shell anywhere in this fixture: no `cmd /c`, no
//! `powershell -Command`, no `sh -c`. The modes are argument-dispatched in
//! this binary, which is itself the literal-argv proof target.

use std::io::{Read as _, Write as _};

fn arg(args: &[String], index: usize) -> String {
    args.get(index).cloned().unwrap_or_default()
}

fn parse_u64(text: &str) -> u64 {
    text.parse().unwrap_or(0)
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

fn print_argv_byte_exact(args: &[String]) {
    let mut out = std::io::stdout().lock();
    for (index, argument) in args.iter().enumerate() {
        let _ = write!(out, "{index}:{}:", argument.len());
        let _ = out.write_all(argument.as_bytes());
        let _ = out.write_all(b"\n");
    }
    let _ = out.flush();
}

fn emit(bytes: u64, err: bool) {
    let mut sink: Box<dyn std::io::Write> = if err {
        Box::new(std::io::stderr().lock())
    } else {
        Box::new(std::io::stdout().lock())
    };
    let chunk = [b'x'; 4096];
    let mut remaining = bytes;
    while remaining > 0 {
        // `chunk` is a fixed 4096-byte array, so `take` is at most 4096 and
        // always fits a `usize` even on 32-bit targets — the narrowing is
        // lossless for every value this loop can produce.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "take is bounded by the 4096-byte chunk, so it always fits a usize"
        )]
        let take = remaining.min(chunk.len() as u64) as usize;
        let _ = sink.write_all(&chunk[..take]);
        remaining -= take as u64;
    }
    let _ = sink.flush();
}

fn echo_stdin() {
    let mut bytes = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut bytes);
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(&bytes);
    let _ = out.flush();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = arg(&args, 0);
    match mode.as_str() {
        "--argv" => print_argv_byte_exact(&args[1..]),
        "--sleep-ms" => sleep_ms(parse_u64(&arg(&args, 1))),
        "--exit" => {
            // `process::exit` takes an `i32`; the fixture is only ever invoked
            // with small in-range exit codes, and for an out-of-range arg the
            // wrap is the long-standing contract (never exercised by any test).
            #[allow(
                clippy::cast_possible_truncation,
                reason = "exit codes used by the corpus are small i32 values; the wrap for out-of-range args is the legacy contract"
            )]
            let code = parse_u64(&arg(&args, 1)) as i32;
            std::process::exit(code)
        }
        "--grandchild" => spawn_grandchild(parse_u64(&arg(&args, 1))),
        "--stdout" => emit(parse_u64(&arg(&args, 1)), false),
        "--stderr" => emit(parse_u64(&arg(&args, 1)), true),
        "--stdout-then-stdin" => {
            // Writes `N` bytes to stdout FIRST, then echoes stdin to EOF: a
            // child that writes stdout before reading stdin is the P1-1A
            // deadlock repro (a >4 KiB stdin fills the ~4 KiB pipe).
            emit(parse_u64(&arg(&args, 1)), false);
            echo_stdin();
        }
        "--grandchild-detach" => spawn_detached_grandchild(parse_u64(&arg(&args, 1))),
        "--echo-stdin" => echo_stdin(),
        "--env" => {
            let key = arg(&args, 1);
            let value = std::env::var(&key).unwrap_or_else(|_| "ABSENT".to_owned());
            println!("{value}");
        }
        "--cwd" => println!(
            "{}",
            std::env::current_dir()
                .map_or_else(|_| "ABSENT".to_owned(), |path| path.display().to_string(),)
        ),
        _ => {
            eprintln!("process_helper: unknown mode");
            std::process::exit(2);
        }
    }
}

/// Spawns a grandchild (`<self> --sleep-ms <ms>`) with a plain `Command` so it
/// stays in this process's job / process group, then waits for it. Killing the
/// parent's subtree terminates both, which is the zero-orphan assertion
/// target.
fn spawn_grandchild(grandchild_ms: u64) {
    let Ok(exe) = std::env::current_exe() else {
        std::process::exit(3);
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--sleep-ms")
        .arg(grandchild_ms.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(sico_process_provider::CREATE_NO_WINDOW);
    }
    let Ok(mut child) = cmd.spawn() else {
        std::process::exit(3);
    };
    let _ = child.wait();
}

/// Spawns a grandchild (`<self> --sleep-ms <ms>`) with a plain `Command` so it
/// stays in this process's job / process group, then exits **without** waiting.
/// The grandchild inherits this process's stdout handle, so a captured `run`
/// sees the parent exit while the grandchild still holds the write end — the
/// P1-1B capture-finish deadlock repro. Its own `terminate_tree` must close the
/// pipe.
fn spawn_detached_grandchild(grandchild_ms: u64) {
    let Ok(exe) = std::env::current_exe() else {
        std::process::exit(3);
    };
    if std::process::Command::new(exe)
        .arg("--sleep-ms")
        .arg(grandchild_ms.to_string())
        .stdin(std::process::Stdio::null())
        .spawn()
        .is_err()
    {
        std::process::exit(3);
    }
}
