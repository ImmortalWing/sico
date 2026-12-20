//! Black-box compiled-from-source acceptance tests for `sico:script/fs-dir@1.2.0`
//! (`mkdir_all`, `open_read`, `open_write`, `stat`, `list_entries`, `walk`,
//! `rename`, `remove_file`), hostile escape/authority checks, `> 8 MiB`
//! streaming under bounded memory/RSS, and `E2028` shape checks.

use sico_runner::{CancelToken, FsGrants, RunOutcome, Runner, RunnerLimits, ScriptInput};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};

const BASIC_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-fs-dir-basic.sico");
const STREAM_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-fs-dir-stream.sico");

const HOSTILE_SOURCE: &str = r#"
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

enum EntryKind:
  case File
  case Directory
  case Symlink
end enum

enum DirError:
  case Denied
  case Escape
  case NotFound
  case NotDirectory
  case Exists
  case InvalidInput
  case ResourceLimit
  case Cancelled
  case Io
end enum

record ListOptions:
  field max_entries: U64
end record

record WalkOptions:
  field max_entries: U64
  field max_depth: U64
  field follow_symlinks: Bool
end record

record DirEntry:
  field name: Text
  field kind: EntryKind
end record

record FileInfo:
  field kind: EntryKind
  field size: U64
end record

record WalkEntry:
  field relative_path: Text
  field kind: EntryKind
  field size: U64
end record

function err_text(err: DirError) returns Text:
  match err:
    case DirError.Denied:
      return "denied"
    case DirError.Escape:
      return "escape"
    case DirError.NotFound:
      return "not-found"
    case DirError.NotDirectory:
      return "not-directory"
    case DirError.Exists:
      return "exists"
    case DirError.InvalidInput:
      return "invalid-input"
    case DirError.ResourceLimit:
      return "resource-limit"
    case DirError.Cancelled:
      return "cancelled"
    case DirError.Io:
      return "io"
  end match
end function

function probe_read(path: Text) returns Text:
  match sico.fs_dir.open_read(path):
    case ok(inp):
      let _c = sico.stream.close_input(inp)
      return "ok"
    case error(err):
      return err_text(err)
  end match
end function

function probe_write(path: Text) returns Text:
  match sico.fs_dir.open_write(path):
    case ok(outp):
      let _c = sico.stream.close_output(outp)
      return "ok"
    case error(err):
      return err_text(err)
  end match
end function

function probe_stat(path: Text) returns Text:
  match sico.fs_dir.stat(path):
    case ok(_):
      return "ok"
    case error(err):
      return err_text(err)
  end match
end function

function probe_list(path: Text) returns Text:
  match sico.fs_dir.list_entries(path, ListOptions(max_entries: U64.literal(32))):
    case ok(_):
      return "ok"
    case error(err):
      return err_text(err)
  end match
end function

function probe_walk(path: Text) returns Text:
  match sico.fs_dir.walk(path, WalkOptions(max_entries: U64.literal(32), max_depth: U64.literal(4), follow_symlinks: false)):
    case ok(items):
      let joined = ""
      for item in items:
        set joined = sico.text.concat(joined, sico.text.concat(";", item.relative_path))
      end for
      return sico.text.concat("ok", joined)
    case error(err):
      return err_text(err)
  end match
