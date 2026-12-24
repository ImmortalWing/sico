use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicI64, AtomicU64, Ordering},
};

use sico_app_cli::{EXIT_SUCCESS, EXIT_TOOL_ERROR};
use sico_codegen_wasm::compile_component;
use sico_ir::lower_core;
use sico_package::{BuildScriptInput, build_script_v1, verify};
use sico_source::{SourceFile, SourceId};
use wasm_encoder::{
    Component, ComponentExportKind, ComponentExportSection, ComponentImportSection,
    ComponentTypeRef, ComponentValType, PrimitiveValType,
};

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[test]
fn pack_and_inspect_are_deterministic_and_separate_from_the_compiler() {
    let component = temp("component.wasm");
    let first = temp("first.sapp");
    let second = temp("second.sapp");
    fs::write(&component, scalar_component()).unwrap();

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--output",
            path(&first),
            path(&component),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS, "{}", String::from_utf8_lossy(&stderr));
    assert_eq!(
        verify(&fs::read(&first).unwrap()).unwrap().manifest.app.id,
        "dev.sico.app"
    );

    stdout.clear();
    stderr.clear();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--output",
            path(&second),
            path(&component),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS);
    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());

    stdout.clear();
    stderr.clear();
    let exit = sico_app_cli::run(
        ["sico-app", "inspect", "--json", path(&first)],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS);
    let value: serde_json::Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(value["schema"], "sico.sapp.inspect.v0");
    assert_eq!(value["trust"]["status"], "unsigned-development");

    fs::remove_file(component).unwrap();
    fs::remove_file(first).unwrap();
    fs::remove_file(second).unwrap();
}

#[test]
fn run_requires_an_explicit_trust_mode() {
    let package = temp("missing.sapp");
    fs::write(&package, b"not-a-package").unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        ["sico-app", "run", path(&package)],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_TOOL_ERROR);
    assert!(String::from_utf8_lossy(&stderr).contains("requires --trusted-key"));
    fs::remove_file(package).unwrap();
}

fn scalar_component() -> Vec<u8> {
    let source = SourceFile::from_text(
        SourceId::new(1),
        "answer.sico",
        "function main() returns Int:\n  return 42\nend function\n",
    )
    .unwrap();
    compile_component(&lower_core(&source).unwrap()).unwrap()
}

