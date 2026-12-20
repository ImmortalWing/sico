//! Black-box compiled-from-source acceptance tests for `sico:script/process@1.2.0`,
//! `ADR-0021` containment & high-integrity preconditions, M10 `process-*`
//! observability events (`process-spawn`, `process-exit`, `process-kill`,
//! `process-error`), and `E2028` shape checks.

use sha2::{Digest, Sha256};
use sico_observability::{EventRedactor, MAX_MESSAGE_BYTES, parse_execution_event};
use sico_runner::{
    CancelToken, EnvGrants, ExecGrants, FsGrants, HttpPolicy, MAX_CHILD_CAPTURE_BYTES, NetGrants,
    ProcessHostConfig, RunOutcome, Runner, RunnerLimits, ScriptInput, execution_events,
};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const BASIC_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-process-basic.sico");
const STREAM_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-process-stream.sico");

const MULTI_SPAWN_SOURCE: &str = r#"
record ScriptInput:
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

enum ProcessError:
  case Denied
  case NotFound
  case PinMismatch
  case InvalidInput
  case Escape
  case ResourceLimit
  case Cancelled
  case Io
end enum

record CaptureOptions:
  field alias: Text
  field argv: List[Text]
  field cwd: Text
  field env: List[Text]
  field timeout_ms: U64
  field stdin: Bytes
end record

record SpawnOptions:
  field alias: Text
  field argv: List[Text]
  field cwd: Text
  field env: List[Text]
  field timeout_ms: U64
end record

record ExitStatus:
  field code: I64
  field signal: Option[U64]
  field stdout: Bytes
  field stderr: Bytes
  field wall_ms: U64
  field timed_out: Bool
end record

function err_text(err: ProcessError) returns Text:
  match err:
    case ProcessError.Denied:
      return "denied"
    case ProcessError.NotFound:
      return "not-found"
    case ProcessError.PinMismatch:
      return "pin-mismatch"
    case ProcessError.InvalidInput:
      return "invalid-input"
    case ProcessError.Escape:
      return "escape"
    case ProcessError.ResourceLimit:
      return "resource-limit"
    case ProcessError.Cancelled:
      return "cancelled"
    case ProcessError.Io:
      return "io"
  end match
end function

function arg_or(args: List[Text], idx: U64, fallback: Text) returns Text:
  match sico.list.get(args, idx):
    case ok(val):
      return val
    case error(_):
      return fallback
  end match
