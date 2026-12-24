//! M27 H4: verdict-parity tests between the PowerShell reference validators
//! `tools/validate-v1-version-single-source.ps1` and `fixtures/validate-step-0124.ps1`
//! and their pure-Sico ports `tests/end-to-end/m27-v1-version-single-source.sico`
//! and `tests/end-to-end/m27-step-0124-contract.sico` (STEP-0748).
//!
//! Version checks scan the real tree. The legacy planning parser and its Sico
//! port use a small isolated fixture. Verdicts — exit code and stdout lines —
//! are compared. Each PowerShell validator derives its root from its own file
//! location (parent of its `tools/` directory), so for a mutation corpus the
//! `.ps1` is copied into a temp `tools/` directory and the temp tree is
//! mutated; the Sico port is pointed at the same temp root via its explicit
//! root argument and the runner's `--fs-read-root`.
//!
//! The reference writes a Windows text-mode `\r\n` to stdout; the port emits
//! `\n`. `str::lines()` normalises the trailing line ending, so stdout parity
//! is content-identical per line.
//!
//! On failure the two references differ:
//!   * `validate-step-0124.ps1` uses an uncaught `throw`, so PowerShell writes a
//!     multi-line error record to stderr while the port writes a single
//!     `STEP_0124_FAIL: <msg>` line. The record formats differ, so step FAIL
//!     cases assert only that the throw message text is present in BOTH streams.
//!   * `validate-v1-version-single-source.ps1` wraps every assertion in
//!     `try/catch` and writes a single `V1_VERSION_SINGLE_SOURCE_FAIL: <msg>`
//!     line (byte-identical to the port's, modulo the `\r\n`/`\n` line ending),
//!     so v1 FAIL cases assert stderr at FULL-LINE parity.
//!
//! Non-UTF-8 input is an INTENTIONAL fail-closed divergence (the reference
//! decodes with U+FFFD replacement and passes, the port fails closed) and is
//! asserted by a dedicated fixture, not a parity case.
//!
//! If no PowerShell is available the tests skip: PowerShell is the parity
//! oracle, and a host without it cannot prove parity.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const V1_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-v1-version-single-source.sico");
const STEP_SOURCE: &str = include_str!("../../../tests/end-to-end/m27-step-0124-contract.sico");

/// Fuel budgets for the port runs. The v1 port is a small fixed-tree scanner
/// (measured need ≈5e7 for the real-repo pass; 5e8 gives 10× headroom); the
/// step-0124 port does a `contains_ci` / `contains_ws_plus` byte scan of every
/// plan, ROADMAP and route text (plus ten `.Replace`-equivalent self-test
/// mutations over the ROADMAP and route files), so the default
/// `RunnerLimits::default().fuel` (10_000_000) is exhausted by orders of
/// magnitude. The budgets are explicit bounded resources for a fixed tree (the
/// same pattern as `comment_discipline_parity.rs`); measured need is ≈2.3e9
/// for the step-0124 real-repo pass and ≈4.5e9 with `--self-test`, so 8e9
/// gives headroom.
const V1_FUEL: u64 = 500_000_000;
const STEP_FUEL: u64 = 8_000_000_000;

/// Files the v1 validator reads, in addition to its own `.ps1` in `tools/`.
const V1_FILES: &[&str] = &[
    "Cargo.toml",
    "crates/sico-cli/src/lib.rs",
    "docs/user-guide/README.md",
    "docs/user-guide/INSTALLATION.md",
    "tools/install-windows.ps1",
];

/// Files the step-0124 validator reads, in addition to its own `.ps1` in `tools/`.
const STEP_PLANS: &[&str] = &[
    "docs/plans/M14-application-ready-language.md",
    "docs/plans/M15-web-ui-platform.md",
    "docs/plans/M16-native-automation-host.md",
    "docs/plans/M17-vision-ml-ecosystem.md",
    "docs/plans/M18-ai-application-pilots.md",
    "docs/plans/M19-production-engineering.md",
    "docs/plans/M20-platform-breadth-language-v1.md",
    "docs/plans/M21-developer-experience-and-stdlib.md",
    "docs/plans/M22-compiler-self-host.md",
    "docs/plans/M23-language-v1-batch-3.md",
    "docs/plans/M24-vision-closure-gui-application-pilot.md",
    "docs/plans/M25-release-v1-completion.md",
    "docs/plans/M26-pdf-document-processing.md",
    "docs/plans/M27-harness-ai-script-orchestration.md",
    "docs/plans/M28-native-ui-interaction-motion-controls.md",
];

