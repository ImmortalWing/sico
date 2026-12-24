//! The guest-facing windowed backend: the D2D tree + the OS shell, composed.
//!
//! [`WindowedUiBackend`] is the production seam the runner's `ui@1` binding
//! wraps: it owns the offscreen tree ([`D2dUiBackend`]) and a real OS window
//! ([`WindowShell`]) and answers the thirteen `ui@1` operations. It is the
//! slice that turns the STEP-0338 renderer core + the STEP-0577 window shell
//! into one `Send + Sync` object a runner can hold.
//!
//! Threading model: the shell owns the OS window and its message pump, and a
//! Win32 window is thread-affine — every message must be pumped on the thread
//! that created it. So the shell lives on a dedicated worker thread and this
//! object talks to it over a request/reply channel. The tree stays on the
//! caller thread (it is pure data behind a `Mutex`). Every call is a bounded
//! synchronous request; a lost shell thread is a typed [`UiBackendError`], never
//! a panic. This is what makes the struct `Send + Sync` **without** any
//! `unsafe impl`: `Sender`/`Receiver`/`JoinHandle` are all `Send + Sync`, and
//! the shell's `!Send` state never leaves its thread.
//!
//! Scope honesty (mirrors [`WindowShell`] and the `ui@1` contract):
//!
//! - authority is **not** part of this crate: the grant check and the
//!   default-deny gate stay in the runner (ADR-0018 §4);
//! - `poll_event` returns [`WindowEvent`] (client coordinates), **not** a
//!   `click(handle)`/`select`: the `ui@1` `click(ui-handle)` /
//!   `select(ui-selection)` variants **exist** (RFC-0052 §2), but point→handle
//!   hit-testing needs the renderer layout, which is the next slice, so this
//!   backend honestly delivers no node handle for a click;
//! - the guest-facing `ui-error` set has no render-failure discriminant, so a
//!   window-creation or present failure is reported here as
//!   [`UiBackendError::RenderFailed`] and the **runner** decides how to map it
//!   to the closed `ui-error` set (it collapses to `no-window`, documented in
//!   the runner binding);
//! - no M24 §3 gate is flipped by this module.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::backend::D2dUiBackend;
use crate::error::UiBackendError;
use crate::events::{RawMessage, WindowEvent};
use crate::frame::Frame;
use crate::layout::{Hit, Layout, compute as layout_compute};
use crate::presentation::{MOTION_STEP_INTERVAL_MS, PresentationOverlay, ease_for_profile};
use crate::render;
use crate::shell::{MAX_TITLE_BYTES, MotionConfig, PresentationMode, WindowShell, WindowState};
use crate::theme::{MotionProfile, ThemeSpec};
use crate::tree::{ButtonRole, UiTree};

/// The accepted client-size range in 96-DPI logical pixels. Mirrors the tree's
/// window-size budget so a size the tree would reject is refused before the OS
/// window is created (a typed refusal, never a half-created window).
pub const MAX_WINDOW_SIDE: u32 = 16_384;

/// The host-side cap on one [`WindowedUiBackend::wait_event`] timeout, in
/// milliseconds.
///
/// A wait is always bounded so the shell thread wakes at least this often and
/// keeps servicing pending commands (`Shutdown`, a lost shell thread, a
/// pending `Present`). Without the cap, a caller that asks for a very large
/// timeout would block the shell thread unboundedly and no shutdown could
/// reach it. A caller asking for more than the cap gets the cap — still
/// non-spinning, still near-zero CPU (a handful of wakeups per idle second).
///
/// The unit is the `u32` milliseconds `MsgWaitForMultipleObjects` takes; the
/// guest-facing `u64` timeout is clamped to it before the call.
pub const MAX_EVENT_WAIT_MS: u32 = 1_000;

/// One command the shell thread executes on its window.
enum ShellCommand {
    /// Creates the OS window with the requested client size.
    Create {
        title: String,
        width: u32,
        height: u32,
    },
    /// Presents one already-rendered frame (a pure byte copy, STEP-0577).
    Present(Frame),
    /// Syncs the host tree + guest overlay in interactive mode, applies any
    /// active/instant motion state, renders, and presents synchronously.
    SyncAndPresent {
        tree: UiTree,
        width: u32,
        height: u32,
        overlay: PresentationOverlay,
    },
    /// Pumps the message queue once and returns the next delivered event.
    Pump,
    /// Blocks the shell thread for at most `timeout_ms` for a message, then
    /// pumps once and returns the next delivered event (the bounded,
    /// non-spinning wait).
    Wait { timeout_ms: u32 },
    /// Reads back the last presented frame from the DIB.
    ReadPresented,
    /// Reads the current client size from the OS.
    ClientSize,
    /// Reads the current stepped presentation overlay snapshot.
    OverlaySnapshot,
    /// Posts a raw OS window message for deterministic real-window testing.
    PostRawMessageForTest(RawMessage),
    /// Overrides the cached reduced-motion flag for deterministic tests.
    SetReducedMotionForTest(bool),
    /// Updates the OS window title.
    SetTitle(String),
    /// Updates the OS window state (`Normal`/`Minimized`/`Maximized`).
    SetWindowState(WindowState),
    /// Creates or updates the system tray icon tooltip.
    TraySet(String),
    /// Clears the system tray icon if present.
    TrayClear,
    /// Posts a `WM_CLOSE`.
    Close,
    /// Destroys the window (idempotent).
    Destroy,
    /// Ends the loop; the shell thread returns and the window is destroyed.
    Shutdown,
}

/// One reply from the shell thread.
enum ShellReply {
    /// The shell finished its one-time setup, reporting cached `reduced_motion`.
    Ready(Result<bool, UiBackendError>),
    /// The result of a `Create` command.
    Create(Result<(), UiBackendError>),
    /// The result of a `Present` or `SyncAndPresent` command.
    Present(Result<(), UiBackendError>),
    /// The result of a `Pump` command.
    Pump(Option<WindowEvent>),
    /// The result of a `Wait` command.
    Wait(Result<Option<WindowEvent>, UiBackendError>),
    /// The result of a `ReadPresented` command.
    ReadPresented(Result<Frame, UiBackendError>),
    /// The result of a `ClientSize` command.
    ClientSize(Result<(u32, u32), UiBackendError>),
    /// The result of an `OverlaySnapshot` command.
    OverlaySnapshot(PresentationOverlay),
    /// The result of a `PostRawMessageForTest` command.
    PostRawMessageForTest(Result<(), UiBackendError>),
    /// The result of a `SetReducedMotionForTest` command.
    SetReducedMotionForTest,
    /// Result of `SetTitle`, `SetWindowState`, `TraySet`, or `TrayClear`.
    ShellOp(Result<(), UiBackendError>),
    /// The result of a `Close` command.
    Close(Result<(), UiBackendError>),
    /// The result of a `Destroy` command.
    Destroy(Result<(), UiBackendError>),
}

#[derive(Clone, Copy, Debug)]
struct TransitionChannel {
    current: f32,
    start: f32,
    target: f32,
    elapsed_ms: f32,
    duration_ms: f32,
    active: bool,
}

impl TransitionChannel {
    #[allow(clippy::cast_precision_loss)]
    fn new(duration_ms: u64) -> Self {
        Self {
            current: 0.0,
            start: 0.0,
            target: 0.0,
            elapsed_ms: 0.0,
            duration_ms: duration_ms as f32,
            active: false,
        }
    }

