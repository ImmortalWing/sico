//! The renderer API.
//!
//! The surface mirrors the `ui@1` host-provider shape so the adapter can be
//! wired onto the runner seam without changing the guest contract: the same
//! thirteen operations, the same handle discipline, the same typed refusals.
//!
//! Authority is **not** part of this crate. The adapter renders what it is
//! given; the grant decision, the capability check and the audit trail stay
//! in the runner and the desktop host (ADR-0018 §4, RFC-0052 §3).

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::error::UiBackendError;
use crate::frame::Frame;
use crate::presentation::PresentationOverlay;
use crate::theme::ThemeSpec;
use crate::tokens::{BadgeTone, TextRole};
use crate::tree::{ButtonRole, NodeKind, UiTree};
use crate::{render, tokens};

/// Maximum UTF-8 length of a window title.
pub const MAX_TITLE_BYTES: usize = 256;

/// The window the renderer draws into.
#[derive(Clone, Debug)]
struct WindowSpec {
    title: String,
    width: u32,
    height: u32,
}

#[derive(Debug, Default)]
struct State {
    tree: UiTree,
    window: Option<WindowSpec>,
}

/// The Fluent-subset Direct2D renderer.
///
/// The backend owns the UI tree and nothing else: no COM objects are stored,
/// so it is `Send + Sync` and every frame is rebuilt from scratch, which is
/// what keeps a frame a pure function of the tree (ADR-0018 §3).
/// Count of live [`D2dUiBackend`] instances in this process. When the last
/// backend drops on a thread, the thread-local Direct2D render context is
/// released before process exit so COM objects do not tear down under CRT TLS
/// shutdown.
static ACTIVE_BACKENDS: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
pub struct D2dUiBackend {
    state: Mutex<State>,
}

impl Default for D2dUiBackend {
    fn default() -> Self {
        ACTIVE_BACKENDS.fetch_add(1, Ordering::Relaxed);
        Self {
            state: Mutex::new(State::default()),
        }
    }
}

impl Drop for D2dUiBackend {
    fn drop(&mut self) {
        if ACTIVE_BACKENDS.fetch_sub(1, Ordering::AcqRel) == 1 {
            render::clear_thread_context();
        }
    }
}

impl D2dUiBackend {
    /// Creates an empty renderer.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnsupportedPlatform`] when the renderer is
    /// not available on this platform.
    pub fn new() -> Result<Self, UiBackendError> {
        if !cfg!(windows) {
            return Err(UiBackendError::UnsupportedPlatform);
        }
        Ok(Self::default())
    }