const STEP_FILES: &[&str] = &[
    "docs/plans/README.md",
    "docs/plans/strategy-review-replan-v1.md",
    "docs/README.md",
    "docs/ROADMAP.md",
    "docs/adr/ADR-0015-compiler-bootstrap-closure-v0.md",
    "docs/adr/ADR-0017-selfhost-data-model-architecture-v0.md",
    "DIRECTION.md",
    "DEVELOPMENT.md",
    "AGENT_GOAL.md",
];

fn powershell_prefix() -> Option<Vec<&'static str>> {
    for candidate in [vec!["powershell.exe"], vec!["pwsh"]] {
        let ok = Command::new(candidate[0])
            .arg("-NoProfile")
            .arg("-Command")
            .arg("exit 0")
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
    let resolved = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root");
    // Rust's `canonicalize` on Windows yields a `\\?\` verbatim prefix, which
    // .NET (PowerShell's `ReadAllText`) rejects as an illegal path character.
    // Strip it so both the PowerShell oracle and the runner see an ordinary
    // drive path.
    let text = resolved.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    PathBuf::from(text)
}

/// Compile one Sico port once with the in-process CLI (script-v0 profile).
fn compile_port(dir: &Path, source: &str, name: &str) -> PathBuf {
    let source_path = dir.join(format!("{name}.sico"));
    let component_path = dir.join(format!("{name}.component.wasm"));
    std::fs::write(&source_path, source).expect("write port source");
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
        "port build failed ({name}):\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    component_path
}

/// Run the compiled Sico port over `root` (granted read root == the scanned
/// tree). `port_args` are the port's own arguments after `--` (`.`, or
/// `--self-test`).
fn run_port(component: &Path, root: &Path, port_args: &[&str], fuel: u64) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .stdin(Stdio::null())
        .arg("--fs-read-root")
        .arg(root)
        .arg("--fuel")
        .arg(fuel.to_string())
        .arg(component)
        .arg("--")
        .args(port_args)
        .output()
        .expect("spawn sico-runner")
}

/// Run the PowerShell reference validator at `scanner_path` (its root is
/// derived from its own location, so for a mutation corpus the `.ps1` sits in
/// a temp `tools/` directory and its root is the temp root). `extra` carries
/// optional `-SelfTest`.
fn run_ps(scanner_path: &Path, self_test: bool) -> Output {
    let prefix = powershell_prefix().expect("a working PowerShell");
    let mut command = Command::new(prefix[0]);
    command
        .args(&prefix[1..])
        .stdin(Stdio::null())
        .arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(scanner_path);
    if self_test {
        command.arg("-SelfTest");
    }
    command.output().expect("spawn powershell validator")
}

struct TempFixture {
    base: PathBuf,
}

impl TempFixture {
    fn new(label: &str) -> Self {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "sico-h4-doc-contract-{label}-{}-{}",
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

/// Copy the repo-relative `files` into `dst` (creating parents), then apply
/// one literal mutation `(target, before, after)` to a copied file.
fn copy_and_mutate(fixture: &TempFixture, files: &[&str], mutation: Option<(&str, &str, &str)>) {
    // Keep the historical validation workload self-contained in source archives.
    let planning: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("fixtures/planning-inputs.json")).unwrap();
    for relative in files {
        let src = repo_root().join(relative);
        let dst = fixture.base.join(relative);
        std::fs::create_dir_all(dst.parent().unwrap()).expect("create parent");
        if let Some(text) = planning.get(*relative) {
            std::fs::write(&dst, text).expect("write planning input");
        } else if *relative == "tools/validate-step-0124.ps1" {
            std::fs::write(&dst, include_bytes!("fixtures/validate-step-0124.ps1")).unwrap();
        } else {
            std::fs::copy(&src, &dst).expect("copy corpus file");
        }
    }
    if let Some((target, before, after)) = mutation {
        let path = fixture.base.join(target);
        let content = std::fs::read_to_string(&path).expect("read mutation target");
        assert!(
            content.contains(before),
            "corpus mutation 'before' must be present in {target}"
        );
        let mutated = content.replace(before, after);
        assert_ne!(mutated, content, "corpus mutation must change {target}");
        std::fs::write(&path, mutated).expect("write mutated file");
    }
}

fn exit_code(output: &Output) -> i64 {
    output.status.code().expect("process exited with a code") as i64
}

/// Append raw bytes to a fixture file (used to inject non-UTF-8 content).
fn append_bytes(path: &Path, bytes: &[u8]) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .expect("open fixture file for append");
    file.write_all(bytes).expect("append bytes");
}