end function

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let mode = ""
  match sico.list.get(input.arguments, U64.literal(0)):
    case ok(m):
      set mode = m
    case error(_):
      set mode = "escape"
  end match

  let out = ""
  if sico.text.compare(mode, "denied") == I64.literal(0):
    set out = sico.text.concat("stat=", probe_stat("."))
    set out = sico.text.concat(out, sico.text.concat("|read=", probe_read("a.txt")))
    set out = sico.text.concat(out, sico.text.concat("|write=", probe_write("b.txt")))
    set out = sico.text.concat(out, sico.text.concat("|list=", probe_list(".")))
    set out = sico.text.concat(out, sico.text.concat("|walk=", probe_walk(".")))
    match sico.fs_dir.mkdir_all("d"):
      case ok(_):
        set out = sico.text.concat(out, "|mkdir=ok")
      case error(err):
        set out = sico.text.concat(out, sico.text.concat("|mkdir=", err_text(err)))
    end match
  else:
    set out = sico.text.concat("colon_read=", probe_read("C:foo.txt"))
    set out = sico.text.concat(out, sico.text.concat("|colon_stat=", probe_stat("C:/Windows/win.ini")))
    set out = sico.text.concat(out, sico.text.concat("|dotdot_write=", probe_write("sub/../../outside.txt")))
    set out = sico.text.concat(out, sico.text.concat("|backslash_stat=", probe_stat("sub\\file.txt")))
    set out = sico.text.concat(out, sico.text.concat("|junc_stat=", probe_stat("junc/secret.txt")))
    set out = sico.text.concat(out, sico.text.concat("|junc_read=", probe_read("junc/secret.txt")))
    set out = sico.text.concat(out, sico.text.concat("|junc_write=", probe_write("junc/pwn.txt")))
    set out = sico.text.concat(out, sico.text.concat("|junc_list=", probe_list("junc")))
    set out = sico.text.concat(out, sico.text.concat("|junc_walk=", probe_walk("junc")))
    set out = sico.text.concat(out, sico.text.concat("|root_walk=", probe_walk(".")))
  end if
  return ok(ScriptOutput(stdout: sico.text.encode(out), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#;

struct TempFixture {
    base: PathBuf,
    root: PathBuf,
    outside: PathBuf,
}

impl TempFixture {
    fn new(label: &str) -> Self {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "sico-fs-dir-source-{label}-{}-{}",
            std::process::id(),
            CALL.fetch_add(1, Ordering::Relaxed)
        ));
        let root = base.join("root");
        let outside = base.join("outside");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&root).expect("create root");
        std::fs::create_dir_all(&outside).expect("create outside");
        Self {
            base,
            root,
            outside,
        }
    }
}

impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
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

#[cfg(windows)]
fn make_junction(target: &Path, link: &Path) -> bool {
    std::process::Command::new("cmd")
        .stdin(Stdio::null())
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn make_junction(target: &Path, link: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[cfg(windows)]
fn current_rss_bytes() -> u64 {
    let output = std::process::Command::new("powershell")
        .stdin(Stdio::null())
        .args([
            "-NoProfile",
            "-Command",
            &format!("(Get-Process -Id {}).WorkingSet64", std::process::id()),
        ])
        .output()
        .expect("query WorkingSet64");
    assert!(output.status.success(), "Get-Process failed");
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u64>()
        .expect("parse WorkingSet64")
}

#[cfg(not(windows))]
fn current_rss_bytes() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("read /proc/self/status");
    let kb: u64 = status
        .lines()
        .find(|line| line.starts_with("VmRSS:"))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .expect("parse VmRSS");
    kb * 1024
}

#[test]
fn fs_dir_positive_tree_ops_max_entries_limit_and_max_depth() {
    let fixture = TempFixture::new("basic");
    let component_path = compile_source(&fixture.base, "fs_dir_basic", BASIC_SOURCE);

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--fs-read-root")
        .arg(&fixture.root)
        .arg("--fs-write-root")
        .arg(&fixture.root)
        .arg(&component_path)
        .output()
        .expect("spawn sico-runner");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "mkdir:ok",
        "write1:ok",
        "rename:ok",
        "remove:ok",
        "stat:file:11",
        "list:deep:directory",
        "list:new.txt:file",
        "limit:resource-limit",
        "depth1:sub:directory",
        "walk:sub/deep/hello.txt:file:11",
        "escape_dotdot:escape",
        "escape_backslash:escape",
        "empty_path:invalid-input",
        "missing:not-found",
    ] {
        assert!(
            stdout.contains(expected),
            "missing `{expected}` in stdout:\n{stdout}"
        );
    }
    assert!(
        !stdout.contains("depth1:sub/deep/hello.txt"),
        "max_depth=1 must stop before depth-2 files:\n{stdout}"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("sub/new.txt")).expect("read renamed"),
        "old"
    );
    assert!(!fixture.root.join("sub/old.txt").exists());
    assert!(!fixture.root.join("sub/rm.txt").exists());
}

