//! M28 gate 3 corpus: RFC-0061 `sico:script/process@1.2.0` positive + hostile
//! security corpus against the real host provider on the real host OS.
//!
//! The runner's host side is exercised through the typed
//! [`sico_runner::process_host::run_captured_for_corpus`] surface — the exact
//! `validate -> spawn -> drain -> wait` path `link_process` wires into the WIT
//! ABI — against real host binaries (`ping.exe`, the fixture helper). Every
//! refusal is pinned by its typed `process-error` code — never by "the call
//! failed" — and the zero-orphan proof uses the run scope's live process count
//! after the run (RFC-0061 §Validation item 1). The `process@1.2.0` package
//! gate is a separate follow-up (STEP-0731 mapped the `sico-package`
//! `sico:script/process@1.2.0` -> `process.spawn` arm, but no `.sico` source
//! can produce that import yet), so this corpus drives the typed host surface
//! directly — the same technique `env_corpus.rs` and `fs_dir_corpus.rs` use for
//! their surfaces.
//!
//! The native containment proof (Windows Job Object / Unix process group) and
//! the literal-argv byte-exact proof against the `argv_probe` fixture live in
//! `crates/sico-process-provider/tests/provider_corpus.rs`, where the fixture
//! bins are built automatically. The `--max-child-procs` cap test lives in the
//! `process_host` unit-test module, because it needs a live `spawn_stream`
//! handle in the same Store.

use std::path::{Path, PathBuf};

use sico_runner::process_host::{CorpusSpawnRequest, CorpusStatus, run_captured_for_corpus};
use sico_runner::{
    EnvGrants, ExecGrantError, ExecGrants, FsGrants, MAX_EXEC_ALIASES, MAX_PROCESS_ARGV_BYTES,
    MAX_PROCESS_ARGV_SLOTS, MAX_PROCESS_ARGV_TOTAL_BYTES, ProcessError, ProcessHostConfig,
};

// ---------------------------------------------------------------------------
// Fixture paths.
// ---------------------------------------------------------------------------

/// `%SystemRoot%\System32\ping.exe` — a real host binary that sleeps
/// (`-n <seconds>`) and exits 0 on a loopback ping, with no shell involved.
fn ping_exe() -> PathBuf {
    let system_root = std::env::var("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Windows"));
    system_root.join("System32").join("ping.exe")
}

/// The workspace root (`runner/sico-runner/../..`), where the provider crate
/// and its fixture bins live.
fn repo_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .expect("CARGO_MANIFEST_DIR is under the repo")
        .to_owned()
}

fn fixture_bin(name: &str) -> PathBuf {
    let candidate = repo_root().join("target").join("debug").join(name);
    assert!(
        candidate.exists(),
        "fixture {name} not built; run `cargo build -p sico-process-provider --bins` first"
    );
    candidate
}

fn helper_bin() -> PathBuf {
    fixture_bin(if cfg!(windows) {
        "process_helper.exe"
    } else {
        "process_helper"
    })
}

fn argv_probe_bin() -> PathBuf {
    fixture_bin(if cfg!(windows) {
        "argv_probe.exe"
    } else {
        "argv_probe"
    })
}

// ---------------------------------------------------------------------------
// Grant / config helpers.
// ---------------------------------------------------------------------------

/// A real executable that can be granted (a copied `ping.exe`), so the
/// `not-found` / `pin-mismatch` cases can delete or re-hash it.
fn temp_exe(tag: &str) -> PathBuf {
    let dest = std::env::temp_dir().join(format!("sico-process-{tag}-{}.exe", std::process::id()));
    let _ = std::fs::remove_file(&dest);
    std::fs::copy(ping_exe(), &dest).expect("copy ping.exe to a temp grant path");
    dest
}

fn grants_with(alias: &str, path: &Path) -> ExecGrants {
    let mut grants = ExecGrants::default();
    grants
        .grant(alias, path.to_str().expect("utf-8 grant path"))
        .expect("grant under the corpus");
    grants
}

fn config_with(exec: ExecGrants) -> ProcessHostConfig {
    ProcessHostConfig {
        exec,
        ..ProcessHostConfig::default()
    }
}

/// The frozen cwd write root (a temp dir that exists).
fn write_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("sico-process-root-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&root);
    let _ = std::fs::create_dir_all(root.join("sub"));
    root
}

