//! The pure deterministic layout + point→handle hit-testing layer (STEP-0592).
//!
//! This is the missing piece of the `ui@1` `click(ui-handle)` /
//! `select(ui-selection)` contract (RFC-0052 §2, `wit/script-ui-v1/ui.wit:59-63`):
//! the window shell captures a pointer press as client **coordinates**
//! ([`crate::events::WindowEvent::Clicked`]) because the renderer had no layout
//! to map a point to a node. This module is that layout, and it is a **pure
//! function** of the UI tree plus the client size — no OS window, no renderer,
//! no environment value.
//!
//! # Determinism contract
//!
//! Every measurement comes from the frozen token table ([`crate::tokens`]).
//! In particular the layout does **not** use DirectWrite glyph metrics, which
//! are host-dependent (the glyph rasteriser of the freezing machine): text
//! advance is approximated as one `BODY_SIZE` em per UTF-16 code unit, capped
//! at the frozen `TEXT_MAX_WIDTH`. That makes the laid-out rectangles a pure
//! function of the tree + client size and byte-identical on every machine,
//! which is what lets the corpus in `tests/layout_corpus.rs` hash them across
//! processes (mirroring the frame and event corpora).
//!
//! # Single layout source of truth (the D2 unification)
//!
//! Both the offscreen Direct2D renderer (`render/win.rs`) and the runner's
//! point→handle hit-testing consume [`compute`] directly. Every container gets
//! its **true content extent** (the union of its children), and the root covers
//! the **whole client area** so a click in the window padding resolves to the
//! root while a click outside the client resolves to [`Hit::Miss`]. Sharing
//! this single pure pass guarantees that drawn rectangles and hit-tested
//! rectangles are identical across machines.

// The casts below are behaviour-neutral and bounded (client side ≤ 16 384,
// tree ≤ 4096 nodes, image dimensions well under 2^32): the values are
// exactly representable or the truncation is impossible in range, so the
// pedantic cast lints are noise here. Mirrors `render/win.rs`.
#![allow(
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::module_name_repetitions
)]

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use crate::error::UiBackendError;
use crate::tokens;
use crate::tree::{MAX_DEPTH, NodeKind, UiTree};

/// A node rectangle in 96-DPI logical pixels.
///
/// Coordinates are **client** coordinates: the origin is the client-area
/// top-left, exactly the space [`crate::events::WindowEvent::Clicked`]
/// reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl Rect {
    /// Whether the point is inside this rectangle.
    ///
    /// The rectangle is half-open: `[x, x+width) × [y, y+height)`. The right
    /// and bottom edges are exclusive, so `(width, height)` is **outside** the
    /// `(0, 0, width, height)` rectangle.
    #[must_use]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    /// The point at the geometric centre of the rectangle.
    #[must_use]
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    fn to_bits_bytes(self) -> [u8; 16] {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&self.x.to_bits().to_le_bytes());
        out[4..8].copy_from_slice(&self.y.to_bits().to_le_bytes());
        out[8..12].copy_from_slice(&self.width.to_bits().to_le_bytes());
        out[12..16].copy_from_slice(&self.height.to_bits().to_le_bytes());
        out
    }
}

/// The result of one point → node hit test.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hit {
    /// The deepest node whose rectangle contains the point.
    ///
    /// `Node(root)` is the window root: it means the point is inside the
    /// client area but not inside any child node (e.g. the window padding, or
    /// the empty part of a container). This is **not** the "attribute any
    /// click to the root" behaviour that STEP-0585 rejected — here the root is
    /// the deepest node because **no** child rectangle covers the point.
    Node(u64),
    /// The point is outside the window (or no window exists).
    Miss,
}

/// One laid-out node: its rectangle, depth, kind and parent handle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    rect: Rect,
    depth: u32,
    kind: NodeKind,
    parent: u64,
}

/// A computed layout: one rectangle per node, in client coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Node rectangles, indexed by `handle - 1` (handles are `1..=len`).
    entries: Vec<Option<Entry>>,
    root: u64,
    width: u32,
    height: u32,
}

impl Layout {
    /// The window root handle.
    #[must_use]
    pub fn root(&self) -> u64 {
        self.root
    }

    /// The client width the layout was computed for.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The client height the layout was computed for.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The number of nodes the layout covers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the layout covers no nodes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The rectangle of a node, if the handle is live.
    #[must_use]
    pub fn rect(&self, handle: u64) -> Option<Rect> {
        self.entry(handle).map(|entry| entry.rect)
    }

    /// The kind of a node, if the handle is live.
    #[must_use]
    pub fn kind(&self, handle: u64) -> Option<NodeKind> {
        self.entry(handle).map(|entry| entry.kind)
    }

    /// The depth of a node (root is 0), if the handle is live.
    #[must_use]
    pub fn depth(&self, handle: u64) -> Option<u32> {
        self.entry(handle).map(|entry| entry.depth)
    }

    /// The parent handle of a node, if the handle is live (0 for the root).
    #[must_use]
    pub fn parent(&self, handle: u64) -> Option<u64> {
        self.entry(handle).map(|entry| entry.parent)
    }

    /// Hit-tests one client point and returns the deepest node under it.
    ///
    /// A point outside the client area is always [`Hit::Miss`], even when a
    /// degenerate child rectangle (e.g. a huge image preview) extends beyond
    /// the window. A point inside the client area but not inside any child
    /// node resolves to [`Hit::Node`] with the deepest containing node — the
    /// root if the point is in the window padding.
    #[must_use]
    pub fn hit(&self, x: i32, y: i32) -> Hit {
        let px = x as f32;
        let py = y as f32;
        if px < 0.0 || py < 0.0 || px >= self.width as f32 || py >= self.height as f32 {
            return Hit::Miss;
        }
        let mut best: Option<(u32, u64)> = None;
        // Overlay precedence: open ContextMenu > open Modal > background tree.
        for (index, entry) in self.entries.iter().enumerate() {
            let Some(entry) = entry else {
                continue;
            };
            if entry.kind == NodeKind::ContextMenu
                && entry.rect.width > 0.0
                && entry.rect.contains(px, py)
            {
                return Hit::Node(index as u64 + 1);
            }
        }
        let open_modal = self
            .entries
            .iter()
            .enumerate()
            .rev()
            .find(|(_, e)| e.is_some_and(|en| en.kind == NodeKind::Modal && en.rect.width > 0.0))
            .map(|(i, _)| i as u64 + 1);
        if let Some(modal_handle) = open_modal {
            for (index, entry) in self.entries.iter().enumerate() {
                let Some(entry) = entry else {
                    continue;
                };
                let h = index as u64 + 1;
                if (h == modal_handle || self.is_descendant_of(h, modal_handle))
                    && entry.rect.contains(px, py)
                    && self.within_scroll_ancestors(h, px, py)
                    && best.is_none_or(|(best_depth, _)| entry.depth > best_depth)
                {
                    best = Some((entry.depth, h));
                }
            }
            // Background clicks are blocked while a Modal is open.
            return best.map_or(Hit::Node(modal_handle), |(_, handle)| Hit::Node(handle));
        }
        for (index, entry) in self.entries.iter().enumerate() {
            let Some(entry) = entry else {
                continue;
            };
            if entry.kind.is_overlay() && entry.rect.width <= 0.0 {
                continue;
            }
            if entry.rect.contains(px, py)
                && self.within_scroll_ancestors(index as u64 + 1, px, py)
                && best.is_none_or(|(best_depth, _)| entry.depth > best_depth)
            {
                best = Some((entry.depth, index as u64 + 1));
            }
        }
        best.map_or(Hit::Miss, |(_, handle)| Hit::Node(handle))
    }