end function

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let mode = arg_or(input.arguments, U64.literal(0), "limit")
  if sico.text.compare(mode, "cancel-grandchild") == I64.literal(0):
    let argv_c = sico.list.append(sico.list.append(sico.text.split_lines(""), "--grandchild"), "60000")
    let opts_c = CaptureOptions(alias: "tool", argv: argv_c, cwd: "", env: sico.text.split_lines(""), timeout_ms: U64.literal(0), stdin: sico.text.encode(""))
    match sico.process.run(opts_c):
      case ok(st_c):
        return ok(ScriptOutput(stdout: sico.text.encode(sico.i64.to_text(st_c.code)), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
      case error(err_c):
        return ok(ScriptOutput(stdout: sico.text.encode(sico.text.concat("error:", err_text(err_c))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    end match
  end if

  if sico.text.compare(mode, "timeout-grandchild") == I64.literal(0):
    let argv_t = sico.list.append(sico.list.append(sico.text.split_lines(""), "--grandchild"), "60000")
    let opts_t = CaptureOptions(alias: "tool", argv: argv_t, cwd: "", env: sico.text.split_lines(""), timeout_ms: U64.literal(250), stdin: sico.text.encode(""))
    match sico.process.run(opts_t):
      case ok(st_t):
        let tout_t = "false"
        if st_t.timed_out:
          set tout_t = "true"
        end if
        let msg_t = sico.text.concat("timed_out=", sico.text.concat(tout_t, sico.text.concat("|code=", sico.i64.to_text(st_t.code))))
        return ok(ScriptOutput(stdout: sico.text.encode(msg_t), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
      case error(err_t):
        return ok(ScriptOutput(stdout: sico.text.encode(sico.text.concat("error:", err_text(err_t))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    end match
  end if

  if sico.text.compare(mode, "detach-grandchild") == I64.literal(0):
    let argv_d = sico.list.append(sico.list.append(sico.text.split_lines(""), "--grandchild-detach"), "60000")
    let opts_d = CaptureOptions(alias: "tool", argv: argv_d, cwd: "", env: sico.text.split_lines(""), timeout_ms: U64.literal(2000), stdin: sico.text.encode(""))
    match sico.process.run(opts_d):
      case ok(st_d):
        let tout_d = "false"
        if st_d.timed_out:
          set tout_d = "true"
        end if
        let msg_d = sico.text.concat("timed_out=", sico.text.concat(tout_d, sico.text.concat("|code=", sico.i64.to_text(st_d.code))))
        return ok(ScriptOutput(stdout: sico.text.encode(msg_d), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
      case error(err_d):
        return ok(ScriptOutput(stdout: sico.text.encode(sico.text.concat("error:", err_text(err_d))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    end match
  end if

  if sico.text.compare(mode, "events") == I64.literal(0):
    let cwd = arg_or(input.arguments, U64.literal(1), "")
    let arg_secret = arg_or(input.arguments, U64.literal(2), "ARG_SECRET_MARKER")
    let argv1 = sico.list.append(sico.list.append(sico.text.split_lines(""), "--argv"), arg_secret)
    let env1 = sico.list.append(sico.text.split_lines(""), "EXPOSED_TEST_ENV")
    let c1 = CaptureOptions(alias: "tool", argv: argv1, cwd: cwd, env: env1, timeout_ms: U64.literal(0), stdin: sico.text.encode(""))
    let _r1 = sico.process.run(c1)

    let argv2 = sico.list.append(sico.list.append(sico.text.split_lines(""), "--sleep-ms"), "60000")
    let sp2 = SpawnOptions(alias: "tool", argv: argv2, cwd: cwd, env: sico.text.split_lines(""), timeout_ms: U64.literal(0))
    match sico.process.spawn(sp2, none, none, none):
      case ok(child):
        let _k = sico.process.kill(child)
        let _w = sico.process.wait(child)
      case error(_):
        let _z = U64.literal(0)
    end match

    let argv3 = sico.list.append(sico.list.append(sico.text.split_lines(""), "--exit"), "0")
    let c3 = CaptureOptions(alias: "badpin", argv: argv3, cwd: "", env: sico.text.split_lines(""), timeout_ms: U64.literal(0), stdin: sico.text.encode(""))
    let _r3 = sico.process.run(c3)
    return ok(ScriptOutput(stdout: sico.text.encode("events-done"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
  end if

  let argv_sleep = sico.list.append(sico.list.append(sico.text.split_lines(""), "--sleep-ms"), "60000")
  let sp = SpawnOptions(alias: "tool", argv: argv_sleep, cwd: "", env: sico.text.split_lines(""), timeout_ms: U64.literal(0))
  match sico.process.spawn(sp, none, none, none):
    case ok(c1):
      let second_res = ""
      match sico.process.spawn(sp, none, none, none):
        case ok(c2):
          let _k2 = sico.process.kill(c2)
          let _w2 = sico.process.wait(c2)
          set second_res = "second:ok"
        case error(err):
          set second_res = sico.text.concat("second:", err_text(err))
      end match
      let _k1 = sico.process.kill(c1)
      let _w1 = sico.process.wait(c1)
      return ok(ScriptOutput(stdout: sico.text.encode(second_res), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(err):
      return ok(ScriptOutput(stdout: sico.text.encode(sico.text.concat("first:", err_text(err))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
  end match
end function
"#;

struct TempDir {
    base: PathBuf,
    root: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "sico-process-source-{label}-{}-{}",
            std::process::id(),
            CALL.fetch_add(1, Ordering::Relaxed)
        ));
        let root = base.join("root");
        let outside = base.join("outside");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(root.join("sub")).expect("create root/sub");
        std::fs::create_dir_all(&outside).expect("create outside");
        Self { base, root }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_owned()
}

fn process_helper_bin() -> PathBuf {
    let exe_name = if cfg!(windows) {
        "process_helper.exe"
    } else {
        "process_helper"
    };
    let bin = repo_root().join("target").join("debug").join(exe_name);
    if !bin.exists() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
        let out = std::process::Command::new(cargo)
            .stdin(Stdio::null())
            .current_dir(repo_root())
            .args([
                "build",
                "--locked",
                "--offline",
                "-p",
                "sico-process-provider",
                "--bin",
                "process_helper",
            ])
            .output()
            .expect("build process_helper");
        assert!(
            out.status.success(),
            "failed to build process_helper: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(bin.exists(), "process_helper missing at {}", bin.display());
    bin
}

fn sha256_hex_file(path: &Path) -> String {
    let bytes = std::fs::read(path).expect("read exe for sha256");
    let digest = Sha256::digest(&bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        write!(out, "{b:02x}").unwrap();
    }
    out
}

fn compile_source(dir: &Path, name: &str, source: &str) -> PathBuf {
    let source_path = dir.join(format!("{name}.sico"));
    let component_path = dir.join(format!("{name}.component.wasm"));
    std::fs::write(&source_path, source).expect("write source");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_cli::run(
        [
            std::ffi::OsString::from("sico"),
            std::ffi::OsString::from("build"),
            std::ffi::OsString::from("--profile"),
            std::ffi::OsString::from("script-v0"),
            std::ffi::OsString::from("--output"),
            component_path.as_os_str().to_owned(),
            source_path.as_os_str().to_owned(),
        ],
        &mut std::io::empty(),
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(
        exit,
        0,
        "sico build failed for {name}: {}",
        String::from_utf8_lossy(&stderr)
    );
    component_path
}

fn check_source(dir: &Path, name: &str, source: &str) -> (i32, String) {
    let source_path = dir.join(format!("{name}.sico"));
    std::fs::write(&source_path, source).expect("write source");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_cli::run(
        [
            std::ffi::OsString::from("sico"),
            std::ffi::OsString::from("check"),
            source_path.as_os_str().to_owned(),
        ],
        &mut std::io::empty(),
        &mut stdout,
        &mut stderr,
    );
    (exit, String::from_utf8_lossy(&stderr).into_owned())
}

#[test]
fn process_run_spawn_literal_argv_and_subtree_teardown_leave_zero_orphans() {
    let dir = TempDir::new("lifecycle");
    let helper = process_helper_bin();
    let helper_str = helper.to_str().expect("utf-8 helper path");
    let allow_exec = format!("tool={helper_str}");

    let basic_wasm = compile_source(&dir.base, "proc_basic", BASIC_SOURCE);
    let stream_wasm = compile_source(&dir.base, "proc_stream", STREAM_SOURCE);
    let multi_wasm = compile_source(&dir.base, "proc_multi", MULTI_SPAWN_SOURCE);

    // 1. Literal shell metacharacters in argv + stdin echo.
    let lit_arg = "; && | $(echo pwn) `id` %OS%";
    let lit = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--allow-exec", &allow_exec])
        .arg("--fs-write-root")
        .arg(&dir.root)
        .arg(&basic_wasm)
        .args(["--", "run", "tool", "--argv", "", "unused"])
        .output()
        .expect("spawn literal check");
    assert_eq!(lit.status.code(), Some(0));
    let lit_out = String::from_utf8_lossy(&lit.stdout);
    assert!(
        lit_out.contains("code=0|sig=none|timed_out=false"),
        "expected clean exit, got: {lit_out}"
    );

    // Use multi-arg stream/basic or check stdin echo + argv probe via MULTI_SPAWN_SOURCE / BASIC_SOURCE:
    let stdin_echo = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--allow-exec", &allow_exec])
        .arg("--fs-write-root")
        .arg(&dir.root)
        .arg(&basic_wasm)
        .args(["--", "run", "tool", "--echo-stdin", "", "hello-stdin"])
        .output()
        .expect("spawn echo-stdin");
    assert_eq!(stdin_echo.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&stdin_echo.stdout),
        "code=0|sig=none|timed_out=false|out_len=11|err_len=0|stdout=hello-stdin"
    );

    // Verify shell metacharacters are passed verbatim without shell interpretation via stream_wasm (`--argv`, `<lit_arg>`).
    let meta = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--allow-exec", &allow_exec])
        .arg("--fs-write-root")
        .arg(&dir.root)
        .arg(&stream_wasm)
        .args(["--", "stream", "tool", "--argv", lit_arg])
        .output()
        .expect("spawn literal metacharacters");
    assert_eq!(
        meta.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&meta.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&meta.stdout), "spawn:code=0");
    let expected_argv_line = format!("0:{}:{lit_arg}\n", lit_arg.len());
    assert_eq!(
        std::fs::read_to_string(dir.root.join("child_out.txt")).expect("read child_out.txt"),
        expected_argv_line
    );

    // 2. Spawn grandchild sleeping 60s and kill subtree -> completes promptly (< 5s).
    let start_kill = Instant::now();
    let killed = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--allow-exec", &allow_exec])
        .arg("--fs-write-root")
        .arg(&dir.root)
        .arg(&stream_wasm)
        .args(["--", "kill", "tool", "--grandchild", "60000"])
        .output()
        .expect("spawn grandchild kill");
    let kill_elapsed = start_kill.elapsed();
    assert_eq!(killed.status.code(), Some(0));
    assert!(
        kill_elapsed < Duration::from_secs(5),
        "kill + grandchild teardown took too long ({kill_elapsed:?})"
    );
    let kill_out = String::from_utf8_lossy(&killed.stdout);
    assert!(
        kill_out.starts_with("kill:ok|wait:"),
        "expected kill:ok|wait:..., got: {kill_out}"
    );

    // 3. Timeout on 60s parent+grandchild & detached 60s grandchild pipe teardown -> both complete promptly (< 5s).
    let start_tout = Instant::now();
    let tout = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--allow-exec", &allow_exec])
        .arg("--fs-write-root")
        .arg(&dir.root)
        .arg(&multi_wasm)
        .args(["--", "timeout-grandchild"])
        .output()
        .expect("spawn timeout grandchild");
    let tout_elapsed = start_tout.elapsed();
    assert_eq!(tout.status.code(), Some(0));
    assert!(
        tout_elapsed < Duration::from_secs(5),
        "timeout grandchild teardown took too long ({tout_elapsed:?})"
    );
    let tout_out = String::from_utf8_lossy(&tout.stdout);
    assert!(
        tout_out.starts_with("timed_out=true|code=") && tout_out != "timed_out=true|code=0",
        "expected non-zero timed_out status, got: {tout_out}"
    );

    let start_detach = Instant::now();
    let detach = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--allow-exec", &allow_exec])
        .arg("--fs-write-root")
        .arg(&dir.root)
        .arg(&multi_wasm)
        .args(["--", "detach-grandchild"])
        .output()
        .expect("spawn detach grandchild");
    let detach_elapsed = start_detach.elapsed();
    assert_eq!(detach.status.code(), Some(0));
    assert!(
        detach_elapsed < Duration::from_secs(5),
        "detached grandchild teardown took too long ({detach_elapsed:?})"
    );
    assert_eq!(
        String::from_utf8_lossy(&detach.stdout),
        "timed_out=false|code=0"
    );

    // 4. Cancellation subtree teardown via CancelToken in-process.
    let multi_bytes = std::fs::read(&multi_wasm).expect("read multi wasm");
    let mut exec = ExecGrants::default();
    exec.grant("tool", helper_str).expect("grant tool");
    let config = ProcessHostConfig {
        exec,
        ..ProcessHostConfig::default()
    };
    let canon_root = dir.root.canonicalize().expect("canonical root");
    let fs = FsGrants {
        read_roots: vec![canon_root.clone()],
        write_roots: vec![canon_root],
    };
    let runner = Runner::new()
        .expect("runner builds")
        .with_process_config(config);
    let cancel = CancelToken::new();
    let cancel_trigger = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        cancel_trigger.cancel();
    });
    let start_cancel = Instant::now();
    let outcome = runner
        .run_program_with_env(
            &multi_bytes,
            &ScriptInput {
                arguments: vec!["cancel-grandchild".to_owned()],
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &cancel,
            &fs,
            &NetGrants::default(),
            &HttpPolicy::default(),
            &EnvGrants::default(),
        )
        .expect("cancel run completes");
    assert!(
        start_cancel.elapsed() < Duration::from_secs(5),
        "cancelled process run hung past teardown budget"
    );
    assert!(matches!(outcome, RunOutcome::Cancelled));
}

#[test]
fn process_authority_pin_escape_resource_limit_and_high_integrity_enforce_fail_closed() {
    let dir = TempDir::new("security");
    let helper = process_helper_bin();
    let helper_str = helper.to_str().expect("utf-8 helper path");
    let helper_sha = sha256_hex_file(&helper);
    let allow_exec = format!("tool={helper_str}");

    let basic_wasm = compile_source(&dir.base, "proc_basic", BASIC_SOURCE);
    let multi_wasm = compile_source(&dir.base, "proc_multi", MULTI_SPAWN_SOURCE);

    // 1. Default-deny: ungranted alias, path-shaped alias, ungranted env.
    for (label, flags, args, expected) in [
        (
            "ungranted_alias",
            vec![],
            vec!["run", "tool", "--exit", "", ""],
            "error:denied",
        ),
        (
            "path_shaped_alias",
            vec!["--allow-exec", &allow_exec],
            vec!["run", helper_str, "--exit", "", ""],
            "error:denied",
        ),
        (
            "ungranted_env",
            vec![
                "--allow-exec",
                &allow_exec,
                "--fs-write-root",
                dir.root.to_str().unwrap(),
            ],
            vec!["ungranted-env", "tool", "--exit", "", ""],
            "error:denied",
        ),
        (
            "cwd_escape",
            vec![
                "--allow-exec",
                &allow_exec,
                "--fs-write-root",
                dir.root.to_str().unwrap(),
            ],
            vec!["run", "tool", "--exit", "../outside", ""],
            "error:escape",
        ),
        (
            "pin_mismatch",
            vec![
                "--allow-exec",
                &allow_exec,
                "--fs-write-root",
                dir.root.to_str().unwrap(),
                "--exec-sha256",
                "tool",
                "0000000000000000000000000000000000000000000000000000000000000000",
            ],
            vec!["run", "tool", "--exit", "", ""],
            "error:pin-mismatch",
        ),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
            .stdin(Stdio::null())
            .args(&flags)
            .arg(&basic_wasm)
            .arg("--")
            .args(&args)
            .output()
            .expect("spawn security probe");
        assert_eq!(out.status.code(), Some(0), "{label}: {:?}", out);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            expected,
            "{label} mismatch"
        );
    }

    // 2. Valid --exec-sha256 pin succeeds.
    let valid_pin = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args([
            "--allow-exec",
            &allow_exec,
            "--fs-write-root",
            dir.root.to_str().unwrap(),
            "--exec-sha256",
            "tool",
            &helper_sha,
        ])
        .arg(&basic_wasm)
        .args(["--", "run", "tool", "--echo-stdin", "", "pin-ok"])
        .output()
        .expect("spawn valid pin");
    assert_eq!(valid_pin.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&valid_pin.stdout).ends_with("|stdout=pin-ok"),
        "stdout: {}",
        String::from_utf8_lossy(&valid_pin.stdout)
    );

    // 3. ResourceLimit: MAX_CHILD_CAPTURE_BYTES + 1.
    let over_capture = (MAX_CHILD_CAPTURE_BYTES + 1).to_string();
    // Pass `--stdout` and byte count via a small wrapper source so 2 args reach child:
    let over_src = format!(
        r#"
record ScriptInput:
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
enum ProcessError:
  case Denied
  case NotFound
  case PinMismatch
  case InvalidInput
  case Escape
  case ResourceLimit
  case Cancelled
  case Io
end enum
record CaptureOptions:
  field alias: Text
  field argv: List[Text]
  field cwd: Text
  field env: List[Text]
  field timeout_ms: U64
  field stdin: Bytes
end record
record ExitStatus:
  field code: I64
  field signal: Option[U64]
  field stdout: Bytes
  field stderr: Bytes
  field wall_ms: U64
  field timed_out: Bool
end record
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let argv = sico.list.append(sico.list.append(sico.text.split_lines(""), "--stdout"), "{over_capture}")
  let opts = CaptureOptions(alias: "tool", argv: argv, cwd: "", env: sico.text.split_lines(""), timeout_ms: U64.literal(0), stdin: sico.text.encode(""))
  match sico.process.run(opts):
    case ok(_):
      return ok(ScriptOutput(stdout: sico.text.encode("unexpected-ok"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(err):
      match err:
        case ProcessError.ResourceLimit:
          return ok(ScriptOutput(stdout: sico.text.encode("resource-limit"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
        case ProcessError.Denied:
          return ok(ScriptOutput(stdout: sico.text.encode("denied"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
        case ProcessError.NotFound:
          return ok(ScriptOutput(stdout: sico.text.encode("not-found"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
        case ProcessError.PinMismatch:
          return ok(ScriptOutput(stdout: sico.text.encode("pin-mismatch"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
        case ProcessError.InvalidInput:
          return ok(ScriptOutput(stdout: sico.text.encode("invalid-input"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
        case ProcessError.Escape:
          return ok(ScriptOutput(stdout: sico.text.encode("escape"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
        case ProcessError.Cancelled:
          return ok(ScriptOutput(stdout: sico.text.encode("cancelled"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
        case ProcessError.Io:
          return ok(ScriptOutput(stdout: sico.text.encode("io"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
      end match
  end match
end function
"#
    );
    let over_wasm = compile_source(&dir.base, "proc_over_capture", &over_src);
    let cap_out = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--allow-exec", &allow_exec])
        .arg("--fs-write-root")
        .arg(&dir.root)
        .arg(&over_wasm)
        .output()
        .expect("spawn over-capture");
    assert_eq!(cap_out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&cap_out.stdout), "resource-limit");

    // 4. ResourceLimit: --max-child-procs 1 + 2nd concurrent spawn -> resource-limit.
    let proc_limit = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--allow-exec", &allow_exec, "--max-child-procs", "1"])
        .arg("--fs-write-root")
        .arg(&dir.root)
        .arg(&multi_wasm)
        .args(["--", "limit"])
        .output()
        .expect("spawn max-child-procs");
    assert_eq!(proc_limit.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&proc_limit.stdout),
        "second:resource-limit"
    );

    // 5. --high-integrity without --exec-sha256 or --trusted-host-tool -> startup refusal exit 121.
    let hi_fail = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args(["--high-integrity", "--allow-exec", &allow_exec])
        .arg(&basic_wasm)
        .output()
        .expect("spawn high-integrity fail");
    assert_eq!(
        hi_fail.status.code(),
        Some(121),
        "stderr: {}",
        String::from_utf8_lossy(&hi_fail.stderr)
    );
    assert!(
        String::from_utf8_lossy(&hi_fail.stderr).contains("high-integrity"),
        "stderr: {}",
        String::from_utf8_lossy(&hi_fail.stderr)
    );

    // 6. --high-integrity with --trusted-host-tool tool -> succeeds (exit 0).
    let hi_ok = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .args([
            "--high-integrity",
            "--allow-exec",
            &allow_exec,
            "--fs-write-root",
            dir.root.to_str().unwrap(),
            "--trusted-host-tool",
            "tool",
        ])
        .arg(&basic_wasm)
        .args(["--", "run", "tool", "--echo-stdin", "", "hi-ok"])
        .output()
        .expect("spawn high-integrity trusted");
    assert_eq!(
        hi_ok.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&hi_ok.stderr)
    );
    assert!(String::from_utf8_lossy(&hi_ok.stdout).ends_with("|stdout=hi-ok"));
}

struct TestSecretRedactor;

impl EventRedactor for TestSecretRedactor {
    fn redact(&self, bytes: &[u8]) -> Vec<u8> {
        let text = String::from_utf8_lossy(bytes);
        if text.contains("ARG_SECRET_MARKER") || text.contains("ENV_SECRET_VALUE") {
            text.replace("ARG_SECRET_MARKER", "[REDACTED]")
                .replace("ENV_SECRET_VALUE", "[REDACTED]")
                .into_bytes()
        } else {
            bytes.to_vec()
        }
    }
}

#[test]
fn process_m10_observability_events_are_redacted_bounded_and_cover_all_kinds() {
    let dir = TempDir::new("m10-events");
    let helper = process_helper_bin();
    let helper_str = helper.to_str().expect("utf-8 helper path");

    let multi_wasm = compile_source(&dir.base, "proc_multi", MULTI_SPAWN_SOURCE);
    let multi_bytes = std::fs::read(&multi_wasm).expect("read multi wasm");

    let mut exec = ExecGrants::default();
    exec.grant("tool", helper_str).expect("grant tool");
    exec.grant("badpin", helper_str).expect("grant badpin");
    exec.pin("badpin", &"0".repeat(64)).expect("pin badpin");
    let config = ProcessHostConfig {
        exec,
        ..ProcessHostConfig::default()
    };

    let canon_root = dir.root.canonicalize().expect("canonical root");
    let fs = FsGrants {
        read_roots: vec![canon_root.clone()],
        write_roots: vec![canon_root.clone()],
    };
    let mut env = EnvGrants::default();
    env.grant("EXPOSED_TEST_ENV").expect("grant env");

    let runner = Runner::new()
        .expect("runner builds")
        .with_process_config(config);
    let prepared = runner
        .prepare_program_with_env(
            &multi_bytes,
            &fs,
            &NetGrants::default(),
            &HttpPolicy::default(),
            &env,
        )
        .expect("prepare process component");

    let cwd_marker = "sub";
    let arg_marker = "ARG_SECRET_MARKER";
    let observed = prepared
        .run_observed(
            &ScriptInput {
                arguments: vec![
                    "events".to_owned(),
                    cwd_marker.to_owned(),
                    arg_marker.to_owned(),
                ],
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
            "run-m27-process-src",
            1,
        )
        .expect("run_observed completes");

    let frames = execution_events(&observed, "run-m27-process-src", 1, &TestSecretRedactor)
        .expect("execution_events builds");
    let parsed: Vec<_> = frames
        .iter()
        .map(|f| parse_execution_event(f).expect("valid ExecutionEvent JSON"))
        .collect();

    let kinds: Vec<_> = parsed.iter().map(|e| e.kind.as_str()).collect();
    for required in [
        "process-spawn",
        "process-exit",
        "process-kill",
        "process-error",
    ] {
        assert!(
            kinds.contains(&required),
            "missing M10 event kind `{required}` in {kinds:?}"
        );
    }

    for event in &parsed {
        if event.kind.starts_with("process-") {
            let msg = event
                .payload
                .message
                .as_deref()
                .expect("process-* event carries message");
            assert!(
                msg.len() <= MAX_MESSAGE_BYTES,
                "process-* message exceeded MAX_MESSAGE_BYTES: {}",
                msg.len()
            );
            assert!(
                !msg.contains(arg_marker),
                "argv content leaked into {}: {msg}",
                event.kind
            );
            assert!(
                !msg.contains(cwd_marker),
                "cwd leaked into {}: {msg}",
                event.kind
            );
            assert!(
                !msg.contains(helper_str),
                "host exe path leaked into {}: {msg}",
                event.kind
            );
        }
    }
}

#[test]
fn process_malformed_declarations_fail_with_e2028() {
    let dir = TempDir::new("e2028");
    let cases = [
        (
            "missing_process_error",
            "record CaptureOptions:\n  field alias: Text\n  field argv: List[Text]\n  field cwd: Text\n  field env: List[Text]\n  field timeout_ms: U64\n  field stdin: Bytes\nend record\nrecord ExitStatus:\n  field code: I64\n  field signal: Option[U64]\n  field stdout: Bytes\n  field stderr: Bytes\n  field wall_ms: U64\n  field timed_out: Bool\nend record\nfunction main() returns U64:\n  let opts = CaptureOptions(alias: \"tool\", argv: sico.text.split_lines(\"\"), cwd: \"\", env: sico.text.split_lines(\"\"), timeout_ms: U64.literal(0), stdin: sico.text.encode(\"\"))\n  let _r = sico.process.run(opts)\n  return U64.literal(0)\nend function\n",
        ),
        (
            "reordered_process_error",
            "enum ProcessError:\n  case Io\n  case Denied\n  case NotFound\n  case PinMismatch\n  case InvalidInput\n  case Escape\n  case ResourceLimit\n  case Cancelled\nend enum\nrecord CaptureOptions:\n  field alias: Text\n  field argv: List[Text]\n  field cwd: Text\n  field env: List[Text]\n  field timeout_ms: U64\n  field stdin: Bytes\nend record\nrecord ExitStatus:\n  field code: I64\n  field signal: Option[U64]\n  field stdout: Bytes\n  field stderr: Bytes\n  field wall_ms: U64\n  field timed_out: Bool\nend record\nfunction main() returns U64:\n  let opts = CaptureOptions(alias: \"tool\", argv: sico.text.split_lines(\"\"), cwd: \"\", env: sico.text.split_lines(\"\"), timeout_ms: U64.literal(0), stdin: sico.text.encode(\"\"))\n  let _r = sico.process.run(opts)\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_capture_options",
            "enum ProcessError:\n  case Denied\n  case NotFound\n  case PinMismatch\n  case InvalidInput\n  case Escape\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord CaptureOptions:\n  field argv: List[Text]\n  field alias: Text\n  field cwd: Text\n  field env: List[Text]\n  field timeout_ms: U64\n  field stdin: Bytes\nend record\nrecord ExitStatus:\n  field code: I64\n  field signal: Option[U64]\n  field stdout: Bytes\n  field stderr: Bytes\n  field wall_ms: U64\n  field timed_out: Bool\nend record\nfunction main() returns U64:\n  let opts = CaptureOptions(argv: sico.text.split_lines(\"\"), alias: \"tool\", cwd: \"\", env: sico.text.split_lines(\"\"), timeout_ms: U64.literal(0), stdin: sico.text.encode(\"\"))\n  let _r = sico.process.run(opts)\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_spawn_options",
            "enum ProcessError:\n  case Denied\n  case NotFound\n  case PinMismatch\n  case InvalidInput\n  case Escape\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord SpawnOptions:\n  field argv: List[Text]\n  field alias: Text\n  field cwd: Text\n  field env: List[Text]\n  field timeout_ms: U64\nend record\nrecord ExitStatus:\n  field code: I64\n  field signal: Option[U64]\n  field stdout: Bytes\n  field stderr: Bytes\n  field wall_ms: U64\n  field timed_out: Bool\nend record\nfunction main() returns U64:\n  let opts = SpawnOptions(argv: sico.text.split_lines(\"\"), alias: \"tool\", cwd: \"\", env: sico.text.split_lines(\"\"), timeout_ms: U64.literal(0))\n  let _r = sico.process.spawn(opts, none, none, none)\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_exit_status",
            "enum ProcessError:\n  case Denied\n  case NotFound\n  case PinMismatch\n  case InvalidInput\n  case Escape\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord CaptureOptions:\n  field alias: Text\n  field argv: List[Text]\n  field cwd: Text\n  field env: List[Text]\n  field timeout_ms: U64\n  field stdin: Bytes\nend record\nrecord ExitStatus:\n  field timed_out: Bool\n  field code: I64\n  field signal: Option[U64]\n  field stdout: Bytes\n  field stderr: Bytes\n  field wall_ms: U64\nend record\nfunction main() returns U64:\n  let opts = CaptureOptions(alias: \"tool\", argv: sico.text.split_lines(\"\"), cwd: \"\", env: sico.text.split_lines(\"\"), timeout_ms: U64.literal(0), stdin: sico.text.encode(\"\"))\n  let _r = sico.process.run(opts)\n  return U64.literal(0)\nend function\n",
        ),
    ];

    for (label, source) in cases {
        let (exit, stderr) = check_source(&dir.base, label, source);
        assert_ne!(exit, 0, "{label}: expected failure");
        assert!(
            stderr.contains("E2028"),
            "{label}: expected E2028 diagnostic, got:\n{stderr}"
        );
    }
}