fn temp(suffix: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "sico-app-cli-{}-{}-{suffix}",
        std::process::id(),
        TEMP_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

fn path(path: &std::path::Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn script_fuel_is_positive_explicit_and_carried_by_the_manifest() {
    let input = temp("fuel.wasm");
    let output = temp("fuel.sapp");
    fs::write(
        &input,
        sico_app_cli::compose::compose_script_command(
            &echo_program(),
            &sico_app_cli::compose::script_adapter_component(),
        ),
    )
    .unwrap();
    for fuel in ["0", "-1", "18446744073709551616", "10000000"] {
        let exit = sico_app_cli::run(
            [
                "sico-app",
                "pack",
                "--script",
                "--fuel",
                fuel,
                "-o",
                path(&output),
                path(&input),
            ],
            &mut Vec::new(),
            &mut Vec::new(),
        );
        assert_eq!(exit == EXIT_SUCCESS, fuel == "10000000");
    }
    let package = verify(&fs::read(&output).unwrap()).unwrap();
    assert_eq!(package.manifest.limits.fuel, 10_000_000);
    fs::remove_file(input).unwrap();
    fs::remove_file(output).unwrap();
}

#[test]
fn pack_script_builds_a_strict_v1_package_with_verified_closure() {
    let program_component = echo_program();
    let adapter = sico_app_cli::compose::script_adapter_component();
    let composed = sico_app_cli::compose::compose_script_command(&program_component, &adapter);
    let command = temp("echo.command.wasm");
    let package = temp("echo.sapp");
    fs::write(&command, &composed).unwrap();

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--script",
            "--output",
            path(&package),
            path(&command),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS, "{}", String::from_utf8_lossy(&stderr));
    let verified = verify(&fs::read(&package).unwrap()).unwrap();
    assert_eq!(verified.manifest.schema, "sico.sapp.manifest.v1");
    let script = verified.manifest.script.as_ref().unwrap();
    assert_eq!(script.world, "sico:script/program@0.1.0");
    assert_eq!(script.adapter.id, "sico:script/adapter@0.1.0");
    assert_eq!(
        script.adapter.sha256,
        sico_package::sha256_hex(&sico_app_cli::compose::script_adapter_component())
    );
    assert_eq!(script.wit.sha256.len(), 64);
    assert_eq!(script.semantics, sico_ir::SCHEMA);

    // Import/capability closure: the composed command imports map exactly to
    // the declared script.args/script.stdio capabilities.
    let trusted = sico_package::TrustedPackage {
        package: verified,
        trust: sico_package::TrustStatus::UnsignedDevelopment,
    };
    let grants =
        std::collections::BTreeSet::from(["script.args".to_owned(), "script.stdio".to_owned()]);
    let authorized = sico_package::authorize(trusted, &grants).unwrap();
    assert_eq!(authorized.granted_capabilities, grants);

    let trusted = sico_package::TrustedPackage {
        package: verify(&fs::read(&package).unwrap()).unwrap(),
        trust: sico_package::TrustStatus::UnsignedDevelopment,
    };
    assert!(matches!(
        sico_package::authorize(trusted, &std::collections::BTreeSet::new()),
        Err(sico_package::PackageError::HostDenied(_))
    ));

    // A v0 scalar component under --script fails closed: its import closure
    // cannot carry script capabilities.
    let scalar = temp("scalar.wasm");
    let scalar_package = temp("scalar.sapp");
    fs::write(&scalar, scalar_component()).unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--script",
            "--output",
            path(&scalar_package),
            path(&scalar),
        ],
        &mut stdout,
        &mut stderr,
    );
    let _ = (exit, stdout, stderr);
    // pack itself succeeds structurally (closure is an authorize-time gate);
    // authorization must fail instead.
    let verified = verify(&fs::read(&scalar_package).unwrap());
    if let Ok(verified) = verified {
        let trusted = sico_package::TrustedPackage {
            package: verified,
            trust: sico_package::TrustStatus::UnsignedDevelopment,
        };
        assert!(sico_package::authorize(trusted, &grants).is_err());
    }
    fs::remove_file(command).unwrap();
    fs::remove_file(package).unwrap();
    fs::remove_file(scalar).unwrap();
    fs::remove_file(scalar_package).unwrap();
}