    fn is_descendant_of(&self, handle: u64, ancestor_handle: u64) -> bool {
        let mut current = self.entry(handle).map_or(0, |entry| entry.parent);
        let mut remaining = self.entries.len();
        while current != 0 && remaining > 0 {
            if current == ancestor_handle {
                return true;
            }
            let Some(entry) = self.entry(current) else {
                break;
            };
            current = entry.parent;
            remaining -= 1;
        }
        false
    }

    fn within_scroll_ancestors(&self, handle: u64, px: f32, py: f32) -> bool {
        let mut current = self.entry(handle).map_or(0, |entry| entry.parent);
        let mut remaining = self.entries.len();
        while current != 0 && remaining > 0 {
            let Some(ancestor) = self.entry(current) else {
                break;
            };
            if ancestor.kind == NodeKind::Scroll && !ancestor.rect.contains(px, py) {
                return false;
            }
            current = ancestor.parent;
            remaining -= 1;
        }
        true
    }

    /// The canonical SHA-256 digest of the laid-out rectangles.
    ///
    /// The serialization is a fixed, versioned wire form (the client size, the
    /// node count, then per node in handle order the handle, the kind
    /// discriminant, the four rectangle `f32` bit patterns and the depth). It
    /// is the identity of a layout: the same tree + client size always hashes
    /// to the same value on every process.
    #[must_use]
    pub fn digest(&self) -> String {
        let mut out = Vec::new();
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        let mut count = 0u32;
        for entry in &self.entries {
            if entry.is_some() {
                count += 1;
            }
        }
        out.extend_from_slice(&count.to_le_bytes());
        for (index, entry) in self.entries.iter().enumerate() {
            let Some(entry) = entry else {
                continue;
            };
            out.extend_from_slice(&((index as u64 + 1).to_le_bytes()));
            out.push(kind_tag(entry.kind));
            out.extend_from_slice(&entry.rect.to_bits_bytes());
            out.extend_from_slice(&entry.depth.to_le_bytes());
        }
        sha256_hex(&out)
    }

    /// The canonical SHA-256 digest of the hit results for a fixed point list.
    ///
    /// The serialization carries the client size, the point count, then per
    /// point the `i32` coordinates and the hit result (a tag byte plus the
    /// handle). It is the identity of the hit behaviour for those points.
    #[must_use]
    pub fn hit_digest(&self, points: &[(i32, i32)]) -> String {
        let mut out = Vec::new();
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&(points.len() as u32).to_le_bytes());
        for (x, y) in points {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
            match self.hit(*x, *y) {
                Hit::Miss => out.push(0),
                Hit::Node(handle) => {
                    out.push(1);
                    out.extend_from_slice(&handle.to_le_bytes());
                }
            }
        }
        sha256_hex(&out)
    }

    fn entry(&self, handle: u64) -> Option<Entry> {
        if handle == 0 {
            return None;
        }
        let index = usize::try_from(handle - 1).ok()?;
        self.entries.get(index).copied().flatten()
    }
}

/// Computes the layout of a tree at a client size.
///
/// The layout is a pure function of `tree` + `width` + `height`. It is
/// bounded by the tree's declared node-count and depth budgets (the tree
/// enforces them on insert); a malformed tree, an unknown handle or a
/// depth overrun is a typed refusal, never a panic or a truncated result.
///
/// # Errors
///
/// Returns [`UiBackendError::NoWindow`] when the tree has no window root,
/// [`UiBackendError::InvalidArgument`] when `width` or `height` is `0`, and
/// the tree's typed refusals ([`UiBackendError::UnknownHandle`],
/// [`UiBackendError::Limit`]) for a malformed or over-deep tree.
#[allow(clippy::too_many_lines)]
pub fn compute(tree: &UiTree, width: u32, height: u32) -> Result<Layout, UiBackendError> {
    let root = tree.root().ok_or(UiBackendError::NoWindow)?;
    if width == 0 || height == 0 {
        return Err(UiBackendError::InvalidArgument {
            which: "client-size",
        });
    }
    let mut entries = vec![None; tree.len()];
    let w = width as f32;
    let h = height as f32;

    // The window root covers the whole client area.
    set_entry(
        &mut entries,
        root,
        Entry {
            rect: Rect {
                x: 0.0,
                y: 0.0,
                width: w,
                height: h,
            },
            depth: 0,
            kind: NodeKind::Root,
            parent: 0,
        },
    )?;

    let root_node = tree.node(root).ok_or(UiBackendError::UnknownHandle)?;
    let padding = tokens::geometry::WINDOW_PADDING;
    let content_x = padding;
    let content_y = padding;
    let content_width = (w - padding * 2.0).max(0.0);
    let mut cursor = content_y;
    for child in &root_node.children {
        if tree.node(*child).is_some_and(|n| n.kind.is_overlay()) {
            place(tree, *child, 0.0, 0.0, w, false, 1, &mut entries)?;
            continue;
        }
        let (_, child_height) = place(
            tree,
            *child,
            content_x,
            cursor,
            content_width,
            true,
            1,
            &mut entries,
        )?;
        cursor += child_height + tokens::geometry::SPACING;
    }

    // Second pass: lay out floating overlay nodes (Modal / ContextMenu / Toast)
    // in deterministic client coordinates without affecting normal flow.
    for (handle, node) in tree.iter() {
        match node.kind {
            NodeKind::ContextMenu => {
                if node.overlay_open && !node.options.is_empty() {
                    let item_w = node
                        .options
                        .iter()
                        .map(|o| text_advance(o) + 32.0)
                        .fold(160.0_f32, f32::max)
                        .min((w - 16.0).max(80.0));
                    let item_h = node.options.len() as f32 * CONTEXT_MENU_ITEM_HEIGHT + 8.0;
                    let mx = (node.overlay_anchor.0 as f32).clamp(8.0, (w - item_w - 8.0).max(8.0));
                    let my = (node.overlay_anchor.1 as f32).clamp(8.0, (h - item_h - 8.0).max(8.0));
                    set_entry(
                        &mut entries,
                        handle,
                        Entry {
                            rect: Rect {
                                x: mx,
                                y: my,
                                width: item_w,
                                height: item_h,
                            },
                            depth: 1,
                            kind: NodeKind::ContextMenu,
                            parent: node.parent.unwrap_or(0),
                        },
                    )?;
                }
            }
            NodeKind::Modal => {
                if node.overlay_open {
                    let modal_w = (w - 64.0).clamp(240.0_f32.min(w), 520.0);
                    let inner_w = (modal_w - 40.0).max(80.0);
                    let mut body_h = 0.0_f32;
                    let placeholder_y = 64.0_f32;
                    let mut child_cursor = placeholder_y;
                    for child in &node.children {
                        let (_, ch) = place(
                            tree,
                            *child,
                            0.0,
                            child_cursor,
                            inner_w,
                            true,
                            2,
                            &mut entries,
                        )?;
                        child_cursor += ch + tokens::geometry::SPACING;
                        body_h = child_cursor - placeholder_y - tokens::geometry::SPACING;
                    }
                    body_h = body_h.max(24.0);
                    let modal_h = (MODAL_HEADER_HEIGHT + body_h + 36.0).min((h - 40.0).max(120.0));
                    let modal_x = ((w - modal_w) / 2.0).max(8.0);
                    let modal_y = ((h - modal_h) / 2.0).max(8.0);
                    let mut real_cursor = modal_y + MODAL_HEADER_HEIGHT + 16.0;
                    for child in &node.children {
                        let (_, ch) = place(
                            tree,
                            *child,
                            modal_x + 20.0,
                            real_cursor,
                            inner_w,
                            true,
                            2,
                            &mut entries,
                        )?;
                        real_cursor += ch + tokens::geometry::SPACING;
                    }
                    set_entry(
                        &mut entries,
                        handle,
                        Entry {
                            rect: Rect {
                                x: modal_x,
                                y: modal_y,
                                width: modal_w,
                                height: modal_h,
                            },
                            depth: 1,
                            kind: NodeKind::Modal,
                            parent: node.parent.unwrap_or(0),
                        },
                    )?;
                }
            }
            NodeKind::Toast if !node.toasts.is_empty() => {
                let toast_w = (w - 32.0).clamp(160.0_f32.min(w), 320.0);
                let total_h = node.toasts.len() as f32 * TOAST_HEIGHT
                    + node.toasts.len().saturating_sub(1) as f32 * TOAST_GAP;
                set_entry(
                    &mut entries,
                    handle,
                    Entry {
                        rect: Rect {
                            x: (w - toast_w - 16.0).max(8.0),
                            y: 16.0,
                            width: toast_w,
                            height: total_h,
                        },
                        depth: 1,
                        kind: NodeKind::Toast,
                        parent: node.parent.unwrap_or(0),
                    },
                )?;
            }
            _ => {}
        }
    }

    Ok(Layout {
        entries,
        root,
        width,
        height,
    })
}

