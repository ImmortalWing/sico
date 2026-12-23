//! M27 H3 (STEP-0747): `sico run --profile harness` — the frozen preset over
//! the Script-profile run path. It shares the compile path and the RFC-0029
//! content-addressed cache with `script-v0`, keeps the explicit grant policy
//! (default-deny, no ambient authority), and reports a machine-readable
//! `--json` execution summary for AI agents.
//!
//! Every test drives a real harness script through the real `sico-runner`
//! binary and an isolated `SICO_CACHE_DIR`.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

use serde_json::Value;

static TEMP_ID: AtomicUsize = AtomicUsize::new(0);

const ABI: &str = "\
record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record

record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record

enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum

record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record

";

/// Reads `data.txt` below the granted read root; a default-deny refusal is a
/// typed guest error the harness maps to exit 1, never a crash.
const FS_READ_MAIN: &str = "\
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.fs.read(\"data.txt\"):
    case ok(content):
      return ok(ScriptOutput(stdout: content, stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))
    case error(_):
      return ok(ScriptOutput(stdout: sico.text.encode(\"read-denied\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(1)))
  end match
end function
";

/// Echoes the `--` arguments joined by `|`, for the argument-passing check.
const ARGS_ECHO_MAIN: &str = "\
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(sico.text.join(input.arguments, \"|\")), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))
end function
";

/// Outputs a fixed string independent of its arguments, so a summary can be
/// checked for the ABSENCE of argv values without the script echoing them.
const CONST_OUTPUT_MAIN: &str = "\
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(\"constant-output\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))
end function
";

#[test]
fn harness_profile_default_deny_and_granted_run() {
    let work = temp_dir("fs");
    fs::write(work.join("data.txt"), b"payload").unwrap();
    let source = work.join("harness.sico");
    fs::write(&source, format!("{ABI}{FS_READ_MAIN}")).unwrap();
    let cache = temp_dir("fs-cache");
    let script = path(&source);

    // Default-deny: no fs grant is forwarded, so the harness reports a typed
    // denial (exit 1) instead of reading outside any granted root.
    let denied = run(&["run", "--profile", "harness", script], &cache, None);
    assert_eq!(denied.status.code(), Some(1), "{}", stderr(&denied));
    assert_eq!(stdout(&denied), "read-denied");

    // Explicit grant: the same script now reads the granted root and exits 0.
    let granted = run(
        &[
            "run",
            "--profile",
            "harness",
            "--fs-read-root",
            path(&work),
            script,
        ],
        &cache,
        None,
    );
    assert_eq!(granted.status.code(), Some(0), "{}", stderr(&granted));
    assert_eq!(stdout(&granted), "payload");

    fs::remove_dir_all(&work).unwrap();
    fs::remove_dir_all(&cache).unwrap();
}

#[test]
fn harness_profile_argument_passing() {
    let work = temp_dir("args");
    let source = work.join("harness.sico");
    fs::write(&source, format!("{ABI}{ARGS_ECHO_MAIN}")).unwrap();
    let cache = temp_dir("args-cache");
    let script = path(&source);

    let output = run(
        &[
            "run",
            "--profile",
            "harness",
            script,
            "--",
            "alpha",
            "beta",
            "gamma",
        ],
        &cache,
        None,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "alpha|beta|gamma");

    // No arguments joined to an empty string.
    let output = run(&["run", "--profile", "harness", script], &cache, None);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "");

    fs::remove_dir_all(&work).unwrap();
    fs::remove_dir_all(&cache).unwrap();
}

#[test]
fn harness_profile_warm_rerun_reuses_the_rfc_0029_cache() {
    let work = temp_dir("warm");
    let source = work.join("harness.sico");
    fs::write(&source, format!("{ABI}{ARGS_ECHO_MAIN}")).unwrap();
    let cache = temp_dir("warm-cache");
    let script = path(&source);

    let cold = run_json(&["run", "--profile", "harness", "--json", script], &cache);
    assert_eq!(cold["exit_code"], 0);
    assert_eq!(cold["cache"], "miss");
    assert_eq!(cold["profile"], "harness");

    // A warm rerun of the identical source reuses the RFC-0029 cache entry.
    let warm = run_json(&["run", "--profile", "harness", "--json", script], &cache);
    assert_eq!(warm["exit_code"], 0);
    assert_eq!(warm["cache"], "hit");
    assert_eq!(warm["profile"], "harness");

    fs::remove_dir_all(&work).unwrap();
    fs::remove_dir_all(&cache).unwrap();
}

#[test]
fn harness_profile_json_summary_reports_without_leaking_argv_or_env() {
    let work = temp_dir("summary");
    let source = work.join("harness.sico");
    fs::write(&source, format!("{ABI}{CONST_OUTPUT_MAIN}")).unwrap();
    let cache = temp_dir("summary-cache");
    let script = path(&source);

    // The harness ignores its arguments entirely, so the summary can be checked
    // for the absence of argv contents: nothing here may reproduce them.
    let summary = run_json(
        &[
            "run",
            "--profile",
            "harness",
            "--json",
            "--fs-read-root",
            path(&work),
            "--allow-net",
            "example.com:443",
            script,
            "--",
            "secret-argv-value",
            "--another-secret",
        ],
        &cache,
    );
    assert_eq!(summary["schema"], "sico.run.summary.v0");
    assert_eq!(summary["profile"], "harness");
    assert_eq!(summary["exit_code"], 0);
    assert!(summary["wall_ms"].as_u64().is_some());
    assert!(summary["cache"].as_str().is_some());
    assert_eq!(summary["stdout_bytes"], 15);
    assert_eq!(summary["stdout"], "constant-output");
    assert_eq!(summary["stderr_bytes"], 0);
    assert_eq!(summary["stdout_truncated"], false);
    assert_eq!(summary["stderr_truncated"], false);
    // The grant list is the explicit, caller-chosen set — never argv or env.
    let grants = summary["grants"].as_array().unwrap();
    assert_eq!(grants.len(), 2);
    assert_eq!(grants[0]["fs-read-root"], path(&work));
    assert_eq!(grants[1]["allow-net"], "example.com:443");
    // No environment block and no argv echo anywhere in the document.
    assert!(summary.get("env").is_none());
    assert!(summary.get("args").is_none());
    let document = serde_json::to_string(&summary).unwrap();
    assert!(!document.contains("secret-argv-value"));
    assert!(!document.contains("--another-secret"));

    fs::remove_dir_all(&work).unwrap();
    fs::remove_dir_all(&cache).unwrap();
}

#[test]
fn harness_profile_rejects_unknown_profiles() {
    let work = temp_dir("unknown");
    let source = work.join("harness.sico");
    fs::write(&source, format!("{ABI}{ARGS_ECHO_MAIN}")).unwrap();
    let cache = temp_dir("unknown-cache");
    let script = path(&source);

    let output = run(&["run", "--profile", "bogus", script], &cache, None);
    assert_eq!(output.status.code(), Some(121));
    assert!(stderr(&output).contains("unknown run profile"));
    assert_eq!(output.stdout, Vec::<u8>::new());

    fs::remove_dir_all(&work).unwrap();
    fs::remove_dir_all(&cache).unwrap();
}

fn run_json(args: &[&str], cache: &Path) -> Value {
    let output = run(args, cache, None);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    serde_json::from_slice(&output.stdout).unwrap()
}

fn run(args: &[&str], cache: &Path, input: Option<&[u8]>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sico"));
    command
        .current_dir(root())
        .env("SICO_CACHE_DIR", cache)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let runner = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runner/sico-runner/target/debug/sico-runner.exe");
    if runner.is_file() {
        command.env("SICO_RUNNER", runner);
    }
    if input.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command.spawn().unwrap();
    if let Some(input) = input {
        child.stdin.take().unwrap().write_all(input).unwrap();
    }
    child.wait_with_output().unwrap()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sico-harness-{tag}-{}-{}",
        std::process::id(),
        TEMP_ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn path(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
