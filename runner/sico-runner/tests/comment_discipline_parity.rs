//! M27 H4 slice 1: 100% verdict-parity test between the Python reference
//! scanner `tools/validate-selfhost-comment-discipline.py` and the pure-Sico
//! port `tests/end-to-end/m27-comment-discipline.sico` (STEP-0746).
//!
//! Both implementations scan the SAME tree (the real repository files and an
//! injected-violation mutation corpus) and their verdicts -- exit code,
//! stdout, and the normalised stderr problem lines -- are compared. The Python
//! scanner derives its ROOT from its own file location, so for the mutation
//! corpus the `.py` is copied into a temp `tools/` directory and a temp
//! `selfhost/` tree is mutated; the Sico port is pointed at the same temp
//! root via its explicit root argument and the runner's `--fs-read-root`.
//!
//! The corpus is LF-only by construction (asserted below) and carries no
//! whitespace at line edges, which keeps the port's two documented divergences
//! (lone-CR line endings and Unicode-whitespace line-edge trim; see the .sico
//! header and the STEP-0746 evidence) out of scope. CRLF is NOT a divergence:
//! the reference reads with universal newlines, so `\r\n` never reaches the
//! raw-line comparison. If no Python interpreter is available the test skips:
//! Python is the parity oracle, and a host without it cannot prove parity.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const PORT_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-comment-discipline.sico");

/// Fuel budget for the port runs. The port is O(n) but does a full-byte
/// `utf8_decode` + `split_lines` pass plus per-line `trim` over each file, so
/// the default `RunnerLimits::default().fuel` (10_000_000) is exhausted by the
/// 1.6 MiB `selfhost/parser.sico`. This is a legitimate explicit bounded
/// resource choice for a byte scanner over a fixed tree (the same pattern as
/// `fs_dir_source.rs`'s custom `RunnerLimits`); see the STEP-0746 evidence doc
/// for the measured need and the headroom rationale.
const PORT_FUEL: u64 = 2_000_000_000;

// --- corpus fixtures (LF-only, byte-exact) ---

const CLEAN_PARSER: &[u8] =
    b"function top():\n  return 1\nend function\n\n// A helper that stays between functions.\nfunction second():\n  return 2\nend function\n";

const CLEAN_CODEGEN: &[u8] = b"// A note carrying a scanned word is safe here: this file is lowered one\n// function at a time, so only body comments reach the statement scanner.\nfunction cg_one():\n  return 3\nend function\n";

const INSIDE_BODY_PARSER: &[u8] =
    b"// top-level note\nfunction top():\n  // a body comment\n  return 1\nend function\n";

const INSIDE_BODY_CODEGEN: &[u8] =
    b"// top-level note\nfunction cg():\n  // a body comment\n  return 1\nend function\n";

const WORD_PARSER: &[u8] =
    b"// the return value of the helper\nfunction top():\n  return 1\nend function\n";

const WORD_CODEGEN_OUTSIDE: &[u8] =
    b"// the return value of the helper\nfunction cg():\n  return 1\nend function\n";

const WORD_TWICE_PARSER: &[u8] = b"// if if the arm\nfunction top():\n  return 1\nend function\n";

const NON_UTF8_PARSER: &[u8] = b"// \xff\xfe bad\nfunction top():\n  return 1\nend function\n";

const PARSER_PATH: &str = "selfhost/parser.sico";
const CODEGEN_PATH: &str = "selfhost/codegen.sico";

/// Strip everything before the `selfhost` directory component and normalise
/// separators, so the absolute-path prefix differs between implementations but
/// the normalised problem lines are identical.
fn normalise_line(line: &str) -> String {
    match line.find("selfhost") {
        Some(start) => line[start..].replace('\\', "/"),
        None => line.replace('\\', "/"),
    }
}

fn normalise(text: &str) -> Vec<String> {
    text.lines().map(normalise_line).collect()
}

fn python_prefix() -> Option<Vec<&'static str>> {
    for candidate in [vec!["python3"], vec!["python"], vec!["py", "-3"]] {
        let ok = Command::new(candidate[0])
            .args(&candidate[1..])
            .arg("-c")
            .arg("import sys")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if ok {
            return Some(candidate);
        }
    }
    None
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root")
}

