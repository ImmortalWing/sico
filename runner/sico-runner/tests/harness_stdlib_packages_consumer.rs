//! RFC-0063 / M27 gate 4a: the four pure-Sico standard-library packages
//! (`sico:user/json@1`, `path-glob@1`, `regex-lite@1`, `digest-diff@1`)
//! are **published and consumed cleanly** — not merely present.
//!
//! The package sources landed in commit 443dd98, but nothing outside the
//! per-package harness tests referenced them. This file closes that gap by
//! proving the committed `tests/end-to-end/sico-lock.json` + committed
//! `tests/end-to-end/pkgs/*.sapp` artifacts + the committed consumer script
//! `tests/end-to-end/m27-stdlib-packages-consumer.sico` are one coherent,
//! runnable unit along the real M7 registry install path:
//!
//! 1. **Artifact currency**: a fresh compile of each `packages/*.sico`
//!    source (deterministic — compiled twice, byte-identical) produces the
//!    exact committed `pkgs/*.sapp` bytes, so repo truth is current.
//! 2. **Lock integrity**: each committed `sico-lock.json` entry pins the
//!    exact SHA-256 of the committed artifact it names.
//! 3. **Consumability**: the committed consumer script (which declares the
//!    four interfaces and `use pkg … expose …` for all four) resolves
//!    through the committed lock + committed artifacts under `sico build`
//!    (the RFC-0039 E8012/E8013/E8016 fail-closed gates all pass), links
//!    against the four verified package components through
//!    [`Runner::prepare_program_with_packages`] (the same
//!    `prepare_package` → `link_packages` → `instantiate_packages` sequence
//!    `sico run` uses), and returns the expected bytes.
//!
//! Evidence level: `internal-fixture` (package/Component level) and
//! `contract-verified` + runtime-verified at the runner bridge. It moves no
//! M27 gate itself — the tower closes gates; this is the raw executable
//! evidence for the gate-4a "published/consumed cleanly" criterion.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sico_codegen_wasm::compile_package_component;
use sico_ir::lower_core;
use sico_package::{
    BuildInput, RuntimeLimits, build_unsigned, sha256_hex, sign_development, verify,
};
use sico_runner::{
    CancelToken, FsGrants, NetGrants, PackageBinary, RunOutcome, Runner, RunnerLimits, ScriptInput,
};
use sico_source::{SourceFile, SourceId};

/// One RFC-0063 package as published: name, source, interface identity,
/// exported functions, and the app identity stamped into the `.sapp`.
struct PackageSpec {
    name: &'static str,
    source: &'static str,
    interface: &'static str,
    exports: &'static [&'static str],
    app_id: &'static str,
}

const PACKAGES: &[PackageSpec] = &[
    PackageSpec {
        name: "json",
        source: include_str!("../../../packages/json/json.sico"),
        interface: "json",
        exports: &["parse", "emit", "get"],
        app_id: "sico.user.json",
    },
    PackageSpec {
        name: "path_glob",
        source: include_str!("../../../packages/path-glob/path_glob.sico"),
        interface: "path-glob",
        exports: &["normalize", "matches"],
        app_id: "sico.user.path-glob",
    },
    PackageSpec {
        name: "regex_lite",
        source: include_str!("../../../packages/regex-lite/regex_lite.sico"),
        interface: "regex-lite",
        exports: &["compile", "matches"],
        app_id: "sico.user.regex-lite",
    },
    PackageSpec {
        name: "digest_diff",
        source: include_str!("../../../packages/digest-diff/digest_diff.sico"),
        interface: "digest-diff",
        exports: &["sha256", "diff"],
        app_id: "sico.user.digest-diff",
    },
];