    fn set_target(&mut self, target: f32, animate: bool) {
        let target = target.clamp(0.0, 1.0);
        if !animate {
            self.current = target;
            self.start = target;
            self.target = target;
            self.elapsed_ms = self.duration_ms;
            self.active = false;
            return;
        }
        if (self.target - target).abs() > f32::EPSILON
            || (!self.active && (self.current - target).abs() > f32::EPSILON)
        {
            self.start = self.current;
            self.target = target;
            self.elapsed_ms = 0.0;
            self.active = (self.start - self.target).abs() > f32::EPSILON;
        }
    }

    fn reset_and_animate(&mut self, from: f32, target: f32, animate: bool) {
        let from = from.clamp(0.0, 1.0);
        let target = target.clamp(0.0, 1.0);
        if !animate {
            self.current = target;
            self.start = target;
            self.target = target;
            self.elapsed_ms = self.duration_ms;
            self.active = false;
            return;
        }
        self.current = from;
        self.start = from;
        self.target = target;
        self.elapsed_ms = 0.0;
        self.active = (from - target).abs() > f32::EPSILON;
    }

    fn step(&mut self, dt_ms: f32, profile: MotionProfile) -> bool {
        if !self.active {
            return false;
        }
        let prev = self.current;
        self.elapsed_ms = (self.elapsed_ms + dt_ms.max(0.0)).min(self.duration_ms);
        let progress = if self.duration_ms <= 0.0 {
            1.0
        } else {
            (self.elapsed_ms / self.duration_ms).clamp(0.0, 1.0)
        };
        if progress >= 1.0 {
            self.current = self.target;
            self.active = false;
        } else {
            self.current =
                self.start + (self.target - self.start) * ease_for_profile(profile, progress);
        }
        (self.current - prev).abs() > f32::EPSILON || !self.active
    }

    #[allow(clippy::cast_precision_loss)]
    fn set_duration_ms(&mut self, duration_ms: u64) {
        self.duration_ms = duration_ms as f32;
    }
}

/// Interactive shell-thread motion state and monotonic `Instant` interpolator.
///
/// Lives exclusively on the shell thread (`ADR-0022 §Decision 1`); the offline
/// renderer path never reads any clock or touches this state.
struct InteractiveMotionState {
    mode: PresentationMode,
    motion_config: MotionConfig,
    theme: Option<ThemeSpec>,
    motion_profile: MotionProfile,
    reduced_motion: bool,
    last_step: Option<Instant>,
    cached: Option<(UiTree, u32, u32, Layout)>,
    guest_focused: Option<u64>,
    guest_open_dropdown: Option<u64>,
    guest_dropdown_scroll: u64,
    target_hovered: Option<u64>,
    active_hovered: Option<u64>,
    target_pressed: Option<u64>,
    active_pressed: Option<u64>,
    hover_ch: TransitionChannel,
    press_ch: TransitionChannel,
    popup_ch: TransitionChannel,
    fade_ch: TransitionChannel,
    dirty: bool,
}

impl InteractiveMotionState {
    fn new(
        mode: PresentationMode,
        motion_config: MotionConfig,
        theme: Option<ThemeSpec>,
        reduced_motion: bool,
    ) -> Self {
        let profile = theme
            .unwrap_or_else(crate::theme::active_theme)
            .resolve()
            .motion;
        Self {
            mode,
            motion_config,
            theme,
            motion_profile: profile,
            reduced_motion,
            last_step: None,
            cached: None,
            guest_focused: None,
            guest_open_dropdown: None,
            guest_dropdown_scroll: 0,
            target_hovered: None,
            active_hovered: None,
            target_pressed: None,
            active_pressed: None,
            hover_ch: TransitionChannel::new(profile.hover_press_ms()),
            press_ch: TransitionChannel::new(profile.hover_press_ms()),
            popup_ch: TransitionChannel::new(profile.popup_expand_ms()),
            fade_ch: TransitionChannel::new(profile.overlay_fade_ms()),
            dirty: false,
        }
    }

    fn apply_motion_profile(&mut self, profile: MotionProfile) {
        if self.motion_profile == profile {
            return;
        }
        self.motion_profile = profile;
        self.hover_ch.set_duration_ms(profile.hover_press_ms());
        self.press_ch.set_duration_ms(profile.hover_press_ms());
        self.popup_ch.set_duration_ms(profile.popup_expand_ms());
        self.fade_ch.set_duration_ms(profile.overlay_fade_ms());
    }

    fn is_motion_active(&self) -> bool {
        self.mode == PresentationMode::Interactive
            && self.motion_config.motion_enabled
            && !self.reduced_motion
    }

    fn has_active_transition(&self) -> bool {
        self.hover_ch.active || self.press_ch.active || self.popup_ch.active || self.fade_ch.active
    }

    fn current_overlay(&self) -> PresentationOverlay {
        PresentationOverlay {
            focused: self.guest_focused,
            open_dropdown: self.guest_open_dropdown,
            dropdown_scroll: self.guest_dropdown_scroll,
            hovered: self.active_hovered,
            pressed: self.active_pressed,
            hover_t: self.hover_ch.current,
            pressed_t: self.press_ch.current,
            popup_expand_t: self.popup_ch.current,
            overlay_fade_t: self.fade_ch.current,
        }
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        if !self.is_motion_active() {
            // Snap any in-flight transitions immediately when reduced motion turns on.
            let hover_target = if self.target_hovered.is_some() {
                1.0
            } else {
                0.0
            };
            self.hover_ch.set_target(hover_target, false);
            if self.target_hovered.is_none() {
                self.active_hovered = None;
            }
            let press_target = if self.target_pressed.is_some() {
                1.0
            } else {
                0.0
            };
            self.press_ch.set_target(press_target, false);
            if self.target_pressed.is_none() {
                self.active_pressed = None;
            }
            let popup_target = if self.guest_open_dropdown.is_some() {
                1.0
            } else {
                0.0
            };
            self.popup_ch.set_target(popup_target, false);
            let fade_target = if self.guest_open_dropdown.is_some() || self.guest_focused.is_some()
            {
                1.0
            } else {
                0.0
            };
            self.fade_ch.set_target(fade_target, false);
            self.last_step = None;
        }
    }

