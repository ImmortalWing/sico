//! Black-box compiled-from-source acceptance tests for `sico:script/env@1.2.0`
//! Slices S2–S4 (`list_keys`, `get`, `platform`) and `E2028` shape checks.

use sico_runner::{
    CancelToken, EnvGrants, FsGrants, HttpPolicy, NetGrants, RunOutcome, Runner, RunnerLimits,
    ScriptInput,
};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};

const LIST_KEYS_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-env-s2-list-keys.sico");
const GET_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-env-s3-get.sico");
const PLATFORM_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-env-s4-platform.sico");

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "sico-env-source-{label}-{}-{}",
            std::process::id(),
            CALL.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn compile_source(dir: &TempDir, name: &str, source: &str) -> PathBuf {
    let source_path = dir.0.join(format!("{name}.sico"));
    let component_path = dir.0.join(format!("{name}.component.wasm"));
    std::fs::write(&source_path, source).expect("write source");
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
        &mut std::io::empty(),
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(
        exit,
        0,
        "sico build failed for {name}: {}",
        String::from_utf8_lossy(&stderr)
    );
    component_path
}

fn check_source(dir: &TempDir, name: &str, source: &str) -> (i32, String) {
    let source_path = dir.0.join(format!("{name}.sico"));
    std::fs::write(&source_path, source).expect("write source");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_cli::run(
        [
            std::ffi::OsString::from("sico"),
            std::ffi::OsString::from("check"),
            source_path.as_os_str().to_owned(),
        ],
        &mut std::io::empty(),
        &mut stdout,
        &mut stderr,
    );
    (exit, String::from_utf8_lossy(&stderr).into_owned())
}

fn run_in_process(component_bytes: &[u8], env: &EnvGrants, args: &[&str]) -> (i64, String) {
    let runner = Runner::new().expect("runner builds");
    let outcome = runner
        .run_program_with_env(
            component_bytes,
            &ScriptInput {
                arguments: args.iter().map(|s| (*s).to_owned()).collect(),
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
            &FsGrants::default(),
            &NetGrants::default(),
            &HttpPolicy::default(),
            env,
        )
        .expect("run completes");
    match outcome {
        RunOutcome::Output(out) => (
            out.exit_code,
            String::from_utf8_lossy(&out.stdout).into_owned(),
        ),
        other => panic!("expected RunOutcome::Output, got {other:?}"),
    }
}

#[test]
fn env_list_keys_empty_and_sorted_granted_only() {
    let dir = TempDir::new("list-keys");
    let component_path = compile_source(&dir, "list_keys", LIST_KEYS_SOURCE);
    let component_bytes = std::fs::read(&component_path).expect("read component");

    // 1. Default-deny: empty grant -> [].
    let (exit, stdout) = run_in_process(&component_bytes, &EnvGrants::default(), &[]);
    assert_eq!(exit, 0);
    assert_eq!(stdout, "count=0|keys=");

    // 2. Granted keys returned sorted regardless of grant insertion order.
    let mut grants = EnvGrants::default();
    grants.grant("ZEBRA_KEY").expect("grant ZEBRA_KEY");
    grants.grant("ALPHA_KEY").expect("grant ALPHA_KEY");
    grants.grant("MID_KEY").expect("grant MID_KEY");
    let (exit, stdout) = run_in_process(&component_bytes, &grants, &[]);
    assert_eq!(exit, 0);
    assert_eq!(stdout, "count=3|keys=ALPHA_KEY,MID_KEY,ZEBRA_KEY");

    // 3. Real CLI runner subprocess: ungranted ambient env vars never leak into list_keys.
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .env("UNGRANTED_AMBIENT_KEY", "secret")
        .env("ALPHA_KEY", "a")
        .args(["--allow-env", "ZEBRA_KEY", "--allow-env", "ALPHA_KEY"])
        .arg(&component_path)
        .output()
        .expect("spawn sico-runner");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "count=2|keys=ALPHA_KEY,ZEBRA_KEY"
    );
}

