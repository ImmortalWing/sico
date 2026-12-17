//! M28 gate 3 containment corpus: the native `sico-process-provider` surface
//! (RFC-0061 §Validation item 1 & 2). The Job Object (Windows) / process-group
//! (Unix) primitives are the platform-unsafe home; this corpus proves, on the
//! real host, that:
//!
//! - a spawned child is contained in its per-child scope and the run scope;
//! - `terminate_tree` kills the child AND a grandchild it spawned (the nested
//!   job / `kill(-pgid)` reaches the subtree) with **zero orphans**;
//! - dropping the run scope terminates the whole tree (the Windows run-level
//!   backstop, `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`);
//! - argv is literal bytes: shell metacharacters reach the `argv_probe`
//!   fixture verbatim as one argument (no shell is consulted anywhere).
//!
//! The runner-level typed refusal corpus (the `process-error` codes) is
//! `runner/sico-runner/tests/process_corpus.rs`; this file is the native
//! containment half.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sico_process_provider::{RunScope, SpawnOptions, spawn};

fn fixture_bin(name: &str) -> PathBuf {
    // `cargo test -p sico-process-provider` builds this crate's bins, so the
    // fixture sits in the workspace `target/debug` next to the test exe. The
    // test exe can be several directories deep, so try the obvious spots.
    let exe = std::env::current_exe().expect("test exe path");
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut dir = exe.parent().map(Path::to_owned);
    for _ in 0..5 {
        if let Some(current) = &dir {
            candidates.push(current.join(name));
            dir = current.parent().map(Path::to_owned);
        }
    }
    // The manifest-relative workspace target is the other common location.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest.join("..").join("target").join("debug").join(name));
    candidates.push(
        manifest
            .join("..")
            .join("..")
            .join("target")
            .join("debug")
            .join(name),
    );
    for candidate in &candidates {
        if candidate.exists() {
            return candidate.clone();
        }
    }
    panic!(
        "fixture {name} not built; searched: {}",
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
}

fn helper() -> PathBuf {
    fixture_bin(if cfg!(windows) {
        "process_helper.exe"
    } else {
        "process_helper"
    })
}

fn argv_probe() -> PathBuf {
    fixture_bin(if cfg!(windows) {
        "argv_probe.exe"
    } else {
        "argv_probe"
    })
}

/// A child that stays alive for the given milliseconds (no stdout/stderr).
fn sleep_options(program: &Path, argv: Vec<String>) -> SpawnOptions {
    SpawnOptions {
        program: program.to_owned(),
        argv,
        cwd: None,
        env: Vec::new(),
        stdin: Stdio::null(),
        stdout: Stdio::null(),
        stderr: Stdio::null(),
        hidden_window: true,
    }
}

fn wait_for_scope_count(scope: &RunScope, want_at_least: u32) {
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        if let Ok(count) = scope.assigned_process_count()
            && count >= want_at_least
        {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "scope never reached {want_at_least} processes; count={:?}",
            scope.assigned_process_count()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Polls `assigned_process_count` until it reports `expected`, returning the
/// value it actually reported (printed by the caller as evidence).
///
/// Unlike `wait_for_scope_count`, this is an **equality** wait: it proves the
/// probe reports the tree's exact size rather than merely some non-zero value.
fn observed_count(scope: &RunScope, expected: u32) -> u32 {
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let last = scope.assigned_process_count().expect("count query");
        if last == expected {
            return last;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "scope never reported {expected} processes; last observed {last}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Proves `assigned_process_count` is not a constant: a one-process tree reports
/// a different value than a two-process tree, and each returns to 0 once its
/// tree is torn down.
///
/// The two values come from counting **live processes** in each group the scope
/// spawned — not from counting spawns. If the probe counted spawns instead of
/// processes, the grandchild tree below would report 1 (one `spawn` call) rather
/// than 2 (child + grandchild), and the equality assertion would fail.
#[test]
fn assigned_process_count_tracks_live_processes_not_a_constant() {
    // Tree 1: a single sleeping child.
    let one = {
        let scope = RunScope::create().expect("run scope creates");
        let mut spawned = spawn(
            sleep_options(&helper(), vec!["--sleep-ms".to_owned(), "60000".to_owned()]),
            &scope,
        )
        .expect("spawn one sleeping child");
        let count = observed_count(&scope, 1);
        println!("observed count, one-process tree = {count}");
        spawned.terminate_tree();
        let _ = spawned.child.wait();
        let zero = observed_count(&scope, 0);
        println!("observed count, one-process tree after teardown = {zero}");
        assert_eq!(zero, 0, "teardown returns the tree to zero");
        count
    };

    // Tree 2: a child plus the grandchild it spawns (two live processes in one
    // group). Each scope owns only its own groups, so the two trees do not add.
    let two = {
        let scope = RunScope::create().expect("run scope creates");
        let mut spawned = spawn(
            sleep_options(
                &helper(),
                vec!["--grandchild".to_owned(), "60000".to_owned()],
            ),
            &scope,
        )
        .expect("spawn a child that spawns a grandchild");
        let count = observed_count(&scope, 2);
        println!("observed count, two-process tree = {count}");
        spawned.terminate_tree();
        let _ = spawned.child.wait();
        let zero = observed_count(&scope, 0);
        println!("observed count, two-process tree after teardown = {zero}");
        assert_eq!(zero, 0, "teardown returns the tree to zero");
        count
    };

    assert_ne!(
        one, two,
        "assigned_process_count must not be a constant ({one} vs {two})"
    );
}

#[test]
fn child_is_contained_and_teardown_kills_it_with_zero_orphans() {
    let scope = RunScope::create().expect("run scope creates");
    let mut spawned = spawn(
        sleep_options(&helper(), vec!["--sleep-ms".to_owned(), "60000".to_owned()]),
        &scope,
    )
    .expect("spawn a sleeping child");

    // The child is in the run scope AND its per-child scope.
    assert!(scope.contains(&spawned.child).expect("contains query"));
    assert!(spawned.is_contained().expect("per-child contains query"));
    wait_for_scope_count(&scope, 1);

    // Terminate the subtree, then reap: zero orphans remain in the run scope.
    spawned.terminate_tree();
    let _ = spawned.child.wait();
    assert_eq!(
        scope.assigned_process_count().expect("count query"),
        0,
        "zero orphans after terminate_tree"
    );
}

#[test]
fn grandchild_is_killed_with_parent_zero_orphans() {
    let scope = RunScope::create().expect("run scope creates");
    let mut spawned = spawn(
        sleep_options(
            &helper(),
            vec!["--grandchild".to_owned(), "60000".to_owned()],
        ),
        &scope,
    )
    .expect("spawn a child that spawns a grandchild");

    // The child AND its grandchild are in the scope (the nested job carries
    // the grandchild; `kill(-pgid)` reaches it on Unix).
    wait_for_scope_count(&scope, 2);

    // Killing the parent's subtree must kill the grandchild too: zero orphans.
    spawned.terminate_tree();
    let _ = spawned.child.wait();
    assert_eq!(
        scope.assigned_process_count().expect("count query"),
        0,
        "zero orphans: the grandchild died with its parent"
    );
}

#[test]
fn dropping_the_run_scope_terminates_the_whole_tree() {
    let mut spawned = {
        let scope = RunScope::create().expect("run scope creates");
        let spawned = spawn(
            sleep_options(
                &helper(),
                vec!["--grandchild".to_owned(), "60000".to_owned()],
            ),
            &scope,
        )
        .expect("spawn a child with a grandchild");
        wait_for_scope_count(&scope, 2);
        // Dropping the run scope fires `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
        // (Windows), which terminates the entire tree.
        spawned
    };
    // The child handle is reaped by the OS when it dies; poll for the exit.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(Some(_)) = spawned.child.try_wait() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "child survived the run-scope drop"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn create_teardown_is_idempotent_and_safe() {
    let scope = RunScope::create().expect("create");
    // An empty scope tears down safely (no processes to kill).
    scope.teardown();
    scope.teardown();
    drop(scope);
}

#[test]
fn literal_argv_reaches_the_child_byte_exact() {
    let scope = RunScope::create().expect("run scope creates");
    // Every shell grammar token, as data: `;`, `&&`, `|`, backticks, `$()`,
    // backslash, a leading `-`, and an embedded newline.
    let tokens = [
        "a; rm -rf /",
        "x && y",
        "a|b",
        "`whoami`",
        "$(ls)",
        r"back\slash",
        "-e",
        "line1\nline2",
    ];
    let mut options = sleep_options(
        &argv_probe(),
        tokens.iter().map(ToString::to_string).collect(),
    );
    options.stdout = Stdio::piped();
    let mut spawned = spawn(options, &scope).expect("spawn argv_probe");
    let mut stdout = spawned.child.stdout.take().expect("piped stdout");
    let mut bytes = Vec::new();
    let _ = stdout.read_to_end(&mut bytes);
    let _ = spawned.child.wait();
    // Byte-exact expectation: `<index>:<len>:<bytes>` for each token, index
    // starting at 1 (argv_probe prints `args().enumerate().skip(1)`).
    let mut expected = String::new();
    for (index, token) in tokens.iter().enumerate() {
        let _ = write!(expected, "{}:{}:", index + 1, token.len());
        expected.push_str(token);
        expected.push('\n');
    }
    assert_eq!(
        String::from_utf8(bytes).expect("argv output is UTF-8"),
        expected,
        "shell metacharacters must arrive as literal bytes, with no shell consulted"
    );
}
