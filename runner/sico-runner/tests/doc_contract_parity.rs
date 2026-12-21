//! M27 H4: verdict-parity tests between the PowerShell reference validators
//! `tools/validate-v1-version-single-source.ps1` and `tools/validate-step-0124.ps1`
//! and their pure-Sico ports `tests/end-to-end/m27-v1-version-single-source.sico`
//! and `tests/end-to-end/m27-step-0124-contract.sico` (STEP-0748).
//!
//! Both implementations scan the SAME tree (the real repository and an
//! injected-mutation corpus) and their verdicts — exit code and stdout lines —
//! are compared. Each PowerShell validator derives its root from its own file
//! location (parent of its `tools/` directory), so for a mutation corpus the
//! `.ps1` is copied into a temp `tools/` directory and the temp tree is
//! mutated; the Sico port is pointed at the same temp root via its explicit
//! root argument and the runner's `--fs-read-root`.
//!
//! The reference writes a Windows text-mode `\r\n` to stdout; the port emits
//! `\n`. `str::lines()` normalises the trailing line ending, so stdout parity
//! is content-identical per line. On failure the reference writes a PowerShell
//! error record to stderr and the port writes a single `STEP_0124_FAIL: <msg>`
//! (resp. `V1_VERSION_SINGLE_SOURCE_FAIL: <msg>`) line; the record formats
//! differ, so stderr is compared only by asserting the throw message text is
//! present in BOTH streams.
//!
//! If no PowerShell is available the tests skip: PowerShell is the parity
//! oracle, and a host without it cannot prove parity.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const V1_SOURCE: &str =
    include_str!("../../../tests/end-to-end/m27-v1-version-single-source.sico");
const STEP_SOURCE: &str =
    include_str!("../../../tests/end-to-end/m27-step-0124-contract.sico");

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
fn copy_and_mutate(
    fixture: &TempFixture,
    files: &[&str],
    mutation: Option<(&str, &str, &str)>,
) {
    for relative in files {
        let src = repo_root().join(relative);
        let dst = fixture.base.join(relative);
        std::fs::create_dir_all(dst.parent().unwrap()).expect("create parent");
        std::fs::copy(&src, &dst).expect("copy corpus file");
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

/// Verdict parity (exit + stdout lines). `str::lines()` normalises the
/// trailing line ending and drops a stream's final newline. On a FAIL case the
/// reference writes a PowerShell error record to stderr and the port writes a
/// single `<NAME>_FAIL: <msg>` line; the record formats differ, so stderr is
/// compared only by asserting the throw message text is present in BOTH.
fn assert_parity(ps: &Output, port: &Output, case: &str, expect_exit: i64, message: Option<&str>) {
    assert_eq!(exit_code(ps), expect_exit, "{case}: oracle exit code");
    assert_eq!(exit_code(port), expect_exit, "{case}: port exit code");
    assert_eq!(
        String::from_utf8_lossy(&ps.stdout).lines().collect::<Vec<_>>(),
        String::from_utf8_lossy(&port.stdout).lines().collect::<Vec<_>>(),
        "{case}: stdout parity"
    );
    if let Some(msg) = message {
        let ps_err = String::from_utf8_lossy(&ps.stderr);
        let port_err = String::from_utf8_lossy(&port.stderr);
        assert!(
            ps_err.contains(msg),
            "{case}: oracle stderr must contain '{msg}':\n{ps_err}"
        );
        assert!(
            port_err.contains(msg),
            "{case}: port stderr must contain '{msg}':\n{port_err}"
        );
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
    assert_parity(&ps, &port, "v1-real-repo", 0, None);

    let ps = run_ps(&repo.join("tools/validate-step-0124.ps1"), false);
    let port = run_port(&step_component, &repo, &["."], STEP_FUEL);
    assert_parity(&ps, &port, "step-real-repo", 0, None);

    // -SelfTest exercises the ten in-memory route-text mutations over the real
    // repository's route texts; both implementations reject every one.
    let ps = run_ps(&repo.join("tools/validate-step-0124.ps1"), true);
    let port = run_port(&step_component, &repo, &["--self-test"], STEP_FUEL);
    assert_parity(&ps, &port, "step-real-repo-self-test", 0, None);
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
        assert_parity(&ps, &port, name, 1, Some(message));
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
    let cases: &[(&str, Option<&str>, Option<(&str, &str, &str)>, &str)] = &[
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
        assert_parity(&ps, &port, name, 1, Some(message));
    }
}