/// The never-e2e-tested seam (`sico-app run` on a `--script` package):
/// the composed component is a `wasi:cli` command exporting `run`, so the
/// Runtime must execute it without `--invoke main()`, forward stdin into
/// the `ScriptInput` channel, and propagate the guest exit code verbatim.
#[allow(clippy::too_many_lines)]
#[test]
fn run_executes_a_script_package_end_to_end() {
    let Some(runtime) = std::env::var_os("SICO_TEST_WASMTIME") else {
        // run-ci sets SICO_TEST_WASMTIME; without a runtime binary the
        // launch seam cannot be exercised.
        return;
    };
    let program_component = echo_program();
    let adapter = sico_app_cli::compose::script_adapter_component();
    let composed = sico_app_cli::compose::compose_script_command(&program_component, &adapter);
    let command = temp("echo-run.command.wasm");
    let package = temp("echo-run.sapp");
    fs::write(&command, &composed).unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--script",
            "--output",
            path(&package),
            path(&command),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS, "{}", String::from_utf8_lossy(&stderr));

    let mut child = Command::new(env!("CARGO_BIN_EXE_sico-app"))
        .args([
            "run",
            "--allow-unsigned-dev",
            "--runtime",
            runtime.to_str().unwrap(),
            "--grant",
            "script.args",
            "--grant",
            "script.stdio",
            path(&package),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sico-app launches");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"ping")
        .unwrap();
    let out = child.wait_with_output().expect("sico-app waits");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ping",
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        out.status.code(),
        Some(EXIT_SUCCESS),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    // The guest's mapped Script result drives the exit: a nonzero
    // exit_code field collapses to process exit 1 (adapter contract —
    // exact 0..=119 codes are a direct-runner contract), which this path
    // propagates verbatim instead of reclassifying as a Runtime fault.
    EXIT_CODE.store(7, Ordering::Relaxed);
    let composed = sico_app_cli::compose::compose_script_command(&echo_program(), &adapter);
    let command = temp("echo-exit7.command.wasm");
    let package = temp("echo-exit7.sapp");
    fs::write(&command, &composed).unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--script",
            "--output",
            path(&package),
            path(&command),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS, "{}", String::from_utf8_lossy(&stderr));
    let mut child = Command::new(env!("CARGO_BIN_EXE_sico-app"))
        .args([
            "run",
            "--allow-unsigned-dev",
            "--runtime",
            runtime.to_str().unwrap(),
            "--grant",
            "script.args",
            "--grant",
            "script.stdio",
            path(&package),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sico-app launches");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"ping")
        .unwrap();
    let out = child.wait_with_output().expect("sico-app waits");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ping",
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        out.status.code(),
        Some(1),
        "nonzero exit_code collapses to 1"
    );
    EXIT_CODE.store(0, Ordering::Relaxed);

    fs::remove_file(command).unwrap();
    fs::remove_file(package).unwrap();
}

/// P1-1: a non-`script.ui` Script package (the Wasmtime path) has no typed
/// `args` seam, so `sico-app run -- <args>` is a typed refusal instead of a
/// silent drop. The refusal happens before any runtime launch, so a fake
/// `--runtime` is never invoked.
#[test]
fn run_refuses_arguments_on_the_wasmtime_script_path() {
    let program = echo_program();
    let adapter = sico_app_cli::compose::script_adapter_component();
    let composed = sico_app_cli::compose::compose_script_command(&program, &adapter);
    let command = temp("non-ui.command.wasm");
    let package = temp("non-ui.sapp");
    fs::write(&command, &composed).unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--script",
            "--output",
            path(&package),
            path(&command),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS, "{}", String::from_utf8_lossy(&stderr));

    let fake = temp("fake-runtime.cmd");
    let capture = temp("fake-runtime-args.txt");
    fs::write(
        &fake,
        "@echo off\r\necho %* > \"%FAKE_RUNTIME_CAPTURE%\"\r\nexit /b 0\r\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sico-app"))
        .args([
            "run",
            "--allow-unsigned-dev",
            "--runtime",
            path(&fake),
            "--grant",
            "script.args",
            "--grant",
            "script.stdio",
            path(&package),
            "--",
            "hello",
            "--world",
        ])
        .env("FAKE_RUNTIME_CAPTURE", &capture)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("sico-app launches");
    assert_eq!(
        output.status.code(),
        Some(EXIT_TOOL_ERROR),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("does not accept application arguments"),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !capture.exists(),
        "the runtime must not be launched when arguments are refused"
    );

    fs::remove_file(command).unwrap();
    fs::remove_file(package).unwrap();
    fs::remove_file(fake).unwrap();
    let _ = fs::remove_file(capture);
}

const DEV_SEED_HEX: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