/// One captured `run` through the full typed path.
#[allow(clippy::too_many_arguments)]
fn run(
    config: &ProcessHostConfig,
    fs: &FsGrants,
    env: &EnvGrants,
    alias: &str,
    argv: &[&str],
    cwd: &str,
    env_keys: &[&str],
    timeout_ms: u64,
    stdin: &[u8],
) -> Result<CorpusStatus, ProcessError> {
    let request = CorpusSpawnRequest {
        alias: alias.to_owned(),
        argv: argv.iter().map(|s| (*s).to_owned()).collect(),
        cwd: cwd.to_owned(),
        env: env_keys.iter().map(|s| (*s).to_owned()).collect(),
        timeout_ms,
        stdin: stdin.to_vec(),
        pre_cancel: false,
    };
    run_captured_for_corpus(config, fs, env, &request)
}

// ---------------------------------------------------------------------------
// Grant-surface refusals (RFC-0061 §Grant surface / §Executable identity).
// ---------------------------------------------------------------------------

#[test]
fn exec_grant_refusals_are_typed_and_never_store() {
    let mut grants = ExecGrants::default();

    // Empty alias is a typed refusal (identity is a lookup, not a path).
    assert_eq!(
        grants.grant("", ping_exe().to_str().unwrap()),
        Err(ExecGrantError::Empty)
    );
    // A path-shaped alias is a capability mismatch, not a path.
    assert_eq!(
        grants.grant(r"C:\bin\git.exe", ping_exe().to_str().unwrap()),
        Err(ExecGrantError::InvalidAlias)
    );
    // Separators / `:` / `\` / NUL are never a valid alias identity.
    assert_eq!(
        grants.grant("a/b", ping_exe().to_str().unwrap()),
        Err(ExecGrantError::InvalidAlias)
    );
    assert_eq!(
        grants.grant("a:b", ping_exe().to_str().unwrap()),
        Err(ExecGrantError::InvalidAlias)
    );
    assert_eq!(
        grants.grant("a\\b", ping_exe().to_str().unwrap()),
        Err(ExecGrantError::InvalidAlias)
    );
    assert_eq!(
        grants.grant("a\0b", ping_exe().to_str().unwrap()),
        Err(ExecGrantError::InvalidAlias)
    );
    // An alias over MAX_PROCESS_ALIAS_BYTES.
    let over = "a".repeat(sico_runner::MAX_PROCESS_ALIAS_BYTES + 1);
    assert_eq!(
        grants.grant(&over, ping_exe().to_str().unwrap()),
        Err(ExecGrantError::InvalidAlias)
    );
    // A path that does not exist is InvalidPath, never stored.
    assert_eq!(
        grants.grant("ghost", r"C:\nope\nope.exe"),
        Err(ExecGrantError::InvalidPath)
    );
    // A directory path is InvalidPath (a directory "executable" is never
    // startable).
    assert_eq!(
        grants.grant("dir", write_root().to_str().unwrap()),
        Err(ExecGrantError::InvalidPath)
    );
    // A valid grant stores exactly one sorted entry.
    grants
        .grant("ping", ping_exe().to_str().unwrap())
        .expect("valid grant");
    assert_eq!(grants.entries.len(), 1);
    assert_eq!(grants.entries[0].alias, "ping");
    // Duplicate is a typed refusal, never a silent merge.
    assert_eq!(
        grants.grant("ping", ping_exe().to_str().unwrap()),
        Err(ExecGrantError::Duplicate)
    );
    assert_eq!(grants.entries.len(), 1);
}

#[test]
fn exec_pin_refusals_are_typed() {
    let mut grants = grants_with("ping", &ping_exe());
    // Malformed digest (not 64 hex chars).
    assert_eq!(
        grants.pin("ping", "deadbeef"),
        Err(ExecGrantError::InvalidDigest)
    );
    assert_eq!(
        grants.pin("ping", &"z".repeat(64)),
        Err(ExecGrantError::InvalidDigest)
    );
    // Unknown alias is a typed refusal.
    assert_eq!(
        grants.pin("missing", &"0".repeat(64)),
        Err(ExecGrantError::InvalidAlias)
    );
    // A well-formed pin stores a lowercase digest.
    grants.pin("ping", &"AB".repeat(32)).expect("valid pin");
    assert_eq!(
        grants.entries[0].sha256.as_deref(),
        Some("ab".repeat(32).as_str())
    );
}

