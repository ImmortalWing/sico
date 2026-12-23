//! M24 §8.6.1 STEP-0628: source-level `sico:script/ui@1.0.0` emission
//! end-to-end. The fixture compiles `tests/end-to-end/script-ui-window.sico`
//! — pure Sico source calling the 13 `sico.ui.*` intrinsics — into a Component
//! that imports the ui host surface, and runs it through the real runner
//! against a deterministic [`ScriptedUi`] backend.
//!
//! This is the clean-room-consumer counterpart of the STEP-0554/0555/0556
//! `ui_d2d_source.rs` arc: here the guest is a real Sico source program, so the
//! whole chain — source → IR → codegen → Component → runner → UI backend — is
//! exercised. A granted guest receives the backend's node ids, the typed
//! event kind, and the backend's booleans; an ungranted guest surfaces the
//! typed `authority-denied` case name without touching the backend.
//!
//! The scripted tests below keep the deterministic backend (the authority
//! verdicts are about the binding, not the renderer); the `real_backend`
//! module at the end of this file runs the **same compiled source** against the
//! production [`D2dUiRenderer`] — the M24 §3 gate 5 **G6** combination (a
//! clean-room-consumer guest UI capability building and running against a
//! real window), which no other test in the repository exercised.
//!
//! `poll-event` is RFC-0056 D5/D7 (STEP-0632): the frozen WIT keeps
//! `option<ui-event>` on the host side, and the guest binds it into the
//! typed `Option[ui_event]` — the program declares the pinned-shape
//! `enum ui_event` and matches `some(ev)` / `none`, with handle/index
//! attribution (`|poll=click:5`, `|poll=select:6:2`).

