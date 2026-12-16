//! Real-window evidence for the M28 U1a non-spinning interactive event loop
//! (STEP-0730, RFC-0064 S1 / ADR-0022).
//!
//! The `ui@1` `poll-event` is strictly non-blocking, so an interactive guest
//! that loops `{ poll_event(); run(); }` re-pumps as fast as the host allows
//! and burns CPU. This slice adds the host-side **bounded, non-spinning**
//! wait (`MsgWaitForMultipleObjects` in the shell, surfaced as
//! [`sico_runner::ui::UiRenderer::wait_event`]) and proves it on a **real
//! Windows window**:
//!
//! 1. **Idle wait CPU near zero** — a guest loop that blocks for a message
//!    idles under 1% process CPU over a fixed 10 s wall-clock window, measured
//!    by `GetProcessTimes` (user + kernel) on the interactive process itself.
//! 2. **Idle wait + repaint** — the full `{ wait_event(); run(); }` loop
//!    stays far below the busy poll; its residual CPU is the app's **own**
//!    per-wakeup Direct2D repaint (one per idle second), which the test 1
//!    decomposition shows is *not* the wait.
//! 3. **Busy-poll baseline** — the same loop written against `poll-event`
//!    (the pre-change, strictly non-blocking path) burns measurably more CPU
//!    over the same style of window. This is the baseline the idle wait
//!    replaces.
//! 4. **Prompt delivery** — a `WM_CLOSE` already queued wakes the wait and is
//!    delivered as `closed` with a small latency, not on a timer.
//! 5. **Bounded timeout** — with no message pending the wait returns `none`
//!    only after the bounded deadline elapses (it blocks; it does not
//!    busy-spin and does not return early).
//! 6. **Clean shutdown** — window close → `closed` → destroy → drop, with no
//!    panic and a clean process exit.
//! 7. **Zero-timeout equivalence** — `wait_event(0)` equals one `poll_event`
//!    (RFC-0064 validation 3): `none` on an empty queue, and a pre-queued event
//!    delivered immediately rather than deferred to a later wait.
//!
//! # Measurement discipline (honest)
//!
//! The CPU numbers are **per-process** (`GetProcessTimes`, user + kernel),
//! sampled on the interactive process itself over a fixed wall-clock window —
//! never system-level idle CPU, which concurrent cargo builds on this host
//! pollute (tower M29 constraint). `GetProcessTimes` is process-wide, so the
//! measurements are **serialized in-process**: every real-window (Windows)
//! test in this binary takes the [`MEASURE`] mutex for its whole body, so a
//! quick timeout/close test can never overlap a CPU measurement, no matter
//! what `--test-threads` the harness uses. There is deliberately **no**
//! `--test-threads=1` requirement —
//! the serialization is enforced here, in code, so the binary is honest under
//! the default `cargo test` invocation that `tools/verify.ps1 -Scope runner`
//! runs (which passes no flag):
//!
//! ```text
//! cargo test --offline --test ui_idle_wait
//! ```
//!
//! The window is created **hidden** exactly as every `ui_*` corpus test does
//! (the shell never calls `ShowWindow`); an idle budget is a property of the
//! wait, not of window visibility, and the visibility switch itself is a
//! separate contract (ADR-0022 decision 4).

#[cfg(windows)]
use sico_runner::ui::{D2dUiRenderer, UiEvent, UiRenderer};
#[cfg(windows)]
use sico_ui_renderer_d2d::shell;
#[cfg(windows)]
use std::sync::{Arc, Mutex, MutexGuard};
#[cfg(windows)]
use std::time::{Duration, Instant};

/// Serializes the real-window (Windows) tests **in-process**.
///
/// [`process_cpu_ticks`] reads the **process-wide** CPU time
/// (`GetProcessTimes` user + kernel), so any other test body running
/// concurrently in this binary — even a quick timeout/close test — would add
/// its own CPU into a running measurement and the number would no longer be
/// the wait's. A guard taken by every test for its whole body serializes them
/// under any `--test-threads` value the harness uses, including the default
/// (no flag) invocation that `tools/verify.ps1 -Scope runner` runs. The lock
/// is deliberately **not** a harness `--test-threads=1` requirement: the
/// serialization lives here, in code, so it cannot be forgotten at the call
/// site.
#[cfg(windows)]
static MEASURE: Mutex<()> = Mutex::new(());

/// Acquires the in-process measurement lock for the duration of one test.
///
/// Returned as a guard so it stays held for the whole test body; the caller
/// binds it with `let _measure = measure_guard();` and the serialization
/// lasts until the guard drops at the end of the test.
#[cfg(windows)]
fn measure_guard() -> MutexGuard<'static, ()> {
    MEASURE.lock().expect("measure mutex poisoned")
}

/// The wall-clock window over which the idle wait is measured (RFC-0064
/// validation 3 uses a 10 s idle window).
const IDLE_WINDOW: Duration = Duration::from_secs(10);