    /// Opens the window root.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::WrongParentKind`] when a root already
    /// exists and [`UiBackendError::InvalidArgument`] when the requested size
    /// is outside the accepted range.
    pub fn window(&self, title: &str, width: i64, height: i64) -> Result<u64, UiBackendError> {
        if title.len() > MAX_TITLE_BYTES {
            return Err(UiBackendError::Limit {
                which: "title-bytes",
            });
        }
        if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
            return Err(UiBackendError::InvalidArgument {
                which: "window-size",
            });
        }
        let mut state = self.lock()?;
        if state.window.is_some() {
            return Err(UiBackendError::WrongParentKind);
        }
        let handle = state.tree.insert(NodeKind::Root, None)?;
        state.window = Some(WindowSpec {
            title: title.to_owned(),
            width: u32::try_from(width).map_err(|_| UiBackendError::InvalidArgument {
                which: "window-size",
            })?,
            height: u32::try_from(height).map_err(|_| UiBackendError::InvalidArgument {
                which: "window-size",
            })?,
        });
        Ok(handle)
    }

    /// Adds a vertical layout container.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn column(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.lock()?.tree.insert(NodeKind::Column, Some(parent))
    }

    /// Adds a horizontal layout container.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn row(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.lock()?.tree.insert(NodeKind::Row, Some(parent))
    }

    /// Adds a text run.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn text(&self, parent: u64, content: &str) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Text, Some(parent))?;
        state.tree.set_text(handle, content)?;
        Ok(handle)
    }

    /// Adds a push button.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn button(&self, parent: u64, label: &str) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Button, Some(parent))?;
        state.tree.set_text(handle, label)?;
        Ok(handle)
    }

    /// # Errors
    /// Returns the button constructor's typed parent, limit or text errors.
    pub fn button_role(
        &self,
        parent: u64,
        label: &str,
        role: ButtonRole,
    ) -> Result<u64, UiBackendError> {
        let handle = self.button(parent, label)?;
        self.lock()?.tree.set_role(handle, role)?;
        Ok(handle)
    }

    /// Adds a non-interactive card container (`RFC-0065 §S4`).
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the parent is invalid, or limits are exceeded.
    pub fn card(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.lock()?.tree.insert(NodeKind::Card, Some(parent))
    }

    /// Adds a 1px horizontal divider leaf (`RFC-0065 §S4`).
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the parent is invalid, or limits are exceeded.
    pub fn divider(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.lock()?.tree.insert(NodeKind::Divider, Some(parent))
    }

    /// Adds a boolean checkbox control (`RFC-0065 §S4`).
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the parent or label is invalid, or limits are exceeded.
    pub fn checkbox(&self, parent: u64, label: &str) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Checkbox, Some(parent))?;
        state.tree.set_text(handle, label)?;
        Ok(handle)
    }

    /// Adds a boolean toggle switch control (`RFC-0065 §S4`).
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the parent or label is invalid, or limits are exceeded.
    pub fn toggle(&self, parent: u64, label: &str) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Toggle, Some(parent))?;
        state.tree.set_text(handle, label)?;
        Ok(handle)
    }

    /// Adds a bounded numeric slider (`RFC-0065 §S4`); refuses out-of-range values.
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the parent or range is invalid, or limits are exceeded.
    pub fn slider(
        &self,
        parent: u64,
        min: i64,
        max: i64,
        value: i64,
    ) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Slider, Some(parent))?;
        state.tree.set_slider_range(handle, min, max, value)?;
        Ok(handle)
    }

    /// Adds a single-line text input with placeholder (`RFC-0065 §S4`).
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the parent or placeholder is invalid, or limits are exceeded.
    pub fn text_input(&self, parent: u64, placeholder: &str) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::TextInput, Some(parent))?;
        state.tree.set_placeholder(handle, placeholder)?;
        Ok(handle)
    }

    /// Adds a bounded scroll viewport container (`RFC-0065 §S4`).
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the parent or viewport size is invalid, or limits are exceeded.
    pub fn scroll(&self, parent: u64, width: u64, height: u64) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Scroll, Some(parent))?;
        state.tree.set_scroll_viewport(handle, width, height)?;
        Ok(handle)
    }

    /// Adds a multi-view tabs container (`RFC-0065 §S4`).
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the parent is invalid, or limits are exceeded.
    pub fn tabs(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.lock()?.tree.insert(NodeKind::Tabs, Some(parent))
    }

    /// Sets the checked state of a checkbox or toggle.
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned or the handle is not a checkbox/toggle.
    pub fn set_checked(&self, handle: u64, checked: bool) -> Result<(), UiBackendError> {
        self.lock()?.tree.set_checked(handle, checked)
    }

    /// Sets the current value of a slider within its declared range.
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the handle is not a slider, or the value is out of range.
    pub fn set_value(&self, handle: u64, value: i64) -> Result<(), UiBackendError> {
        self.lock()?.tree.set_value(handle, value)
    }

    /// Sets the `(x, y)` scroll offset of a scroll viewport.
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned or the handle is not a scroll container.
    pub fn set_scroll_offset(&self, handle: u64, x: u64, y: u64) -> Result<(), UiBackendError> {
        self.lock()?.tree.set_scroll_offset(handle, x, y)
    }

    /// Selects the active page of a tabs container.
    ///
    /// # Errors
    /// Returns a [`UiBackendError`] if the tree lock is poisoned, the handle is not a tabs container, or the index is out of range.
    pub fn set_active_tab(&self, handle: u64, index: usize) -> Result<(), UiBackendError> {
        self.lock()?.tree.set_active_tab(handle, index)
    }

    /// Sets the explicit typographic role of a `Text` node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument` (`text-role`).
    pub fn set_text_role(&self, handle: u64, role: u64) -> Result<bool, UiBackendError> {
        let parsed = TextRole::from_u64(role)
            .ok_or(UiBackendError::InvalidArgument { which: "text-role" })?;
        self.lock()?.tree.set_text_role(handle, parsed)?;
        Ok(true)
    }

    /// Adds a semantic status pill `Badge` leaf node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, `Limit`, or `InvalidArgument` (`badge-tone`).
    pub fn badge(&self, parent: u64, label: &str, tone: u64) -> Result<u64, UiBackendError> {
        let parsed = BadgeTone::from_u64(tone).ok_or(UiBackendError::InvalidArgument {
            which: "badge-tone",
        })?;
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Badge, Some(parent))?;
        state.tree.set_text(handle, label)?;
        state.tree.set_badge_tone(handle, parsed)?;
        Ok(handle)
    }

    /// Adds a horizontal single-choice `RadioGroup` leaf node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn radio_group(&self, parent: u64, options: &[String]) -> Result<u64, UiBackendError> {
        if options.is_empty() || options.len() > crate::tree::MAX_OPTIONS {
            return Err(UiBackendError::Limit {
                which: "option-count",
            });
        }
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::RadioGroup, Some(parent))?;
        state.tree.set_radio_options(handle, options)?;
        Ok(handle)
    }

    /// Selects an option index on a `Dropdown` or `RadioGroup` node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument` (`radio-index`).
    pub fn set_selected(&self, handle: u64, index: usize) -> Result<bool, UiBackendError> {
        self.lock()?.tree.set_selected(handle, index)?;
        Ok(true)
    }

    /// Adds a deterministic `Spacer` leaf node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, `Limit`, or `InvalidArgument` (`spacer-size`).
    pub fn spacer(&self, parent: u64, size: i64) -> Result<u64, UiBackendError> {
        if !(0..=crate::tree::MAX_SPACER_PX).contains(&size) {
            return Err(UiBackendError::InvalidArgument {
                which: "spacer-size",
            });
        }
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Spacer, Some(parent))?;
        state.tree.set_spacer_px(handle, size)?;
        Ok(handle)
    }

    /// Sets the tree's explicit deterministic theme by canonical name (`ui@2`).
    ///
    /// # Errors
    /// Returns `InvalidArgument` (`theme-name`) for an unrecognised theme identifier.
    pub fn set_theme(&self, name: &str) -> Result<bool, UiBackendError> {
        let spec = ThemeSpec::parse(name).ok_or(UiBackendError::InvalidArgument {
            which: "theme-name",
        })?;
        self.lock()?.tree.set_theme(Some(spec));
        Ok(true)
    }

    /// Adds a fixed-left-width two-pane `Split` layout container (`ui@2`, max 2 children).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, `Limit`, or `InvalidArgument` (`split-width`).
    pub fn split(&self, parent: u64, left_width: i64) -> Result<u64, UiBackendError> {
        if !(crate::tree::MIN_SPLIT_WIDTH_PX..=crate::tree::MAX_SPLIT_WIDTH_PX)
            .contains(&left_width)
        {
            return Err(UiBackendError::InvalidArgument {
                which: "split-width",
            });
        }
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Split, Some(parent))?;
        state.tree.set_split_width(handle, left_width)?;
        Ok(handle)
    }

    /// Adds a vertical single-choice `NavList` leaf node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn nav_list(&self, parent: u64, items: &[String]) -> Result<u64, UiBackendError> {
        if items.is_empty() || items.len() > crate::tree::MAX_OPTIONS {
            return Err(UiBackendError::Limit {
                which: "option-count",
            });
        }
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::NavList, Some(parent))?;
        state.tree.set_nav_items(handle, items)?;
        Ok(handle)
    }

    /// Adds a scrollable multi-column `Table` leaf node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, `Limit`, or `InvalidArgument`.
    pub fn table(
        &self,
        parent: u64,
        columns: &[String],
        visible_rows: u64,
    ) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Table, Some(parent))?;
        state
            .tree
            .set_table_columns(handle, columns, visible_rows)?;
        Ok(handle)
    }

    /// Replaces the data rows of a `Table` node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_table_rows(
        &self,
        handle: u64,
        rows: Vec<Vec<String>>,
    ) -> Result<bool, UiBackendError> {
        self.lock()?.tree.set_table_rows(handle, rows)?;
        Ok(true)
    }

    /// Adds a collapsible `TreeView` leaf node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, `Limit`, or `InvalidArgument`.
    pub fn tree_view(&self, parent: u64, visible_rows: u64) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::TreeView, Some(parent))?;
        state.tree.set_tree_visible_rows(handle, visible_rows)?;
        Ok(handle)
    }

    /// Replaces the items of a `TreeView` node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_tree_items(
        &self,
        handle: u64,
        items: Vec<crate::tree::TreeItem>,
    ) -> Result<bool, UiBackendError> {
        self.lock()?.tree.set_tree_items(handle, items)?;
        Ok(true)
    }

    /// Toggles `expanded` on a branch item in a `TreeView` node.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument`.
    pub fn toggle_tree_item(&self, handle: u64, index: usize) -> Result<bool, UiBackendError> {
        self.lock()?.tree.toggle_tree_item(handle, index)
    }

    /// Updates the scroll row index on `Table`, `TreeView`, or `TextArea`.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn set_scroll_row(&self, handle: u64, row: usize) -> Result<(), UiBackendError> {
        self.lock()?.tree.set_scroll_row(handle, row)
    }

    /// Adds a multi-line `TextArea` control (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, `Limit`, or `InvalidArgument`.
    pub fn text_area(
        &self,
        parent: u64,
        placeholder: &str,
        rows: u64,
    ) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::TextArea, Some(parent))?;
        state.tree.set_placeholder(handle, placeholder)?;
        state.tree.set_textarea_rows(handle, rows)?;
        Ok(handle)
    }

    /// Updates active IME composition preview text on `TextInput` or `TextArea`.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_ime_composition(
        &self,
        handle: u64,
        composition: &str,
    ) -> Result<(), UiBackendError> {
        self.lock()?.tree.set_ime_composition(handle, composition)
    }

    /// Adds a floating `ContextMenu` overlay node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn context_menu(&self, parent: u64, options: &[String]) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::ContextMenu, Some(parent))?;
        state.tree.set_context_menu_options(handle, options)?;
        Ok(handle)
    }

    /// Opens or closes a `ContextMenu` at `(x, y)`.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn open_context_menu(&self, handle: u64, x: i32, y: i32) -> Result<bool, UiBackendError> {
        let mut state = self.lock()?;
        state.tree.set_overlay_anchor(handle, x, y)?;
        state.tree.set_overlay_open(handle, true)?;
        Ok(true)
    }

    /// Closes a `ContextMenu` or `Modal` overlay node.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn set_overlay_open(&self, handle: u64, open: bool) -> Result<bool, UiBackendError> {
        self.lock()?.tree.set_overlay_open(handle, open)?;
        Ok(true)
    }

    /// Adds a centered `Modal` overlay container (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn modal(&self, parent: u64, title: &str) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Modal, Some(parent))?;
        state.tree.set_text(handle, title)?;
        Ok(handle)
    }

    /// Adds a top-right `Toast` notification stack overlay (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn toast(&self, parent: u64) -> Result<u64, UiBackendError> {
        self.lock()?.tree.insert(NodeKind::Toast, Some(parent))
    }

    /// Pushes one notification into a `Toast` overlay (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, `Limit`, or `InvalidArgument`.
    pub fn toast_push(
        &self,
        handle: u64,
        message: &str,
        tone: u64,
    ) -> Result<bool, UiBackendError> {
        let parsed = BadgeTone::from_u64(tone).ok_or(UiBackendError::InvalidArgument {
            which: "badge-tone",
        })?;
        self.lock()?.tree.push_toast(handle, message, parsed)?;
        Ok(true)
    }

    /// Clears all notifications inside a `Toast` overlay (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn toast_clear(&self, handle: u64) -> Result<bool, UiBackendError> {
        self.lock()?.tree.clear_toasts(handle)?;
        Ok(true)
    }

    /// Dismisses one notification at `index` inside a `Toast` overlay.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn dismiss_toast(&self, handle: u64, index: usize) -> Result<bool, UiBackendError> {
        self.lock()?.tree.dismiss_toast(handle, index)?;
        Ok(true)
    }

    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind` or a poisoned-tree render error.
    pub fn set_enabled(&self, handle: u64, enabled: bool) -> Result<bool, UiBackendError> {
        self.lock()?.tree.set_enabled(handle, enabled)?;
        Ok(true)
    }

    /// Adds a dropdown with a fixed option list.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn dropdown(&self, parent: u64, options: &[String]) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Dropdown, Some(parent))?;
        state.tree.set_options(handle, options)?;
        Ok(handle)
    }

    /// Adds a fixed-size image preview.
    ///
    /// The `(width, height)` pair decides the node box once; a later
    /// [`D2dUiBackend::draw_image`] only supplies the payload and never
    /// rewrites the box (STEP-0717).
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
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::ImagePreview, Some(parent))?;
        state.tree.set_image_box(handle, width, height)?;
        Ok(handle)
    }

    /// Adds a progress bar.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, wrong parent kind
    /// or a limit overrun.
    pub fn progress(&self, parent: u64) -> Result<u64, UiBackendError> {
        let mut state = self.lock()?;
        let handle = state.tree.insert(NodeKind::Progress, Some(parent))?;
        state.tree.set_progress(handle, 0, 1)?;
        Ok(handle)
    }

    /// Replaces the text content of a node.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle or a limit overrun.
    pub fn set_text(&self, handle: u64, content: &str) -> Result<bool, UiBackendError> {
        self.lock()?.tree.set_text(handle, content)?;
        Ok(true)
    }

    /// Sets the `(done, of)` position of a progress bar.
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle or a wrong parent
    /// kind.
    pub fn set_progress(&self, handle: u64, done: u64, of: u64) -> Result<bool, UiBackendError> {
        self.lock()?.tree.set_progress(handle, done, of)?;
        Ok(true)
    }

    /// Blits a BGRA8 buffer into an image preview.
    ///
    /// The `(width, height)` pair is the **payload** size, not the box: the
    /// declared preview box (`image_preview`) is never rewritten, so a payload
    /// with different dimensions is drawn aspect-fit inside the box (STEP-0717).
    ///
    /// # Errors
    ///
    /// Returns the tree's typed refusals: unknown handle, a wrong parent kind
    /// or a limit overrun; the payload byte length must equal `width*height*4`
    /// exactly (`invalid-argument:image-payload`), so a truncated or padded
    /// buffer is never accepted.
    pub fn draw_image(
        &self,
        handle: u64,
        width: u64,
        height: u64,
        pixels: &[u8],
    ) -> Result<bool, UiBackendError> {
        self.lock()?
            .tree
            .set_image(handle, width, height, pixels.to_vec())?;
        Ok(true)
    }

    /// Renders the current tree into one deterministic frame.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::NoWindow`] when no window root exists and
    /// [`UiBackendError::RenderFailed`] when the platform renderer refuses
    /// the frame.
    pub fn render_frame(&self) -> Result<Frame, UiBackendError> {
        let (tree, window) = {
            let state = self.lock()?;
            let window = state.window.clone().ok_or(UiBackendError::NoWindow)?;
            (state.tree.clone(), window)
        };
        if let Some(theme) = tree.theme() {
            render::render_frame_overlay_with_theme(
                &tree,
                window.width,
                window.height,
                &PresentationOverlay::default(),
                theme,
            )
        } else {
            render::render_frame(&tree, window.width, window.height)
        }
    }

    /// # Errors
    /// Returns `NoWindow` or the platform renderer's typed failure.
    pub fn render_frame_overlay(
        &self,
        overlay: &PresentationOverlay,
    ) -> Result<Frame, UiBackendError> {
        let (tree, window) = {
            let state = self.lock()?;
            let window = state.window.clone().ok_or(UiBackendError::NoWindow)?;
            (state.tree.clone(), window)
        };
        if let Some(theme) = tree.theme() {
            render::render_frame_overlay_with_theme(
                &tree,
                window.width,
                window.height,
                overlay,
                theme,
            )
        } else {
            render::render_frame_overlay(&tree, window.width, window.height, overlay)
        }
    }

    /// Renders the current tree with an explicit overlay and theme override
    /// without mutating the process-global active theme. A guest-explicit
    /// `tree.theme()` takes precedence when set.
    ///
    /// # Errors
    /// Returns `NoWindow` or the platform renderer's typed failure.
    pub fn render_frame_overlay_with_theme(
        &self,
        overlay: &PresentationOverlay,
        theme: ThemeSpec,
    ) -> Result<Frame, UiBackendError> {
        let (tree, window) = {
            let state = self.lock()?;
            let window = state.window.clone().ok_or(UiBackendError::NoWindow)?;
            (state.tree.clone(), window)
        };
        let resolved = tree.theme().unwrap_or(theme);
        render::render_frame_overlay_with_theme(
            &tree,
            window.width,
            window.height,
            overlay,
            resolved,
        )
    }

    /// The frozen token-set identity this renderer draws with.
    #[must_use]
    pub fn token_set_version(&self) -> &'static str {
        tokens::TOKEN_SET_VERSION
    }

    /// The title of the open window, if one exists.
    #[must_use]
    pub fn window_title(&self) -> Option<String> {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.window.as_ref().map(|window| window.title.clone()))
    }

    /// Clones the current UI tree for hit-testing (STEP-0597).
    ///
    /// The tree is pure data; this read-only snapshot lets the runner run
    /// [`crate::layout::compute`] + [`crate::layout::Layout::hit`] for a
    /// coordinate click without touching the render path or the OS window. The
    /// client size is **not** part of this snapshot — the live client rect is a
    /// shell concern ([`crate::windowed::WindowedUiBackend::layout_input`]).
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::RenderFailed`] when the state lock is
    /// poisoned.
    pub fn tree_snapshot(&self) -> Result<UiTree, UiBackendError> {
        Ok(self.lock()?.tree.clone())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, State>, UiBackendError> {
        self.state.lock().map_err(|_| UiBackendError::RenderFailed {
            detail: "state poisoned".to_owned(),
        })
    }
}