#[test]
fn exec_allowlist_limit_plus_one_is_a_typed_refusal() {
    let mut grants = ExecGrants::default();
    let exe = ping_exe();
    for index in 0..MAX_EXEC_ALIASES {
        let alias = format!("k{index:04}");
        grants
            .grant(&alias, exe.to_str().unwrap())
            .expect("grant under the bound");
    }
    assert_eq!(grants.entries.len(), MAX_EXEC_ALIASES);
    // The limit+1-th grant is a typed refusal, never a silent drop.
    assert_eq!(
        grants.grant("overflow", exe.to_str().unwrap()),
        Err(ExecGrantError::Limit)
    );
    assert_eq!(grants.entries.len(), MAX_EXEC_ALIASES);
}

// ---------------------------------------------------------------------------
// Typed refusal corpus (RFC-0061 §Positive and negative cases). Every code is
// pinned exactly; none of these create a process.
// ---------------------------------------------------------------------------

#[test]
fn ungranted_alias_is_denied() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // "python" unregistered.
    let result = run(&config, &fs, &env, "python", &["-V"], "", &[], 0, &[]);
    assert_eq!(result, Err(ProcessError::Denied));
}

#[test]
fn path_shaped_alias_is_denied() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // The alias field looks like a path: identity is not a path, so it is a
    // capability/grant mismatch — the same code a guest probing the
    // filesystem with a raw path gets.
    let result = run(
        &config,
        &fs,
        &env,
        r"C:\bin\git.exe",
        &["status"],
        "",
        &[],
        0,
        &[],
    );
    assert_eq!(result, Err(ProcessError::Denied));
}

#[test]
fn missing_path_is_not_found() {
    // Grant a copied exe, then delete it: the allowlisted path no longer
    // resolves.
    let temp = temp_exe("missing");
    let config = config_with(grants_with("gone", &temp));
    let _ = std::fs::remove_file(&temp);
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let result = run(&config, &fs, &env, "gone", &["-n", "1"], "", &[], 0, &[]);
    assert_eq!(result, Err(ProcessError::NotFound));
}

#[test]
fn digest_pin_mismatch_is_pin_mismatch() {
    let temp = temp_exe("pin");
    let mut grants = grants_with("pinned", &temp);
    // Pin a digest that the on-disk file does not hash to: re-hash before
    // spawn -> pin-mismatch, never io and never a silent spawn.
    grants
        .pin("pinned", &"0".repeat(64))
        .expect("pin with a wrong digest");
    let config = config_with(grants);
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let result = run(&config, &fs, &env, "pinned", &["-n", "1"], "", &[], 0, &[]);
    assert_eq!(result, Err(ProcessError::PinMismatch));
    let _ = std::fs::remove_file(&temp);
}

#[test]
fn empty_argv_and_nul_are_invalid_input() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // Empty argv: no arguments at all.
    assert_eq!(
        run(&config, &fs, &env, "ping", &[], "", &[], 0, &[]),
        Err(ProcessError::InvalidInput)
    );
    // A NUL byte in a slot: binary smuggling.
    assert_eq!(
        run(&config, &fs, &env, "ping", &["-n\0x", "1"], "", &[], 0, &[]),
        Err(ProcessError::InvalidInput)
    );
}

#[test]
fn argv_limit_plus_one_is_resource_limit() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // Slot count > MAX_PROCESS_ARGV_SLOTS (limit+1).
    let many: Vec<&str> = vec!["-n"; MAX_PROCESS_ARGV_SLOTS + 1];
    assert_eq!(
        run(&config, &fs, &env, "ping", &many, "", &[], 0, &[]),
        Err(ProcessError::ResourceLimit)
    );
    // One slot > MAX_PROCESS_ARGV_BYTES (limit+1).
    let big = "x".repeat(MAX_PROCESS_ARGV_BYTES + 1);
    assert_eq!(
        run(&config, &fs, &env, "ping", &[&big], "", &[], 0, &[]),
        Err(ProcessError::ResourceLimit)
    );
    // Total argv > MAX_PROCESS_ARGV_TOTAL_BYTES (limit+1).
    let slot = "x".repeat(MAX_PROCESS_ARGV_BYTES);
    let total = (MAX_PROCESS_ARGV_TOTAL_BYTES / MAX_PROCESS_ARGV_BYTES) + 2;
    let many_big: Vec<&str> = vec![&slot; total];
    assert_eq!(
        run(&config, &fs, &env, "ping", &many_big, "", &[], 0, &[]),
        Err(ProcessError::ResourceLimit)
    );
}

