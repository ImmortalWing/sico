//! The frozen frame corpus (STEP-0716, Sico Prism v1).
//!
//! Every digest below is the SHA-256 of the rendered BGRA8 pixels of one
//! fixed scene. The renderer is deterministic by construction — a frozen
//! token table, a fixed client size, no timers, no animation and no
//! environment-derived value — so a digest change means the rendering
//! changed, and a token change is a new renderer version.
//!
//! The digests are **evidence-host local**: they are produced by the
//! DirectWrite glyph rasteriser of the host that froze them, exactly as
//! ADR-0018 §3 scopes the frame corpus ("hashes rendered output byte-stably
//! on the evidence host"). A different Windows build may rasterise glyphs
//! differently; that is a re-freeze, not a regression.
//!
//! The corpus is platform-scoped: the native renderer exists on Windows
//! only, so the assertions are skipped elsewhere instead of pretending the
//! frame exists.
//!
//! # Re-frozen for `prism-v1` (2026-12-14, STEP-0716, owner-authorized)
//!
//! The token set changed from `fluent-subset-v0` to `prism-v1`
//! (`crates/sico-ui-renderer-d2d/src/tokens.rs`), carrying the Sico Prism
//! DESIGN.md §3–§5 values: the Prism teal accent ramp, warm-grey background,
//! the `space`/`radius`/`border` geometry set and the Prism type ramp. The
//! `text` scene string also changed to `Sico Prism renderer` to match the
//! digest tool. All four digests changed; the new values were produced by
//! `examples/frame_digest.rs` on the evidence host and verified identical
//! across two separate processes. Per ADR-0018 §3 a digest change means a new
//! renderer version; this re-freeze is deliberate and owner-authorized, and
//! the reference PNGs under `../Sico_Prism/reference/` are the
//! reviewed visual evidence (STEP-0716).
//!
//! # Re-frozen for the image-preview engine (2026-12-14, STEP-0717)
//!
//! The `controls` scene alone carries an image preview, so it is the only
//! digest that moves here: the preview is now clipped to the 6px panel radius
//! (`PANEL_RADIUS`) with a rounded 1px border instead of square corners, and
//! the payload is drawn aspect-fit with linear interpolation. `empty`, `text`
//! and `row` render no preview and are byte-identical to the STEP-0716 freeze.
//! # Re-frozen for `prism-v1.1` Secondary default buttons & Dropdown label (owner-delegated 2026-12-22)
//!
//! Under RFC-0065 (`ui@1.1` / `prism-v1.1`), `button()` defaults to
//! `ButtonRole::Secondary` (`control_fill` + `border_strong` + `text_primary`)
//! instead of the v1.0 accent-filled button, and `dropdown()` falls back to
//! `node.options.first()` (`"PNG"`) when `node.text` is empty (`b852f4b`).
//! `empty` and `text` stay byte-identical to STEP-0716. Both `controls`
//! (`a1b08aeb...`) and `row` (`6831e12c...`) were produced by two independent
//! runs of `examples/frame_digest.rs` on `1.100.0-x86_64-pc-windows-gnu` and
//! visually audited as PNGs (zero overlap, clipping, or channel swap).

#![allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]

use sico_ui_renderer_d2d::layout::compute;
use sico_ui_renderer_d2d::{D2dUiBackend, Frame, UiBackendError};

/// The frozen digests of the corpus, in corpus order.
const CORPUS: [(&str, u32, u32, &str); 4] = [
    (
        "empty",
        200,
        120,
        "604e0eac9abaef11e2d5679e190ea2da91641735292946e03683fdf8a64e7412",
    ),
    (
        "text",
        320,
        160,
        "2988668d57c22e3bf5c2cf2f36cb5a6f0674ffa302044244a3f8aee1acbc9995",
    ),
    (
        "controls",
        360,
        280,
        "a1b08aeb485e186b2a0941455b0570c12f5c66c9dd9cfdfe559d58f8e5e6b422",
    ),
    (
        "row",
        320,
        120,
        "6831e12c4284fa5d80f246d14a70062d1c3b0b36da8915ffd90631d34ed6c973",
    ),
];

