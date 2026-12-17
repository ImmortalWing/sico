//! M27 gate 3, S6: compiled-from-source end-to-end proof for the RFC-0062
//! `env@1.2.0` clock pair (STEP-0742).
//!
//! After M40/STEP-0741, `sico.env.now_monotonic_ms` and `sico.env.elapsed_ms`
//! are reachable from source, and every arm has its own revert-red-verified
//! unit test (checker, sico-ir, canonical). But those tests build IR directly
//! or exercise a single arm, and both clock intrinsics lower to the same core
//! signature `() -> i64`. Swapping the two import indices is therefore
//! invisible to every structural check: the component still validates, still
//! imports one `sico:script/env@1.2.0` instance, still type-checks.
//!
//! This test is the guard that sees the swap. It compiles
//! `tests/end-to-end/script-env.sico` from source (the same `sico build`
//! profile as the neighbouring `http2_source.rs` proof), runs the resulting
//! Component through the real runner against a real host monotonic clock, and
//! asserts the RFC-0062 §Clock contract on the returned samples: the first
//! `elapsed-ms` read is 0, `now-monotonic-ms` never goes backward, and
//! `elapsed-ms` advances after observable progress. The first-read-is-0 rule
//! is the discriminator — `elapsed-ms` is the only one of the two whose first
//! call is 0, so a swapped import wiring makes it fail closed.

use sico_runner::{
    CancelToken, EnvGrants, FsGrants, HttpPolicy, NetGrants, RunOutcome, Runner, RunnerLimits,
    ScriptInput,
};

const ENV_CLOCK_SOURCE: &str = include_str!("../../../tests/end-to-end/script-env.sico");

/// Compiles the env clock fixture from source through the real frontend
/// (`sico build --profile script-v0`), mirroring the harness the neighbouring
/// `http2_source.rs` proof uses — no second harness.
fn compile_source() -> Vec<u8> {
    // Both tests compile concurrently: a per-call counter keeps their
    // scratch directories disjoint (a shared PID directory raced).
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALL: AtomicUsize = AtomicUsize::new(0);
    let directory = std::env::temp_dir().join(format!(
        "sico-step0742-env-clock-{}-{}",
        std::process::id(),
        CALL.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir(&directory).unwrap();
    let source_path = directory.join("script-env.sico");
    let component_path = directory.join("script-env.component.wasm");
    std::fs::write(&source_path, ENV_CLOCK_SOURCE).unwrap();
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
    assert_eq!(exit, 0, "{}", String::from_utf8_lossy(&stderr));
    let component = std::fs::read(&component_path).unwrap();
    std::fs::remove_dir_all(directory).unwrap();
    component
}

/// Runs one compiled Component through the real runner with the real host
/// env provider (the clock is not grant-gated, so the empty allowlist is the
/// honest input).
fn run_source(component: &[u8]) -> (String, i64) {
    let runner = Runner::new().expect("runner builds");
    let outcome = runner
        .run_program_with_env(
            component,
            &ScriptInput {
                arguments: Vec::new(),
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
            &FsGrants::default(),
            &NetGrants::default(),
            &HttpPolicy::default(),
            &EnvGrants::default(),
        )
        .expect("input bounds hold");
    match outcome {
        RunOutcome::Output(output) => (
            String::from_utf8(output.stdout).expect("guest stdout is UTF-8"),
            output.exit_code,
        ),
        other => panic!("expected guest output, got {other:?}"),
    }
}

/// The guest reports four samples in the order `e0 n0 n1 e1`: two
/// `elapsed-ms` reads (e0 the run's first) and two `now-monotonic-ms` reads.
#[derive(Debug)]
struct ClockSamples {
    elapsed_first: u64,
    now_first: u64,
    now_second: u64,
    elapsed_second: u64,
}

fn parse_samples(stdout: &str) -> ClockSamples {
    let parts: Vec<&str> = stdout.split_whitespace().collect();
    assert_eq!(parts.len(), 4, "expected \"e0 n0 n1 e1\", got {stdout:?}");
    let values: Vec<u64> = parts
        .iter()
        .map(|part| {
            part.parse::<u64>()
                .unwrap_or_else(|error| panic!("sample {part:?} is not a u64: {error}"))
        })
        .collect();
    ClockSamples {
        elapsed_first: values[0],
        now_first: values[1],
        now_second: values[2],
        elapsed_second: values[3],
    }
}

/// Compiled from source, the guest's `elapsed-ms` first call is exactly 0,
/// its `now-monotonic-ms` reads are monotonic, and `elapsed-ms` advances
/// after observable progress. Reverting the codegen env wiring so the two
/// clock import indices are swapped makes this test fail (e0 becomes the
/// non-zero host monotonic value and n0 becomes the host elapsed first call)
/// while every structural test stays green.
#[test]
fn source_compiled_env_clock_pair_obeys_the_clock_contract() {
    let component = compile_source();
    let (stdout, exit) = run_source(&component);
    assert_eq!(
        exit, 0,
        "the compiled env clock guest must exit 0, stdout {stdout:?}"
    );
    let samples = parse_samples(&stdout);

    // The swap discriminator: `elapsed-ms` is the only clock function whose
    // first call is 0 (RFC-0062 §Clock). The fixture pre-spins the monotonic
    // source to >= 1 first, so under correct wiring this is the untouched
    // first elapsed call (0) and under swapped wiring it is the host
    // monotonic value (>= 1).
    assert_eq!(
        samples.elapsed_first, 0,
        "the first elapsed-ms read in a run must be 0 (RFC-0062 §Clock); got \
         {samples:?} — a nonzero first elapsed read means the guest's \
         elapsed-ms call reached the host now-monotonic-ms function: the two \
         env clock import indices are swapped"
    );
    // The pre-spin let real time pass, so the monotonic read is past its
    // first millisecond; this also proves the burn that follows did its job.
    assert!(
        samples.now_first > 0,
        "now-monotonic-ms must be past its first ms after the pre-spin; got {samples:?}"
    );
    // RFC-0062 §Clock: never goes backward within a run.
    assert!(
        samples.now_second >= samples.now_first,
        "now-monotonic-ms went backward: {} < {}",
        samples.now_second,
        samples.now_first
    );
    // RFC-0062 §Clock: any read after observable progress is strictly greater.
    assert!(
        samples.elapsed_second > samples.elapsed_first,
        "elapsed-ms did not advance after observable progress: {samples:?}"
    );
}