/// The step-0124 corpus file list, optionally omitting one plan (so the
/// validator's `Test-Path` fails and its missing-plan branch is exercised).
fn step_files(exclude_plan: Option<&str>) -> Vec<&'static str> {
    let mut files: Vec<&'static str> = Vec::new();
    for plan in STEP_PLANS {
        if Some(*plan) != exclude_plan {
            files.push(plan);
        }
    }
    files.extend_from_slice(STEP_FILES);
    files
}

/// How a FAIL case's stderr is compared against the reference.
enum StderrMode {
    /// Both streams must be line-identical after `str::lines()` normalisation
    /// (v1: the reference catches and writes a single `V1_VERSION_SINGLE_SOURCE_FAIL:`
    /// line byte-identical to the port's).
    FullLine,
    /// The reference writes a multi-line PowerShell error record; only the
    /// message text is asserted present in both streams (step-0124).
    MessagePresent,
}

/// Verdict parity (exit + stdout lines). `str::lines()` normalises the
/// trailing line ending and drops a stream's final newline. On a FAIL case the
/// stderr is compared per `StderrMode` (see the module comment): v1 at
/// full-line parity, step by asserting the throw message text is present in
/// both stderr streams (the record formats differ).
fn assert_parity(
    ps: &Output,
    port: &Output,
    case: &str,
    expect_exit: i64,
    message: Option<&str>,
    stderr_mode: StderrMode,
) {
    assert_eq!(exit_code(ps), expect_exit, "{case}: oracle exit code");
    assert_eq!(exit_code(port), expect_exit, "{case}: port exit code");
    assert_eq!(
        String::from_utf8_lossy(&ps.stdout)
            .lines()
            .collect::<Vec<_>>(),
        String::from_utf8_lossy(&port.stdout)
            .lines()
            .collect::<Vec<_>>(),
        "{case}: stdout parity"
    );
    if let Some(msg) = message {
        let ps_err = String::from_utf8_lossy(&ps.stderr);
        let port_err = String::from_utf8_lossy(&port.stderr);
        match stderr_mode {
            StderrMode::FullLine => {
                let ps_lines: Vec<&str> = ps_err.lines().collect();
                let port_lines: Vec<&str> = port_err.lines().collect();
                assert_eq!(ps_lines, port_lines, "{case}: v1 stderr full-line parity");
                assert_eq!(
                    ps_lines.len(),
                    1,
                    "{case}: oracle v1 stderr is a single FAIL line:\n{ps_err}"
                );
                assert!(
                    ps_lines[0].contains(msg),
                    "{case}: oracle v1 stderr line must contain '{msg}':\n{ps_err}"
                );
                assert!(
                    port_lines[0].contains(msg),
                    "{case}: port v1 stderr line must contain '{msg}':\n{port_err}"
                );
            }
            StderrMode::MessagePresent => {
                assert!(
                    ps_err.contains(msg),
                    "{case}: oracle stderr must contain '{msg}':\n{ps_err}"
                );
                assert!(
                    port_err.contains(msg),
                    "{case}: port stderr must contain '{msg}':\n{port_err}"
                );
            }
        }
    } else {
        assert!(
            ps.stderr.is_empty() && port.stderr.is_empty(),
            "{case}: OK case stderr must be empty (ps={:?}, port={:?})",
            String::from_utf8_lossy(&ps.stderr),
            String::from_utf8_lossy(&port.stderr)
        );
    }
}
#[test]
fn doc_contract_parity_real_repo() {
    let Some(prefix) = powershell_prefix() else {
        eprintln!("SKIP: no PowerShell available to act as the parity oracle");
        return;
    };
    let _ = prefix;
    let repo = repo_root();
    let compile = TempFixture::new("compile");
    let v1_component = compile_port(&compile.base, V1_SOURCE, "v1");
    let step_component = compile_port(&compile.base, STEP_SOURCE, "step");

    let ps = run_ps(
        &repo.join("tools/validate-v1-version-single-source.ps1"),
        false,
    );
    let port = run_port(&v1_component, &repo, &["."], V1_FUEL);
    assert_parity(&ps, &port, "v1-real-repo", 0, None, StderrMode::FullLine);

    let fixture = TempFixture::new("planning");
    let mut files = step_files(None);
    files.push("tools/validate-step-0124.ps1");
    copy_and_mutate(&fixture, &files, None);
    let repo = &fixture.base;
    let ps = run_ps(&repo.join("tools/validate-step-0124.ps1"), false);
    let port = run_port(&step_component, repo, &["."], STEP_FUEL);
    assert_parity(
        &ps,
        &port,
        "planning-fixture",
        0,
        None,
        StderrMode::MessagePresent,
    );

    // -SelfTest exercises the ten in-memory route-text mutations over the
    // isolated inputs; both implementations reject every one.
    let ps = run_ps(&repo.join("tools/validate-step-0124.ps1"), true);
    let port = run_port(&step_component, repo, &["--self-test"], STEP_FUEL);
    assert_parity(
        &ps,
        &port,
        "planning-fixture-self-test",
        0,
        None,
        StderrMode::MessagePresent,
    );
}