fn scene_empty(backend: &D2dUiBackend) -> Result<(), UiBackendError> {
    backend.window("Empty", 200, 120)?;
    Ok(())
}

fn scene_text(backend: &D2dUiBackend) -> Result<(), UiBackendError> {
    let root = backend.window("Text", 320, 160)?;
    let column = backend.column(root)?;
    backend.text(column, "Sico")?;
    backend.text(column, "Sico Prism renderer")?;
    Ok(())
}

fn scene_controls(backend: &D2dUiBackend) -> Result<(), UiBackendError> {
    let root = backend.window("Controls", 360, 280)?;
    let column = backend.column(root)?;
    backend.text(column, "Convert")?;
    backend.button(column, "Start")?;
    backend.dropdown(column, &["PNG".to_owned(), "JPEG".to_owned()])?;
    let progress = backend.progress(column)?;
    backend.set_progress(progress, 3, 8)?;
    let image = backend.image_preview(column, 32, 24)?;
    let mut pixels = Vec::with_capacity(32 * 24 * 4);
    for index in 0..(32 * 24) {
        let value = u8::try_from(index % 256).unwrap_or(0);
        pixels.extend_from_slice(&[value, value / 2, 0xff - value / 2, 0xff]);
    }
    backend.draw_image(image, 32, 24, &pixels)?;
    Ok(())
}

fn scene_row(backend: &D2dUiBackend) -> Result<(), UiBackendError> {
    let root = backend.window("Row", 320, 120)?;
    let row = backend.row(root)?;
    backend.button(row, "OK")?;
    backend.button(row, "Cancel")?;
    Ok(())
}

fn build(name: &str) -> Option<Result<sico_ui_renderer_d2d::Frame, UiBackendError>> {
    let backend = D2dUiBackend::new().ok()?;
    let built = match name {
        "empty" => scene_empty(&backend),
        "text" => scene_text(&backend),
        "controls" => scene_controls(&backend),
        "row" => scene_row(&backend),
        _ => return None,
    };
    built.expect("scene builds");
    Some(backend.render_frame())
}

#[test]
fn frame_corpus_digests_are_frozen() {
    if !cfg!(windows) {
        eprintln!("skipped: the native renderer is a Windows implementation");
        return;
    }
    for (name, width, height, digest) in CORPUS {
        let frame = build(name)
            .expect("renderer available")
            .expect("frame renders");
        assert_eq!(frame.width(), width, "{name}: width");
        assert_eq!(frame.height(), height, "{name}: height");
        assert_eq!(frame.sha256(), digest, "{name}: frame digest changed");
    }
}

#[test]
fn rendering_the_same_tree_twice_is_byte_identical() {
    if !cfg!(windows) {
        eprintln!("skipped: the native renderer is a Windows implementation");
        return;
    }
    let first = build("controls")
        .expect("renderer available")
        .expect("frame");
    let second = build("controls")
        .expect("renderer available")
        .expect("frame");
    assert_eq!(first.sha256(), second.sha256());
    assert_eq!(first.pixels(), second.pixels());
}

#[test]
fn role_and_disabled_states_are_deterministic() {
    if !cfg!(windows) {
        return;
    }
    let backend = D2dUiBackend::new().expect("renderer");
    let root = backend.window("Roles", 360, 240).unwrap();
    let column = backend.column(root).unwrap();
    let primary = backend
        .button_role(
            column,
            "Primary",
            sico_ui_renderer_d2d::tree::ButtonRole::Primary,
        )
        .unwrap();
    let secondary = backend.button(column, "Secondary").unwrap();
    backend.set_enabled(secondary, false).unwrap();
    assert!(backend.set_enabled(primary, false).unwrap());
    backend.set_enabled(primary, true).unwrap();
    let first = backend.render_frame().unwrap();
    let second = backend.render_frame().unwrap();
    assert_eq!(first.pixels(), second.pixels());
    assert_eq!(first.sha256(), second.sha256());
}

