//! RFC-0063 / M27 H3 Slice 4: pure-Sico `sico:user/digest-diff@1.0.0` end-to-end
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

const DIGEST_DIFF_PKG_SOURCE: &str = include_str!("../../../packages/digest-diff/digest_diff.sico");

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

interface DigestDiff version 1:
  function sha256(data: Bytes) returns Result[Text, Text]
  function diff(a: Bytes, b: Bytes) returns Result[Bytes, Text]
end interface

use pkg digest_diff version 1 expose DigestDiff

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.list.get(input.arguments, U64.literal(0)):
    case ok(op):
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("sha256")):
        match digest_diff.sha256(input.stdin):
          case ok(digest):
            return ok(ScriptOutput(stdout: sico.text.encode(digest), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
          case error(err):
            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("diff-a")):
        match digest_diff.diff(input.stdin, sico.text.encode("a\n")):
          case ok(patch):
            return ok(ScriptOutput(stdout: patch, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
          case error(err):
            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("diff-b")):
        match digest_diff.diff(sico.text.encode("a\n"), input.stdin):
          case ok(patch):
            return ok(ScriptOutput(stdout: patch, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
          case error(err):
            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
        end match
      end if
      if sico.bytes.equal(sico.text.encode(op), sico.text.encode("diff")):
        match sico.list.get(input.arguments, U64.literal(1)):
          case ok(split_arg):
            match sico.list.get(input.arguments, U64.literal(2)):
              case ok(len_arg):
                let n = sico.bytes.length(input.stdin)
                let a_len = parse_u64_local(len_arg)
                if U64.less_than(n, a_len):
                  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "bad split length"))
                end if
                let a_bytes = slice_or_empty(input.stdin, U64.literal(0), a_len)
                let b_len = sub_local(n, a_len)
                let b_bytes = slice_or_empty(input.stdin, a_len, b_len)
                match digest_diff.diff(a_bytes, b_bytes):
                  case ok(patch):
                    if sico.bytes.equal(sico.text.encode(split_arg), sico.text.encode("repeat")):
                      match digest_diff.diff(a_bytes, b_bytes):
                        case ok(patch2):
                          if sico.bytes.equal(patch, patch2):
                            return ok(ScriptOutput(stdout: patch, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
                          else:
                            return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode("non-deterministic"), exit_code: I64.literal(2)))
                          end if
                        case error(err2):
                          return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err2), exit_code: I64.literal(1)))
                      end match
                    end if
                    return ok(ScriptOutput(stdout: patch, stderr: sico.text.encode(""), exit_code: I64.literal(0)))
                  case error(err):
                    return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(err), exit_code: I64.literal(1)))
                end match
              case error(_):
                return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing split length"))
            end match
          case error(_):
            return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing mode"))
        end match
      end if
      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "unknown op"))
    case error(_):
      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: "missing op"))
  end match
end function

function add_local(a: U64, b: U64) returns U64:
  match U64.checked_add(a, b):
    case ok(v):
      return v
    case error(_):
      return U64.literal(0)
  end match
end function

function sub_local(a: U64, b: U64) returns U64:
  match U64.checked_sub(a, b):
    case ok(v):
      return v
    case error(_):
      return U64.literal(0)
  end match
end function

function parse_u64_local(t: Text) returns U64:
  let tb = sico.text.encode(t)
  let tn = sico.bytes.length(tb)
  let ti = U64.literal(0)
  let acc = U64.literal(0)
  while U64.less_than(ti, tn):
    let ch = sico.bytes.at(tb, ti, I64.literal(48))
    let dv = sico.u64.from_i64(ch)
    let digit = sub_local(dv, U64.literal(48))
    set acc = add_local(mul_local(acc, U64.literal(10)), digit)
    set ti = add_local(ti, U64.literal(1))
  end while
  return acc
end function

function mul_local(a: U64, b: U64) returns U64:
  match U64.checked_mul(a, b):
    case ok(v):
      return v
    case error(_):
      return U64.literal(0)
  end match
end function

function slice_or_empty(data: Bytes, start: U64, len: U64) returns Bytes:
  match sico.bytes.slice(data, start, len):
    case ok(out):
      return out
    case error(_):
      return sico.text.encode("")
  end match
end function
"#;

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sico-digest-diff-pkg-{label}-{}-{nanos}",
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

