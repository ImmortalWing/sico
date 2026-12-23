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

pub const HOVER_PRESS_DURATION_MS: u64 = 120;
pub const POPUP_EXPAND_DURATION_MS: u64 = 160;
pub const OVERLAY_FADE_DURATION_MS: u64 = 180;
pub const MOTION_STEP_INTERVAL_MS: u32 = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresentationOverlay {
    pub focused: Option<u64>,
    pub open_dropdown: Option<u64>,
    pub dropdown_scroll: u64,
    pub hovered: Option<u64>,
    pub pressed: Option<u64>,
    pub hover_t: f32,
    pub pressed_t: f32,
    pub popup_expand_t: f32,
    pub overlay_fade_t: f32,
}

#[must_use]
pub fn ease_out(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    let inv = 1.0 - clamped;
    1.0 - inv * inv * inv
}

/// Evaluates the material-specific easing curve for interactive transitions.
#[must_use]
pub fn ease_for_profile(profile: crate::theme::MotionProfile, t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    match profile {
        crate::theme::MotionProfile::Legacy => ease_out(c),
        crate::theme::MotionProfile::MicaCalm => {
            let inv = 1.0 - c;
            1.0 - inv * inv * inv * inv
        }
        crate::theme::MotionProfile::PrismSnap => {
            let inv = 1.0 - c;
            1.0 - inv * inv * inv * inv * inv
        }
        crate::theme::MotionProfile::GlassSpring => {
            if c <= 0.0 {
                0.0
            } else if c >= 1.0 {
                1.0
            } else {
                1.0 - (-6.5 * c).exp() * (6.8 * c).cos()
            }
        }
    }
}

#[must_use]
pub fn lerp_rgb(from: u32, to: u32, t: f32) -> u32 {
    let clamped = t.clamp(0.0, 1.0);
    let lerp_ch = |shift: u32| -> u32 {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        (a + (b - a) * clamped).round().clamp(0.0, 255.0) as u32
    };
    (lerp_ch(16) << 16) | (lerp_ch(8) << 8) | lerp_ch(0)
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

    #[test]
    fn overlay_default_and_easing_are_deterministic() {
        let overlay = PresentationOverlay::default();
        assert_eq!(overlay.focused, None);
        assert_eq!(overlay.open_dropdown, None);
        assert_eq!(overlay.dropdown_scroll, 0);
        assert_eq!(overlay.hovered, None);
        assert_eq!(overlay.pressed, None);
        assert_eq!(overlay.hover_t, 0.0);
        assert_eq!(overlay.pressed_t, 0.0);
        assert_eq!(overlay.popup_expand_t, 0.0);
        assert_eq!(overlay.overlay_fade_t, 0.0);

        assert!((ease_out(-0.5) - 0.0).abs() < f32::EPSILON);
        assert!((ease_out(0.0) - 0.0).abs() < f32::EPSILON);
        assert!((ease_out(0.5) - 0.875).abs() < f32::EPSILON);
        assert!((ease_out(1.0) - 1.0).abs() < f32::EPSILON);
        assert!((ease_out(1.5) - 1.0).abs() < f32::EPSILON);

        assert_eq!(
            lerp_rgb(tokens::color::ACCENT, tokens::color::ACCENT_HOVER, 0.0),
            tokens::color::ACCENT
        );
        assert_eq!(
            lerp_rgb(tokens::color::ACCENT, tokens::color::ACCENT_HOVER, 1.0),
            tokens::color::ACCENT_HOVER
        );
        assert_eq!(
            lerp_rgb(
                tokens::color::CONTROL_FILL,
                tokens::color::SURFACE_SUBTLE,
                1.0
            ),
            tokens::color::SURFACE_SUBTLE
        );
    }

    #[test]
    fn motion_profiles_have_distinct_physical_curves() {
        use crate::theme::MotionProfile;
        for profile in [
            MotionProfile::Legacy,
            MotionProfile::MicaCalm,
            MotionProfile::PrismSnap,
            MotionProfile::GlassSpring,
        ] {
            assert!((ease_for_profile(profile, 0.0) - 0.0).abs() < 1e-5);
            assert!((ease_for_profile(profile, 1.0) - 1.0).abs() < 1e-5);
        }
        assert!(
            ease_for_profile(MotionProfile::PrismSnap, 0.25)
                > ease_for_profile(MotionProfile::MicaCalm, 0.25)
        );
        assert!(ease_for_profile(MotionProfile::MicaCalm, 0.5) <= 1.0);
        assert!(ease_for_profile(MotionProfile::MicaCalm, 0.8) <= 1.0);
        let peak = ease_for_profile(MotionProfile::GlassSpring, 0.5);
        assert!(
            peak > 1.0 && peak < 1.15,
            "expected gentle overshoot, got {peak}"
        );
    }
}