#[test]
fn env_get_covers_denied_secret_none_some_empty_some_value_and_invalid_input() {
    let dir = TempDir::new("get");
    let component_path = compile_source(&dir, "env_get", GET_SOURCE);

    // Register a secret name in --secret-file to verify registry-wins over --allow-env.
    let secret_path = dir.0.join("secrets.json");
    std::fs::write(
        &secret_path,
        r#"[{"name":"SECRET_TOKEN","value":"opaque","endpoint":"https://localhost:8443","header":"Authorization"}]"#,
    )
    .expect("write secret file");

    let overlong_key = "k".repeat(257);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .env("SET_VAR", "hello-env")
        .env("EMPTY_VAR", "")
        .env_remove("UNSET_VAR")
        .env("UNGRANTED_VAR", "should-not-leak")
        .env("SECRET_TOKEN", "top-secret")
        .arg("--secret-file")
        .arg(&secret_path)
        .args([
            "--allow-env",
            "SET_VAR",
            "--allow-env",
            "EMPTY_VAR",
            "--allow-env",
            "UNSET_VAR",
            "--allow-env",
            "SECRET_TOKEN",
        ])
        .arg(&component_path)
        .args([
            "--",
            "SET_VAR",
            "EMPTY_VAR",
            "UNSET_VAR",
            "UNGRANTED_VAR",
            "SECRET_TOKEN",
            "",
            &overlong_key,
        ])
        .output()
        .expect("spawn sico-runner");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "some:hello-env|some:|none|denied|denied|invalid-input|invalid-input"
    );
}

#[test]
fn env_platform_matches_target_and_stays_frozen_across_calls() {
    let dir = TempDir::new("platform");
    let component_path = compile_source(&dir, "platform", PLATFORM_SOURCE);
    let component_bytes = std::fs::read(&component_path).expect("read component");

    let expected = if cfg!(all(windows, target_arch = "x86_64")) {
        "windows:x86-64"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux:x86-64"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos:aarch64"
    } else {
        panic!("add expected PlatformTag mapping for host target");
    };

    // In-process runner with default-deny EnvGrants (platform() requires no key grant).
    let (exit, stdout) = run_in_process(&component_bytes, &EnvGrants::default(), &[]);
    assert_eq!(exit, 0);
    assert_eq!(stdout, expected);

    // Real CLI runner subprocess.
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg(&component_path)
        .output()
        .expect("spawn sico-runner");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

#[test]
fn env_malformed_declarations_fail_with_e2028() {
    let dir = TempDir::new("e2028");
    let cases = [
        (
            "missing_env_error",
            "function main() returns U64:\n  let _r = sico.env.get(\"K\")\n  return U64.literal(0)\nend function\n",
        ),
        (
            "reordered_env_error",
            "enum EnvError:\n  case Io\n  case Denied\n  case InvalidInput\n  case ResourceLimit\nend enum\nfunction main() returns U64:\n  let _r = sico.env.get(\"K\")\n  return U64.literal(0)\nend function\n",
        ),
        (
            "payload_env_error",
            "enum EnvError:\n  case Denied(msg: Text)\n  case InvalidInput\n  case ResourceLimit\n  case Io\nend enum\nfunction main() returns U64:\n  let _r = sico.env.get(\"K\")\n  return U64.literal(0)\nend function\n",
        ),
        (
            "missing_platform_tag",
            "function main() returns U64:\n  let _p = sico.env.platform()\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_platform_tag_fields",
            "enum EnvOs:\n  case Windows\n  case Linux\n  case Macos\n  case Unknown\nend enum\nenum EnvArch:\n  case X86_64\n  case Aarch64\n  case Unknown\nend enum\nrecord PlatformTag:\n  field cpu: EnvArch\n  field os: EnvOs\nend record\nfunction main() returns U64:\n  let _p = sico.env.platform()\n  return U64.literal(0)\nend function\n",
        ),
        (
            "reordered_env_os",
            "enum EnvOs:\n  case Linux\n  case Windows\n  case Macos\n  case Unknown\nend enum\nenum EnvArch:\n  case X86_64\n  case Aarch64\n  case Unknown\nend enum\nrecord PlatformTag:\n  field os: EnvOs\n  field cpu: EnvArch\nend record\nfunction main() returns U64:\n  let _p = sico.env.platform()\n  return U64.literal(0)\nend function\n",
        ),
    ];

    for (label, source) in cases {
        let (exit, stderr) = check_source(&dir, label, source);
        assert_ne!(exit, 0, "{label}: expected E2028 failure");
        assert!(
            stderr.contains("E2028"),
            "{label}: expected E2028 diagnostic, got:\n{stderr}"
        );
    }
}
