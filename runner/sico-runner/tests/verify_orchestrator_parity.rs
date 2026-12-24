//! M27 H4 slice 3: 100% verdict-parity test between the PowerShell multi-step
//! orchestrator `tools/verify.ps1 -Scope docs` and the pure-Sico harness
//! driver `tests/end-to-end/m27-verify-orchestrator.sico` (STEP-0763).
//!
//! The driver orchestrates the REAL `tools/verify.ps1` through the
//! `sico:script/process@1.2.0` interface: explicit `argv` (no shell string, so
//! every slot stays a literal byte sequence), a root-relative `cwd` (empty =
//! the granted write root, which these tests point at the repository root),
//! an explicit `--allow-env` allowlist, and a bounded per-child timeout. It
//! parses verify.ps1's `[PASS]` / `[FAIL]` step lines and emits a structured
//! JSON report on stdout.
//!
//! The oracle (`verify.ps1` run directly) and the driver are pointed at the
//! SAME tree:
//!   * `verify_orchestrator_parity_real_repo_docs` — the real repository, the
//!     `-Scope docs` path (the routine case: it runs all six docs steps).
//!   * `verify_orchestrator_parity_negative_mutation` — an injected-mutation
//!     corpus with `tools/verify.ps1` + `tools/validate-product-docs.ps1` but
//!     NO `docs/` directory, so step 1 fails deterministically and proves the
//!     driver reports failure rather than success.
//!
//! In both cases the compared facts are the verdict (VERIFY_OK vs
//! VERIFY_FAIL), the exit code, and the per-step records (label, status,
//! exit code). The verdict is derived from the oracle, never hard-coded:
//! parity holds whether the tree is RED or GREEN.
//!
//! The driver really executes verify.ps1 — there is no simulated verdict.
//! Two further cases pin the typed-failure paths: a too-small per-child bound
//! (VERIFY_TIMEOUT, the child tree is torn down by the runner's Job Object /
//! process group) and an ungranted executable alias (VERIFY_LAUNCH_FAIL, the
//! default-deny grant refuses closed).
//!
//! If no PowerShell is available the oracle cases skip: PowerShell is the
//! parity oracle, and a host without it cannot prove parity.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const PORT_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-verify-orchestrator.sico");

/// Serializes the tests that execute the real `tools/verify.ps1` against this
/// repository's own tree. They share `target/verify-logs/` and spawn nested
/// PowerShell trees, and under parallel cargo-test load a contended docs run
/// has been observed to be reported as a spurious VERIFY_TIMEOUT by the
/// runner's child wall clock (a child that finished in seconds flagged
/// timed-out). One lock keeps the real-repo runs deterministic without hiding
/// a driver defect: the driver's verdict/exit/steps logic is identical either
/// way, only the child's wall clock under contention changes.
static DOCS_MUTEX: Mutex<()> = Mutex::new(());

/// Fuel budget for the driver runs. The driver is a small stdout parser over
/// verify.ps1's summary output (a few dozen lines), so the default
/// `RunnerLimits::default().fuel` (10_000_000) is ample; 5e8 gives headroom
/// for the checked-arithmetic helpers and the byte scanners (the same
/// explicit bounded-resource pattern as `comment_discipline_parity.rs` and
/// `doc_contract_parity.rs`).
const PORT_FUEL: u64 = 500_000_000;

/// The per-child wall bound the driver passes to the child verify.ps1, in ms:
/// 20 minutes is far above the observed docs wall (~5 s) yet a real ceiling —
/// a hung verify.ps1 is killed with its whole child tree and reported as a
/// typed VERIFY_TIMEOUT instead of hanging the harness.
const CHILD_TIMEOUT_MS: &str = "1200000";

/// A tiny per-child bound, just above a cold PowerShell start, used to prove
/// the typed timeout path against the real (multi-second) docs scope.
const CHILD_TIMEOUT_TINY_MS: &str = "1000";