/// Compile the Sico port once with the in-process CLI (script-v0 profile).
fn compile_port(dir: &Path) -> PathBuf {
    let source_path = dir.join("m27-comment-discipline.sico");
    let component_path = dir.join("m27-comment-discipline.component.wasm");
    std::fs::write(&source_path, PORT_SOURCE).expect("write port source");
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
        &mut Cursor::new(Vec::<u8>::new()),
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(
        exit,
        0,
        "port build failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    component_path
}

/// Run the compiled Sico port over `root` (granted read root == the scanned
/// tree; the port reads `./selfhost/*` via its default `.` root argument).
fn run_port(component: &Path, root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--fs-read-root")
        .arg(root)
        .arg("--fuel")
        .arg(PORT_FUEL.to_string())
        .arg(component)
        .arg("--")
        .arg(".")
        .output()
        .expect("spawn sico-runner")
}

/// Run the Python reference scanner at `scanner_path` (its ROOT is derived
/// from the script location, so for a mutation corpus the `.py` sits in a
/// temp `tools/` directory and its ROOT is the temp root).
fn run_python(scanner_path: &Path) -> Output {
    let prefix = python_prefix().expect("a working Python interpreter");
    let mut command = Command::new(prefix[0]);
    command
        .args(&prefix[1..])
        .stdin(Stdio::null())
        .arg(scanner_path);
    command.output().expect("spawn python scanner")
}

struct TempFixture {
    base: PathBuf,
}

impl TempFixture {
    fn new(label: &str) -> Self {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "sico-h4-comment-{label}-{}-{}",
            std::process::id(),
            CALL.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create fixture base");
        Self { base }
    }
}

impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Write a corpus tree: `tools/validate-selfhost-comment-discipline.py` plus
/// the given `selfhost` files (relative path -> bytes). Asserts LF-only.
fn write_corpus(fixture: &TempFixture, scanner_source: &[u8], files: &[(&str, &[u8])]) -> PathBuf {
    let tools = fixture.base.join("tools");
    std::fs::create_dir_all(&tools).expect("create tools");
    let selfhost = fixture.base.join("selfhost");
    std::fs::create_dir_all(&selfhost).expect("create selfhost");
    let scanner_path = tools.join("validate-selfhost-comment-discipline.py");
    std::fs::write(&scanner_path, scanner_source).expect("write scanner copy");
    for (relative, bytes) in files {
        assert!(
            !bytes.contains(&b'\r'),
            "corpus file must be LF-only: {relative}"
        );
        let path = fixture.base.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).expect("create parent");
        std::fs::write(&path, bytes).expect("write corpus file");
    }
    scanner_path
}

fn exit_code(output: &Output) -> i64 {
    output.status.code().expect("process exited with a code") as i64
}

/// Verdict comparison (exit + stdout + stderr) at LINE level: the exit code
/// must match exactly, and each stream must carry the same lines after the
/// path-prefix normalisation. `str::lines()` also normalises the trailing line
/// ending (the reference `print` writes a Windows text-mode `\r\n`, this port
/// emits `\n`), and drops a stream's final newline, so the comparison is
/// content-identical per line rather than a raw byte comparison. Only used for
/// cases where the Python behaviour is well-defined (not the non-UTF8 case).
fn assert_verdict_parity(python: &Output, port: &Output, case: &str) {
    assert_eq!(
        exit_code(python),
        exit_code(port),
        "{case}: exit code parity"
    );
    assert_eq!(
        normalise(&String::from_utf8_lossy(&python.stdout)),
        normalise(&String::from_utf8_lossy(&port.stdout)),
        "{case}: stdout parity"
    );
    assert_eq!(
        normalise(&String::from_utf8_lossy(&python.stderr)),
        normalise(&String::from_utf8_lossy(&port.stderr)),
        "{case}: stderr parity"
    );
}

#[test]
fn comment_discipline_parity_real_repo_files() {
    let Some(python) = python_prefix() else {
        eprintln!("SKIP: no Python interpreter available to act as the parity oracle");
        return;
    };
    let _ = python;
    let repo = repo_root();
    let fixture = TempFixture::new("compile");
    let component = compile_port(&fixture.base);

    let scanner = repo.join("tools/validate-selfhost-comment-discipline.py");
    let python_out = run_python(&scanner);
    let port_out = run_port(&component, &repo);

    // The expected verdict is derived from the oracle (not hard-coded): parity
    // holds whether the real repository is RED or GREEN. On 2026-12-21 it is
    // RED with 68 `parser.sico` problem lines (STEP-0508 violations remain), so
    // the parity corpus is meaningful; that is a coverage note, not an assert.
    assert_verdict_parity(&python_out, &port_out, "real-repo");
}

