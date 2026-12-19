// Geometry is bounded by the 16,384px client and 1,024-option budgets; these
// token-space casts mirror layout.rs and cannot exceed f32's exact integer range.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use crate::layout::{Layout, Rect};
use crate::tokens;
use crate::tree::UiTree;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PresentationOverlay {
    pub focused: Option<u64>,
    pub open_dropdown: Option<u64>,
    pub dropdown_scroll: u64,
}

#[must_use]
pub fn focus_order(tree: &UiTree, layout: &Layout) -> Vec<u64> {
    let mut handles = tree
        .iter()
        .filter(|(_, node)| node.enabled && node.kind.is_focusable())
        .filter_map(|(handle, _)| layout.rect(handle).map(|rect| (handle, rect)))
        .collect::<Vec<_>>();
    handles.sort_by(|(left_handle, left), (right_handle, right)| {
        left.y
            .total_cmp(&right.y)
            .then_with(|| left.x.total_cmp(&right.x))
            .then_with(|| left_handle.cmp(right_handle))
    });
    handles.into_iter().map(|(handle, _)| handle).collect()
}

#[must_use]
pub fn popup_rects(tree: &UiTree, layout: &Layout, handle: u64, scroll: u64) -> Vec<(u64, Rect)> {
    let Some(node) = tree.node(handle) else {
        return Vec::new();
    };
    let Some(anchor) = layout.rect(handle) else {
        return Vec::new();
    };
    let row_height = tokens::geometry::CONTROL_HEIGHT;
    let available = (layout.height() as f32 - anchor.y - anchor.height).max(0.0);
    let visible = (available / row_height).floor() as usize;
    let start = usize::try_from(scroll)
        .unwrap_or(usize::MAX)
        .min(node.options.len());
    node.options
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .map(|(index, _)| {
            let row = index - start;
            (
                index as u64,
                Rect {
                    x: anchor.x,
                    y: anchor.y + anchor.height + row as f32 * row_height,
                    width: anchor.width,
                    height: row_height.min(available - row as f32 * row_height),
                },
            )
        })
        .collect()
}

#[must_use]
pub fn option_at(rects: &[(u64, Rect)], x: i32, y: i32) -> Option<u64> {
    rects
        .iter()
        .find(|(_, rect)| rect.contains(x as f32, y as f32))
        .map(|(index, _)| *index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::compute;
    use crate::tree::{NodeKind, UiTree};

    fn tree_with_controls() -> (UiTree, u64, u64, u64) {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let column = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let first = tree.insert(NodeKind::Button, Some(column)).unwrap();
        let second = tree.insert(NodeKind::Button, Some(column)).unwrap();
        let dropdown = tree.insert(NodeKind::Dropdown, Some(column)).unwrap();
        tree.set_options(dropdown, &["zero".into(), "one".into(), "two".into()])
            .unwrap();
        (tree, first, second, dropdown)
    }

    #[test]
    fn focus_order_skips_disabled_and_non_interactive_nodes() {
        let (mut tree, first, second, dropdown) = tree_with_controls();
        tree.set_enabled(first, false).unwrap();
        let layout = compute(&tree, 320, 200).unwrap();
        assert_eq!(focus_order(&tree, &layout), vec![second, dropdown]);
    }

    #[test]
    fn popup_rows_map_points_to_stable_zero_based_indices() {
        let (tree, _, _, dropdown) = tree_with_controls();
        let layout = compute(&tree, 320, 500).unwrap();
        let rects = popup_rects(&tree, &layout, dropdown, 0);
        let (index, rect) = rects[2];
        assert_eq!(index, 2);
        let (x, y) = rect.center();
        assert_eq!(option_at(&rects, x as i32, y as i32), Some(2));
        assert_eq!(option_at(&rects, -1, -1), None);
    }

    #[test]
    fn focus_order_includes_u3_focusable_controls_and_skips_non_interactive() {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None).unwrap();
        let col = tree.insert(NodeKind::Column, Some(root)).unwrap();
        let card = tree.insert(NodeKind::Card, Some(col)).unwrap();
        let _divider = tree.insert(NodeKind::Divider, Some(card)).unwrap();
        let check = tree.insert(NodeKind::Checkbox, Some(card)).unwrap();
        let toggle = tree.insert(NodeKind::Toggle, Some(card)).unwrap();
        let slider = tree.insert(NodeKind::Slider, Some(card)).unwrap();
        let input = tree.insert(NodeKind::TextInput, Some(card)).unwrap();
        let scroll = tree.insert(NodeKind::Scroll, Some(col)).unwrap();
        tree.set_scroll_viewport(scroll, 240, 120).unwrap();
        let tabs = tree.insert(NodeKind::Tabs, Some(scroll)).unwrap();
        let layout = compute(&tree, 400, 400).unwrap();
        assert_eq!(
            focus_order(&tree, &layout),
            vec![check, toggle, slider, input, tabs]
        );
    }
}