#[test]
fn fs_dir_hostile_empty_grant_escape_and_junction_are_refused() {
    let fixture = TempFixture::new("hostile");
    let component_path = compile_source(&fixture.base, "fs_dir_hostile", HOSTILE_SOURCE);
    std::fs::write(fixture.root.join("a.txt"), b"inside").expect("write inside");
    std::fs::write(fixture.outside.join("secret.txt"), b"outside-secret").expect("write outside");

    // 1. Empty grants -> all operations return `denied`.
    let denied = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg(&component_path)
        .args(["--", "denied"])
        .output()
        .expect("spawn denied run");
    assert_eq!(
        denied.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&denied.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&denied.stdout),
        "stat=denied|read=denied|write=denied|list=denied|walk=denied|mkdir=denied"
    );
    assert!(!fixture.root.join("b.txt").exists());
    assert!(!fixture.root.join("d").exists());

    // 2. Hostile path syntax + Windows directory junction (`mklink /J`) escape.
    let junction_path = fixture.root.join("junc");
    let has_junction = make_junction(&fixture.outside, &junction_path);
    assert!(
        has_junction,
        "mklink /J directory junction creation must succeed on Windows"
    );

    let escape = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--fs-read-root")
        .arg(&fixture.root)
        .arg("--fs-write-root")
        .arg(&fixture.root)
        .arg(&component_path)
        .args(["--", "escape"])
        .output()
        .expect("spawn escape run");
    assert_eq!(
        escape.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&escape.stderr)
    );
    let out = String::from_utf8_lossy(&escape.stdout);
    for expected in [
        "colon_read=escape",
        "colon_stat=escape",
        "dotdot_write=escape",
        "backslash_stat=escape",
        "junc_stat=escape",
        "junc_read=escape",
        "junc_write=escape",
        "junc_list=escape",
        "junc_walk=escape",
    ] {
        assert!(out.contains(expected), "expected `{expected}`, got:\n{out}");
    }
    assert!(
        !out.contains("secret.txt"),
        "walk must never traverse into junction target outside root:\n{out}"
    );
    assert!(!fixture.outside.join("pwn.txt").exists());
}

#[test]
fn fs_dir_streams_nine_mib_byte_identical_under_bounded_memory_and_rss() {
    let fixture = TempFixture::new("stream-9mib");
    let component_path = compile_source(&fixture.base, "fs_dir_stream", STREAM_SOURCE);
    let component_bytes = std::fs::read(&component_path).expect("read stream component");

    const NINE_MIB_PLUS: usize = 9 * 1024 * 1024 + 321;
    let payload: Vec<u8> = (0..NINE_MIB_PLUS)
        .map(|i| u8::try_from((i.wrapping_mul(37).wrapping_add(13)) & 0xff).unwrap())
        .collect();
    let src_path = fixture.root.join("big_src.bin");
    let dst_path = fixture.root.join("big_dst.bin");
    std::fs::write(&src_path, &payload).expect("write 9 MiB source");

    let canon_root = fixture.root.canonicalize().expect("canonical root");
    let grants = FsGrants {
        read_roots: vec![canon_root.clone()],
        write_roots: vec![canon_root],
    };
    let limits = RunnerLimits {
        // Strictly below 9 MiB to prove guest memory does not buffer the file.
        memory_bytes: 8 * 1024 * 1024,
        ..RunnerLimits::default()
    };

    let rss_before = current_rss_bytes();
    let runner = Runner::new().expect("runner builds");
    let outcome = runner
        .run_program(
            &component_bytes,
            &ScriptInput {
                arguments: vec!["big_src.bin".to_owned(), "big_dst.bin".to_owned()],
                stdin: Vec::new(),
            },
            &limits,
            &CancelToken::new(),
            &grants,
        )
        .expect("stream run completes");
    let rss_after = current_rss_bytes();

    match outcome {
        RunOutcome::Output(out) => {
            assert_eq!(
                out.exit_code,
                0,
                "stderr: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                format!("pumped:{NINE_MIB_PLUS}")
            );
        }
        other => panic!("expected RunOutcome::Output, got {other:?}"),
    }

    let copied = std::fs::read(&dst_path).expect("read streamed dst");
    assert_eq!(copied.len(), payload.len());
    assert_eq!(
        copied, payload,
        "streamed > 8 MiB file must be byte-identical"
    );
    assert!(
        rss_after <= rss_before + 64 * 1024 * 1024,
        "RSS grew disproportionately during 9 MiB stream: {rss_before} -> {rss_after}"
    );
}