/// Places one node and its subtree, returning the node's content extent.
///
/// `stretch_width` is set for the children of a vertical container (root or
/// column): text and progress nodes take the full available width while
/// controls keep their intrinsic width. Children of a horizontal container
/// never stretch.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn place(
    tree: &UiTree,
    handle: u64,
    x: f32,
    y: f32,
    available_width: f32,
    stretch_width: bool,
    depth: u32,
    entries: &mut Vec<Option<Entry>>,
) -> Result<(f32, f32), UiBackendError> {
    if depth as usize > MAX_DEPTH {
        return Err(UiBackendError::Limit {
            which: "tree-depth",
        });
    }
    let node = tree.node(handle).ok_or(UiBackendError::UnknownHandle)?;
    let in_horizontal = node
        .parent
        .and_then(|p| tree.node(p))
        .is_some_and(|p| matches!(p.kind, NodeKind::Row | NodeKind::Split));
    let (natural_width, natural_height) = if node.kind == NodeKind::Spacer {
        let extent = node.spacer_px as f32;
        if in_horizontal {
            (extent, 0.0)
        } else {
            (0.0, extent)
        }
    } else if node.kind == NodeKind::Divider && in_horizontal {
        (
            tokens::geometry::BORDER_WIDTH,
            tokens::geometry::CONTROL_HEIGHT,
        )
    } else {
        natural_size(node)
    };
    let stretches = stretch_width
        && (matches!(
            node.kind,
            NodeKind::Text
                | NodeKind::Progress
                | NodeKind::Slider
                | NodeKind::TextInput
                | NodeKind::NavList
                | NodeKind::Table
                | NodeKind::TreeView
                | NodeKind::TextArea
        ) || (node.kind == NodeKind::Divider && !in_horizontal));
    let own_width = if stretches {
        available_width
    } else {
        natural_width
    };
    let own_height = natural_height;

    let (extent_width, extent_height) = match node.kind {
        NodeKind::Root | NodeKind::Column => {
            // A nested Root is impossible (insert rejects it); both are
            // vertical: children stacked from y, all at x.
            let mut extent_width: f32 = 0.0;
            let mut cursor: f32 = y;
            let mut last_bottom: f32 = y;
            for child in &node.children {
                if tree.node(*child).is_some_and(|n| n.kind.is_overlay()) {
                    place(tree, *child, 0.0, 0.0, 0.0, false, depth + 1, entries)?;
                    continue;
                }
                let (child_width, child_height) = place(
                    tree,
                    *child,
                    x,
                    cursor,
                    available_width,
                    true,
                    depth + 1,
                    entries,
                )?;
                cursor += child_height + tokens::geometry::SPACING;
                extent_width = extent_width.max(child_width);
                last_bottom = cursor - tokens::geometry::SPACING;
            }
            (extent_width, last_bottom - y)
        }
        NodeKind::Row => {
            // Horizontal: children side by side, all at y.
            let mut extent_height: f32 = 0.0;
            let mut cursor: f32 = x;
            let mut last_right: f32 = x;
            for child in &node.children {
                if tree.node(*child).is_some_and(|n| n.kind.is_overlay()) {
                    place(tree, *child, 0.0, 0.0, 0.0, false, depth + 1, entries)?;
                    continue;
                }
                let (child_width, child_height) = place(
                    tree,
                    *child,
                    cursor,
                    y,
                    available_width,
                    false,
                    depth + 1,
                    entries,
                )?;
                cursor += child_width + tokens::geometry::SPACING;
                extent_height = extent_height.max(child_height);
                last_right = cursor - tokens::geometry::SPACING;
            }
            (last_right - x, extent_height)
        }
        NodeKind::Card => {
            // Visual grouping surface: stacks children vertically inside
            // `SPACE_4` padding on all four sides (DESIGN.md / RFC-0065 §S4).
            let pad = tokens::geometry::SPACE_4;
            let inner_width = (available_width - pad * 2.0).max(0.0);
            let mut extent_width: f32 = 0.0;
            let mut cursor: f32 = y + pad;
            let mut last_bottom: f32 = y + pad;
            for child in &node.children {
                if tree.node(*child).is_some_and(|n| n.kind.is_overlay()) {
                    place(tree, *child, 0.0, 0.0, 0.0, false, depth + 1, entries)?;
                    continue;
                }
                let (child_width, child_height) = place(
                    tree,
                    *child,
                    x + pad,
                    cursor,
                    inner_width,
                    true,
                    depth + 1,
                    entries,
                )?;
                cursor += child_height + tokens::geometry::SPACING;
                extent_width = extent_width.max(child_width);
                last_bottom = cursor - tokens::geometry::SPACING;
            }
            let card_width = if stretch_width {
                available_width.max(extent_width + pad * 2.0)
            } else {
                extent_width + pad * 2.0
            };
            (card_width, (last_bottom - y) + pad)
        }
        NodeKind::Scroll => {
            // Bounded viewport: places children inside the declared box shifted
            // by `scroll_offset`.
            let (vw, vh) = node
                .scroll_viewport
                .map_or((available_width, 0.0), |(w, h)| (w as f32, h as f32));
            let offset_x = node.scroll_offset.0 as f32;
            let offset_y = node.scroll_offset.1 as f32;
            let mut cursor = y - offset_y;
            for child in &node.children {
                let (_, child_height) = place(
                    tree,
                    *child,
                    x - offset_x,
                    cursor,
                    vw,
                    true,
                    depth + 1,
                    entries,
                )?;
                cursor += child_height + tokens::geometry::SPACING;
            }
            (vw, vh)
        }
        NodeKind::Tabs => {
            // Header strip followed by the active page child only.
            let tab_bar_h = tokens::geometry::CONTROL_HEIGHT;
            let mut page_h: f32 = 0.0;
            let mut extent_w = available_width;
            if let Some(&active) = node.children.get(node.active_tab) {
                let (cw, ch) = place(
                    tree,
                    active,
                    x,
                    y + tab_bar_h + tokens::geometry::SPACE_2,
                    available_width,
                    true,
                    depth + 1,
                    entries,
                )?;
                extent_w = extent_w.max(cw);
                page_h = ch + tokens::geometry::SPACE_2;
            }
            (extent_w, tab_bar_h + page_h)
        }
        NodeKind::Split => {
            // Two-pane split: child 0 uses `split_left_px`, child 1 fills the remainder.
            let left_w = (node.split_left_px as f32).min(available_width.max(0.0));
            let gap = tokens::geometry::SPACE_4;
            let right_w = (available_width - left_w - gap).max(0.0);
            let mut extent_h: f32 = 0.0;
            if let Some(&first) = node.children.first() {
                let (_, ch) = place(tree, first, x, y, left_w, true, depth + 1, entries)?;
                extent_h = extent_h.max(ch);
            }
            if let Some(&second) = node.children.get(1) {
                let (_, ch) = place(
                    tree,
                    second,
                    x + left_w + gap,
                    y,
                    right_w,
                    true,
                    depth + 1,
                    entries,
                )?;
                extent_h = extent_h.max(ch);
            }
            (available_width, extent_h)
        }
        NodeKind::Text
        | NodeKind::Button
        | NodeKind::Dropdown
        | NodeKind::ImagePreview
        | NodeKind::Progress
        | NodeKind::Divider
        | NodeKind::Checkbox
        | NodeKind::Toggle
        | NodeKind::Slider
        | NodeKind::TextInput
        | NodeKind::Badge
        | NodeKind::RadioGroup
        | NodeKind::Spacer
        | NodeKind::NavList
        | NodeKind::Table
        | NodeKind::TreeView
        | NodeKind::TextArea => (own_width, own_height),
        NodeKind::ContextMenu | NodeKind::Modal | NodeKind::Toast => (0.0, 0.0),
    };

    set_entry(
        entries,
        handle,
        Entry {
            rect: Rect {
                x,
                y,
                width: extent_width,
                height: extent_height,
            },
            depth,
            kind: node.kind,
            parent: node.parent.unwrap_or(0),
        },
    )?;
    Ok((extent_width, extent_height))
}

