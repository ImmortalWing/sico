//! The guest-visible `sico:script/ui@1.0.0` host-provider binding (RFC-0052
//! §2/§3 as re-homed by [Amendment A1], paired with ADR-0018).
//!
//! This module is the #5 **binding / authority-refusal layer**: it registers
//! the closed v0 UI surface into the component [`Linker`](wasmtime::component::Linker)
//! and gates *every* call on the default-deny UI capability before any
//! renderer effect. The granted window/frame/event behaviour is delegated to a
//! [`UiRenderer`] backend — the ADR-0018 isolated renderer adapter (#4), which
//! is **not** available on this host (the Direct2D/DirectWrite offline-binding
//! external door recorded in STEP-0330 §5). Consequently:
//!
//! - with no backend present, `ui@1` is not advertised at all (the runner does
//!   not call [`link_ui`]), so a guest importing it fails to instantiate — an
//!   honest "UI host backend unavailable" launch failure, never a faked frame;
//! - with a backend present but no grant, every `result`-returning call yields
//!   the typed `authority-denied` discriminant and `poll-event` yields `none`,
//!   and the renderer is never touched.
//!
//! Error texts never cross into the guest: every refusal is one typed
//! `ui-error` discriminant. Real render-frame evidence stays gated on #4.
//!
//! [Amendment A1]: ../../../docs/rfc/RFC-0052-amendment-A1-host-provider-ui-surface.md

use std::sync::Arc;

use sico_ui_renderer_d2d::Hit;
use sico_ui_renderer_d2d::UiBackendError;
use sico_ui_renderer_d2d::events::WindowEvent;
use sico_ui_renderer_d2d::layout::compute as layout_compute;
use sico_ui_renderer_d2d::tree::UiTree;
use sico_ui_renderer_d2d::windowed::WindowedUiBackend;
use wasmtime::component::{ComponentType, Lift, Lower};

use crate::RunState;

/// The versioned host-provider import this module links (RFC-0052 A1 §2).
pub const UI_INTERFACE: &str = "sico:script/ui@1.0.0";
pub const UI_INTERFACE_V1_1: &str = "sico:script/ui@1.1.0";
pub const UI_INTERFACE_V2: &str = "sico:script/ui@2.0.0";

/// RFC-0052 §3 typed refusal set, in WIT declaration order (append-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum UiError {
    /// The handle does not name a live node.
    #[component(name = "unknown-handle")]
    UnknownHandle,
    /// The handle names a node that cannot parent the requested child.
    #[component(name = "wrong-parent-kind")]
    WrongParentKind,
    /// A declared node-count / tree-depth / queue budget limit+1 case.
    #[component(name = "limit")]
    Limit,
    /// An operation that needs a window ran with none open.
    #[component(name = "no-window")]
    NoWindow,
    /// The event queue is at its declared cap (events coalesce, never drop).
    #[component(name = "event-overflow")]
    EventOverflow,
    /// The default-deny UI capability was not granted (ADR-0018 §4).
    #[component(name = "authority-denied")]
    AuthorityDenied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum UiErrorV11 {
    #[component(name = "unknown-handle")]
    UnknownHandle,
    #[component(name = "wrong-parent-kind")]
    WrongParentKind,
    #[component(name = "limit")]
    Limit,
    #[component(name = "no-window")]
    NoWindow,
    #[component(name = "event-overflow")]
    EventOverflow,
    #[component(name = "authority-denied")]
    AuthorityDenied,
    #[component(name = "not-enabled")]
    NotEnabled,
    #[component(name = "wrong-role")]
    WrongRole,
}

impl From<UiError> for UiErrorV11 {
    fn from(error: UiError) -> Self {
        match error {
            UiError::UnknownHandle => Self::UnknownHandle,
            UiError::WrongParentKind => Self::WrongParentKind,
            UiError::Limit => Self::Limit,
            UiError::NoWindow => Self::NoWindow,
            UiError::EventOverflow => Self::EventOverflow,
            UiError::AuthorityDenied => Self::AuthorityDenied,
        }
    }
}

/// Append-only `ui-error` set for `sico:script/ui@2.0.0` (RFC-0065 §S5,
/// wire order `0..=10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum UiErrorV2 {
    #[component(name = "unknown-handle")]
    UnknownHandle,
    #[component(name = "wrong-parent-kind")]
    WrongParentKind,
    #[component(name = "limit")]
    Limit,
    #[component(name = "no-window")]
    NoWindow,
    #[component(name = "event-overflow")]
    EventOverflow,
    #[component(name = "authority-denied")]
    AuthorityDenied,
    #[component(name = "not-enabled")]
    NotEnabled,
    #[component(name = "out-of-range")]
    OutOfRange,
    #[component(name = "text-too-long")]
    TextTooLong,
    #[component(name = "wrong-role")]
    WrongRole,
    #[component(name = "closed-overlay")]
    ClosedOverlay,
}

impl From<UiError> for UiErrorV2 {
    fn from(error: UiError) -> Self {
        match error {
            UiError::UnknownHandle => Self::UnknownHandle,
            UiError::WrongParentKind => Self::WrongParentKind,
            UiError::Limit => Self::Limit,
            UiError::NoWindow => Self::NoWindow,
            UiError::EventOverflow => Self::EventOverflow,
            UiError::AuthorityDenied => Self::AuthorityDenied,
        }
    }
}

impl From<UiErrorV11> for UiErrorV2 {
    fn from(error: UiErrorV11) -> Self {
        match error {
            UiErrorV11::UnknownHandle => Self::UnknownHandle,
            UiErrorV11::WrongParentKind => Self::WrongParentKind,
            UiErrorV11::Limit => Self::Limit,
            UiErrorV11::NoWindow => Self::NoWindow,
            UiErrorV11::EventOverflow => Self::EventOverflow,
            UiErrorV11::AuthorityDenied => Self::AuthorityDenied,
            UiErrorV11::NotEnabled => Self::NotEnabled,
            UiErrorV11::WrongRole => Self::WrongRole,
        }
    }
}

fn fold_error_v2(error: UiBackendError) -> UiErrorV2 {
    match error {
        UiBackendError::UnknownHandle => UiErrorV2::UnknownHandle,
        UiBackendError::WrongParentKind => UiErrorV2::WrongParentKind,
        UiBackendError::InvalidArgument {
            which:
                "slider-range" | "slider-value" | "tab-index" | "scroll-viewport" | "text-role"
                | "badge-tone" | "radio-index" | "spacer-size" | "theme-name" | "split-width",
        } => UiErrorV2::OutOfRange,
        UiBackendError::Limit { .. } | UiBackendError::InvalidArgument { .. } => UiErrorV2::Limit,
        UiBackendError::NoWindow
        | UiBackendError::UnsupportedPlatform
        | UiBackendError::RenderFailed { .. } => UiErrorV2::NoWindow,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift)]
#[component(enum)]
#[repr(u8)]
pub enum UiRole {
    #[component(name = "primary")]
    Primary,
    #[component(name = "secondary")]
    Secondary,
}

/// One opaque UI node handle (RFC-0052 §2 `record UiHandle { id: U64 }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct UiHandle {
    /// The Host-assigned node identity; opaque to the guest.
    #[component(name = "id")]
    pub id: u64,
}

/// The payload of a `select` event (RFC-0052 §2 `select(handle, index)`).
/// Wasmtime's `variant` derive permits at most one unnamed field per case, so
/// the two case payloads are packaged into this record — an ABI realization
/// detail; the event still carries exactly the handle and the selected index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lower)]
#[component(record)]
pub struct UiSelection {
    /// The dropdown node that changed.
    #[component(name = "handle")]
    pub handle: UiHandle,
    /// The zero-based selected option index.
    #[component(name = "index")]
    pub index: u64,
}

/// One delivered UI event (RFC-0052 §2 `poll-event` variant).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lower)]
#[component(variant)]
pub enum UiEvent {
    /// A pointer click on `handle`.
    #[component(name = "click")]
    Click(UiHandle),
    /// A dropdown selection carrying the handle and the selected index.
    #[component(name = "select")]
    Select(UiSelection),
    /// The window closed; terminates the app deterministically.
    #[component(name = "closed")]
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lower)]
#[component(variant)]
pub enum UiEventV11 {
    #[component(name = "click")]
    Click(UiHandle),
    #[component(name = "select")]
    Select(UiSelection),
    #[component(name = "closed")]
    Closed,
    #[component(name = "focus")]
    Focus(UiHandle),
}

impl From<UiEvent> for UiEventV11 {
    fn from(event: UiEvent) -> Self {
        match event {
            UiEvent::Click(handle) => Self::Click(handle),
            UiEvent::Select(selection) => Self::Select(selection),
            UiEvent::Closed => Self::Closed,
        }
    }
}

/// Append-only `ui-event` variant for `sico:script/ui@2.0.0` (RFC-0065 §S4,
/// wire order `0..=8`).
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lower)]
#[component(variant)]
pub enum UiEventV2 {
    #[component(name = "click")]
    Click(UiHandle),
    #[component(name = "select")]
    Select(UiSelection),
    #[component(name = "closed")]
    Closed,
    #[component(name = "focus")]
    Focus(UiHandle),
    #[component(name = "text-change")]
    TextChange(String),
    #[component(name = "text-submit")]
    TextSubmit(String),
    #[component(name = "toggle")]
    Toggle(UiHandle),
    #[component(name = "slider-change")]
    SliderChange(i64),
    #[component(name = "tab-change")]
    TabChange(u64),
}

impl From<UiEventV11> for UiEventV2 {
    fn from(event: UiEventV11) -> Self {
        match event {
            UiEventV11::Click(handle) => Self::Click(handle),
            UiEventV11::Select(selection) => Self::Select(selection),
            UiEventV11::Closed => Self::Closed,
            UiEventV11::Focus(handle) => Self::Focus(handle),
        }
    }
}

/// The default-deny UI capability grant (ADR-0018 §4, RFC-0052 A1 §2).
///
/// The default (`window: false`) means the capability is not granted and every
/// call fails closed with `authority-denied`. It composes no capture, input,
/// clipboard, credential or process authority; file open/save stay separate
/// least-privilege file capabilities.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UiGrants {
    /// True only when the UI capability is explicitly granted for this run.
    pub window: bool,
}

impl UiGrants {
    /// True when the UI capability is granted (calls may reach the backend).
    #[must_use]
    pub fn allows(&self) -> bool {
        self.window
    }
}