    fn sync_guest_state(
        &mut self,
        tree: UiTree,
        width: u32,
        height: u32,
        overlay: &PresentationOverlay,
    ) {
        let layout = layout_compute(&tree, width, height).ok();
        if let Some(handle) = self.target_hovered
            && !tree
                .node(handle)
                .is_some_and(|node| node.enabled && node.kind.is_focusable())
        {
            self.target_hovered = None;
            self.active_hovered = None;
            self.hover_ch.set_target(0.0, false);
        }
        if let Some(handle) = self.target_pressed
            && !tree
                .node(handle)
                .is_some_and(|node| node.enabled && node.kind.is_focusable())
        {
            self.target_pressed = None;
            self.active_pressed = None;
            self.press_ch.set_target(0.0, false);
        }
        let profile = tree
            .theme()
            .or(self.theme)
            .unwrap_or_else(crate::theme::active_theme)
            .resolve()
            .motion;
        self.apply_motion_profile(profile);
        self.cached = layout.map(|l| (tree, width, height, l));

        let animate = self.is_motion_active();
        if overlay.focused != self.guest_focused {
            self.guest_focused = overlay.focused;
            if overlay.focused.is_some() {
                self.fade_ch.reset_and_animate(0.0, 1.0, animate);
            } else if overlay.open_dropdown.is_none() {
                self.fade_ch.set_target(0.0, false);
            }
        }
        if overlay.open_dropdown != self.guest_open_dropdown {
            self.guest_open_dropdown = overlay.open_dropdown;
            if overlay.open_dropdown.is_some() {
                self.popup_ch.reset_and_animate(0.0, 1.0, animate);
                self.fade_ch.reset_and_animate(0.0, 1.0, animate);
            } else {
                self.popup_ch.set_target(0.0, false);
                if self.guest_focused.is_some() {
                    self.fade_ch.set_target(1.0, false);
                } else {
                    self.fade_ch.set_target(0.0, false);
                }
            }
        }
        if !animate {
            if self.guest_open_dropdown.is_some() {
                self.popup_ch.set_target(1.0, false);
                self.fade_ch.set_target(1.0, false);
            } else if self.guest_focused.is_some() {
                self.fade_ch.set_target(1.0, false);
            }
        }
        self.guest_dropdown_scroll = overlay.dropdown_scroll;
        if self.has_active_transition() && self.last_step.is_none() {
            self.last_step = Some(Instant::now());
        }
    }

    fn set_hover(&mut self, handle: Option<u64>) {
        if handle == self.target_hovered {
            return;
        }
        self.target_hovered = handle;
        let animate = self.is_motion_active();
        match (self.active_hovered, handle) {
            (_, Some(next)) => {
                if self.active_hovered == Some(next) {
                    self.hover_ch.set_target(1.0, animate);
                } else {
                    self.active_hovered = Some(next);
                    self.hover_ch.reset_and_animate(0.0, 1.0, animate);
                }
            }
            (Some(_), None) => {
                self.hover_ch.set_target(0.0, animate);
                if !animate || !self.hover_ch.active {
                    self.active_hovered = None;
                }
            }
            (None, None) => {}
        }
        self.dirty = true;
        if self.has_active_transition() && self.last_step.is_none() {
            self.last_step = Some(Instant::now());
        }
    }

    fn set_pressed(&mut self, handle: Option<u64>) {
        if handle == self.target_pressed {
            return;
        }
        self.target_pressed = handle;
        let animate = self.is_motion_active();
        match (self.active_pressed, handle) {
            (_, Some(next)) => {
                if self.active_pressed == Some(next) {
                    self.press_ch.set_target(1.0, animate);
                } else {
                    self.active_pressed = Some(next);
                    self.press_ch.reset_and_animate(0.0, 1.0, animate);
                }
            }
            (Some(_), None) => {
                self.press_ch.set_target(0.0, animate);
                if !animate || !self.press_ch.active {
                    self.active_pressed = None;
                }
            }
            (None, None) => {}
        }
        self.dirty = true;
        if self.has_active_transition() && self.last_step.is_none() {
            self.last_step = Some(Instant::now());
        }
    }

    fn hit_interactive(&self, x: i32, y: i32) -> Option<u64> {
        let (tree, _, _, layout) = self.cached.as_ref()?;
        match layout.hit(x, y) {
            Hit::Node(handle)
                if tree
                    .node(handle)
                    .is_some_and(|node| node.enabled && node.kind.is_focusable()) =>
            {
                Some(handle)
            }
            Hit::Node(_) | Hit::Miss => None,
        }
    }

    /// Processes one pumped `WindowEvent`. Returns `true` when the event is
    /// presentation-only and consumed on the shell thread without waking the
    /// guest.
    fn handle_event(&mut self, event: &WindowEvent) -> bool {
        match *event {
            WindowEvent::PointerMoved { x, y } => {
                let hit = self.hit_interactive(x, y);
                self.set_hover(hit);
                true
            }
            WindowEvent::PointerLeft => {
                self.set_hover(None);
                self.set_pressed(None);
                true
            }
            WindowEvent::LeftButtonUp { .. } => {
                self.set_pressed(None);
                true
            }
            WindowEvent::Clicked { x, y } => {
                let hit = self.hit_interactive(x, y);
                self.set_pressed(hit);
                false
            }
            WindowEvent::Resized { width, height } => {
                if width > 0
                    && height > 0
                    && let Some((ref tree, ref mut cached_w, ref mut cached_h, ref mut layout)) =
                        self.cached
                    && let Ok(next_layout) = layout_compute(tree, width, height)
                {
                    *cached_w = width;
                    *cached_h = height;
                    *layout = next_layout;
                }
                false
            }
            WindowEvent::Closed
            | WindowEvent::Paint
            | WindowEvent::KeyDown { .. }
            | WindowEvent::FocusLost
            | WindowEvent::CharInput(_)
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::RightClicked { .. }
            | WindowEvent::ImeCompose(_)
            | WindowEvent::ImeCommit(_)
            | WindowEvent::FilesDropped(_)
            | WindowEvent::TrayActivated
            | WindowEvent::ClipboardShortcut(_) => false,
        }
    }

    fn step_clock(&mut self, now: Instant) -> bool {
        if !self.has_active_transition() {
            self.last_step = None;
            return std::mem::take(&mut self.dirty);
        }
        let prev = self.last_step.unwrap_or(now);
        self.last_step = Some(now);
        let dt_ms = now.saturating_duration_since(prev).as_secs_f32() * 1000.0;
        let mut changed = std::mem::take(&mut self.dirty);
        let profile = self.motion_profile;
        changed |= self.hover_ch.step(dt_ms, profile);
        changed |= self.press_ch.step(dt_ms, profile);
        changed |= self.popup_ch.step(dt_ms, profile);
        changed |= self.fade_ch.step(dt_ms, profile);
        if !self.hover_ch.active && self.target_hovered.is_none() {
            self.active_hovered = None;
        }
        if !self.press_ch.active && self.target_pressed.is_none() {
            self.active_pressed = None;
        }
        if !self.has_active_transition() {
            self.last_step = None;
        }
        changed
    }

    fn present_if_dirty(&mut self, shell: &mut WindowShell) -> Result<(), UiBackendError> {
        if !self.step_clock(Instant::now()) {
            return Ok(());
        }
        let Some((ref tree, width, height, _)) = self.cached else {
            return Ok(());
        };
        if shell.client_size().is_err() {
            return Ok(());
        }
        let overlay = self.current_overlay();
        let frame = match tree.theme().or(self.theme) {
            Some(theme) => {
                render::render_frame_overlay_with_theme(tree, width, height, &overlay, theme)?
            }
            None => render::render_frame_overlay(tree, width, height, &overlay)?,
        };
        shell.present_frame(&frame)
    }
}

struct ShellRenderGuard;

impl Drop for ShellRenderGuard {
    fn drop(&mut self) {
        render::clear_thread_context();
    }
}

fn pump_interactive(
    shell: &mut WindowShell,
    motion: &mut InteractiveMotionState,
) -> Option<WindowEvent> {
    let _ = motion.present_if_dirty(shell);
    loop {
        let event = shell.pump_once()?;
        if motion.handle_event(&event) {
            let _ = motion.present_if_dirty(shell);
            continue;
        }
        let _ = motion.present_if_dirty(shell);
        return Some(event);
    }
}