/// The intrinsic size of a node before it is placed.
///
/// Every measurement is a frozen token; no environment value (DPI, system
/// font metrics, time) is consulted, so the size is cross-machine identical.
fn natural_size(node: &crate::tree::UiNode) -> (f32, f32) {
    match node.kind {
        NodeKind::Root
        | NodeKind::Column
        | NodeKind::Row
        | NodeKind::Card
        | NodeKind::Tabs
        | NodeKind::Split
        | NodeKind::ContextMenu
        | NodeKind::Modal
        | NodeKind::Toast => (0.0, 0.0),
        NodeKind::NavList => {
            let count = node.options.len() as f32;
            let h = if node.options.is_empty() {
                0.0
            } else {
                count * NAV_ITEM_HEIGHT + (count - 1.0).max(0.0) * NAV_ITEM_GAP
            };
            (160.0, h)
        }
        NodeKind::Scroll => node
            .scroll_viewport
            .map_or((0.0, 0.0), |(w, h)| (w as f32, h as f32)),
        NodeKind::Checkbox | NodeKind::Toggle => (
            tokens::geometry::CONTROL_HEIGHT + text_advance(&node.text),
            tokens::geometry::CONTROL_HEIGHT,
        ),
        NodeKind::Slider | NodeKind::TextInput => (
            tokens::geometry::MIN_BUTTON_WIDTH * 2.0,
            tokens::geometry::CONTROL_HEIGHT,
        ),
        NodeKind::Text => (
            text_advance_for_role(&node.text, node.text_role),
            node.text_role.line_height(),
        ),
        NodeKind::Badge => (
            (badge_text_advance(&node.text) + 20.0).max(40.0),
            BADGE_HEIGHT,
        ),
        NodeKind::RadioGroup => {
            let rects = radio_option_rects(
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 0.0,
                    height: tokens::geometry::CONTROL_HEIGHT,
                },
                &node.options,
            );
            let total_w = rects.last().map_or(0.0, |r| r.x + r.width);
            (total_w, tokens::geometry::CONTROL_HEIGHT)
        }
        NodeKind::Spacer => (0.0, node.spacer_px as f32),
        NodeKind::Button => (
            (text_advance(&node.text) + tokens::geometry::CONTROL_PADDING_H * 2.0)
                .max(tokens::geometry::MIN_BUTTON_WIDTH),
            tokens::geometry::CONTROL_HEIGHT,
        ),
        NodeKind::Dropdown => (
            (text_advance(&node.text)
                + tokens::geometry::DROPDOWN_CHEVRON_WIDTH
                + tokens::geometry::CONTROL_PADDING_H * 2.0)
                .max(tokens::geometry::MIN_BUTTON_WIDTH),
            tokens::geometry::CONTROL_HEIGHT,
        ),
        NodeKind::ImagePreview => {
            // The box is the declared `image-preview(w, h)` size, never the
            // payload size: a preview keeps its box when decoding fails or the
            // payload dimensions differ (STEP-0717).
            node.image_box
                .map_or((0.0, 0.0), |(width, height)| (width as f32, height as f32))
        }
        NodeKind::Progress => (0.0, tokens::geometry::PROGRESS_HEIGHT),
        NodeKind::Divider => (0.0, tokens::geometry::BORDER_WIDTH),
        NodeKind::Table => (
            360.0,
            TABLE_HEADER_HEIGHT + node.visible_rows as f32 * TABLE_ROW_HEIGHT,
        ),
        NodeKind::TreeView => (240.0, node.visible_rows as f32 * TREE_ROW_HEIGHT),
        NodeKind::TextArea => (
            280.0,
            node.textarea_rows as f32 * TEXTAREA_LINE_HEIGHT
                + tokens::geometry::CONTROL_PADDING_V * 2.0,
        ),
    }
}

/// Header height of a `Table` widget in 96-DPI logical pixels.
pub const TABLE_HEADER_HEIGHT: f32 = 30.0;
/// Data row height of a `Table` widget in 96-DPI logical pixels.
pub const TABLE_ROW_HEIGHT: f32 = 28.0;
/// Row height of a `TreeView` widget in 96-DPI logical pixels.
pub const TREE_ROW_HEIGHT: f32 = 28.0;
/// Per-level indentation of a `TreeView` widget in 96-DPI logical pixels.
pub const TREE_INDENT_PX: f32 = 16.0;
/// Line height inside a `TextArea` widget in 96-DPI logical pixels.
pub const TEXTAREA_LINE_HEIGHT: f32 = 20.0;
/// Item height inside a floating `ContextMenu` overlay.
pub const CONTEXT_MENU_ITEM_HEIGHT: f32 = 28.0;
/// Header height of a centered `Modal` overlay.
pub const MODAL_HEADER_HEIGHT: f32 = 40.0;
/// Height of one notification card inside a `Toast` overlay.
pub const TOAST_HEIGHT: f32 = 42.0;
/// Vertical gap between stacked `Toast` cards.
pub const TOAST_GAP: f32 = 8.0;

/// Returns the visible item indices of a `TreeView`, skipping descendants of
/// collapsed branch nodes.
#[must_use]
pub fn visible_tree_indices(items: &[crate::tree::TreeItem]) -> Vec<usize> {
    let mut visible = Vec::with_capacity(items.len());
    let mut collapsed_depth: Option<u16> = None;
    for (index, item) in items.iter().enumerate() {
        if let Some(depth) = collapsed_depth {
            if item.depth > depth {
                continue;
            }
            collapsed_depth = None;
        }
        visible.push(index);
        if item.has_children && !item.expanded {
            collapsed_depth = Some(item.depth);
        }
    }
    visible
}

