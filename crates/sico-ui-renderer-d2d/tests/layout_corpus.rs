//! The frozen layout + hit-test corpus (STEP-0716, Sico Prism v1).
//!
//! Every digest below is the SHA-256 of one computed layout (the per-node
//! rectangles) and of the hit results for a fixed probe list, in the canonical
//! versioned wire form of [`Layout::digest`] and [`Layout::hit_digest`]. The
//! layout is deterministic by construction — every measurement is a frozen
//! token (`crate::tokens`), no DirectWrite glyph metrics, no DPI, no time, no
//! environment value — so the same tree + client size hashes the same way on
//! every machine and in every process.
//!
//! The scenes and probe points come from [`layout::corpus`], the single source
//! of truth shared with `examples/layout_digest.rs` (the regeneration tool),
//! so the two can never drift. The node *shapes* mirror the frozen frame
//! corpus scenes (`frame_corpus.rs`): each scene builds the same set of node
//! kinds (window → column → text/button/dropdown/progress/image, or window →
//! row → button/button). The **text strings** are the frame corpus's own: the
//! layout corpus `text` scene still uses `Fluent-subset renderer` (a
//! token-independent measurement input that `layout.rs::corpus` owns), while
//! the frame corpus uses `Sico Prism renderer`; the layout digest is a pure
//! function of the tokens and the tree structure, not of the exact string
//! width, so the two corpora stay consistent without sharing the string.
//!
//! The corpus is platform-neutral: the layout and hit-testing are pure
//! computation with no Win32 dependency, so these assertions run everywhere.
//! A digest change means the layout rules, the token table or the corpus
//! scenes changed, and re-freezing is a deliberate, audited act.
//!
//! # Re-frozen for `prism-v1` (2026-12-14, STEP-0716, owner-authorized)
//!
//! The token set changed from `fluent-subset-v0` to `prism-v1`
//! (`crates/sico-ui-renderer-d2d/src/tokens.rs`): `WINDOW_PADDING` 16→24,
//! `SPACING` 8→12, `MIN_BUTTON_WIDTH` 64→80 and the Prism type ramp
//! (`BODY_SIZE` 14 stays, `TITLE_SIZE` 20→24, `SUBTITLE_SIZE` 16→18, plus the
//! raised `BODY_LINE_HEIGHT` 20→22). `empty` is unchanged (a bare window has
//! no padded/measured content); the `text`, `controls` and `row` layouts and
//! hit digests changed. The new values were produced by `examples/layout_digest.rs`
//! and are platform-neutral, so they hold on every host.

// The casts below are bounded (client side ≤ 16 384) and behaviour-neutral.
#![allow(
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use sico_ui_renderer_d2d::UiBackendError;
use sico_ui_renderer_d2d::layout::{Hit, compute, corpus};

/// The frozen digests of the corpus, in corpus order: `(layout, hit)`.
const CORPUS: [(&str, u32, u32, &str, &str); 4] = [
    (
        "empty",
        200,
        120,
        "2f90b55b902998af5d46020abc066dfe69cbb131bfd18ea33292979095716f04",
        "a7a471a580609be848816f8aa952caf0fcde37a7d7e19813964eaad2516b5730",
    ),
    (
        "text",
        320,
        160,
        "3f19222b7b71172d8d0db9f822d0e46fac33b4ad390cef374e07f840ffbcccb0",
        "758d4ca3d9ad4d4e6ab62689fbea7c319599e4c010695efeba5e1a563a2b41fb",
    ),
    (
        "controls",
        360,
        280,
        "e01baf2926dca62ead5f6a7134954489bd78d319372d77ca12f01a10c09cd132",
        "463c63041b98dfb7e9c13a2ea5a16efc06dec8baf5755b94971129c70e003df0",
    ),
    (
        "row",
        320,
        120,
        "bc038321e6d6e5d7d4cbdd82a8f49f4d778fb2385779334a142c78b528733382",
        "81b98b30069d95097fdea59d22444b1cb30ca659f2d9c77990ebb245d121e382",
    ),
];

#[test]
fn layout_corpus_digests_are_frozen() {
    let scenes = corpus::scenes();
    assert_eq!(scenes.len(), CORPUS.len(), "corpus scene count changed");
    for (scene, (name, width, height, layout_digest, hit_digest)) in
        scenes.iter().zip(CORPUS.iter())
    {
        assert_eq!(scene.name, *name, "corpus order changed");
        assert_eq!(scene.width, *width, "{name}: scene width");
        assert_eq!(scene.height, *height, "{name}: scene height");
        let layout = compute(&scene.tree, scene.width, scene.height).expect("layout");
        assert_eq!(
            layout.digest(),
            *layout_digest,
            "{name}: layout digest changed"
        );
        let probes = corpus::probes(&layout);
        assert_eq!(
            layout.hit_digest(&probes),
            *hit_digest,
            "{name}: hit digest changed"
        );
    }
}