#[test]
fn doc_contract_parity_v1_mutation_corpus() {
    let Some(prefix) = powershell_prefix() else {
        eprintln!("SKIP: no PowerShell available to act as the parity oracle");
        return;
    };
    let _ = prefix;
    let oracle = "tools/validate-v1-version-single-source.ps1";
    let compile = TempFixture::new("v1-compile");
    let component = compile_port(&compile.base, V1_SOURCE, "v1");

    let base_files: Vec<&str> = V1_FILES.iter().copied().chain([oracle]).collect();

    // (name, mutation(target, before, after), expected message substring)
    let cases: &[(&str, (&str, &str, &str), &str)] = &[
        (
            "duplicate-version",
            (
                "Cargo.toml",
                "version = \"0.1.0\"",
                "version = \"0.1.0\"\nversion = \"0.1.0\"",
            ),
            "workspace.package version entry expected exactly 1 occurrence(s), found 2",
        ),
        (
            "bad-semver",
            ("Cargo.toml", "version = \"0.1.0\"", "version = \"0.1\""),
            "workspace version is not a semver literal",
        ),
        (
            "version-literal-in-doc",
            (
                "docs/user-guide/README.md",
                "本页不复写版本号",
                "本页不复写版本号（当前 0.1.0）",
            ),
            "hardcodes the authoritative version",
        ),
        (
            "installer-gate-changed",
            (
                "tools/install-windows.ps1",
                "'^sico\\s+\\S+$'",
                "'^sico\\s+$'",
            ),
            "installer version gate",
        ),
        (
            "cli-literal-version",
            (
                "crates/sico-cli/src/lib.rs",
                ".version(env!(\"CARGO_PKG_VERSION\"))",
                ".version(\"0.1.0\")",
            ),
            "derived sico --version source",
        ),
    ];

    for (name, (target, before, after), message) in cases {
        let fixture = TempFixture::new(&format!("v1-{name}"));
        copy_and_mutate(&fixture, &base_files, Some((target, before, after)));
        let ps = run_ps(&fixture.base.join(oracle), false);
        let port = run_port(&component, &fixture.base, &["."], V1_FUEL);
        assert_parity(&ps, &port, name, 1, Some(message), StderrMode::FullLine);
    }
}

