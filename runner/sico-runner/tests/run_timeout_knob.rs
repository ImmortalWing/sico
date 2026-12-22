//! M106 round 2: the `--timeout-ms` run-budget knob on `sico-runner`.
//!
//! `RunnerLimits::default().timeout` is the guest's total wall clock (epoch
//! deadline) and the ceiling every `process@1` child inherits
//! (`min(child timeout_ms, remaining run budget)`, `process_host.rs`). Before
//! this knob it was frozen at 10 s with no CLI way to raise it, which capped
//! the whole harness profile at 10 s and made any long subprocess orchestration
//! (e.g. `tools/verify.ps1 -Scope core`, ~19 min) impossible through the
//! runner CLI. These tests pin the knob's contract:
//!
//!   * the default stays exactly 10 s (no flag -> the frozen default governs,
//!     and a sub-10 s child still completes, so no existing caller changes
//!     behaviour);
//!   * an explicit value is accepted and becomes the run budget (a 6.7 s docs
//!     child under a 2 s budget is killed at ~2 s and reported typed, so the
//!     budget is really the child ceiling and the timeout guard is not
//!     weakened);
//!   * a zero, negative, non-numeric or above-ceiling value is refused typed
//!     with a stable message (exit 121), never silently clamped.
//!
//! The knob lives in `src/main.rs` (CLI parsing -> `limits.timeout`); fuel and
//! memory limits are untouched by it.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const PORT_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-verify-orchestrator.sico");

/// The ceiling constant in `src/main.rs` (`MAX_RUN_TIMEOUT_MS`), duplicated
/// here so a drift between the two is caught by `timeout_ms_above_ceiling_is_refused`.
const MAX_RUN_TIMEOUT_MS: u64 = 2 * 60 * 60 * 1000;

const PORT_FUEL: u64 = 500_000_000;
/// The per-child bound the driver passes to its child verify.ps1; only the run
/// budget (the knob) and the child's own bound bound the child, and both are
/// far above the ~7 s docs run so the knob is the only active ceiling.
const CHILD_TIMEOUT_MS: &str = "1200000";

#[derive(Debug, Default)]
struct TempFixture {
    base: PathBuf,
}

