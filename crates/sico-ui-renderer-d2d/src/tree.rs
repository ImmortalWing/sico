//! The UI node model.
//!
//! The tree is the renderer's only input: a frame is a pure function of the
//! tree plus the frozen token table (ADR-0018 §3). Every mutation is checked
//! against the declared budgets before it allocates, so a limit overrun is a
//! typed refusal rather than a truncated or half-built tree.

use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::error::UiBackendError;
use crate::theme::ThemeSpec;
use crate::tokens::{BadgeTone, TextRole};

/// Maximum number of live nodes in one tree.
pub const MAX_NODES: usize = 4096;
/// Maximum depth of the node tree.
pub const MAX_DEPTH: usize = 64;
/// Maximum UTF-8 length of a single text run.
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
/// Maximum number of options in one dropdown or radio group.
pub const MAX_OPTIONS: usize = 1024;
/// Maximum size of one image payload in bytes.
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
/// Maximum explicit spacer extent in 96-DPI logical pixels.
pub const MAX_SPACER_PX: i64 = 4096;
/// Minimum allowed left-pane width for a `Split` container (96-DPI logical px).
pub const MIN_SPLIT_WIDTH_PX: i64 = 80;
/// Maximum allowed left-pane width for a `Split` container (96-DPI logical px).
pub const MAX_SPLIT_WIDTH_PX: i64 = 640;
/// Maximum number of columns in a `Table` widget.
pub const MAX_TABLE_COLS: usize = 32;
/// Maximum number of data rows in a `Table` widget.
pub const MAX_TABLE_ROWS: usize = 4096;
/// Maximum number of visible rows configured on `Table` / `TreeView` / `TextArea`.
pub const MAX_VISIBLE_ROWS: u64 = 64;
/// Maximum number of items in a `TreeView` widget.
pub const MAX_TREE_ITEMS: usize = 4096;
/// Maximum number of stacked notifications in a `Toast` overlay.
pub const MAX_TOASTS: usize = 8;
/// Maximum number of file paths accepted in a single drag-and-drop batch.
pub const MAX_DROPPED_FILES: usize = 32;
/// Maximum UTF-8 byte length of a system tray tooltip.
pub const MAX_TRAY_TOOLTIP_BYTES: usize = 256;

/// One item in a `TreeView` control (`ui@2`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeItem {
    /// Display label of this row.
    pub label: String,
    /// Zero-based indentation depth.
    pub depth: u16,
    /// Whether child items directly following this node are shown.
    pub expanded: bool,
    /// Whether this item represents a branch with children.
    pub has_children: bool,
}

/// One transient notification entry in a `Toast` overlay (`ui@2`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToastItem {
    /// Notification message text.
    pub message: String,
    /// Semantic tone controlling the left accent bar.
    pub tone: BadgeTone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ButtonRole {
    Primary,
    Secondary,
}

/// The kind of a UI node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeKind {
    /// The window root. Exactly one per tree.
    Root,
    /// A vertical layout container.
    Column,
    /// A horizontal layout container.
    Row,
    /// A text run.
    Text,
    /// A push button.
    Button,
    /// A dropdown with a fixed option list.
    Dropdown,
    /// A fixed-size image preview.
    ImagePreview,
    /// A progress bar.
    Progress,
    /// A visual grouping surface (`color.surface`, `radius.panel`, 1px border).
    /// Non-interactive container (RFC-0065 §S4).
    Card,
    /// A 1px horizontal separator in `control-border`. A leaf (RFC-0065 §S4).
    Divider,
    /// A boolean checkbox control; `checked` defaults to `false` (RFC-0065 §S4).
    Checkbox,
    /// A boolean switch control; `checked` defaults to `false` (RFC-0065 §S4).
    Toggle,
    /// A bounded numeric range slider (RFC-0065 §S4).
    Slider,
    /// A single-line UTF-8/CJK text entry control (RFC-0065 §S4).
    TextInput,
    /// A bounded viewport container that clips children (RFC-0065 §S4).
    Scroll,
    /// A structured multi-view container presenting only the active page (RFC-0065 §S4).
    Tabs,
    /// A compact semantic status pill label (`ui@2`). A leaf.
    Badge,
    /// A horizontal single-choice option group (`ui@2`). Interactive leaf.
    RadioGroup,
    /// A deterministic layout gap placeholder (`ui@2`). Non-interactive leaf.
    Spacer,
    /// A fixed-left-width two-pane layout container (`ui@2`, max 2 children).
    Split,
    /// A vertical navigation list with single active selection (`ui@2`).
    NavList,
    /// A scrollable multi-column data table (`ui@2`). Interactive leaf.
    Table,
    /// A hierarchical collapsible tree view (`ui@2`). Interactive leaf.
    TreeView,
    /// A multi-line UTF-8/CJK text entry control with IME preview (`ui@2`).
    TextArea,
    /// A floating single-choice right-click menu overlay (`ui@2`).
    ContextMenu,
    /// A centered modal dialog container blocking background clicks (`ui@2`).
    Modal,
    /// A top-right stacked transient notification overlay (`ui@2`).
    Toast,
}

impl NodeKind {
    /// Whether a node of this kind may hold children.
    #[must_use]
    pub fn accepts_children(self) -> bool {
        matches!(
            self,
            NodeKind::Root
                | NodeKind::Column
                | NodeKind::Row
                | NodeKind::Card
                | NodeKind::Scroll
                | NodeKind::Tabs
                | NodeKind::Split
                | NodeKind::Modal
        )
    }

    /// Whether this kind accepts children at all.
    #[must_use]
    pub fn is_container(self) -> bool {
        self.accepts_children()
    }

    #[must_use]
    pub fn is_focusable(self) -> bool {
        matches!(
            self,
            NodeKind::Button
                | NodeKind::Dropdown
                | NodeKind::Checkbox
                | NodeKind::Toggle
                | NodeKind::Slider
                | NodeKind::TextInput
                | NodeKind::Tabs
                | NodeKind::RadioGroup
                | NodeKind::NavList
                | NodeKind::Table
                | NodeKind::TreeView
                | NodeKind::TextArea
        )
    }

    /// Whether this node renders in the floating overlay pass rather than
    /// consuming space inside its parent's normal flow.
    #[must_use]
    pub fn is_overlay(self) -> bool {
        matches!(
            self,
            NodeKind::ContextMenu | NodeKind::Modal | NodeKind::Toast
        )
    }
}

