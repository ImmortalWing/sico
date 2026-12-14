//! STEP-0713: a granted `script.ui` capability routes the run to the in-process
//! Script runner (`sico-runner --grant-ui`), never to Wasmtime.
//!
//! The runner executable is resolved from `SICO_RUNNER`, then a sibling
//! `bin/sico-runner(.exe)`, then `PATH`; a missing runner is a typed refusal
//! (`RunnerUnavailable`), never a silent wasmtime fallback. The environment
//! leg of that resolution and the `--grant-ui` launch contract are exercised
//! through the spawned `sico-app run` test in `sico-app-cli` (env is injected
//! there via `Command.env`, which the workspace forbids doing in-process).

use std::collections::BTreeSet;

use sico_package::{
    AuthorizedPackage, BuildScriptInput, TrustStatus, TrustedPackage, authorize, build_script_v1,
    verify,
};
use sico_runtime::{
    HostLimits, PackageRuntimeError, requires_ui_runner, run_authorized_package_with_arguments,
};
use wasm_encoder::{
    Component, ComponentExportKind, ComponentExportSection, ComponentImportSection,
    ComponentTypeRef, ComponentValType, PrimitiveValType,
};

#[test]
fn a_script_ui_package_requires_the_runner() {
    let package = authorized_ui_package();
    assert!(requires_ui_runner(&package));
}

#[test]
fn a_package_without_script_ui_does_not_require_the_runner() {
    let package = authorized_ui_package();
    let mut scalar = package.clone();
    scalar
        .granted_capabilities
        .remove(sico_package::SCRIPT_UI_CAPABILITY);
    assert!(!requires_ui_runner(&scalar));
}

#[test]
fn a_capability_outside_the_runner_trio_is_refused_typed() {
    // The v1 manifest allowlist keeps a real package to the script trio, so
    // this guard is exercised by constructing the authorized set directly:
    // the runner path cannot serve app-scoped storage and must refuse it
    // typed rather than silently degrade or fall back to Wasmtime.
    let mut package = authorized_ui_package();
    package
        .granted_capabilities
        .insert("storage.read-write".to_owned());
    let error = run_authorized_package_with_arguments(
        std::ffi::OsStr::new("wasmtime-ignored"),
        &package,
        None,
        &HostLimits::default(),
        &[],
    )
    .expect_err("storage is refused on the runner path");
    assert!(matches!(
        error,
        PackageRuntimeError::UnsupportedRunnerCapability(ref capabilities)
            if capabilities == &vec!["storage.read-write".to_owned()]
    ));
}

/// A Script package whose Component imports the WASI CLI world plus
/// `sico:script/ui@1.0.0`, so the v1 manifest derives exactly
/// `script.args` / `script.stdio` / `script.ui`.
fn authorized_ui_package() -> AuthorizedPackage {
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

    let package = build_script_v1(BuildScriptInput {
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
    let verified = verify(&package).expect("the package verifies");
    assert_eq!(
        verified.manifest.capabilities,
        vec![
            sico_package::SCRIPT_ARGS_CAPABILITY.to_owned(),
            sico_package::SCRIPT_STDIO_CAPABILITY.to_owned(),
            sico_package::SCRIPT_UI_CAPABILITY.to_owned(),
        ]
    );
    let trusted = TrustedPackage {
        package: verified,
        trust: TrustStatus::UnsignedDevelopment,
    };
    authorize(
        trusted,
        &BTreeSet::from([
            sico_package::SCRIPT_ARGS_CAPABILITY.to_owned(),
            sico_package::SCRIPT_STDIO_CAPABILITY.to_owned(),
            sico_package::SCRIPT_UI_CAPABILITY.to_owned(),
        ]),
    )
    .expect("granting the derived capabilities closes the package")
}