#[test]
fn cwd_escape_cases_are_escape() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // `..` parent escape.
    assert_eq!(
        run(
            &config,
            &fs,
            &env,
            "ping",
            &["-n", "1"],
            "../outside",
            &[],
            0,
            &[]
        ),
        Err(ProcessError::Escape)
    );
    // Absolute path.
    assert_eq!(
        run(
            &config,
            &fs,
            &env,
            "ping",
            &["-n", "1"],
            r"C:\Windows",
            &[],
            0,
            &[]
        ),
        Err(ProcessError::Escape)
    );
    // Backslash / drive colon inside the guest `/` grammar.
    assert_eq!(
        run(
            &config,
            &fs,
            &env,
            "ping",
            &["-n", "1"],
            "sub\\dir",
            &[],
            0,
            &[]
        ),
        Err(ProcessError::Escape)
    );
    assert_eq!(
        run(
            &config,
            &fs,
            &env,
            "ping",
            &["-n", "1"],
            "c:sub",
            &[],
            0,
            &[]
        ),
        Err(ProcessError::Escape)
    );
    // A missing-but-in-root directory is not-found, never an implicit mkdir.
    assert_eq!(
        run(
            &config,
            &fs,
            &env,
            "ping",
            &["-n", "1"],
            "nope",
            &[],
            0,
            &[]
        ),
        Err(ProcessError::NotFound)
    );
}

#[test]
fn empty_write_root_grant_is_denied() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants::default(); // no write roots at all
    let env = EnvGrants::default();
    // An empty write-root grant is a capability gap for the cwd, so `denied`.
    assert_eq!(
        run(&config, &fs, &env, "ping", &["-n", "1"], "", &[], 0, &[]),
        Err(ProcessError::Denied)
    );
}

#[test]
fn ungranted_env_key_and_secret_are_denied() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants {
        keys: vec!["RUSTUP_TOOLCHAIN".to_owned()],
        secret_names: vec!["AWS_SECRET_ACCESS_KEY".to_owned()],
    };
    // An ungranted key name is a capability gap, not "unset".
    assert_eq!(
        run(
            &config,
            &fs,
            &env,
            "ping",
            &["-n", "1"],
            "",
            &["DATABASE_URL"],
            0,
            &[]
        ),
        Err(ProcessError::Denied)
    );
    // A registered Host-owned secret is denied even if it were allowlisted.
    assert_eq!(
        run(
            &config,
            &fs,
            &env,
            "ping",
            &["-n", "1"],
            "",
            &["AWS_SECRET_ACCESS_KEY"],
            0,
            &[]
        ),
        Err(ProcessError::Denied)
    );
}

// ---------------------------------------------------------------------------
// Positive + timeout + cancellation (real children).
// ---------------------------------------------------------------------------

#[test]
fn positive_run_returns_exit_status() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let status = run(
        &config,
        &fs,
        &env,
        "ping",
        &["-n", "1", "127.0.0.1"],
        "",
        &[],
        0,
        &[],
    )
    .expect("ping runs");
    assert_eq!(status.code, 0, "ping -n 1 127.0.0.1 exits 0");
    assert!(!status.timed_out);
    assert!(!status.stdout.is_empty(), "ping writes a reply to stdout");
    assert_eq!(
        status.run_live_processes, 0,
        "no process leaks after a clean exit"
    );
}

#[test]
fn timeout_tears_down_subtree_and_reports_timed_out() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // A 60-second child with a 300 ms per-child wall bound: the bound fires,
    // the subtree is torn down and reaped, and the record reports timed-out.
    let status = run(
        &config,
        &fs,
        &env,
        "ping",
        &["-n", "60", "127.0.0.1"],
        "",
        &[],
        300,
        &[],
    )
    .expect("the timeout reaps with a record");
    assert!(status.timed_out, "the per-child wall bound fired");
    assert_eq!(
        status.run_live_processes, 0,
        "zero orphans: the timeout tore the whole subtree down"
    );
}

