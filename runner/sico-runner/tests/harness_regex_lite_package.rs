//! RFC-0063 / M27 H3 Slice 3: pure-Sico `sico:user/regex-lite@1.0.0` end-to-end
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

const REGEX_LITE_PKG_SOURCE: &str = include_str!("../../../packages/regex-lite/regex_lite.sico");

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

interface RegexLite version 1:
  function compile(pattern: Text) returns Result[Bytes, Text]
  function matches(re: Bytes, input: Bytes) returns Result[Bool, Text]
end interface

use pkg regex_lite version 1 expose RegexLite

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.list.get(input.arguments, U64.literal(0)):
    case ok(op):
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("compile")):
        let pat = sico.bytes.utf8_decode(input.stdin)
        match regex_lite.compile(pat):
          case ok(re):
            return ok(ScriptOutput(stdout: re, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
          case error(err):
            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("match")):
        match sico.list.get(input.arguments, U64.literal(1)):
          case ok(pat):
            match regex_lite.compile(pat):
              case ok(re):
                match regex_lite.matches(re, input.stdin):
                  case ok(hit):
                    if hit:
                      return ok(ScriptOutput(stdout: sico.text.encode("true"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
                    else:
                      return ok(ScriptOutput(stdout: sico.text.encode("false"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
                    end if
                  case error(err):
                    return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(2)))
                end match
              case error(err):
                return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
            end match
          case error(_):
            return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing pattern"))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("raw-match")):
        match regex_lite.matches(input.stdin, sico.text.encode("abc")):
          case ok(hit):
            if hit:
              return ok(ScriptOutput(stdout: sico.text.encode("true"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
            else:
              return ok(ScriptOutput(stdout: sico.text.encode("false"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
            end if
          case error(err):
            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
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
        "sico-regex-lite-pkg-{label}-{}-{nanos}",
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

fn compile_regex_lite_package() -> Vec<u8> {
    let source = SourceFile::from_text(SourceId::new(0), "regex_lite.sico", REGEX_LITE_PKG_SOURCE)
        .expect("regex_lite.sico source");
    let ir = lower_core(&source).expect("regex_lite.sico lowers to IR");
    let first = compile_package_component(&ir, "regex-lite", 1, &["compile", "matches"])
        .expect("compile regex-lite package 1");
    let second = compile_package_component(&ir, "regex-lite", 1, &["compile", "matches"])
        .expect("compile regex-lite package 2");
    assert_eq!(
        first, second,
        "regex-lite package compilation must be byte-identical"
    );
    first
}

fn build_consumer_with_regex_lite_pkg(dir: &std::path::Path, component: &[u8]) -> Vec<u8> {
    let pkgs = dir.join("pkgs");
    std::fs::create_dir_all(&pkgs).unwrap();
    let sapp = build_unsigned(BuildInput {
        app_id: "sico.user.regex-lite".into(),
        app_version: "1.0.0".into(),
        component: component.to_vec(),
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("pack regex_lite.sapp");
    let sapp_path = pkgs.join("regex_lite.sapp");
    std::fs::write(&sapp_path, &sapp).unwrap();
    let digest = sha256_hex(&sapp);
    let lock = format!(
        r#"{{"schema":"sico:source-lock:v0","packages":[{{"name":"regex_lite","version":1,"path":"pkgs/regex_lite.sapp","sha256":"{digest}"}}]}}"#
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
        other => panic!("unexpected run outcome for args={args:?}: {other:?}"),
    }
}

#[test]
fn pure_sico_regex_lite_package_rfc0063_matrix() {
    let component = compile_regex_lite_package();
    let dir = unique_temp_dir("rfc0063");
    let consumer_wasm = build_consumer_with_regex_lite_pkg(&dir, &component);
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

    // 1. Positive/negative subset matrix.
    for (pat, input, expected) in [
        ("^error: E[0-9]{4}$", "error: E8017", "true"),
        ("^error: E[0-9]{4}$", "error: E801", "false"),
        ("^error: E[0-9]{4}$", "error: E80170", "false"),
        ("^error: E[0-9]{4}$", "x error: E8017", "false"),
        ("(foo|bar)+baz", "foobaz", "true"),
        ("(foo|bar)+baz", "barfoobaz", "true"),
        ("(foo|bar)+baz", "baz", "false"),
        ("^a{3}$", "aaa", "true"),
        ("^a{3}$", "aa", "false"),
        ("^a{2,4}$", "aaa", "true"),
        ("^a{2,4}$", "aaaaa", "false"),
        ("^a{2,}$", "aaaaa", "true"),
        ("^a{2,}$", "a", "false"),
        ("^a.b$", "axb", "true"),
        ("^a.b$", "a\nb", "false"),
        ("^[a-z_][0-9]+$", "_42", "true"),
        ("^[a-z_][0-9]+$", "A42", "false"),
        ("^[^0-9]+$", "abc", "true"),
        ("^[^0-9]+$", "a1c", "false"),
        (r"^\d+-\w+$", "123-ok_1", "true"),
        (r"^\d+-\w+$", "abc-ok", "false"),
        ("E[0-9]{4}", "prefix E2031 suffix", "true"),
        ("(?:ab|cd){2}", "abcd", "true"),
        ("(?:ab|cd){2}", "abxy", "false"),
    ] {
        let (code, out, err) = run_case(&prepared, &["match", pat], input.as_bytes());
        assert_eq!((code, err.as_str()), (0, ""), "pat={pat:?} input={input:?}");
        assert_eq!(out, expected, "pat={pat:?} input={input:?}");
    }

    // 2. Compile-time ReDoS / backtracking refusals (RFC-0063 frozen table).
    for bad in [
        r"(a)\1",
        r"\1",
        r"\g<x>",
        r"\k<x>",
        "(?=a)",
        "(?!a)",
        "(?<=a)",
        "(?<!a)",
        "a*+",
        "a++",
        "a?+",
        ".*+",
        "(?>a)",
        "(?|a|b)",
        "(a+)+",
        "(a+)+b",
        "(a*)*",
        "(a{0,}){0,}",
        "(a+){2,}",
        "(?(1)a|b)",
        "(?R)",
        "(?1)",
    ] {
        let (code, _, err) = run_case(&prepared, &["compile"], bad.as_bytes());
        assert_eq!(code, 1, "expected compile refusal for {bad:?}");
        assert!(
            err.starts_with("regex-lite.unsupported-construct:"),
            "expected unsupported-construct for {bad:?}, got {err:?}"
        );
    }

    // 3. Runtime step-budget backstop (never hangs, never hits FuelExhausted).
    let huge = "a".repeat(3000);
    let (code, _, err) = run_case(
        &prepared,
        &["match", "a*a*a*a*a*a*a*a*a*a*b"],
        huge.as_bytes(),
    );
    assert_eq!(code, 2, "expected runtime resource-limit");
    assert_eq!(err, "regex-lite.resource-limit");

    // 4. Compile-time limits (repeat count & pattern bytes).
    let (code, _, err) = run_case(&prepared, &["compile"], b"a{4097}");
    assert_eq!(code, 1);
    assert_eq!(err, "regex-lite.resource-limit");

    let oversized_pat = "a".repeat(4097);
    let (code, _, err) = run_case(&prepared, &["compile"], oversized_pat.as_bytes());
    assert_eq!(code, 1);
    assert_eq!(err, "regex-lite.resource-limit");

    // 5. Malformed patterns & corrupt compiled NFA bytecode.
    for bad in ["(abc", "[abc", "[z-a]", "a{5,2}", "*a"] {
        let (code, _, err) = run_case(&prepared, &["compile"], bad.as_bytes());
        assert_eq!(code, 1, "bad={bad:?}");
        assert_eq!(err, "regex-lite.invalid-input", "bad={bad:?}");
    }
    for corrupt in [
        b"BAD\n0\nM".as_slice(),
        b"SRX1\n".as_slice(),
        b"SRX1\n99\nM".as_slice(),
    ] {
        let (code, _, err) = run_case(&prepared, &["raw-match"], corrupt);
        assert_eq!(code, 1, "corrupt={corrupt:?}");
        assert_eq!(err, "regex-lite.invalid-input", "corrupt={corrupt:?}");
    }
}