/// The ADR-0018 renderer-backend seam (#4): the granted window/frame/event
/// behaviour the binding delegates to. The production implementation is the
/// isolated Direct2D/DirectWrite adapter crate, which is externally gated on
/// this host; a deterministic test double exercises the binding/authority
/// wiring without claiming any real frame support.
pub trait UiRenderer: Send + Sync {
    /// Opens a top-level window; returns its node handle.
    fn window(&self, title: &str, width: i64, height: i64) -> Result<u64, UiError>;
    /// Adds a column layout panel under `parent`.
    fn column(&self, parent: u64) -> Result<u64, UiError>;
    /// Adds a row layout panel under `parent`.
    fn row(&self, parent: u64) -> Result<u64, UiError>;
    /// Adds a text node under `parent`.
    fn text(&self, parent: u64, content: &str) -> Result<u64, UiError>;
    /// Adds a button under `parent`.
    fn button(&self, parent: u64, label: &str) -> Result<u64, UiError>;
    fn button_role(&self, parent: u64, label: &str, _role: UiRole) -> Result<u64, UiError> {
        self.button(parent, label)
    }
    /// Adds a dropdown with `options` under `parent`.
    fn dropdown(&self, parent: u64, options: &[String]) -> Result<u64, UiError>;
    /// Adds an image-preview node whose **box** is `width`×`height` under
    /// `parent`. The box is fixed here; a later `draw_image` only supplies the
    /// payload and never rewrites it (STEP-0717).
    fn image_preview(&self, parent: u64, width: u64, height: u64) -> Result<u64, UiError>;
    /// Adds a progress node under `parent`.
    fn progress(&self, parent: u64) -> Result<u64, UiError>;
    /// Replaces a text node's content.
    fn set_text(&self, handle: u64, content: &str) -> Result<bool, UiError>;
    /// Sets a progress node's `done`/`of` position.
    fn set_progress(&self, handle: u64, done: u64, of: u64) -> Result<bool, UiError>;
    /// Blits an RFC-0041 BGRA8 buffer into an image-preview node. `width`×
    /// `height` is the **payload** size (its byte length must equal
    /// `width*height*4` exactly); the node's declared box is never rewritten
    /// and the payload is drawn aspect-fit inside it (STEP-0717).
    fn draw_image(
        &self,
        handle: u64,
        width: u64,
        height: u64,
        pixels: &[u8],
    ) -> Result<bool, UiError>;
    fn set_enabled(&self, _handle: u64, _enabled: bool) -> Result<bool, UiError> {
        Err(UiError::WrongParentKind)
    }
    fn set_focus(&self, _handle: u64) -> Result<bool, UiErrorV11> {
        Err(UiErrorV11::WrongParentKind)
    }
    /// Pumps the OS event queue once; `None` when no event is pending.
    fn poll_event(&self) -> Option<UiEvent>;
    /// Blocks for at most `timeout_ms` milliseconds for the next event, then
    /// returns it. `timeout_ms = 0` is exactly one non-blocking pump,
    /// identical to [`Self::poll_event`].
    ///
    /// The wait is **bounded and non-spinning** (the interactive shell blocks
    /// in `MsgWaitForMultipleObjects` until a message arrives or the deadline
    /// elapses — no busy-poll, no fixed timer), so an idle interactive guest
    /// burns near-zero CPU and no fuel while waiting.
    ///
    /// The default implementation is the non-blocking pump: a backend without
    /// a blocking message queue degrades to [`Self::poll_event`], preserving
    /// the `option<ui-event>` contract (never a fabricated event, never a
    /// host-side spin the backend cannot bound).
    fn wait_event(&self, _timeout_ms: u64) -> Option<UiEvent> {
        self.poll_event()
    }
    fn poll_event_v11(&self) -> Option<UiEventV11> {
        self.poll_event().map(UiEventV11::from)
    }
    fn wait_event_v11(&self, timeout_ms: u64) -> Option<UiEventV11> {
        self.wait_event(timeout_ms).map(UiEventV11::from)
    }
    fn poll_event_v2(&self) -> Option<UiEventV2> {
        self.poll_event_v11().map(UiEventV2::from)
    }
    fn wait_event_v2(&self, timeout_ms: u64) -> Option<UiEventV2> {
        self.wait_event_v11(timeout_ms).map(UiEventV2::from)
    }
    /// Presents one frame (a pure function of UI state, ADR-0018 §3).
    fn run(&self) -> Result<bool, UiError>;
    /// Reads back the last presented offscreen frame as `(width, height, bgra8)`.
    fn read_presented_frame(&self) -> Result<(u32, u32, Vec<u8>), UiError> {
        Err(UiError::NoWindow)
    }
    // --- ui@2.0.0 extended widget primitives (RFC-0065 §S4) ---
    fn card(&self, _parent: u64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn divider(&self, _parent: u64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn checkbox(&self, _parent: u64, _label: &str) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn toggle(&self, _parent: u64, _label: &str) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn slider(&self, _parent: u64, _min: i64, _max: i64, _value: i64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn text_input(&self, _parent: u64, _placeholder: &str) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn scroll(&self, _parent: u64, _width: i64, _height: i64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn tabs(&self, _parent: u64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn set_text_v2(&self, handle: u64, content: &str) -> Result<bool, UiErrorV2> {
        self.set_text(handle, content).map_err(UiErrorV2::from)
    }
    fn set_checked(&self, _handle: u64, _checked: bool) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn set_value(&self, _handle: u64, _value: i64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn set_scroll_offset(&self, _handle: u64, _x: u64, _y: u64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn set_active_tab(&self, _handle: u64, _index: u64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn set_text_role(&self, _handle: u64, _role: u64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn badge(&self, _parent: u64, _label: &str, _tone: u64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn radio_group(&self, _parent: u64, _options: &[String]) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn set_selected(&self, _handle: u64, _index: u64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn spacer(&self, _parent: u64, _size: i64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn set_theme(&self, _name: &str) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::OutOfRange)
    }
    fn split(&self, _parent: u64, _left_width: i64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn nav_list(&self, _parent: u64, _items: &[String]) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn table(
        &self,
        _parent: u64,
        _columns: &[String],
        _visible_rows: u64,
    ) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn set_table_rows(&self, _handle: u64, _rows_tsv: &str) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn tree_view(&self, _parent: u64, _visible_rows: u64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn set_tree_items(&self, _handle: u64, _items_spec: &str) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn text_area(&self, _parent: u64, _placeholder: &str, _rows: u64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn context_menu(&self, _parent: u64, _options: &[String]) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn open_context_menu(&self, _handle: u64, _x: i64, _y: i64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn modal(&self, _parent: u64, _title: &str) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn set_modal_open(&self, _handle: u64, _open: bool) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn toast(&self, _parent: u64) -> Result<u64, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn toast_push(&self, _handle: u64, _message: &str, _tone: u64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn toast_clear(&self, _handle: u64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::WrongParentKind)
    }
    fn set_window_title(&self, _title: &str) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn set_window_state(&self, _state: u64) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn tray_set(&self, _tooltip: &str) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn tray_clear(&self) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::NoWindow)
    }
    fn clipboard_read(&self) -> Result<String, UiErrorV2> {
        Err(UiErrorV2::AuthorityDenied)
    }
    fn clipboard_write(&self, _text: &str) -> Result<bool, UiErrorV2> {
        Err(UiErrorV2::AuthorityDenied)
    }
    fn take_dropped_files(&self) -> Result<String, UiErrorV2> {
        Ok(String::new())
    }
}

/// The production [`UiRenderer`] backend: the isolated Direct2D renderer core
/// (STEP-0338) composed with the real OS window shell and event pump
/// (STEP-0577) through [`WindowedUiBackend`]. The runner holds it behind the
/// default-deny [`guarded`] gate, so it is **never touched without a grant**;
/// authority is not part of this type (ADR-0018 §4).
///
/// Error mapping: the renderer's [`UiBackendError`] is folded into the closed
/// guest `ui-error` set. The v0 `ui-error` enum has **no** render-failure
/// discriminant (RFC-0052 §3), so a window-creation / present / unsupported
/// failure collapses to the typed `no-window` refusal and an invalid argument
/// collapses to `limit` — never a panic, never a silently swallowed failure.
/// This collapse is the only honest option in the closed set; a dedicated
/// `render-failed` discriminant would need a WIT append (out of scope here).
#[derive(Default)]
struct PresentationState {
    overlay: sico_ui_renderer_d2d::presentation::PresentationOverlay,
    pending: std::collections::VecDeque<UiEventV11>,
    dragging_slider: Option<u64>,
    dropped_files: Vec<String>,
}

fn slider_value_at_x(min: i64, max: i64, rect: sico_ui_renderer_d2d::layout::Rect, x: i32) -> i64 {
    let frac = ((x as f32 - rect.x) / rect.width).clamp(0.0, 1.0);
    let value = min + ((max - min) as f64 * f64::from(frac)).round() as i64;
    value.clamp(min, max)
}

pub struct D2dUiRenderer {
    backend: WindowedUiBackend,
    presentation: std::sync::Mutex<PresentationState>,
    /// Number of coordinate clicks skipped because no node handle could be
    /// resolved (STEP-0585). This is the host-side observable for the honest
    /// "click happened but cannot map to a handle" gap: a skipped click is
    /// distinguishable from "no event was pending", even though the closed
    /// `ui@1` contract cannot carry it as a typed refusal.
    skipped_click_count: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for D2dUiRenderer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("D2dUiRenderer")
            .field("backend", &self.backend)
            .field(
                "skipped_click_count",
                &self
                    .skipped_click_count
                    .load(std::sync::atomic::Ordering::Relaxed),
            )
            .finish_non_exhaustive()
    }
}

impl D2dUiRenderer {
    /// Builds the production Direct2D + window-shell backend.
    ///
    /// On a non-Windows host the renderer refuses (`UnsupportedPlatform`),
    /// folded to the typed `no-window`; the runner must then fall back to not
    /// advertising `ui@1` at all (an honest "UI backend unavailable").
    ///
    /// # Errors
    ///
    /// Returns [`UiError`] when the platform cannot provide a UI backend.
    pub fn new() -> Result<Self, UiError> {
        Self::with_presentation_mode(sico_ui_renderer_d2d::shell::PresentationMode::Headless)
    }

    pub fn with_presentation_mode(
        mode: sico_ui_renderer_d2d::shell::PresentationMode,
    ) -> Result<Self, UiError> {
        Self::with_presentation_and_motion(
            mode,
            sico_ui_renderer_d2d::shell::MotionConfig {
                motion_enabled: mode == sico_ui_renderer_d2d::shell::PresentationMode::Interactive,
            },
        )
    }

    pub fn with_presentation_and_motion(
        mode: sico_ui_renderer_d2d::shell::PresentationMode,
        motion: sico_ui_renderer_d2d::shell::MotionConfig,
    ) -> Result<Self, UiError> {
        WindowedUiBackend::with_presentation_and_motion(mode, motion)
            .map(|backend| Self {
                backend,
                presentation: std::sync::Mutex::new(PresentationState::default()),
                skipped_click_count: std::sync::atomic::AtomicU64::new(0),
            })
            .map_err(fold_error)
    }

    #[must_use]
    pub fn presentation_mode(&self) -> sico_ui_renderer_d2d::shell::PresentationMode {
        self.backend.presentation_mode()
    }

    #[must_use]
    pub fn motion_config(&self) -> sico_ui_renderer_d2d::shell::MotionConfig {
        self.backend.motion_config()
    }

    #[must_use]
    pub fn reduced_motion(&self) -> bool {
        self.backend.reduced_motion()
    }

    #[must_use]
    pub fn is_motion_active(&self) -> bool {
        self.backend.is_motion_active()
    }

    pub fn overlay_snapshot(
        &self,
    ) -> Result<sico_ui_renderer_d2d::presentation::PresentationOverlay, UiError> {
        self.backend.overlay_snapshot().map_err(fold_error)
    }

    #[doc(hidden)]
    pub fn post_raw_message_for_test(
        &self,
        message: sico_ui_renderer_d2d::events::RawMessage,
    ) -> Result<(), UiError> {
        self.backend
            .post_raw_message_for_test(message)
            .map_err(fold_error)
    }

    #[doc(hidden)]
    pub fn set_reduced_motion_for_test(&self, reduced: bool) -> Result<(), UiError> {
        self.backend
            .set_reduced_motion_for_test(reduced)
            .map_err(fold_error)
    }

    /// The title of the open window, if a real window was created.
    ///
    /// This is the host-side audit affordance the e2e tests use to prove the
    /// guest's `window` call reached a real OS window; it is **not** a guest
    /// contract member.
    #[must_use]
    pub fn window_title(&self) -> Option<String> {
        self.backend.window_title()
    }

    /// The number of coordinate clicks that could not be resolved to a node
    /// handle and were therefore honestly skipped (STEP-0585).
    ///
    /// This is the host-side observable for the "click happened but cannot map
    /// to a handle" gap: a real click that was ignored increments this counter,
    /// so a caller (test, audit) can distinguish it from "no event was pending"
    /// (`poll_event` returned `None` with a zero count). It is **not** a guest
    /// contract member.
    #[must_use]
    pub fn skipped_click_count(&self) -> u64 {
        self.skipped_click_count
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Posts a `WM_CLOSE` so the window closes deterministically.
    ///
    /// Host-side lifecycle affordance (not guest-visible); the guest's app
    /// loop observes the resulting `closed` event through `poll-event`.
    ///
    /// # Errors
    ///
    /// Returns [`UiError::NoWindow`] when no window exists.
    pub fn close(&self) -> Result<(), UiError> {
        self.backend.close().map_err(fold_error)
    }

    /// Destroys the window; idempotent.
    ///
    /// # Errors
    ///
    /// Returns [`UiError::NoWindow`] when no window exists.
    pub fn destroy(&self) -> Result<(), UiError> {
        self.backend.destroy().map_err(fold_error)
    }
}

/// Folds the renderer's typed failures into the closed guest `ui-error` set.
fn fold_error(error: UiBackendError) -> UiError {
    match error {
        UiBackendError::UnknownHandle => UiError::UnknownHandle,
        UiBackendError::WrongParentKind => UiError::WrongParentKind,
        UiBackendError::Limit { .. } => UiError::Limit,
        // A range violation (e.g. an out-of-range window size) is a declared
        // constraint, folded onto the `limit` refusal.
        UiBackendError::InvalidArgument { .. } => UiError::Limit,
        // A window-creation / present / unsupported-platform failure has no
        // guest discriminant; it is an explicit typed `no-window` refusal
        // (documented collapse, never a panic or a silent swallow).
        UiBackendError::NoWindow
        | UiBackendError::UnsupportedPlatform
        | UiBackendError::RenderFailed { .. } => UiError::NoWindow,
    }
}

/// The honest classification of one pumped [`WindowEvent`] that is **not** a
/// coordinate click (STEP-0597).
///
/// Returns the `ui@1` event to deliver, if any. A `Closed` maps to the
/// `closed` variant. A `Resized`/`Paint` is a window-lifecycle notification
/// with no `ui@1` variant (it drives a re-render and never crosses the
/// boundary). A coordinate `Clicked` is **not** classified here: it needs the
/// layout to resolve a handle, so [`route_click_event`] owns it.
fn classify_window_event(event: WindowEvent) -> Option<UiEvent> {
    match event {
        WindowEvent::Closed => Some(UiEvent::Closed),
        WindowEvent::Clicked { .. }
        | WindowEvent::LeftButtonUp { .. }
        | WindowEvent::PointerMoved { .. }
        | WindowEvent::PointerLeft
        | WindowEvent::Resized { .. }
        | WindowEvent::Paint
        | WindowEvent::KeyDown { .. }
        | WindowEvent::CharInput(_)
        | WindowEvent::MouseWheel { .. }
        | WindowEvent::RightClicked { .. }
        | WindowEvent::ImeCompose(_)
        | WindowEvent::ImeCommit(_)
        | WindowEvent::FilesDropped(_)
        | WindowEvent::TrayActivated
        | WindowEvent::ClipboardShortcut(_)
        | WindowEvent::FocusLost => None,
    }
}

/// Routes one client-coordinate click to a `ui@1` event (STEP-0597).
///
/// This is the host-side point→handle hit-testing seam: it lays the tree out
/// at the current client size and hit-tests the point. A click is **never
/// fabricated** into a `click(handle)` — the handle comes from the layout.
///
/// Return value:
/// - `Ok(Some(event))` delivers `click(handle)` for a node hit. The handle is
///   the **deepest** node under the point: a child/leaf resolves to itself, a
///   point in a container but in no child (e.g. the sibling gap) resolves to
///   the container, and a point in the window padding resolves to
///   `Hit::Node(root)`. `Node(root)` is the correct attribution when the point
///   is inside the window but under **no** child node — it is **not** the
///   STEP-0585 "attribute any click to the root" behaviour (which had no
///   layout and so could not distinguish the root from a child).
/// - `Ok(None)` is an explicit [`Hit::Miss`]: the point is outside the window
///   (or no node covers it). The caller counts it as a skipped click.
/// - `Err` is a typed layout failure ([`UiBackendError::NoWindow`] /
///   [`UiBackendError::InvalidArgument`] / a tree refusal). It is never turned
///   into an event.
pub fn route_click_event(
    x: i32,
    y: i32,
    tree: &UiTree,
    width: u32,
    height: u32,
) -> Result<Option<UiEvent>, UiBackendError> {
    let layout = layout_compute(tree, width, height)?;
    Ok(match layout.hit(x, y) {
        Hit::Node(handle) if tree.node(handle).is_some_and(|node| node.enabled) => {
            Some(UiEvent::Click(UiHandle { id: handle }))
        }
        Hit::Node(_) | Hit::Miss => None,
    })
}

impl UiRenderer for D2dUiRenderer {
    fn window(&self, title: &str, width: i64, height: i64) -> Result<u64, UiError> {
        self.backend
            .window(title, width, height)
            .map_err(fold_error)
    }

    fn column(&self, parent: u64) -> Result<u64, UiError> {
        self.backend.column(parent).map_err(fold_error)
    }

    fn row(&self, parent: u64) -> Result<u64, UiError> {
        self.backend.row(parent).map_err(fold_error)
    }

    fn text(&self, parent: u64, content: &str) -> Result<u64, UiError> {
        self.backend.text(parent, content).map_err(fold_error)
    }

    fn button(&self, parent: u64, label: &str) -> Result<u64, UiError> {
        self.backend.button(parent, label).map_err(fold_error)
    }

    fn button_role(&self, parent: u64, label: &str, role: UiRole) -> Result<u64, UiError> {
        let role = match role {
            UiRole::Primary => sico_ui_renderer_d2d::tree::ButtonRole::Primary,
            UiRole::Secondary => sico_ui_renderer_d2d::tree::ButtonRole::Secondary,
        };
        self.backend
            .button_role(parent, label, role)
            .map_err(fold_error)
    }

    fn set_enabled(&self, handle: u64, enabled: bool) -> Result<bool, UiError> {
        self.backend
            .set_enabled(handle, enabled)
            .map_err(fold_error)
    }

    fn set_focus(&self, handle: u64) -> Result<bool, UiErrorV11> {
        let (_, _, tree) = self
            .backend
            .layout_input()
            .map_err(fold_error)
            .map_err(UiErrorV11::from)?;
        let Some(node) = tree.node(handle) else {
            return Err(UiErrorV11::UnknownHandle);
        };
        if !node.kind.is_focusable() {
            return Err(UiErrorV11::WrongParentKind);
        }
        if !node.enabled {
            return Err(UiErrorV11::NotEnabled);
        }
        let mut state = self.presentation.lock().map_err(|_| UiErrorV11::NoWindow)?;
        state.overlay.focused = Some(handle);
        state
            .pending
            .push_back(UiEventV11::Focus(UiHandle { id: handle }));
        Ok(true)
    }

    fn dropdown(&self, parent: u64, options: &[String]) -> Result<u64, UiError> {
        self.backend.dropdown(parent, options).map_err(fold_error)
    }

    fn image_preview(&self, parent: u64, width: u64, height: u64) -> Result<u64, UiError> {
        self.backend
            .image_preview(parent, width, height)
            .map_err(fold_error)
    }

    fn progress(&self, parent: u64) -> Result<u64, UiError> {
        self.backend.progress(parent).map_err(fold_error)
    }

    fn set_text(&self, handle: u64, content: &str) -> Result<bool, UiError> {
        self.backend.set_text(handle, content).map_err(fold_error)
    }

    fn set_progress(&self, handle: u64, done: u64, of: u64) -> Result<bool, UiError> {
        self.backend
            .set_progress(handle, done, of)
            .map_err(fold_error)
    }

    fn draw_image(
        &self,
        handle: u64,
        width: u64,
        height: u64,
        pixels: &[u8],
    ) -> Result<bool, UiError> {
        self.backend
            .draw_image(handle, width, height, pixels)
            .map_err(fold_error)
    }

    fn poll_event(&self) -> Option<UiEvent> {
        // Pump until a deliverable event surfaces (STEP-0585, extended by
        // STEP-0597). `Closed` maps to the `closed` variant. A coordinate
        // `Clicked` is routed through the layout ([`route_click_event`]): a
        // node hit delivers `click(handle)`, a `Hit::Miss` is an honest skip
        // (counted, observable), and a layout failure is a host invariant
        // surfaced as `None` — never a fabricated event. A `Resized`/`Paint`
        // is a window-lifecycle notification with no `ui@1` variant (it drives
        // a re-render and never crosses the boundary). A lost shell thread
        // surfaces as `None` — the only honest signal the `option<ui-event>`
        // contract allows for a pump that cannot run.
        loop {
            match self.backend.poll_event() {
                Ok(Some(event)) => match self.deliver_event(event) {
                    Delivery::Event(event) => return Some(event),
                    Delivery::Skip => {}
                    Delivery::Stop => return None,
                },
                Ok(None) | Err(_) => return None,
            }
        }
    }

    fn wait_event(&self, timeout_ms: u64) -> Option<UiEvent> {
        // Bounded, non-spinning wait (STEP-0730): the shell thread blocks in
        // `MsgWaitForMultipleObjects` until a message arrives or the deadline
        // elapses, so an idle guest burns no fuel and near-zero CPU. One
        // delivered event is then routed through the exact same seam as
        // [`Self::poll_event`], so a wait that wakes on a `Resized`/`Paint`
        // delivers `none` (the message was consumed; the guest loops and
        // waits again — never a spin). A lost shell thread or a wait failure
        // is the same honest `none` as [`Self::poll_event`].
        match self.backend.wait_event(timeout_ms) {
            Ok(Some(event)) => match self.deliver_event(event) {
                Delivery::Event(event) => Some(event),
                Delivery::Skip | Delivery::Stop => None,
            },
            Ok(None) | Err(_) => None,
        }
    }

    fn poll_event_v11(&self) -> Option<UiEventV11> {
        if let Some(event) = self.presentation.lock().ok()?.pending.pop_front() {
            return Some(event);
        }
        self.backend
            .poll_event()
            .ok()
            .flatten()
            .and_then(|event| self.deliver_event_v11(event))
    }

    fn wait_event_v11(&self, timeout_ms: u64) -> Option<UiEventV11> {
        if let Some(event) = self.presentation.lock().ok()?.pending.pop_front() {
            return Some(event);
        }
        self.backend
            .wait_event(timeout_ms)
            .ok()
            .flatten()
            .and_then(|event| self.deliver_event_v11(event))
    }

    fn poll_event_v2(&self) -> Option<UiEventV2> {
        if let Some(event) = self.presentation.lock().ok()?.pending.pop_front() {
            return Some(UiEventV2::from(event));
        }
        self.backend
            .poll_event()
            .ok()
            .flatten()
            .and_then(|event| self.deliver_event_v2(event))
    }

    fn wait_event_v2(&self, timeout_ms: u64) -> Option<UiEventV2> {
        if let Some(event) = self.presentation.lock().ok()?.pending.pop_front() {
            return Some(UiEventV2::from(event));
        }
        self.backend
            .wait_event(timeout_ms)
            .ok()
            .flatten()
            .and_then(|event| self.deliver_event_v2(event))
    }

    fn run(&self) -> Result<bool, UiError> {
        let overlay = self
            .presentation
            .lock()
            .map_err(|_| UiError::NoWindow)?
            .overlay
            .clone();
        self.backend.run_with_overlay(&overlay).map_err(fold_error)
    }

    fn read_presented_frame(&self) -> Result<(u32, u32, Vec<u8>), UiError> {
        let frame = self.backend.read_presented_frame().map_err(fold_error)?;
        Ok((frame.width(), frame.height(), frame.pixels().to_vec()))
    }

    fn card(&self, parent: u64) -> Result<u64, UiErrorV2> {
        self.backend.card(parent).map_err(fold_error_v2)
    }

    fn divider(&self, parent: u64) -> Result<u64, UiErrorV2> {
        self.backend.divider(parent).map_err(fold_error_v2)
    }

    fn checkbox(&self, parent: u64, label: &str) -> Result<u64, UiErrorV2> {
        self.backend.checkbox(parent, label).map_err(fold_error_v2)
    }

    fn toggle(&self, parent: u64, label: &str) -> Result<u64, UiErrorV2> {
        self.backend.toggle(parent, label).map_err(fold_error_v2)
    }

    fn slider(&self, parent: u64, min: i64, max: i64, value: i64) -> Result<u64, UiErrorV2> {
        self.backend
            .slider(parent, min, max, value)
            .map_err(fold_error_v2)
    }

    fn text_input(&self, parent: u64, placeholder: &str) -> Result<u64, UiErrorV2> {
        self.backend
            .text_input(parent, placeholder)
            .map_err(fold_error_v2)
    }

    fn scroll(&self, parent: u64, width: i64, height: i64) -> Result<u64, UiErrorV2> {
        if width <= 0 || height <= 0 {
            return Err(UiErrorV2::OutOfRange);
        }
        self.backend
            .scroll(parent, width as u64, height as u64)
            .map_err(fold_error_v2)
    }

    fn tabs(&self, parent: u64) -> Result<u64, UiErrorV2> {
        self.backend.tabs(parent).map_err(fold_error_v2)
    }

    fn set_text_v2(&self, handle: u64, content: &str) -> Result<bool, UiErrorV2> {
        let is_text_input = self
            .backend
            .tree_snapshot()
            .ok()
            .and_then(|tree| {
                tree.node(handle)
                    .map(|node| node.kind == sico_ui_renderer_d2d::tree::NodeKind::TextInput)
            })
            .unwrap_or(false);
        self.backend
            .set_text(handle, content)
            .map_err(|error| match error {
                UiBackendError::Limit {
                    which: "text-bytes",
                } if is_text_input => UiErrorV2::TextTooLong,
                other => fold_error_v2(other),
            })
    }

    fn set_checked(&self, handle: u64, checked: bool) -> Result<bool, UiErrorV2> {
        self.backend
            .set_checked(handle, checked)
            .map(|()| true)
            .map_err(fold_error_v2)
    }

    fn set_value(&self, handle: u64, value: i64) -> Result<bool, UiErrorV2> {
        self.backend
            .set_value(handle, value)
            .map(|()| true)
            .map_err(fold_error_v2)
    }

    fn set_scroll_offset(&self, handle: u64, x: u64, y: u64) -> Result<bool, UiErrorV2> {
        self.backend
            .set_scroll_offset(handle, x, y)
            .map(|()| true)
            .map_err(fold_error_v2)
    }

    fn set_active_tab(&self, handle: u64, index: u64) -> Result<bool, UiErrorV2> {
        let index = usize::try_from(index).map_err(|_| UiErrorV2::OutOfRange)?;
        self.backend
            .set_active_tab(handle, index)
            .map(|()| true)
            .map_err(fold_error_v2)
    }

    fn set_text_role(&self, handle: u64, role: u64) -> Result<bool, UiErrorV2> {
        self.backend
            .set_text_role(handle, role)
            .map_err(fold_error_v2)
    }

    fn badge(&self, parent: u64, label: &str, tone: u64) -> Result<u64, UiErrorV2> {
        self.backend
            .badge(parent, label, tone)
            .map_err(fold_error_v2)
    }

    fn radio_group(&self, parent: u64, options: &[String]) -> Result<u64, UiErrorV2> {
        self.backend
            .radio_group(parent, options)
            .map_err(fold_error_v2)
    }

    fn set_selected(&self, handle: u64, index: u64) -> Result<bool, UiErrorV2> {
        let index = usize::try_from(index).map_err(|_| UiErrorV2::OutOfRange)?;
        self.backend
            .set_selected(handle, index)
            .map_err(fold_error_v2)
    }

    fn spacer(&self, parent: u64, size: i64) -> Result<u64, UiErrorV2> {
        self.backend.spacer(parent, size).map_err(fold_error_v2)
    }

    fn set_theme(&self, name: &str) -> Result<bool, UiErrorV2> {
        self.backend.set_theme(name).map_err(fold_error_v2)
    }

    fn split(&self, parent: u64, left_width: i64) -> Result<u64, UiErrorV2> {
        self.backend
            .split(parent, left_width)
            .map_err(fold_error_v2)
    }

    fn nav_list(&self, parent: u64, items: &[String]) -> Result<u64, UiErrorV2> {
        self.backend.nav_list(parent, items).map_err(fold_error_v2)
    }

    fn table(&self, parent: u64, columns: &[String], visible_rows: u64) -> Result<u64, UiErrorV2> {
        self.backend
            .table(parent, columns, visible_rows)
            .map_err(fold_error_v2)
    }

    fn set_table_rows(&self, handle: u64, rows_tsv: &str) -> Result<bool, UiErrorV2> {
        if rows_tsv.len() > sico_ui_renderer_d2d::tree::MAX_TEXT_BYTES {
            return Err(UiErrorV2::Limit);
        }
        let rows: Vec<Vec<String>> = if rows_tsv.is_empty() {
            Vec::new()
        } else {
            rows_tsv
                .split('\n')
                .map(|line| line.split('\t').map(str::to_owned).collect())
                .collect()
        };
        self.backend
            .set_table_rows(handle, rows)
            .map_err(fold_error_v2)
    }

    fn tree_view(&self, parent: u64, visible_rows: u64) -> Result<u64, UiErrorV2> {
        self.backend
            .tree_view(parent, visible_rows)
            .map_err(fold_error_v2)
    }

    fn set_tree_items(&self, handle: u64, items_spec: &str) -> Result<bool, UiErrorV2> {
        if items_spec.len() > sico_ui_renderer_d2d::tree::MAX_TEXT_BYTES {
            return Err(UiErrorV2::Limit);
        }
        let mut items = Vec::new();
        if !items_spec.is_empty() {
            for line in items_spec.split('\n') {
                let mut parts = line.splitn(4, '\t');
                let depth = parts
                    .next()
                    .and_then(|s| s.parse::<u16>().ok())
                    .ok_or(UiErrorV2::OutOfRange)?;
                let expanded = parts.next().unwrap_or("0") != "0";
                let has_children = parts.next().unwrap_or("0") != "0";
                let label = parts.next().unwrap_or("").to_owned();
                items.push(sico_ui_renderer_d2d::tree::TreeItem {
                    label,
                    depth,
                    expanded,
                    has_children,
                });
            }
        }
        self.backend
            .set_tree_items(handle, items)
            .map_err(fold_error_v2)
    }

    fn text_area(&self, parent: u64, placeholder: &str, rows: u64) -> Result<u64, UiErrorV2> {
        self.backend
            .text_area(parent, placeholder, rows)
            .map_err(fold_error_v2)
    }

    fn context_menu(&self, parent: u64, options: &[String]) -> Result<u64, UiErrorV2> {
        self.backend
            .context_menu(parent, options)
            .map_err(fold_error_v2)
    }

    fn open_context_menu(&self, handle: u64, x: i64, y: i64) -> Result<bool, UiErrorV2> {
        let xi = i32::try_from(x).map_err(|_| UiErrorV2::OutOfRange)?;
        let yi = i32::try_from(y).map_err(|_| UiErrorV2::OutOfRange)?;
        self.backend
            .open_context_menu(handle, xi, yi)
            .map_err(fold_error_v2)
    }

    fn modal(&self, parent: u64, title: &str) -> Result<u64, UiErrorV2> {
        self.backend.modal(parent, title).map_err(fold_error_v2)
    }

    fn set_modal_open(&self, handle: u64, open: bool) -> Result<bool, UiErrorV2> {
        self.backend
            .set_overlay_open(handle, open)
            .map_err(fold_error_v2)
    }

    fn toast(&self, parent: u64) -> Result<u64, UiErrorV2> {
        self.backend.toast(parent).map_err(fold_error_v2)
    }

    fn toast_push(&self, handle: u64, message: &str, tone: u64) -> Result<bool, UiErrorV2> {
        self.backend
            .toast_push(handle, message, tone)
            .map_err(fold_error_v2)
    }

    fn toast_clear(&self, handle: u64) -> Result<bool, UiErrorV2> {
        self.backend.toast_clear(handle).map_err(fold_error_v2)
    }

    fn set_window_title(&self, title: &str) -> Result<bool, UiErrorV2> {
        self.backend.set_window_title(title).map_err(fold_error_v2)
    }

    fn set_window_state(&self, state: u64) -> Result<bool, UiErrorV2> {
        self.backend.set_window_state(state).map_err(fold_error_v2)
    }

    fn tray_set(&self, tooltip: &str) -> Result<bool, UiErrorV2> {
        self.backend.tray_set(tooltip).map_err(fold_error_v2)
    }

    fn tray_clear(&self) -> Result<bool, UiErrorV2> {
        self.backend.tray_clear().map_err(fold_error_v2)
    }

    fn clipboard_read(&self) -> Result<String, UiErrorV2> {
        sico_ui_renderer_d2d::clipboard::read_text()
            .map(|opt| opt.unwrap_or_default())
            .map_err(fold_error_v2)
    }

    fn clipboard_write(&self, text: &str) -> Result<bool, UiErrorV2> {
        sico_ui_renderer_d2d::clipboard::write_text(text)
            .map(|()| true)
            .map_err(fold_error_v2)
    }

    fn take_dropped_files(&self) -> Result<String, UiErrorV2> {
        let mut state = self.presentation.lock().map_err(|_| UiErrorV2::NoWindow)?;
        let out = state.dropped_files.join("\n");
        state.dropped_files.clear();
        Ok(out)
    }
}

/// The outcome of routing one delivered [`WindowEvent`] through the click /
/// lifecycle seam shared by [`D2dUiRenderer::poll_event`] and
/// [`D2dUiRenderer::wait_event`].
enum Delivery {
    /// The event maps to a deliverable `ui@1` event.
    Event(UiEvent),
    /// The event has no `ui@1` variant (a `Resized`/`Paint`, or a click that
    /// missed every node — counted as an honest skip); keep pumping.
    Skip,
    /// A host invariant failed (a layout failure / no live window): stop and
    /// surface `none` rather than fabricating an event.
    Stop,
}

impl D2dUiRenderer {
    /// Routes one delivered [`WindowEvent`] to a `ui@1` event (or to the
    /// honest skip / stop signals) through the STEP-0597 click seam.
    fn deliver_event(&self, event: WindowEvent) -> Delivery {
        if let WindowEvent::Clicked { x, y } = event {
            let open = self
                .presentation
                .lock()
                .ok()
                .and_then(|state| state.overlay.open_dropdown);
            if let Some(dropdown) = open {
                let selected =
                    self.backend
                        .layout_input()
                        .ok()
                        .and_then(|(width, height, tree)| {
                            let layout = layout_compute(&tree, width, height).ok()?;
                            let scroll = self.presentation.lock().ok()?.overlay.dropdown_scroll;
                            let rects = sico_ui_renderer_d2d::presentation::popup_rects(
                                &tree, &layout, dropdown, scroll,
                            );
                            sico_ui_renderer_d2d::presentation::option_at(&rects, x, y)
                        });
                if let Ok(mut state) = self.presentation.lock() {
                    state.overlay.open_dropdown = None;
                    state.overlay.dropdown_scroll = 0;
                }
                return selected.map_or(Delivery::Skip, |index| {
                    Delivery::Event(UiEvent::Select(UiSelection {
                        handle: UiHandle { id: dropdown },
                        index,
                    }))
                });
            }
            match self.backend.layout_input() {
                Ok((width, height, tree)) => {
                    match route_click_event(x, y, &tree, width, height) {
                        Ok(Some(delivered @ UiEvent::Click(UiHandle { id }))) => {
                            if tree.node(id).is_some_and(|node| {
                                node.kind == sico_ui_renderer_d2d::tree::NodeKind::Dropdown
                                    && node.enabled
                            }) && let Ok(mut state) = self.presentation.lock()
                            {
                                state.overlay.open_dropdown = Some(id);
                                state.overlay.dropdown_scroll = 0;
                            }
                            Delivery::Event(delivered)
                        }
                        Ok(Some(delivered)) => Delivery::Event(delivered),
                        Ok(None) => {
                            // `Hit::Miss`: the point is outside the window (or
                            // no node covers it). Honest skip, observable.
                            self.skipped_click_count
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            Delivery::Skip
                        }
                        Err(_) => {
                            // A layout failure is a host invariant (the tree
                            // and the live client size are always laid
                            // out-able in normal operation). No event is
                            // fabricated; the closed `option<ui-event>` has no
                            // error channel, so the honest signal is `none`.
                            Delivery::Stop
                        }
                    }
                }
                // No window / a lost shell thread / a poisoned tree lock: the
                // same honest `none` signal.
                Err(_) => Delivery::Stop,
            }
        } else {
            match classify_window_event(event) {
                Some(delivered) => Delivery::Event(delivered),
                // A `Resized`/`Paint` is a window-lifecycle notification with
                // no `ui@1` variant; it drives a re-render and never crosses
                // the boundary.
                None => Delivery::Skip,
            }
        }
    }

    fn deliver_event_v11(&self, event: WindowEvent) -> Option<UiEventV11> {
        match event {
            WindowEvent::FocusLost => {
                if let Ok(mut state) = self.presentation.lock() {
                    state.overlay.open_dropdown = None;
                    state.overlay.focused = None;
                    state.dragging_slider = None;
                }
                None
            }
            WindowEvent::KeyDown { key, shift } => {
                const TAB: u32 = 0x09;
                const ENTER: u32 = 0x0D;
                const ESCAPE: u32 = 0x1B;
                const SPACE: u32 = 0x20;
                if key == ESCAPE {
                    self.presentation.lock().ok()?.overlay.open_dropdown = None;
                    return None;
                }
                if key == TAB {
                    let (width, height, tree) = self.backend.layout_input().ok()?;
                    let layout = layout_compute(&tree, width, height).ok()?;
                    let order = sico_ui_renderer_d2d::presentation::focus_order(&tree, &layout);
                    if order.is_empty() {
                        return None;
                    }
                    let mut state = self.presentation.lock().ok()?;
                    let next = state
                        .overlay
                        .focused
                        .and_then(|focused| order.iter().position(|handle| *handle == focused))
                        .map_or(if shift { order.len() - 1 } else { 0 }, |index| {
                            if shift {
                                (index + order.len() - 1) % order.len()
                            } else {
                                (index + 1) % order.len()
                            }
                        });
                    let focused = order[next];
                    state.overlay.focused = Some(focused);
                    return Some(UiEventV11::Focus(UiHandle { id: focused }));
                }
                if key == ENTER || key == SPACE {
                    let focused = self.presentation.lock().ok()?.overlay.focused?;
                    let (_, _, tree) = self.backend.layout_input().ok()?;
                    let node = tree.node(focused)?;
                    if !node.enabled {
                        return None;
                    }
                    if node.kind == sico_ui_renderer_d2d::tree::NodeKind::Dropdown {
                        self.presentation.lock().ok()?.overlay.open_dropdown = Some(focused);
                    }
                    return Some(UiEventV11::Click(UiHandle { id: focused }));
                }
                None
            }
            other => match self.deliver_event(other) {
                Delivery::Event(event) => Some(UiEventV11::from(event)),
                Delivery::Skip | Delivery::Stop => None,
            },
        }
    }

    fn deliver_event_v2(&self, event: WindowEvent) -> Option<UiEventV2> {
        use sico_ui_renderer_d2d::tree::NodeKind;
        match event {
            WindowEvent::Clicked { x, y } => {
                let (width, height, tree) = self.backend.layout_input().ok()?;
                let layout = layout_compute(&tree, width, height).ok()?;
                if let Hit::Node(id) = layout.hit(x, y)
                    && let Some(node) = tree.node(id)
                    && node.enabled
                {
                    match node.kind {
                        NodeKind::Checkbox | NodeKind::Toggle => {
                            let _ = self.backend.set_checked(id, !node.checked);
                            return Some(UiEventV2::Toggle(UiHandle { id }));
                        }
                        NodeKind::Slider => {
                            if let (Some((min, max)), Some(rect)) =
                                (node.slider_range, layout.rect(id))
                                && max > min
                                && rect.width > 0.0
                            {
                                if let Ok(mut state) = self.presentation.lock() {
                                    state.dragging_slider = Some(id);
                                }
                                let clamped = slider_value_at_x(min, max, rect, x);
                                let _ = self.backend.set_value(id, clamped);
                                return Some(UiEventV2::SliderChange(clamped));
                            }
                            return None;
                        }
                        NodeKind::TextInput | NodeKind::TextArea => {
                            if let Ok(mut state) = self.presentation.lock() {
                                state.overlay.focused = Some(id);
                            }
                            return Some(UiEventV2::Focus(UiHandle { id }));
                        }
                        NodeKind::Table => {
                            if let Some(rect) = layout.rect(id)
                                && let Some(row) = sico_ui_renderer_d2d::layout::table_row_at(
                                    rect,
                                    node.visible_rows,
                                    node.scroll_row,
                                    node.table_rows.len(),
                                    y as f32,
                                )
                            {
                                let _ = self.backend.set_selected(id, row);
                                return Some(UiEventV2::Select(UiSelection {
                                    handle: UiHandle { id },
                                    index: row as u64,
                                }));
                            }
                            return None;
                        }
                        NodeKind::TreeView => {
                            if let Some(rect) = layout.rect(id)
                                && let Some(idx) = sico_ui_renderer_d2d::layout::tree_row_at(
                                    rect,
                                    &node.tree_items,
                                    node.visible_rows,
                                    node.scroll_row,
                                    y as f32,
                                )
                            {
                                let item = &node.tree_items[idx];
                                let chevron_end = rect.x
                                    + f32::from(item.depth)
                                        * sico_ui_renderer_d2d::layout::TREE_INDENT_PX
                                    + 28.0;
                                if item.has_children && (x as f32) <= chevron_end {
                                    let _ = self.backend.toggle_tree_item(id, idx);
                                }
                                let _ = self.backend.set_selected(id, idx);
                                return Some(UiEventV2::Select(UiSelection {
                                    handle: UiHandle { id },
                                    index: idx as u64,
                                }));
                            }
                            return None;
                        }
                        NodeKind::ContextMenu => {
                            let picked = layout.rect(id).and_then(|rect| {
                                sico_ui_renderer_d2d::layout::context_menu_item_at(
                                    rect,
                                    node.options.len(),
                                    y as f32,
                                )
                            });
                            let _ = self.backend.set_overlay_open(id, false);
                            return picked.map(|index| {
                                let _ = self.backend.set_selected(id, index);
                                UiEventV2::Select(UiSelection {
                                    handle: UiHandle { id },
                                    index: index as u64,
                                })
                            });
                        }
                        NodeKind::Modal => {
                            if let Some(rect) = layout.rect(id)
                                && sico_ui_renderer_d2d::layout::modal_close_rect(rect)
                                    .contains(x as f32, y as f32)
                            {
                                let _ = self.backend.set_overlay_open(id, false);
                                return Some(UiEventV2::Click(UiHandle { id }));
                            }
                            return None;
                        }
                        NodeKind::Tabs => {
                            if let Some(rect) = layout.rect(id)
                                && !node.children.is_empty()
                                && (y as f32)
                                    <= rect.y
                                        + sico_ui_renderer_d2d::tokens::geometry::CONTROL_HEIGHT
                            {
                                let tab_w = (rect.width / node.children.len() as f32).max(1.0);
                                let index = (((x as f32 - rect.x) / tab_w).floor() as usize)
                                    .min(node.children.len() - 1);
                                let _ = self.backend.set_active_tab(id, index);
                                return Some(UiEventV2::TabChange(index as u64));
                            }
                            return None;
                        }
                        NodeKind::RadioGroup => {
                            if let Some(rect) = layout.rect(id) {
                                let opt_rects = sico_ui_renderer_d2d::layout::radio_option_rects(
                                    rect,
                                    &node.options,
                                );
                                for (index, opt_rect) in opt_rects.iter().enumerate() {
                                    if opt_rect.contains(x as f32, y as f32) {
                                        let _ = self.backend.set_selected(id, index);
                                        return Some(UiEventV2::Select(UiSelection {
                                            handle: UiHandle { id },
                                            index: index as u64,
                                        }));
                                    }
                                }
                            }
                            return None;
                        }
                        NodeKind::NavList => {
                            if let Some(rect) = layout.rect(id) {
                                let item_rects = sico_ui_renderer_d2d::layout::nav_item_rects(
                                    rect,
                                    &node.options,
                                );
                                for (index, item_rect) in item_rects.iter().enumerate() {
                                    if item_rect.contains(x as f32, y as f32) {
                                        let _ = self.backend.set_selected(id, index);
                                        return Some(UiEventV2::Select(UiSelection {
                                            handle: UiHandle { id },
                                            index: index as u64,
                                        }));
                                    }
                                }
                            }
                            return None;
                        }
                        _ => {}
                    }
                }
                self.deliver_event_v11(event).map(UiEventV2::from)
            }
            WindowEvent::KeyDown { key, shift } => {
                const ENTER: u32 = 0x0D;
                const SPACE: u32 = 0x20;
                const LEFT: u32 = 0x25;
                const RIGHT: u32 = 0x27;
                let focused = self.presentation.lock().ok()?.overlay.focused;
                if let Some(id) = focused
                    && let Ok((_, _, tree)) = self.backend.layout_input()
                    && let Some(node) = tree.node(id)
                    && node.enabled
                {
                    match node.kind {
                        NodeKind::Checkbox | NodeKind::Toggle if key == ENTER || key == SPACE => {
                            let _ = self.backend.set_checked(id, !node.checked);
                            return Some(UiEventV2::Toggle(UiHandle { id }));
                        }
                        NodeKind::Slider if key == LEFT || key == RIGHT => {
                            if let Some((min, max)) = node.slider_range {
                                let next = if key == RIGHT {
                                    node.slider_value.saturating_add(1).min(max)
                                } else {
                                    node.slider_value.saturating_sub(1).max(min)
                                };
                                let _ = self.backend.set_value(id, next);
                                return Some(UiEventV2::SliderChange(next));
                            }
                            return None;
                        }
                        NodeKind::TextInput if key == ENTER => {
                            return Some(UiEventV2::TextSubmit(node.text.clone()));
                        }
                        NodeKind::TextArea if key == ENTER => {
                            let mut next = node.text.clone();
                            if next.len() < sico_ui_renderer_d2d::tree::MAX_TEXT_BYTES {
                                next.push('\n');
                                let _ = self.backend.set_text(id, &next);
                                return Some(UiEventV2::TextChange(next));
                            }
                            return None;
                        }
                        _ if key == 0x1B => {
                            if let Ok((_, _, t)) = self.backend.layout_input() {
                                for (h, n) in t.iter() {
                                    if n.overlay_open
                                        && matches!(n.kind, NodeKind::ContextMenu | NodeKind::Modal)
                                    {
                                        let _ = self.backend.set_overlay_open(h, false);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                self.deliver_event_v11(WindowEvent::KeyDown { key, shift })
                    .map(UiEventV2::from)
            }
            WindowEvent::PointerMoved { x, y: _ } => {
                let dragging = self
                    .presentation
                    .lock()
                    .ok()
                    .and_then(|s| s.dragging_slider);
                if let Some(id) = dragging
                    && let Ok((width, height, tree)) = self.backend.layout_input()
                    && let Ok(layout) = layout_compute(&tree, width, height)
                    && let Some(node) = tree.node(id)
                    && node.enabled
                    && node.kind == NodeKind::Slider
                    && let (Some((min, max)), Some(rect)) = (node.slider_range, layout.rect(id))
                    && max > min
                    && rect.width > 0.0
                {
                    let clamped = slider_value_at_x(min, max, rect, x);
                    if clamped != node.slider_value {
                        let _ = self.backend.set_value(id, clamped);
                        return Some(UiEventV2::SliderChange(clamped));
                    }
                    return None;
                }
                self.deliver_event_v11(event).map(UiEventV2::from)
            }
            WindowEvent::LeftButtonUp { .. } => {
                if let Ok(mut state) = self.presentation.lock() {
                    state.dragging_slider = None;
                }
                self.deliver_event_v11(event).map(UiEventV2::from)
            }
            WindowEvent::CharInput(ch) => {
                let focused = self.presentation.lock().ok()?.overlay.focused?;
                let (_, _, tree) = self.backend.layout_input().ok()?;
                let node = tree.node(focused)?;
                if !node.enabled || !matches!(node.kind, NodeKind::TextInput | NodeKind::TextArea) {
                    return None;
                }
                let mut next = node.text.clone();
                if ch == '\u{0008}' {
                    next.pop()?;
                } else {
                    if next.len() + ch.len_utf8() > sico_ui_renderer_d2d::tree::MAX_TEXT_BYTES {
                        return None;
                    }
                    next.push(ch);
                }
                self.backend.set_text(focused, &next).ok()?;
                Some(UiEventV2::TextChange(next))
            }
            WindowEvent::ImeCompose(comp) => {
                let focused = self.presentation.lock().ok()?.overlay.focused?;
                let _ = self.backend.set_ime_composition(focused, &comp);
                None
            }
            WindowEvent::ImeCommit(committed) => {
                let focused = self.presentation.lock().ok()?.overlay.focused?;
                let (_, _, tree) = self.backend.layout_input().ok()?;
                let node = tree.node(focused)?;
                if !node.enabled || !matches!(node.kind, NodeKind::TextInput | NodeKind::TextArea) {
                    return None;
                }
                let _ = self.backend.set_ime_composition(focused, "");
                let mut next = node.text.clone();
                if next.len() + committed.len() > sico_ui_renderer_d2d::tree::MAX_TEXT_BYTES {
                    return None;
                }
                next.push_str(&committed);
                self.backend.set_text(focused, &next).ok()?;
                Some(UiEventV2::TextChange(next))
            }
            WindowEvent::RightClicked { x, y } => {
                let (_, _, tree) = self.backend.layout_input().ok()?;
                for (h, n) in tree.iter() {
                    if n.kind == NodeKind::ContextMenu {
                        let _ = self.backend.open_context_menu(h, x, y);
                        break;
                    }
                }
                None
            }
            WindowEvent::FilesDropped(paths) => {
                if let Ok(mut state) = self.presentation.lock() {
                    for p in paths {
                        if state.dropped_files.len()
                            >= sico_ui_renderer_d2d::tree::MAX_DROPPED_FILES
                        {
                            break;
                        }
                        state.dropped_files.push(p);
                    }
                }
                None
            }
            WindowEvent::TrayActivated => {
                let _ = self.backend.set_window_state(0);
                None
            }
            WindowEvent::ClipboardShortcut(code) => {
                let focused = self.presentation.lock().ok()?.overlay.focused?;
                let (_, _, tree) = self.backend.layout_input().ok()?;
                let node = tree.node(focused)?;
                if !node.enabled || !matches!(node.kind, NodeKind::TextInput | NodeKind::TextArea) {
                    return None;
                }
                match code {
                    b'C' => {
                        let _ = sico_ui_renderer_d2d::clipboard::write_text(&node.text);
                        None
                    }
                    b'X' => {
                        let _ = sico_ui_renderer_d2d::clipboard::write_text(&node.text);
                        let _ = self.backend.set_text(focused, "");
                        Some(UiEventV2::TextChange(String::new()))
                    }
                    b'V' => {
                        let pasted = sico_ui_renderer_d2d::clipboard::read_text()
                            .ok()
                            .flatten()?;
                        let mut next = node.text.clone();
                        if next.len() + pasted.len() > sico_ui_renderer_d2d::tree::MAX_TEXT_BYTES {
                            return None;
                        }
                        next.push_str(&pasted);
                        self.backend.set_text(focused, &next).ok()?;
                        Some(UiEventV2::TextChange(next))
                    }
                    _ => None,
                }
            }
            WindowEvent::MouseWheel { x, y, delta } => {
                let (width, height, tree) = self.backend.layout_input().ok()?;
                let layout = layout_compute(&tree, width, height).ok()?;
                let Hit::Node(mut cur) = layout.hit(x, y) else {
                    return None;
                };
                if let Some(node) = tree.node(cur)
                    && matches!(node.kind, NodeKind::Table | NodeKind::TreeView)
                {
                    let total = if node.kind == NodeKind::Table {
                        node.table_rows.len()
                    } else {
                        sico_ui_renderer_d2d::layout::visible_tree_indices(&node.tree_items).len()
                    };
                    let max_scroll = total.saturating_sub(node.visible_rows as usize);
                    let next_row = if delta > 0 {
                        node.scroll_row.saturating_sub(1)
                    } else {
                        node.scroll_row.saturating_add(1).min(max_scroll)
                    };
                    if next_row != node.scroll_row {
                        let _ = self.backend.set_scroll_row(cur, next_row);
                    }
                    return None;
                }
                let mut scroll_id = None;
                while cur != 0 {
                    if layout.kind(cur) == Some(NodeKind::Scroll) {
                        scroll_id = Some(cur);
                        break;
                    }
                    cur = layout.parent(cur).unwrap_or(0);
                }
                let scroll_id = scroll_id?;
                let node = tree.node(scroll_id)?;
                let scroll_rect = layout.rect(scroll_id)?;
                let (cur_x, cur_y) = node.scroll_offset;
                let max_bottom = node
                    .children
                    .iter()
                    .filter_map(|child| layout.rect(*child))
                    .map(|r| r.y + r.height + cur_y as f32 - scroll_rect.y)
                    .fold(0.0_f32, f32::max);
                let max_scroll_y = (max_bottom - scroll_rect.height).max(0.0).ceil() as u64;
                const STEP: u64 = 32;
                let next_y = if delta > 0 {
                    cur_y.saturating_sub(STEP)
                } else {
                    cur_y.saturating_add(STEP).min(max_scroll_y)
                };
                if next_y != cur_y {
                    let _ = self.backend.set_scroll_offset(scroll_id, cur_x, next_y);
                }
                None
            }
            other => self.deliver_event_v11(other).map(UiEventV2::from),
        }
    }
}

/// Runner-level UI host capability: the frozen grants plus the optional
/// renderer backend. The default carries no backend, so `ui@1` is not linked.
#[derive(Clone, Default)]
pub struct UiHost {
    grants: UiGrants,
    clipboard: bool,
    renderer: Option<Arc<dyn UiRenderer>>,
}

impl UiHost {
    /// Builds a host capability with a renderer backend and its grants.
    #[must_use]
    pub fn with_backend(grants: UiGrants, renderer: Arc<dyn UiRenderer>) -> Self {
        Self {
            grants,
            clipboard: false,
            renderer: Some(renderer),
        }
    }

    /// Explicitly grants or revokes the default-deny clipboard capability.
    #[must_use]
    pub fn with_clipboard_grant(mut self, allow: bool) -> Self {
        self.clipboard = allow;
        self
    }

    /// True when a renderer backend exists (the precondition for linking).
    #[must_use]
    pub(crate) fn has_backend(&self) -> bool {
        self.renderer.is_some()
    }

    /// Builds the per-Store state for one run generation.
    #[must_use]
    pub(crate) fn state(&self) -> Ui1State {
        Ui1State {
            grants: self.grants.clone(),
            clipboard: self.clipboard,
            renderer: self.renderer.clone(),
        }
    }

    /// Reads back the last presented offscreen frame, if a backend is wired.
    pub(crate) fn read_presented_frame(&self) -> Result<(u32, u32, Vec<u8>), UiError> {
        let renderer = self.renderer.as_ref().ok_or(UiError::NoWindow)?;
        renderer.read_presented_frame()
    }
}

/// Per-Store UI state: the frozen grants and the shared renderer backend. It
/// dies with the Store; no window, frame or event crosses a run or generation.
pub struct Ui1State {
    grants: UiGrants,
    clipboard: bool,
    renderer: Option<Arc<dyn UiRenderer>>,
}

impl Ui1State {
    /// True when the UI capability is granted for this Store.
    #[must_use]
    fn allows(&self) -> bool {
        self.grants.allows()
    }

    #[must_use]
    fn allows_clipboard(&self) -> bool {
        self.grants.allows() && self.clipboard
    }

    /// The renderer backend, when one is linked.
    fn backend(&self) -> Option<Arc<dyn UiRenderer>> {
        self.renderer.clone()
    }
}

type UiOutcome<T> = Result<(Result<T, UiError>,), wasmtime::Error>;
type UiOutcomeV11<T> = Result<(Result<T, UiErrorV11>,), wasmtime::Error>;

/// Runs `body` against the renderer only when the UI capability is granted and
/// a backend is linked; otherwise returns the typed `authority-denied`. The
/// backend is unreachable without the grant, so a denied call never touches a
/// window, frame or the OS event queue.
fn guarded<T>(
    store: &wasmtime::StoreContextMut<'_, RunState>,
    body: impl FnOnce(&Arc<dyn UiRenderer>) -> Result<T, UiError>,
) -> UiOutcome<T> {
    if !store.data().ui.allows() {
        return Ok((Err(UiError::AuthorityDenied),));
    }
    let Some(renderer) = store.data().ui.backend() else {
        // Unreachable: `link_ui` is only called when a backend exists. Fails
        // closed rather than fabricating a frame.
        return Ok((Err(UiError::AuthorityDenied),));
    };
    Ok((body(&renderer),))
}

fn guarded_v11<T>(
    store: &wasmtime::StoreContextMut<'_, RunState>,
    body: impl FnOnce(&Arc<dyn UiRenderer>) -> Result<T, UiError>,
) -> UiOutcomeV11<T> {
    guarded(store, body).map(|(result,)| (result.map_err(UiErrorV11::from),))
}

fn guarded_v11_direct<T>(
    store: &wasmtime::StoreContextMut<'_, RunState>,
    body: impl FnOnce(&Arc<dyn UiRenderer>) -> Result<T, UiErrorV11>,
) -> UiOutcomeV11<T> {
    if !store.data().ui.allows() {
        return Ok((Err(UiErrorV11::AuthorityDenied),));
    }
    let Some(renderer) = store.data().ui.backend() else {
        return Ok((Err(UiErrorV11::NoWindow),));
    };
    Ok((body(&renderer),))
}

/// Wires the default-deny `sico:script/ui@1.0.0` instance. The instance is
/// registered with the full RFC-0052 §2 closed surface; every call re-checks
/// the UI capability and fails closed with a typed discriminant. Only call this
/// when a renderer backend exists ([`UiHost::has_backend`]).
///
/// # Errors
///
/// Linker setup failures only; capability refusals are guest-visible results.
#[allow(clippy::too_many_lines)]
pub(crate) fn link_ui(
    linker: &mut wasmtime::component::Linker<RunState>,
) -> Result<(), wasmtime::Error> {
    {
        let mut ui = linker.instance(UI_INTERFACE)?;

        ui.func_wrap(
            "window",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (title, width, height): (String, i64, i64)|
             -> UiOutcome<UiHandle> {
                guarded(&store, |renderer| {
                    renderer.window(&title, width, height).map(handle)
                })
            },
        )?;
        ui.func_wrap(
            "column",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (parent,): (UiHandle,)|
             -> UiOutcome<UiHandle> {
                guarded(&store, |renderer| renderer.column(parent.id).map(handle))
            },
        )?;
        ui.func_wrap(
            "row",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (parent,): (UiHandle,)|
             -> UiOutcome<UiHandle> {
                guarded(&store, |renderer| renderer.row(parent.id).map(handle))
            },
        )?;
        ui.func_wrap(
            "text",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (parent, content): (UiHandle, String)|
             -> UiOutcome<UiHandle> {
                guarded(&store, |renderer| {
                    renderer.text(parent.id, &content).map(handle)
                })
            },
        )?;
        ui.func_wrap(
            "button",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (parent, label): (UiHandle, String)|
             -> UiOutcome<UiHandle> {
                guarded(&store, |renderer| {
                    renderer.button(parent.id, &label).map(handle)
                })
            },
        )?;
        ui.func_wrap(
            "dropdown",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (parent, options): (UiHandle, Vec<String>)|
             -> UiOutcome<UiHandle> {
                guarded(&store, |renderer| {
                    renderer.dropdown(parent.id, &options).map(handle)
                })
            },
        )?;
        ui.func_wrap(
            "image-preview",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (parent, width, height): (UiHandle, u64, u64)|
             -> UiOutcome<UiHandle> {
                guarded(&store, |renderer| {
                    renderer.image_preview(parent.id, width, height).map(handle)
                })
            },
        )?;
        ui.func_wrap(
            "progress",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (parent,): (UiHandle,)|
             -> UiOutcome<UiHandle> {
                guarded(&store, |renderer| renderer.progress(parent.id).map(handle))
            },
        )?;
        ui.func_wrap(
            "set-text",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (node, content): (UiHandle, String)|
             -> UiOutcome<bool> {
                guarded(&store, |renderer| renderer.set_text(node.id, &content))
            },
        )?;
        ui.func_wrap(
            "set-progress",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (node, done, of): (UiHandle, u64, u64)|
             -> UiOutcome<bool> {
                guarded(&store, |renderer| renderer.set_progress(node.id, done, of))
            },
        )?;
        ui.func_wrap(
            "draw-image",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (node, width, height, pixels): (UiHandle, u64, u64, Vec<u8>)|
             -> UiOutcome<bool> {
                guarded(&store, |renderer| {
                    renderer.draw_image(node.id, width, height, &pixels)
                })
            },
        )?;
        ui.func_wrap(
            "poll-event",
            |store: wasmtime::StoreContextMut<'_, RunState>,
             (): ()|
             -> Result<(Option<UiEvent>,), wasmtime::Error> {
                if !store.data().ui.allows() {
                    return Ok((None,));
                }
                let Some(renderer) = store.data().ui.backend() else {
                    return Ok((None,));
                };
                Ok((renderer.poll_event(),))
            },
        )?;
        ui.func_wrap(
            "run",
            |store: wasmtime::StoreContextMut<'_, RunState>, (): ()| -> UiOutcome<bool> {
                guarded(&store, |renderer| renderer.run())
            },
        )?;
    }
    link_ui_v11(linker)?;
    link_ui_v2(linker)?;

    Ok(())
}

#[allow(clippy::too_many_lines)]
fn link_ui_v11(linker: &mut wasmtime::component::Linker<RunState>) -> Result<(), wasmtime::Error> {
    let mut ui = linker.instance(UI_INTERFACE_V1_1)?;
    macro_rules! result_fn {
        ($name:literal, $out:ty, ($($arg:ident : $ty:ty),*), $call:expr) => {
            ui.func_wrap(
                $name,
                move |store: wasmtime::StoreContextMut<'_, RunState>,
                      ($($arg,)*): ($($ty,)*)| -> UiOutcomeV11<$out> {
                    guarded_v11(&store, $call)
                },
            )?
        };
    }
    result_fn!("window", UiHandle, (title: String, width: i64, height: i64), |renderer: &Arc<dyn UiRenderer>| {
        renderer.window(&title, width, height).map(handle)
    });
    result_fn!("column", UiHandle, (parent: UiHandle), |renderer: &Arc<dyn UiRenderer>| renderer.column(parent.id).map(handle));
    result_fn!("row", UiHandle, (parent: UiHandle), |renderer: &Arc<dyn UiRenderer>| renderer.row(parent.id).map(handle));
    result_fn!("text", UiHandle, (parent: UiHandle, content: String), |renderer: &Arc<dyn UiRenderer>| {
        renderer.text(parent.id, &content).map(handle)
    });
    result_fn!("button", UiHandle, (parent: UiHandle, label: String), |renderer: &Arc<dyn UiRenderer>| {
        renderer.button(parent.id, &label).map(handle)
    });
    result_fn!("dropdown", UiHandle, (parent: UiHandle, options: Vec<String>), |renderer: &Arc<dyn UiRenderer>| {
        renderer.dropdown(parent.id, &options).map(handle)
    });
    result_fn!("image-preview", UiHandle, (parent: UiHandle, width: u64, height: u64), |renderer: &Arc<dyn UiRenderer>| {
        renderer.image_preview(parent.id, width, height).map(handle)
    });
    result_fn!("progress", UiHandle, (parent: UiHandle), |renderer: &Arc<dyn UiRenderer>| renderer.progress(parent.id).map(handle));
    result_fn!("set-text", bool, (node: UiHandle, content: String), |renderer: &Arc<dyn UiRenderer>| {
        renderer.set_text(node.id, &content)
    });
    result_fn!("set-progress", bool, (node: UiHandle, done: u64, of: u64), |renderer: &Arc<dyn UiRenderer>| {
        renderer.set_progress(node.id, done, of)
    });
    result_fn!("draw-image", bool, (node: UiHandle, width: u64, height: u64, pixels: Vec<u8>), |renderer: &Arc<dyn UiRenderer>| {
        renderer.draw_image(node.id, width, height, &pixels)
    });
    result_fn!("run", bool, (), |renderer: &Arc<dyn UiRenderer>| renderer
        .run());
    result_fn!("set-enabled", bool, (node: UiHandle, enabled: bool), |renderer: &Arc<dyn UiRenderer>| {
        renderer.set_enabled(node.id, enabled)
    });
    ui.func_wrap(
        "set-focus",
        move |store: wasmtime::StoreContextMut<'_, RunState>,
              (node,): (UiHandle,)|
              -> UiOutcomeV11<bool> {
            guarded_v11_direct(&store, |renderer| renderer.set_focus(node.id))
        },
    )?;
    result_fn!("button-role", UiHandle, (parent: UiHandle, label: String, role: UiRole), |renderer: &Arc<dyn UiRenderer>| {
        renderer.button_role(parent.id, &label, role).map(handle)
    });

    ui.func_wrap(
        "poll-event",
        |store: wasmtime::StoreContextMut<'_, RunState>,
         (): ()|
         -> Result<(Option<UiEventV11>,), wasmtime::Error> {
            if !store.data().ui.allows() {
                return Ok((None,));
            }
            let event = store
                .data()
                .ui
                .backend()
                .and_then(|renderer| renderer.poll_event_v11());
            Ok((event,))
        },
    )?;
    ui.func_wrap(
        "wait-event",
        |store: wasmtime::StoreContextMut<'_, RunState>,
         (timeout_ms,): (u64,)|
         -> Result<(Option<UiEventV11>,), wasmtime::Error> {
            if !store.data().ui.allows() {
                return Ok((None,));
            }
            let event = store
                .data()
                .ui
                .backend()
                .and_then(|renderer| renderer.wait_event_v11(timeout_ms));
            Ok((event,))
        },
    )?;
    Ok(())
}

fn handle(id: u64) -> UiHandle {
    UiHandle { id }
}

type UiOutcomeV2<T> = Result<(Result<T, UiErrorV2>,), wasmtime::Error>;

fn guarded_v2<T>(
    store: &wasmtime::StoreContextMut<'_, RunState>,
    call: impl FnOnce(&Arc<dyn UiRenderer>) -> Result<T, UiErrorV2>,
) -> UiOutcomeV2<T> {
    if !store.data().ui.allows() {
        return Ok((Err(UiErrorV2::AuthorityDenied),));
    }
    let Some(renderer) = store.data().ui.backend() else {
        return Ok((Err(UiErrorV2::NoWindow),));
    };
    Ok((call(&renderer),))
}

#[allow(clippy::too_many_lines)]
fn link_ui_v2(linker: &mut wasmtime::component::Linker<RunState>) -> Result<(), wasmtime::Error> {
    let mut ui = linker.instance(UI_INTERFACE_V2)?;
    macro_rules! result_v2 {
        ($name:literal, $out:ty, ($($arg:ident : $ty:ty),*), $call:expr) => {
            ui.func_wrap(
                $name,
                move |store: wasmtime::StoreContextMut<'_, RunState>,
                      ($($arg,)*): ($($ty,)*)| -> UiOutcomeV2<$out> {
                    guarded_v2(&store, $call)
                },
            )?
        };
    }
    result_v2!("window", UiHandle, (title: String, width: i64, height: i64), |r: &Arc<dyn UiRenderer>| {
        r.window(&title, width, height).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("column", UiHandle, (parent: UiHandle), |r: &Arc<dyn UiRenderer>| {
        r.column(parent.id).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("row", UiHandle, (parent: UiHandle), |r: &Arc<dyn UiRenderer>| {
        r.row(parent.id).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("text", UiHandle, (parent: UiHandle, content: String), |r: &Arc<dyn UiRenderer>| {
        r.text(parent.id, &content).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("button", UiHandle, (parent: UiHandle, label: String), |r: &Arc<dyn UiRenderer>| {
        r.button(parent.id, &label).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("button-role", UiHandle, (parent: UiHandle, label: String, role: UiRole), |r: &Arc<dyn UiRenderer>| {
        r.button_role(parent.id, &label, role).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("dropdown", UiHandle, (parent: UiHandle, options: Vec<String>), |r: &Arc<dyn UiRenderer>| {
        r.dropdown(parent.id, &options).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("image-preview", UiHandle, (parent: UiHandle, width: u64, height: u64), |r: &Arc<dyn UiRenderer>| {
        r.image_preview(parent.id, width, height).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("progress", UiHandle, (parent: UiHandle), |r: &Arc<dyn UiRenderer>| {
        r.progress(parent.id).map(handle).map_err(UiErrorV2::from)
    });
    result_v2!("card", UiHandle, (parent: UiHandle), |r: &Arc<dyn UiRenderer>| r.card(parent.id).map(handle));
    result_v2!("divider", UiHandle, (parent: UiHandle), |r: &Arc<dyn UiRenderer>| r.divider(parent.id).map(handle));
    result_v2!("checkbox", UiHandle, (parent: UiHandle, label: String), |r: &Arc<dyn UiRenderer>| {
        r.checkbox(parent.id, &label).map(handle)
    });
    result_v2!("toggle", UiHandle, (parent: UiHandle, label: String), |r: &Arc<dyn UiRenderer>| {
        r.toggle(parent.id, &label).map(handle)
    });
    result_v2!("slider", UiHandle, (parent: UiHandle, min: i64, max: i64, value: i64), |r: &Arc<dyn UiRenderer>| {
        r.slider(parent.id, min, max, value).map(handle)
    });
    result_v2!("text-input", UiHandle, (parent: UiHandle, placeholder: String), |r: &Arc<dyn UiRenderer>| {
        r.text_input(parent.id, &placeholder).map(handle)
    });
    result_v2!("scroll", UiHandle, (parent: UiHandle, width: i64, height: i64), |r: &Arc<dyn UiRenderer>| {
        r.scroll(parent.id, width, height).map(handle)
    });
    result_v2!("tabs", UiHandle, (parent: UiHandle), |r: &Arc<dyn UiRenderer>| r.tabs(parent.id).map(handle));
    result_v2!("set-text", bool, (node: UiHandle, content: String), |r: &Arc<dyn UiRenderer>| {
        r.set_text_v2(node.id, &content)
    });
    result_v2!("set-progress", bool, (node: UiHandle, done: u64, of: u64), |r: &Arc<dyn UiRenderer>| {
        r.set_progress(node.id, done, of).map_err(UiErrorV2::from)
    });
    result_v2!("draw-image", bool, (node: UiHandle, width: u64, height: u64, pixels: Vec<u8>), |r: &Arc<dyn UiRenderer>| {
        r.draw_image(node.id, width, height, &pixels).map_err(UiErrorV2::from)
    });
    result_v2!("set-enabled", bool, (node: UiHandle, enabled: bool), |r: &Arc<dyn UiRenderer>| {
        r.set_enabled(node.id, enabled).map_err(UiErrorV2::from)
    });
    result_v2!("set-focus", bool, (node: UiHandle), |r: &Arc<dyn UiRenderer>| {
        r.set_focus(node.id).map_err(UiErrorV2::from)
    });
    result_v2!("set-checked", bool, (node: UiHandle, checked: bool), |r: &Arc<dyn UiRenderer>| {
        r.set_checked(node.id, checked)
    });
    result_v2!("set-value", bool, (node: UiHandle, value: i64), |r: &Arc<dyn UiRenderer>| {
        r.set_value(node.id, value)
    });
    result_v2!("set-scroll-offset", bool, (node: UiHandle, x: u64, y: u64), |r: &Arc<dyn UiRenderer>| {
        r.set_scroll_offset(node.id, x, y)
    });
    result_v2!("set-active-tab", bool, (node: UiHandle, index: u64), |r: &Arc<dyn UiRenderer>| {
        r.set_active_tab(node.id, index)
    });
    result_v2!("set-text-role", bool, (node: UiHandle, role: u64), |r: &Arc<dyn UiRenderer>| {
        r.set_text_role(node.id, role)
    });
    result_v2!("badge", UiHandle, (parent: UiHandle, label: String, tone: u64), |r: &Arc<dyn UiRenderer>| {
        r.badge(parent.id, &label, tone).map(handle)
    });
    result_v2!("radio-group", UiHandle, (parent: UiHandle, options: Vec<String>), |r: &Arc<dyn UiRenderer>| {
        r.radio_group(parent.id, &options).map(handle)
    });
    result_v2!("set-selected", bool, (node: UiHandle, index: u64), |r: &Arc<dyn UiRenderer>| {
        r.set_selected(node.id, index)
    });
    result_v2!("spacer", UiHandle, (parent: UiHandle, size: i64), |r: &Arc<dyn UiRenderer>| {
        r.spacer(parent.id, size).map(handle)
    });
    result_v2!("set-theme", bool, (name: String), |r: &Arc<dyn UiRenderer>| {
        r.set_theme(&name)
    });
    result_v2!("split", UiHandle, (parent: UiHandle, left_width: i64), |r: &Arc<dyn UiRenderer>| {
        r.split(parent.id, left_width).map(handle)
    });
    result_v2!("nav-list", UiHandle, (parent: UiHandle, items: Vec<String>), |r: &Arc<dyn UiRenderer>| {
        r.nav_list(parent.id, &items).map(handle)
    });
    result_v2!("table", UiHandle, (parent: UiHandle, columns: Vec<String>, visible_rows: u64), |r: &Arc<dyn UiRenderer>| {
        r.table(parent.id, &columns, visible_rows).map(handle)
    });
    result_v2!("set-table-rows", bool, (node: UiHandle, rows_tsv: String), |r: &Arc<dyn UiRenderer>| {
        r.set_table_rows(node.id, &rows_tsv)
    });
    result_v2!("tree-view", UiHandle, (parent: UiHandle, visible_rows: u64), |r: &Arc<dyn UiRenderer>| {
        r.tree_view(parent.id, visible_rows).map(handle)
    });
    result_v2!("set-tree-items", bool, (node: UiHandle, items_spec: String), |r: &Arc<dyn UiRenderer>| {
        r.set_tree_items(node.id, &items_spec)
    });
    result_v2!("text-area", UiHandle, (parent: UiHandle, placeholder: String, rows: u64), |r: &Arc<dyn UiRenderer>| {
        r.text_area(parent.id, &placeholder, rows).map(handle)
    });
    result_v2!("context-menu", UiHandle, (parent: UiHandle, options: Vec<String>), |r: &Arc<dyn UiRenderer>| {
        r.context_menu(parent.id, &options).map(handle)
    });
    result_v2!("open-context-menu", bool, (node: UiHandle, x: i64, y: i64), |r: &Arc<dyn UiRenderer>| {
        r.open_context_menu(node.id, x, y)
    });
    result_v2!("modal", UiHandle, (parent: UiHandle, title: String), |r: &Arc<dyn UiRenderer>| {
        r.modal(parent.id, &title).map(handle)
    });
    result_v2!("set-modal-open", bool, (node: UiHandle, open: bool), |r: &Arc<dyn UiRenderer>| {
        r.set_modal_open(node.id, open)
    });
    result_v2!("toast", UiHandle, (parent: UiHandle), |r: &Arc<dyn UiRenderer>| {
        r.toast(parent.id).map(handle)
    });
    result_v2!("toast-push", bool, (node: UiHandle, message: String, tone: u64), |r: &Arc<dyn UiRenderer>| {
        r.toast_push(node.id, &message, tone)
    });
    result_v2!("toast-clear", bool, (node: UiHandle), |r: &Arc<dyn UiRenderer>| {
        r.toast_clear(node.id)
    });
    result_v2!("set-window-title", bool, (title: String), |r: &Arc<dyn UiRenderer>| {
        r.set_window_title(&title)
    });
    result_v2!("set-window-state", bool, (state: u64), |r: &Arc<dyn UiRenderer>| {
        r.set_window_state(state)
    });
    result_v2!("tray-set", bool, (tooltip: String), |r: &Arc<dyn UiRenderer>| {
        r.tray_set(&tooltip)
    });
    result_v2!("tray-clear", bool, (), |r: &Arc<dyn UiRenderer>| r
        .tray_clear());
    ui.func_wrap(
        "clipboard-read",
        move |store: wasmtime::StoreContextMut<'_, RunState>, (): ()| -> UiOutcomeV2<String> {
            if !store.data().ui.allows_clipboard() {
                return Ok((Err(UiErrorV2::AuthorityDenied),));
            }
            let Some(renderer) = store.data().ui.backend() else {
                return Ok((Err(UiErrorV2::NoWindow),));
            };
            Ok((renderer.clipboard_read(),))
        },
    )?;
    ui.func_wrap(
        "clipboard-write",
        move |store: wasmtime::StoreContextMut<'_, RunState>,
              (text,): (String,)|
              -> UiOutcomeV2<bool> {
            if !store.data().ui.allows_clipboard() {
                return Ok((Err(UiErrorV2::AuthorityDenied),));
            }
            let Some(renderer) = store.data().ui.backend() else {
                return Ok((Err(UiErrorV2::NoWindow),));
            };
            Ok((renderer.clipboard_write(&text),))
        },
    )?;
    result_v2!("take-dropped-files", String, (), |r: &Arc<
        dyn UiRenderer,
    >| {
        r.take_dropped_files()
    });
    result_v2!("run", bool, (), |r: &Arc<dyn UiRenderer>| r
        .run()
        .map_err(UiErrorV2::from));
    ui.func_wrap(
        "poll-event",
        |store: wasmtime::StoreContextMut<'_, RunState>,
         (): ()|
         -> Result<(Option<UiEventV2>,), wasmtime::Error> {
            if !store.data().ui.allows() {
                return Ok((None,));
            }
            let event = store
                .data()
                .ui
                .backend()
                .and_then(|renderer| renderer.poll_event_v2());
            Ok((event,))
        },
    )?;
    ui.func_wrap(
        "wait-event",
        |store: wasmtime::StoreContextMut<'_, RunState>,
         (timeout_ms,): (u64,)|
         -> Result<(Option<UiEventV2>,), wasmtime::Error> {
            if !store.data().ui.allows() {
                return Ok((None,));
            }
            let event = store
                .data()
                .ui
                .backend()
                .and_then(|renderer| renderer.wait_event_v2(timeout_ms));
            Ok((event,))
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A deterministic backend double: it records call counts and returns
    /// fixed handles, proving the binding reaches the backend only when
    /// granted. It is **not** a renderer and claims no frame behaviour.
    struct FixtureRenderer {
        calls: AtomicUsize,
    }

    impl FixtureRenderer {
        fn new() -> Self {
            Self {
                calls: AtomicUsize::new(0),
            }
        }

        fn hit(&self) {
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl UiRenderer for FixtureRenderer {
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
        fn draw_image(
            &self,
            _handle: u64,
            _w: u64,
            _h: u64,
            _pixels: &[u8],
        ) -> Result<bool, UiError> {
            self.hit();
            Ok(true)
        }
        fn poll_event(&self) -> Option<UiEvent> {
            self.hit();
            Some(UiEvent::Closed)
        }
        fn run(&self) -> Result<bool, UiError> {
            self.hit();
            Ok(true)
        }
    }

    #[test]
    fn ui_grants_default_deny() {
        assert!(!UiGrants::default().allows());
        assert!(UiGrants { window: true }.allows());
    }

    #[test]
    fn ui_error_discriminants_match_the_contract_order() {
        // RFC-0052 §3 closed set, in declaration order.
        assert_eq!(UiError::UnknownHandle as u8, 0);
        assert_eq!(UiError::WrongParentKind as u8, 1);
        assert_eq!(UiError::Limit as u8, 2);
        assert_eq!(UiError::NoWindow as u8, 3);
        assert_eq!(UiError::EventOverflow as u8, 4);
        assert_eq!(UiError::AuthorityDenied as u8, 5);
    }

    #[test]
    fn host_without_backend_does_not_advertise_ui() {
        assert!(!UiHost::default().has_backend());
        let host = UiHost::with_backend(UiGrants::default(), Arc::new(FixtureRenderer::new()));
        assert!(host.has_backend());
    }

    #[test]
    fn link_ui_registers_the_full_closed_surface() {
        let mut config = wasmtime::Config::new();
        config.wasm_component_model(true);
        let engine = wasmtime::Engine::new(&config).expect("engine");
        let mut linker = wasmtime::component::Linker::<RunState>::new(&engine);
        link_ui(&mut linker).expect("the ui@1 surface registers without error");
    }

    #[test]
    fn classify_window_event_covers_the_non_click_events() {
        // STEP-0597: a `Closed` is delivered as the `closed` variant; a
        // `Resized`/`Paint` is a lifecycle notification with no `ui@1` variant
        // (it drives a re-render and never crosses the boundary); a coordinate
        // `Clicked` is NOT classified here — it needs the layout and is routed
        // by `route_click_event`.
        assert_eq!(
            classify_window_event(WindowEvent::Closed),
            Some(UiEvent::Closed)
        );
        assert_eq!(
            classify_window_event(WindowEvent::Clicked { x: 4, y: 8 }),
            None
        );
        assert_eq!(
            classify_window_event(WindowEvent::Resized {
                width: 1,
                height: 1,
            }),
            None
        );
        assert_eq!(classify_window_event(WindowEvent::Paint), None);
    }

    #[test]
    fn route_click_event_delivers_the_deepest_node_and_misses_explicitly() {
        use sico_ui_renderer_d2d::tree::NodeKind;

        // window(320x160) > column > button "OK".
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let button = tree.insert(NodeKind::Button, Some(column)).unwrap();
        tree.set_text(button, "OK").unwrap();
        let layout = layout_compute(&tree, 320, 160).unwrap();

        // A click on the button resolves to the button (the deepest node), not
        // to its column or the root.
        let (cx, cy) = layout.rect(button).unwrap().center();
        assert_eq!(
            route_click_event(cx as i32, cy as i32, &tree, 320, 160),
            Ok(Some(UiEvent::Click(UiHandle { id: button })))
        );

        // A click in the window padding resolves to the root: the point is
        // inside the window but under NO child node. This is the correct
        // `Node(root)` attribution (STEP-0592), NOT the STEP-0585 "attribute
        // any click to the root" (which had no layout).
        assert_eq!(
            route_click_event(8, 8, &tree, 320, 160),
            Ok(Some(UiEvent::Click(UiHandle { id: root })))
        );

        // A click outside the window is an explicit `Hit::Miss` (`Ok(None)`),
        // never a fabricated event and never an error.
        assert_eq!(route_click_event(-1, -1, &tree, 320, 160), Ok(None));
        assert_eq!(route_click_event(400, 400, &tree, 320, 160), Ok(None));

        tree.set_enabled(button, false).unwrap();
        assert_eq!(
            route_click_event(cx as i32, cy as i32, &tree, 320, 160),
            Ok(None)
        );
        tree.set_enabled(button, true).unwrap();

        // A tree without a window root is a typed layout failure, never a
        // fabricated event.
        let empty = UiTree::new();
        assert_eq!(
            route_click_event(0, 0, &empty, 320, 160),
            Err(UiBackendError::NoWindow)
        );
        // A zero client size is a typed layout failure.
        assert_eq!(
            route_click_event(0, 0, &tree, 0, 160),
            Err(UiBackendError::InvalidArgument {
                which: "client-size"
            })
        );
    }

    #[test]
    #[cfg(windows)]
    fn real_backend_routes_dropdown_and_keyboard_focus() {
        let renderer = D2dUiRenderer::new().unwrap();
        let root = renderer.window("Interaction", 360, 300).unwrap();
        let column = renderer.column(root).unwrap();
        let button = renderer.button(column, "OK").unwrap();
        let dropdown = renderer
            .dropdown(column, &["zero".into(), "one".into()])
            .unwrap();
        let (width, height, tree) = renderer.backend.layout_input().unwrap();
        let layout = layout_compute(&tree, width, height).unwrap();
        let (x, y) = layout.rect(dropdown).unwrap().center();
        assert!(matches!(
            renderer.deliver_event(WindowEvent::Clicked { x: x as i32, y: y as i32 }),
            Delivery::Event(UiEvent::Click(UiHandle { id })) if id == dropdown
        ));
        let rects = sico_ui_renderer_d2d::presentation::popup_rects(&tree, &layout, dropdown, 0);
        let (x, y) = rects[1].1.center();
        assert!(matches!(
            renderer.deliver_event(WindowEvent::Clicked { x: x as i32, y: y as i32 }),
            Delivery::Event(UiEvent::Select(UiSelection { handle: UiHandle { id }, index: 1 })) if id == dropdown
        ));
        assert!(matches!(
            renderer.deliver_event_v11(WindowEvent::KeyDown {
                key: 0x09,
                shift: false
            }),
            Some(UiEventV11::Focus(_))
        ));
        renderer.set_focus(button).unwrap();
        assert_eq!(
            renderer.poll_event_v11(),
            Some(UiEventV11::Focus(UiHandle { id: button }))
        );
        renderer.run().unwrap();
        let presented = renderer.backend.read_presented_frame().unwrap();
        assert_eq!((presented.width(), presented.height()), (360, 300));
        renderer.close().unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn real_backend_refuses_disabled_activation_and_dismisses_popup() {
        let renderer = D2dUiRenderer::new().unwrap();
        let root = renderer.window("Negative", 360, 300).unwrap();
        let column = renderer.column(root).unwrap();
        let button = renderer.button(column, "OK").unwrap();
        let dropdown = renderer
            .dropdown(column, &["zero".into(), "one".into()])
            .unwrap();
        let (width, height, tree) = renderer.backend.layout_input().unwrap();
        let layout = layout_compute(&tree, width, height).unwrap();
        let (dx, dy) = layout.rect(dropdown).unwrap().center();

        // Focus a control, then disable it: Enter/Space must not emit click.
        renderer.set_focus(button).unwrap();
        assert_eq!(
            renderer.poll_event_v11(),
            Some(UiEventV11::Focus(UiHandle { id: button }))
        );
        renderer.set_enabled(button, false).unwrap();
        assert_eq!(
            renderer.deliver_event_v11(WindowEvent::KeyDown {
                key: 0x0D,
                shift: false
            }),
            None
        );
        assert_eq!(
            renderer.deliver_event_v11(WindowEvent::KeyDown {
                key: 0x20,
                shift: false
            }),
            None
        );

        // Disabled dropdown refuses pointer click and stays closed.
        renderer.set_enabled(dropdown, false).unwrap();
        assert!(matches!(
            renderer.deliver_event(WindowEvent::Clicked {
                x: dx as i32,
                y: dy as i32
            }),
            Delivery::Skip
        ));
        assert_eq!(
            renderer.presentation.lock().unwrap().overlay.open_dropdown,
            None
        );

        // Re-enable dropdown: Escape closes popup without emitting event.
        renderer.set_enabled(dropdown, true).unwrap();
        assert!(matches!(
            renderer.deliver_event(WindowEvent::Clicked {
                x: dx as i32,
                y: dy as i32
            }),
            Delivery::Event(UiEvent::Click(UiHandle { id })) if id == dropdown
        ));
        assert_eq!(
            renderer.presentation.lock().unwrap().overlay.open_dropdown,
            Some(dropdown)
        );
        assert_eq!(
            renderer.deliver_event_v11(WindowEvent::KeyDown {
                key: 0x1B,
                shift: false
            }),
            None
        );
        assert_eq!(
            renderer.presentation.lock().unwrap().overlay.open_dropdown,
            None
        );

        // Re-open dropdown: FocusLost closes popup and clears focus without emitting event.
        assert!(matches!(
            renderer.deliver_event(WindowEvent::Clicked {
                x: dx as i32,
                y: dy as i32
            }),
            Delivery::Event(UiEvent::Click(UiHandle { id })) if id == dropdown
        ));
        assert_eq!(renderer.deliver_event_v11(WindowEvent::FocusLost), None);
        {
            let state = renderer.presentation.lock().unwrap();
            assert_eq!(state.overlay.open_dropdown, None);
            assert_eq!(state.overlay.focused, None);
        }

        // Re-open dropdown: outside click dismisses popup with Delivery::Skip.
        assert!(matches!(
            renderer.deliver_event(WindowEvent::Clicked {
                x: dx as i32,
                y: dy as i32
            }),
            Delivery::Event(UiEvent::Click(UiHandle { id })) if id == dropdown
        ));
        assert!(matches!(
            renderer.deliver_event(WindowEvent::Clicked { x: 350, y: 290 }),
            Delivery::Skip
        ));
        assert_eq!(
            renderer.presentation.lock().unwrap().overlay.open_dropdown,
            None
        );

        renderer.close().unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn ui_v2_discriminants_and_refusals_match_rfc_0065() {
        assert_eq!(UiErrorV2::UnknownHandle as u8, 0);
        assert_eq!(UiErrorV2::WrongParentKind as u8, 1);
        assert_eq!(UiErrorV2::Limit as u8, 2);
        assert_eq!(UiErrorV2::NoWindow as u8, 3);
        assert_eq!(UiErrorV2::EventOverflow as u8, 4);
        assert_eq!(UiErrorV2::AuthorityDenied as u8, 5);
        assert_eq!(UiErrorV2::NotEnabled as u8, 6);
        assert_eq!(UiErrorV2::OutOfRange as u8, 7);
        assert_eq!(UiErrorV2::TextTooLong as u8, 8);
        assert_eq!(UiErrorV2::WrongRole as u8, 9);
        assert_eq!(UiErrorV2::ClosedOverlay as u8, 10);

        let renderer = D2dUiRenderer::new().unwrap();
        let root = renderer.window("U3Runner", 480, 420).unwrap();
        let col = renderer.column(root).unwrap();
        let text = renderer.text(col, "v1").unwrap();
        let btn = renderer.button(col, "ok").unwrap();
        let card = renderer.card(col).unwrap();
        let _divider = renderer.divider(card).unwrap();
        let check = renderer.checkbox(card, "c").unwrap();
        let toggle = renderer.toggle(card, "t").unwrap();
        let slider = renderer.slider(card, 0, 10, 4).unwrap();
        let input = renderer.text_input(card, "hint").unwrap();
        let scroll = renderer.scroll(col, 320, 120).unwrap();
        let tabs = renderer.tabs(scroll).unwrap();
        let _p0 = renderer.column(tabs).unwrap();

        assert_eq!(renderer.set_checked(check, true), Ok(true));
        assert_eq!(renderer.set_checked(toggle, true), Ok(true));
        assert_eq!(
            renderer.set_checked(btn, true),
            Err(UiErrorV2::WrongParentKind)
        );
        assert_eq!(renderer.slider(card, 10, 5, 7), Err(UiErrorV2::OutOfRange));
        assert_eq!(renderer.set_value(slider, 99), Err(UiErrorV2::OutOfRange));
        assert_eq!(renderer.set_value(slider, 7), Ok(true));
        assert_eq!(renderer.scroll(col, 0, 100), Err(UiErrorV2::OutOfRange));
        assert_eq!(renderer.set_scroll_offset(scroll, 0, 12), Ok(true));
        assert_eq!(renderer.set_active_tab(tabs, 1), Err(UiErrorV2::OutOfRange));
        assert_eq!(renderer.set_active_tab(tabs, 0), Ok(true));

        let over = "x".repeat(sico_ui_renderer_d2d::tree::MAX_TEXT_BYTES + 1);
        assert_eq!(
            renderer.set_text_v2(input, &over),
            Err(UiErrorV2::TextTooLong)
        );
        assert_eq!(renderer.set_text_v2(text, &over), Err(UiErrorV2::Limit));

        renderer.run().unwrap();
        renderer.close().unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn ui_v2_new_foundation_primitives_enforce_bounds_and_select_events() {
        let renderer = D2dUiRenderer::new().unwrap();
        let root = renderer.window("U2Foundation", 640, 420).unwrap();
        let col = renderer.column(root).unwrap();
        let title = renderer.text(col, "Title").unwrap();
        assert_eq!(renderer.set_text_role(title, 1), Ok(true));
        assert_eq!(renderer.set_text_role(title, 5), Err(UiErrorV2::OutOfRange));
        let badge = renderer.badge(col, "Ready", 2).unwrap();
        assert_eq!(renderer.badge(col, "Bad", 9), Err(UiErrorV2::OutOfRange));
        assert_eq!(
            renderer.set_text_role(badge, 0),
            Err(UiErrorV2::WrongParentKind)
        );

        let opts = vec!["Mica".to_owned(), "Prism".to_owned(), "Glass".to_owned()];
        let radio = renderer.radio_group(col, &opts).unwrap();
        assert_eq!(renderer.radio_group(col, &[]), Err(UiErrorV2::Limit));
        assert_eq!(renderer.set_selected(radio, 2), Ok(true));
        assert_eq!(renderer.set_selected(radio, 3), Err(UiErrorV2::OutOfRange));

        assert_eq!(renderer.spacer(col, -5), Err(UiErrorV2::OutOfRange));
        assert_eq!(renderer.spacer(col, 5000), Err(UiErrorV2::OutOfRange));
        let _sp = renderer.spacer(col, 16).unwrap();

        assert_eq!(
            renderer.set_theme("unknown-theme"),
            Err(UiErrorV2::OutOfRange)
        );
        assert_eq!(renderer.set_theme("cobalt-prism"), Ok(true));

        renderer.run().unwrap();
        let (_, _, tree) = renderer.backend.layout_input().unwrap();
        let layout = sico_ui_renderer_d2d::layout::compute(&tree, 640, 420).unwrap();
        let radio_rect = layout.rect(radio).unwrap();
        let opt_rects = sico_ui_renderer_d2d::layout::radio_option_rects(radio_rect, &opts);
        let (cx, cy) = opt_rects[1].center();
        assert!(matches!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: cx as i32,
                y: cy as i32
            }),
            Some(UiEventV2::Select(UiSelection { handle, index: 1 })) if handle.id == radio
        ));

        assert_eq!(renderer.split(col, 60), Err(UiErrorV2::OutOfRange));
        let split = renderer.split(col, 180).unwrap();
        let nav_col = renderer.column(split).unwrap();
        let nav_items = vec!["Home".to_owned(), "Design".to_owned()];
        let nav = renderer.nav_list(nav_col, &nav_items).unwrap();
        let _right_col = renderer.column(split).unwrap();
        assert_eq!(renderer.column(split), Err(UiError::Limit));
        renderer.run().unwrap();
        let (_, _, tree2) = renderer.backend.layout_input().unwrap();
        let layout2 = sico_ui_renderer_d2d::layout::compute(&tree2, 640, 420).unwrap();
        let nav_r = layout2.rect(nav).unwrap();
        let nrects = sico_ui_renderer_d2d::layout::nav_item_rects(nav_r, &nav_items);
        let (nx, ny) = nrects[1].center();
        assert!(matches!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: nx as i32,
                y: ny as i32
            }),
            Some(UiEventV2::Select(UiSelection { handle, index: 1 })) if handle.id == nav
        ));
        renderer.close().unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn ui_v2_interactive_event_routing_emits_typed_events() {
        let renderer = D2dUiRenderer::new().unwrap();
        let root = renderer.window("U3Events", 480, 420).unwrap();
        let col = renderer.column(root).unwrap();
        let check = renderer.checkbox(col, "Agree").unwrap();
        let slider = renderer.slider(col, 0, 10, 4).unwrap();
        let input = renderer.text_input(col, "hint").unwrap();
        renderer.set_text(input, "hello").unwrap();
        let tabs = renderer.tabs(col).unwrap();
        let _p0 = renderer.column(tabs).unwrap();
        let _p1 = renderer.column(tabs).unwrap();

        let (width, height, tree) = renderer.backend.layout_input().unwrap();
        let layout = layout_compute(&tree, width, height).unwrap();

        // Checkbox click toggles and emits Toggle.
        let (cx, cy) = layout.rect(check).unwrap().center();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: cx as i32,
                y: cy as i32
            }),
            Some(UiEventV2::Toggle(UiHandle { id: check }))
        );
        // Focused checkbox Space toggles again.
        renderer.set_focus(check).unwrap();
        let _ = renderer.poll_event_v11();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::KeyDown {
                key: 0x20,
                shift: false
            }),
            Some(UiEventV2::Toggle(UiHandle { id: check }))
        );
        // Slider Right arrow increments value and emits SliderChange.
        renderer.set_focus(slider).unwrap();
        let _ = renderer.poll_event_v11();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::KeyDown {
                key: 0x27,
                shift: false
            }),
            Some(UiEventV2::SliderChange(5))
        );
        // TextInput Enter emits TextSubmit.
        renderer.set_focus(input).unwrap();
        let _ = renderer.poll_event_v11();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::KeyDown {
                key: 0x0D,
                shift: false
            }),
            Some(UiEventV2::TextSubmit("hello".to_owned()))
        );
        // Clicking the right half of the tabs header switches to tab 1.
        let tr = layout.rect(tabs).unwrap();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: (tr.x + tr.width * 0.75) as i32,
                y: (tr.y + 8.0) as i32
            }),
            Some(UiEventV2::TabChange(1))
        );

        renderer.close().unwrap();
    }

    #[test]
    fn set_focus_on_disabled_control_returns_not_enabled_in_v11_and_v2() {
        if !cfg!(windows) {
            return;
        }
        let renderer = D2dUiRenderer::new().unwrap();
        let win = renderer.window("FocusNotEnabled", 320, 200).unwrap();
        let col = renderer.column(win).unwrap();
        let label = renderer.text(col, "Caption").unwrap();
        let btn = renderer.button(col, "Action").unwrap();
        assert_eq!(renderer.set_focus(999), Err(UiErrorV11::UnknownHandle));
        assert_eq!(renderer.set_focus(label), Err(UiErrorV11::WrongParentKind));
        renderer.set_enabled(btn, false).unwrap();
        let err_v11 = renderer.set_focus(btn).unwrap_err();
        assert_eq!(err_v11, UiErrorV11::NotEnabled);
        assert_eq!(UiErrorV2::from(err_v11), UiErrorV2::NotEnabled);
        renderer.set_enabled(btn, true).unwrap();
        assert_eq!(renderer.set_focus(btn), Ok(true));
        assert_eq!(
            renderer.poll_event_v11(),
            Some(UiEventV11::Focus(UiHandle { id: btn }))
        );
        renderer.close().unwrap();
    }

    #[test]
    fn text_input_char_input_and_backspace_emit_text_change() {
        if !cfg!(windows) {
            return;
        }
        let renderer = D2dUiRenderer::new().unwrap();
        let win = renderer.window("TextInputChars", 360, 200).unwrap();
        let col = renderer.column(win).unwrap();
        let input = renderer.text_input(col, "hint").unwrap();
        let (width, height, tree) = renderer.backend.layout_input().unwrap();
        let layout = layout_compute(&tree, width, height).unwrap();
        let (ix, iy) = layout.rect(input).unwrap().center();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: ix as i32,
                y: iy as i32
            }),
            Some(UiEventV2::Focus(UiHandle { id: input }))
        );
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::CharInput('A')),
            Some(UiEventV2::TextChange("A".to_owned()))
        );
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::CharInput('中')),
            Some(UiEventV2::TextChange("A中".to_owned()))
        );
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::CharInput('\u{0008}')),
            Some(UiEventV2::TextChange("A".to_owned()))
        );
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::KeyDown {
                key: 0x0D,
                shift: false
            }),
            Some(UiEventV2::TextSubmit("A".to_owned()))
        );
        renderer.close().unwrap();
    }

    #[test]
    fn slider_pointer_drag_updates_value_and_clears_on_release() {
        if !cfg!(windows) {
            return;
        }
        let renderer = D2dUiRenderer::new().unwrap();
        let win = renderer.window("SliderDrag", 360, 200).unwrap();
        let col = renderer.column(win).unwrap();
        let slider = renderer.slider(col, 0, 100, 10).unwrap();
        let (width, height, tree) = renderer.backend.layout_input().unwrap();
        let layout = layout_compute(&tree, width, height).unwrap();
        let rect = layout.rect(slider).unwrap();
        let sy = rect.center().1 as i32;
        let x25 = (rect.x + rect.width * 0.25) as i32;
        let x75 = (rect.x + rect.width * 0.75) as i32;
        let x90 = (rect.x + rect.width * 0.90) as i32;

        assert!(matches!(
            renderer.deliver_event_v2(WindowEvent::Clicked { x: x25, y: sy }),
            Some(UiEventV2::SliderChange(v)) if (20..=30).contains(&v)
        ));
        assert!(matches!(
            renderer.deliver_event_v2(WindowEvent::PointerMoved { x: x75, y: sy }),
            Some(UiEventV2::SliderChange(v)) if (70..=80).contains(&v)
        ));
        let _ = renderer.deliver_event_v2(WindowEvent::LeftButtonUp { x: x75, y: sy });
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::PointerMoved { x: x90, y: sy }),
            None
        );
        renderer.close().unwrap();
    }

    #[test]
    fn scroll_mouse_wheel_updates_scroll_offset_bounded_to_extent() {
        if !cfg!(windows) {
            return;
        }
        let renderer = D2dUiRenderer::new().unwrap();
        let win = renderer.window("ScrollWheel", 400, 300).unwrap();
        let col = renderer.column(win).unwrap();
        let scroll = renderer.scroll(col, 300, 80).unwrap();
        for i in 0..8 {
            renderer.text(scroll, &format!("Row {i}")).unwrap();
        }
        let (width, height, tree) = renderer.backend.layout_input().unwrap();
        let layout = layout_compute(&tree, width, height).unwrap();
        let (sx, sy) = layout.rect(scroll).unwrap().center();

        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::MouseWheel {
                x: sx as i32,
                y: sy as i32,
                delta: -120
            }),
            None
        );
        let (_, _, tree_after) = renderer.backend.layout_input().unwrap();
        assert_eq!(tree_after.node(scroll).unwrap().scroll_offset, (0, 32));

        // Scroll back up clamps at 0.
        let _ = renderer.deliver_event_v2(WindowEvent::MouseWheel {
            x: sx as i32,
            y: sy as i32,
            delta: 120,
        });
        let _ = renderer.deliver_event_v2(WindowEvent::MouseWheel {
            x: sx as i32,
            y: sy as i32,
            delta: 120,
        });
        let (_, _, tree_top) = renderer.backend.layout_input().unwrap();
        assert_eq!(tree_top.node(scroll).unwrap().scroll_offset, (0, 0));
        renderer.close().unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn ui_v2_six_desktop_controls_and_desktop_integration_route_events() {
        let renderer = D2dUiRenderer::new().unwrap();
        let win = renderer.window("DesktopControls", 800, 600).unwrap();
        let col = renderer.column(win).unwrap();

        let table = renderer
            .table(col, &["Name".to_owned(), "State".to_owned()], 3)
            .unwrap();
        assert_eq!(
            renderer.set_table_rows(table, "a\t1\nb\t2\nc\t3\nd\t4"),
            Ok(true)
        );
        let tv = renderer.tree_view(col, 3).unwrap();
        assert_eq!(
            renderer.set_tree_items(tv, "0\t1\t1\tsrc\n1\t0\t0\tmain.sico"),
            Ok(true)
        );
        let ta = renderer.text_area(col, "notes", 3).unwrap();
        let menu = renderer
            .context_menu(col, &["Copy".to_owned(), "Paste".to_owned()])
            .unwrap();
        let modal = renderer.modal(col, "Confirm").unwrap();
        let toast = renderer.toast(col).unwrap();
        assert_eq!(renderer.toast_push(toast, "Saved", 2), Ok(true));
        assert_eq!(renderer.toast_clear(toast), Ok(true));

        let (width, height, tree) = renderer.backend.layout_input().unwrap();
        let layout = layout_compute(&tree, width, height).unwrap();

        // Table row click emits Select(table, 1) and wheel scrolls.
        let tr = layout.rect(table).unwrap();
        let row1_y = tr.y + sico_ui_renderer_d2d::layout::TABLE_HEADER_HEIGHT + 30.0;
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: (tr.x + 20.0) as i32,
                y: row1_y as i32,
            }),
            Some(UiEventV2::Select(UiSelection {
                handle: UiHandle { id: table },
                index: 1,
            }))
        );
        let _ = renderer.deliver_event_v2(WindowEvent::MouseWheel {
            x: (tr.x + 20.0) as i32,
            y: row1_y as i32,
            delta: -120,
        });
        assert_eq!(
            renderer
                .backend
                .layout_input()
                .unwrap()
                .2
                .node(table)
                .unwrap()
                .scroll_row,
            1
        );

        // TreeView chevron click toggles expanded flag.
        let tvr = layout.rect(tv).unwrap();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: (tvr.x + 12.0) as i32,
                y: (tvr.y + 10.0) as i32,
            }),
            Some(UiEventV2::Select(UiSelection {
                handle: UiHandle { id: tv },
                index: 0,
            }))
        );
        assert!(
            !renderer
                .backend
                .layout_input()
                .unwrap()
                .2
                .node(tv)
                .unwrap()
                .tree_items[0]
                .expanded
        );

        // TextArea focus, char input, Enter newline, and IME commit.
        let (tax, tay) = layout.rect(ta).unwrap().center();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: tax as i32,
                y: tay as i32,
            }),
            Some(UiEventV2::Focus(UiHandle { id: ta }))
        );
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::CharInput('X')),
            Some(UiEventV2::TextChange("X".to_owned()))
        );
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::KeyDown {
                key: 0x0D,
                shift: false,
            }),
            Some(UiEventV2::TextChange("X\n".to_owned()))
        );
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::ImeCommit("中文".to_owned())),
            Some(UiEventV2::TextChange("X\n中文".to_owned()))
        );

        // Right-click opens ContextMenu; clicking option 1 selects & closes.
        let _ = renderer.deliver_event_v2(WindowEvent::RightClicked { x: 100, y: 120 });
        let (w2, h2, t2) = renderer.backend.layout_input().unwrap();
        let l2 = layout_compute(&t2, w2, h2).unwrap();
        let mr = l2.rect(menu).unwrap();
        assert!(t2.node(menu).unwrap().overlay_open);
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: (mr.x + 20.0) as i32,
                y: (mr.y + 4.0 + sico_ui_renderer_d2d::layout::CONTEXT_MENU_ITEM_HEIGHT + 6.0)
                    as i32,
            }),
            Some(UiEventV2::Select(UiSelection {
                handle: UiHandle { id: menu },
                index: 1,
            }))
        );
        assert!(
            !renderer
                .backend
                .layout_input()
                .unwrap()
                .2
                .node(menu)
                .unwrap()
                .overlay_open
        );

        // Modal close button closes modal and emits Click(modal).
        renderer.set_modal_open(modal, true).unwrap();
        let (w3, h3, t3) = renderer.backend.layout_input().unwrap();
        let l3 = layout_compute(&t3, w3, h3).unwrap();
        let close_r = sico_ui_renderer_d2d::layout::modal_close_rect(l3.rect(modal).unwrap());
        let (clx, cly) = close_r.center();
        assert_eq!(
            renderer.deliver_event_v2(WindowEvent::Clicked {
                x: clx as i32,
                y: cly as i32,
            }),
            Some(UiEventV2::Click(UiHandle { id: modal }))
        );

        // Drag-and-drop queues paths and take_dropped_files drains them.
        let _ = renderer.deliver_event_v2(WindowEvent::FilesDropped(vec![
            "a.png".to_owned(),
            "b.png".to_owned(),
        ]));
        assert_eq!(renderer.take_dropped_files(), Ok("a.png\nb.png".to_owned()));
        assert_eq!(renderer.take_dropped_files(), Ok(String::new()));

        // Default-deny clipboard refusal via Ui1State when clipboard grant is false.
        let host =
            UiHost::with_backend(UiGrants { window: true }, Arc::new(FixtureRenderer::new()));
        assert!(host.state().allows());
        assert!(!host.state().allows_clipboard());
        assert!(host.with_clipboard_grant(true).state().allows_clipboard());

        renderer.close().unwrap();
    }
}
