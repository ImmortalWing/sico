use std::{
    ffi::OsString,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

use ed25519_dalek::SigningKey;
use sico_codegen_wasm::compile_component;
use sico_desktop_host::{EXIT_ERROR, EXIT_SUCCESS, run, windows_association_plan};
use sico_host_core::InstalledRevision;
use sico_ir::lower_core;
use sico_package::{BuildInput, RuntimeLimits, build_unsigned, sign_development};
use sico_source::{SourceFile, SourceId};

static TEST_ID: AtomicU64 = AtomicU64::new(0);

#[test]
fn signed_package_installs_runs_and_uninstalls_through_desktop_entrypoint() {
    let Some(runtime) = std::env::var_os("SICO_TEST_WASMTIME") else {
        return;
    };
    let root = test_directory();
    fs::create_dir_all(&root).unwrap();
    let package_path = root.join("answer.sapp");
    let trusted_key = root.join("trusted-key.hex");
    let seed = [51_u8; 32];
    fs::write(&package_path, signed_answer(&seed)).unwrap();
    fs::write(
        &trusted_key,
        format!(
            "{}\n",
            hex(SigningKey::from_bytes(&seed).verifying_key().as_bytes())
        ),
    )
    .unwrap();
    let store = root.join("store");

    let (status, output, error) = invoke(vec![
        "host".into(),
        "install".into(),
        package_path.as_os_str().into(),
        "--store".into(),
        store.as_os_str().into(),
        "--trusted-key".into(),
        trusted_key.as_os_str().into(),
    ]);
    assert_eq!(status, EXIT_SUCCESS, "{error}");
    let installed: InstalledRevision = serde_json::from_str(output.trim()).unwrap();

    let (status, output, error) = invoke(vec![
        "host".into(),
        "open".into(),
        package_path.as_os_str().into(),
        "--store".into(),
        store.as_os_str().into(),
        "--trusted-key".into(),
        trusted_key.as_os_str().into(),
        "--runtime".into(),
        runtime,
    ]);
    assert_eq!(status, EXIT_SUCCESS, "{error}");
    assert_eq!(output.trim(), "42");

    let (status, output, error) = invoke(vec![
        "host".into(),
        "uninstall".into(),
        installed.app_identity.into(),
        "--store".into(),
        store.as_os_str().into(),
    ]);
    assert_eq!(status, EXIT_SUCCESS, "{error}");
    assert_eq!(output.trim(), "removed=true");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn association_plan_is_per_user_and_passes_one_quoted_path() {
    let executable = std::env::current_exe().unwrap();
    let plan = windows_association_plan(&executable).unwrap();
    assert_eq!(plan.len(), 8);
    assert!(
        plan.iter()
            .all(|operation| operation.key.starts_with("HKCU\\"))
    );
    let open = plan
        .iter()
        .find(|operation| operation.key.ends_with("shell\\open\\command"))
        .unwrap();
    assert!(open.value.ends_with(" open \"%1\""));
    assert!(!open.value.contains("cmd.exe"));
}

#[test]
fn association_plan_uses_launcher_exe_name_and_sibling_icon() {
    let root = test_directory();
    fs::create_dir_all(&root).unwrap();
    let launcher = root.join("sico-desktop-launcher.exe");
    fs::write(&launcher, b"placeholder").unwrap();
    let plan = windows_association_plan(&launcher).unwrap();
    #[cfg(windows)]
    for item in &plan {
        assert!(
            !item.value.contains(r"\\?\"),
            "Explorer cannot resolve {item:?}"
        );
    }
    let supported = plan
        .iter()
        .find(|operation| operation.key.ends_with("\\SupportedTypes"))
        .unwrap();
    assert_eq!(
        supported.key,
        r"HKCU\Software\Classes\Applications\sico-desktop-launcher.exe\SupportedTypes"
    );
    let sapp_icon = plan
        .iter()
        .find(|operation| operation.key == r"HKCU\Software\Classes\Sico.Sapp\DefaultIcon")
        .unwrap();
    assert!(sapp_icon.value.ends_with("sico-file.ico"));
    let sico_icon = plan
        .iter()
        .find(|operation| operation.key == r"HKCU\Software\Classes\Sico.Source\DefaultIcon")
        .unwrap();
    assert!(sico_icon.value.ends_with("sico-file.ico"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn typed_ui_preview_validates_without_starting_a_window() {
    let root = test_directory();
    fs::create_dir_all(&root).unwrap();
    let model = root.join("model.json");
    fs::write(
        &model,
        r#"{"schema":"sico.ui.model.v0","root":{"id":"root","kind":"window","text":null,"accessibility_label":null,"children":[{"id":"message","kind":"text","text":"Hello from Sico","accessibility_label":null,"children":[]}]}}"#,
    )
    .unwrap();
    let (status, output, error) = invoke(vec![
        "host".into(),
        "ui-preview".into(),
        model.as_os_str().into(),
        "--validate-only".into(),
    ]);
    assert_eq!(status, EXIT_SUCCESS, "{error}");
    assert_eq!(output.trim(), "validated-ui-nodes=2");

    fs::write(&model, b"{}\n").unwrap();
    let (status, _, _) = invoke(vec![
        "host".into(),
        "ui-preview".into(),
        model.as_os_str().into(),
        "--validate-only".into(),
    ]);
    assert_eq!(status, EXIT_ERROR);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bare_open_without_flags_does_not_usage_exit() {
    let root = test_directory();
    fs::create_dir_all(&root).unwrap();
    let package_path = root.join("answer.sapp");
    let seed = [67_u8; 32];
    fs::write(&package_path, signed_answer(&seed)).unwrap();

    // Explorer double-click invokes exactly `open "%1"` with no --store,
    // --trusted-key or --runtime. The host must not fail with a clap usage
    // error; it has to resolve defaults and reach the trust path. With no
    // runtime configured the open then stops at a typed "no runtime" error,
    // which is past the usage gate this regression pins.
    //
    // The host binary is spawned so `SICO_TEST_PERMISSION_CHOICE` can be
    // injected into the child (the workspace forbids mutating this process's
    // environment), matching the non-interactive pattern ui_runner_open.rs
    // uses. This keeps the regression headless and deterministic regardless of
    // whether a permission dialog would appear. The `-Scope core` hang this
    // test was implicated in is NOT proven to come from that dialog: the
    // dialog is reached only when `--permission` is absent (lib.rs:433/:511
    // gate it behind `matches.get_one("permission")`), and this test supplies
    // `--permission allow-persistent`, so the code refutes the dialog path
    // here. The hang's actual cause remains unidentified; the child-seam spawn
    // is hardening, not a demonstrated root-cause fix.
    let (status, _output, error) = invoke_child_isolated(
        vec![
            "open".into(),
            package_path.as_os_str().into(),
            "--permission".into(),
            "allow-persistent".into(),
        ],
        &root,
    );
    assert!(
        !error.contains("required arguments were not provided"),
        "bare open must not usage-exit; got: {error}"
    );
    assert_eq!(status, EXIT_ERROR, "{error}");
    assert!(error.contains("no Wasmtime runtime found"), "{error}");

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn launcher_without_arguments_uses_native_error_dialog_seam() {
    let root = test_directory();
    fs::create_dir_all(&root).unwrap();
    let capture = root.join("error-dialog.txt");
    let output = Command::new(env!("CARGO_BIN_EXE_sico-desktop-launcher"))
        .env("SICO_TEST_ERROR_DIALOG_CAPTURE", &capture)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("sico-desktop-launcher launches");
    assert_eq!(output.status.code(), Some(EXIT_ERROR));
    let captured = fs::read_to_string(&capture).expect("error dialog capture file written");
    assert!(
        captured.contains("Sico Application Error"),
        "expected title in capture: {captured}"
    );
    assert!(
        captured.contains("Usage:"),
        "expected usage message in capture: {captured}"
    );
    fs::remove_dir_all(root).unwrap();
}

fn signed_answer(seed: &[u8; 32]) -> Vec<u8> {
    let source = SourceFile::from_text(
        SourceId::new(1),
        "answer.sico",
        "function main() returns Int:\n  return 40 + 2\nend function\n",
    )
    .unwrap();
    let component = compile_component(&lower_core(&source).unwrap()).unwrap();
    let unsigned = build_unsigned(BuildInput {
        app_id: "dev.sico.desktop-answer".to_owned(),
        app_version: "1.0.0".to_owned(),
        component,
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .unwrap();
    sign_development(&unsigned, seed).unwrap()
}

fn invoke(args: Vec<OsString>) -> (i32, String, String) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = run(args, &mut stdout, &mut stderr);
    (
        status,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

/// Spawns the `sico-desktop-host` binary isolated from any host-installed
/// Wasmtime runtime (`SICO_WASMTIME` or `%LOCALAPPDATA%\Programs\Sico`).
fn invoke_child_isolated(args: Vec<OsString>, local_app_data: &Path) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_sico-desktop-host"))
        .args(args)
        .env("SICO_TEST_PERMISSION_CHOICE", "allow-persistent")
        .env("LOCALAPPDATA", local_app_data)
        .env_remove("SICO_WASMTIME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("sico-desktop-host launches");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut output, byte| {
        write!(output, "{byte:02x}").unwrap();
        output
    })
}

fn test_directory() -> PathBuf {
    std::env::temp_dir().join(format!(
        "sico-desktop-host-test-{}-{}",
        std::process::id(),
        TEST_ID.fetch_add(1, Ordering::Relaxed)
    ))
}