/// The repo root the runner workspace sits under (`runner/sico-runner/../..`).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The committed end-to-end consumer directory (`tests/end-to-end/`).
fn committed_e2e() -> PathBuf {
    repo_root().join("tests/end-to-end")
}

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sico-stdlib-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Compiles one package's Component from its source, twice, and asserts
/// byte-identity (the same determinism the per-package harness tests check).
fn compile_component(spec: &PackageSpec) -> Vec<u8> {
    let source = SourceFile::from_text(SourceId::new(0), "pkg.sico", spec.source)
        .expect("package source parses");
    let ir = lower_core(&source).expect("package source lowers to IR");
    let first = compile_package_component(&ir, spec.interface, 1, spec.exports)
        .expect("package compiles to a Component");
    let second = compile_package_component(&ir, spec.interface, 1, spec.exports)
        .expect("package compiles to a Component (2nd)");
    assert_eq!(
        first, second,
        "{} compilation must be byte-identical",
        spec.name
    );
    first
}

/// Builds the signed development `.sapp` for one package, as the lock
/// resolution expects (`build_unsigned` + deterministic dev signature).
fn build_sapp(spec: &PackageSpec) -> Vec<u8> {
    let component = compile_component(spec);
    let unsigned = build_unsigned(BuildInput {
        app_id: spec.app_id.into(),
        app_version: "1.0.0".into(),
        component,
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("package packs into an unsigned .sapp");
    sign_development(&unsigned, &[7_u8; 32]).expect("development signature applies")
}

/// Emits the committed artifacts + lock under `tests/end-to-end/`.
/// Gated by `SICO_EMIT_STDLIB_SAPP=1` so the repo is never written by a
/// normal `cargo test`; run `cargo test emit_stdlib_package_artifacts
/// -- --ignored` (with the env var) after regenerating the source.
fn emit_committed_artifacts() {
    let e2e = committed_e2e();
    let pkgs = e2e.join("pkgs");
    std::fs::create_dir_all(&pkgs).unwrap();
    let mut entries = Vec::new();
    for spec in PACKAGES {
        let sapp = build_sapp(spec);
        std::fs::write(pkgs.join(format!("{}.sapp", spec.name)), &sapp).unwrap();
        entries.push(format!(
            "{{\"name\":\"{}\",\"version\":1,\"path\":\"pkgs/{}.sapp\",\"sha256\":\"{}\"}}",
            spec.name,
            spec.name,
            sha256_hex(&sapp)
        ));
    }
    let lock = format!(
        "{{\"schema\":\"sico:source-lock:v0\",\"packages\":[{}]}}",
        entries.join(",")
    );
    std::fs::write(e2e.join("sico-lock.json"), lock).unwrap();
    eprintln!(
        "emitted {} package artifacts + sico-lock.json under {}",
        PACKAGES.len(),
        e2e.display()
    );
}

#[test]
#[ignore = "one-shot artifact generation; run with SICO_EMIT_STDLIB_SAPP=1"]
fn emit_stdlib_package_artifacts() {
    if std::env::var("SICO_EMIT_STDLIB_SAPP").as_deref() != Ok("1") {
        panic!("SICO_EMIT_STDLIB_SAPP=1 is required");
    }
    emit_committed_artifacts();
}

fn committed_artifact(spec: &PackageSpec) -> Vec<u8> {
    let path = committed_e2e()
        .join("pkgs")
        .join(format!("{}.sapp", spec.name));
    std::fs::read(&path).unwrap_or_else(|_| {
        panic!(
            "committed artifact {} is missing; run `cargo test emit_stdlib_package_artifacts -- --ignored` with SICO_EMIT_STDLIB_SAPP=1",
            path.display()
        )
    })
}

/// Copies the committed consumer directory (consumer + lock + pkgs) into a
/// fresh temp dir and runs `sico build` there, returning the component bytes.
fn build_committed_consumer() -> Vec<u8> {
    let e2e = committed_e2e();
    let dir = unique_temp_dir("consumer");
    std::fs::copy(
        e2e.join("m27-stdlib-packages-consumer.sico"),
        dir.join("consumer.sico"),
    )
    .expect("consumer script exists");
    std::fs::copy(e2e.join("sico-lock.json"), dir.join("sico-lock.json")).expect("lock exists");
    let pkgs = dir.join("pkgs");
    std::fs::create_dir_all(&pkgs).unwrap();
    for spec in PACKAGES {
        std::fs::copy(
            e2e.join("pkgs").join(format!("{}.sapp", spec.name)),
            pkgs.join(format!("{}.sapp", spec.name)),
        )
        .expect("committed artifact exists");
    }
    let wasm_path = dir.join("consumer.component.wasm");
    let consumer_path = dir.join("consumer.sico");

    let mut out = Vec::new();
    let mut err = Vec::new();
    let exit = sico_cli::run(
        [
            "sico",
            "build",
            "--profile",
            "script-v0",
            "-o",
            wasm_path.to_str().unwrap(),
            consumer_path.to_str().unwrap(),
        ],
        &mut Cursor::new(Vec::<u8>::new()),
        &mut out,
        &mut err,
    );
    assert_eq!(
        exit,
        0,
        "committed consumer build failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    std::fs::read(&wasm_path).unwrap()
}

fn run_case(
    prepared: &sico_runner::PreparedProgram,
    args: &[&str],
    stdin: &[u8],
) -> (i64, String, String) {
    let outcome = prepared.run(
        &ScriptInput {
            arguments: args.iter().map(|s| (*s).to_owned()).collect(),
            stdin: stdin.to_vec(),
        },
        &RunnerLimits::default(),
        &CancelToken::new(),
    );
    match outcome {
        Ok(RunOutcome::Output(output)) => (
            output.exit_code,
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ),
        other => panic!("unexpected run outcome for args={args:?}: {other:?}"),
    }
}

#[test]
fn four_rfc0063_packages_are_published_and_consumed_cleanly() {
    // 1. Artifact currency: a fresh deterministic build reproduces the exact
    //    committed `tests/end-to-end/pkgs/*.sapp` bytes.
    let mut fresh = Vec::new();
    for spec in PACKAGES {
        let sapp = build_sapp(spec);
        assert_eq!(
            sapp,
            committed_artifact(spec),
            "committed {}.sapp is stale vs packages/{}.sico; regenerate with SICO_EMIT_STDLIB_SAPP=1",
            spec.name,
            spec.name
        );
        fresh.push((spec.name, sapp));
    }

    // 2. Lock integrity: every committed lock entry pins the exact SHA-256 of
    //    the committed artifact it names.
    let lock_bytes = std::fs::read(committed_e2e().join("sico-lock.json")).expect("lock exists");
    let lock: serde_json::Value =
        serde_json::from_slice(&lock_bytes).expect("sico-lock.json parses");
    assert_eq!(
        lock["schema"].as_str(),
        Some("sico:source-lock:v0"),
        "lock schema"
    );
    let entries = lock["packages"].as_array().expect("packages array");
    assert_eq!(entries.len(), PACKAGES.len(), "one lock entry per package");
    for entry in entries {
        let name = entry["name"].as_str().expect("entry name");
        let expected = entry["sha256"].as_str().expect("entry sha256");
        let artifact = std::fs::read(committed_e2e().join("pkgs").join(format!("{name}.sapp")))
            .expect("artifact referenced by lock exists");
        assert_eq!(
            sha256_hex(&artifact),
            expected,
            "lock sha256 for {name} must match the committed artifact"
        );
    }

    // 3. Consumability: the committed consumer resolves through the committed
    //    lock + artifacts, then links and runs against the verified committed
    //    package components along the registry path.
    let consumer_wasm = build_committed_consumer();
    let mut prepared_packages = Vec::new();
    for (name, _) in &fresh {
        let artifact = committed_artifact(
            PACKAGES
                .iter()
                .find(|spec| spec.name == *name)
                .expect("package spec"),
        );
        let verified = verify(&artifact)
            .unwrap_or_else(|error| panic!("committed {name}.sapp fails verification: {error:?}"));
        assert!(
            verified.component_imports.is_empty(),
            "committed {name}.sapp must be pure (no environment imports)"
        );
        prepared_packages.push(PackageBinary {
            bytes: verified.component,
        });
    }
    let runner = Runner::new().expect("runner builds");
    let prepared = runner
        .prepare_program_with_packages(
            &consumer_wasm,
            &FsGrants::default(),
            &NetGrants::default(),
            &prepared_packages,
        )
        .expect("consumer links against all four prepared packages");

    // Happy path: every package export reaches the consumer with expected bytes.
    let cases: [(&str, &[&str], &[u8], &str); 8] = [
        (
            "json-roundtrip",
            &["json-roundtrip"][..],
            br#" { "b" : null , "a" : [ 1 , 2 ] } "#.as_slice(),
            r#"{"a":[1,2],"b":null}"#,
        ),
        (
            "json-get",
            &["json-get", "/a/1"][..],
            br#"{"a":[10,20,30]}"#.as_slice(),
            "20",
        ),
        (
            "normalize",
            &["normalize", "src/a/./b/../c.sico"][..],
            b"".as_slice(),
            "src/a/c.sico",
        ),
        (
            "glob-true",
            &["glob", "src/**/*.sico", "src/a/b/c.sico"][..],
            b"".as_slice(),
            "true",
        ),
        (
            "glob-false",
            &["glob", "src/*.sico", "src/a/b.sico"][..],
            b"".as_slice(),
            "false",
        ),
        (
            "regex-true",
            &["regex", "^a+$", "aaa"][..],
            b"".as_slice(),
            "true",
        ),
        (
            "regex-false",
            &["regex", "^a+$", "aab"][..],
            b"".as_slice(),
            "false",
        ),
        (
            "sha256-abc",
            &["sha256"][..],
            b"abc".as_slice(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
    ];
    for (label, args, stdin, expected) in cases {
        let (code, stdout, err) = run_case(&prepared, args, stdin);
        assert_eq!((code, err.as_str()), (0, ""), "{label}");
        assert_eq!(stdout, expected, "{label}");
    }

    // A diff case with its exact SDD1 rendering (LCS path), cross-referenced
    // to `harness_digest_diff_package.rs` case 4.
    let (code, stdout, err) = run_case(
        &prepared,
        &["diff", "a\nB\nc\nd\n"],
        b"a\nb\nc\nd\n".as_slice(),
    );
    assert_eq!((code, err.as_str()), (0, ""), "diff");
    assert_eq!(
        stdout, "SDD1\nadded=1\nremoved=1\ncommon=3\nhunks=1\n@@ -2,1 +2,1 @@\n-b\n+B\n",
        "diff"
    );

    // Refusal surface: typed class strings, fail closed, no partial output.
    let refusals: [(&str, &[&str], &[u8], &str); 3] = [
        (
            "json-invalid",
            &["json-roundtrip"][..],
            b"1.5".as_slice(),
            "json.invalid-input:",
        ),
        (
            "glob-invalid-pattern",
            &["glob", "src/[z-a]", "other/file.txt"][..],
            b"".as_slice(),
            "path-glob.invalid-input",
        ),
        (
            "regex-backtracking-refused",
            &["regex", "(a+)+b", "aaaab"][..],
            b"".as_slice(),
            "regex-lite.unsupported-construct:nested-quantifier",
        ),
    ];
    for (label, args, stdin, stderr_prefix) in refusals {
        let (code, stdout, err) = run_case(&prepared, args, stdin);
        assert_eq!(code, 1, "{label} (stderr={err:?})");
        assert!(
            stdout.is_empty(),
            "{label}: a refusal must not produce stdout"
        );
        assert!(
            err.starts_with(stderr_prefix),
            "{label}: expected refusal prefix {stderr_prefix:?}, got {err:?}"
        );
    }

    // ReDoS discipline through the published package: the Thompson NFA
    // simulation is budgeted to `max_match_steps()` = 500 state visits
    // (`packages/regex-lite/regex_lite.sico`), so a pathological nested-free
    // `a*a*a*a*a*a*a*a*a*a*b` against 3000 `a`s is *bounded* — it refuses
    // with `regex-lite.resource-limit` instead of running to completion.
    let huge_input = "a".repeat(3000);
    let (code, out, err) = run_case(
        &prepared,
        &["regex", "a*a*a*a*a*a*a*a*a*a*b", &huge_input],
        b"",
    );
    assert_eq!(
        code, 1,
        "pathological pattern must be bounded (stderr={err:?})"
    );
    assert!(out.is_empty(), "a bound refusal must not produce stdout");
    assert_eq!(err, "regex-lite.resource-limit", "measured step bound");
}
