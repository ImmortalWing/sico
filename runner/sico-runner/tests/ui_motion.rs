//! Black-box acceptance tests for Milestone 1 (M28 Motion Engine & UI Closure):
//! - `sico-runner --disable-motion` CLI flag & `--dump-frame` offline parity
//! - `D2dUiRenderer` / `WindowedUiBackend` `PresentationMode` + `MotionConfig`
//! - Clock-free offline `ui_frame_determinism` byte-identical parity
//! - Interactive real-window hover (`120ms`), press (`120ms`), dropdown expand
//!   (`160ms`), and overlay fade (`180ms`) transitions without waking guest
//!   `wait_event`
//! - `SPI_GETCLIENTAREAANIMATION` / reduced-motion instant state degradation
//! - Zero periodic timer wakeups (`< 1%` process CPU) once transitions settle

#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use sico_runner::ui::{D2dUiRenderer, UiEvent, UiHandle, UiRenderer, UiRole};
use sico_ui_renderer_d2d::events::RawMessage;
use sico_ui_renderer_d2d::layout::compute as layout_compute;
use sico_ui_renderer_d2d::presentation::PresentationOverlay;
use sico_ui_renderer_d2d::shell::{MotionConfig, PresentationMode};
use sico_ui_renderer_d2d::tree::{NodeKind, UiTree};
use sico_ui_renderer_d2d::{D2dUiBackend, Frame};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const FROZEN_TEXT_DIGEST: &str = "2988668d57c22e3bf5c2cf2f36cb5a6f0674ffa302044244a3f8aee1acbc9995";

const CLIENT_W: u32 = 360;
const CLIENT_H: u32 = 260;

#[cfg(windows)]
static MEASURE: Mutex<()> = Mutex::new(());

#[cfg(windows)]
fn measure_guard() -> MutexGuard<'static, ()> {
    MEASURE.lock().expect("measure mutex poisoned")
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "sico-ui-motion-{label}-{}-{}",
            std::process::id(),
            CALL.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn compile_ui_source(dir: &TempDir, name: &str, source: &str) -> PathBuf {
    let source_path = dir.0.join(format!("{name}.sico"));
    let component_path = dir.0.join(format!("{name}.component.wasm"));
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
        "sico build failed: {}",
        String::from_utf8_lossy(&stderr)
    );
    component_path
}

const UI_MOTION_SOURCE: &str = "\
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
enum ui_role:
  case primary
  case secondary
