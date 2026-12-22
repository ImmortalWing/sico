//! STEP-0713: the desktop host `open` command routes a granted `script.ui`
//! package to the in-process Script runner (`sico-runner --grant-ui`), and a
//! bare double-click reuses the app's persisted allow-persistent decision —
//! never an implicit auto-grant.
//!
//! The host binary is spawned so `SICO_RUNNER`, `FAKE_RUNNER_CAPTURE` and
//! `SICO_TEST_PERMISSION_CHOICE` are injected into the child (the workspace
//! forbids mutating this process's environment). `SICO_TEST_PERMISSION_CHOICE`
//! is the host's own headless seam: it short-circuits the native permission
//! dialog that would otherwise block on an interactive desktop.

use std::{
    ffi::OsString,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use ed25519_dalek::SigningKey;
use sico_package::{BuildScriptInput, build_script_v1, sign_development};
use wasm_encoder::{
    Component, ComponentExportKind, ComponentExportSection, ComponentImportSection,
    ComponentTypeRef, ComponentValType, PrimitiveValType,
};

static TEST_ID: AtomicU64 = AtomicU64::new(0);

#[test]
fn open_routes_a_granted_ui_package_to_the_script_runner_and_reuses_the_persisted_decision() {
    let root = test_dir();
    fs::create_dir_all(&root).unwrap();
    let package = root.join("ui.sapp");
    let store = root.join("store");
    let key_file = root.join("key.hex");
    let capture = root.join("runner-args.txt");
    let fake = root.join("fake-ui-runner.cmd");
    let seed = [71_u8; 32];
    fs::write(&package, signed_ui_package(&seed)).unwrap();
    fs::write(
        &key_file,
        format!(
            "{}\n",
            hex(SigningKey::from_bytes(&seed).verifying_key().as_bytes())
        ),
    )
    .unwrap();
    fs::write(
        &fake,
        "@echo off\r\necho %* > \"%FAKE_RUNNER_CAPTURE%\"\r\nexit /b 0\r\n",
    )
    .unwrap();

    // First open: the explicit grant routes the run to the Script runner and
    // the allow-persistent decision is recorded for a later bare double-click.
    let (status, error) = open(
        &package,
        &store,
        &key_file,
        &fake,
        &capture,
        &[
            "--grant".into(),
            "script.args".into(),
            "--grant".into(),
            "script.stdio".into(),
            "--grant".into(),
            "script.ui".into(),
        ],
    );
    assert_eq!(status, 0, "{error}");
    let first = fs::read_to_string(&capture).expect("the runner wrote its args");
    assert!(first.contains("--grant-ui"), "first open: {first}");
    assert!(
        !first.contains("--cancel-after-ms"),
        "interactive desktop GUI open must omit --cancel-after-ms: {first}"
    );

    // Bare double-click: no --grant, no --permission. The persisted decision
    // must be reused — there is no implicit auto-grant.
    let (status, error) = open(&package, &store, &key_file, &fake, &capture, &[]);
    assert_eq!(status, 0, "{error}");
    let second = fs::read_to_string(&capture).expect("the runner wrote its args");
    assert!(second.contains("--grant-ui"), "bare double-click: {second}");
    assert!(
        !second.contains("--cancel-after-ms"),
        "interactive desktop GUI bare open must omit --cancel-after-ms: {second}"
    );

    // An explicit `--permission deny` is never bypassed by the persisted
    // allow-persistent decision: the open fails closed and the runner is not
    // launched (P2-4).
    let deny_capture = root.join("deny-capture.txt");
    let (status, error) = open_with_args(
        &package,
        &store,
        &key_file,
        &fake,
        &deny_capture,
        &["--permission".into(), "deny".into()],
    );
    assert_ne!(status, 0, "deny must fail closed: {error}");
    assert!(
        error.contains("permission denied"),
        "deny names the refusal: {error}"
    );
    assert!(
        !deny_capture.exists(),
        "the runner must not be launched under an explicit deny"
    );

    fs::remove_dir_all(&root).unwrap();
}

fn run_permission_case(
    seed: &[u8; 32],
    label: &str,
    choice: &str,
    extra_args: &[&str],
) -> (i32, String, bool, PathBuf) {
    let root = test_dir();
    fs::create_dir_all(&root).unwrap();
    let package = root.join(format!("{label}.sapp"));
    let store = root.join("store");
    let key_file = root.join("key.hex");
    let capture = root.join("runner-args.txt");
    let fake = root.join("fake-ui-runner.cmd");
    fs::write(&package, signed_ui_package(seed)).unwrap();
    fs::write(
        &key_file,
        format!(
            "{}\n",
            hex(SigningKey::from_bytes(seed).verifying_key().as_bytes())
        ),
    )
    .unwrap();
    fs::write(
        &fake,
        "@echo off\r\necho %* > \"%FAKE_RUNNER_CAPTURE%\"\r\nexit /b 0\r\n",
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_sico-desktop-host"));
    command
        .arg("open")
        .arg(&package)
        .arg("--store")
        .arg(&store)
        .arg("--trusted-key")
        .arg(&key_file)
        .env("SICO_RUNNER", &fake)
        .env("FAKE_RUNNER_CAPTURE", &capture)
        .env("SICO_TEST_PERMISSION_CHOICE", choice)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for flag in extra_args {
        command.arg(flag);
    }
    let output = command.output().expect("sico-desktop-host launches");
    let code = output.status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let ran = capture.exists();
    (code, stderr, ran, root)
}

#[test]
fn permission_choice_seam_covers_deny_allow_once_and_allow_persistent() {
    let seed = [73_u8; 32];

    // 1. `deny` fails closed without launching the runner.
    let (code, stderr, ran, root) = run_permission_case(&seed, "deny", "deny", &[]);
    assert_ne!(code, 0, "deny must fail closed");
    assert!(stderr.contains("permission denied"), "stderr={stderr}");
    assert!(!ran, "deny must not launch runner");
    fs::remove_dir_all(&root).unwrap();

    // 2. `allow-once` launches once, then a second bare open with `deny` must NOT be persisted.
    let (code, stderr, ran, root) = run_permission_case(&seed, "once", "allow-once", &[]);
    assert_eq!(code, 0, "allow-once failed: {stderr}");
    assert!(ran, "allow-once must launch runner");
    let second_capture = root.join("second-args.txt");
    let second = Command::new(env!("CARGO_BIN_EXE_sico-desktop-host"))
        .arg("open")
        .arg(root.join("once.sapp"))
        .arg("--store")
        .arg(root.join("store"))
        .arg("--trusted-key")
        .arg(root.join("key.hex"))
        .env("SICO_RUNNER", root.join("fake-ui-runner.cmd"))
        .env("FAKE_RUNNER_CAPTURE", &second_capture)
        .env("SICO_TEST_PERMISSION_CHOICE", "deny")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("sico-desktop-host launches");
    assert_ne!(
        second.status.code().unwrap_or(-1),
        0,
        "allow-once must not persist"
    );
    assert!(
        !second_capture.exists(),
        "allow-once must not bypass second deny"
    );
    fs::remove_dir_all(&root).unwrap();

    // 3. `allow-persistent` persists so a second bare open succeeds without re-prompting.
    let (code, stderr, ran, root) = run_permission_case(&seed, "persist", "allow-persistent", &[]);
    assert_eq!(code, 0, "allow-persistent failed: {stderr}");
    assert!(ran, "allow-persistent must launch runner");
    let second_capture = root.join("second-args.txt");
    let second = Command::new(env!("CARGO_BIN_EXE_sico-desktop-host"))
        .arg("open")
        .arg(root.join("persist.sapp"))
        .arg("--store")
        .arg(root.join("store"))
        .arg("--trusted-key")
        .arg(root.join("key.hex"))
        .env("SICO_RUNNER", root.join("fake-ui-runner.cmd"))
        .env("FAKE_RUNNER_CAPTURE", &second_capture)
        .env(
            "SICO_TEST_PERMISSION_CHOICE",
            "invalid-would-fail-if-prompted",
        )
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("sico-desktop-host launches");
    assert_eq!(
        second.status.code().unwrap_or(-1),
        0,
        "allow-persistent must reuse persisted decision without re-prompting: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(second_capture.exists(), "persisted open must launch runner");
    fs::remove_dir_all(&root).unwrap();
}

/// Spawns `sico-desktop-host open` with the test runner and headless-permission
/// environment, passing `grant_flags` through verbatim.
fn open(
    package: &Path,
    store: &Path,
    key_file: &Path,
    fake: &Path,
    capture: &Path,
    grant_flags: &[OsString],
) -> (i32, String) {
    open_with_args(package, store, key_file, fake, capture, grant_flags)
}

/// Spawns `sico-desktop-host open` with the test runner and headless-permission
/// environment, passing `extra_args` (grants and `--permission`) verbatim.
fn open_with_args(
    package: &Path,
    store: &Path,
    key_file: &Path,
    fake: &Path,
    capture: &Path,
    extra_args: &[OsString],
) -> (i32, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sico-desktop-host"));
    command
        .arg("open")
        .arg(package)
        .arg("--store")
        .arg(store)
        .arg("--trusted-key")
        .arg(key_file)
        .env("SICO_RUNNER", fake)
        .env("FAKE_RUNNER_CAPTURE", capture)
        .env("SICO_TEST_PERMISSION_CHOICE", "allow-persistent")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for flag in extra_args {
        command.arg(flag);
    }
    let output = command.output().expect("sico-desktop-host launches");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// A signed Script v1 package whose Component imports the WASI CLI world plus
/// `sico:script/ui@1.0.0`, so the manifest derives exactly
/// `script.args` / `script.stdio` / `script.ui`.
fn signed_ui_package(seed: &[u8; 32]) -> Vec<u8> {
    let imports = [
        "sico:script/types@0.1.0",
        "wasi:io/error@0.2.12",
        "wasi:cli/environment@0.2.12",
        "wasi:io/streams@0.2.12",
        "wasi:cli/stdin@0.2.12",
        "wasi:cli/stdout@0.2.12",
        "wasi:cli/stderr@0.2.12",
        "wasi:cli/exit@0.2.12",
        "sico:script/ui@1.0.0",
    ];
    let mut import_section = ComponentImportSection::new();
    for name in imports {
        import_section.import(
            name,
            ComponentTypeRef::Value(ComponentValType::Primitive(PrimitiveValType::Bool)),
        );
    }
    let mut component = Component::new();
    component.section(&import_section);
    let mut exports = ComponentExportSection::new();
    for (index, _) in imports.iter().enumerate() {
        exports.export(
            format!("capability-probe-{index}"),
            ComponentExportKind::Value,
            u32::try_from(index).expect("component import index fits u32"),
            None,
        );
    }
    component.section(&exports);
    let component = component.finish();
    let unsigned = build_script_v1(BuildScriptInput {
        app_id: "dev.sico.script.ui".to_owned(),
        app_version: "0.1.0".to_owned(),
        component,
        resources: Vec::new(),
        semantics: "sico.ir.v0".to_owned(),
        wit_sha256: "a".repeat(64),
        adapter_sha256: "b".repeat(64),
        limits: sico_package::script_profile_limits(),
    })
    .expect("the UI script package builds");
    sign_development(&unsigned, seed).expect("the package signs")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut output, byte| {
        write!(output, "{byte:02x}").unwrap();
        output
    })
}

fn test_dir() -> PathBuf {
    std::env::temp_dir().join(format!(
        "sico-desktop-host-ui-{}-{}",
        std::process::id(),
        TEST_ID.fetch_add(1, Ordering::Relaxed)
    ))
}
