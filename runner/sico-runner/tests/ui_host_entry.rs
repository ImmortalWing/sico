//! Executable host `ui@1` wiring regression (M24 residual: the shipped host
//! entry did not call `with_ui_backend`, so a double-clicked UI guest could
//! never open a window).
//!
//! These tests pin the in-scope half of the fix: the runner library exposes a
//! typed capability inspection plus a native-backend constructor, and the CLI
//! uses them to either wire the real Direct2D backend on an explicit grant or
//! fail with a diagnostic. No renderer double is used here.

use sico_runner::{
    CancelToken, FsGrants, RunOutcome, Runner, RunnerLimits, ScriptInput, UiImport, ui::UiGrants,
};
use std::path::{Path, PathBuf};
use wasm_encoder::{ComponentBuilder, ComponentTypeRef, InstanceType};

fn component_with_ui_import(name: &str) -> Vec<u8> {
    let mut builder = ComponentBuilder::default();
    let ty = builder.type_instance(None, &InstanceType::new());
    builder.import(name, ComponentTypeRef::Instance(ty));
    builder.finish()
}

fn component_without_ui_import() -> Vec<u8> {
    ComponentBuilder::default().finish()
}

struct TempComponent(PathBuf);

impl TempComponent {
    fn new(label: &str, bytes: &[u8]) -> Self {
        let path = std::env::temp_dir().join(format!(
            "sico-ui-host-entry-{label}-{}.wasm",
            std::process::id()
        ));
        std::fs::write(&path, bytes).expect("write temp component");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempComponent {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn run_cli(component: &TempComponent, flags: &[&str]) -> (i32, String, String) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .args(flags)
        .arg(component.path())
        .output()
        .expect("spawn sico-runner");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn host_distinguishes_supported_unsupported_and_absent_ui_declarations() {
    let runner = Runner::new().expect("runner builds");
    assert_eq!(
        runner.component_ui_import(&component_without_ui_import()),
        UiImport::Absent
    );
    assert_eq!(
        runner.component_ui_import(&component_with_ui_import("sico:script/ui@1.0.0")),
        UiImport::Supported
    );
    assert_eq!(
        runner.component_ui_import(&component_with_ui_import("sico:script/ui@1.1.0")),
        UiImport::Supported
    );
    assert_eq!(
        runner.component_ui_import(&component_with_ui_import("sico:script/ui@2.0.0")),
        UiImport::Supported
    );
    assert_eq!(
        runner.component_ui_import(&component_with_ui_import("sico:script/ui@9.0.0")),
        UiImport::Unsupported("sico:script/ui@9.0.0".to_owned())
    );
}

#[test]
fn native_ui_backend_is_real_or_a_typed_no_window_refusal() {
    let runner = Runner::new().expect("runner builds");
    let result = runner.with_native_ui_backend(UiGrants { window: true });
    #[cfg(windows)]
    assert!(result.is_ok(), "Windows must build the real native backend");
    #[cfg(not(windows))]
    assert!(matches!(result, Err(sico_runner::ui::UiError::NoWindow)));
}

#[test]
fn cli_declines_a_declared_ui_capability_without_an_explicit_grant() {
    let component = TempComponent::new(
        "declined",
        &component_with_ui_import("sico:script/ui@1.0.0"),
    );
    let (exit, stdout, stderr) = run_cli(&component, &[]);
    assert_eq!(exit, 121, "stderr: {stderr}");
    assert!(stdout.is_empty());
    assert!(
        stderr.contains("\"class\":\"ui-capability-declined\""),
        "stderr: {stderr}"
    );
}

#[test]
fn cli_refuses_an_unsupported_ui_version_with_a_typed_diagnostic() {
    let component = TempComponent::new(
        "unsupported",
        &component_with_ui_import("sico:script/ui@9.0.0"),
    );
    let (exit, _, stderr) = run_cli(&component, &[]);
    assert_eq!(exit, 121, "stderr: {stderr}");
    assert!(
        stderr.contains("\"class\":\"ui-capability-unsupported\""),
        "stderr: {stderr}"
    );
}

#[test]
fn cli_grant_wires_the_native_backend_before_guest_launch() {
    let component =
        TempComponent::new("granted", &component_with_ui_import("sico:script/ui@1.0.0"));
    let (exit, _, stderr) = run_cli(&component, &["--grant-ui"]);
    if cfg!(windows) {
        // The minimal fixture has no `run` export, so launch still fails
        // typed; the point is that no UI wiring diagnostic was emitted.
        assert!(
            !stderr.contains("ui-capability-declined")
                && !stderr.contains("ui-backend-unavailable"),
            "stderr: {stderr}"
        );
        assert_ne!(exit, 0, "the fixture must not fake a successful guest run");
    } else {
        assert_eq!(exit, 121, "stderr: {stderr}");
        assert!(stderr.contains("\"class\":\"ui-backend-unavailable\""));
    }
}

#[test]
fn default_runner_never_fakes_a_window_for_a_declared_ui_import() {
    let component = component_with_ui_import("sico:script/ui@1.0.0");
    let runner = Runner::new().expect("runner builds");
    let input = ScriptInput {
        arguments: Vec::new(),
        stdin: Vec::new(),
    };
    let outcome = runner
        .run_program(
            &component,
            &input,
            &RunnerLimits::default(),
            &CancelToken::new(),
            &FsGrants::default(),
        )
        .expect("input bounds hold");
    assert!(
        matches!(outcome, RunOutcome::Launch(_) | RunOutcome::Incompatible(_)),
        "an unwired host must fail typed, not report guest success: {outcome:?}"
    );
}