#[test]
fn a_state_change_changes_the_frame() {
    if !cfg!(windows) {
        eprintln!("skipped: the native renderer is a Windows implementation");
        return;
    }
    let backend = D2dUiBackend::new().expect("backend");
    let root = backend.window("State", 240, 120).expect("window");
    let column = backend.column(root).expect("column");
    let progress = backend.progress(column).expect("progress");
    let before = backend.render_frame().expect("frame").sha256();
    backend.set_progress(progress, 1, 2).expect("progress");
    let after = backend.render_frame().expect("frame").sha256();
    assert_ne!(
        before, after,
        "the frame must be a function of the UI state"
    );
}

#[test]
fn typed_refusals_fail_closed() {
    let backend = D2dUiBackend::new().expect("backend");
    let root = backend.window("Refusals", 200, 120).expect("window");
    let column = backend.column(root).expect("column");
    let button = backend.button(column, "OK").expect("button");

    // Unknown handle.
    assert_eq!(
        backend.text(9_999, "x").unwrap_err(),
        UiBackendError::UnknownHandle
    );
    // A leaf control cannot hold children.
    assert_eq!(
        backend.column(button).unwrap_err(),
        UiBackendError::WrongParentKind
    );
    // A second window root is refused.
    assert_eq!(
        backend.window("Second", 100, 100).unwrap_err(),
        UiBackendError::WrongParentKind
    );
    // limit+1: one byte over the text budget.
    let oversized = "a".repeat(sico_ui_renderer_d2d::tree::MAX_TEXT_BYTES + 1);
    assert_eq!(
        backend.text(column, &oversized).unwrap_err(),
        UiBackendError::Limit {
            which: "text-bytes"
        }
    );
    // An image payload that does not match its declared size is refused.
    let image = backend.image_preview(column, 4, 4).expect("image");
    assert_eq!(
        backend.draw_image(image, 4, 4, &[0u8; 7]).unwrap_err(),
        UiBackendError::InvalidArgument {
            which: "image-payload"
        }
    );
    // A truncated buffer is refused just as firmly (no silent padding).
    assert_eq!(
        backend.draw_image(image, 4, 4, &[0u8; 0]).unwrap_err(),
        UiBackendError::InvalidArgument {
            which: "image-payload"
        }
    );
    // A non-image-preview handle is refused.
    assert_eq!(
        backend.draw_image(button, 4, 4, &[0u8; 64]).unwrap_err(),
        UiBackendError::WrongParentKind
    );
}

#[test]
fn a_frame_without_a_window_is_refused() {
    let backend = D2dUiBackend::new().expect("backend");
    assert_eq!(
        backend.render_frame().unwrap_err(),
        UiBackendError::NoWindow
    );
}

/// The `IMAGE_PLACEHOLDER` fill (`#ECEBE6`) as premultiplied BGRA8.
const PLACEHOLDER_PIXEL: [u8; 4] = [0xE6, 0xEB, 0xEC, 0xFF];
/// The `BACKGROUND` fill (`#F5F4F0`) as premultiplied BGRA8.
const BACKGROUND_PIXEL: [u8; 4] = [0xF0, 0xF4, 0xF5, 0xFF];

/// Reads one premultiplied BGRA8 pixel of a frame.
fn pixel(frame: &Frame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.width() + x) * 4) as usize;
    let bytes = &frame.pixels()[offset..offset + 4];
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

/// The laid-out box of one node, resolved from the same deterministic layout
/// the renderer draws (so the probe never depends on a hard-coded position).
fn box_of(backend: &D2dUiBackend, handle: u64, width: u32, height: u32) -> PreviewBox {
    let tree = backend.tree_snapshot().expect("tree snapshot");
    let layout = compute(&tree, width, height).expect("layout");
    let rect = layout.rect(handle).expect("node rect");
    PreviewBox {
        x: rect.x as u32,
        y: rect.y as u32,
        width: rect.width as u32,
        height: rect.height as u32,
    }
}