/// M4 audit: the `explicit trust` gate was marked pass, but no CLI test ever
/// exercised `pack --sign-key` → `inspect --trusted-key`; all run tests used
/// `--allow-unsigned-dev`. Pin the full development-trust chain here using only
/// the verify/inspect path (no Wasmtime spawn required): sign with a seed,
/// read the public key out of `inspect --json`, confirm the correct key yields
/// `development-trusted` and a wrong key is refused.
#[test]
fn pack_sign_key_and_inspect_trusted_key_close_the_explicit_trust_chain() {
    let component = temp("trust.component.wasm");
    let signed = temp("trust-signed.sapp");
    let seed = temp("trust-seed.hex");
    let good_key = temp("trust-public.hex");
    let wrong_key = temp("trust-wrong.hex");
    fs::write(&component, scalar_component()).unwrap();
    fs::write(&seed, format!("{DEV_SEED_HEX}\n")).unwrap();
    fs::write(&wrong_key, format!("{}\n", "ff".repeat(32))).unwrap();

    // 1. pack --sign-key produces a signed package.
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--sign-key",
            path(&seed),
            "--output",
            path(&signed),
            path(&component),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(
        exit,
        EXIT_SUCCESS,
        "pack --sign-key: {}",
        String::from_utf8_lossy(&stderr)
    );

    // 2. inspect --json exposes the signer's public key.
    stdout.clear();
    stderr.clear();
    let exit = sico_app_cli::run(
        ["sico-app", "inspect", "--json", path(&signed)],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS, "{}", String::from_utf8_lossy(&stderr));
    let inspection: serde_json::Value = serde_json::from_slice(&stdout).unwrap();
    let public_key = inspection["trust"]["public_key"]
        .as_str()
        .expect("signed package has a public_key");
    assert_eq!(public_key.len(), 64, "public key is 32-byte lowercase hex");
    assert_ne!(public_key, "ff".repeat(32), "signer is not the wrong key");
    fs::write(&good_key, format!("{public_key}\n")).unwrap();

    // 3. inspect --trusted-key with the correct key => development-trusted.
    stdout.clear();
    stderr.clear();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "inspect",
            "--trusted-key",
            path(&good_key),
            "--json",
            path(&signed),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS, "{}", String::from_utf8_lossy(&stderr));
    let trusted: serde_json::Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(trusted["trust"]["status"], "development-trusted");

    // 4. a wrong key is refused (fail-closed).
    stdout.clear();
    stderr.clear();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "inspect",
            "--trusted-key",
            path(&wrong_key),
            "--json",
            path(&signed),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_TOOL_ERROR, "wrong trusted key must be refused");
    assert!(
        String::from_utf8_lossy(&stderr).contains("signature verification failed"),
        "{}",
        String::from_utf8_lossy(&stderr)
    );

    for p in [component, signed, seed, good_key, wrong_key] {
        fs::remove_file(p).unwrap();
    }
}