/// A decoded image payload (BGRA8, row-major, no padding).
///
/// The width and height here are the **payload** dimensions — the size of the
/// decoded bitmap — deliberately distinct from the image-preview node's
/// declared box ([`UiNode::image_box`]). A preview box is decided once by
/// `image-preview(w, h)` and never by the payload, so the box survives a
/// decode failure and the payload is drawn aspect-fit inside it (STEP-0717).
///
/// Pixel bytes are reference-counted ([`Arc`]) so cloning a [`UiTree`] for
/// offscreen rendering or click hit-testing is O(1) instead of deep-copying up
/// to [`MAX_IMAGE_BYTES`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImageData {
    /// Payload width in pixels.
    pub width: u64,
    /// Payload height in pixels.
    pub height: u64,
    /// Shared immutable BGRA8 pixel bytes.
    pub pixels: Arc<[u8]>,
    /// Precomputed SHA-256 of `pixels` (all zeroes when empty) for O(1)
    /// renderer bitmap-cache lookup.
    digest: [u8; 32],
}

impl ImageData {
    /// Precomputed SHA-256 digest of the pixel buffer.
    #[cfg(windows)]
    #[must_use]
    pub(crate) fn digest(&self) -> [u8; 32] {
        self.digest
    }
}

/// One node of the UI tree.
#[derive(Clone, Debug)]
pub struct UiNode {
    /// The node kind.
    pub kind: NodeKind,
    /// The parent handle, absent for the root.
    pub parent: Option<u64>,
    /// Child handles, in insertion order.
    pub children: Vec<u64>,
    /// The text content of a text, button or dropdown node.
    pub text: String,
    /// The option list of a dropdown node.
    pub options: Vec<String>,
    /// The image payload of an image-preview node.
    pub image: Option<ImageData>,
    /// The declared image-preview box `(width, height)` in 96-DPI logical
    /// pixels, fixed by `image-preview(w, h)` and never rewritten by the
    /// payload. `None` only for an image-preview node created directly through
    /// [`UiTree::insert`] without the backend's `image_preview` (a degenerate
    /// node that renders nothing).
    pub image_box: Option<(u64, u64)>,
    /// The `(done, of)` position of a progress node.
    pub progress: Option<(u64, u64)>,
    pub role: ButtonRole,
    pub enabled: bool,
    /// Boolean state of a `Checkbox` or `Toggle` node (default `false`).
    pub checked: bool,
    /// Declared `(min, max)` bounds of a `Slider` node.
    pub slider_range: Option<(i64, i64)>,
    /// Current value of a `Slider` node (always inside `slider_range`).
    pub slider_value: i64,
    /// Placeholder text of a `TextInput` node.
    pub placeholder: String,
    /// Declared `(width, height)` viewport of a `Scroll` node.
    pub scroll_viewport: Option<(u64, u64)>,
    /// Current `(x, y)` scroll offset of a `Scroll` node.
    pub scroll_offset: (u64, u64),
    /// Active page index of a `Tabs` node (default `0`).
    pub active_tab: usize,
    /// Explicit typographic role of a `Text` node (default `Body`).
    pub text_role: TextRole,
    /// Semantic colour tone of a `Badge` node (default `Neutral`).
    pub badge_tone: BadgeTone,
    /// Selected option index of a `Dropdown` or `RadioGroup` node (default `0`).
    pub selected_index: usize,
    /// Explicit extent of a `Spacer` node in 96-DPI logical pixels (default `0`).
    pub spacer_px: u32,
    /// Fixed left-pane width of a `Split` container in 96-DPI logical pixels.
    pub split_left_px: u32,
    /// Column headers of a `Table` node.
    pub table_columns: Vec<String>,
    /// Data rows of a `Table` node.
    pub table_rows: Vec<Vec<String>>,
    /// Number of visible rows in a `Table` or `TreeView` viewport.
    pub visible_rows: u32,
    /// Vertical row scroll index for `Table`, `TreeView`, or `TextArea`.
    pub scroll_row: usize,
    /// Items of a `TreeView` node.
    pub tree_items: Vec<TreeItem>,
    /// Number of visible text lines for a `TextArea` node.
    pub textarea_rows: u32,
    /// Active IME preedit composition string shown underlined in `TextInput`/`TextArea`.
    pub ime_composition: String,
    /// Whether a `ContextMenu` or `Modal` overlay is currently visible.
    pub overlay_open: bool,
    /// Anchor position `(x, y)` in client logical pixels for a `ContextMenu`.
    pub overlay_anchor: (i32, i32),
    /// Active notifications inside a `Toast` overlay.
    pub toasts: Vec<ToastItem>,
}

impl UiNode {
    fn new(kind: NodeKind, parent: Option<u64>) -> Self {
        Self {
            kind,
            parent,
            children: Vec::new(),
            text: String::new(),
            options: Vec::new(),
            image: None,
            image_box: None,
            progress: None,
            role: ButtonRole::Secondary,
            enabled: true,
            checked: false,
            slider_range: None,
            slider_value: 0,
            placeholder: String::new(),
            scroll_viewport: None,
            scroll_offset: (0, 0),
            active_tab: 0,
            text_role: TextRole::Body,
            badge_tone: BadgeTone::Neutral,
            selected_index: 0,
            spacer_px: 0,
            split_left_px: 184,
            table_columns: Vec::new(),
            table_rows: Vec::new(),
            visible_rows: 5,
            scroll_row: 0,
            tree_items: Vec::new(),
            textarea_rows: 4,
            ime_composition: String::new(),
            overlay_open: false,
            overlay_anchor: (0, 0),
            toasts: Vec::new(),
        }
    }
}

/// The UI tree: an ordered forest with exactly one root.
#[derive(Clone, Debug, Default)]
pub struct UiTree {
    nodes: Vec<UiNode>,
    root: Option<u64>,
    theme: Option<ThemeSpec>,
}

impl UiTree {
    /// An empty tree.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The root handle, if a window root exists.
    #[must_use]
    pub fn root(&self) -> Option<u64> {
        self.root
    }

    /// The number of live nodes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the tree holds no nodes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Returns the guest-selected explicit theme override, if any.
    #[must_use]
    pub fn theme(&self) -> Option<ThemeSpec> {
        self.theme
    }