/// Resolves a client `y` coordinate inside a `Table` rect to a row index.
#[must_use]
pub fn table_row_at(
    rect: Rect,
    visible_rows: u32,
    scroll_row: usize,
    total_rows: usize,
    y: f32,
) -> Option<usize> {
    let body_top = rect.y + TABLE_HEADER_HEIGHT;
    if y < body_top || y >= rect.y + rect.height {
        return None;
    }
    let rel = ((y - body_top) / TABLE_ROW_HEIGHT).floor() as usize;
    if rel >= visible_rows as usize {
        return None;
    }
    let idx = scroll_row.saturating_add(rel);
    (idx < total_rows).then_some(idx)
}

/// Resolves a client `y` coordinate inside a `TreeView` rect to the underlying
/// item index (accounting for collapsed ancestors and `scroll_row`).
#[must_use]
pub fn tree_row_at(
    rect: Rect,
    items: &[crate::tree::TreeItem],
    visible_rows: u32,
    scroll_row: usize,
    y: f32,
) -> Option<usize> {
    if y < rect.y || y >= rect.y + rect.height {
        return None;
    }
    let rel = ((y - rect.y) / TREE_ROW_HEIGHT).floor() as usize;
    if rel >= visible_rows as usize {
        return None;
    }
    let visible = visible_tree_indices(items);
    visible.get(scroll_row.saturating_add(rel)).copied()
}

/// Resolves a client point inside an open `ContextMenu` rect to an option index.
#[must_use]
pub fn context_menu_item_at(rect: Rect, option_count: usize, y: f32) -> Option<usize> {
    if y < rect.y + 4.0 || y >= rect.y + rect.height - 4.0 {
        return None;
    }
    let idx = ((y - (rect.y + 4.0)) / CONTEXT_MENU_ITEM_HEIGHT).floor() as usize;
    (idx < option_count).then_some(idx)
}

/// Close button (`×`) hit rectangle in the top-right corner of a `Modal`.
#[must_use]
pub fn modal_close_rect(modal_rect: Rect) -> Rect {
    Rect {
        x: modal_rect.x + modal_rect.width - 36.0,
        y: modal_rect.y + 6.0,
        width: 28.0,
        height: 28.0,
    }
}

/// Individual notification card rects for a `Toast` overlay.
#[must_use]
pub fn toast_item_rects(toast_rect: Rect, count: usize) -> Vec<Rect> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(Rect {
            x: toast_rect.x,
            y: toast_rect.y + i as f32 * (TOAST_HEIGHT + TOAST_GAP),
            width: toast_rect.width,
            height: TOAST_HEIGHT,
        });
    }
    out
}

/// Height of a `Badge` status pill in 96-DPI logical pixels.
pub const BADGE_HEIGHT: f32 = 24.0;
/// Diameter of one `RadioGroup` indicator circle in 96-DPI logical pixels.
pub const RADIO_CIRCLE_SIZE: f32 = 16.0;
/// Horizontal gap between adjacent options in a `RadioGroup`.
pub const RADIO_OPTION_GAP: f32 = tokens::geometry::SPACE_4;
/// Height of one row in a vertical `NavList` sidebar menu.
pub const NAV_ITEM_HEIGHT: f32 = 34.0;
/// Vertical gap between consecutive rows in a `NavList`.
pub const NAV_ITEM_GAP: f32 = 4.0;

/// Computes the deterministic per-item hit/draw rectangles for a vertical
/// `NavList`, shared between `render/win.rs` and `runner` hit-testing.
#[must_use]
pub fn nav_item_rects(list_rect: Rect, options: &[String]) -> Vec<Rect> {
    let mut out = Vec::with_capacity(options.len());
    let mut cursor_y = list_rect.y;
    for _ in options {
        out.push(Rect {
            x: list_rect.x,
            y: cursor_y,
            width: list_rect.width,
            height: NAV_ITEM_HEIGHT,
        });
        cursor_y += NAV_ITEM_HEIGHT + NAV_ITEM_GAP;
    }
    out
}

/// Computes the deterministic per-option hit/draw rectangles for a horizontal
/// `RadioGroup`, shared between `render/win.rs` and `runner` hit-testing.
#[must_use]
pub fn radio_option_rects(group_rect: Rect, options: &[String]) -> Vec<Rect> {
    let mut out = Vec::with_capacity(options.len());
    let mut cursor_x = group_rect.x;
    for label in options {
        let label_w = if label.is_empty() {
            0.0
        } else {
            6.0 + text_advance(label)
        };
        let item_w = RADIO_CIRCLE_SIZE + label_w + 4.0;
        out.push(Rect {
            x: cursor_x,
            y: group_rect.y,
            width: item_w,
            height: group_rect.height,
        });
        cursor_x += item_w + RADIO_OPTION_GAP;
    }
    out
}

fn badge_text_advance(text: &str) -> f32 {
    let units = text.encode_utf16().count() as f32;
    (units * tokens::typography::CAPTION_SIZE).min(tokens::geometry::TEXT_MAX_WIDTH)
}

fn text_advance_for_role(text: &str, role: tokens::TextRole) -> f32 {
    let units = text.encode_utf16().count() as f32;
    (units * role.size()).min(tokens::geometry::TEXT_MAX_WIDTH)
}

/// The deterministic text advance in logical pixels.
///
/// One body-size em per UTF-16 code unit, capped at the frozen maximum
/// rendered width. This is a **token-derived proxy**, not a font measurement:
/// DirectWrite glyph metrics are host-dependent, so the layout substitutes a
/// pure, environment-free estimate that is byte-identical on every machine.
fn text_advance(text: &str) -> f32 {
    text_advance_for_role(text, tokens::TextRole::Body)
}

fn set_entry(
    entries: &mut [Option<Entry>],
    handle: u64,
    entry: Entry,
) -> Result<(), UiBackendError> {
    if handle == 0 {
        return Err(UiBackendError::UnknownHandle);
    }
    let index = usize::try_from(handle - 1).map_err(|_| UiBackendError::UnknownHandle)?;
    let slot = entries
        .get_mut(index)
        .ok_or(UiBackendError::UnknownHandle)?;
    *slot = Some(entry);
    Ok(())
}