end enum
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.ui.window(\"Motion CLI\", I64.literal(360), I64.literal(240)):
    case ok(win):
      match sico.ui.column(win):
        case ok(col):
          let _p = sico.ui.button_role(col, \"Convert\", ui_role.primary)
          let _s = sico.ui.button_role(col, \"Reset\", ui_role.secondary)
          let _d = sico.ui.dropdown(col, sico.text.split_words(\"PNG JPEG\"))
          match sico.ui.run():
            case ok(_):
              return ok(ScriptOutput(stdout: sico.text.encode(\"motion-ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))
            case error(name):
              return error(ScriptError(code: ScriptErrorCode.DomainError, message: name))
          end match
        case error(name):
          return error(ScriptError(code: ScriptErrorCode.DomainError, message: name))
      end match
    case error(name):
      return error(ScriptError(code: ScriptErrorCode.DomainError, message: name))
  end match
end function
";

#[test]
fn cli_disable_motion_runs_ui_source_and_matches_dump_frame() {
    if !cfg!(windows) {
        return;
    }
    #[cfg(windows)]
    let _measure = measure_guard();
    let dir = TempDir::new("cli-disable-motion");
    let component = compile_ui_source(&dir, "motion_cli", UI_MOTION_SOURCE);
    let dump_default = dir.0.join("default.png");
    let dump_disabled = dir.0.join("disabled.png");

    let run_default = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .args(["--grant-ui", "--dump-frame"])
        .arg(&dump_default)
        .arg(&component)
        .output()
        .expect("spawn sico-runner default");
    assert_eq!(
        run_default.status.code(),
        Some(0),
        "default --dump-frame failed: {}",
        String::from_utf8_lossy(&run_default.stderr)
    );

    let run_disabled = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .args(["--grant-ui", "--disable-motion", "--dump-frame"])
        .arg(&dump_disabled)
        .arg(&component)
        .output()
        .expect("spawn sico-runner --disable-motion");
    assert_eq!(
        run_disabled.status.code(),
        Some(0),
        "--disable-motion --dump-frame failed: {}",
        String::from_utf8_lossy(&run_disabled.stderr)
    );

    let bytes_default = std::fs::read(&dump_default).expect("read default png");
    let bytes_disabled = std::fs::read(&dump_disabled).expect("read disabled png");
    assert!(!bytes_default.is_empty());
    assert_eq!(
        bytes_default, bytes_disabled,
        "--disable-motion must preserve byte-identical offline --dump-frame output"
    );

    let run_plain = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .args(["--grant-ui", "--disable-motion"])
        .arg(&component)
        .output()
        .expect("spawn sico-runner --grant-ui --disable-motion");
    assert_eq!(
        run_plain.status.code(),
        Some(0),
        "plain --disable-motion failed: {}",
        String::from_utf8_lossy(&run_plain.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_plain.stdout), "motion-ok");
}

#[test]
fn offline_and_disabled_motion_match_frozen_frame_determinism() {
    if !cfg!(windows) {
        return;
    }
    #[cfg(windows)]
    let _measure = measure_guard();
    let oracle = D2dUiBackend::new().expect("d2d oracle");
    let oroot = oracle.window("Text", 320, 160).expect("window");
    let ocol = oracle.column(oroot).expect("col");
    let _ot1 = oracle.text(ocol, "Sico").expect("t1");
    let _ot2 = oracle.text(ocol, "Sico Prism renderer").expect("t2");
    let oracle_frame = oracle.render_frame().expect("oracle render_frame");
    let oracle_overlay = oracle
        .render_frame_overlay(&PresentationOverlay::default())
        .expect("oracle overlay");
    assert_eq!(oracle_frame.sha256(), FROZEN_TEXT_DIGEST);
    assert_eq!(oracle_overlay.pixels(), oracle_frame.pixels());

    let cases = [
        (
            "headless_default",
            D2dUiRenderer::new().expect("headless default"),
        ),
        (
            "headless_motion_true",
            D2dUiRenderer::with_presentation_and_motion(
                PresentationMode::Headless,
                MotionConfig {
                    motion_enabled: true,
                },
            )
            .expect("headless motion true"),
        ),
        (
            "interactive_motion_disabled",
            D2dUiRenderer::with_presentation_and_motion(
                PresentationMode::Interactive,
                MotionConfig::disabled(),
            )
            .expect("interactive disabled"),
        ),
    ];

    for (label, renderer) in cases {
        let root = renderer.window("Text", 320, 160).expect("window");
        let col = renderer.column(root).expect("col");
        let _t1 = renderer.text(col, "Sico").expect("t1");
        let _t2 = renderer.text(col, "Sico Prism renderer").expect("t2");
        assert!(renderer.run().expect("run"));
        let (w, h, pixels) = renderer.read_presented_frame().expect("readback");
        let presented = Frame::new(w, h, pixels).expect("valid bgra8");
        assert_eq!(
            presented.sha256(),
            FROZEN_TEXT_DIGEST,
            "{label}: presented frame digest diverged from frozen corpus"
        );
        assert_eq!(
            presented.pixels(),
            oracle_frame.pixels(),
            "{label}: presented pixels diverged from offscreen oracle"
        );
        let _ = renderer.destroy();
    }
}

#[test]
fn headless_mode_keeps_motion_inactive_and_overlay_default() {
    if !cfg!(windows) {
        return;
    }
    #[cfg(windows)]
    let _measure = measure_guard();
    let renderer = D2dUiRenderer::with_presentation_and_motion(
        PresentationMode::Headless,
        MotionConfig {
            motion_enabled: true,
        },
    )
    .expect("headless renderer");
    assert_eq!(renderer.presentation_mode(), PresentationMode::Headless);
    assert_eq!(
        renderer.motion_config(),
        MotionConfig {
            motion_enabled: true
        }
    );
    assert!(!renderer.is_motion_active());

    let root = renderer.window("Headless", 320, 160).expect("window");
    let col = renderer.column(root).expect("col");
    let _btn = renderer.button(col, "OK").expect("btn");
    assert!(renderer.run().expect("run"));
    let _ = renderer.post_raw_message_for_test(RawMessage::MouseMove { x: 40, y: 40 });
    let _ = renderer.poll_event();
    assert_eq!(
        renderer.overlay_snapshot().expect("overlay"),
        PresentationOverlay::default()
    );
    let _ = renderer.destroy();
}

/// Builds `(renderer, btn_handle, dd_handle, (bx, by), (dx, dy))` with a real
/// hidden window containing a primary button and a dropdown.
#[cfg(windows)]
fn build_interactive_controls(
    motion: MotionConfig,
) -> (D2dUiRenderer, u64, u64, (i32, i32), (i32, i32)) {
    let renderer =
        D2dUiRenderer::with_presentation_and_motion(PresentationMode::Interactive, motion)
            .expect("interactive renderer");
    let root = renderer
        .window(
            "InteractiveMotion",
            i64::from(CLIENT_W),
            i64::from(CLIENT_H),
        )
        .expect("window");
    let col = renderer.column(root).expect("col");
    let btn = renderer
        .button_role(col, "Action", UiRole::Primary)
        .expect("btn");
    let dd = renderer
        .dropdown(col, &["Alpha".to_owned(), "Beta".to_owned()])
        .expect("dropdown");
    assert!(renderer.run().expect("initial run"));
    for _ in 0..8 {
        if renderer.poll_event().is_none() {
            break;
        }
    }

    // Mirror exact layout coordinates for the same tree/client size.
    let mut tree = UiTree::new();
    let t_root = tree.insert(NodeKind::Root, None).unwrap();
    let t_col = tree.insert(NodeKind::Column, Some(t_root)).unwrap();
    let t_btn = tree.insert(NodeKind::Button, Some(t_col)).unwrap();
    let t_dd = tree.insert(NodeKind::Dropdown, Some(t_col)).unwrap();
    tree.set_options(t_dd, &["Alpha".to_owned(), "Beta".to_owned()])
        .unwrap();
    assert_eq!(t_btn, btn);
    assert_eq!(t_dd, dd);
    let layout = layout_compute(&tree, CLIENT_W, CLIENT_H).expect("layout");
    let (bx, by) = layout.rect(btn).expect("btn rect").center();
    let (dx, dy) = layout.rect(dd).expect("dd rect").center();
    (
        renderer,
        btn,
        dd,
        (bx as i32, by as i32),
        (dx as i32, dy as i32),
    )
}

#[cfg(windows)]
fn pump_until(renderer: &D2dUiRenderer, duration: Duration) {
    let start = Instant::now();
    while start.elapsed() < duration {
        let remaining = duration
            .as_millis()
            .saturating_sub(start.elapsed().as_millis()) as u64;
        if remaining == 0 {
            break;
        }
        let _ = renderer.wait_event(remaining.min(32));
    }
}

#[test]
#[cfg(windows)]
fn interactive_renderer_animates_hover_press_and_dropdown_then_settles() {
    let _measure = measure_guard();
    let (renderer, btn, dd, (bx, by), (dx, dy)) = build_interactive_controls(MotionConfig {
        motion_enabled: true,
    });
    renderer
        .set_reduced_motion_for_test(false)
        .expect("clear reduced motion");
    assert!(renderer.is_motion_active());

    // 1. Hover: MouseMove drives 120ms ease-out hover_t -> 1.0 without waking wait_event.
    renderer
        .post_raw_message_for_test(RawMessage::MouseMove { x: bx, y: by })
        .expect("post move");
    pump_until(&renderer, Duration::from_millis(240));
    let hovered = renderer.overlay_snapshot().expect("hover overlay");
    assert_eq!(hovered.hovered, Some(btn));
    assert!(
        (hovered.hover_t - 1.0).abs() < 0.01,
        "hover_t should settle near 1.0, got {}",
        hovered.hover_t
    );

    // 2. MouseLeave: hover_t fades back to 0.0.
    renderer
        .post_raw_message_for_test(RawMessage::MouseLeave)
        .expect("post leave");
    pump_until(&renderer, Duration::from_millis(240));
    let left = renderer.overlay_snapshot().expect("leave overlay");
    assert_eq!(left.hovered, None);
    assert!(
        left.hover_t.abs() < 0.01,
        "hover_t should settle near 0.0 after MouseLeave, got {}",
        left.hover_t
    );

    // 3. Press + LeftButtonUp: delivers Click(btn) and clears pressed_t back to 0.0.
    renderer
        .post_raw_message_for_test(RawMessage::MouseMove { x: bx, y: by })
        .expect("post move");
    renderer
        .post_raw_message_for_test(RawMessage::LeftButtonDown { x: bx, y: by })
        .expect("post down");
    renderer
        .post_raw_message_for_test(RawMessage::LeftButtonUp { x: bx, y: by })
        .expect("post up");
    let clicked = renderer.wait_event(250);
    assert_eq!(clicked, Some(UiEvent::Click(UiHandle { id: btn })));
    pump_until(&renderer, Duration::from_millis(240));
    let released = renderer.overlay_snapshot().expect("release overlay");
    assert_eq!(released.pressed, None);
    assert!(released.pressed_t.abs() < 0.01);

    // 4. Dropdown click + guest run(): opens popup and animates expand (160ms) + fade (180ms).
    renderer
        .post_raw_message_for_test(RawMessage::LeftButtonDown { x: dx, y: dy })
        .expect("post dd down");
    renderer
        .post_raw_message_for_test(RawMessage::LeftButtonUp { x: dx, y: dy })
        .expect("post dd up");
    let dd_click = renderer.wait_event(250);
    assert_eq!(dd_click, Some(UiEvent::Click(UiHandle { id: dd })));
    assert!(renderer.run().expect("run with open dropdown"));
    pump_until(&renderer, Duration::from_millis(300));
    let dd_overlay = renderer.overlay_snapshot().expect("dropdown overlay");
    assert_eq!(dd_overlay.open_dropdown, Some(dd));
    assert!(
        (dd_overlay.popup_expand_t - 1.0).abs() < 0.01,
        "popup_expand_t should settle at 1.0, got {}",
        dd_overlay.popup_expand_t
    );
    assert!(
        (dd_overlay.overlay_fade_t - 1.0).abs() < 0.01,
        "overlay_fade_t should settle at 1.0, got {}",
        dd_overlay.overlay_fade_t
    );

    let _ = renderer.destroy();
}

#[test]
#[cfg(windows)]
fn reduced_motion_and_disabled_motion_snap_immediately() {
    let _measure = measure_guard();

    // Case A: MotionConfig { motion_enabled: true } + reduced_motion = true.
    let (reduced_renderer, r_btn, r_dd, (r_bx, r_by), (r_dx, r_dy)) =
        build_interactive_controls(MotionConfig {
            motion_enabled: true,
        });
    reduced_renderer
        .set_reduced_motion_for_test(true)
        .expect("enable reduced motion");
    assert!(reduced_renderer.reduced_motion());
    assert!(!reduced_renderer.is_motion_active());

    // Case B: MotionConfig::disabled() + reduced_motion = false.
    let (disabled_renderer, d_btn, d_dd, (d_bx, d_by), (d_dx, d_dy)) =
        build_interactive_controls(MotionConfig::disabled());
    disabled_renderer
        .set_reduced_motion_for_test(false)
        .expect("clear reduced motion");
    assert!(!disabled_renderer.is_motion_active());

    for (label, renderer, btn, dd, bx, by, dx, dy) in [
        (
            "reduced_motion",
            &reduced_renderer,
            r_btn,
            r_dd,
            r_bx,
            r_by,
            r_dx,
            r_dy,
        ),
        (
            "motion_disabled",
            &disabled_renderer,
            d_btn,
            d_dd,
            d_bx,
            d_by,
            d_dx,
            d_dy,
        ),
    ] {
        renderer
            .post_raw_message_for_test(RawMessage::MouseMove { x: bx, y: by })
            .expect("post move");
        std::thread::sleep(Duration::from_millis(15));
        let _ = renderer.poll_event();
        let snap = renderer.overlay_snapshot().expect("overlay snap");
        assert_eq!(snap.hovered, Some(btn), "{label}: expected hovered btn");
        assert!(
            (snap.hover_t - 1.0).abs() < f32::EPSILON,
            "{label}: hover_t must snap immediately to 1.0, got {}",
            snap.hover_t
        );

        renderer
            .post_raw_message_for_test(RawMessage::LeftButtonDown { x: dx, y: dy })
            .expect("post dd click");
        assert_eq!(
            renderer.wait_event(200),
            Some(UiEvent::Click(UiHandle { id: dd }))
        );
        assert!(renderer.run().expect("run dropdown"));
        let dd_snap = renderer.overlay_snapshot().expect("dd snap");
        assert_eq!(dd_snap.open_dropdown, Some(dd));
        assert!(
            (dd_snap.popup_expand_t - 1.0).abs() < f32::EPSILON,
            "{label}: popup_expand_t must snap to 1.0, got {}",
            dd_snap.popup_expand_t
        );
        assert!(
            (dd_snap.overlay_fade_t - 1.0).abs() < f32::EPSILON,
            "{label}: overlay_fade_t must snap to 1.0, got {}",
            dd_snap.overlay_fade_t
        );
        let _ = renderer.destroy();
    }
}

#[test]
#[cfg(windows)]
fn settled_transitions_idle_wait_consumes_near_zero_process_cpu() {
    let _measure = measure_guard();
    let (renderer, btn, _dd, (bx, by), _) = build_interactive_controls(MotionConfig {
        motion_enabled: true,
    });
    renderer
        .set_reduced_motion_for_test(false)
        .expect("clear reduced motion");

    // Drive hover transition and let it settle completely.
    renderer
        .post_raw_message_for_test(RawMessage::MouseMove { x: bx, y: by })
        .expect("post move");
    pump_until(&renderer, Duration::from_millis(240));
    let settled = renderer.overlay_snapshot().expect("settled");
    assert_eq!(settled.hovered, Some(btn));
    assert!((settled.hover_t - 1.0).abs() < 0.01);

    // Measure 10s (matching RFC-0064 validation 3) of pure idle wait after settlement:
    // zero periodic 16ms timer wakeups, well under 1% despite 15.6ms FILETIME quantum.
    let window = Duration::from_secs(10);
    let start_ticks = sico_ui_renderer_d2d::shell::process_cpu_ticks().expect("process cpu");
    let start_wall = Instant::now();
    while start_wall.elapsed() < window {
        let _ = renderer.wait_event(1_000);
    }
    let wall_secs = start_wall.elapsed().as_secs_f64();
    let end_ticks = sico_ui_renderer_d2d::shell::process_cpu_ticks().expect("process cpu");
    let cpu_secs = (end_ticks.saturating_sub(start_ticks)) as f64 / 10_000_000.0;
    let cpu_percent = if wall_secs > 0.0 {
        cpu_secs / wall_secs * 100.0
    } else {
        0.0
    };
    eprintln!(
        "SETTLED_INTERACTIVE_IDLE_WAIT cpu_percent={cpu_percent:.3} cpu_seconds={cpu_secs:.3} wall_seconds={wall_secs:.3}"
    );
    assert!(
        cpu_percent < 1.0,
        "settled interactive wait_event must stay < 1% process CPU, measured {cpu_percent:.3}%"
    );
    let _ = renderer.destroy();
}
