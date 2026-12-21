//! RFC-0063 / M27 H3 Slice 1: pure-Sico `sico:user/json@1.0.0` end-to-end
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

const JSON_PKG_SOURCE: &str = include_str!("../../../packages/json/json.sico");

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

interface Json version 1:
  function parse(data: Bytes) returns Result[Bytes, Text]
  function emit(value: Bytes) returns Result[Bytes, Text]
  function get(data: Bytes, pointer: Text) returns Result[Bytes, Text]
end interface

use pkg json version 1 expose Json

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.list.get(input.arguments, U64.literal(0)):
    case ok(op):
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("roundtrip")):
        match json.parse(input.stdin):
          case ok(packed):
            match json.emit(packed):
              case ok(out):
                return ok(ScriptOutput(stdout: out, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
              case error(err):
                return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(2)))
            end match
          case error(err):
            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("emit")):
        match json.emit(input.stdin):
          case ok(out):
            return ok(ScriptOutput(stdout: out, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
          case error(err):
            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("get")):
        match sico.list.get(input.arguments, U64.literal(1)):
          case ok(ptr):
            match json.get(input.stdin, ptr):
              case ok(sub):
                match json.emit(sub):
                  case ok(out):
                    return ok(ScriptOutput(stdout: out, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
                  case error(err):
                    return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(2)))
                end match
              case error(err):
                return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
            end match
          case error(_):
            return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing pointer"))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("parse-get")):
        match sico.list.get(input.arguments, U64.literal(1)):
          case ok(ptr):
            match json.parse(input.stdin):
              case ok(packed):
                match json.get(packed, ptr):
                  case ok(sub):
                    match json.emit(sub):
                      case ok(out):
                        return ok(ScriptOutput(stdout: out, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
                      case error(err):
                        return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(2)))
                    end match
                  case error(err):
                    return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
                end match
              case error(err):
                return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
            end match
          case error(_):
            return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing pointer"))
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
        "sico-json-pkg-{label}-{}-{nanos}",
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

fn compile_json_package() -> Vec<u8> {
    let source = SourceFile::from_text(SourceId::new(0), "json.sico", JSON_PKG_SOURCE)
        .expect("json.sico source");
    let ir = lower_core(&source).expect("json.sico lowers to IR");
    let first = compile_package_component(&ir, "json", 1, &["parse", "emit", "get"])
        .expect("compile json package 1");
    let second = compile_package_component(&ir, "json", 1, &["parse", "emit", "get"])
        .expect("compile json package 2");
    assert_eq!(
        first, second,
        "json package compilation must be byte-identical"
    );
    first
}

fn build_consumer_with_json_pkg(dir: &std::path::Path, component: &[u8]) -> Vec<u8> {
    let pkgs = dir.join("pkgs");
    std::fs::create_dir_all(&pkgs).unwrap();
    let sapp = build_unsigned(BuildInput {
        app_id: "sico.user.json".into(),
        app_version: "1.0.0".into(),
        component: component.to_vec(),
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("pack json.sapp");
    let sapp_path = pkgs.join("json.sapp");
    std::fs::write(&sapp_path, &sapp).unwrap();
    let digest = sha256_hex(&sapp);
    let lock = format!(
        r#"{{"schema":"sico:source-lock:v0","packages":[{{"name":"json","version":1,"path":"pkgs/json.sapp","sha256":"{digest}"}}]}}"#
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
        other => panic!(
            "unexpected run outcome for args={args:?} stdin_len={} head={:?}: {other:?}",
            stdin.len(),
            String::from_utf8_lossy(&stdin[..stdin.len().min(64)])
        ),
    }
}

#[test]
fn pure_sico_json_package_rfc0063_matrix() {
    let component = compile_json_package();
    let dir = unique_temp_dir("rfc0063");
    let consumer_wasm = build_consumer_with_json_pkg(&dir, &component);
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

    // 1. Canonical key ordering & round-trip.
    let (code, out, err) = run_case(
        &prepared,
        &["roundtrip"],
        br#" { "b" : null , "a" : [ 1 , 2 ] } "#,
    );
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, r#"{"a":[1,2],"b":null}"#);

    // 2. Exact I64 bounds & -0 normalization.
    let (code, out, _) = run_case(
        &prepared,
        &["roundtrip"],
        br#"[-9223372036854775808,9223372036854775807,-0,0]"#,
    );
    assert_eq!(code, 0);
    assert_eq!(out, r#"[-9223372036854775808,9223372036854775807,0,0]"#);

    // 3. String escapes & Unicode surrogate pair canonicalization.
    let (code, out, _) = run_case(
        &prepared,
        &["roundtrip"],
        br#"["\"\\\n\t\/\u0041","\uD83D\uDE00"]"#,
    );
    assert_eq!(code, 0);
    assert_eq!(out, r#"["\"\\\n\t/A","\ud83d\ude00"]"#);

    // 4. Raw UTF-8 emoji canonicalizes identically to surrogate pair.
    let (code, out_utf8, _) = run_case(&prepared, &["roundtrip"], "[\"😀\"]".as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out_utf8, r#"["\ud83d\ude00"]"#);

    // 5. JSON Pointer get (root, nested, ~0/~1, chained parse -> get).
    let (code, out, _) = run_case(&prepared, &["get", ""], br#"{"b":2,"a":1}"#);
    assert_eq!(code, 0);
    assert_eq!(out, r#"{"a":1,"b":2}"#);

    let (code, out, _) = run_case(&prepared, &["get", "/a/1"], br#"{"a":[10,20,30]}"#);
    assert_eq!(code, 0);
    assert_eq!(out, "20");

    let (code, out, _) = run_case(&prepared, &["get", "/a~1b/m~0n"], br#"{"a/b":{"m~n":42}}"#);
    assert_eq!(code, 0);
    assert_eq!(out, "42");

    let (code, out, _) = run_case(&prepared, &["parse-get", "/b"], br#"{"b":true,"a":false}"#);
    assert_eq!(code, 0);
    assert_eq!(out, "true");

    // 6. Exact nesting depth boundary: 256 succeeds.
    let depth_256 = format!("{}1{}", "[".repeat(256), "]".repeat(256));
    let (code, out, err) = run_case(&prepared, &["roundtrip"], depth_256.as_bytes());
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, depth_256);

    // 7. Negative matrix: invalid-input refusals.
    for bad in [
        br#"{"a":1"#.as_slice(),
        br#"{"a":1} 2"#.as_slice(),
        b"1.5".as_slice(),
        b"1e5".as_slice(),
        b"9223372036854775808".as_slice(),
        b"-9223372036854775809".as_slice(),
        b"01".as_slice(),
        br#"{"a":1,"a":2}"#.as_slice(),
        br#""\uD800""#.as_slice(),
        b"".as_slice(),
        &[0xff, 0xfe],
    ] {
        let (code, out, err) = run_case(&prepared, &["roundtrip"], bad);
        assert_eq!(code, 1, "expected refusal for {bad:?}, got out={out:?}");
        assert!(
            err.starts_with("json.invalid-input:"),
            "expected json.invalid-input for {bad:?}, got {err:?}"
        );
    }

    // 8. Negative matrix: depth limit+1 (257) and extreme nesting (10000).
    let depth_257 = format!("{}1{}", "[".repeat(257), "]".repeat(257));
    let (code, _, err) = run_case(&prepared, &["roundtrip"], depth_257.as_bytes());
    assert_eq!(code, 1);
    assert_eq!(err, "json.resource-limit");

    let depth_10000 = format!("{}1{}", "[".repeat(10_000), "]".repeat(10_000));
    let (code, _, err) = run_case(&prepared, &["roundtrip"], depth_10000.as_bytes());
    assert_eq!(code, 1);
    assert_eq!(err, "json.resource-limit");

    // 9. Negative matrix: pointer-missing & pointer-malformed.
    for (ptr, doc) in [
        ("/missing", br#"{"a":1}"#.as_slice()),
        ("/a/99", br#"{"a":[1]}"#.as_slice()),
        ("/a/01", br#"{"a":[1,2]}"#.as_slice()),
        ("/b/x", br#"{"b":true}"#.as_slice()),
    ] {
        let (code, _, err) = run_case(&prepared, &["get", ptr], doc);
        assert_eq!(code, 1, "ptr={ptr}");
        assert_eq!(err, "json.pointer-missing", "ptr={ptr}");
    }
    for ptr in ["a/b", "/a~2b", "/a~"] {
        let (code, _, err) = run_case(&prepared, &["get", ptr], br#"{"a":1}"#);
        assert_eq!(code, 1, "ptr={ptr}");
        assert_eq!(err, "json.pointer-malformed", "ptr={ptr}");
    }

    // 10. Negative matrix: emit rejects non-SJS1 and non-canonical bytes.
    for bad in [
        br#"{"a":1}"#.as_slice(),
        b"SJS1{ \"a\" : 1 }".as_slice(),
        b"SJS1{bad".as_slice(),
    ] {
        let (code, _, err) = run_case(&prepared, &["emit"], bad);
        assert_eq!(code, 1, "emit bad={bad:?}");
        assert!(
            err.starts_with("json.invalid-input:"),
            "emit bad={bad:?} err={err:?}"
        );
    }
}