/// The stable wire discriminant of a node kind (declaration order).
fn kind_tag(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::Root => 0,
        NodeKind::Column => 1,
        NodeKind::Row => 2,
        NodeKind::Text => 3,
        NodeKind::Button => 4,
        NodeKind::Dropdown => 5,
        NodeKind::ImagePreview => 6,
        NodeKind::Progress => 7,
        NodeKind::Card => 8,
        NodeKind::Divider => 9,
        NodeKind::Checkbox => 10,
        NodeKind::Toggle => 11,
        NodeKind::Slider => 12,
        NodeKind::TextInput => 13,
        NodeKind::Scroll => 14,
        NodeKind::Tabs => 15,
        NodeKind::Badge => 16,
        NodeKind::RadioGroup => 17,
        NodeKind::Spacer => 18,
        NodeKind::Split => 19,
        NodeKind::NavList => 20,
        NodeKind::Table => 21,
        NodeKind::TreeView => 22,
        NodeKind::TextArea => 23,
        NodeKind::ContextMenu => 24,
        NodeKind::Modal => 25,
        NodeKind::Toast => 26,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The frozen layout + hit corpus scenes and their probe points.
///
/// This is the single source of truth shared by `examples/layout_digest.rs`
/// (the regeneration tool) and `tests/layout_corpus.rs` (the frozen
/// assertions), so the two can never drift: the same scenes and the same
/// probe construction feed both.
#[doc(hidden)]
pub mod corpus {
    use super::{Layout, Rect};
    use crate::tree::{NodeKind, UiTree};

    /// One corpus scene: a named tree plus its client size.
    pub struct Scene {
        /// The scene name (the corpus key).
        pub name: &'static str,
        /// Client width in 96-DPI logical pixels.
        pub width: u32,
        /// Client height in 96-DPI logical pixels.
        pub height: u32,
        /// The built tree.
        pub tree: UiTree,
    }

    /// The four corpus scenes, in corpus order.
    ///
    /// The shapes mirror the frozen frame corpus scenes (`tests/frame_corpus.rs`)
    /// so the layout corpus and the frame corpus stay aligned.
    #[must_use]
    pub fn scenes() -> Vec<Scene> {
        vec![empty(), text(), controls(), row()]
    }

    fn empty() -> Scene {
        let mut tree = UiTree::new();
        tree.insert(NodeKind::Root, None).expect("root");
        Scene {
            name: "empty",
            width: 200,
            height: 120,
            tree,
        }
    }

    fn text() -> Scene {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).expect("root");
        let column = tree.insert(NodeKind::Column, Some(root)).expect("column");
        tree.insert(NodeKind::Text, Some(column))
            .and_then(|handle| tree.set_text(handle, "Sico"))
            .expect("text");
        tree.insert(NodeKind::Text, Some(column))
            .and_then(|handle| tree.set_text(handle, "Fluent-subset renderer"))
            .expect("text");
        Scene {
            name: "text",
            width: 320,
            height: 160,
            tree,
        }
    }

    fn controls() -> Scene {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).expect("root");
        let column = tree.insert(NodeKind::Column, Some(root)).expect("column");
        tree.insert(NodeKind::Text, Some(column))
            .and_then(|handle| tree.set_text(handle, "Convert"))
            .expect("text");
        tree.insert(NodeKind::Button, Some(column))
            .and_then(|handle| tree.set_text(handle, "Start"))
            .expect("button");
        tree.insert(NodeKind::Dropdown, Some(column))
            .and_then(|handle| tree.set_options(handle, &["PNG".to_owned(), "JPEG".to_owned()]))
            .expect("dropdown");
        tree.insert(NodeKind::Progress, Some(column))
            .and_then(|handle| tree.set_progress(handle, 3, 8))
            .expect("progress");
        tree.insert(NodeKind::ImagePreview, Some(column))
            .and_then(|handle| tree.set_image_box(handle, 32, 24))
            .expect("image");
        Scene {
            name: "controls",
            width: 360,
            height: 280,
            tree,
        }
    }

    fn row() -> Scene {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).expect("root");
        let row = tree.insert(NodeKind::Row, Some(root)).expect("row");
        tree.insert(NodeKind::Button, Some(row))
            .and_then(|handle| tree.set_text(handle, "OK"))
            .expect("button");
        tree.insert(NodeKind::Button, Some(row))
            .and_then(|handle| tree.set_text(handle, "Cancel"))
            .expect("button");
        Scene {
            name: "row",
            width: 320,
            height: 120,
            tree,
        }
    }

    /// The probe points for a scene layout.
    ///
    /// The list is deterministic (handle order) and covers the corner cases:
    /// the four window corners (in and out), every node's centre, and the
    /// spacing gap between consecutive siblings of every container (which must
    /// resolve to the container, not to a child).
    #[must_use]
    pub fn probes(layout: &Layout) -> Vec<(i32, i32)> {
        let mut points = vec![
            (-1, -1),
            (0, 0),
            (layout.width() as i32 - 1, layout.height() as i32 - 1),
            (layout.width() as i32, layout.height() as i32),
        ];
        for handle in 1..=layout.len() as u64 {
            let Some(rect) = layout.rect(handle) else {
                continue;
            };
            let (cx, cy) = rect.center();
            points.push((cx as i32, cy as i32));
        }
        for handle in 1..=layout.len() as u64 {
            let Some(kind) = layout.kind(handle) else {
                continue;
            };
            if !matches!(
                kind,
                NodeKind::Root
                    | NodeKind::Column
                    | NodeKind::Row
                    | NodeKind::Card
                    | NodeKind::Scroll
                    | NodeKind::Tabs
                    | NodeKind::Split
            ) {
                continue;
            }
            let children: Vec<u64> = (1..=layout.len() as u64)
                .filter(|child| layout.parent(*child) == Some(handle))
                .collect();
            for pair in children.windows(2) {
                let Some(a) = layout.rect(pair[0]) else {
                    continue;
                };
                let Some(b) = layout.rect(pair[1]) else {
                    continue;
                };
                if kind == NodeKind::Row {
                    let x = (a.x + a.width + b.x) / 2.0;
                    let y = a.y + a.height / 2.0;
                    points.push((x as i32, y as i32));
                } else {
                    let x = a.x + a.width / 2.0;
                    let y = (a.y + a.height + b.y) / 2.0;
                    points.push((x as i32, y as i32));
                }
            }
        }
        points
    }

    /// The centre of a node as an integer probe point.
    #[must_use]
    pub fn center_of(rect: Rect) -> (i32, i32) {
        let (x, y) = rect.center();
        (x as i32, y as i32)
    }
}

#[cfg(test)]
mod tests {
    // The f32 assertions compare exact integer-valued logical pixels (56.0 =
    // 4 × 14.0, 4096.0 = TEXT_MAX_WIDTH, integral sums), so the strict float
    // comparison is exact and behaviour-neutral.
    #![allow(clippy::float_cmp)]

    use super::*;
    use crate::tree::{NodeKind, UiTree};

    fn small_tree() -> (UiTree, u64, u64, u64, u64, u64) {
        // window(320x160) > column > text "Sico", button "OK", image 32x24
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let text = tree.insert(NodeKind::Text, Some(column)).unwrap();
        tree.set_text(text, "Sico").unwrap();
        let button = tree.insert(NodeKind::Button, Some(column)).unwrap();
        tree.set_text(button, "OK").unwrap();
        let image = tree.insert(NodeKind::ImagePreview, Some(column)).unwrap();
        tree.set_image_box(image, 32, 24).unwrap();
        (tree, root, column, text, button, image)
    }

    #[test]
    fn the_same_tree_lays_out_the_same_way_twice() {
        let (tree, ..) = small_tree();
        let first = compute(&tree, 320, 160).unwrap();
        let second = compute(&tree, 320, 160).unwrap();
        assert_eq!(first.digest(), second.digest());
    }

    #[test]
    fn the_root_covers_the_whole_client_area() {
        let (tree, root, ..) = small_tree();
        let layout = compute(&tree, 320, 160).unwrap();
        let rect = layout.rect(root).unwrap();
        assert_eq!(rect.x, 0.0);
        assert_eq!(rect.y, 0.0);
        assert_eq!(rect.width, 320.0);
        assert_eq!(rect.height, 160.0);
    }

    #[test]
    fn the_window_padding_resolves_to_the_root() {
        let (tree, root, ..) = small_tree();
        let layout = compute(&tree, 320, 160).unwrap();
        // (8, 8) is inside the 16px window padding, in no child.
        assert_eq!(layout.hit(8, 8), Hit::Node(root));
    }