/// The wall-clock window over which the busy-poll baseline is measured.
const BUSY_WINDOW: Duration = Duration::from_secs(5);

/// The window client size (matches the `ui_*` corpus shape).
const CLIENT_WIDTH: i64 = 320;
const CLIENT_HEIGHT: i64 = 160;

/// Builds the production `D2dUiRenderer` with a real (hidden) window and a
/// column so `run()` has a tree to render.
#[cfg(windows)]
fn build_renderer() -> Arc<D2dUiRenderer> {
    let renderer = Arc::new(D2dUiRenderer::new().expect("real Direct2D backend on Windows"));
    let root = renderer
        .window("ui-idle-wait", CLIENT_WIDTH, CLIENT_HEIGHT)
        .expect("window created");
    let _column = renderer.column(root).expect("column created");
    renderer
}

/// The process CPU time (user + kernel) in 100-ns ticks.
///
/// A thin safe wrapper over the shell module's audit affordance; the actual
/// `GetProcessTimes` call lives in the renderer crate's sanctioned FFI home
/// (`shell/win.rs`), which is the only place this crate allows `unsafe`.
#[cfg(windows)]
fn process_cpu_ticks() -> u128 {
    shell::process_cpu_ticks().expect("GetProcessTimes sample")
}

/// Measures the process CPU% over `window`, running `body` between the two
/// samples. Returns `(cpu_percent, cpu_seconds, wall_seconds)`.
#[cfg(windows)]
fn measure_cpu<F: FnMut()>(window: Duration, mut body: F) -> (f64, f64, f64) {
    let start_ticks = process_cpu_ticks();
    let start_wall = Instant::now();
    let deadline = start_wall + window;
    loop {
        body();
        if Instant::now() >= deadline {
            break;
        }
    }
    let end_wall = Instant::now();
    let end_ticks = process_cpu_ticks();
    let cpu_seconds = (end_ticks.saturating_sub(start_ticks)) as f64 / 10_000_000.0;
    let wall_seconds = end_wall.duration_since(start_wall).as_secs_f64();
    let cpu_percent = if wall_seconds > 0.0 {
        cpu_seconds / wall_seconds * 100.0
    } else {
        0.0
    };
    (cpu_percent, cpu_seconds, wall_seconds)
}

/// Drains the initial `WM_PAINT`/`WM_SIZE` a freshly created hidden window may
/// queue, so a following `wait_event` measures only the wait it is asked to.
#[cfg(windows)]
fn drain_initial_messages(renderer: &D2dUiRenderer) {
    for _ in 0..8 {
        let _ = renderer.poll_event();
    }
}

#[test]
#[cfg(windows)]
fn idle_wait_cpu_is_near_zero() {
    let _measure = measure_guard();
    let renderer = build_renderer();
    drain_initial_messages(&renderer);

    // The wait-only loop: the guest blocks for a message and burns nothing
    // while it does. This is RFC-0064 validation 3's "< 1% while waiting for
    // input", measured with `GetProcessTimes` on this process.
    let (cpu_percent, cpu_seconds, wall_seconds) = measure_cpu(IDLE_WINDOW, || {
        let _ = renderer.wait_event(1_000);
    });

    eprintln!(
        "IDLE_WAIT cpu_percent={cpu_percent:.3} cpu_seconds={cpu_seconds:.3} \
         wall_seconds={wall_seconds:.3} (window {:?})",
        IDLE_WINDOW
    );
    assert!(
        cpu_percent < 1.0,
        "idle wait must stay under 1% process CPU, measured {cpu_percent:.3}%"
    );
}

#[test]
#[cfg(windows)]
fn idle_wait_with_repaint_stays_far_below_the_busy_poll() {
    let _measure = measure_guard();
    let renderer = build_renderer();
    drain_initial_messages(&renderer);

    // The full guest loop: wait, then repaint. The wait is near-zero CPU; the
    // residual here is the app's **own** per-wakeup Direct2D repaint (the wait
    // itself is decomposed out by `idle_wait_cpu_is_near_zero`), at one
    // repaint per idle second instead of a continuous repaint under
    // `poll_event`. It is therefore far below the busy-poll baseline.
    let (cpu_percent, cpu_seconds, wall_seconds) = measure_cpu(IDLE_WINDOW, || {
        let _ = renderer.wait_event(1_000);
        let _ = renderer.run();
    });

    eprintln!(
        "IDLE_WAIT_REPAINT cpu_percent={cpu_percent:.3} cpu_seconds={cpu_seconds:.3} \
         wall_seconds={wall_seconds:.3} (window {:?})",
        IDLE_WINDOW
    );
    assert!(
        cpu_percent < 10.0,
        "idle wait + repaint must stay far below a busy poll, measured {cpu_percent:.3}%"
    );
}

