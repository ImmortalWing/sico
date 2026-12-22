//! RFC-0066 Phase D2 integration test: compiles `packages/csv-io/csv_io.sico`
//! and `packages/dataframe/dataframe.sico` deterministically, packages and signs
//! `csv_io.sapp` and `dataframe.sapp`, compiles
//! `tests/end-to-end/data-dataframe-consumer.sico` via the real `sico` CLI against
//! a temporary `sico-lock.json`, and runs end-to-end cases on `sico-runner`.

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

const CSV_IO_SOURCE: &str = include_str!("../../../packages/csv-io/csv_io.sico");
const DATAFRAME_SOURCE: &str = include_str!("../../../packages/dataframe/dataframe.sico");
const CONSUMER_SOURCE: &str =
    include_str!("../../../tests/end-to-end/data-dataframe-consumer.sico");

const CSV_EXPORTS: &[&str] = &[
    "validate",
    "canonical_emit",
    "get_cell",
    "row_count",
    "col_count",
];

const DF_EXPORTS: &[&str] = &[
    "from_csv",
    "to_csv",
    "validate",
    "select",
    "filter_eq",
    "filter_gt",
    "with_column",
    "sort",
    "group_by",
    "join",
    "drop_null",
    "fill_null",
];

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sico-dataframe-{label}-{}-{}",
        std::process::id(),
        TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn build_sapp(
    file_name: &str,
    source_text: &str,
    interface: &str,
    exports: &[&str],
    app_id: &str,
) -> Vec<u8> {
    let source =
        SourceFile::from_text(SourceId::new(0), file_name, source_text).expect("parse package");
    let ir = lower_core(&source).expect("lower package");
    let first = compile_package_component(&ir, interface, 1, exports)
        .expect("compile package component (1st)");
    let second = compile_package_component(&ir, interface, 1, exports)
        .expect("compile package component (2nd)");
    assert_eq!(first, second, "{app_id} compilation must be byte-identical");

    let unsigned = build_unsigned(BuildInput {
        app_id: app_id.to_owned(),
        app_version: "1.0.0".to_owned(),
        component: first,
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("build sapp");
    let signed = sign_development(&unsigned, &[11_u8; 32]).expect("sign sapp");
    verify(&signed).expect("verify sapp");
    signed
}

fn build_workspace(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let pkgs = dir.join("pkgs");
    std::fs::create_dir_all(&pkgs).expect("create pkgs dir");
    let csv_bytes = build_sapp(
        "csv_io.sico",
        CSV_IO_SOURCE,
        "csv-io",
        CSV_EXPORTS,
        "sico.user.csv-io",
    );
    let df_bytes = build_sapp(
        "dataframe.sico",
        DATAFRAME_SOURCE,
        "dataframe",
        DF_EXPORTS,
        "sico.user.dataframe",
    );
    let csv_path = pkgs.join("csv_io.sapp");
    let df_path = pkgs.join("dataframe.sapp");
    std::fs::write(&csv_path, &csv_bytes).expect("write csv_io.sapp");
    std::fs::write(&df_path, &df_bytes).expect("write dataframe.sapp");
    let csv_sha = sha256_hex(&csv_bytes);
    let df_sha = sha256_hex(&df_bytes);
    let lock = format!(
        "{{\"schema\":\"sico:source-lock:v0\",\"packages\":[{{\"name\":\"csv_io\",\"version\":1,\"path\":\"pkgs/csv_io.sapp\",\"sha256\":\"{csv_sha}\"}},{{\"name\":\"dataframe\",\"version\":1,\"path\":\"pkgs/dataframe.sapp\",\"sha256\":\"{df_sha}\"}}]}}"
    );
    std::fs::write(dir.join("sico-lock.json"), lock).expect("write lock");
    let consumer_path = dir.join("data-dataframe-consumer.sico");
    std::fs::write(&consumer_path, CONSUMER_SOURCE).expect("write consumer");
    let wasm_path = dir.join("data-dataframe-consumer.wasm");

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
    (csv_path, df_path, wasm_path)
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
    csv_sapp: &Path,
    df_sapp: &Path,
    wasm: &Path,
    stdin_bytes: &[u8],
    args: &[&str],
) -> (i32, String, String) {
    let mut cmd = Command::new(runner);
    cmd.arg("--package")
        .arg(csv_sapp)
        .arg("--package")
        .arg(df_sapp)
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
fn csv_io_and_dataframe_packages_build_deterministically_and_run_e2e() {
    let dir = temp_dir("e2e");
    let (csv_sapp, df_sapp, wasm) = build_workspace(&dir);

    let Some(runner) = locate_runner() else {
        eprintln!("skipped runner execution: sico-runner.exe not found");
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    };

    let sample_csv = "name,score\n\"a,b\",10\nNULL,20\n中文,NULL";
    let (code, out, err) = run_op(
        &runner,
        &csv_sapp,
        &df_sapp,
        &wasm,
        sample_csv.as_bytes(),
        &["csv-validate"],
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "4;2");

    let (code, df_out, err) = run_op(
        &runner,
        &csv_sapp,
        &df_sapp,
        &wasm,
        sample_csv.as_bytes(),
        &["df-from-csv", "text,i64", "NULL"],
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(
        df_out,
        "SDF1\nrows=3\ncols=2\ncol=name|text|101|a%2Cb,,中文\ncol=score|i64|110|10,20,"
    );

    let (code, err_out, err) = run_op(
        &runner,
        &csv_sapp,
        &df_sapp,
        &wasm,
        b"a,b\n1,2",
        &["df-from-csv", "text,f64", "NULL"],
    );
    assert_eq!(code, 1, "out={err_out}");
    assert_eq!(err, "dataframe.unsupported-dtype");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "exports csv_io.sapp, dataframe.sapp, and data-dataframe-consumer.wasm; set SICO_DATAFRAME_EXPORT_DIR"]
fn export_dataframe_artifacts() {
    let out_dir = PathBuf::from(
        std::env::var_os("SICO_DATAFRAME_EXPORT_DIR")
            .expect("SICO_DATAFRAME_EXPORT_DIR must be set"),
    );
    std::fs::create_dir_all(&out_dir).expect("create export dir");
    let (csv_sapp, df_sapp, wasm) = build_workspace(&out_dir);
    println!(
        "EXPORTED csv={} df={} wasm={}",
        csv_sapp.display(),
        df_sapp.display(),
        wasm.display()
    );
}