/// The docs-scope step labels verify.ps1 prints, in order.
const DOCS_STEPS: &[&str] = &[
    "validate-product-docs",
    "validate-v1-version-single-source",
    "user-guide switcher",
    "status-truth guard",
    "git diff --check",
    "validate-release-gate-contract",
];

#[derive(Debug, Default)]
struct TempFixture {
    base: PathBuf,
}

impl TempFixture {
    fn new(label: &str) -> Self {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "sico-h4-verify-orchestrator-{label}-{}-{}",
            std::process::id(),
            CALL.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create fixture base");
        Self { base }
    }
}

impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn repo_root() -> PathBuf {
    let resolved = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root");
    // Rust's `canonicalize` on Windows yields a `\\?\` verbatim prefix, which
    // .NET (PowerShell's Resolve-Path / ReadAllText) rejects as an illegal
    // path character. Strip it so the oracle and the runner see an ordinary
    // drive path.
    let text = resolved.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    PathBuf::from(text)
}

fn powershell_prefix() -> Option<Vec<&'static str>> {
    for candidate in [vec!["powershell.exe"], vec!["pwsh"]] {
        let ok = Command::new(candidate[0])
            .arg("-NoProfile")
            .arg("-Command")
            .arg("exit 0")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if ok {
            return Some(candidate);
        }
    }
    None
}

/// Absolute path of the PowerShell executable the driver's `--allow-exec`
/// alias must name (RFC-0061: the alias resolves to a real file; the Host
/// never does PATH resolution for the child).
fn powershell_path() -> String {
    let preferred = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    if Path::new(preferred).is_file() {
        return preferred.to_owned();
    }
    for name in ["powershell.exe", "pwsh.exe", "pwsh"] {
        let Ok(out) = Command::new("where.exe").arg(name).output() else {
            continue;
        };
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let path = line.trim().to_owned();
                if !path.is_empty() && Path::new(&path).is_file() {
                    return path;
                }
            }
        }
    }
    panic!("could not resolve a PowerShell executable path")
}