#[test]
fn fs_dir_malformed_declarations_fail_with_e2028() {
    let fixture = TempFixture::new("e2028");
    let cases = [
        (
            "missing_dir_error",
            "function main() returns U64:\n  let _r = sico.fs_dir.remove_file(\"a\")\n  return U64.literal(0)\nend function\n",
        ),
        (
            "reordered_entry_kind",
            "enum EntryKind:\n  case Directory\n  case File\n  case Symlink\nend enum\nenum DirError:\n  case Denied\n  case Escape\n  case NotFound\n  case NotDirectory\n  case Exists\n  case InvalidInput\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord FileInfo:\n  field kind: EntryKind\n  field size: U64\nend record\nfunction main() returns U64:\n  let _s = sico.fs_dir.stat(\"a\")\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_list_options",
            "enum EntryKind:\n  case File\n  case Directory\n  case Symlink\nend enum\nenum DirError:\n  case Denied\n  case Escape\n  case NotFound\n  case NotDirectory\n  case Exists\n  case InvalidInput\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord ListOptions:\n  field limit: U64\nend record\nrecord DirEntry:\n  field name: Text\n  field kind: EntryKind\nend record\nfunction main() returns U64:\n  let _l = sico.fs_dir.list_entries(\".\", ListOptions(limit: U64.literal(5)))\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_walk_options",
            "enum EntryKind:\n  case File\n  case Directory\n  case Symlink\nend enum\nenum DirError:\n  case Denied\n  case Escape\n  case NotFound\n  case NotDirectory\n  case Exists\n  case InvalidInput\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord WalkOptions:\n  field max_depth: U64\n  field max_entries: U64\n  field follow_symlinks: Bool\nend record\nrecord WalkEntry:\n  field relative_path: Text\n  field kind: EntryKind\n  field size: U64\nend record\nfunction main() returns U64:\n  let _w = sico.fs_dir.walk(\".\", WalkOptions(max_depth: U64.literal(1), max_entries: U64.literal(5), follow_symlinks: false))\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_dir_entry",
            "enum EntryKind:\n  case File\n  case Directory\n  case Symlink\nend enum\nenum DirError:\n  case Denied\n  case Escape\n  case NotFound\n  case NotDirectory\n  case Exists\n  case InvalidInput\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord ListOptions:\n  field max_entries: U64\nend record\nrecord DirEntry:\n  field kind: EntryKind\n  field name: Text\nend record\nfunction main() returns U64:\n  let _l = sico.fs_dir.list_entries(\".\", ListOptions(max_entries: U64.literal(5)))\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_file_info",
            "enum EntryKind:\n  case File\n  case Directory\n  case Symlink\nend enum\nenum DirError:\n  case Denied\n  case Escape\n  case NotFound\n  case NotDirectory\n  case Exists\n  case InvalidInput\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord FileInfo:\n  field size: U64\n  field kind: EntryKind\nend record\nfunction main() returns U64:\n  let _s = sico.fs_dir.stat(\"a\")\n  return U64.literal(0)\nend function\n",
        ),
        (
            "swapped_walk_entry",
            "enum EntryKind:\n  case File\n  case Directory\n  case Symlink\nend enum\nenum DirError:\n  case Denied\n  case Escape\n  case NotFound\n  case NotDirectory\n  case Exists\n  case InvalidInput\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord WalkOptions:\n  field max_entries: U64\n  field max_depth: U64\n  field follow_symlinks: Bool\nend record\nrecord WalkEntry:\n  field size: U64\n  field relative_path: Text\n  field kind: EntryKind\nend record\nfunction main() returns U64:\n  let _w = sico.fs_dir.walk(\".\", WalkOptions(max_entries: U64.literal(5), max_depth: U64.literal(1), follow_symlinks: false))\n  return U64.literal(0)\nend function\n",
        ),
    ];

    for (label, source) in cases {
        let (exit, stderr) = check_source(&fixture.base, label, source);
        assert_ne!(exit, 0, "{label}: expected E2028 failure");
        assert!(
            stderr.contains("E2028"),
            "{label}: expected E2028 diagnostic, got:\n{stderr}"
        );
    }
}
