//! RFC-0066 Phase D1 integration test: compiles `packages/ndarray/ndarray.sico`
//! deterministically into `sico:user/ndarray@1.0.0`, packages and signs
//! `ndarray.sapp`, compiles `tests/end-to-end/data-ndarray-consumer.sico` via
//! the real `sico` CLI against a temporary `sico-lock.json` (zero compiler/runtime
//! patches), and executes positive and hostile/limit+1 cases on `sico-runner`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use sico_codegen_wasm::compile_package_component;
use sico_ir::lower_core;
use sico_package::{
    BuildInput, RuntimeLimits, build_unsigned, sha256_hex, sign_development, verify,
};
use sico_source::{SourceFile, SourceId};

const NDARRAY_SOURCE: &str = include_str!("../../../packages/ndarray/ndarray.sico");
const CONSUMER_SOURCE: &str = include_str!("../../../tests/end-to-end/data-ndarray-consumer.sico");

const EXPORTS: &[&str] = &[
    "zeros",
    "ones",
    "arange",
    "from_csv",
    "validate",
    "reshape",
    "transpose",
    "slice_1d",
    "add",
    "sub",
    "mul",
    "div",
    "eq",
    "lt",
    "sum",
    "min",
    "max",
    "dot",
    "matmul",
];

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sico-ndarray-{label}-{}-{}",
        std::process::id(),
        TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn build_ndarray_sapp() -> Vec<u8> {
    let source =
        SourceFile::from_text(SourceId::new(0), "ndarray.sico", NDARRAY_SOURCE).expect("parse");
    let ir = lower_core(&source).expect("lower ndarray.sico");
    let first = compile_package_component(&ir, "ndarray", 1, EXPORTS)
        .expect("compile ndarray component (1st)");
    let second = compile_package_component(&ir, "ndarray", 1, EXPORTS)
        .expect("compile ndarray component (2nd)");
    assert_eq!(first, second, "ndarray compilation must be byte-identical");

    let unsigned = build_unsigned(BuildInput {
        app_id: "sico.user.ndarray".to_owned(),
        app_version: "1.0.0".to_owned(),
        component: first,
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("build ndarray.sapp");
    let signed = sign_development(&unsigned, &[7_u8; 32]).expect("sign ndarray.sapp");
    verify(&signed).expect("verify ndarray.sapp");
    signed
}

fn compile_consumer_wasm(dir: &Path, sapp_bytes: &[u8]) -> (PathBuf, PathBuf) {
    let pkgs = dir.join("pkgs");
    std::fs::create_dir_all(&pkgs).expect("create pkgs dir");
    let sapp_path = pkgs.join("ndarray.sapp");
    std::fs::write(&sapp_path, sapp_bytes).expect("write ndarray.sapp");
    let digest = sha256_hex(sapp_bytes);
    let lock = format!(
        "{{\"schema\":\"sico:source-lock:v0\",\"packages\":[{{\"name\":\"ndarray\",\"version\":1,\"path\":\"pkgs/ndarray.sapp\",\"sha256\":\"{digest}\"}}]}}"
    );
    std::fs::write(dir.join("sico-lock.json"), lock).expect("write lock");
    let consumer_path = dir.join("data-ndarray-consumer.sico");
    std::fs::write(&consumer_path, CONSUMER_SOURCE).expect("write consumer source");
    let wasm_path = dir.join("data-ndarray-consumer.wasm");

    let output = Command::new(env!("CARGO_BIN_EXE_sico"))
        .args([
            "build",
            "--profile",
            "script-v0",
            consumer_path.to_str().expect("utf8 path"),
            "-o",
            wasm_path.to_str().expect("utf8 path"),
        ])
        .current_dir(dir)
        .output()
        .expect("run sico build");
    assert!(
        output.status.success(),
        "sico build failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (sapp_path, wasm_path)
}

fn locate_runner() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SICO_RUNNER") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let repo_runner = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runner/sico-runner/target/debug/sico-runner.exe");
    if repo_runner.is_file() {
        return Some(repo_runner);
    }
    None
}

fn run_op(
    runner: &Path,
    sapp: &Path,
    wasm: &Path,
    stdin_bytes: &[u8],
    args: &[&str],
) -> (i32, String, String) {
    let mut cmd = Command::new(runner);
    cmd.arg("--package")
        .arg(sapp)
        .arg(wasm)
        .arg("--")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn sico-runner");
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(stdin_bytes).expect("write stdin");
    }
    let output = child.wait_with_output().expect("wait sico-runner");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn ndarray_package_builds_deterministically_and_runs_e2e() {
    let dir = temp_dir("e2e");
    let sapp_bytes = build_ndarray_sapp();
    let (sapp, wasm) = compile_consumer_wasm(&dir, &sapp_bytes);

    let Some(runner) = locate_runner() else {
        eprintln!("skipped runner execution: sico-runner.exe not found");
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    };

    let (code, out, err) = run_op(&runner, &sapp, &wasm, b"", &["zeros", "i64", "2,3"]);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "SND1\ndtype=i64\nshape=2,3\ndata=0,0,0,0,0,0");

    let (code, out, err) = run_op(&runner, &sapp, &wasm, b"", &["arange", "-3", "5", "2"]);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "SND1\ndtype=i64\nshape=4\ndata=-3,-1,1,3");

    let a = "SND1\ndtype=i64\nshape=2,3\ndata=1,-2,3,4,5,-6";
    let b = "SND1\ndtype=i64\nshape=3,2\ndata=7,8,-9,10,11,-12";
    let pair = format!("{a}\n---\n{b}");
    let (code, out, err) = run_op(&runner, &sapp, &wasm, pair.as_bytes(), &["matmul"]);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "SND1\ndtype=i64\nshape=2,2\ndata=58,-48,-83,154");

    // Hostile / typed refusal spot checks.
    let (code, _out, err) = run_op(&runner, &sapp, &wasm, b"", &["zeros", "f64", "2,2"]);
    assert_eq!(code, 1);
    assert_eq!(err, "ndarray.unsupported-dtype");

    let (code, _out, err) = run_op(
        &runner,
        &sapp,
        &wasm,
        b"",
        &["zeros", "i64", "1,1,1,1,1,1,1,1,1"],
    );
    assert_eq!(code, 1);
    assert_eq!(err, "ndarray.resource-limit");

    let (code, _out, err) = run_op(&runner, &sapp, &wasm, b"", &["zeros", "i64", "65537"]);
    assert_eq!(code, 1);
    assert_eq!(err, "ndarray.resource-limit");

    let (code, _out, err) = run_op(
        &runner,
        &sapp,
        &wasm,
        b"SND1\ndtype=i64\nshape=1\ndata=9223372036854775807\n---\nSND1\ndtype=i64\nshape=1\ndata=1",
        &["add"],
    );
    assert_eq!(code, 1);
    assert_eq!(err, "ndarray.overflow");

    let (code, _out, err) = run_op(
        &runner,
        &sapp,
        &wasm,
        b"SND1\ndtype=i64\nshape=1\ndata=7\n---\nSND1\ndtype=i64\nshape=1\ndata=0",
        &["div"],
    );
    assert_eq!(code, 1);
    assert_eq!(err, "ndarray.div-by-zero");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "exports ndarray.sapp and data-ndarray-consumer.wasm; set SICO_NDARRAY_EXPORT_DIR"]
fn export_ndarray_artifacts() {
    let out_dir = PathBuf::from(
        std::env::var_os("SICO_NDARRAY_EXPORT_DIR").expect("SICO_NDARRAY_EXPORT_DIR must be set"),
    );
    std::fs::create_dir_all(&out_dir).expect("create export dir");
    let sapp_bytes = build_ndarray_sapp();
    let (sapp, wasm) = compile_consumer_wasm(&out_dir, &sapp_bytes);
    println!("EXPORTED sapp={} wasm={}", sapp.display(), wasm.display());
}