    /// Sets the tree's explicit deterministic theme override (`None` restores
    /// the host/CLI active theme).
    pub fn set_theme(&mut self, theme: Option<ThemeSpec>) {
        self.theme = theme;
    }

    /// Borrows a node by handle.
    #[must_use]
    pub fn node(&self, handle: u64) -> Option<&UiNode> {
        self.nodes.get(Self::index(handle)?)
    }

    /// Iterates over every node in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (u64, &UiNode)> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (index as u64 + 1, node))
    }

    /// Inserts a node under `parent`.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::Limit`] when the node count or the tree
    /// depth budget would be exceeded, [`UiBackendError::UnknownHandle`] for
    /// an unknown parent and [`UiBackendError::WrongParentKind`] when the
    /// parent cannot accept children.
    pub fn insert(&mut self, kind: NodeKind, parent: Option<u64>) -> Result<u64, UiBackendError> {
        if self.nodes.len() >= MAX_NODES {
            return Err(UiBackendError::Limit {
                which: "node-count",
            });
        }
        match parent {
            None => {
                if self.root.is_some() {
                    return Err(UiBackendError::WrongParentKind);
                }
            }
            Some(parent_handle) => {
                let parent_node = self
                    .node(parent_handle)
                    .ok_or(UiBackendError::UnknownHandle)?;
                if !parent_node.kind.accepts_children() {
                    return Err(UiBackendError::WrongParentKind);
                }
                if parent_node.kind == NodeKind::Split && parent_node.children.len() >= 2 {
                    return Err(UiBackendError::Limit {
                        which: "split-children",
                    });
                }
            }
        }
        if kind == NodeKind::Root && parent.is_some() {
            return Err(UiBackendError::WrongParentKind);
        }
        if kind != NodeKind::Root && parent.is_none() {
            return Err(UiBackendError::WrongParentKind);
        }
        if let Some(parent_handle) = parent
            && self.depth_of(parent_handle)? + 1 > MAX_DEPTH
        {
            return Err(UiBackendError::Limit {
                which: "tree-depth",
            });
        }
        self.nodes.push(UiNode::new(kind, parent));
        let handle = self.nodes.len() as u64;
        if kind == NodeKind::Root {
            self.root = Some(handle);
        }
        if let Some(parent_handle) = parent
            && let Some(parent_node) = self.nodes.get_mut(Self::index(parent_handle).unwrap_or(0))
        {
            parent_node.children.push(handle);
        }
        Ok(handle)
    }

    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind` for a non-button target.
    pub fn set_role(&mut self, handle: u64, role: ButtonRole) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Button {
            return Err(UiBackendError::WrongParentKind);
        }
        node.role = role;
        Ok(())
    }

    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind` for a non-interactive target.
    pub fn set_enabled(&mut self, handle: u64, enabled: bool) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if !node.kind.is_focusable() {
            return Err(UiBackendError::WrongParentKind);
        }
        node.enabled = enabled;
        Ok(())
    }

    /// Sets the boolean state of a `Checkbox` or `Toggle` node.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind` for non-boolean kinds.
    pub fn set_checked(&mut self, handle: u64, checked: bool) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if !matches!(node.kind, NodeKind::Checkbox | NodeKind::Toggle) {
            return Err(UiBackendError::WrongParentKind);
        }
        node.checked = checked;
        Ok(())
    }

    /// Sets the declared `[min, max]` range and initial value of a `Slider`.
    /// Never clamps: refuses `min > max` or `value` outside `[min, max]`.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument`.
    pub fn set_slider_range(
        &mut self,
        handle: u64,
        min: i64,
        max: i64,
        value: i64,
    ) -> Result<(), UiBackendError> {
        if min > max || value < min || value > max {
            return Err(UiBackendError::InvalidArgument {
                which: "slider-range",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Slider {
            return Err(UiBackendError::WrongParentKind);
        }
        node.slider_range = Some((min, max));
        node.slider_value = value;
        Ok(())
    }

    /// Updates the current value of a `Slider` inside its declared range.
    /// Never clamps: values outside `[min, max]` are refused.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument`.
    pub fn set_value(&mut self, handle: u64, value: i64) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Slider {
            return Err(UiBackendError::WrongParentKind);
        }
        let Some((min, max)) = node.slider_range else {
            return Err(UiBackendError::InvalidArgument {
                which: "slider-range",
            });
        };
        if value < min || value > max {
            return Err(UiBackendError::InvalidArgument {
                which: "slider-value",
            });
        }
        node.slider_value = value;
        Ok(())
    }

    /// Sets the placeholder text of a `TextInput` or `TextArea` node (bounded by `MAX_TEXT_BYTES`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_placeholder(&mut self, handle: u64, text: &str) -> Result<(), UiBackendError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if !matches!(node.kind, NodeKind::TextInput | NodeKind::TextArea) {
            return Err(UiBackendError::WrongParentKind);
        }
        text.clone_into(&mut node.placeholder);
        Ok(())
    }

    /// Sets the declared `(width, height)` viewport of a `Scroll` node.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument`.
    pub fn set_scroll_viewport(
        &mut self,
        handle: u64,
        width: u64,
        height: u64,
    ) -> Result<(), UiBackendError> {
        if width == 0 || height == 0 || width > i32::MAX as u64 || height > i32::MAX as u64 {
            return Err(UiBackendError::InvalidArgument {
                which: "scroll-viewport",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Scroll {
            return Err(UiBackendError::WrongParentKind);
        }
        node.scroll_viewport = Some((width, height));
        Ok(())
    }

    /// Sets the `(x, y)` scroll offset of a `Scroll` node.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn set_scroll_offset(&mut self, handle: u64, x: u64, y: u64) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Scroll {
            return Err(UiBackendError::WrongParentKind);
        }
        node.scroll_offset = (x, y);
        Ok(())
    }

    /// Selects the active page of a `Tabs` node; refuses `index >= children`.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument`.
    pub fn set_active_tab(&mut self, handle: u64, index: usize) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Tabs {
            return Err(UiBackendError::WrongParentKind);
        }
        if index >= node.children.len() {
            return Err(UiBackendError::InvalidArgument { which: "tab-index" });
        }
        node.active_tab = index;
        Ok(())
    }

    /// Sets the explicit typographic role of a `Text` node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind` for a non-text node.
    pub fn set_text_role(&mut self, handle: u64, role: TextRole) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Text {
            return Err(UiBackendError::WrongParentKind);
        }
        node.text_role = role;
        Ok(())
    }

    /// Sets the semantic tone of a `Badge` node (`ui@2`).
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind` for a non-badge node.
    pub fn set_badge_tone(&mut self, handle: u64, tone: BadgeTone) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Badge {
            return Err(UiBackendError::WrongParentKind);
        }
        node.badge_tone = tone;
        Ok(())
    }

    /// Sets the explicit logical-pixel extent of a `Spacer` node (`0..=MAX_SPACER_PX`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument` (`spacer-size`).
    pub fn set_spacer_px(&mut self, handle: u64, size: i64) -> Result<(), UiBackendError> {
        if !(0..=MAX_SPACER_PX).contains(&size) {
            return Err(UiBackendError::InvalidArgument {
                which: "spacer-size",
            });
        }
        let px = u32::try_from(size).map_err(|_| UiBackendError::InvalidArgument {
            which: "spacer-size",
        })?;
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Spacer {
            return Err(UiBackendError::WrongParentKind);
        }
        node.spacer_px = px;
        Ok(())
    }

    /// Sets the selected option index of a `Dropdown`, `RadioGroup`, `NavList`,
    /// `Table`, `TreeView`, or `ContextMenu` node.
    /// Never clamps: refuses out-of-range index with `radio-index`.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument` (`radio-index`).
    pub fn set_selected(&mut self, handle: u64, index: usize) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        let len = match node.kind {
            NodeKind::Dropdown
            | NodeKind::RadioGroup
            | NodeKind::NavList
            | NodeKind::ContextMenu => node.options.len(),
            NodeKind::Table => node.table_rows.len(),
            NodeKind::TreeView => node.tree_items.len(),
            _ => return Err(UiBackendError::WrongParentKind),
        };
        if index >= len {
            return Err(UiBackendError::InvalidArgument {
                which: "radio-index",
            });
        }
        node.selected_index = index;
        Ok(())
    }

    /// Configures column headers and visible viewport row count of a `Table`.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, `Limit`, or `InvalidArgument`.
    pub fn set_table_columns(
        &mut self,
        handle: u64,
        columns: &[String],
        visible_rows: u64,
    ) -> Result<(), UiBackendError> {
        if columns.is_empty() || columns.len() > MAX_TABLE_COLS {
            return Err(UiBackendError::Limit {
                which: "table-cols",
            });
        }
        if visible_rows == 0 || visible_rows > MAX_VISIBLE_ROWS {
            return Err(UiBackendError::InvalidArgument {
                which: "visible-rows",
            });
        }
        let total_bytes: usize = columns.iter().map(String::len).sum();
        if total_bytes > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Table {
            return Err(UiBackendError::WrongParentKind);
        }
        node.table_columns = columns.to_vec();
        node.visible_rows = u32::try_from(visible_rows).unwrap_or(5);
        node.selected_index = 0;
        node.scroll_row = 0;
        Ok(())
    }

    /// Replaces the data rows of a `Table` node (bounded by `MAX_TABLE_ROWS`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_table_rows(
        &mut self,
        handle: u64,
        rows: Vec<Vec<String>>,
    ) -> Result<(), UiBackendError> {
        if rows.len() > MAX_TABLE_ROWS {
            return Err(UiBackendError::Limit {
                which: "table-rows",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Table {
            return Err(UiBackendError::WrongParentKind);
        }
        let col_count = node.table_columns.len();
        if col_count > 0 && rows.iter().any(|row| row.len() > col_count) {
            return Err(UiBackendError::Limit {
                which: "table-cols",
            });
        }
        node.table_rows = rows;
        node.scroll_row = 0;
        node.selected_index = 0;
        Ok(())
    }

    /// Sets the visible row count of a `TreeView` node.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument`.
    pub fn set_tree_visible_rows(
        &mut self,
        handle: u64,
        visible_rows: u64,
    ) -> Result<(), UiBackendError> {
        if visible_rows == 0 || visible_rows > MAX_VISIBLE_ROWS {
            return Err(UiBackendError::InvalidArgument {
                which: "visible-rows",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::TreeView {
            return Err(UiBackendError::WrongParentKind);
        }
        node.visible_rows = u32::try_from(visible_rows).unwrap_or(5);
        Ok(())
    }

    /// Replaces the items of a `TreeView` node (bounded by `MAX_TREE_ITEMS`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_tree_items(
        &mut self,
        handle: u64,
        items: Vec<TreeItem>,
    ) -> Result<(), UiBackendError> {
        if items.len() > MAX_TREE_ITEMS {
            return Err(UiBackendError::Limit {
                which: "tree-items",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::TreeView {
            return Err(UiBackendError::WrongParentKind);
        }
        node.tree_items = items;
        node.scroll_row = 0;
        node.selected_index = 0;
        Ok(())
    }

    /// Toggles `expanded` on a branch item in a `TreeView` node.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument`.
    pub fn toggle_tree_item(&mut self, handle: u64, index: usize) -> Result<bool, UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::TreeView {
            return Err(UiBackendError::WrongParentKind);
        }
        let item = node
            .tree_items
            .get_mut(index)
            .ok_or(UiBackendError::InvalidArgument {
                which: "radio-index",
            })?;
        if item.has_children {
            item.expanded = !item.expanded;
        }
        Ok(item.expanded)
    }

    /// Sets the vertical row scroll index of a `Table`, `TreeView`, or `TextArea`.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn set_scroll_row(&mut self, handle: u64, row: usize) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if !matches!(
            node.kind,
            NodeKind::Table | NodeKind::TreeView | NodeKind::TextArea
        ) {
            return Err(UiBackendError::WrongParentKind);
        }
        node.scroll_row = row;
        Ok(())
    }

    /// Sets the visible line count of a `TextArea` node.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument`.
    pub fn set_textarea_rows(&mut self, handle: u64, rows: u64) -> Result<(), UiBackendError> {
        if rows == 0 || rows > MAX_VISIBLE_ROWS {
            return Err(UiBackendError::InvalidArgument {
                which: "visible-rows",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::TextArea {
            return Err(UiBackendError::WrongParentKind);
        }
        node.textarea_rows = u32::try_from(rows).unwrap_or(4);
        Ok(())
    }

    /// Updates the live IME composition preview string on a `TextInput` or `TextArea`.
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_ime_composition(
        &mut self,
        handle: u64,
        composition: &str,
    ) -> Result<(), UiBackendError> {
        if composition.len() > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if !matches!(node.kind, NodeKind::TextInput | NodeKind::TextArea) {
            return Err(UiBackendError::WrongParentKind);
        }
        composition.clone_into(&mut node.ime_composition);
        Ok(())
    }

    /// Sets the option list of a `ContextMenu` node (`1..=MAX_OPTIONS`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_context_menu_options(
        &mut self,
        handle: u64,
        options: &[String],
    ) -> Result<(), UiBackendError> {
        if options.is_empty() || options.len() > MAX_OPTIONS {
            return Err(UiBackendError::Limit {
                which: "option-count",
            });
        }
        let total: usize = options.iter().map(String::len).sum();
        if total > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::ContextMenu {
            return Err(UiBackendError::WrongParentKind);
        }
        node.options = options.to_vec();
        node.selected_index = 0;
        Ok(())
    }

    /// Opens or closes a `ContextMenu` or `Modal` overlay node.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn set_overlay_open(&mut self, handle: u64, open: bool) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if !matches!(node.kind, NodeKind::ContextMenu | NodeKind::Modal) {
            return Err(UiBackendError::WrongParentKind);
        }
        node.overlay_open = open;
        Ok(())
    }

    /// Sets the anchor `(x, y)` of a `ContextMenu` overlay node.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn set_overlay_anchor(
        &mut self,
        handle: u64,
        x: i32,
        y: i32,
    ) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::ContextMenu {
            return Err(UiBackendError::WrongParentKind);
        }
        node.overlay_anchor = (x.max(0), y.max(0));
        Ok(())
    }

    /// Pushes one notification into a `Toast` overlay (refuses `MAX_TOASTS + 1`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn push_toast(
        &mut self,
        handle: u64,
        message: &str,
        tone: BadgeTone,
    ) -> Result<(), UiBackendError> {
        if message.len() > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Toast {
            return Err(UiBackendError::WrongParentKind);
        }
        if node.toasts.len() >= MAX_TOASTS {
            return Err(UiBackendError::Limit {
                which: "toast-count",
            });
        }
        node.toasts.push(ToastItem {
            message: message.to_owned(),
            tone,
        });
        Ok(())
    }

    /// Dismisses a single notification at `index` from a `Toast` overlay.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn dismiss_toast(&mut self, handle: u64, index: usize) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Toast {
            return Err(UiBackendError::WrongParentKind);
        }
        if index < node.toasts.len() {
            node.toasts.remove(index);
        }
        Ok(())
    }

    /// Clears all notifications inside a `Toast` overlay.
    ///
    /// # Errors
    /// Returns `UnknownHandle` or `WrongParentKind`.
    pub fn clear_toasts(&mut self, handle: u64) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Toast {
            return Err(UiBackendError::WrongParentKind);
        }
        node.toasts.clear();
        Ok(())
    }

    /// Sets the fixed left-pane width of a `Split` container (`80..=640`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `InvalidArgument` (`split-width`).
    pub fn set_split_width(&mut self, handle: u64, width: i64) -> Result<(), UiBackendError> {
        if !(MIN_SPLIT_WIDTH_PX..=MAX_SPLIT_WIDTH_PX).contains(&width) {
            return Err(UiBackendError::InvalidArgument {
                which: "split-width",
            });
        }
        let px = u32::try_from(width).map_err(|_| UiBackendError::InvalidArgument {
            which: "split-width",
        })?;
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Split {
            return Err(UiBackendError::WrongParentKind);
        }
        node.split_left_px = px;
        Ok(())
    }

    /// Sets the item list of a `NavList` node (`1..=MAX_OPTIONS`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_nav_items(&mut self, handle: u64, options: &[String]) -> Result<(), UiBackendError> {
        if options.is_empty() || options.len() > MAX_OPTIONS {
            return Err(UiBackendError::Limit {
                which: "option-count",
            });
        }
        let total: usize = options.iter().map(String::len).sum();
        if total > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::NavList {
            return Err(UiBackendError::WrongParentKind);
        }
        node.options = options.to_vec();
        node.selected_index = 0;
        Ok(())
    }

    /// Sets the option list of a `RadioGroup` node (`1..=MAX_OPTIONS`).
    ///
    /// # Errors
    /// Returns `UnknownHandle`, `WrongParentKind`, or `Limit`.
    pub fn set_radio_options(
        &mut self,
        handle: u64,
        options: &[String],
    ) -> Result<(), UiBackendError> {
        if options.is_empty() || options.len() > MAX_OPTIONS {
            return Err(UiBackendError::Limit {
                which: "option-count",
            });
        }
        let total: usize = options.iter().map(String::len).sum();
        if total > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::RadioGroup {
            return Err(UiBackendError::WrongParentKind);
        }
        node.options = options.to_vec();
        node.selected_index = 0;
        Ok(())
    }

    /// Replaces the text content of a node.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnknownHandle`] for an unknown handle and
    /// [`UiBackendError::Limit`] when the text exceeds the declared budget.
    pub fn set_text(&mut self, handle: u64, content: &str) -> Result<(), UiBackendError> {
        if content.len() > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        content.clone_into(&mut node.text);
        Ok(())
    }

    /// Sets the option list of a dropdown node.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnknownHandle`] for an unknown handle,
    /// [`UiBackendError::WrongParentKind`] when the node is not a dropdown
    /// and [`UiBackendError::Limit`] when the option budget is exceeded.
    pub fn set_options(&mut self, handle: u64, options: &[String]) -> Result<(), UiBackendError> {
        if options.len() > MAX_OPTIONS {
            return Err(UiBackendError::Limit {
                which: "option-count",
            });
        }
        let total: usize = options.iter().map(String::len).sum();
        if total > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "text-bytes",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Dropdown {
            return Err(UiBackendError::WrongParentKind);
        }
        node.options = options.to_vec();
        Ok(())
    }

    /// Sets the `(done, of)` position of a progress node.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnknownHandle`] for an unknown handle and
    /// [`UiBackendError::WrongParentKind`] when the node is not a progress
    /// bar.
    pub fn set_progress(&mut self, handle: u64, done: u64, of: u64) -> Result<(), UiBackendError> {
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::Progress {
            return Err(UiBackendError::WrongParentKind);
        }
        node.progress = Some((done, of));
        Ok(())
    }

    /// Declares the fixed `(width, height)` box of an image-preview node.
    ///
    /// This is the `image-preview(w, h)` half of the contract (STEP-0717): the
    /// node box is decided here and is **never** rewritten by a later payload,
    /// so a preview keeps its declared size when decoding fails or has not
    /// started yet.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnknownHandle`] for an unknown handle,
    /// [`UiBackendError::WrongParentKind`] when the node is not an image
    /// preview, and [`UiBackendError::Limit`] (`image-dimensions`) when
    /// `width * height * 4` overflows — such a box could never hold a payload.
    pub fn set_image_box(
        &mut self,
        handle: u64,
        width: u64,
        height: u64,
    ) -> Result<(), UiBackendError> {
        // The box is a pixel budget: `width * height * 4` must stay representable
        // or the box could never hold a payload. Refused with the same
        // `image-dimensions` limit the `image-preview` constructor used before
        // STEP-0717 separated box declaration from payload (review round 1).
        width
            .checked_mul(height)
            .and_then(|area| area.checked_mul(4))
            .ok_or(UiBackendError::Limit {
                which: "image-dimensions",
            })?;
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::ImagePreview {
            return Err(UiBackendError::WrongParentKind);
        }
        node.image_box = Some((width, height));
        Ok(())
    }

    /// Attaches an image payload to an image-preview node.
    ///
    /// The payload's byte length must equal `width * height * 4` **exactly** —
    /// no truncation, no padding, no silent resize. The declared box of the
    /// node ([`UiNode::image_box`]) is left untouched, so a payload whose
    /// dimensions differ from the box is drawn aspect-fit inside it (STEP-0717).
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnknownHandle`] for an unknown handle,
    /// [`UiBackendError::WrongParentKind`] when the node is not an image
    /// preview, [`UiBackendError::Limit`] when the payload exceeds the declared
    /// size budget or the dimensions overflow, and
    /// [`UiBackendError::InvalidArgument`] when the byte length does not match
    /// `width * height * 4`.
    pub fn set_image(
        &mut self,
        handle: u64,
        width: u64,
        height: u64,
        pixels: Vec<u8>,
    ) -> Result<(), UiBackendError> {
        if pixels.len() > MAX_IMAGE_BYTES {
            return Err(UiBackendError::Limit {
                which: "image-bytes",
            });
        }
        let expected = width
            .checked_mul(height)
            .and_then(|area| area.checked_mul(4))
            .ok_or(UiBackendError::Limit {
                which: "image-dimensions",
            })?;
        // A payload is the decoded bitmap: its byte length must equal the
        // declared pixel dimensions exactly. The empty-payload form no longer
        // doubles as a box declaration — that is `set_image_box`'s job — so a
        // zero-length payload with a non-degenerate size is a typed refusal,
        // never a silent truncation or an empty preview.
        if expected != pixels.len() as u64 {
            return Err(UiBackendError::InvalidArgument {
                which: "image-payload",
            });
        }
        let node = self
            .nodes
            .get_mut(Self::index(handle).ok_or(UiBackendError::UnknownHandle)?)
            .ok_or(UiBackendError::UnknownHandle)?;
        if node.kind != NodeKind::ImagePreview {
            return Err(UiBackendError::WrongParentKind);
        }
        let digest = if pixels.is_empty() {
            [0u8; 32]
        } else {
            Sha256::digest(&pixels).into()
        };
        node.image = Some(ImageData {
            width,
            height,
            pixels: Arc::from(pixels),
            digest,
        });
        Ok(())
    }

    /// The depth of a node, with the root at depth 0.
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::UnknownHandle`] for an unknown handle.
    pub fn depth_of(&self, handle: u64) -> Result<usize, UiBackendError> {
        let mut depth = 0usize;
        let mut current = Some(handle);
        while let Some(node_handle) = current {
            let node = self
                .node(node_handle)
                .ok_or(UiBackendError::UnknownHandle)?;
            current = node.parent;
            depth += 1;
            if depth > MAX_DEPTH + 1 {
                return Err(UiBackendError::Limit {
                    which: "tree-depth",
                });
            }
        }
        Ok(depth.saturating_sub(1))
    }

    fn index(handle: u64) -> Option<usize> {
        if handle == 0 {
            return None;
        }
        let index = usize::try_from(handle - 1).ok()?;
        Some(index)
    }
}