/// P1-1 (r2): a large stdin to a child that NEVER reads it must not hang the
/// run. The write blocks past the ~64 KiB pipe buffer, so it runs on its own
/// thread and the per-child timeout (300 ms) still fires: the subtree is torn
/// down, the run returns a timed-out record, and nothing is left behind.
#[test]
fn large_stdin_never_read_is_timed_out_not_hung() {
    let config = config_with(grants_with("helper", &helper_bin()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // 256 KiB of stdin, four times the ~64 KiB pipe buffer: a blocking write
    // to a child that never reads it.
    let stdin = vec![b'z'; 262144];
    let status = run(
        &config,
        &fs,
        &env,
        "helper",
        &["--sleep-ms", "30000"],
        "",
        &[],
        300,
        &stdin,
    )
    .expect("the timeout fires and reaps — never a hang");
    assert!(status.timed_out, "the per-child wall bound fired");
    assert_eq!(status.run_live_processes, 0, "zero orphans");
}

/// P1-1 (r3): `run` with EMPTY stdin must deliver empty stdin to the child —
/// the write end is closed at spawn, so a child that reads to EOF
/// (`--echo-stdin`) sees the EOF and exits 0 with empty stdout, instead of
/// blocking until its timeout (RFC-0061: absent stdin reads empty stdin).
#[test]
fn empty_stdin_reads_to_eof_and_exits_zero() {
    let config = config_with(grants_with("helper", &helper_bin()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // 3000 ms: child process startup on a loaded host has been observed at
    // ~1 s, so the bound must be well above that for the `!timed_out` below to
    // be a reliable discriminator (an un-closed write end burns the WHOLE
    // bound and returns `timed_out` regardless of its size).
    let status = run(
        &config,
        &fs,
        &env,
        "helper",
        &["--echo-stdin"],
        "",
        &[],
        3000,
        &[],
    )
    .expect("the child reads EOF on empty stdin and exits 0");
    assert_eq!(status.code, 0, "reading to EOF on a closed stdin exits 0");
    // The discriminative evidence is `!timed_out`: with an un-closed write end
    // the child blocks on the EOF and the run burns the whole timeout,
    // returning `timed_out` + a non-zero code.
    assert!(!status.timed_out, "no timeout fired");
    assert!(status.stdout.is_empty(), "empty stdin echoes zero bytes");
    assert_eq!(status.run_live_processes, 0, "no process leaks");
}

#[test]
fn pre_cancelled_run_returns_cancelled() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let request = CorpusSpawnRequest {
        alias: "ping".to_owned(),
        argv: vec!["-n".to_owned(), "60".to_owned(), "127.0.0.1".to_owned()],
        cwd: String::new(),
        env: Vec::new(),
        timeout_ms: 0,
        stdin: Vec::new(),
        pre_cancel: true,
    };
    // The blocked `wait` observes the run cancellation token and returns
    // `cancelled` after tearing the subtree down.
    let result = run_captured_for_corpus(&config, &fs, &env, &request);
    assert_eq!(result, Err(ProcessError::Cancelled));
}

#[test]
fn capture_overflow_is_resource_limit_and_never_truncates() {
    let config = config_with(grants_with("helper", &helper_bin()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // A child that writes 2 MiB to stdout: the captured run refuses with
    // `resource-limit` and returns no record (nothing is truncated).
    let result = run(
        &config,
        &fs,
        &env,
        "helper",
        &["--stdout", "2097152"],
        "",
        &[],
        0,
        &[],
    );
    assert_eq!(result, Err(ProcessError::ResourceLimit));
}

/// P1-1A: a child that writes stdout BEFORE reading stdin. With the old
/// ordering (stdin written before the drain threads start) the child fills the
/// ~4 KiB pipe on stdout and blocks, the host fills its stdin write and
/// blocks, and neither `timeout` nor `cancel` is in effect yet — a permanent
/// hang. The drain threads must start first, so the child's stdout drains while
/// the host writes 8 KiB of stdin.
#[test]
fn stdin_write_does_not_deadlock_a_child_that_writes_stdout_first() {
    let config = config_with(grants_with("helper", &helper_bin()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let stdin = vec![b'z'; 8192];
    let status = run(
        &config,
        &fs,
        &env,
        "helper",
        &["--stdout-then-stdin", "8192"],
        "",
        &[],
        0,
        &stdin,
    )
    .expect("no deadlock: stdout drains while the host writes stdin");
    assert_eq!(status.code, 0);
    assert_eq!(status.run_live_processes, 0);
    assert_eq!(
        status.stdout.len(),
        8192 + 8192,
        "the 8192 emitted bytes, then the 8192 echoed back"
    );
    assert!(status.stdout[..8192].iter().all(|byte| *byte == b'x'));
    assert!(status.stdout[8192..].iter().all(|byte| *byte == b'z'));
}

/// P1-1B: the parent exits while a grandchild still holds the inherited stdout
/// write end. The drain thread reaches EOF only when every handle closes, so
/// without a bounded capture finish the run hangs after the reap; the subtree
/// must be torn down (and the run must still return a typed record) instead.
#[test]
fn grandchild_holding_stdout_is_torn_down_not_hung() {
    let config = config_with(grants_with("helper", &helper_bin()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let status = run(
        &config,
        &fs,
        &env,
        "helper",
        &["--grandchild-detach", "30000"],
        "",
        &[],
        0,
        &[],
    )
    .expect("a typed record, never a hang on the inherited write end");
    assert_eq!(status.code, 0);
    assert!(!status.timed_out);
    assert!(status.stdout.is_empty(), "the grandchild writes nothing");
    assert_eq!(
        status.run_live_processes, 0,
        "the detached grandchild is reaped"
    );
}

#[test]
fn env_leak_is_absent_from_child_environment() {
    // A granted key reaches the child; an ungranted key is refused. The child
    // never sees an environment it was not granted (RFC-0061 §Explicit
    // environment allowlist).
    let config = config_with(grants_with("helper", &helper_bin()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants {
        keys: vec!["RUSTUP_TOOLCHAIN".to_owned()],
        secret_names: Vec::new(),
    };
    let status = run(
        &config,
        &fs,
        &env,
        "helper",
        &["--env", "RUSTUP_TOOLCHAIN"],
        "",
        &["RUSTUP_TOOLCHAIN"],
        0,
        &[],
    )
    .expect("a granted key resolves");
    // The child printed the host value of the granted key (non-empty, since
    // the host environment is the source of truth and the toolchain var is
    // typically set here) — the point is it ran and exited 0.
    assert_eq!(status.code, 0);
    // An ungranted key is genuinely ABSENT from the child environment: the
    // allowlist never leaks `PATH` (`env_clear` + explicit allowlist). The
    // helper prints "ABSENT" when a key is missing, so this proves the child
    // does not inherit the host environment.
    let probe = run(
        &config,
        &fs,
        &env,
        "helper",
        &["--env", "PATH"],
        "",
        &[],
        0,
        &[],
    )
    .expect("the PATH probe runs");
    assert_eq!(probe.code, 0);
    assert_eq!(
        String::from_utf8(probe.stdout).expect("probe output is UTF-8"),
        "ABSENT\n",
        "an ungranted key is not in the child environment"
    );
}

// ---------------------------------------------------------------------------
// Literal argv: the shell-injection proof (RFC-0061 §Validation item 2,
// ADR-0021 D1/D3).
// ---------------------------------------------------------------------------

#[test]
fn literal_argv_survives_the_shell_free_typed_path() {
    let probe = argv_probe_bin();
    let config = config_with(grants_with("probe", &probe));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // Every shell grammar token, as DATA: `;`, `&&`, `|`, backticks, `$()`, a
    // leading `-`, a backslash, and an embedded newline. If a shell were
    // consulted, `a; rm -rf /` would be re-tokenized into two commands; the
    // byte-exact probe output proves the host passed one literal argument.
    let tokens = vec![
        "a; rm -rf /",
        "x && y",
        "a|b",
        "`whoami`",
        "$(ls)",
        r"back\slash",
        "-e",
        "line1\nline2",
    ];
    let argv: Vec<&str> = tokens.clone();
    let status = run(&config, &fs, &env, "probe", &argv, "", &[], 0, &[]).expect("probe runs");
    assert_eq!(status.code, 0, "argv_probe exits 0");
    let mut expected = String::new();
    for (index, token) in tokens.iter().enumerate() {
        expected.push_str(&format!("{}:{}:", index + 1, token.len()));
        expected.push_str(token);
        expected.push('\n');
    }
    assert_eq!(
        String::from_utf8(status.stdout).expect("probe output is UTF-8"),
        expected,
        "shell metacharacters arrive as literal bytes; no shell is consulted"
    );
    assert_eq!(status.run_live_processes, 0, "zero orphans after the run");
}

#[test]
fn deterministic_exit_records_across_two_runs() {
    let config = config_with(grants_with("ping", &ping_exe()));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let request = || CorpusSpawnRequest {
        alias: "ping".to_owned(),
        argv: vec!["-n".to_owned(), "1".to_owned(), "127.0.0.1".to_owned()],
        cwd: String::new(),
        env: Vec::new(),
        timeout_ms: 0,
        stdin: Vec::new(),
        pre_cancel: false,
    };
    // RFC-0061 §Determinism: the record is plain typed values with no host
    // timestamps, paths or locale text, so two runs over the same child agree.
    // `wall_ms` is a monotonic DURATION and is therefore not byte-identical
    // between runs (the RFC claims deterministic ordering, not a frozen
    // duration); every other field is asserted byte-identical.
    let first = run_captured_for_corpus(&config, &fs, &env, &request()).expect("first run");
    let second = run_captured_for_corpus(&config, &fs, &env, &request()).expect("second run");
    assert_eq!(first.code, second.code);
    assert_eq!(first.signal, second.signal);
    assert_eq!(
        first.stdout, second.stdout,
        "captured stdout is deterministic"
    );
    assert_eq!(
        first.stderr, second.stderr,
        "captured stderr is deterministic"
    );
    assert_eq!(first.timed_out, second.timed_out);
    assert_eq!(first.run_live_processes, second.run_live_processes);
    assert_eq!(
        first.signal, None,
        "the Windows floor has no signal-killed child"
    );
}

#[test]
fn refusal_diagnostics_carry_no_host_text() {
    // RFC-0061 §Determinism / ADR-0021 D8: every diagnostic is a bounded
    // class string, never a path and never host text. Two runs of the same
    // refusal (a deleted grant, a cwd that escapes) yield the SAME message
    // regardless of which path was involved, so no host path can leak into
    // the diagnostic.
    let temp = temp_exe("diag");
    let mut grants = grants_with("gone", &temp);
    grants.pin("gone", &"0".repeat(64)).expect("pin");
    let config = config_with(grants);
    let _ = std::fs::remove_file(&temp);
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();

    // Deleted grant path -> `not-found` (checked before the cwd, so the cwd
    // below does not change the code).
    let result = run(&config, &fs, &env, "gone", &["-n", "1"], "", &[], 0, &[]);
    assert_eq!(result, Err(ProcessError::NotFound));

    // An escaping cwd needs a LIVE grant: the path-exists check precedes the
    // cwd scope check.
    let live = config_with(grants_with("ping", &ping_exe()));
    let escape = run(
        &live,
        &fs,
        &env,
        "ping",
        &["-n", "1"],
        "sub\\dir",
        &[],
        0,
        &[],
    );
    assert_eq!(escape, Err(ProcessError::Escape));

    // The class strings are stable and bounded (never a path, never host text).
    for message in [
        ProcessError::Denied.message(),
        ProcessError::NotFound.message(),
        ProcessError::PinMismatch.message(),
        ProcessError::Escape.message(),
        ProcessError::ResourceLimit.message(),
        ProcessError::Cancelled.message(),
    ] {
        assert!(
            message.len() < sico_runner::MAX_ERROR_MESSAGE_BYTES,
            "diagnostic {message} is bounded"
        );
        let temp_path = temp.to_string_lossy();
        let ping_exe = ping_exe();
        let ping_path = ping_exe.to_string_lossy();
        assert!(
            !message.contains(temp_path.as_ref()),
            "diagnostic {message} never names the host path"
        );
        assert!(
            !message.contains(ping_path.as_ref()),
            "no path in {message}"
        );
    }
}