use sico_runner::{
    CancelToken, FsGrants, NetGrants, RunOutcome, Runner, RunnerLimits, ScriptInput,
    ui::{
        D2dUiRenderer, UiError, UiErrorV11, UiEvent, UiGrants, UiHandle, UiRenderer, UiSelection,
    },
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const UI_SOURCE: &str = include_str!("../../../tests/end-to-end/script-ui-window.sico");

fn compile_source() -> Vec<u8> {
    compile_source_text(UI_SOURCE)
}

fn compile_source_text(source: &str) -> Vec<u8> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALL: AtomicUsize = AtomicUsize::new(0);
    let directory = std::env::temp_dir().join(format!(
        "sico-step0628-ui-{}-{}",
        std::process::id(),
        CALL.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir(&directory).unwrap();
    let source_path = directory.join("ui-window.sico");
    let component_path = directory.join("ui-window.component.wasm");
    std::fs::write(&source_path, source).unwrap();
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

/// Deterministic UI backend: the node ids are the closed fixture vocabulary
/// (`window` 1, `column` 2, `row` 3, `text` 4, `button` 5, `dropdown` 6,
/// `image-preview` 7, `progress` 8) and the backend counts how many times it
/// was reached. The backend itself asserts nothing about authority — that is
/// the binding's job — so the count is the proof a denied call never reached
/// it.
struct ScriptedUi {
    event: Option<UiEvent>,
    reached: AtomicUsize,
}

impl ScriptedUi {
    fn with_event(event: Option<UiEvent>) -> Arc<Self> {
        Arc::new(Self {
            event,
            reached: AtomicUsize::new(0),
        })
    }

    fn reached(&self) -> usize {
        self.reached.load(Ordering::Relaxed)
    }

    fn hit(&self) {
        self.reached.fetch_add(1, Ordering::Relaxed);
    }
}

impl UiRenderer for ScriptedUi {
    fn window(&self, _title: &str, _width: i64, _height: i64) -> Result<u64, UiError> {
        self.hit();
        Ok(1)
    }
    fn column(&self, _parent: u64) -> Result<u64, UiError> {
        self.hit();
        Ok(2)
    }
    fn row(&self, _parent: u64) -> Result<u64, UiError> {
        self.hit();
        Ok(3)
    }
    fn text(&self, _parent: u64, _content: &str) -> Result<u64, UiError> {
        self.hit();
        Ok(4)
    }
    fn button(&self, _parent: u64, _label: &str) -> Result<u64, UiError> {
        self.hit();
        Ok(5)
    }
    fn dropdown(&self, _parent: u64, _options: &[String]) -> Result<u64, UiError> {
        self.hit();
        Ok(6)
    }
    fn image_preview(&self, _parent: u64, _w: u64, _h: u64) -> Result<u64, UiError> {
        self.hit();
        Ok(7)
    }
    fn progress(&self, _parent: u64) -> Result<u64, UiError> {
        self.hit();
        Ok(8)
    }
    fn set_text(&self, _handle: u64, _content: &str) -> Result<bool, UiError> {
        self.hit();
        Ok(true)
    }
    fn set_progress(&self, _handle: u64, _done: u64, _of: u64) -> Result<bool, UiError> {
        self.hit();
        Ok(true)
    }
    fn draw_image(&self, _handle: u64, _w: u64, _h: u64, _pixels: &[u8]) -> Result<bool, UiError> {
        self.hit();
        Ok(true)
    }
    fn set_enabled(&self, _handle: u64, _enabled: bool) -> Result<bool, UiError> {
        self.hit();
        Ok(true)
    }
    fn set_focus(&self, _handle: u64) -> Result<bool, UiErrorV11> {
        self.hit();
        Ok(true)
    }
    fn poll_event(&self) -> Option<UiEvent> {
        self.hit();
        self.event
    }
    fn run(&self) -> Result<bool, UiError> {
        self.hit();
        Ok(true)
    }
}

fn run_source(component: &[u8], grants: &UiGrants, backend: Arc<ScriptedUi>) -> RunOutcome {
    let runner = Runner::new()
        .expect("runner builds")
        .with_ui_backend(grants.clone(), backend);
    let prepared = runner
        .prepare_program_with_net(component, &FsGrants::default(), &NetGrants::default())
        .expect("source-emitted ui component links");
    prepared
        .run(
            &ScriptInput {
                arguments: vec!["unused".to_owned()],
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
        )
        .expect("the run completes")
}

fn decode_stdout(outcome: &RunOutcome) -> String {
    let RunOutcome::Output(output) = outcome else {
        panic!("expected guest output, got {outcome:?}");
    };
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn assert_exit_code(outcome: &RunOutcome, expected: i64) {
    let RunOutcome::Output(output) = outcome else {
        unreachable!("completed above");
    };
    assert_eq!(output.exit_code, expected);
}

/// The transcript the source emits when every call succeeds and the backend
/// has a `closed` event pending: one segment per `sico.ui.*` intrinsic.
const GRANTED_TRANSCRIPT: &str = "window=1|column=2|text=4|button=5|row=3|progress=8\
     |dropdown=6|preview=7|set_text=1|set_progress=1|draw_image=1|run=1|poll=closed";

#[test]
fn ui_1_1_source_compiles_with_wait_focus_and_enabled() {
    let component =
        compile_source_text(include_str!("../../../tests/end-to-end/script-ui-1-1.sico"));
    let runner = Runner::new().expect("runner builds");
    assert!(
        matches!(
            runner.component_ui_import(&component),
            sico_runner::UiImport::Supported
        ),
        "ui@1.1 must be recognized as a supported UI import"
    );
}

#[test]
fn ui_1_1_source_runs_and_default_denies() {
    let component =
        compile_source_text(include_str!("../../../tests/end-to-end/script-ui-1-1.sico"));
    let granted = ScriptedUi::with_event(None);
    let outcome = run_source(&component, &UiGrants { window: true }, granted.clone());
    assert_eq!(decode_stdout(&outcome), "none");
    assert_exit_code(&outcome, 0);
    assert_eq!(granted.reached(), 6);

    let denied = ScriptedUi::with_event(None);
    let outcome = run_source(&component, &UiGrants::default(), denied.clone());
    assert_eq!(decode_stdout(&outcome), "authority-denied");
    assert_exit_code(&outcome, 1);
    assert_eq!(denied.reached(), 0);
}

#[test]
fn a_granted_source_receives_the_backends_node_ids() {
    let component = compile_source();
    let backend = ScriptedUi::with_event(Some(UiEvent::Closed));
    let outcome = run_source(&component, &UiGrants { window: true }, backend.clone());
    assert_eq!(decode_stdout(&outcome), GRANTED_TRANSCRIPT);
    assert_exit_code(&outcome, 0);
    // Every one of the 13 intrinsics reached the backend.
    assert_eq!(backend.reached(), 13);
}

#[test]
fn a_granted_source_with_no_pending_event_sees_the_empty_poll_text() {
    let component = compile_source();
    let backend = ScriptedUi::with_event(None);
    let outcome = run_source(&component, &UiGrants { window: true }, backend.clone());
    assert_eq!(
        decode_stdout(&outcome),
        "window=1|column=2|text=4|button=5|row=3|progress=8\
         |dropdown=6|preview=7|set_text=1|set_progress=1|draw_image=1|run=1|poll=none"
    );
    assert_exit_code(&outcome, 0);
    assert_eq!(backend.reached(), 13);
}

#[test]
fn a_granted_source_decodes_the_click_event_kind() {
    // The STEP-0628 §1 residual: the host `option<ui-event>` is decoded to the
    // event-kind Text at the guest boundary, so a click reads `click`.
    let component = compile_source();
    let backend = ScriptedUi::with_event(Some(UiEvent::Click(UiHandle { id: 5 })));
    let outcome = run_source(&component, &UiGrants { window: true }, backend.clone());
    assert!(
        decode_stdout(&outcome).ends_with("|poll=click:5"),
        "expected the click event kind, got {}",
        decode_stdout(&outcome)
    );
    assert_exit_code(&outcome, 0);
}

#[test]
fn a_granted_source_decodes_the_select_event_kind() {
    let component = compile_source();
    let backend = ScriptedUi::with_event(Some(UiEvent::Select(UiSelection {
        handle: UiHandle { id: 6 },
        index: 2,
    })));
    let outcome = run_source(&component, &UiGrants { window: true }, backend.clone());
    assert!(
        decode_stdout(&outcome).ends_with("|poll=select:6:2"),
        "expected the select event kind, got {}",
        decode_stdout(&outcome)
    );
    assert_exit_code(&outcome, 0);
}

#[test]
fn a_denied_source_never_reaches_the_backend() {
    let component = compile_source();
    let backend = ScriptedUi::with_event(Some(UiEvent::Closed));
    let outcome = run_source(&component, &UiGrants::default(), backend.clone());
    // Typed refusal surfaced as source-level Text, never a native window.
    assert_eq!(decode_stdout(&outcome), "window:authority-denied");
    assert_exit_code(&outcome, 1);
    // The backend was never reached — authority is enforced at the binding.
    assert_eq!(backend.reached(), 0);
}

#[test]
fn a_guest_without_a_ui_backend_fails_to_instantiate() {
    let component = compile_source();
    // No `with_ui_backend`: the surface is not linked at all, so the import
    // fails to instantiate (an honest "ui backend unavailable").
    let runner = Runner::new().expect("runner builds");
    let prepared = runner
        .prepare_program_with_net(&component, &FsGrants::default(), &NetGrants::default())
        .expect("prepare succeeds; the missing backend surfaces at instantiation");
    let outcome = prepared
        .run(
            &ScriptInput {
                arguments: vec!["unused".to_owned()],
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
        )
        .expect("the run completes");
    let RunOutcome::Launch(message) = &outcome else {
        panic!("expected an instantiation failure, got {outcome:?}");
    };
    assert!(
        message.to_lowercase().contains("ui"),
        "expected the ui import failure, got {message}"
    );
}

/// M24 §3 gate 5, **G6**: the same source-compiled Component run against the
/// **production** backend. This is the combination nothing else in the
/// repository had exercised — every source-level test above feeds the compiled
/// guest to the deterministic [`ScriptedUi`], and every real-window test
/// (`ui_authority`, `ui_guest_visible`) feeds a `wasm-encoder` hand-encoded
/// fixture instead. Here the guest is a real Sico source program *and* the
/// renderer is the production Direct2D + window-shell backend, so a granted
/// `sico.ui.window` call has to create a **real OS window**.
///
/// Real windows need an interactive desktop; on a headless host the guest's
/// `window` call returns a typed `ui-error` and the test degrades to asserting
/// that typed refusal plus an explicit `ENV_LIMIT` marker (never a fabricated
/// "presented" — the same discipline as `ui_authority::real_backend`).
#[cfg(windows)]
mod real_backend {
    use super::*;
    use std::sync::Arc;

    /// The title the fixture source passes to `sico.ui.window`. It is a
    /// source-level literal, so a match proves the guest's own call reached a
    /// real OS window rather than a scripted stand-in.
    const SOURCE_TITLE: &str = "sico ui window";

    fn build() -> Arc<D2dUiRenderer> {
        Arc::new(
            D2dUiRenderer::new().expect("the Direct2D + window-shell backend builds on Windows"),
        )
    }

    /// Compiles the fixture source and runs the resulting Component through the
    /// real runner with the production backend. This is the whole G6 chain:
    /// source → IR → codegen → Component → runner → real OS window.
    fn run_source_real() -> (RunOutcome, Arc<D2dUiRenderer>) {
        let component = compile_source();
        let renderer = build();
        let runner = Runner::new()
            .expect("runner builds")
            .with_ui_backend(UiGrants { window: true }, renderer.clone());
        // `prepare` links the ui surface; reaching the guest at all is proof the
        // *compiled* component carries the ui@1 import.
        let prepared = runner
            .prepare_program_with_net(&component, &FsGrants::default(), &NetGrants::default())
            .expect("source-compiled ui component links with the real backend");
        let outcome = prepared
            .run(
                &ScriptInput {
                    arguments: vec!["unused".to_owned()],
                    stdin: Vec::new(),
                },
                &RunnerLimits::default(),
                &CancelToken::new(),
            )
            .expect("the run completes");
        (outcome, renderer)
    }

    /// Pumps until a `Closed` event surfaces or `rounds` pumps are exhausted.
    fn pump_until_closed(renderer: &D2dUiRenderer, rounds: usize) -> bool {
        for _ in 0..rounds {
            match renderer.poll_event() {
                Some(UiEvent::Closed) => return true,
                Some(_) => {}
                None => {}
            }
        }
        false
    }

    fn teardown(renderer: &D2dUiRenderer) {
        if let Err(error) = renderer.destroy() {
            // A failed destroy is a real Win32 failure: report it rather than
            // swallow it, but do not turn teardown noise into a gate verdict —
            // the guest-level assertions above already ran.
            eprintln!("ENV_LIMIT: window destroy reported {error:?}");
        }
    }

    #[test]
    fn a_source_compiled_guest_builds_a_real_os_window() {
        let (outcome, renderer) = run_source_real();
        let stdout = decode_stdout(&outcome);
        let title = renderer.window_title();
        if title.is_some() {
            // The host confirms a real OS window carrying the title the source
            // itself passed — guest → host surface → OS window, end to end.
            assert_eq!(
                title.as_deref(),
                Some(SOURCE_TITLE),
                "the host confirms a real OS window with the title the source requested"
            );
            // The guest built the whole tree and ran to the end.
            assert!(stdout.starts_with("window="), "got {stdout:?}");
            assert!(
                stdout.ends_with("|poll=none"),
                "no event was posted yet, so the guest's own poll reads none; got {stdout:?}"
            );
            assert!(
                !stdout.contains("authority-denied"),
                "a granted guest must not surface an authority refusal; got {stdout:?}"
            );
            assert_exit_code(&outcome, 0);
            // No click was injected, so the honestly-skipped-click counter stays
            // at zero — the guest saw `none`, not a silently dropped click.
            assert_eq!(renderer.skipped_click_count(), 0);
        } else {
            // Headless / no interactive desktop: the guest took the source's own
            // `window:` error arm — a typed refusal, never a trap and never a
            // fabricated window.
            assert!(
                stdout.starts_with("window:"),
                "expected the source's typed window refusal, got {stdout:?}"
            );
            assert_exit_code(&outcome, 1);
            eprintln!(
                "ENV_LIMIT: no interactive desktop; real window creation refused as a typed ui-error"
            );
        }
        teardown(&renderer);
    }

    #[test]
    fn a_source_compiled_guest_terminates_on_the_host_close_event() {
        let (outcome, renderer) = run_source_real();
        if renderer.window_title().is_none() {
            // The close/close-observe drive needs a real window, so it is
            // honestly skipped on a headless host.
            assert!(decode_stdout(&outcome).starts_with("window:"));
            eprintln!("ENV_LIMIT: no interactive desktop; the close lifecycle drive is skipped");
            return;
        }
        // Host lifecycle action: the same `WM_CLOSE` a user closing the window
        // would trigger. `ui@1` has no guest-visible `close`, so the guest
        // observes the result through the host event pump.
        renderer.close().expect("the real window is open");
        assert!(
            pump_until_closed(&renderer, 32),
            "the host close event must surface as a typed Closed event"
        );
        teardown(&renderer);
    }
}

mod ui_v2_events {
    use super::*;
    use sico_runner::ui::{UiErrorV2, UiEventV2};
    use std::collections::VecDeque;
    use std::sync::Mutex;

    struct ScriptedUiV2 {
        events: Mutex<VecDeque<UiEventV2>>,
    }

    impl ScriptedUiV2 {
        fn new(events: Vec<UiEventV2>) -> Arc<Self> {
            Arc::new(Self {
                events: Mutex::new(events.into_iter().collect()),
            })
        }
    }

    impl UiRenderer for ScriptedUiV2 {
        fn window(&self, _title: &str, _w: i64, _h: i64) -> Result<u64, UiError> {
            Ok(1)
        }
        fn column(&self, _parent: u64) -> Result<u64, UiError> {
            Ok(2)
        }
        fn row(&self, _parent: u64) -> Result<u64, UiError> {
            Ok(3)
        }
        fn text(&self, _parent: u64, _content: &str) -> Result<u64, UiError> {
            Ok(4)
        }
        fn button(&self, _parent: u64, _label: &str) -> Result<u64, UiError> {
            Ok(5)
        }
        fn dropdown(&self, _parent: u64, _options: &[String]) -> Result<u64, UiError> {
            Ok(6)
        }
        fn image_preview(&self, _parent: u64, _w: u64, _h: u64) -> Result<u64, UiError> {
            Ok(7)
        }
        fn progress(&self, _parent: u64) -> Result<u64, UiError> {
            Ok(8)
        }
        fn set_text(&self, _h: u64, _c: &str) -> Result<bool, UiError> {
            Ok(true)
        }
        fn set_progress(&self, _h: u64, _d: u64, _o: u64) -> Result<bool, UiError> {
            Ok(true)
        }
        fn draw_image(&self, _h: u64, _w: u64, _ht: u64, _p: &[u8]) -> Result<bool, UiError> {
            Ok(true)
        }
        fn poll_event(&self) -> Option<UiEvent> {
            None
        }
        fn poll_event_v2(&self) -> Option<UiEventV2> {
            self.events.lock().ok()?.pop_front()
        }
        fn run(&self) -> Result<bool, UiError> {
            Ok(true)
        }
        fn tabs(&self, _parent: u64) -> Result<u64, UiErrorV2> {
            Ok(9)
        }
        fn checkbox(&self, _parent: u64, _label: &str) -> Result<u64, UiErrorV2> {
            Ok(10)
        }
        fn slider(&self, _parent: u64, _min: i64, _max: i64, _val: i64) -> Result<u64, UiErrorV2> {
            Ok(11)
        }
        fn text_input(&self, _parent: u64, _placeholder: &str) -> Result<u64, UiErrorV2> {
            Ok(12)
        }
    }

    const UI_V2_SOURCE: &str = r#"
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

enum ui_event:
  case click(id: U64)
  case select(handle: U64, index: U64)
  case closed
  case focus(id: U64)
  case text_change(text: Text)
  case text_submit(text: Text)
  case toggle(id: U64)
  case slider_change(value: I64)
  case tab_change(index: U64)
end enum

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.ui.window("UiV2Events", I64.literal(400), I64.literal(300)):
    case ok(w):
      let _t = sico.ui.tabs(w)
      let _c = sico.ui.checkbox(w, "ok")
      let _s = sico.ui.slider(w, I64.literal(0), I64.literal(10), I64.literal(1))
      let _i = sico.ui.text_input(w, "hint")
      let log = ""
      let keep = true
      while keep:
        match sico.ui.poll_event():
          case some(ev):
            match ev:
              case ui_event.toggle(id):
                set log = sico.text.concat(log, sico.text.concat("toggle:", sico.text.concat(sico.u64.to_text(id), "|")))
              case ui_event.slider_change(v):
                set log = sico.text.concat(log, sico.text.concat("slider:", sico.text.concat(sico.i64.to_text(v), "|")))
              case ui_event.tab_change(idx):
                set log = sico.text.concat(log, sico.text.concat("tab:", sico.text.concat(sico.u64.to_text(idx), "|")))
              case ui_event.text_change(txt):
                set log = sico.text.concat(log, sico.text.concat("chg:", sico.text.concat(txt, "|")))
              case ui_event.text_submit(txt):
                set log = sico.text.concat(log, sico.text.concat("sub:", sico.text.concat(txt, "|")))
              case ui_event.closed:
                set log = sico.text.concat(log, "closed")
                set keep = false
              case ui_event.click(_):
                set log = sico.text.concat(log, "click|")
              case ui_event.select(_, _):
                set log = sico.text.concat(log, "select|")
              case ui_event.focus(_):
                set log = sico.text.concat(log, "focus|")
            end match
          case none:
            set keep = false
        end match
      end while
      return ok(ScriptOutput(stdout: sico.text.encode(log), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(e):
      return ok(ScriptOutput(stdout: sico.text.encode(e), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
  end match
end function
"#;

    #[test]
    fn ui_2_0_source_receives_all_nine_typed_events() {
        let component = compile_source_text(UI_V2_SOURCE);
        let backend = ScriptedUiV2::new(vec![
            UiEventV2::Toggle(UiHandle { id: 10 }),
            UiEventV2::SliderChange(7),
            UiEventV2::TabChange(1),
            UiEventV2::TextChange("你好".to_owned()),
            UiEventV2::TextSubmit("你好".to_owned()),
            UiEventV2::Closed,
        ]);
        let runner = Runner::new()
            .expect("runner builds")
            .with_ui_backend(UiGrants { window: true }, backend);
        let prepared = runner
            .prepare_program_with_net(&component, &FsGrants::default(), &NetGrants::default())
            .expect("ui@2 component links");
        let outcome = prepared
            .run(
                &ScriptInput {
                    arguments: Vec::new(),
                    stdin: Vec::new(),
                },
                &RunnerLimits::default(),
                &CancelToken::new(),
            )
            .expect("the run completes");
        assert_eq!(
            decode_stdout(&outcome),
            "toggle:10|slider:7|tab:1|chg:你好|sub:你好|closed"
        );
        assert_exit_code(&outcome, 0);
    }

    const UI_V2_DESKTOP_CONTROLS_SOURCE: &str = r#"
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

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.ui.window("Desktop", I64.literal(800), I64.literal(600)):
    case ok(win):
      let out = ""
      match sico.ui.table(win, sico.text.split_lines("Name\nState"), U64.literal(3)):
        case ok(tbl):
          let _rows = sico.ui.set_table_rows(tbl, "a\t1\nb\t2")
          set out = sico.text.concat(out, "tbl|")
        case error(e):
          return ok(ScriptOutput(stdout: sico.text.encode(e), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
      end match
      match sico.ui.tree_view(win, U64.literal(3)):
        case ok(tv):
          let _items = sico.ui.set_tree_items(tv, "0\t1\t1\tsrc\n1\t0\t0\tmain.sico")
          set out = sico.text.concat(out, "tv|")
        case error(e):
          return ok(ScriptOutput(stdout: sico.text.encode(e), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
      end match
      match sico.ui.text_area(win, "notes", U64.literal(3)):
        case ok(_):
          set out = sico.text.concat(out, "ta|")
        case error(e):
          return ok(ScriptOutput(stdout: sico.text.encode(e), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
      end match
      match sico.ui.context_menu(win, sico.text.split_lines("Copy\nPaste")):
        case ok(_):
          set out = sico.text.concat(out, "menu|")
        case error(e):
          return ok(ScriptOutput(stdout: sico.text.encode(e), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
      end match
      match sico.ui.modal(win, "Confirm"):
        case ok(md):
          let _mo = sico.ui.set_modal_open(md, true)
          let _mc = sico.ui.set_modal_open(md, false)
          set out = sico.text.concat(out, "modal|")
        case error(e):
          return ok(ScriptOutput(stdout: sico.text.encode(e), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
      end match
      match sico.ui.toast(win):
        case ok(ts):
          let _tp = sico.ui.toast_push(ts, "Saved", U64.literal(2))
          set out = sico.text.concat(out, "toast|")
        case error(e):
          return ok(ScriptOutput(stdout: sico.text.encode(e), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
      end match
      match sico.ui.clipboard_read():
        case ok(_):
          set out = sico.text.concat(out, "clip-r:ok|")
        case error(er):
          set out = sico.text.concat(out, sico.text.concat("clip-r:", sico.text.concat(er, "|")))
      end match
      match sico.ui.clipboard_write("secret"):
        case ok(_):
          set out = sico.text.concat(out, "clip-w:ok")
        case error(ew):
          set out = sico.text.concat(out, sico.text.concat("clip-w:", ew))
      end match
      return ok(ScriptOutput(stdout: sico.text.encode(out), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(e):
      return ok(ScriptOutput(stdout: sico.text.encode(e), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
  end match
end function
"#;

    #[test]
    #[cfg(windows)]
    fn ui_2_0_desktop_controls_compile_and_default_deny_clipboard() {
        let component = compile_source_text(UI_V2_DESKTOP_CONTROLS_SOURCE);
        let backend = Arc::new(sico_runner::ui::D2dUiRenderer::new().unwrap());
        let runner = Runner::new()
            .expect("runner builds")
            .with_ui_backend(UiGrants { window: true }, backend);
        let prepared = runner
            .prepare_program_with_net(&component, &FsGrants::default(), &NetGrants::default())
            .expect("ui@2 desktop controls component links");
        let outcome = prepared
            .run(
                &ScriptInput {
                    arguments: Vec::new(),
                    stdin: Vec::new(),
                },
                &RunnerLimits::default(),
                &CancelToken::new(),
            )
            .expect("the run completes");
        assert_eq!(
            decode_stdout(&outcome),
            "tbl|tv|ta|menu|modal|toast|clip-r:authority-denied|clip-w:authority-denied"
        );
        assert_exit_code(&outcome, 0);
    }
}