    #[test]
    fn a_point_on_a_leaf_resolves_to_the_leaf() {
        let (tree, _, _, _, button, _) = small_tree();
        let layout = compute(&tree, 320, 160).unwrap();
        let rect = layout.rect(button).unwrap();
        let (x, y) = rect.center();
        assert_eq!(layout.hit(x as i32, y as i32), Hit::Node(button));
    }

    #[test]
    fn a_point_outside_the_window_is_an_explicit_miss() {
        let (tree, ..) = small_tree();
        let layout = compute(&tree, 320, 160).unwrap();
        assert_eq!(layout.hit(-1, -1), Hit::Miss);
        assert_eq!(
            layout.hit(320, 160),
            Hit::Miss,
            "bottom-right edge is outside"
        );
        assert_eq!(layout.hit(400, 400), Hit::Miss);
        assert_eq!(layout.hit(10, -5), Hit::Miss);
    }

    #[test]
    fn the_gap_between_siblings_resolves_to_the_container() {
        let (tree, _, column, text, button, _) = small_tree();
        let layout = compute(&tree, 320, 160).unwrap();
        let text_rect = layout.rect(text).unwrap();
        let button_rect = layout.rect(button).unwrap();
        // The midpoint of the 8px gap below the text run.
        let gap_x = text_rect.center().0 as i32;
        let gap_y = (text_rect.y + text_rect.height + button_rect.y) / 2.0;
        assert_eq!(layout.hit(gap_x, gap_y as i32), Hit::Node(column));
    }

    #[test]
    fn the_deepest_node_wins() {
        let (tree, _, _, _, button, _) = small_tree();
        let layout = compute(&tree, 320, 160).unwrap();
        // The button is deeper than its column; a point on the button must
        // resolve to the button, not the column.
        let rect = layout.rect(button).unwrap();
        let (x, y) = rect.center();
        let hit = layout.hit(x as i32, y as i32);
        assert!(matches!(hit, Hit::Node(handle) if handle == button));
        assert!(
            layout.depth(button).unwrap() > layout.depth(layout.parent(button).unwrap()).unwrap()
        );
    }

    #[test]
    fn a_tree_without_a_root_is_refused() {
        assert_eq!(
            compute(&UiTree::new(), 200, 120),
            Err(UiBackendError::NoWindow)
        );
    }

    #[test]
    fn a_zero_client_size_is_refused() {
        let (tree, ..) = small_tree();
        assert_eq!(
            compute(&tree, 0, 120),
            Err(UiBackendError::InvalidArgument {
                which: "client-size"
            })
        );
        assert_eq!(
            compute(&tree, 200, 0),
            Err(UiBackendError::InvalidArgument {
                which: "client-size"
            })
        );
    }

    #[test]
    fn text_advance_is_token_derived_and_bounded() {
        // "Sico" is 4 UTF-16 code units => 4 * 14 = 56.
        assert_eq!(text_advance("Sico"), 56.0);
        // Empty text has no width.
        assert_eq!(text_advance(""), 0.0);
        // A very long run is capped at the frozen maximum rendered width.
        let long = "a".repeat(10_000);
        assert_eq!(text_advance(&long), tokens::geometry::TEXT_MAX_WIDTH);
    }