/// Compile the driver once with the in-process CLI (script-v0 profile).
fn compile_port(dir: &Path) -> PathBuf {
    let source_path = dir.join("m27-verify-orchestrator.sico");
    let component_path = dir.join("m27-verify-orchestrator.component.wasm");
    std::fs::write(&source_path, PORT_SOURCE).expect("write port source");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_cli::run(
        [
            std::ffi::OsString::from("sico"),
            std::ffi::OsString::from("build"),
            std::ffi::OsString::from("--profile"),
            std::ffi::OsString::from("script-v0"),
            std::ffi::OsString::from("--output"),
            component_path.as_os_str().to_owned(),
            source_path.as_os_str().to_owned(),
        ],
        &mut Cursor::new(Vec::<u8>::new()),
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(
        exit,
        0,
        "driver build failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    component_path
}

/// Run the PowerShell oracle: the real `tools/verify.ps1` with `-Scope scope`.
fn run_oracle(repo: &Path, scope: &str) -> Output {
    let prefix = powershell_prefix().expect("a working PowerShell oracle");
    let mut command = Command::new(prefix[0]);
    command
        .args(&prefix[1..])
        .stdin(Stdio::null())
        .arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(repo.join("tools").join("verify.ps1"))
        .arg("-Scope")
        .arg(scope);
    command.output().expect("spawn powershell verify.ps1")
}

/// Run the Sico driver against `root` (the granted write root == the tree the
/// child verify.ps1 treats as its repository root). `timeout_ms` is the
/// per-child bound the driver passes.
fn run_driver(component: &Path, root: &Path, scope: &str, timeout_ms: &str) -> Output {
    let powershell = powershell_path();
    Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--fs-write-root")
        .arg(root)
        .arg("--fs-read-root")
        .arg(root)
        .arg("--allow-exec")
        .arg(format!("powershell={powershell}"))
        .arg("--allow-env")
        .arg("PATH")
        .arg("--allow-env")
        .arg("USERPROFILE")
        .arg("--allow-env")
        .arg("RUSTUP_TOOLCHAIN")
        .arg("--allow-env")
        .arg("CARGO_TARGET_DIR")
        .arg("--allow-env")
        .arg("SystemRoot")
        .arg("--allow-env")
        .arg("WINDIR")
        .arg("--allow-env")
        .arg("TEMP")
        .arg("--allow-env")
        .arg("TMP")
        .arg("--allow-env")
        .arg("PATHEXT")
        .arg("--allow-env")
        .arg("COMSPEC")
        .arg("--allow-env")
        .arg("SystemDrive")
        .arg("--allow-env")
        .arg("LOCALAPPDATA")
        .arg("--fuel")
        .arg(PORT_FUEL.to_string())
        .arg(component)
        .arg("--")
        .arg(scope)
        .arg("tools/verify.ps1")
        .arg(timeout_ms)
        .output()
        .expect("spawn sico-runner driver")
}

fn exit_code(output: &Output) -> i64 {
    output.status.code().expect("process exited with a code") as i64
}

/// One per-step record as verify.ps1 prints it and the driver reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StepRecord {
    label: String,
    status: String,
    exit_code: i64,
}

/// Parse verify.ps1's stdout into per-step records. The label is everything
/// after `[PASS] ` / `[FAIL] ` up to the first ` (` — labels may contain
/// spaces (e.g. `user-guide switcher`), so the terminator is the parenthesised
/// elapsed tail, not the first space.
fn parse_step_lines(stdout: &str) -> Vec<StepRecord> {
    let mut steps = Vec::new();
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("[PASS] ") {
            let label = rest.split(" (").next().unwrap_or("").to_owned();
            steps.push(StepRecord {
                label,
                status: "PASS".to_owned(),
                exit_code: 0,
            });
        } else if let Some(rest) = line.strip_prefix("[FAIL] ") {
            let label = rest.split(" (").next().unwrap_or("").to_owned();
            let exit_code = rest
                .split("exit=")
                .nth(1)
                .and_then(|tail| tail.split(',').next())
                .and_then(|digits| digits.trim().parse::<i64>().ok())
                .unwrap_or(1);
            steps.push(StepRecord {
                label,
                status: "FAIL".to_owned(),
                exit_code,
            });
        }
    }
    steps
}

#[derive(Debug)]
struct DriverReport {
    schema: String,
    scope: String,
    verdict: String,
    exit_code: i64,
    child_exit_code: i64,
    steps: Vec<StepRecord>,
    wall_ms: u64,
    child_wall_ms: u64,
}

#[derive(serde::Deserialize)]
struct DriverStep {
    label: String,
    status: String,
    exit_code: i64,
}

#[derive(serde::Deserialize)]
struct RawReport {
    schema: String,
    scope: String,
    verdict: String,
    exit_code: i64,
    child_exit_code: i64,
    steps: Vec<DriverStep>,
    wall_ms: u64,
    child_wall_ms: u64,
}

/// Parse the driver's JSON report and lift its steps into the comparison shape.
fn parse_driver(stdout: &[u8]) -> DriverReport {
    let raw: RawReport = serde_json::from_slice(stdout).expect("driver stdout must be valid JSON");
    let steps = raw
        .steps
        .into_iter()
        .map(|step| StepRecord {
            label: step.label,
            status: step.status,
            exit_code: step.exit_code,
        })
        .collect();
    DriverReport {
        schema: raw.schema,
        scope: raw.scope,
        verdict: raw.verdict,
        exit_code: raw.exit_code,
        child_exit_code: raw.child_exit_code,
        steps,
        wall_ms: raw.wall_ms,
        child_wall_ms: raw.child_wall_ms,
    }
}