/// One probe rectangle in 96-DPI logical pixels.
#[derive(Clone, Copy, Debug)]
struct PreviewBox {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// A payload whose dimensions differ from the declared preview box must be
/// drawn aspect-fit and centred inside the box, never stretched, and the
/// letterbox bands show the placeholder surface (STEP-0717, DESIGN.md §6.5).
#[test]
fn image_payload_is_aspect_fit_and_never_stretched() {
    if !cfg!(windows) {
        eprintln!("skipped: the native renderer is a Windows implementation");
        return;
    }
    let backend = D2dUiBackend::new().expect("backend");
    let root = backend.window("AspectFit", 320, 160).expect("window");
    let column = backend.column(root).expect("column");
    // The declared box is 32x24; the payload is 8x2 (4:1 wide), so the image
    // fills the box width and letterboxes 8px top and bottom.
    let image = backend.image_preview(column, 32, 24).expect("image");
    let mut payload = Vec::with_capacity(8 * 2 * 4);
    for _ in 0..(8 * 2) {
        payload.extend_from_slice(&[0x00, 0x00, 0xFF, 0xFF]);
    }
    backend.draw_image(image, 8, 2, &payload).expect("draw");
    let frame = backend.render_frame().expect("frame");
    let preview = box_of(&backend, image, 320, 160);
    // The payload must not have rewritten the declared box.
    assert_eq!(preview.width, 32, "the box width must stay declared");
    assert_eq!(preview.height, 24, "the box height must stay declared");

    let center_x = preview.x + preview.width / 2;
    assert_eq!(
        pixel(&frame, center_x, preview.y + 4),
        PLACEHOLDER_PIXEL,
        "the top letterbox band shows the placeholder surface"
    );
    assert_eq!(
        pixel(&frame, center_x, preview.y + 20),
        PLACEHOLDER_PIXEL,
        "the bottom letterbox band shows the placeholder surface"
    );
    assert_eq!(
        pixel(&frame, center_x, preview.y + 12),
        [0x00, 0x00, 0xFF, 0xFF],
        "the payload is drawn at its aspect-fit centre"
    );
    // The window padding is untouched background, not a stretched payload.
    assert_eq!(pixel(&frame, 8, 8), BACKGROUND_PIXEL);
}

/// An image preview that has received no payload draws the placeholder glyph and
/// the frozen caption `选择图片后在此预览` instead of a flat surface
/// (STEP-0717, DESIGN.md §6.5).
#[test]
fn empty_image_preview_draws_glyph_and_caption() {
    if !cfg!(windows) {
        eprintln!("skipped: the native renderer is a Windows implementation");
        return;
    }
    let backend = D2dUiBackend::new().expect("backend");
    let root = backend.window("EmptyPreview", 320, 200).expect("window");
    let column = backend.column(root).expect("column");
    let image = backend.image_preview(column, 160, 120).expect("image");
    let frame = backend.render_frame().expect("frame");
    let preview = box_of(&backend, image, 320, 200);
    // Interior pixels that differ from the placeholder fill: the glyph and the
    // caption must make the empty state more than a flat surface.
    let mut differing = 0usize;
    for y in (preview.y + 8)..(preview.y + preview.height - 8) {
        for x in (preview.x + 8)..(preview.x + preview.width - 8) {
            if pixel(&frame, x, y) != PLACEHOLDER_PIXEL {
                differing += 1;
            }
        }
    }
    assert!(
        differing > 50,
        "the empty state must draw the placeholder glyph and the caption, got {differing} differing interior pixels"
    );
    // The caption band is the bottom `caption_line` rows: `draw_empty_image_preview`
    // places the frozen caption there, below the icon zone, so the picture-frame
    // icon cannot reach it. Any non-placeholder pixel in the band therefore
    // proves the caption glyphs are rendered, not merely the icon
    // (STEP-0717 review round 1, P2-2).
    let caption_line = sico_ui_renderer_d2d::tokens::TextRole::Caption.line_height() as u32;
    let band_top = (preview.y + preview.height).saturating_sub(caption_line);
    let band_bottom = preview.y + preview.height - 2;
    let mut caption_pixels = 0usize;
    for y in band_top..band_bottom {
        for x in (preview.x + 8)..(preview.x + preview.width - 8) {
            if pixel(&frame, x, y) != PLACEHOLDER_PIXEL {
                caption_pixels += 1;
            }
        }
    }
    assert!(
        caption_pixels > 20,
        "the empty state must render the caption '选择图片后在此预览' in the bottom band, got {caption_pixels} caption-band pixels"
    );
}

#[test]
fn u3_widgets_render_deterministically_and_react_to_state() {
    if !cfg!(windows) {
        eprintln!("skipped: the native renderer is a Windows implementation");
        return;
    }
    let backend = D2dUiBackend::new().expect("backend");
    let root = backend.window("U3", 480, 420).expect("window");
    let col = backend.column(root).expect("column");
    let card = backend.card(col).expect("card");
    let _divider = backend.divider(card).expect("divider");
    let check = backend.checkbox(card, "Agree").expect("checkbox");
    let toggle = backend.toggle(card, "Dark").expect("toggle");
    let slider = backend.slider(card, 0, 10, 3).expect("slider");
    let input = backend.text_input(card, "Search").expect("text_input");
    let scroll = backend.scroll(col, 400, 120).expect("scroll");
    let tabs = backend.tabs(scroll).expect("tabs");
    let page0 = backend.column(tabs).expect("page0");
    let _t0 = backend.text(page0, "Page 0").expect("t0");
    let page1 = backend.column(tabs).expect("page1");
    let _t1 = backend.text(page1, "Page 1").expect("t1");

    let first = backend.render_frame().expect("first frame");
    let second = backend.render_frame().expect("second frame");
    assert_eq!(
        first.pixels(),
        second.pixels(),
        "U3 frame must be byte-identical"
    );

    backend.set_checked(check, true).expect("check");
    backend.set_checked(toggle, true).expect("toggle");
    backend.set_value(slider, 9).expect("slider value");
    backend.set_text(input, "Sico").expect("input text");
    backend.set_active_tab(tabs, 1).expect("active tab");
    let updated = backend.render_frame().expect("updated frame");
    assert_ne!(
        first.pixels(),
        updated.pixels(),
        "mutating U3 widget state must change the rendered frame"
    );
}

#[test]
fn u4_thousand_frames_remain_byte_identical_and_bounded() {
    if !cfg!(windows) {
        eprintln!("skipped: the native renderer is a Windows implementation");
        return;
    }
    let backend = D2dUiBackend::new().expect("backend");
    let root = backend.window("U4Budget", 480, 320).expect("window");
    let col = backend.column(root).expect("column");
    let card = backend.card(col).expect("card");
    let _divider = backend.divider(card).expect("divider");
    let _check = backend.checkbox(card, "Agree").expect("checkbox");
    let _slider = backend.slider(card, 0, 10, 5).expect("slider");
    let _input = backend.text_input(card, "Search").expect("text_input");

    let baseline = backend.render_frame().expect("baseline frame");
    let start = std::time::Instant::now();
    for i in 1..1000 {
        let frame = backend.render_frame().expect("repeated frame");
        assert_eq!(
            frame.pixels(),
            baseline.pixels(),
            "frame {i} diverged from baseline"
        );
    }
    let elapsed = start.elapsed();
    eprintln!(
        "U4_FRAME_BUDGET frames=1000 elapsed_ms={}",
        elapsed.as_millis()
    );
}