#[test]
fn doc_contract_parity_step_mutation_corpus() {
    let Some(prefix) = powershell_prefix() else {
        eprintln!("SKIP: no PowerShell available to act as the parity oracle");
        return;
    };
    let _ = prefix;
    let oracle = "tools/validate-step-0124.ps1";
    let compile = TempFixture::new("step-compile");
    let component = compile_port(&compile.base, STEP_SOURCE, "step");

    // (name, excluded plan, mutation(target, before, after), expected message)
    type MutationCase<'a> = (
        &'a str,
        Option<&'a str>,
        Option<(&'a str, &'a str, &'a str)>,
        &'a str,
    );
    let cases: &[MutationCase<'_>] = &[
        (
            "plan-deleted",
            Some("docs/plans/M27-harness-ai-script-orchestration.md"),
            None,
            "missing application roadmap plan: M27-harness-ai-script-orchestration.md",
        ),
        (
            "plan-section-removed",
            None,
            Some((
                "docs/plans/M28-native-ui-interaction-motion-controls.md",
                "Non-goals",
                "Non objectives",
            )),
            "is missing section: Non-goals",
        ),
        (
            "plan-step-reserved",
            None,
            Some((
                "docs/plans/M28-native-ui-interaction-motion-controls.md",
                "no STEP numbers reserved",
                "STEP numbers reserved",
            )),
            "must keep implementation STEP numbers unreserved",
        ),
        (
            "roadmap-heading-renamed",
            None,
            Some((
                "docs/ROADMAP.md",
                "## M27: Harness-AI script and orchestration profile（planned; 2026-12-14）",
                "## M27: Harness-AI script profile",
            )),
            "roadmap milestone missing or out of order: ## M27:",
        ),
        (
            "roadmap-m27-blocking",
            None,
            Some((
                "docs/ROADMAP.md",
                "核心语言/Runtime/Host 能力轨（不阻塞 M25 v1.0 发布门）",
                "核心语言/Runtime/Host 能力轨（阻塞 M25 v1.0 发布门）",
            )),
            "M27 must remain non-blocking to the M25 v1.0 release gate",
        ),
        (
            "index-unlinked",
            None,
            Some((
                "docs/plans/README.md",
                "M27-harness-ai-script-orchestration.md",
                "M27-unlisted.md",
            )),
            "plan is not linked from both indexes: M27-harness-ai-script-orchestration.md",
        ),
        (
            "adr15-needle-removed",
            None,
            Some((
                "docs/adr/ADR-0015-compiler-bootstrap-closure-v0.md",
                "cold and warm wall time",
                "cold and warm duration",
            )),
            "ADR-0015 missing bootstrap contract: cold and warm wall time",
        ),
        (
            "m22-entry-line-removed",
            None,
            Some((
                "docs/plans/M22-compiler-self-host.md",
                "| 5 | Bootstrap architecture ADR accepted",
                "| 5 | Bootstrap architecture decision accepted",
            )),
            "M22 plan must record bootstrap ADR-0015 entry condition closure",
        ),
        (
            "adr17-status-changed",
            None,
            Some((
                "docs/adr/ADR-0017-selfhost-data-model-architecture-v0.md",
                "> - status: accepted (Option A",
                "> - status: rejected (Option B",
            )),
            "ADR-0017 must record the accepted R0 Option A direction",
        ),
        (
            "m23-single-route",
            None,
            Some((
                "docs/plans/M23-language-v1-batch-3.md",
                "Route B after an M22 R3 stop-loss declaration",
                "implementation waits for M22 S7 only",
            )),
            "M23 entry and sequencing must retain both implementation routes",
        ),
        (
            "m25-converter-gate",
            None,
            Some((
                "docs/plans/M25-release-v1-completion.md",
                "M24 native UI library mechanism is GO",
                "M24 native GUI converter is GO",
            )),
            "M25 must separate release from project completion",
        ),
    ];

    for (name, exclude_plan, mutation, message) in cases {
        let fixture = TempFixture::new(&format!("step-{name}"));
        let mut files = step_files(*exclude_plan);
        files.push(oracle);
        copy_and_mutate(&fixture, &files, *mutation);
        let ps = run_ps(&fixture.base.join(oracle), false);
        let port = run_port(&component, &fixture.base, &["."], STEP_FUEL);
        assert_parity(
            &ps,
            &port,
            name,
            1,
            Some(message),
            StderrMode::MessagePresent,
        );
    }
}