fn wait_interactive(
    shell: &mut WindowShell,
    motion: &mut InteractiveMotionState,
    timeout_ms: u32,
) -> Result<Option<WindowEvent>, UiBackendError> {
    if timeout_ms == 0 {
        return Ok(pump_interactive(shell, motion));
    }
    if let Some(event) = pump_interactive(shell, motion) {
        return Ok(Some(event));
    }
    let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
    loop {
        motion.present_if_dirty(shell)?;
        let now = Instant::now();
        if now >= deadline {
            return Ok(None);
        }
        let remaining_ms =
            u32::try_from(deadline.saturating_duration_since(now).as_millis()).unwrap_or(u32::MAX);
        if remaining_ms == 0 {
            return Ok(None);
        }
        let step_ms = if motion.has_active_transition() {
            remaining_ms.clamp(1, MOTION_STEP_INTERVAL_MS)
        } else {
            remaining_ms
        };
        if let Some(event) = shell.wait_pump(step_ms)? {
            let consumed = motion.handle_event(&event);
            motion.present_if_dirty(shell)?;
            if !consumed {
                return Ok(Some(event));
            }
        } else {
            motion.present_if_dirty(shell)?;
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }
}

/// The shell-thread body: it owns the [`WindowShell`] for its whole lifetime.
///
/// The channels are borrowed: the thread closure that owns them moves them into
/// the spawned thread and this body borrows them for its lifetime.
#[allow(clippy::too_many_lines)]
fn shell_thread(
    cmd_rx: &Receiver<ShellCommand>,
    reply_tx: &Sender<ShellReply>,
    mode: PresentationMode,
    motion_config: MotionConfig,
    theme: Option<ThemeSpec>,
) {
    let _render_guard = ShellRenderGuard;
    // The window class registration and the DPI-awareness request are process
    // wide and must happen on the thread that owns the window.
    let mut shell = match WindowShell::new_with_mode(mode) {
        Ok(shell) => shell,
        Err(error) => {
            let _ = reply_tx.send(ShellReply::Ready(Err(error)));
            return;
        }
    };
    let reduced_motion = shell.reduced_motion();
    let mut motion = InteractiveMotionState::new(mode, motion_config, theme, reduced_motion);
    if reply_tx
        .send(ShellReply::Ready(Ok(reduced_motion)))
        .is_err()
    {
        return;
    }
    while let Ok(command) = cmd_rx.recv() {
        let reply = match command {
            ShellCommand::Create {
                title,
                width,
                height,
            } => ShellReply::Create(shell.create_window(&title, width, height)),
            ShellCommand::Present(frame) => ShellReply::Present(shell.present_frame(&frame)),
            ShellCommand::SyncAndPresent {
                tree,
                width,
                height,
                overlay,
            } => {
                motion.sync_guest_state(tree, width, height, &overlay);
                let effective = motion.current_overlay();
                let result = if let Some((ref cached_tree, w, h, _)) = motion.cached {
                    // Match the animation redraw path after a guest theme change.
                    match cached_tree.theme().or(theme) {
                        Some(spec) => render::render_frame_overlay_with_theme(
                            cached_tree,
                            w,
                            h,
                            &effective,
                            spec,
                        ),
                        None => render::render_frame_overlay(cached_tree, w, h, &effective),
                    }
                    .and_then(|frame| shell.present_frame(&frame))
                } else {
                    match theme {
                        Some(spec) => render::render_frame_overlay_with_theme(
                            &UiTree::default(),
                            width,
                            height,
                            &effective,
                            spec,
                        ),
                        None => render::render_frame_overlay(
                            &UiTree::default(),
                            width,
                            height,
                            &effective,
                        ),
                    }
                    .and_then(|frame| shell.present_frame(&frame))
                };
                ShellReply::Present(result)
            }
            ShellCommand::Pump => {
                let event = if mode == PresentationMode::Interactive {
                    pump_interactive(&mut shell, &mut motion)
                } else {
                    shell.pump_once()
                };
                ShellReply::Pump(event)
            }
            ShellCommand::Wait { timeout_ms } => {
                let result = if mode == PresentationMode::Interactive {
                    wait_interactive(&mut shell, &mut motion, timeout_ms)
                } else {
                    shell.wait_pump(timeout_ms)
                };
                ShellReply::Wait(result)
            }
            ShellCommand::ReadPresented => ShellReply::ReadPresented(shell.read_presented_frame()),
            ShellCommand::ClientSize => ShellReply::ClientSize(shell.client_size()),
            ShellCommand::OverlaySnapshot => ShellReply::OverlaySnapshot(motion.current_overlay()),
            ShellCommand::PostRawMessageForTest(message) => {
                ShellReply::PostRawMessageForTest(shell.post_raw_message_for_test(message))
            }
            ShellCommand::SetReducedMotionForTest(reduced) => {
                shell.set_reduced_motion_for_test(reduced);
                motion.set_reduced_motion(reduced);
                ShellReply::SetReducedMotionForTest
            }
            ShellCommand::SetTitle(title) => ShellReply::ShellOp(shell.set_title(&title)),
            ShellCommand::SetWindowState(state) => {
                ShellReply::ShellOp(shell.set_window_state(state))
            }
            ShellCommand::TraySet(tooltip) => ShellReply::ShellOp(shell.tray_set(&tooltip)),
            ShellCommand::TrayClear => ShellReply::ShellOp(shell.tray_clear()),
            ShellCommand::Close => ShellReply::Close(shell.close()),
            ShellCommand::Destroy => ShellReply::Destroy(shell.destroy()),
            ShellCommand::Shutdown => return,
        };
        if reply_tx.send(reply).is_err() {
            return;
        }
    }
}

/// A `Send + Sync` handle to the dedicated shell thread.
///
/// `Receiver` is `!Sync`, so the reply side is behind a `Mutex`. There is
/// exactly one consumer (the guest's host-call thread) and commands are
/// serialized, so the lock is never contended; the mutex exists only to make
/// the handle `Sync` without an `unsafe impl`.
struct ShellClient {
    cmd_tx: Sender<ShellCommand>,
    reply_rx: Mutex<Receiver<ShellReply>>,
    join: Option<JoinHandle<()>>,
    reduced_motion: bool,
}

impl ShellClient {
    /// Spawns the shell thread and waits for it to become ready.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnsupportedPlatform`] on a non-Windows host,
    /// [`UiBackendError::RenderFailed`] when the thread cannot start or the
    /// shell refuses to initialize.
    fn start(
        mode: PresentationMode,
        motion_config: MotionConfig,
        theme: Option<ThemeSpec>,
    ) -> Result<Self, UiBackendError> {
        if !cfg!(windows) {
            return Err(UiBackendError::UnsupportedPlatform);
        }
        let (cmd_tx, cmd_rx) = channel();
        let (reply_tx, reply_rx) = channel();
        let join = std::thread::Builder::new()
            .name("sico-ui-shell".to_owned())
            .spawn(move || shell_thread(&cmd_rx, &reply_tx, mode, motion_config, theme))
            .map_err(|error| UiBackendError::RenderFailed {
                detail: format!("shell thread spawn: {error}"),
            })?;
        let mut client = Self {
            cmd_tx,
            reply_rx: Mutex::new(reply_rx),
            join: Some(join),
            reduced_motion: false,
        };
        match client.recv()? {
            ShellReply::Ready(Ok(reduced_motion)) => {
                client.reduced_motion = reduced_motion;
                Ok(client)
            }
            ShellReply::Ready(Err(error)) => {
                client.shutdown();
                Err(error)
            }
            _ => {
                client.shutdown();
                Err(protocol_error("shell ready"))
            }
        }
    }

    /// Blocks for the next shell reply.
    fn recv(&self) -> Result<ShellReply, UiBackendError> {
        let receiver = self
            .reply_rx
            .lock()
            .map_err(|_| UiBackendError::RenderFailed {
                detail: "shell reply mutex poisoned".to_owned(),
            })?;
        receiver.recv().map_err(|_| UiBackendError::RenderFailed {
            detail: "shell thread lost".to_owned(),
        })
    }

    /// Sends one command and waits for its reply.
    fn request(&self, command: ShellCommand) -> Result<ShellReply, UiBackendError> {
        self.cmd_tx
            .send(command)
            .map_err(|_| UiBackendError::RenderFailed {
                detail: "shell thread lost".to_owned(),
            })?;
        self.recv()
    }

    fn create_window(&self, title: &str, width: u32, height: u32) -> Result<(), UiBackendError> {
        match self.request(ShellCommand::Create {
            title: title.to_owned(),
            width,
            height,
        })? {
            ShellReply::Create(result) => result,
            _ => Err(protocol_error("shell create")),
        }
    }

    fn present(&self, frame: Frame) -> Result<(), UiBackendError> {
        match self.request(ShellCommand::Present(frame))? {
            ShellReply::Present(result) => result,
            _ => Err(protocol_error("shell present")),
        }
    }

    fn sync_and_present(
        &self,
        tree: UiTree,
        width: u32,
        height: u32,
        overlay: PresentationOverlay,
    ) -> Result<(), UiBackendError> {
        match self.request(ShellCommand::SyncAndPresent {
            tree,
            width,
            height,
            overlay,
        })? {
            ShellReply::Present(result) => result,
            _ => Err(protocol_error("shell sync-and-present")),
        }
    }

    fn overlay_snapshot(&self) -> Result<PresentationOverlay, UiBackendError> {
        match self.request(ShellCommand::OverlaySnapshot)? {
            ShellReply::OverlaySnapshot(overlay) => Ok(overlay),
            _ => Err(protocol_error("shell overlay-snapshot")),
        }
    }

    fn post_raw_message_for_test(&self, message: RawMessage) -> Result<(), UiBackendError> {
        match self.request(ShellCommand::PostRawMessageForTest(message))? {
            ShellReply::PostRawMessageForTest(result) => result,
            _ => Err(protocol_error("shell post-raw-message")),
        }
    }

    fn set_reduced_motion_for_test(&self, reduced: bool) -> Result<(), UiBackendError> {
        match self.request(ShellCommand::SetReducedMotionForTest(reduced))? {
            ShellReply::SetReducedMotionForTest => Ok(()),
            _ => Err(protocol_error("shell set-reduced-motion")),
        }
    }

    fn pump(&self) -> Result<Option<WindowEvent>, UiBackendError> {
        match self.request(ShellCommand::Pump)? {
            ShellReply::Pump(event) => Ok(event),
            _ => Err(protocol_error("shell pump")),
        }
    }

    fn wait(&self, timeout_ms: u32) -> Result<Option<WindowEvent>, UiBackendError> {
        match self.request(ShellCommand::Wait { timeout_ms })? {
            ShellReply::Wait(result) => result,
            _ => Err(protocol_error("shell wait")),
        }
    }

    fn read_presented_frame(&self) -> Result<Frame, UiBackendError> {
        match self.request(ShellCommand::ReadPresented)? {
            ShellReply::ReadPresented(result) => result,
            _ => Err(protocol_error("shell read-presented")),
        }
    }

    fn client_size(&self) -> Result<(u32, u32), UiBackendError> {
        match self.request(ShellCommand::ClientSize)? {
            ShellReply::ClientSize(result) => result,
            _ => Err(protocol_error("shell client-size")),
        }
    }

    fn close(&self) -> Result<(), UiBackendError> {
        match self.request(ShellCommand::Close)? {
            ShellReply::Close(result) => result,
            _ => Err(protocol_error("shell close")),
        }
    }

    fn destroy(&self) -> Result<(), UiBackendError> {
        match self.request(ShellCommand::Destroy)? {
            ShellReply::Destroy(result) => result,
            _ => Err(protocol_error("shell destroy")),
        }
    }

    fn shutdown(&mut self) {
        // The shell may already be gone (a lost thread); the join is best-effort
        // and the window is destroyed by the shell's `Drop` on the thread.
        let _ = self.cmd_tx.send(ShellCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for ShellClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn protocol_error(stage: &str) -> UiBackendError {
    UiBackendError::RenderFailed {
        detail: format!("shell {stage} protocol mismatch"),
    }
}

/// The composed production backend: offscreen tree + OS window shell.
///
/// This is `Send + Sync` by construction (no `unsafe impl`): the shell state
/// never leaves its thread, and every operation crosses the channel. It is the
/// object the runner wraps to serve the granted `ui@1` surface.
pub struct WindowedUiBackend {
    tree: D2dUiBackend,
    shell: ShellClient,
    mode: PresentationMode,
    motion: MotionConfig,
    theme: Option<ThemeSpec>,
    reduced_motion_override: std::sync::atomic::AtomicBool,
    has_reduced_override: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for WindowedUiBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowedUiBackend")
            .field("mode", &self.mode)
            .field("motion", &self.motion)
            .field("theme", &self.theme)
            .finish_non_exhaustive()
    }
}

impl WindowedUiBackend {
    /// Creates the backend and its dedicated shell thread.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnsupportedPlatform`] on a non-Windows host
    /// and [`UiBackendError::RenderFailed`] when the shell thread cannot start
    /// or the window class cannot be registered.
    pub fn new() -> Result<Self, UiBackendError> {
        Self::with_presentation_mode(PresentationMode::Headless)
    }

    /// # Errors
    /// Returns `UnsupportedPlatform` or a typed shell-thread initialization failure.
    pub fn with_presentation_mode(mode: PresentationMode) -> Result<Self, UiBackendError> {
        Self::with_presentation_and_motion(
            mode,
            MotionConfig {
                motion_enabled: mode == PresentationMode::Interactive,
            },
        )
    }

    /// # Errors
    /// Returns `UnsupportedPlatform` or a typed shell-thread initialization failure.
    pub fn with_presentation_and_motion(
        mode: PresentationMode,
        motion: MotionConfig,
    ) -> Result<Self, UiBackendError> {
        Self::with_optional_theme(mode, motion, None)
    }

    /// Creates a windowed backend pinned to an explicit [`ThemeSpec`] without
    /// mutating the process-global active theme.
    ///
    /// # Errors
    /// Returns `UnsupportedPlatform` or a typed shell-thread initialization failure.
    pub fn with_presentation_motion_and_theme(
        mode: PresentationMode,
        motion: MotionConfig,
        theme: ThemeSpec,
    ) -> Result<Self, UiBackendError> {
        Self::with_optional_theme(mode, motion, Some(theme))
    }

    fn with_optional_theme(
        mode: PresentationMode,
        motion: MotionConfig,
        theme: Option<ThemeSpec>,
    ) -> Result<Self, UiBackendError> {
        let tree = D2dUiBackend::new()?;
        let shell = ShellClient::start(mode, motion, theme)?;
        Ok(Self {
            tree,
            shell,
            mode,
            motion,
            theme,
            reduced_motion_override: std::sync::atomic::AtomicBool::new(false),
            has_reduced_override: std::sync::atomic::AtomicBool::new(false),
        })
    }

    #[must_use]
    pub fn presentation_mode(&self) -> PresentationMode {
        self.mode
    }

    #[must_use]
    pub fn motion_config(&self) -> MotionConfig {
        self.motion
    }

    #[must_use]
    pub fn reduced_motion(&self) -> bool {
        if self
            .has_reduced_override
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return self
                .reduced_motion_override
                .load(std::sync::atomic::Ordering::Acquire);
        }
        self.shell.reduced_motion
    }

    #[must_use]
    pub fn is_motion_active(&self) -> bool {
        self.mode == PresentationMode::Interactive
            && self.motion.motion_enabled
            && !self.reduced_motion()
    }

    /// # Errors
    /// Returns a typed error if the shell thread was lost.
    pub fn overlay_snapshot(&self) -> Result<PresentationOverlay, UiBackendError> {
        self.shell.overlay_snapshot()
    }

    #[doc(hidden)]
    /// # Errors
    /// Returns `NoWindow` or a typed shell-thread error.
    pub fn post_raw_message_for_test(&self, message: RawMessage) -> Result<(), UiBackendError> {
        self.shell.post_raw_message_for_test(message)
    }

    #[doc(hidden)]
    /// # Errors
    /// Returns a typed shell-thread error.
    pub fn set_reduced_motion_for_test(&self, reduced: bool) -> Result<(), UiBackendError> {
        self.reduced_motion_override
            .store(reduced, std::sync::atomic::Ordering::Release);
        self.has_reduced_override
            .store(true, std::sync::atomic::Ordering::Release);
        self.shell.set_reduced_motion_for_test(reduced)
    }

    /// Opens the window root (the OS window and the tree root, together).
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::Limit`] for an over-long title,
    /// [`UiBackendError::InvalidArgument`] for an out-of-range client size,
    /// [`UiBackendError::WrongParentKind`] when a window already exists and
    /// [`UiBackendError::RenderFailed`] when the OS refuses the window.
    pub fn window(&self, title: &str, width: i64, height: i64) -> Result<u64, UiBackendError> {
        if title.len() > MAX_TITLE_BYTES {
            return Err(UiBackendError::Limit {
                which: "title-bytes",
            });
        }
        let width = u32::try_from(width).map_err(|_| UiBackendError::InvalidArgument {
            which: "window-size",
        })?;
        let height = u32::try_from(height).map_err(|_| UiBackendError::InvalidArgument {
            which: "window-size",
        })?;
        if !(1..=MAX_WINDOW_SIDE).contains(&width) || !(1..=MAX_WINDOW_SIDE).contains(&height) {
            return Err(UiBackendError::InvalidArgument {
                which: "window-size",
            });
        }
        // The OS window is created first; the tree root is inserted second, so
        // a shell failure never leaves a half-built tree behind. If the tree
        // step somehow refuses (a root already exists — unreachable because the
        // shell would have refused first), the fresh OS window is torn down.
        self.shell.create_window(title, width, height)?;
        match self.tree.window(title, i64::from(width), i64::from(height)) {
            Ok(handle) => Ok(handle),
            Err(error) => {
                let _ = self.shell.destroy();
                Err(error)
            }
        }
    }

    /// Adds a vertical layout container.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn column(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.tree.column(parent)
    }

    /// Adds a horizontal layout container.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn row(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.tree.row(parent)
    }

    /// Adds a text run.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn text(&self, parent: u64, content: &str) -> Result<u64, UiBackendError> {
        self.tree.text(parent, content)
    }

    /// Adds a push button.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn button(&self, parent: u64, label: &str) -> Result<u64, UiBackendError> {
        self.tree.button(parent, label)
    }

    /// # Errors
    /// Returns the button constructor's typed parent, limit or text errors.
    pub fn button_role(
        &self,
        parent: u64,
        label: &str,
        role: ButtonRole,
    ) -> Result<u64, UiBackendError> {
        self.tree.button_role(parent, label, role)
    }

    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind` or a poisoned-tree render error.
    pub fn set_enabled(&self, handle: u64, enabled: bool) -> Result<bool, UiBackendError> {
        self.tree.set_enabled(handle, enabled)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn card(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.tree.card(parent)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn divider(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.tree.divider(parent)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn checkbox(&self, parent: u64, label: &str) -> Result<u64, UiBackendError> {
        self.tree.checkbox(parent, label)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn toggle(&self, parent: u64, label: &str) -> Result<u64, UiBackendError> {
        self.tree.toggle(parent, label)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn slider(
        &self,
        parent: u64,
        min: i64,
        max: i64,
        value: i64,
    ) -> Result<u64, UiBackendError> {
        self.tree.slider(parent, min, max, value)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn text_input(&self, parent: u64, placeholder: &str) -> Result<u64, UiBackendError> {
        self.tree.text_input(parent, placeholder)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn scroll(&self, parent: u64, width: u64, height: u64) -> Result<u64, UiBackendError> {
        self.tree.scroll(parent, width, height)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn tabs(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.tree.tabs(parent)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_checked(&self, handle: u64, checked: bool) -> Result<(), UiBackendError> {
        self.tree.set_checked(handle, checked)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_value(&self, handle: u64, value: i64) -> Result<(), UiBackendError> {
        self.tree.set_value(handle, value)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_scroll_offset(&self, handle: u64, x: u64, y: u64) -> Result<(), UiBackendError> {
        self.tree.set_scroll_offset(handle, x, y)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_active_tab(&self, handle: u64, index: usize) -> Result<(), UiBackendError> {
        self.tree.set_active_tab(handle, index)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_text_role(&self, handle: u64, role: u64) -> Result<bool, UiBackendError> {
        self.tree.set_text_role(handle, role)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn badge(&self, parent: u64, label: &str, tone: u64) -> Result<u64, UiBackendError> {
        self.tree.badge(parent, label, tone)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn radio_group(&self, parent: u64, options: &[String]) -> Result<u64, UiBackendError> {
        self.tree.radio_group(parent, options)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_selected(&self, handle: u64, index: usize) -> Result<bool, UiBackendError> {
        self.tree.set_selected(handle, index)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn spacer(&self, parent: u64, size: i64) -> Result<u64, UiBackendError> {
        self.tree.spacer(parent, size)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_theme(&self, name: &str) -> Result<bool, UiBackendError> {
        self.tree.set_theme(name)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn split(&self, parent: u64, left_width: i64) -> Result<u64, UiBackendError> {
        self.tree.split(parent, left_width)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn nav_list(&self, parent: u64, items: &[String]) -> Result<u64, UiBackendError> {
        self.tree.nav_list(parent, items)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn table(
        &self,
        parent: u64,
        columns: &[String],
        visible_rows: u64,
    ) -> Result<u64, UiBackendError> {
        self.tree.table(parent, columns, visible_rows)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_table_rows(
        &self,
        handle: u64,
        rows: Vec<Vec<String>>,
    ) -> Result<bool, UiBackendError> {
        self.tree.set_table_rows(handle, rows)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn tree_view(&self, parent: u64, visible_rows: u64) -> Result<u64, UiBackendError> {
        self.tree.tree_view(parent, visible_rows)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_tree_items(
        &self,
        handle: u64,
        items: Vec<crate::tree::TreeItem>,
    ) -> Result<bool, UiBackendError> {
        self.tree.set_tree_items(handle, items)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn toggle_tree_item(&self, handle: u64, index: usize) -> Result<bool, UiBackendError> {
        self.tree.toggle_tree_item(handle, index)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_scroll_row(&self, handle: u64, row: usize) -> Result<(), UiBackendError> {
        self.tree.set_scroll_row(handle, row)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn text_area(
        &self,
        parent: u64,
        placeholder: &str,
        rows: u64,
    ) -> Result<u64, UiBackendError> {
        self.tree.text_area(parent, placeholder, rows)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_ime_composition(
        &self,
        handle: u64,
        composition: &str,
    ) -> Result<(), UiBackendError> {
        self.tree.set_ime_composition(handle, composition)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn context_menu(&self, parent: u64, options: &[String]) -> Result<u64, UiBackendError> {
        self.tree.context_menu(parent, options)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn open_context_menu(&self, handle: u64, x: i32, y: i32) -> Result<bool, UiBackendError> {
        self.tree.open_context_menu(handle, x, y)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn set_overlay_open(&self, handle: u64, open: bool) -> Result<bool, UiBackendError> {
        self.tree.set_overlay_open(handle, open)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn modal(&self, parent: u64, title: &str) -> Result<u64, UiBackendError> {
        self.tree.modal(parent, title)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn toast(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.tree.toast(parent)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn toast_push(
        &self,
        handle: u64,
        message: &str,
        tone: u64,
    ) -> Result<bool, UiBackendError> {
        self.tree.toast_push(handle, message, tone)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn toast_clear(&self, handle: u64) -> Result<bool, UiBackendError> {
        self.tree.toast_clear(handle)
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree operation fails.
    pub fn dismiss_toast(&self, handle: u64, index: usize) -> Result<bool, UiBackendError> {
        self.tree.dismiss_toast(handle, index)
    }

    /// Updates the OS window title.
    ///
    /// # Errors
    /// Returns [`UiBackendError`] on limit overrun, missing window, or lost shell.
    pub fn set_window_title(&self, title: &str) -> Result<bool, UiBackendError> {
        if title.len() > MAX_TITLE_BYTES {
            return Err(UiBackendError::Limit {
                which: "title-bytes",
            });
        }
        match self
            .shell
            .request(ShellCommand::SetTitle(title.to_owned()))?
        {
            ShellReply::ShellOp(result) => result.map(|()| true),
            _ => Err(UiBackendError::RenderFailed {
                detail: "unexpected shell reply for SetTitle".to_owned(),
            }),
        }
    }

    /// Updates the OS window state (`0=Normal`, `1=Minimized`, `2=Maximized`).
    ///
    /// # Errors
    /// Returns [`UiBackendError`] on invalid state, missing window, or lost shell.
    pub fn set_window_state(&self, state: u64) -> Result<bool, UiBackendError> {
        let parsed = WindowState::from_u64(state).ok_or(UiBackendError::InvalidArgument {
            which: "window-state",
        })?;
        match self.shell.request(ShellCommand::SetWindowState(parsed))? {
            ShellReply::ShellOp(result) => result.map(|()| true),
            _ => Err(UiBackendError::RenderFailed {
                detail: "unexpected shell reply for SetWindowState".to_owned(),
            }),
        }
    }

    /// Creates or updates the system tray icon tooltip.
    ///
    /// # Errors
    /// Returns [`UiBackendError`] on limit overrun, missing window, or lost shell.
    pub fn tray_set(&self, tooltip: &str) -> Result<bool, UiBackendError> {
        if tooltip.len() > crate::tree::MAX_TRAY_TOOLTIP_BYTES {
            return Err(UiBackendError::Limit {
                which: "tray-tooltip-bytes",
            });
        }
        match self
            .shell
            .request(ShellCommand::TraySet(tooltip.to_owned()))?
        {
            ShellReply::ShellOp(result) => result.map(|()| true),
            _ => Err(UiBackendError::RenderFailed {
                detail: "unexpected shell reply for TraySet".to_owned(),
            }),
        }
    }

    /// Removes the system tray icon if present.
    ///
    /// # Errors
    /// Returns [`UiBackendError`] on lost shell or platform error.
    pub fn tray_clear(&self) -> Result<bool, UiBackendError> {
        match self.shell.request(ShellCommand::TrayClear)? {
            ShellReply::ShellOp(result) => result.map(|()| true),
            _ => Err(UiBackendError::RenderFailed {
                detail: "unexpected shell reply for TrayClear".to_owned(),
            }),
        }
    }

    /// # Errors
    /// Returns a [`UiBackendError`] if the underlying tree lock is poisoned.
    pub fn tree_snapshot(&self) -> Result<UiTree, UiBackendError> {
        self.tree.tree_snapshot()
    }

    /// Adds a dropdown with a fixed option list.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn dropdown(&self, parent: u64, options: &[String]) -> Result<u64, UiBackendError> {
        self.tree.dropdown(parent, options)
    }

    /// Adds a fixed-size image preview.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn image_preview(
        &self,
        parent: u64,
        width: u64,
        height: u64,
    ) -> Result<u64, UiBackendError> {
        self.tree.image_preview(parent, width, height)
    }

    /// Adds a progress bar.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn progress(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.tree.progress(parent)
    }

    /// Replaces the text content of a node.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle or a limit overrun.
    pub fn set_text(&self, handle: u64, content: &str) -> Result<bool, UiBackendError> {
        self.tree.set_text(handle, content)
    }

    /// Sets the `(done, of)` position of a progress bar.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle or a wrong parent
    /// kind.
    pub fn set_progress(&self, handle: u64, done: u64, of: u64) -> Result<bool, UiBackendError> {
        self.tree.set_progress(handle, done, of)
    }

    /// Blits a BGRA8 buffer into an image preview.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, a wrong parent kind
    /// or a limit overrun.
    pub fn draw_image(
        &self,
        handle: u64,
        width: u64,
        height: u64,
        pixels: &[u8],
    ) -> Result<bool, UiBackendError> {
        self.tree.draw_image(handle, width, height, pixels)
    }

    /// Pumps the OS event queue once and returns the next delivered event.
    ///
    /// The event is a [`WindowEvent`] in client coordinates. A click carries no
    /// node handle (the `ui@1` `click(ui-handle)` variant exists, but
    /// point→handle hit-testing needs the renderer layout — the next slice),
    /// a resize/paint is a window-lifecycle notification with no `ui@1`
    /// variant — the **runner** decides which of these cross the guest
    /// boundary.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::RenderFailed`] when the shell thread was lost.
    pub fn poll_event(&self) -> Result<Option<WindowEvent>, UiBackendError> {
        self.shell.pump()
    }

    /// Blocks for at most `timeout_ms` milliseconds for the next event, then
    /// returns it (one delivered event, like [`Self::poll_event`]).
    ///
    /// `timeout_ms = 0` is exactly one non-blocking pump — identical to
    /// [`Self::poll_event`]. The wait is **bounded and non-spinning**: it
    /// blocks the shell thread in `MsgWaitForMultipleObjects` until a real
    /// message arrives or the deadline elapses; it never busy-polls and never
    /// wakes on a fixed timer. The requested timeout is clamped to
    /// [`MAX_EVENT_WAIT_MS`] so a single wait always returns within a bounded
    /// interval and the shell thread keeps servicing pending commands.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::RenderFailed`] when the shell thread was lost
    /// or the wait itself failed.
    ///
    /// # Panics
    ///
    /// Never in practice: `timeout_ms` is clamped to [`MAX_EVENT_WAIT_MS`]
    /// before the `u32` conversion, so the conversion always succeeds. The
    /// `expect` spells out that the bound is enforced first; it is not a
    /// recoverable runtime condition.
    pub fn wait_event(&self, timeout_ms: u64) -> Result<Option<WindowEvent>, UiBackendError> {
        // Clamped first, so the `u32` conversion below can never fail: the
        // `u64` guest bound always fits the OS `u32` milliseconds.
        let bounded = u32::try_from(timeout_ms.min(u64::from(MAX_EVENT_WAIT_MS)))
            .expect("clamped to MAX_EVENT_WAIT_MS, so it fits in u32");
        self.shell.wait(bounded)
    }

    /// Renders the current tree offscreen and presents it into the window.
    ///
    /// The frame is a pure function of the tree (ADR-0018 §3): it is computed
    /// on the caller thread and only the bytes cross to the shell thread.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::NoWindow`] when no window root exists and
    /// [`UiBackendError::RenderFailed`] when the renderer or the present blit
    /// fails.
    pub fn run(&self) -> Result<bool, UiBackendError> {
        self.run_with_overlay(&PresentationOverlay::default())
    }

    /// # Errors
    /// Returns `NoWindow` or a typed offscreen-render/present failure.
    pub fn run_with_overlay(&self, overlay: &PresentationOverlay) -> Result<bool, UiBackendError> {
        if self.mode == PresentationMode::Interactive {
            let (width, height, tree) = self.layout_input()?;
            self.shell
                .sync_and_present(tree, width, height, overlay.clone())?;
            return Ok(true);
        }
        let mut normalized = overlay.clone();
        if normalized.focused.is_some() && normalized.overlay_fade_t == 0.0 {
            normalized.overlay_fade_t = 1.0;
        }
        if normalized.open_dropdown.is_some() {
            if normalized.popup_expand_t == 0.0 {
                normalized.popup_expand_t = 1.0;
            }
            if normalized.overlay_fade_t == 0.0 {
                normalized.overlay_fade_t = 1.0;
            }
        }
        let frame = match self.theme {
            Some(theme) => self
                .tree
                .render_frame_overlay_with_theme(&normalized, theme)?,
            None => self.tree.render_frame_overlay(&normalized)?,
        };
        self.shell.present(frame)?;
        Ok(true)
    }

    /// Reads back the last presented frame from the shell's DIB.
    ///
    /// This is the audit affordance that makes the composed present path
    /// verifiable end-to-end: the returned frame is byte-identical to the frame
    /// that was blitted into the client area (the same copy the STEP-0577
    /// `WindowShell::read_presented_frame` returns).
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::NoWindow`] when nothing has been presented.
    pub fn read_presented_frame(&self) -> Result<Frame, UiBackendError> {
        self.shell.read_presented_frame()
    }

    /// The current client size + a tree snapshot, for hit-testing (STEP-0597).
    ///
    /// This is a **read-only audit affordance** (never touches the render path
    /// or the OS event queue): it gives the runner the inputs [`crate::layout::compute`]
    /// needs to turn a [`crate::events::WindowEvent::Clicked`] coordinate into a
    /// `click(ui-handle)` event. The client size is the shell's **live** client
    /// rect ([`crate::shell::WindowShell::client_size`] — the OS reports the
    /// current client area, which is the coordinate space the click arrives
    /// in); the tree is a cloned snapshot of the current UI state.
    ///
    /// The tuple is `(width, height, tree)` in 96-DPI logical pixels.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::NoWindow`] when no window exists and
    /// [`UiBackendError::RenderFailed`] when the shell thread was lost or the
    /// tree state lock is poisoned.
    pub fn layout_input(&self) -> Result<(u32, u32, UiTree), UiBackendError> {
        let (width, height) = self.shell.client_size()?;
        let tree = self.tree.tree_snapshot()?;
        Ok((width, height, tree))
    }

    /// Posts a `WM_CLOSE` so the window closes deterministically.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::NoWindow`] when no window exists.
    pub fn close(&self) -> Result<(), UiBackendError> {
        self.shell.close()
    }

    /// Destroys the window; idempotent (a window the OS already destroyed is
    /// cleared without a second `DestroyWindow`).
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::NoWindow`] when no window exists.
    pub fn destroy(&self) -> Result<(), UiBackendError> {
        self.shell.destroy()
    }

    /// The title of the open window, if one exists.
    #[must_use]
    pub fn window_title(&self) -> Option<String> {
        self.tree.window_title()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drains pending events (a hidden window may queue an initial resize or
    /// paint) and reports whether a `Closed` was seen within `rounds` pumps.
    #[cfg(windows)]
    fn pump_until_closed(backend: &WindowedUiBackend, rounds: usize) -> bool {
        for _ in 0..rounds {
            if let Some(WindowEvent::Closed) = backend.poll_event().expect("pump") {
                return true;
            }
        }
        false
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "creates a real OS window; run with --ignored on an interactive Windows session"]
    fn real_window_lifecycle_via_windowed_backend() {
        let backend = WindowedUiBackend::new().expect("backend");
        let root = backend.window("Lifecycle", 320, 200).expect("window");
        assert_eq!(root, 1, "the first node is the window root handle");
        assert_eq!(backend.window_title().as_deref(), Some("Lifecycle"));

        // Render + present one frame through the composed path.
        let column = backend.column(root).expect("column");
        backend.text(column, "Sico").expect("text");
        backend.run().expect("present");
        // The read-back is the DIB the blit wrote: the present path is a pure
        // byte copy (STEP-0577), so the composed backend's run() leaves an
        // exact 320x200 frame in the shell.
        let read_back = backend.read_presented_frame().expect("read back");
        assert_eq!((read_back.width(), read_back.height()), (320, 200));

        // No `Closed` before the close.
        assert!(
            !pump_until_closed(&backend, 8),
            "no Closed event before the close is posted"
        );

        // A close posts WM_CLOSE; pumping delivers Closed deterministically.
        backend.close().expect("close");
        assert!(
            pump_until_closed(&backend, 64),
            "WM_CLOSE must deliver a Closed event"
        );

        // Destroy is idempotent for the close-then-destroy path: the OS already
        // destroyed the window on close, so the first destroy clears it (Ok);
        // a second destroy with no window is the typed NoWindow refusal.
        backend.destroy().expect("destroy clears the closed window");
        assert_eq!(
            backend.destroy(),
            Err(UiBackendError::NoWindow),
            "a second destroy with no window is a typed refusal"
        );
    }
}