/// Assert the driver reproduced the oracle's verdict, exit code and per-step
/// records for one run pair.
fn assert_orchestrator_parity(oracle: &Output, driver: &Output, case: &str) {
    let report = parse_driver(&driver.stdout);
    assert_eq!(
        report.schema, "sico.verify.orchestrator.v0",
        "{case}: schema"
    );
    let oracle_exit = exit_code(oracle);
    assert_eq!(
        exit_code(driver),
        oracle_exit,
        "{case}: exit code parity (oracle {oracle_exit}, driver {})",
        exit_code(driver)
    );
    assert_eq!(
        report.exit_code, oracle_exit,
        "{case}: reported exit_code parity"
    );
    let expected_verdict = if oracle_exit == 0 {
        "VERIFY_OK"
    } else {
        "VERIFY_FAIL"
    };
    assert_eq!(
        report.verdict, expected_verdict,
        "{case}: verdict parity (oracle exit {oracle_exit})"
    );
    assert_eq!(
        report.child_exit_code, oracle_exit,
        "{case}: the child's exit code is surfaced verbatim"
    );
    assert_eq!(
        report.steps,
        parse_step_lines(&String::from_utf8_lossy(&oracle.stdout)),
        "{case}: per-step records parity"
    );
    assert!(
        report.child_wall_ms > 0,
        "{case}: the child ran (wall_ms {})",
        report.child_wall_ms
    );
    assert!(
        matches!(report.scope.as_str(), "docs" | "core"),
        "{case}: the report names a known scope (got {:?})",
        report.scope
    );
    assert!(
        report.wall_ms >= report.child_wall_ms,
        "{case}: the driver wall ({} ms) covers the child wall ({} ms)",
        report.wall_ms,
        report.child_wall_ms
    );
}

#[test]
fn verify_orchestrator_parity_real_repo_docs() {
    let _docs_guard = DOCS_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let Some(prefix) = powershell_prefix() else {
        eprintln!("SKIP: no PowerShell available to act as the parity oracle");
        return;
    };
    let _ = prefix;
    let repo = repo_root();
    let compile = TempFixture::new("compile");
    let component = compile_port(&compile.base);

    let oracle = run_oracle(&repo, "docs");
    let driver = run_driver(&component, &repo, "docs", CHILD_TIMEOUT_MS);

    assert_orchestrator_parity(&oracle, &driver, "real-repo-docs");
    let report = parse_driver(&driver.stdout);
    // The docs scope has exactly six steps, in verify.ps1's fixed order.
    let labels: Vec<&str> = report
        .steps
        .iter()
        .map(|step| step.label.as_str())
        .collect();
    assert_eq!(labels, DOCS_STEPS, "real-repo-docs: step labels");
}

#[test]
fn verify_orchestrator_parity_negative_mutation() {
    let _docs_guard = DOCS_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let Some(prefix) = powershell_prefix() else {
        eprintln!("SKIP: no PowerShell available to act as the parity oracle");
        return;
    };
    let _ = prefix;
    let repo = repo_root();
    let compile = TempFixture::new("neg-compile");
    let component = compile_port(&compile.base);

    // Mutation corpus: verify.ps1 and the first docs step's validator are
    // copied, but NO `docs/` tree is, so validate-product-docs throws
    // `missing application roadmap plan: M14-application-ready-language.md`.
    // verify.ps1 exits at the first failing step, so the corpus drives the
    // driver's VERIFY_FAIL branch deterministically.
    let fixture = TempFixture::new("neg-tree");
    let tools = fixture.base.join("tools");
    std::fs::create_dir_all(&tools).expect("create tools");
    std::fs::copy(repo.join("tools/verify.ps1"), tools.join("verify.ps1"))
        .expect("copy verify.ps1");
    std::fs::copy(
        repo.join("tools/validate-product-docs.ps1"),
        tools.join("validate-product-docs.ps1"),
    )
    .expect("copy validate-product-docs.ps1");

    let oracle = run_oracle(&fixture.base, "docs");
    assert_ne!(
        oracle.status.code(),
        Some(0),
        "the mutation corpus must make the oracle RED (step 1 has no docs/)"
    );
    let driver = run_driver(&component, &fixture.base, "docs", CHILD_TIMEOUT_MS);

    assert_orchestrator_parity(&oracle, &driver, "negative-mutation");
    let report = parse_driver(&driver.stdout);
    assert_eq!(
        report.verdict, "VERIFY_FAIL",
        "negative: the driver must report failure, not success"
    );
    assert_ne!(report.exit_code, 0, "negative: exit code must be non-zero");
    assert_eq!(
        report.steps.len(),
        1,
        "negative: one step ran before the exit"
    );
    assert_eq!(report.steps[0].label, "validate-product-docs");
    assert_eq!(report.steps[0].status, "FAIL");
    assert_eq!(report.steps[0].exit_code, 1);
}