#[test]
fn the_same_tree_lays_out_the_same_way_in_this_process() {
    // Two independent recomputations in one process must agree; the frozen
    // const above already pins the value across processes.
    for scene in corpus::scenes() {
        let first = compute(&scene.tree, scene.width, scene.height).expect("layout");
        let second = compute(&scene.tree, scene.width, scene.height).expect("layout");
        assert_eq!(
            first.digest(),
            second.digest(),
            "{}: recomputation differs",
            scene.name
        );
    }
}

#[test]
fn every_leaf_under_its_own_center_hits_itself() {
    // The deepest-node rule: the centre of a leaf's rectangle must resolve to
    // that leaf, never to an ancestor. Containers are skipped because their
    // centre may be covered by a child (the deepest node there is the child).
    for scene in corpus::scenes() {
        let layout = compute(&scene.tree, scene.width, scene.height).expect("layout");
        for (handle, node) in scene.tree.iter() {
            if node.kind.accepts_children() {
                continue;
            }
            let Some(rect) = layout.rect(handle) else {
                panic!("{}: node {handle} has no rect", scene.name);
            };
            let Some(kind) = layout.kind(handle) else {
                panic!("{}: node {handle} has no kind", scene.name);
            };
            let (x, y) = rect.center();
            let hit = layout.hit(x as i32, y as i32);
            assert_eq!(
                hit,
                Hit::Node(handle),
                "{}: node {handle} ({kind:?}) centre must hit itself",
                scene.name
            );
        }
    }
}

#[test]
fn a_point_outside_the_client_is_an_explicit_miss() {
    for scene in corpus::scenes() {
        let layout = compute(&scene.tree, scene.width, scene.height).expect("layout");
        assert_eq!(
            layout.hit(-1, -1),
            Hit::Miss,
            "{}: top-left outside",
            scene.name
        );
        assert_eq!(
            layout.hit(scene.width as i32, scene.height as i32),
            Hit::Miss,
            "{}: bottom-right edge outside",
            scene.name
        );
        assert_eq!(
            layout.hit(-5, 50),
            Hit::Miss,
            "{}: left outside",
            scene.name
        );
    }
}

#[test]
fn a_layout_without_a_window_is_refused() {
    let scene = corpus::scenes().remove(0);
    let empty = sico_ui_renderer_d2d::tree::UiTree::new();
    assert_eq!(
        compute(&empty, scene.width, scene.height),
        Err(UiBackendError::NoWindow)
    );
}

#[test]
fn a_zero_client_size_is_refused() {
    let scene = corpus::scenes().remove(0);
    assert_eq!(
        compute(&scene.tree, 0, scene.height),
        Err(UiBackendError::InvalidArgument {
            which: "client-size"
        })
    );
    assert_eq!(
        compute(&scene.tree, scene.width, 0),
        Err(UiBackendError::InvalidArgument {
            which: "client-size"
        })
    );
}

#[test]
fn u3_scroll_offset_translates_child_positions_and_tabs_layout_active_page_only() {
    use sico_ui_renderer_d2d::tree::{NodeKind, UiTree};
    let mut tree = UiTree::new();
    let root = tree.insert(NodeKind::Root, None).unwrap();
    let col = tree.insert(NodeKind::Column, Some(root)).unwrap();
    let scroll = tree.insert(NodeKind::Scroll, Some(col)).unwrap();
    tree.set_scroll_viewport(scroll, 300, 160).unwrap();
    let item = tree.insert(NodeKind::Button, Some(scroll)).unwrap();
    tree.set_text(item, "Inside").unwrap();

    let tabs = tree.insert(NodeKind::Tabs, Some(col)).unwrap();
    let page0 = tree.insert(NodeKind::Column, Some(tabs)).unwrap();
    let page1 = tree.insert(NodeKind::Column, Some(tabs)).unwrap();

    let base = compute(&tree, 400, 400).unwrap();
    let base_item_y = base.rect(item).unwrap().y;
    assert!(base.rect(page0).is_some());
    assert!(base.rect(page1).is_none());

    tree.set_scroll_offset(scroll, 0, 24).unwrap();
    tree.set_active_tab(tabs, 1).unwrap();
    let moved = compute(&tree, 400, 400).unwrap();
    let moved_item_y = moved.rect(item).unwrap().y;
    assert!((moved_item_y - (base_item_y - 24.0)).abs() < 0.001);
    assert!(moved.rect(page0).is_none());
    assert!(moved.rect(page1).is_some());
}