    #[test]
    fn a_row_places_children_side_by_side() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let row = tree.insert(NodeKind::Row, Some(root)).unwrap();
        let a = tree.insert(NodeKind::Button, Some(row)).unwrap();
        tree.set_text(a, "OK").unwrap();
        let b = tree.insert(NodeKind::Button, Some(row)).unwrap();
        tree.set_text(b, "Cancel").unwrap();
        let layout = compute(&tree, 320, 120).unwrap();
        let a_rect = layout.rect(a).unwrap();
        let b_rect = layout.rect(b).unwrap();
        // Side by side: b starts after a's right edge plus the spacing.
        assert_eq!(
            b_rect.x,
            a_rect.x + a_rect.width + tokens::geometry::SPACING
        );
        assert_eq!(a_rect.y, b_rect.y);
    }

    #[test]
    fn image_preview_box_is_declared_by_create_not_by_payload() {
        // The node box is decided by `image-preview(w, h)` (here
        // `set_image_box`) and a later payload with different dimensions must
        // not rewrite it (STEP-0717): the preview keeps its 64x48 box even
        // though the attached bitmap is 32x24.
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let image = tree.insert(NodeKind::ImagePreview, Some(column)).unwrap();
        tree.set_image_box(image, 64, 48).unwrap();
        tree.set_image(image, 32, 24, vec![0u8; 32 * 24 * 4])
            .unwrap();
        let layout = compute(&tree, 320, 160).unwrap();
        let rect = layout.rect(image).unwrap();
        assert_eq!(
            rect.width, 64.0,
            "the payload must not rewrite the box width"
        );
        assert_eq!(
            rect.height, 48.0,
            "the payload must not rewrite the box height"
        );
    }

    #[test]
    fn image_preview_payload_must_match_its_declared_dimensions() {
        // A payload whose byte length is not width*height*4 is a typed
        // refusal; a truncated or padded buffer is never accepted.
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let image = tree.insert(NodeKind::ImagePreview, Some(column)).unwrap();
        tree.set_image_box(image, 4, 4).unwrap();
        // 7 bytes instead of 64 -> refused.
        assert_eq!(
            tree.set_image(image, 4, 4, vec![0u8; 7]),
            Err(UiBackendError::InvalidArgument {
                which: "image-payload"
            })
        );
        // A zero-length payload with a non-degenerate size is also a refusal
        // (no silent truncation to an empty preview).
        assert_eq!(
            tree.set_image(image, 4, 4, Vec::new()),
            Err(UiBackendError::InvalidArgument {
                which: "image-payload"
            })
        );
        // An exact-length payload is accepted.
        assert!(tree.set_image(image, 4, 4, vec![0u8; 64]).is_ok());
    }

    #[test]
    fn set_image_box_refuses_non_image_preview_nodes() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let button = tree.insert(NodeKind::Button, Some(column)).unwrap();
        assert_eq!(
            tree.set_image_box(button, 8, 8),
            Err(UiBackendError::WrongParentKind)
        );
        assert_eq!(
            tree.set_image_box(9_999, 8, 8),
            Err(UiBackendError::UnknownHandle)
        );
    }

    /// The declared box is a pixel budget: `width * height * 4` must stay
    /// representable. An unchecked `u64` would otherwise survive to
    /// [`natural_size`] and enter the layout as ~`1.8e19` logical pixels
    /// (STEP-0717 review round 1, restoring the `image-preview` overflow
    /// refusal that separating box declaration from payload dropped).
    #[test]
    fn set_image_box_refuses_overflowing_dimensions() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let image = tree.insert(NodeKind::ImagePreview, Some(column)).unwrap();
        assert_eq!(
            tree.set_image_box(image, u64::MAX, u64::MAX),
            Err(UiBackendError::Limit {
                which: "image-dimensions"
            }),
            "an overflowing box is a typed refusal, never an unchecked u64"
        );
        // The refusal leaves no state behind: the same node still accepts a
        // sane declaration.
        tree.set_image_box(image, 32, 24).unwrap();
        let layout = compute(&tree, 320, 160).unwrap();
        let rect = layout.rect(image).unwrap();
        assert_eq!(
            rect.width, 32.0,
            "a refused declaration must not poison the box"
        );
        assert_eq!(rect.height, 24.0);
    }

    #[test]
    fn text_role_badge_radio_and_spacer_layout_deterministically() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let col = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let title = tree.insert(NodeKind::Text, Some(col)).unwrap();
        tree.set_text(title, "Hello").unwrap();
        tree.set_text_role(title, tokens::TextRole::Title).unwrap();

        let badge = tree.insert(NodeKind::Badge, Some(col)).unwrap();
        tree.set_text(badge, "OK").unwrap();

        let spacer_v = tree.insert(NodeKind::Spacer, Some(col)).unwrap();
        tree.set_spacer_px(spacer_v, 20).unwrap();

        let row = tree.insert(NodeKind::Row, Some(col)).unwrap();
        let radio = tree.insert(NodeKind::RadioGroup, Some(row)).unwrap();
        tree.set_radio_options(radio, &["Mica".to_owned(), "Prism".to_owned()])
            .unwrap();
        let spacer_h = tree.insert(NodeKind::Spacer, Some(row)).unwrap();
        tree.set_spacer_px(spacer_h, 16).unwrap();

        let layout = compute(&tree, 640, 480).unwrap();
        assert_eq!(
            layout.rect(title).unwrap().height,
            tokens::typography::TITLE_LINE_HEIGHT
        );
        assert_eq!(layout.rect(badge).unwrap().height, BADGE_HEIGHT);
        assert_eq!(layout.rect(spacer_v).unwrap().height, 20.0);
        assert_eq!(layout.rect(spacer_h).unwrap().width, 16.0);
        assert_eq!(layout.rect(spacer_h).unwrap().height, 0.0);

        let radio_rect = layout.rect(radio).unwrap();
        let opt_rects = radio_option_rects(radio_rect, &["Mica".to_owned(), "Prism".to_owned()]);
        assert_eq!(opt_rects.len(), 2);
        assert!(opt_rects[1].x > opt_rects[0].x + opt_rects[0].width);
    }

    #[test]
    fn split_nav_list_and_vertical_divider_layout_deterministically() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let split = tree.insert(NodeKind::Split, Some(root)).unwrap();
        tree.set_split_width(split, 180).unwrap();
        let left = tree.insert(NodeKind::Column, Some(split)).unwrap();
        let nav = tree.insert(NodeKind::NavList, Some(left)).unwrap();
        let items = vec![
            "Overview".to_owned(),
            "Controls".to_owned(),
            "Tokens".to_owned(),
        ];
        tree.set_nav_items(nav, &items).unwrap();
        let right = tree.insert(NodeKind::Row, Some(split)).unwrap();
        let vdiv = tree.insert(NodeKind::Divider, Some(right)).unwrap();

        let layout = compute(&tree, 800, 600).unwrap();
        let left_r = layout.rect(left).unwrap();
        let right_r = layout.rect(right).unwrap();
        assert_eq!(left_r.width, 180.0);
        assert!(right_r.x > left_r.x + left_r.width);

        let nav_r = layout.rect(nav).unwrap();
        assert_eq!(nav_r.height, 3.0 * NAV_ITEM_HEIGHT + 2.0 * NAV_ITEM_GAP);
        let nrects = nav_item_rects(nav_r, &items);
        assert_eq!(nrects.len(), 3);
        assert_eq!(nrects[1].y, nrects[0].y + NAV_ITEM_HEIGHT + NAV_ITEM_GAP);

        let vdiv_r = layout.rect(vdiv).unwrap();
        assert_eq!(vdiv_r.width, tokens::geometry::BORDER_WIDTH);
        assert_eq!(vdiv_r.height, tokens::geometry::CONTROL_HEIGHT);
    }

    #[test]
    fn six_desktop_controls_layout_and_overlay_hit_precedence() {
        use crate::tokens::BadgeTone;
        use crate::tree::{ToastItem, TreeItem};

        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let col = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let bg_btn = tree.insert(NodeKind::Button, Some(col)).unwrap();
        tree.set_text(bg_btn, "Background").unwrap();

        let table = tree.insert(NodeKind::Table, Some(col)).unwrap();
        tree.set_table_columns(table, &["A".into(), "B".into()], 3)
            .unwrap();
        tree.set_table_rows(
            table,
            vec![vec!["1".into(), "2".into()], vec!["3".into(), "4".into()]],
        )
        .unwrap();

        let tv = tree.insert(NodeKind::TreeView, Some(col)).unwrap();
        tree.set_tree_visible_rows(tv, 3).unwrap();
        let items = vec![
            TreeItem {
                label: "root".into(),
                depth: 0,
                expanded: false,
                has_children: true,
            },
            TreeItem {
                label: "hidden".into(),
                depth: 1,
                expanded: false,
                has_children: false,
            },
            TreeItem {
                label: "sibling".into(),
                depth: 0,
                expanded: false,
                has_children: false,
            },
        ];
        tree.set_tree_items(tv, items.clone()).unwrap();
        assert_eq!(visible_tree_indices(&items), vec![0, 2]);

        let ta = tree.insert(NodeKind::TextArea, Some(col)).unwrap();
        tree.set_textarea_rows(ta, 4).unwrap();

        let toast = tree.insert(NodeKind::Toast, Some(col)).unwrap();
        tree.push_toast(toast, "Saved", BadgeTone::Success).unwrap();

        let modal = tree.insert(NodeKind::Modal, Some(col)).unwrap();
        tree.set_text(modal, "Confirm").unwrap();
        let mbtn = tree.insert(NodeKind::Button, Some(modal)).unwrap();
        tree.set_text(mbtn, "OK").unwrap();

        // With overlays closed, normal flow hits the background button.
        let closed = compute(&tree, 800, 600).unwrap();
        assert_eq!(
            closed.rect(table).unwrap().height,
            TABLE_HEADER_HEIGHT + 3.0 * TABLE_ROW_HEIGHT
        );
        assert_eq!(closed.rect(tv).unwrap().height, 3.0 * TREE_ROW_HEIGHT);
        assert_eq!(closed.rect(modal).unwrap().width, 0.0);
        let (bx, by) = closed.rect(bg_btn).unwrap().center();
        assert_eq!(closed.hit(bx as i32, by as i32), Hit::Node(bg_btn));
        assert!(closed.rect(toast).unwrap().width > 0.0);
        let _ = ToastItem {
            message: "x".into(),
            tone: BadgeTone::Neutral,
        };

        // Opening modal blocks background button hit.
        tree.set_overlay_open(modal, true).unwrap();
        let open_m = compute(&tree, 800, 600).unwrap();
        assert_eq!(open_m.hit(bx as i32, by as i32), Hit::Node(modal));
        let (mx, my) = open_m.rect(mbtn).unwrap().center();
        assert_eq!(open_m.hit(mx as i32, my as i32), Hit::Node(mbtn));

        // Open ContextMenu takes precedence over Modal.
        let menu = tree.insert(NodeKind::ContextMenu, Some(col)).unwrap();
        tree.set_context_menu_options(menu, &["Copy".into(), "Paste".into()])
            .unwrap();
        tree.set_overlay_anchor(menu, mx as i32, my as i32).unwrap();
        tree.set_overlay_open(menu, true).unwrap();
        let open_both = compute(&tree, 800, 600).unwrap();
        assert_eq!(open_both.hit(mx as i32, my as i32), Hit::Node(menu));
        let mrect = open_both.rect(menu).unwrap();
        assert_eq!(
            context_menu_item_at(mrect, 2, mrect.y + 4.0 + CONTEXT_MENU_ITEM_HEIGHT + 2.0),
            Some(1)
        );
    }
}