/// M3/M4 audit: the `Runtime lookup` gate was marked proven, but every CLI
/// test passed an explicit `--runtime`; the default resolution chain
/// (explicit > `SICO_WASMTIME` > bundled > PATH) was never exercised. Pin the
/// `SICO_WASMTIME` leg here by launching with no `--runtime` at all.
#[test]
fn run_resolves_runtime_from_env_without_explicit_flag() {
    let Some(runtime) = std::env::var_os("SICO_TEST_WASMTIME") else {
        return; // run-ci supplies a Wasmtime binary; skip without one.
    };
    let program_component = echo_program();
    let adapter = sico_app_cli::compose::script_adapter_component();
    let composed = sico_app_cli::compose::compose_script_command(&program_component, &adapter);
    let command = temp("env-runtime.command.wasm");
    let package = temp("env-runtime.sapp");
    fs::write(&command, &composed).unwrap();

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_app_cli::run(
        [
            "sico-app",
            "pack",
            "--script",
            "--output",
            path(&package),
            path(&command),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, EXIT_SUCCESS, "{}", String::from_utf8_lossy(&stderr));

    // Deliberately NO `--runtime`: resolution must fall back to SICO_WASMTIME.
    let mut child = Command::new(env!("CARGO_BIN_EXE_sico-app"))
        .args([
            "run",
            "--allow-unsigned-dev",
            "--grant",
            "script.args",
            "--grant",
            "script.stdio",
            path(&package),
        ])
        .env("SICO_WASMTIME", &runtime)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sico-app launches");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"ping")
        .unwrap();
    let out = child.wait_with_output().expect("sico-app waits");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ping",
        "default runtime lookup failed; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        out.status.code(),
        Some(EXIT_SUCCESS),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    fs::remove_file(command).unwrap();
    fs::remove_file(package).unwrap();
}

static EXIT_CODE: AtomicI64 = AtomicI64::new(0);

fn echo_program() -> Vec<u8> {
    use sico_ir::{
        Block, BlockId, ConstructField, Function, FunctionId, Instruction, Module, Operation,
        Parameter, SourceRange, Terminator, Type, ValueId,
    };
    let range = SourceRange { start: 0, end: 0 };
    let script_result = || Type::Result {
        ok: Box::new(Type::Named("ScriptOutput".into())),
        error: Box::new(Type::Named("ScriptError".into())),
    };
    let mut module = Module::new("echo.sico", 0);
    module.functions.push(Function {
        id: FunctionId(1),
        name: "run".into(),
        parameters: vec![Parameter {
            id: ValueId(0),
            name: "input".into(),
            ty: Type::Named("ScriptInput".into()),
            range,
        }],
        return_type: script_result(),
        effects: Vec::new(),
        locals: Vec::new(),
        entry: BlockId(0),
        blocks: vec![Block {
            id: BlockId(0),
            instructions: vec![
                Instruction {
                    result: ValueId(1),
                    ty: Type::Bytes,
                    operation: Operation::Project {
                        base: ValueId(0),
                        field: "stdin".into(),
                    },
                    range,
                },
                Instruction {
                    result: ValueId(2),
                    ty: Type::Bytes,
                    operation: Operation::ConstBytes(Vec::new()),
                    range,
                },
                Instruction {
                    result: ValueId(3),
                    ty: Type::I64,
                    operation: Operation::ConstI64(EXIT_CODE.load(Ordering::Relaxed)),
                    range,
                },
                Instruction {
                    result: ValueId(4),
                    ty: Type::Named("ScriptOutput".into()),
                    operation: Operation::Construct {
                        name: "ScriptOutput".into(),
                        fields: vec![
                            ConstructField {
                                name: "stdout".into(),
                                value: ValueId(1),
                            },
                            ConstructField {
                                name: "stderr".into(),
                                value: ValueId(2),
                            },
                            ConstructField {
                                name: "exit_code".into(),
                                value: ValueId(3),
                            },
                        ],
                    },
                    range,
                },
                Instruction {
                    result: ValueId(5),
                    ty: script_result(),
                    operation: Operation::Variant {
                        name: "ok".into(),
                        payload: vec![ValueId(4)],
                    },
                    range,
                },
            ],
            terminator: Terminator::Return(Some(ValueId(5))),
            range,
        }],
        range,
    });
    sico_codegen_wasm::compile_script_program(&module).unwrap()
}

/// STEP-0713: an explicitly granted `script.ui` package runs under the
/// in-process Script runner (`sico-runner --grant-ui`), not Wasmtime. The
/// runner executable is injected through `SICO_RUNNER` on the *spawned*
/// process (the workspace forbids mutating this process's environment).
#[test]
fn run_grants_script_ui_to_the_in_process_runner() {
    let package = temp("ui.sapp");
    let capture = temp("ui-runner-args.txt");
    let fake = temp("fake-ui-runner.cmd");
    fs::write(
        &fake,
        "@echo off\r\necho %* > \"%FAKE_RUNNER_CAPTURE%\"\r\nexit /b 0\r\n",
    )
    .unwrap();
    fs::write(&package, ui_script_package()).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_sico-app"))
        .args([
            "run",
            "--allow-unsigned-dev",
            "--grant",
            "script.args",
            "--grant",
            "script.stdio",
            "--grant",
            "script.ui",
            path(&package),
            "--",
            "alpha",
            "--beta",
        ])
        .env("SICO_RUNNER", &fake)
        .env("FAKE_RUNNER_CAPTURE", &capture)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("sico-app launches");
    assert_eq!(
        output.status.code(),
        Some(EXIT_SUCCESS),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );

    let captured = fs::read_to_string(&capture).expect("the fake runner wrote its args");
    assert!(captured.contains("--grant-ui"), "captured: {captured}");
    assert!(captured.contains("--show-window"), "captured: {captured}");
    let fuel = captured
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|pair| pair[0] == "--fuel")
        .map(|pair| pair[1])
        .expect("the runner receives --fuel");
    assert!(
        fuel.parse::<u64>().is_ok_and(|value| value > 0),
        "the runner receives a positive fuel budget: {fuel}"
    );
    let cancel = captured
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|pair| pair[0] == "--cancel-after-ms")
        .map(|pair| pair[1])
        .expect("the runner receives --cancel-after-ms");
    assert!(
        cancel.parse::<u64>().is_ok_and(|value| value > 0),
        "the runner receives a positive cancel window: {cancel}"
    );
    let (component, forwarded) = captured
        .split_once(" -- ")
        .expect("a `--` separates guest args");
    let component_path = component
        .trim_end()
        .rsplit(' ')
        .next()
        .expect("the component path precedes `--`")
        .trim_matches('"');
    // The temporary component is removed by the Runtime after the run, so the
    // path is asserted by shape rather than by existence.
    assert!(
        std::path::Path::new(component_path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wasm"))
            && component_path.len() > 4,
        "the runner received a component path: {component_path}"
    );
    assert!(
        forwarded.contains("alpha") && forwarded.contains("--beta"),
        "guest args forwarded: {forwarded}"
    );

    fs::remove_file(package).unwrap();
    fs::remove_file(fake).unwrap();
    let _ = fs::remove_file(capture);
}