impl TempFixture {
    fn new(label: &str) -> Self {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "sico-run-timeout-knob-{label}-{}-{}",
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
    let text = resolved.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    PathBuf::from(text)
}

/// Absolute path of the PowerShell the driver's `--allow-exec` alias must name.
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

#[derive(serde::Deserialize)]
struct DriverReport {
    verdict: String,
    exit_code: i64,
    #[allow(dead_code)]
    child_exit_code: i64,
    steps: Vec<serde_json::Value>,
    child_wall_ms: u64,
}

/// Run the runner CLI with `extra` flags prepended before the component; the
/// driver is pointed at the repository root so its child verify.ps1 runs the
/// real `-Scope docs`.
fn run_runner(component: &Path, extra: &[&str]) -> Output {
    let powershell = powershell_path();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sico-runner"));
    cmd.stdin(Stdio::null());
    for flag in extra {
        cmd.arg(flag);
    }
    cmd.arg("--fs-write-root")
        .arg(repo_root())
        .arg("--fs-read-root")
        .arg(repo_root())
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
        .arg("docs")
        .arg("tools/verify.ps1")
        .arg(CHILD_TIMEOUT_MS);
    cmd.output().expect("spawn sico-runner")
}

/// Parse a `sico.runner.outcome.v0` CLI diagnostic (exit 121 path) from stderr.
#[derive(serde::Deserialize)]
struct CliDiagnostic {
    class: String,
    detail: String,
    exit: i64,
}

fn cli_diagnostic(output: &Output) -> CliDiagnostic {
    serde_json::from_slice(&output.stderr)
        .or_else(|_| serde_json::from_slice(&output.stdout))
        .expect("runner CLI diagnostic must be JSON")
}

/// The driver's stdout JSON report (the knob only caps the budget; the driver
/// still parses its child's outcome into a report).
fn driver_report(output: &Output) -> DriverReport {
    serde_json::from_slice(&output.stdout).expect("driver stdout must be JSON")
}

#[test]
fn timeout_ms_default_is_unchanged_and_sub_10s_child_completes() {
    // No `--timeout-ms`: the frozen 10 s default budget governs, and the
    // ~7 s docs child completes under it. If the default were changed the
    // driver would report VERIFY_TIMEOUT here and this test would catch it.
    let compile = TempFixture::new("default-compile");
    let component = compile_port(&compile.base);
    let out = run_runner(&component, &[]);
    let report = driver_report(&out);
    assert_eq!(
        report.verdict, "VERIFY_OK",
        "default: no --timeout-ms must leave the default budget in place (got {:?})",
        report.verdict
    );
    assert_eq!(report.exit_code, 0, "default: exit 0");
    assert!(
        report.child_wall_ms > 0 && report.child_wall_ms < 10_000,
        "default: the child ran under the 10 s default budget ({} ms)",
        report.child_wall_ms
    );
}

#[test]
fn timeout_ms_explicit_value_becomes_the_run_budget_and_timeout_guard_holds() {
    // A 2 s run budget against a ~7 s docs child: the budget (not the child's
    // own 20 min bound, not the 10 s default) is the active ceiling, so the
    // child is killed at ~2 s and the driver reports the typed VERIFY_TIMEOUT.
    // This pins both "the knob is accepted and enforced" and "a small budget
    // still yields the typed timeout" (the guard is not weakened into a hang).
    let compile = TempFixture::new("budget-compile");
    let component = compile_port(&compile.base);
    let start = std::time::Instant::now();
    let out = run_runner(&component, &["--timeout-ms", "2000"]);
    let elapsed = start.elapsed();
    let report = driver_report(&out);
    assert_eq!(
        report.verdict, "VERIFY_TIMEOUT",
        "budget: a 2 s run budget must kill the 7 s child (got {:?})",
        report.verdict
    );
    assert_eq!(report.exit_code, 2, "budget: driver exit 2");
    assert_eq!(report.steps.len(), 0, "budget: no step verdicts");
    assert!(
        report.child_wall_ms <= 3500,
        "budget: the child died inside the 2 s budget ({} ms)",
        report.child_wall_ms
    );
    assert!(
        elapsed < std::time::Duration::from_secs(10),
        "budget: the run did not hang ({} ms wall)",
        elapsed.as_millis()
    );
}

#[test]
fn timeout_ms_invalid_values_are_refused_typed() {
    let compile = TempFixture::new("invalid-compile");
    let component = compile_port(&compile.base);
    let cases: &[(&[&str], &str)] = &[
        (
            &["--timeout-ms", "0"],
            "--timeout-ms expects a positive integer",
        ),
        (
            &["--timeout-ms", "-5"],
            "--timeout-ms expects a positive integer",
        ),
        (
            &["--timeout-ms", "abc"],
            "--timeout-ms expects a positive integer",
        ),
    ];
    for (flags, expected) in cases {
        let out = run_runner(&component, flags);
        assert_eq!(
            out.status.code(),
            Some(121),
            "refusal exit code for {flags:?}"
        );
        let diag = cli_diagnostic(&out);
        assert_eq!(diag.class, "cli", "typed refusal class for {flags:?}");
        assert_eq!(
            diag.detail.as_str(),
            *expected,
            "stable refusal message for {flags:?}"
        );
        assert_eq!(diag.exit, 121, "reported exit for {flags:?}");
    }

    // A `--timeout-ms` with no following argument is the missing-value path.
    // It must be the literal last argument on the command line, so spawn the
    // runner with nothing after it (no component).
    let missing = Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--timeout-ms")
        .output()
        .expect("spawn runner with trailing --timeout-ms");
    assert_eq!(missing.status.code(), Some(121), "missing value refused");
    let diag = cli_diagnostic(&missing);
    assert_eq!(diag.class, "cli");
    assert_eq!(diag.detail, "missing value after --timeout-ms");
    assert_eq!(diag.exit, 121);
}

#[test]
fn timeout_ms_above_ceiling_is_refused_with_the_ceiling_named() {
    let compile = TempFixture::new("ceiling-compile");
    let component = compile_port(&compile.base);
    let above = (MAX_RUN_TIMEOUT_MS + 1).to_string();
    let out = run_runner(&component, &["--timeout-ms", &above]);
    assert_eq!(out.status.code(), Some(121), "above-ceiling refused");
    let diag = cli_diagnostic(&out);
    assert_eq!(diag.class, "cli");
    assert!(
        diag.detail.contains(&above)
            && diag.detail.contains(&MAX_RUN_TIMEOUT_MS.to_string())
            && diag.detail.contains("ceiling"),
        "the message names the value and the ceiling (got {:?})",
        diag.detail
    );
    assert_eq!(diag.exit, 121);
}