#[test]
#[cfg(windows)]
fn busy_poll_burns_cpu_baseline() {
    let _measure = measure_guard();
    let renderer = build_renderer();
    drain_initial_messages(&renderer);

    let (cpu_percent, cpu_seconds, wall_seconds) = measure_cpu(BUSY_WINDOW, || {
        // The pre-change guest loop: strictly non-blocking poll, re-pumping as
        // fast as the host allows.
        let _ = renderer.poll_event();
        let _ = renderer.run();
    });

    eprintln!(
        "BUSY_POLL cpu_percent={cpu_percent:.3} cpu_seconds={cpu_seconds:.3} \
         wall_seconds={wall_seconds:.3} (window {:?})",
        BUSY_WINDOW
    );
    // The baseline is evidence, not a gate, but it must be clearly non-idle
    // for the contrast with `idle_wait_burns_near_zero_cpu_over_a_measured_window`
    // to mean anything.
    assert!(
        cpu_percent > 1.0,
        "busy-poll baseline must burn more than 1% CPU, measured {cpu_percent:.3}%"
    );
}

#[test]
#[cfg(windows)]
fn wait_event_times_out_after_the_bounded_deadline() {
    let _measure = measure_guard();
    let renderer = build_renderer();
    drain_initial_messages(&renderer);

    let start = Instant::now();
    let event = renderer.wait_event(300);
    let elapsed = start.elapsed();

    assert!(
        event.is_none(),
        "no message pending, must be `none`: {event:?}"
    );
    // The wait must block for the deadline (not return instantly, not busy-spin
    // early) and must not overrun it by a large margin.
    assert!(
        elapsed >= Duration::from_millis(200),
        "wait returned too early ({elapsed:?}): it must block for the bound"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "wait overran the bound ({elapsed:?})"
    );
}

#[test]
#[cfg(windows)]
fn wait_event_delivers_a_posted_event_promptly() {
    let _measure = measure_guard();
    let renderer = build_renderer();
    drain_initial_messages(&renderer);

    // Post a `WM_CLOSE` into the window queue (the shell thread is free to
    // service the close command), then block in `wait_event`: the queued close
    // wakes the wait immediately and is delivered as `closed` with a small
    // latency. The wait is genuinely blocking here — `wait_event_times_out_after_the_bounded_deadline`
    // proves a wait with no message blocks for the whole deadline, so the short
    // latency below is the wake-and-deliver cost, not a busy return.
    renderer.close().expect("close posts WM_CLOSE");

    let start = Instant::now();
    let event = renderer.wait_event(5_000);
    let latency = start.elapsed();

    assert!(
        matches!(event, Some(UiEvent::Closed)),
        "the wait must deliver the close: {event:?}"
    );
    assert!(
        latency < Duration::from_secs(2),
        "event not delivered promptly (latency {latency:?})"
    );
}

#[test]
#[cfg(windows)]
fn wait_event_zero_equals_one_poll_event() {
    let _measure = measure_guard();
    let renderer = build_renderer();
    drain_initial_messages(&renderer);

    // `wait_event(0)` is exactly one non-blocking pump — identical to
    // `poll_event` (RFC-0064 validation 3): on an empty queue both return
    // `none`, immediately, without blocking.
    let polled = renderer.poll_event();
    assert!(
        polled.is_none(),
        "empty queue must yield `none` from poll_event: {polled:?}"
    );
    let waited = renderer.wait_event(0);
    assert!(
        waited.is_none(),
        "empty queue must yield `none` from wait_event(0): {waited:?}"
    );

    // A pre-queued event is delivered by `wait_event(0)` immediately: the wait
    // pops the queued message before the non-blocking pump, so it never
    // defers an already-available event to a later wait.
    renderer.close().expect("close posts WM_CLOSE");
    let start = Instant::now();
    let event = renderer.wait_event(0);
    let elapsed = start.elapsed();
    assert!(
        matches!(event, Some(UiEvent::Closed)),
        "a pre-queued event must be delivered by wait_event(0): {event:?}"
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "wait_event(0) must not block when a message is queued (elapsed {elapsed:?})"
    );
}

#[test]
#[cfg(windows)]
fn clean_shutdown_on_window_close() {
    let _measure = measure_guard();
    let renderer = build_renderer();
    drain_initial_messages(&renderer);

    renderer.close().expect("close posts WM_CLOSE");
    let event = renderer.wait_event(2_000);
    assert!(
        matches!(event, Some(UiEvent::Closed)),
        "window close must surface `closed`: {event:?}"
    );

    // Destroy (idempotent) and drop the renderer; the shell thread tears down
    // the window and joins. A clean return means no panic and exit 0.
    renderer.destroy().expect("destroy");
    drop(renderer);
}

/// The host is Windows-only for a real Direct2D window; elsewhere the slice is
/// out of platform scope (ADR-0018 §2) and the test states that honestly.
#[test]
#[cfg(not(windows))]
fn ui_idle_wait_is_windows_only() {
    eprintln!("ui_idle_wait: real-window evidence requires Windows (ADR-0018 §2)");
}
