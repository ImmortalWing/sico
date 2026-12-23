//! Native Direct2D permission confirmation dialog (`sico.desktop.permission-prompt.v0`).
//!
//! Phase B (`native-desktop-dialogs.md`): replaces the PowerShell `WinForms`
//! permission dialog with the repository's own Direct2D renderer styled with
//! `prism-v2` themes (`Terracotta + Mica` by default, or any explicit
//! [`ThemeSpec`]).
//!
//! Both offline reference-frame rendering ([`render_permission_prompt_frame`])
//! and the real interactive window ([`show_permission_dialog`]) build the
//! exact same UI tree via [`build_permission_tree`], and all hit-testing /
//! keyboard / close / scroll routing lives in the pure
//! [`PermissionDialogController`].

use crate::backend::D2dUiBackend;
use crate::error::UiBackendError;
use crate::events::WindowEvent;
use crate::frame::Frame;
use crate::layout::{self, Hit, Layout};
use crate::presentation::PresentationOverlay;
use crate::shell::{MotionConfig, PresentationMode};
use crate::theme::ThemeSpec;
use crate::tree::{ButtonRole, UiTree};
use crate::windowed::WindowedUiBackend;

use super::DialogError;

/// Client width of the native permission dialog in 96-DPI logical pixels.
pub const PERMISSION_DIALOG_WIDTH: u32 = 640;

/// Client height of the native permission dialog in 96-DPI logical pixels.
pub const PERMISSION_DIALOG_HEIGHT: u32 = 480;

/// Viewport width for the scrollable capability list (`640 - 2*24 - 2*16`).
const CAPABILITY_SCROLL_WIDTH: u64 = 560;

/// Viewport height for the scrollable capability list.
const CAPABILITY_SCROLL_HEIGHT: u64 = 108;

/// Scroll step in logical pixels for Up/Down arrow navigation (exact row height: 20 + 12).
const SCROLL_STEP_PX: u64 = 32;

/// Single capability row height in logical pixels (`BODY_LINE_HEIGHT`).
const CAPABILITY_ROW_HEIGHT_PX: u64 = 20;

/// Vertical gap between capability rows in logical pixels (`SPACING`).
const CAPABILITY_ROW_GAP_PX: u64 = 12;

/// Maximum number of capabilities accepted by the permission dialog.
pub const MAX_PERMISSION_CAPABILITIES: usize = 64;

/// Maximum UTF-8 byte length of `app_id` or `app_version`.
const MAX_IDENTITY_FIELD_BYTES: usize = 256;

/// Maximum UTF-8 byte length of a single capability string.
const MAX_CAPABILITY_BYTES: usize = 256;

/// Maximum UTF-8 byte length of a digest / fingerprint string.
const MAX_DIGEST_BYTES: usize = 256;

const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_ESCAPE: u32 = 0x1B;
const VK_SPACE: u32 = 0x20;
const VK_UP: u32 = 0x26;
const VK_DOWN: u32 = 0x28;

/// Validated data shown by the native Direct2D permission confirmation dialog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PermissionPromptData {
    pub app_id: String,
    pub app_version: String,
    pub signer_fingerprint: String,
    pub package_digest: String,
    pub capabilities: Vec<String>,
}

/// User decision returned by the permission confirmation dialog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionDialogDecision {
    AllowOnce,
    AllowPersistent,
    Deny,
}

/// Handles of the interactive widgets built by [`build_permission_tree`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PermissionTreeHandles {
    pub scroll: u64,
    pub allow_once_btn: u64,
    pub allow_always_btn: u64,
    pub deny_btn: u64,
    pub capability_count: usize,
}

impl PermissionTreeHandles {
    #[must_use]
    pub const fn focusable_buttons(&self) -> [u64; 3] {
        [self.allow_once_btn, self.allow_always_btn, self.deny_btn]
    }
}

/// Pure state machine for keyboard, pointer, close, and scroll routing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PermissionDialogController {
    handles: PermissionTreeHandles,
    focused_index: usize,
    scroll_y: u64,
    max_scroll_y: u64,
}