/// P2-7: a granted `script.ui` package with no resolvable runner is a typed
/// refusal (fail-closed), never a silent Wasmtime fallback.
#[test]
fn run_refuses_when_the_ui_runner_is_missing() {
    let package = temp("ui-missing-runner.sapp");
    fs::write(&package, ui_script_package()).unwrap();
    let missing = temp("missing-sico-runner.cmd");
    let output = Command::new(env!("CARGO_BIN_EXE_sico-app"))
        .args([
            "run",
            "--allow-unsigned-dev",
            "--grant",
            "script.args",
            "--grant",
            "script.stdio",
            "--grant",
            "script.ui",
            path(&package),
        ])
        .env("SICO_RUNNER", &missing)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("sico-app launches");
    assert_eq!(
        output.status.code(),
        Some(EXIT_TOOL_ERROR),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Script UI runner unavailable"),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    fs::remove_file(package).unwrap();
}

/// A Script v1 package whose Component imports the WASI CLI world plus
/// `sico:script/ui@1.0.0`, so the manifest derives exactly
/// `script.args` / `script.stdio` / `script.ui`.
fn ui_script_package() -> Vec<u8> {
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

    build_script_v1(BuildScriptInput {
        app_id: "dev.sico.script.ui".to_owned(),
        app_version: "0.1.0".to_owned(),
        component,
        resources: Vec::new(),
        semantics: "sico.ir.v0".to_owned(),
        wit_sha256: "a".repeat(64),
        adapter_sha256: "b".repeat(64),
        limits: sico_package::script_profile_limits(),
    })
    .expect("the UI script package builds")
}

#[test]
fn pack_dev_sign_creates_and_reuses_per_user_key() {
    let component = temp("dev-sign.wasm");
    let first = temp("dev-sign-1.sapp");
    let second = temp("dev-sign-2.sapp");
    let key_file = temp("dev-signing-key.hex");
    let _ = fs::remove_file(&key_file);
    fs::write(&component, scalar_component()).unwrap();

    let bin = env!("CARGO_BIN_EXE_sico-app");
    let out1 = Command::new(bin)
        .env("SICO_DEV_SIGN_KEY", &key_file)
        .args([
            "pack",
            "--dev-sign",
            "--output",
            path(&first),
            path(&component),
        ])
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "{}",
        String::from_utf8_lossy(&out1.stderr)
    );
    assert!(key_file.is_file());
    let stdout1 = String::from_utf8_lossy(&out1.stdout);
    let key_line1 = stdout1
        .lines()
        .find(|line| line.starts_with("signer-key="))
        .expect("signer-key output");

    let out2 = Command::new(bin)
        .env("SICO_DEV_SIGN_KEY", &key_file)
        .args([
            "pack",
            "--dev-sign",
            "--output",
            path(&second),
            path(&component),
        ])
        .output()
        .unwrap();
    assert!(
        out2.status.success(),
        "{}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let stdout2 = String::from_utf8_lossy(&out2.stdout);
    let key_line2 = stdout2
        .lines()
        .find(|line| line.starts_with("signer-key="))
        .expect("signer-key output");
    assert_eq!(key_line1, key_line2);
    assert!(
        verify(&fs::read(&first).unwrap())
            .unwrap()
            .signature
            .is_some()
    );

    let conflict = Command::new(bin)
        .env("SICO_DEV_SIGN_KEY", &key_file)
        .args([
            "pack",
            "--dev-sign",
            "--sign-key",
            path(&key_file),
            "--output",
            path(&second),
            path(&component),
        ])
        .output()
        .unwrap();
    assert!(!conflict.status.success());

    let _ = fs::remove_file(component);
    let _ = fs::remove_file(first);
    let _ = fs::remove_file(second);
    let _ = fs::remove_file(key_file);
}