fn compile_digest_diff_package() -> Vec<u8> {
    let source =
        SourceFile::from_text(SourceId::new(0), "digest_diff.sico", DIGEST_DIFF_PKG_SOURCE)
            .expect("digest_diff.sico source");
    let ir = lower_core(&source).expect("digest_diff.sico lowers to IR");
    let first = compile_package_component(&ir, "digest-diff", 1, &["sha256", "diff"])
        .expect("compile digest-diff package 1");
    let second = compile_package_component(&ir, "digest-diff", 1, &["sha256", "diff"])
        .expect("compile digest-diff package 2");
    assert_eq!(
        first, second,
        "digest-diff package compilation must be byte-identical"
    );
    first
}

fn build_consumer_with_digest_diff_pkg(dir: &std::path::Path, component: &[u8]) -> Vec<u8> {
    let pkgs = dir.join("pkgs");
    std::fs::create_dir_all(&pkgs).unwrap();
    let sapp = build_unsigned(BuildInput {
        app_id: "sico.user.digest-diff".into(),
        app_version: "1.0.0".into(),
        component: component.to_vec(),
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("pack digest_diff.sapp");
    let sapp_path = pkgs.join("digest_diff.sapp");
    std::fs::write(&sapp_path, &sapp).unwrap();
    let digest = sha256_hex(&sapp);
    let lock = format!(
        r#"{{"schema":"sico:source-lock:v0","packages":[{{"name":"digest_diff","version":1,"path":"pkgs/digest_diff.sapp","sha256":"{digest}"}}]}}"#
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

fn run_case_labeled(
    prepared: &sico_runner::PreparedProgram,
    label: &str,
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
        other => panic!("unexpected run outcome for {label} args={args:?}: {other:?}"),
    }
}

fn run_case(
    prepared: &sico_runner::PreparedProgram,
    args: &[&str],
    stdin: &[u8],
) -> (i64, String, String) {
    run_case_labeled(prepared, "default", args, stdin)
}

fn pack_pair(a: &[u8], b: &[u8]) -> (Vec<u8>, String) {
    let mut buf = Vec::with_capacity(a.len() + b.len());
    buf.extend_from_slice(a);
    buf.extend_from_slice(b);
    (buf, a.len().to_string())
}

#[test]
fn pure_sico_digest_diff_package_rfc0063_matrix() {
    let component = compile_digest_diff_package();
    let dir = unique_temp_dir("rfc0063");
    let consumer_wasm = build_consumer_with_digest_diff_pkg(&dir, &component);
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

    // 1. SHA-256 cross-checked byte-exact against sha2::Sha256.
    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    let vectors: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("abc", b"abc".to_vec()),
        ("55B", vec![b'a'; 55]),
        ("56B", vec![b'b'; 56]),
        ("64B", vec![b'c'; 64]),
        ("1000B", (0..1000).map(|i| (i % 97) as u8 + 32).collect()),
        ("binary-0x00..=0xFF", all_bytes),
    ];
    for (label, input) in &vectors {
        let expected = sha256_hex(input);
        let (code, out, err) = run_case(&prepared, &["sha256"], input);
        assert_eq!((code, err.as_str()), (0, ""), "sha256 label={label}");
        assert_eq!(out, expected, "sha256 mismatch label={label}");
    }

    // 2. Identical inputs -> hunks=0.
    let (stdin, alen) = pack_pair(b"alpha\nbeta\ngamma\n", b"alpha\nbeta\ngamma\n");
    let (code, out, err) = run_case(&prepared, &["diff", "repeat", &alen], &stdin);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, "SDD1\nadded=0\nremoved=0\ncommon=3\nhunks=0\n");

    // 3. CRLF vs LF twin -> identical after normalization.
    let (stdin, alen) = pack_pair(b"alpha\r\nbeta\r\ngamma\r\n", b"alpha\nbeta\ngamma\n");
    let (code, out, err) = run_case(&prepared, &["diff", "repeat", &alen], &stdin);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, "SDD1\nadded=0\nremoved=0\ncommon=3\nhunks=0\n");

    // 4. Single-hunk exact SDD1 output (LCS path).
    let (stdin, alen) = pack_pair(b"a\nb\nc\nd\n", b"a\nB\nc\nd\n");
    let (code, out, err) = run_case(&prepared, &["diff", "repeat", &alen], &stdin);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "SDD1\nadded=1\nremoved=1\ncommon=3\nhunks=1\n@@ -2,1 +2,1 @@\n-b\n+B\n"
    );

    // 5. Multi-hunk exact SDD1 output (LCS path).
    let (stdin, alen) = pack_pair(
        b"line1\nline2\nline3\nline4\nline5\n",
        b"line1\nTWO\nline3\nline4\nFIVE\nSIX\n",
    );
    let (code, out, err) = run_case(&prepared, &["diff", "repeat", &alen], &stdin);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "SDD1\nadded=3\nremoved=2\ncommon=3\nhunks=2\n@@ -2,1 +2,1 @@\n-line2\n+TWO\n@@ -5,1 +5,2 @@\n-line5\n+FIVE\n+SIX\n"
    );

    // 6. 1000-line file diff differing in 2 lines (lookahead path) under default fuel.
    let mut big_a = String::new();
    let mut big_b = String::new();
    for i in 1..=1000 {
        if i == 100 {
            big_a.push_str("old-100\n");
            big_b.push_str("new-100\n");
        } else if i == 800 {
            big_a.push_str("old-800\n");
            big_b.push_str("new-800\n");
        } else {
            let line = format!("row-{i:04}\n");
            big_a.push_str(&line);
            big_b.push_str(&line);
        }
    }
    let (stdin, alen) = pack_pair(big_a.as_bytes(), big_b.as_bytes());
    let (code, out, err) = run_case_labeled(
        &prepared,
        "1000-line-diff",
        &["diff", "once", &alen],
        &stdin,
    );
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "SDD1\nadded=2\nremoved=2\ncommon=998\nhunks=2\n@@ -100,1 +100,1 @@\n-old-100\n+new-100\n@@ -800,1 +800,1 @@\n-old-800\n+new-800\n"
    );

    // 7. Boundary: exactly 8192 lines passes; 8193 lines -> digest-diff.resource-limit.
    let exact_limit_lines = "x\n".repeat(8192);
    let (stdin, alen) = pack_pair(exact_limit_lines.as_bytes(), exact_limit_lines.as_bytes());
    let (code, out, err) =
        run_case_labeled(&prepared, "8192-lines", &["diff", "once", &alen], &stdin);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, "SDD1\nadded=0\nremoved=0\ncommon=8192\nhunks=0\n");

    let too_many_lines = "x\n".repeat(8193);
    let (stdin, alen) = pack_pair(too_many_lines.as_bytes(), b"x\n");
    let (code, _, err) =
        run_case_labeled(&prepared, "8193-lines", &["diff", "once", &alen], &stdin);
    assert_eq!(code, 1);
    assert_eq!(err, "digest-diff.resource-limit");

    // 8. Negative: non-UTF-8 bytes -> digest-diff.invalid-input.
    let invalid_utf8: &[u8] = &[0x61, 0xff, 0xfe, 0x0a];
    let (stdin, alen) = pack_pair(invalid_utf8, b"a\n");
    let (code, _, err) = run_case_labeled(
        &prepared,
        "invalid-utf8-a",
        &["diff", "once", &alen],
        &stdin,
    );
    assert_eq!(code, 1);
    assert_eq!(err, "digest-diff.invalid-input");

    let (stdin, alen) = pack_pair(b"a\n", invalid_utf8);
    let (code, _, err) = run_case_labeled(
        &prepared,
        "invalid-utf8-b",
        &["diff", "once", &alen],
        &stdin,
    );
    assert_eq!(code, 1);
    assert_eq!(err, "digest-diff.invalid-input");

    // 9. Negative: 1_048_577 bytes (limit + 1) for sha256 and diff -> digest-diff.resource-limit.
    let oversized = vec![b'z'; 1_048_577];
    let (code, _, err) = run_case(&prepared, &["sha256"], &oversized);
    assert_eq!(code, 1);
    assert_eq!(err, "digest-diff.resource-limit");

    let (code, _, err) = run_case(&prepared, &["diff-a"], &oversized);
    assert_eq!(code, 1);
    assert_eq!(err, "digest-diff.resource-limit");

    let (code, _, err) = run_case(&prepared, &["diff-b"], &oversized);
    assert_eq!(code, 1);
    assert_eq!(err, "digest-diff.resource-limit");
}