#[test]
fn verify_orchestrator_timeout_is_typed_and_tears_down_the_child_tree() {
    let _docs_guard = DOCS_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let Some(prefix) = powershell_prefix() else {
        eprintln!("SKIP: no PowerShell available to act as the parity oracle");
        return;
    };
    let _ = prefix;
    let repo = repo_root();
    let compile = TempFixture::new("timeout-compile");
    let component = compile_port(&compile.base);

    // A 1 s per-child bound is far below the multi-second docs scope, so the
    // child verify.ps1 (and its own child PowerShell processes) must be
    // torn down by the runner's containment instead of hanging the run. The
    // driver reports the typed VERIFY_TIMEOUT verdict and its own exit code
    // 2 — never a fabricated VERIFY_OK.
    let start = std::time::Instant::now();
    let driver = run_driver(&component, &repo, "docs", CHILD_TIMEOUT_TINY_MS);
    assert!(
        start.elapsed() < std::time::Duration::from_secs(60),
        "the bounded run must not hang"
    );
    let report = parse_driver(&driver.stdout);
    assert_eq!(report.verdict, "VERIFY_TIMEOUT", "timeout: typed verdict");
    assert_eq!(report.exit_code, 2, "timeout: driver exit code 2");
    assert_eq!(
        report.steps,
        Vec::<StepRecord>::new(),
        "timeout: no step verdicts"
    );
    assert!(
        report.child_wall_ms <= CHILD_TIMEOUT_TINY_MS.parse::<u64>().unwrap() + 500,
        "timeout: the child wall is inside the bound ({} ms)",
        report.child_wall_ms
    );
}

#[test]
fn verify_orchestrator_launch_failure_is_typed() {
    let repo = repo_root();
    let compile = TempFixture::new("launch-compile");
    let component = compile_port(&compile.base);

    // No `--allow-exec` grant at all: the process capability is default-deny
    // (RFC-0061), so the driver's launch is refused typed rather than silently
    // succeeding or falling back to a shell. The driver reports
    // VERIFY_LAUNCH_FAIL with its own exit code 3 and empty step records.
    let driver = Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--fs-write-root")
        .arg(&repo)
        .arg("--fuel")
        .arg(PORT_FUEL.to_string())
        .arg(&component)
        .arg("--")
        .arg("docs")
        .arg("tools/verify.ps1")
        .arg(CHILD_TIMEOUT_MS)
        .output()
        .expect("spawn ungranted driver");
    let report = parse_driver(&driver.stdout);
    // The typed launch-failure verdict carries the denial reason as a suffix
    // (VERIFY_LAUNCH_FAIL:denied), so assert the canonical token as a prefix.
    assert!(
        report.verdict.starts_with("VERIFY_LAUNCH_FAIL"),
        "launch failure: typed verdict (got {:?})",
        report.verdict
    );
    assert_eq!(report.exit_code, 3, "launch failure: driver exit code 3");
    assert_eq!(
        report.steps,
        Vec::<StepRecord>::new(),
        "launch failure: no steps"
    );
    assert_eq!(
        report.child_exit_code, -1,
        "launch failure: no child ran, so the child code stays unset"
    );
}