impl PermissionDialogController {
    /// Creates a controller with safe default-deny focus on the `Deny` button.
    #[must_use]
    pub fn new(
        handles: PermissionTreeHandles,
        focused_index: Option<usize>,
        scroll_y: u64,
    ) -> Self {
        let rows = handles.capability_count.max(1) as u64;
        let step = CAPABILITY_ROW_HEIGHT_PX + CAPABILITY_ROW_GAP_PX;
        let content_height = rows
            .saturating_mul(step)
            .saturating_sub(CAPABILITY_ROW_GAP_PX);
        let max_scroll_y = content_height.saturating_sub(CAPABILITY_SCROLL_HEIGHT);
        Self {
            handles,
            focused_index: focused_index.map_or(2, |idx| idx.min(2)),
            scroll_y: scroll_y.min(max_scroll_y),
            max_scroll_y,
        }
    }

    #[must_use]
    pub const fn focused_index(&self) -> usize {
        self.focused_index
    }

    #[must_use]
    pub const fn focused_handle(&self) -> u64 {
        self.handles.focusable_buttons()[self.focused_index]
    }

    #[must_use]
    pub const fn scroll_y(&self) -> u64 {
        self.scroll_y
    }

    #[must_use]
    pub const fn max_scroll_y(&self) -> u64 {
        self.max_scroll_y
    }