#[cfg(test)]
mod role_state_tests {
    use super::*;

    #[test]
    fn buttons_have_typed_roles_and_enabled_state() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let button = tree.insert(NodeKind::Button, Some(column)).unwrap();
        assert_eq!(tree.node(button).unwrap().role, ButtonRole::Secondary);
        assert!(tree.node(button).unwrap().enabled);
        tree.set_role(button, ButtonRole::Primary).unwrap();
        tree.set_enabled(button, false).unwrap();
        assert_eq!(tree.node(button).unwrap().role, ButtonRole::Primary);
        assert!(!tree.node(button).unwrap().enabled);
        assert!(matches!(
            tree.set_enabled(999, false),
            Err(UiBackendError::UnknownHandle)
        ));
    }

    #[test]
    fn non_interactive_text_cannot_be_disabled_or_focused() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let text = tree.insert(NodeKind::Text, Some(column)).unwrap();
        assert!(matches!(
            tree.set_enabled(text, false),
            Err(UiBackendError::WrongParentKind)
        ));
        assert!(!NodeKind::Text.is_focusable());
        assert!(NodeKind::Button.is_focusable());
        assert!(NodeKind::Dropdown.is_focusable());
    }

    #[test]
    fn card_accepts_children_and_divider_is_non_interactive_leaf() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let card = tree.insert(NodeKind::Card, Some(column)).unwrap();
        let divider = tree.insert(NodeKind::Divider, Some(card)).unwrap();
        assert!(NodeKind::Card.accepts_children());
        assert!(!NodeKind::Card.is_focusable());
        assert!(!NodeKind::Divider.accepts_children());
        assert!(!NodeKind::Divider.is_focusable());
        assert!(matches!(
            tree.insert(NodeKind::Text, Some(divider)),
            Err(UiBackendError::WrongParentKind)
        ));
        assert!(matches!(
            tree.set_enabled(card, false),
            Err(UiBackendError::WrongParentKind)
        ));
        assert!(matches!(
            tree.set_enabled(divider, false),
            Err(UiBackendError::WrongParentKind)
        ));
    }

    #[test]
    fn u3b_boolean_and_slider_controls_enforce_kind_and_bounds() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let col = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let check = tree.insert(NodeKind::Checkbox, Some(col)).unwrap();
        let toggle = tree.insert(NodeKind::Toggle, Some(col)).unwrap();
        let slider = tree.insert(NodeKind::Slider, Some(col)).unwrap();
        let btn = tree.insert(NodeKind::Button, Some(col)).unwrap();

        assert!(!tree.node(check).unwrap().checked);
        tree.set_checked(check, true).unwrap();
        tree.set_checked(toggle, true).unwrap();
        assert!(tree.node(check).unwrap().checked);
        assert!(tree.node(toggle).unwrap().checked);
        assert!(matches!(
            tree.set_checked(btn, true),
            Err(UiBackendError::WrongParentKind)
        ));
        assert!(matches!(
            tree.set_checked(slider, true),
            Err(UiBackendError::WrongParentKind)
        ));

        // Out-of-range slider values are refused, never clamped.
        assert!(matches!(
            tree.set_slider_range(slider, 10, 5, 7),
            Err(UiBackendError::InvalidArgument {
                which: "slider-range"
            })
        ));
        assert!(matches!(
            tree.set_slider_range(slider, 0, 10, 11),
            Err(UiBackendError::InvalidArgument {
                which: "slider-range"
            })
        ));
        tree.set_slider_range(slider, 0, 10, 5).unwrap();
        assert_eq!(tree.node(slider).unwrap().slider_value, 5);
        assert!(matches!(
            tree.set_value(slider, -1),
            Err(UiBackendError::InvalidArgument {
                which: "slider-value"
            })
        ));
        assert_eq!(tree.node(slider).unwrap().slider_value, 5);
        tree.set_value(slider, 10).unwrap();
        assert_eq!(tree.node(slider).unwrap().slider_value, 10);
        assert!(matches!(
            tree.set_value(check, 1),
            Err(UiBackendError::WrongParentKind)
        ));
    }

    #[test]
    fn u3c_text_input_scroll_and_tabs_enforce_limits_and_kinds() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let col = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let input = tree.insert(NodeKind::TextInput, Some(col)).unwrap();
        let scroll = tree.insert(NodeKind::Scroll, Some(col)).unwrap();
        let tabs = tree.insert(NodeKind::Tabs, Some(col)).unwrap();
        let page0 = tree.insert(NodeKind::Column, Some(tabs)).unwrap();
        let _page1 = tree.insert(NodeKind::Column, Some(tabs)).unwrap();

        assert!(NodeKind::TextInput.is_focusable());
        assert!(!NodeKind::TextInput.accepts_children());
        assert!(NodeKind::Scroll.accepts_children());
        assert!(!NodeKind::Scroll.is_focusable());
        assert!(NodeKind::Tabs.accepts_children());
        assert!(NodeKind::Tabs.is_focusable());

        tree.set_placeholder(input, "Search...").unwrap();
        assert!(matches!(
            tree.set_placeholder(page0, "nope"),
            Err(UiBackendError::WrongParentKind)
        ));
        let over = "x".repeat(MAX_TEXT_BYTES + 1);
        assert!(matches!(
            tree.set_placeholder(input, &over),
            Err(UiBackendError::Limit {
                which: "text-bytes"
            })
        ));

        tree.set_scroll_viewport(scroll, 300, 200).unwrap();
        assert!(matches!(
            tree.set_scroll_viewport(scroll, 0, 200),
            Err(UiBackendError::InvalidArgument {
                which: "scroll-viewport"
            })
        ));
        tree.set_scroll_offset(scroll, 0, 40).unwrap();
        assert_eq!(tree.node(scroll).unwrap().scroll_offset, (0, 40));

        assert!(matches!(
            tree.set_active_tab(tabs, 2),
            Err(UiBackendError::InvalidArgument { which: "tab-index" })
        ));
        tree.set_active_tab(tabs, 1).unwrap();
        assert_eq!(tree.node(tabs).unwrap().active_tab, 1);
        assert!(matches!(
            tree.set_active_tab(scroll, 0),
            Err(UiBackendError::WrongParentKind)
        ));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn u2_foundation_primitives_enforce_kind_bounds_and_theme() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let col = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let text = tree.insert(NodeKind::Text, Some(col)).unwrap();
        let badge = tree.insert(NodeKind::Badge, Some(col)).unwrap();
        let radio = tree.insert(NodeKind::RadioGroup, Some(col)).unwrap();
        let spacer = tree.insert(NodeKind::Spacer, Some(col)).unwrap();
        let dd = tree.insert(NodeKind::Dropdown, Some(col)).unwrap();

        // Default text role stays Body for v1 parity.
        assert_eq!(tree.node(text).unwrap().text_role, TextRole::Body);
        tree.set_text_role(text, TextRole::Title).unwrap();
        assert_eq!(tree.node(text).unwrap().text_role, TextRole::Title);
        assert!(matches!(
            tree.set_text_role(badge, TextRole::Code),
            Err(UiBackendError::WrongParentKind)
        ));

        // Badge is non-interactive leaf and accepts text updates + semantic tones.
        assert!(!NodeKind::Badge.accepts_children());
        assert!(!NodeKind::Badge.is_focusable());
        tree.set_text(badge, "OK").unwrap();
        tree.set_badge_tone(badge, BadgeTone::Success).unwrap();
        assert_eq!(tree.node(badge).unwrap().badge_tone, BadgeTone::Success);
        assert!(matches!(
            tree.set_badge_tone(text, BadgeTone::Error),
            Err(UiBackendError::WrongParentKind)
        ));

        // RadioGroup is focusable leaf; rejects empty option list and OOB selection.
        assert!(NodeKind::RadioGroup.is_focusable());
        assert!(!NodeKind::RadioGroup.accepts_children());
        assert!(matches!(
            tree.set_radio_options(radio, &[]),
            Err(UiBackendError::Limit {
                which: "option-count"
            })
        ));
        tree.set_radio_options(radio, &["A".to_owned(), "B".to_owned()])
            .unwrap();
        assert_eq!(tree.node(radio).unwrap().selected_index, 0);
        tree.set_selected(radio, 1).unwrap();
        assert_eq!(tree.node(radio).unwrap().selected_index, 1);
        assert!(matches!(
            tree.set_selected(radio, 2),
            Err(UiBackendError::InvalidArgument {
                which: "radio-index"
            })
        ));

        // Dropdown also supports set_selected.
        tree.set_options(dd, &["PNG".to_owned(), "WebP".to_owned()])
            .unwrap();
        tree.set_selected(dd, 1).unwrap();
        assert_eq!(tree.node(dd).unwrap().selected_index, 1);

        // Spacer bounds check.
        assert!(!NodeKind::Spacer.accepts_children());
        assert!(!NodeKind::Spacer.is_focusable());
        assert!(matches!(
            tree.set_spacer_px(spacer, -1),
            Err(UiBackendError::InvalidArgument {
                which: "spacer-size"
            })
        ));
        assert!(matches!(
            tree.set_spacer_px(spacer, MAX_SPACER_PX + 1),
            Err(UiBackendError::InvalidArgument {
                which: "spacer-size"
            })
        ));
        tree.set_spacer_px(spacer, 24).unwrap();
        assert_eq!(tree.node(spacer).unwrap().spacer_px, 24);

        // Explicit theme override defaults to None and stores parsed spec.
        assert_eq!(tree.theme(), None);
        let spec = ThemeSpec::parse("cobalt-prism").unwrap();
        tree.set_theme(Some(spec));
        assert_eq!(tree.theme(), Some(spec));

        // Split container enforces width bounds and max 2 children.
        let split = tree.insert(NodeKind::Split, Some(col)).unwrap();
        assert!(matches!(
            tree.set_split_width(split, 79),
            Err(UiBackendError::InvalidArgument {
                which: "split-width"
            })
        ));
        assert!(matches!(
            tree.set_split_width(split, 641),
            Err(UiBackendError::InvalidArgument {
                which: "split-width"
            })
        ));
        tree.set_split_width(split, 184).unwrap();
        let _left = tree.insert(NodeKind::Column, Some(split)).unwrap();
        let _right = tree.insert(NodeKind::Column, Some(split)).unwrap();
        assert!(matches!(
            tree.insert(NodeKind::Column, Some(split)),
            Err(UiBackendError::Limit {
                which: "split-children"
            })
        ));

        // NavList enforces non-empty items and supports set_selected.
        let nav = tree.insert(NodeKind::NavList, Some(col)).unwrap();
        assert!(NodeKind::NavList.is_focusable());
        assert!(!NodeKind::NavList.accepts_children());
        assert!(matches!(
            tree.set_nav_items(nav, &[]),
            Err(UiBackendError::Limit {
                which: "option-count"
            })
        ));
        tree.set_nav_items(nav, &["One".to_owned(), "Two".to_owned()])
            .unwrap();
        tree.set_selected(nav, 1).unwrap();
        assert_eq!(tree.node(nav).unwrap().selected_index, 1);
    }

    #[test]
    fn six_desktop_controls_enforce_kinds_and_bounds() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let col = tree.insert(NodeKind::Column, Some(root)).unwrap();

        let table = tree.insert(NodeKind::Table, Some(col)).unwrap();
        assert!(NodeKind::Table.is_focusable());
        assert!(!NodeKind::Table.accepts_children());
        tree.set_table_columns(table, &["Name".into(), "Value".into()], 4)
            .unwrap();
        assert!(matches!(
            tree.set_table_rows(table, vec![vec!["a".into(), "b".into(), "c".into()]]),
            Err(UiBackendError::Limit {
                which: "table-cols"
            })
        ));
        tree.set_table_rows(table, vec![vec!["a".into(), "1".into()]])
            .unwrap();
        tree.set_selected(table, 0).unwrap();
        assert!(matches!(
            tree.set_selected(table, 1),
            Err(UiBackendError::InvalidArgument {
                which: "radio-index"
            })
        ));

        let tv = tree.insert(NodeKind::TreeView, Some(col)).unwrap();
        tree.set_tree_visible_rows(tv, 5).unwrap();
        tree.set_tree_items(
            tv,
            vec![
                TreeItem {
                    label: "src".into(),
                    depth: 0,
                    expanded: true,
                    has_children: true,
                },
                TreeItem {
                    label: "main.sico".into(),
                    depth: 1,
                    expanded: false,
                    has_children: false,
                },
            ],
        )
        .unwrap();
        assert!(!tree.toggle_tree_item(tv, 0).unwrap());

        let ta = tree.insert(NodeKind::TextArea, Some(col)).unwrap();
        tree.set_placeholder(ta, "notes...").unwrap();
        tree.set_textarea_rows(ta, 6).unwrap();
        tree.set_ime_composition(ta, "nihao").unwrap();
        assert_eq!(tree.node(ta).unwrap().ime_composition, "nihao");

        let menu = tree.insert(NodeKind::ContextMenu, Some(col)).unwrap();
        assert!(NodeKind::ContextMenu.is_overlay());
        tree.set_context_menu_options(menu, &["Copy".into(), "Paste".into()])
            .unwrap();
        tree.set_overlay_anchor(menu, 40, 50).unwrap();
        tree.set_overlay_open(menu, true).unwrap();
        assert!(tree.node(menu).unwrap().overlay_open);

        let modal = tree.insert(NodeKind::Modal, Some(col)).unwrap();
        assert!(NodeKind::Modal.accepts_children());
        assert!(NodeKind::Modal.is_overlay());
        tree.set_text(modal, "Confirm").unwrap();
        let _body = tree.insert(NodeKind::Text, Some(modal)).unwrap();
        tree.set_overlay_open(modal, true).unwrap();

        let toast = tree.insert(NodeKind::Toast, Some(col)).unwrap();
        assert!(NodeKind::Toast.is_overlay());
        for i in 0..MAX_TOASTS {
            tree.push_toast(toast, &format!("msg-{i}"), BadgeTone::Accent)
                .unwrap();
        }
        assert!(matches!(
            tree.push_toast(toast, "overflow", BadgeTone::Warning),
            Err(UiBackendError::Limit {
                which: "toast-count"
            })
        ));
        tree.clear_toasts(toast).unwrap();
        assert_eq!(tree.node(toast).unwrap().toasts, []);
    }
}