#[test]
fn comment_discipline_parity_mutation_corpus() {
    let Some(python) = python_prefix() else {
        eprintln!("SKIP: no Python interpreter available to act as the parity oracle");
        return;
    };
    let _ = python;

    // The scanner source is the byte-exact reference implementation (read
    // from the repository; it must stay untouched by this mission).
    let scanner_source =
        std::fs::read(repo_root().join("tools/validate-selfhost-comment-discipline.py"))
            .expect("read reference scanner");

    // Compiled once and reused: the corpus fixtures are per-case below.
    let compile_fixture = TempFixture::new("mutation-compile");
    let component = compile_port(&compile_fixture.base);

    type MutationCase<'a> = (&'a str, &'a [(&'a str, &'a [u8])], i64);
    let cases: &[MutationCase<'_>] = &[
        // Positive corpus: a clean tree is GREEN on both.
        (
            "clean",
            &[(PARSER_PATH, CLEAN_PARSER), (CODEGEN_PATH, CLEAN_CODEGEN)],
            0,
        ),
        // Per-rule violations. The body rule applies to both files.
        (
            "inside-body-parser",
            &[
                (PARSER_PATH, INSIDE_BODY_PARSER),
                (CODEGEN_PATH, CLEAN_CODEGEN),
            ],
            1,
        ),
        (
            "inside-body-codegen",
            &[
                (PARSER_PATH, CLEAN_PARSER),
                (CODEGEN_PATH, INSIDE_BODY_CODEGEN),
            ],
            1,
        ),
        // The word rule applies to parser.sico (whole module).
        (
            "word-parser",
            &[(PARSER_PATH, WORD_PARSER), (CODEGEN_PATH, CLEAN_CODEGEN)],
            1,
        ),
        // The word rule does NOT apply to codegen.sico outside bodies.
        (
            "word-codegen-outside",
            &[
                (PARSER_PATH, CLEAN_PARSER),
                (CODEGEN_PATH, WORD_CODEGEN_OUTSIDE),
            ],
            0,
        ),
        // One comment line with two forbidden tokens -> two problem lines.
        (
            "word-parser-twice",
            &[
                (PARSER_PATH, WORD_TWICE_PARSER),
                (CODEGEN_PATH, CLEAN_CODEGEN),
            ],
            1,
        ),
        // Missing file -> "selfhost/parser.sico: missing".
        ("missing-parser", &[(CODEGEN_PATH, CLEAN_CODEGEN)], 1),
    ];

    for (name, files, expected_exit) in cases {
        // A FRESH tree per case. A shared fixture would let an earlier case's
        // bytes survive into the next one, so `missing-parser` (which writes
        // only `codegen.sico`) would scan the preceding case's `parser.sico`
        // instead of hitting `DirError.NotFound`; that path is never exercised.
        let fixture = TempFixture::new(&format!("mutation-{name}"));
        let scanner_path = write_corpus(&fixture, &scanner_source, files);
        let python_out = run_python(&scanner_path);
        let port_out = run_port(&component, &fixture.base);

        // Assert the oracle verdict itself so the corpus is meaningful.
        assert_eq!(
            exit_code(&python_out),
            *expected_exit,
            "{name}: Python oracle exit code (corpus must trigger the rule)"
        );
        assert_verdict_parity(&python_out, &port_out, name);
    }

    // Non-UTF8 source: Python raises UnicodeDecodeError (uncaught, exit 1);
    // the port fails closed with the same RED verdict. Verdict-level parity.
    // Fresh fixture so this case is not contaminated by an earlier case.
    let fixture = TempFixture::new("mutation-nonutf8");
    let scanner_path = write_corpus(
        &fixture,
        &scanner_source,
        &[
            (PARSER_PATH, NON_UTF8_PARSER),
            (CODEGEN_PATH, CLEAN_CODEGEN),
        ],
    );
    let python_out = run_python(&scanner_path);
    let port_out = run_port(&component, &fixture.base);
    assert_eq!(exit_code(&python_out), 1, "non-utf8: Python exit 1");
    assert_eq!(exit_code(&port_out), 1, "non-utf8: port exit 1");
    assert!(
        python_out.stdout.is_empty() && port_out.stdout.is_empty(),
        "non-utf8: both stdout empty (no GREEN verdict)"
    );
    assert!(
        !String::from_utf8_lossy(&port_out.stderr).is_empty(),
        "non-utf8: port fails closed with a RED diagnostic"
    );

    // Unreadable path: `parser.sico` is a DIRECTORY, not a file. Python's
    // `path.exists()` is true, then `read_text` raises an uncaught
    // PermissionError/IsADirectoryError; the port's `fs_dir.stat` succeeds and
    // `sico.fs.read` refuses with a typed `read refused: io:`. Both exit 1 with
    // empty stdout — verdict-level parity, the same shape as the non-UTF8 case.
    // The stderr TEXT differs by platform and is not asserted.
    let fixture = TempFixture::new("mutation-unreadable");
    std::fs::create_dir_all(fixture.base.join("tools")).expect("create tools");
    std::fs::create_dir_all(fixture.base.join(PARSER_PATH))
        .expect("create parser.sico as a directory");
    std::fs::write(fixture.base.join(CODEGEN_PATH), CLEAN_CODEGEN).expect("write codegen.sico");
    let scanner_path = fixture
        .base
        .join("tools/validate-selfhost-comment-discipline.py");
    std::fs::write(&scanner_path, &scanner_source).expect("write scanner copy");
    let python_out = run_python(&scanner_path);
    let port_out = run_port(&component, &fixture.base);
    assert_eq!(exit_code(&python_out), 1, "unreadable: Python exit 1");
    assert_eq!(exit_code(&port_out), 1, "unreadable: port exit 1");
    assert!(
        python_out.stdout.is_empty() && port_out.stdout.is_empty(),
        "unreadable: both stdout empty (no GREEN verdict)"
    );
    assert!(
        !String::from_utf8_lossy(&port_out.stderr).is_empty(),
        "unreadable: port fails closed with a RED diagnostic"
    );
}