    /// Processes one window event, returning `Some(decision)` once the user
    /// selects an action or dismisses the dialog.
    #[allow(clippy::needless_pass_by_value)]
    pub fn handle_event(
        &mut self,
        event: WindowEvent,
        layout: &Layout,
    ) -> Option<PermissionDialogDecision> {
        match event {
            WindowEvent::Closed => Some(PermissionDialogDecision::Deny),
            WindowEvent::Clicked { x, y } => self.decision_for_hit(layout.hit(x, y)),
            WindowEvent::KeyDown { key, shift } => match key {
                VK_ESCAPE => Some(PermissionDialogDecision::Deny),
                VK_TAB => {
                    self.focused_index = if shift {
                        (self.focused_index + 2) % 3
                    } else {
                        (self.focused_index + 1) % 3
                    };
                    None
                }
                VK_RETURN | VK_SPACE => Some(Self::decision_for_index(self.focused_index)),
                VK_UP => {
                    self.scroll_y = self.scroll_y.saturating_sub(SCROLL_STEP_PX);
                    None
                }
                VK_DOWN => {
                    self.scroll_y = self
                        .scroll_y
                        .saturating_add(SCROLL_STEP_PX)
                        .min(self.max_scroll_y);
                    None
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn decision_for_hit(&self, hit: Hit) -> Option<PermissionDialogDecision> {
        match hit {
            Hit::Node(handle) if handle == self.handles.allow_once_btn => {
                Some(PermissionDialogDecision::AllowOnce)
            }
            Hit::Node(handle) if handle == self.handles.allow_always_btn => {
                Some(PermissionDialogDecision::AllowPersistent)
            }
            Hit::Node(handle) if handle == self.handles.deny_btn => {
                Some(PermissionDialogDecision::Deny)
            }
            _ => None,
        }
    }

    const fn decision_for_index(index: usize) -> PermissionDialogDecision {
        match index {
            0 => PermissionDialogDecision::AllowOnce,
            1 => PermissionDialogDecision::AllowPersistent,
            _ => PermissionDialogDecision::Deny,
        }
    }
}

/// Validates prompt data before allocating UI nodes or opening a window.
///
/// # Errors
///
/// Refuses empty `app_id`, overlong fields, interior NUL bytes, and more than
/// [`MAX_PERMISSION_CAPABILITIES`] requested capabilities.
pub fn validate_permission_prompt(data: &PermissionPromptData) -> Result<(), DialogError> {
    if data.app_id.is_empty() {
        return Err(DialogError::InvalidInput("app-id-empty"));
    }
    if data.app_id.len() > MAX_IDENTITY_FIELD_BYTES
        || data.app_version.len() > MAX_IDENTITY_FIELD_BYTES
    {
        return Err(DialogError::InvalidInput("identity-field-too-long"));
    }
    if data.signer_fingerprint.len() > MAX_DIGEST_BYTES
        || data.package_digest.len() > MAX_DIGEST_BYTES
    {
        return Err(DialogError::InvalidInput("digest-too-long"));
    }
    if data.capabilities.len() > MAX_PERMISSION_CAPABILITIES {
        return Err(DialogError::InvalidInput("too-many-capabilities"));
    }
    if data.app_id.contains('\0')
        || data.app_version.contains('\0')
        || data.signer_fingerprint.contains('\0')
        || data.package_digest.contains('\0')
    {
        return Err(DialogError::InvalidInput("interior-nul"));
    }
    for cap in &data.capabilities {
        if cap.len() > MAX_CAPABILITY_BYTES {
            return Err(DialogError::InvalidInput("capability-too-long"));
        }
        if cap.contains('\0') {
            return Err(DialogError::InvalidInput("interior-nul"));
        }
    }
    Ok(())
}

/// Formats a potentially long text label cleanly so it never overflows the
/// card content width.
fn truncate_for_line(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

/// Formats a 64-char hex digest safely for display inside a 560px card line.
fn format_hex_line(label: &str, value: &str) -> String {
    let clean = truncate_for_line(value, 64);
    format!("{label}: {clean}")
}

/// Abstraction over `D2dUiBackend` and `WindowedUiBackend` so offline frame
/// rendering and live interactive windows construct the exact same tree.
trait DialogBuilder {
    fn window(&self, title: &str, width: i64, height: i64) -> Result<u64, UiBackendError>;
    fn column(&self, parent: u64) -> Result<u64, UiBackendError>;
    fn row(&self, parent: u64) -> Result<u64, UiBackendError>;
    fn card(&self, parent: u64) -> Result<u64, UiBackendError>;
    fn divider(&self, parent: u64) -> Result<u64, UiBackendError>;
    fn text(&self, parent: u64, content: &str) -> Result<u64, UiBackendError>;
    fn scroll(&self, parent: u64, width: u64, height: u64) -> Result<u64, UiBackendError>;
    fn set_scroll_offset(&self, handle: u64, x: u64, y: u64) -> Result<(), UiBackendError>;
    fn button_role(
        &self,
        parent: u64,
        label: &str,
        role: ButtonRole,
    ) -> Result<u64, UiBackendError>;
}

impl DialogBuilder for D2dUiBackend {
    fn window(&self, title: &str, width: i64, height: i64) -> Result<u64, UiBackendError> {
        self.window(title, width, height)
    }
    fn column(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.column(parent)
    }
    fn row(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.row(parent)
    }
    fn card(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.card(parent)
    }
    fn divider(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.divider(parent)
    }
    fn text(&self, parent: u64, content: &str) -> Result<u64, UiBackendError> {
        self.text(parent, content)
    }
    fn scroll(&self, parent: u64, width: u64, height: u64) -> Result<u64, UiBackendError> {
        self.scroll(parent, width, height)
    }
    fn set_scroll_offset(&self, handle: u64, x: u64, y: u64) -> Result<(), UiBackendError> {
        self.set_scroll_offset(handle, x, y)
    }
    fn button_role(
        &self,
        parent: u64,
        label: &str,
        role: ButtonRole,
    ) -> Result<u64, UiBackendError> {
        self.button_role(parent, label, role)
    }
}

impl DialogBuilder for WindowedUiBackend {
    fn window(&self, title: &str, width: i64, height: i64) -> Result<u64, UiBackendError> {
        self.window(title, width, height)
    }
    fn column(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.column(parent)
    }
    fn row(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.row(parent)
    }
    fn card(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.card(parent)
    }
    fn divider(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.divider(parent)
    }
    fn text(&self, parent: u64, content: &str) -> Result<u64, UiBackendError> {
        self.text(parent, content)
    }
    fn scroll(&self, parent: u64, width: u64, height: u64) -> Result<u64, UiBackendError> {
        self.scroll(parent, width, height)
    }
    fn set_scroll_offset(&self, handle: u64, x: u64, y: u64) -> Result<(), UiBackendError> {
        self.set_scroll_offset(handle, x, y)
    }
    fn button_role(
        &self,
        parent: u64,
        label: &str,
        role: ButtonRole,
    ) -> Result<u64, UiBackendError> {
        self.button_role(parent, label, role)
    }
}

fn map_ui_err(error: UiBackendError) -> DialogError {
    match error {
        UiBackendError::UnsupportedPlatform => DialogError::UnsupportedPlatform,
        other => DialogError::PlatformFailed(other.to_string()),
    }
}

fn build_permission_tree(
    backend: &dyn DialogBuilder,
    data: &PermissionPromptData,
    scroll_y: u64,
) -> Result<PermissionTreeHandles, DialogError> {
    let window = backend
        .window(
            "Sico 权限确认",
            i64::from(PERMISSION_DIALOG_WIDTH),
            i64::from(PERMISSION_DIALOG_HEIGHT),
        )
        .map_err(map_ui_err)?;
    let root = backend.column(window).map_err(map_ui_err)?;

    backend
        .text(root, "Sico 应用权限确认")
        .map_err(map_ui_err)?;
    backend
        .text(
            root,
            "请核对应用身份、签名指纹与请求的主机能力后再决定是否运行",
        )
        .map_err(map_ui_err)?;
    backend.divider(root).map_err(map_ui_err)?;

    let identity_card = backend.card(root).map_err(map_ui_err)?;
    let app_line = format!(
        "应用: {}  v{}",
        truncate_for_line(&data.app_id, 48),
        truncate_for_line(&data.app_version, 24)
    );
    backend.text(identity_card, &app_line).map_err(map_ui_err)?;
    backend
        .text(
            identity_card,
            &format_hex_line("签名", &data.signer_fingerprint),
        )
        .map_err(map_ui_err)?;
    backend
        .text(
            identity_card,
            &format_hex_line("摘要", &data.package_digest),
        )
        .map_err(map_ui_err)?;

    let caps_card = backend.card(root).map_err(map_ui_err)?;
    let caps_header = format!(
        "请求的主机能力（{} 项，上下方向键可滚动）",
        data.capabilities.len()
    );
    backend.text(caps_card, &caps_header).map_err(map_ui_err)?;
    let scroll = backend
        .scroll(caps_card, CAPABILITY_SCROLL_WIDTH, CAPABILITY_SCROLL_HEIGHT)
        .map_err(map_ui_err)?;
    let caps_col = backend.column(scroll).map_err(map_ui_err)?;
    if data.capabilities.is_empty() {
        backend
            .text(caps_col, "• 无额外主机能力")
            .map_err(map_ui_err)?;
    } else {
        for cap in &data.capabilities {
            let line = format!("• {}", truncate_for_line(cap, 64));
            backend.text(caps_col, &line).map_err(map_ui_err)?;
        }
    }
    if scroll_y > 0 {
        backend
            .set_scroll_offset(scroll, 0, scroll_y)
            .map_err(map_ui_err)?;
    }

    let action_row = backend.row(root).map_err(map_ui_err)?;
    let allow_once_btn = backend
        .button_role(action_row, "仅允许一次", ButtonRole::Secondary)
        .map_err(map_ui_err)?;
    let allow_always_btn = backend
        .button_role(action_row, "始终允许", ButtonRole::Primary)
        .map_err(map_ui_err)?;
    let deny_btn = backend
        .button_role(action_row, "拒绝", ButtonRole::Secondary)
        .map_err(map_ui_err)?;

    Ok(PermissionTreeHandles {
        scroll,
        allow_once_btn,
        allow_always_btn,
        deny_btn,
        capability_count: data.capabilities.len(),
    })
}

/// Builds the permission dialog UI tree and handles for deterministic layout
/// and controller testing without opening an OS window.
///
/// # Errors
///
/// Returns [`DialogError`] on invalid prompt data or tree construction errors.
pub fn build_permission_tree_snapshot(
    data: &PermissionPromptData,
    scroll_y: u64,
) -> Result<(UiTree, PermissionTreeHandles), DialogError> {
    validate_permission_prompt(data)?;
    let backend = D2dUiBackend::new().map_err(map_ui_err)?;
    let handles = build_permission_tree(&backend, data, scroll_y)?;
    let tree = backend.tree_snapshot().map_err(map_ui_err)?;
    Ok((tree, handles))
}

/// Renders one deterministic offline frame of the Direct2D permission dialog
/// using an explicit [`ThemeSpec`] without mutating the process-global theme.
///
/// # Errors
///
/// Returns [`DialogError::InvalidInput`] for invalid prompt data,
/// [`DialogError::UnsupportedPlatform`] on non-Windows hosts, or
/// [`DialogError::PlatformFailed`] on rendering errors.
pub fn render_permission_prompt_frame(
    data: &PermissionPromptData,
    focused_index: Option<usize>,
    scroll_y: u64,
    theme: ThemeSpec,
) -> Result<Frame, DialogError> {
    validate_permission_prompt(data)?;
    let backend = D2dUiBackend::new().map_err(map_ui_err)?;
    let handles = build_permission_tree(&backend, data, scroll_y)?;
    let overlay = focused_index.map_or_else(PresentationOverlay::default, |idx| {
        let controller = PermissionDialogController::new(handles, Some(idx), scroll_y);
        PresentationOverlay {
            focused: Some(controller.focused_handle()),
            overlay_fade_t: 1.0,
            ..PresentationOverlay::default()
        }
    });
    backend
        .render_frame_overlay_with_theme(&overlay, theme)
        .map_err(map_ui_err)
}

/// Shows the interactive Direct2D `prism-v2` permission confirmation dialog.
///
/// Closing the window or pressing Escape maps deterministically to
/// [`PermissionDialogDecision::Deny`].
///
/// # Errors
///
/// Returns [`DialogError::InvalidInput`] on invalid prompt data,
/// [`DialogError::UnsupportedPlatform`] on non-Windows hosts, or
/// [`DialogError::PlatformFailed`] on window/render/event-loop errors.
pub fn show_permission_dialog(
    data: &PermissionPromptData,
    theme: ThemeSpec,
) -> Result<PermissionDialogDecision, DialogError> {
    validate_permission_prompt(data)?;
    let backend = WindowedUiBackend::with_presentation_motion_and_theme(
        PresentationMode::Interactive,
        MotionConfig::default(),
        theme,
    )
    .map_err(map_ui_err)?;
    let handles = build_permission_tree(&backend, data, 0)?;
    let mut controller = PermissionDialogController::new(handles, Some(2), 0);
    let mut last_overlay = PresentationOverlay {
        focused: Some(controller.focused_handle()),
        overlay_fade_t: 1.0,
        ..PresentationOverlay::default()
    };
    backend
        .run_with_overlay(&last_overlay)
        .map_err(map_ui_err)?;

    loop {
        let Some(event) = backend.wait_event(1000).map_err(map_ui_err)? else {
            continue;
        };
        let tree = backend.tree_snapshot().map_err(map_ui_err)?;
        let current_layout =
            layout::compute(&tree, PERMISSION_DIALOG_WIDTH, PERMISSION_DIALOG_HEIGHT)
                .map_err(map_ui_err)?;
        let prev_focus = controller.focused_handle();
        let prev_scroll = controller.scroll_y();
        if let Some(decision) = controller.handle_event(event, &current_layout) {
            return Ok(decision);
        }
        let mut dirty = false;
        if controller.scroll_y() != prev_scroll {
            backend
                .set_scroll_offset(handles.scroll, 0, controller.scroll_y())
                .map_err(map_ui_err)?;
            dirty = true;
        }
        if controller.focused_handle() != prev_focus {
            last_overlay.focused = Some(controller.focused_handle());
            last_overlay.overlay_fade_t = 1.0;
            dirty = true;
        }
        if dirty {
            backend
                .run_with_overlay(&last_overlay)
                .map_err(map_ui_err)?;
        }
    }
}