/// The documented INTENTIONAL fail-closed divergence, which no parity
/// assertion can cover. On a non-UTF-8 source the reference's
/// `[IO.File]::ReadAllText(..., UTF8)` / `Get-Content -Raw -Encoding UTF8`
/// replaces the invalid bytes with U+FFFD and returns normally (exit 0, OK
/// line); the port rejects the bytes and fails closed (exit 1, empty stdout,
/// one `<NAME>_FAIL:` line). The port's choice is the safe direction per
/// AGENTS.md (untrusted input defaults to reject), so the fixture asserts the
/// divergence itself rather than pretending parity.
#[test]
fn doc_contract_parity_non_utf8_divergence() {
    let Some(prefix) = powershell_prefix() else {
        eprintln!("SKIP: no PowerShell available to act as the parity oracle");
        return;
    };
    let _ = prefix;
    let compile = TempFixture::new("non-utf8-compile");
    let v1_component = compile_port(&compile.base, V1_SOURCE, "v1");
    let step_component = compile_port(&compile.base, STEP_SOURCE, "step");

    // v1: corrupt a user-guide doc. Its marker survives the oracle's
    // replacement decode, so the oracle still reports single-source.
    let v1_oracle = "tools/validate-v1-version-single-source.ps1";
    let v1_files: Vec<&str> = V1_FILES.iter().copied().chain([v1_oracle]).collect();
    let fixture = TempFixture::new("non-utf8-v1");
    copy_and_mutate(&fixture, &v1_files, None);
    append_bytes(
        &fixture.base.join("docs/user-guide/INSTALLATION.md"),
        &[0xFF, 0xFE],
    );
    let ps = run_ps(&fixture.base.join(v1_oracle), false);
    let port = run_port(&v1_component, &fixture.base, &["."], V1_FUEL);
    assert_eq!(
        exit_code(&ps),
        0,
        "v1: oracle decodes non-UTF-8 with U+FFFD replacement and passes:\n{}",
        String::from_utf8_lossy(&ps.stdout)
    );
    assert!(
        String::from_utf8_lossy(&ps.stdout).contains("V1_VERSION_SINGLE_SOURCE_OK"),
        "v1: oracle stdout must carry the OK line:\n{}",
        String::from_utf8_lossy(&ps.stdout)
    );
    assert_eq!(
        exit_code(&port),
        1,
        "v1: port fails closed on non-UTF-8 (intentional divergence)"
    );
    assert!(
        port.stdout.is_empty(),
        "v1: port stdout must be empty: {}",
        String::from_utf8_lossy(&port.stdout)
    );
    assert!(
        String::from_utf8_lossy(&port.stderr).contains("V1_VERSION_SINGLE_SOURCE_FAIL:"),
        "v1: port must write a single FAIL line:\n{}",
        String::from_utf8_lossy(&port.stderr)
    );

    // step: corrupt an Assert-CurrentRoute route text. The U+FFFD replacement
    // keeps every route needle intact for the oracle; the port loses the whole
    // file text and rejects on the first route check.
    let step_oracle = "tools/validate-step-0124.ps1";
    let mut step_corpus = step_files(None);
    step_corpus.push(step_oracle);
    let fixture = TempFixture::new("non-utf8-step");
    copy_and_mutate(&fixture, &step_corpus, None);
    append_bytes(
        &fixture.base.join("docs/plans/strategy-review-replan-v1.md"),
        &[0xFF, 0xFE],
    );
    let ps = run_ps(&fixture.base.join(step_oracle), false);
    let port = run_port(&step_component, &fixture.base, &["."], STEP_FUEL);
    assert_eq!(
        exit_code(&ps),
        0,
        "step: oracle decodes non-UTF-8 with U+FFFD replacement and passes:\n{}",
        String::from_utf8_lossy(&ps.stdout)
    );
    assert!(
        String::from_utf8_lossy(&ps.stdout).contains("STEP_0124_OK"),
        "step: oracle stdout must carry the OK line:\n{}",
        String::from_utf8_lossy(&ps.stdout)
    );
    assert_eq!(
        exit_code(&port),
        1,
        "step: port fails closed on non-UTF-8 (intentional divergence)"
    );
    assert!(
        port.stdout.is_empty(),
        "step: port stdout must be empty: {}",
        String::from_utf8_lossy(&port.stdout)
    );
    assert!(
        String::from_utf8_lossy(&port.stderr).contains("STEP_0124_FAIL:"),
        "step: port must write a single FAIL line:\n{}",
        String::from_utf8_lossy(&port.stderr)
    );
}
