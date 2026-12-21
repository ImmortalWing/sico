//! RFC-0063 / M27 H3 Slice 2: pure-Sico `sico:user/path-glob@1.0.0` end-to-end
//! consumer test (zero compiler/runtime/consumer patches, zero host authority).

use std::io::Cursor;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use sico_codegen_wasm::compile_package_component;
use sico_ir::lower_core;
use sico_package::{BuildInput, RuntimeLimits, build_unsigned};
use sico_runner::{
    CancelToken, FsGrants, NetGrants, PackageBinary, RunOutcome, Runner, RunnerLimits, ScriptInput,
};
use sico_source::{SourceFile, SourceId};

const PATH_GLOB_PKG_SOURCE: &str = include_str!("../../../packages/path-glob/path_glob.sico");

const CONSUMER_SOURCE: &str = r#"record ScriptInput:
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

interface PathGlob version 1:
  function normalize(path: Text) returns Result[Text, Text]
  function matches(pattern: Text, path: Text) returns Result[Bool, Text]
end interface

use pkg path_glob version 1 expose PathGlob

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.list.get(input.arguments, U64.literal(0)):
    case ok(op):
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("normalize")):
        let path = sico.bytes.utf8_decode(input.stdin)
        match path_glob.normalize(path):
          case ok(norm):
            return ok(ScriptOutput(stdout: sico.text.encode(norm), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
          case error(err):
            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("matches")):
        match sico.list.get(input.arguments, U64.literal(1)):
          case ok(pattern):
            let target_path = sico.bytes.utf8_decode(input.stdin)
            match path_glob.matches(pattern, target_path):
              case ok(matched):
                if matched:
                  return ok(ScriptOutput(stdout: sico.text.encode("true"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
                else:
                  return ok(ScriptOutput(stdout: sico.text.encode("false"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
                end if
              case error(err):
                return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
            end match
          case error(_):
            return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing pattern"))
        end match
      end if
      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "unknown op"))
    case error(_):
      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing op"))
  end match
end function
"#;

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sico-path-glob-pkg-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut out, b| {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn compile_path_glob_package() -> Vec<u8> {
    let source = SourceFile::from_text(SourceId::new(0), "path_glob.sico", PATH_GLOB_PKG_SOURCE)
        .expect("path_glob.sico source");
    let ir = lower_core(&source).expect("path_glob.sico lowers to IR");
    let first = compile_package_component(&ir, "path-glob", 1, &["normalize", "matches"])
        .expect("compile path-glob package 1");
    let second = compile_package_component(&ir, "path-glob", 1, &["normalize", "matches"])
        .expect("compile path-glob package 2");
    assert_eq!(
        first, second,
        "path-glob package compilation must be byte-identical"
    );
    first
}

fn build_consumer_with_path_glob_pkg(dir: &std::path::Path, component: &[u8]) -> Vec<u8> {
    let pkgs = dir.join("pkgs");
    std::fs::create_dir_all(&pkgs).unwrap();
    let sapp = build_unsigned(BuildInput {
        app_id: "sico.user.path-glob".into(),
        app_version: "1.0.0".into(),
        component: component.to_vec(),
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("pack path_glob.sapp");
    let sapp_path = pkgs.join("path_glob.sapp");
    std::fs::write(&sapp_path, &sapp).unwrap();
    let digest = sha256_hex(&sapp);
    let lock = format!(
        r#"{{"schema":"sico:source-lock:v0","packages":[{{"name":"path_glob","version":1,"path":"pkgs/path_glob.sapp","sha256":"{digest}"}}]}}"#
    );
    std::fs::write(dir.join("sico-lock.json"), lock).unwrap();
    let consumer_path = dir.join("consumer.sico");
    let wasm_path = dir.join("consumer.component.wasm");
    std::fs::write(&consumer_path, CONSUMER_SOURCE).unwrap();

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
        "consumer build failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    std::fs::read(&wasm_path).unwrap()
}

fn run_case(
    prepared: &sico_runner::PreparedProgram,
    args: &[&str],
    stdin: &str,
) -> (i64, String, String) {
    let outcome = prepared.run(
        &ScriptInput {
            arguments: args.iter().map(|s| (*s).to_owned()).collect(),
            stdin: stdin.as_bytes().to_vec(),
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
        other => panic!("unexpected run outcome for args={args:?} stdin={stdin:?}: {other:?}"),
    }
}

#[test]
fn pure_sico_path_glob_package_rfc0063_matrix() {
    let component = compile_path_glob_package();
    let dir = unique_temp_dir("rfc0063");
    let consumer_wasm = build_consumer_with_path_glob_pkg(&dir, &component);
    let _ = std::fs::remove_dir_all(&dir);

    let runner = Runner::new().expect("runner");
    let prepared = runner
        .prepare_program_with_packages(
            &consumer_wasm,
            &FsGrants::default(),
            &NetGrants::default(),
            &[PackageBinary { bytes: component }],
        )
        .expect("prepare consumer with zero host authority");

    // 1. Normalization positive matrix.
    for (raw, expected) in [
        ("src/a/./b/../c.sico", "src/a/c.sico"),
        ("a//b/", "a/b"),
        (".", "."),
        ("a/..", "."),
        ("a/b/c", "a/b/c"),
    ] {
        let (code, out, err) = run_case(&prepared, &["normalize"], raw);
        assert_eq!((code, err.as_str()), (0, ""), "normalize {raw:?}");
        assert_eq!(out, expected, "normalize {raw:?}");
    }

    // 2. Glob match positive/negative matrix.
    for (pattern, path, expected) in [
        ("src/**/*.sico", "src/a/b/c.sico", "true"),
        ("src/**/*.sico", "src/main.sico", "true"),
        ("src/*.sico", "src/a/b.sico", "false"),
        ("src/*.sico", "src/a.sico", "true"),
        ("src/?.sico", "src/x.sico", "true"),
        ("src/?.sico", "src/xy.sico", "false"),
        ("src/[a-z][0-9].sico", "src/a7.sico", "true"),
        ("src/[a-z][0-9].sico", "src/A7.sico", "false"),
        ("src/[!0-9].sico", "src/a.sico", "true"),
        ("src/[!0-9].sico", "src/5.sico", "false"),
        ("**/test/*.log", "test/a.log", "true"),
        ("**/test/*.log", "x/y/test/a.log", "true"),
        ("src/**", "src/a/b/c", "true"),
    ] {
        let (code, out, err) = run_case(&prepared, &["matches", pattern], path);
        assert_eq!(
            (code, err.as_str()),
            (0, ""),
            "match {pattern:?} vs {path:?}"
        );
        assert_eq!(out, expected, "match {pattern:?} vs {path:?}");
    }

    // 3. Invalid path refusals (RFC-0063 frozen matrix).
    for bad in [
        "",
        "/etc/passwd",
        "src\\a.sico",
        "C:/a.sico",
        "a:b",
        "../a",
        "a/../../b",
    ] {
        let (code, _, err) = run_case(&prepared, &["normalize"], bad);
        assert_eq!(code, 1, "normalize bad={bad:?}");
        assert_eq!(err, "path-glob.invalid-input", "normalize bad={bad:?}");

        let (code, _, err) = run_case(&prepared, &["matches", "src/*.sico"], bad);
        assert_eq!(code, 1, "matches bad path={bad:?}");
        assert_eq!(err, "path-glob.invalid-input", "matches bad path={bad:?}");
    }

    // 4. Malformed bracket patterns fail closed even when path differs.
    for bad_pat in [
        "",
        "/abs/*.sico",
        "src\\*.sico",
        "C:/*.sico",
        "../a",
        "src/[abc",
        "src/[]",
        "src/[!]",
        "src/[z-a]",
    ] {
        let (code, _, err) = run_case(&prepared, &["matches", bad_pat], "other/file.txt");
        assert_eq!(code, 1, "matches bad pat={bad_pat:?}");
        assert_eq!(
            err, "path-glob.invalid-input",
            "matches bad pat={bad_pat:?}"
        );
    }

    // 5. Resource limits (limit + 1 = 4097 bytes).
    let oversized = "a".repeat(4097);
    let (code, _, err) = run_case(&prepared, &["normalize"], &oversized);
    assert_eq!(code, 1);
    assert_eq!(err, "path-glob.resource-limit");

    let (code, _, err) = run_case(&prepared, &["matches", &oversized], "a.sico");
    assert_eq!(code, 1);
    assert_eq!(err, "path-glob.resource-limit");
}