#[test]
fn comment_discipline_explicit_root_argument_is_honoured() {
    // This test also runs the Python oracle (the GREEN baseline for the clean
    // tree), so it skips like the other two instead of panicking on a host
    // without Python.
    let Some(python) = python_prefix() else {
        eprintln!("SKIP: no Python interpreter available to act as the parity oracle");
        return;
    };
    let _ = python;

    let fixture = TempFixture::new("explicit-root");
    let component = compile_port(&fixture.base);
    let scanner_source =
        std::fs::read(repo_root().join("tools/validate-selfhost-comment-discipline.py"))
            .expect("read reference scanner");
    let scanner_path = write_corpus(
        &fixture,
        &scanner_source,
        &[(PARSER_PATH, CLEAN_PARSER), (CODEGEN_PATH, CLEAN_CODEGEN)],
    );
    let python_out = run_python(&scanner_path);
    assert_eq!(exit_code(&python_out), 0, "clean tree is GREEN");

    // The port's root argument is a RELATIVE path below the granted read root
    // (RFC-0060 fs-dir is a `/`-relative grammar; it refuses a Windows drive
    // prefix or backslash as `escape`). The tree scope is the grant, so `.`
    // addresses the granted root. A "." argument must scan the granted tree.
    let port_dot = Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--fs-read-root")
        .arg(&fixture.base)
        .arg("--fuel")
        .arg(PORT_FUEL.to_string())
        .arg(&component)
        .arg("--")
        .arg(".")
        .output()
        .expect("spawn sico-runner with explicit '.' root");
    assert_eq!(exit_code(&port_dot), 0, "explicit '.': GREEN");
    // The GREEN line is newline-terminated, as the reference `print` emits it
    // on an LF host.
    assert_eq!(
        String::from_utf8_lossy(&port_dot.stdout),
        "SELFHOST_COMMENT_DISCIPLINE_GREEN files=2\n"
    );
    assert!(port_dot.stderr.is_empty());

    // A different relative root argument redirects the scan: `alt` does not
    // exist below the grant, so both files are `missing` (RED). If the port
    // hardcoded `.`, this would be GREEN — the argument is honoured, not
    // ignored. The missing line carries the relative path, matching Python.
    let port_alt = Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--fs-read-root")
        .arg(&fixture.base)
        .arg("--fuel")
        .arg(PORT_FUEL.to_string())
        .arg(&component)
        .arg("--")
        .arg("alt")
        .output()
        .expect("spawn sico-runner with a redirecting root argument");
    assert_eq!(exit_code(&port_alt), 1, "non-existent root argument: RED");
    // `normalise_line` strips everything before the `selfhost` component, so
    // the Python-shaped two-space problem indent does not appear here.
    assert_eq!(
        normalise(&String::from_utf8_lossy(&port_alt.stderr)),
        vec![
            "SELFHOST_COMMENT_DISCIPLINE_RED".to_string(),
            "selfhost/parser.sico: missing".to_string(),
            "selfhost/codegen.sico: missing".to_string(),
        ],
        "a redirecting root argument must produce the missing verdicts"
    );
}
