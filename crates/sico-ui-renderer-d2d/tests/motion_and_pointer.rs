#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use std::time::Duration;

use sico_ui_renderer_d2d::events::{RawMessage, WindowEvent};
use sico_ui_renderer_d2d::layout::compute;
use sico_ui_renderer_d2d::presentation::PresentationOverlay;
use sico_ui_renderer_d2d::shell::{MotionConfig, PresentationMode, WindowShell};
use sico_ui_renderer_d2d::tree::{ButtonRole, NodeKind};
use sico_ui_renderer_d2d::{D2dUiBackend, Frame, WindowedUiBackend};

fn pixel(frame: &Frame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.width() + x) * 4) as usize;
    let bytes = &frame.pixels()[offset..offset + 4];
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

#[test]
#[cfg(windows)]
fn interactive_guest_theme_survives_each_present() {
    use sico_ui_renderer_d2d::theme::ThemeSpec;
    let motion = MotionConfig {
        motion_enabled: false,
    };
    let backend = WindowedUiBackend::with_presentation_motion_and_theme(
        PresentationMode::Interactive,
        motion,
        ThemeSpec::parse("terracotta-mica").unwrap(),
    )
    .unwrap();
    let root = backend.window("Theme change", 360, 240).unwrap();
    let col = backend.column(root).unwrap();
    backend
        .button_role(col, "Action", ButtonRole::Primary)
        .unwrap();
    backend.run().unwrap();
    let start = backend.read_presented_frame().unwrap();
    for name in ["cobalt-glass", "terracotta-prism", "cobalt-mica"] {
        backend.set_theme(name).unwrap();
        backend.run().unwrap();
        let selected = backend.read_presented_frame().unwrap();
        assert_ne!(pixel(&start, 10, 10), pixel(&selected, 10, 10), "{name}");
        backend.run().unwrap();
        assert_eq!(
            selected.pixels(),
            backend.read_presented_frame().unwrap().pixels()
        );
    }
}

#[test]
fn default_overlay_frame_matches_clock_free_render_frame_byte_for_byte() {
    if !cfg!(windows) {
        return;
    }
    let backend = D2dUiBackend::new().expect("backend");
    let root = backend.window("Determinism", 360, 240).expect("window");
    let col = backend.column(root).expect("col");
    let _primary = backend
        .button_role(col, "Go", ButtonRole::Primary)
        .expect("primary");
    let _secondary = backend
        .button_role(col, "Cancel", ButtonRole::Secondary)
        .expect("secondary");
    let _dd = backend
        .dropdown(col, &["PNG".into(), "JPEG".into()])
        .expect("dropdown");

    let base = backend.render_frame().expect("render_frame");
    let with_default = backend
        .render_frame_overlay(&PresentationOverlay::default())
        .expect("render_frame_overlay");
    assert_eq!(base.sha256(), with_default.sha256());
    assert_eq!(base.pixels(), with_default.pixels());
}

#[test]
fn overlay_hover_press_expand_and_fade_render_deterministically() {
    if !cfg!(windows) {
        return;
    }
    let backend = D2dUiBackend::new().expect("backend");
    let root = backend.window("States", 360, 280).expect("window");
    let col = backend.column(root).expect("col");
    let primary = backend
        .button_role(col, "Primary", ButtonRole::Primary)
        .expect("primary");
    let secondary = backend
        .button_role(col, "Secondary", ButtonRole::Secondary)
        .expect("secondary");
    let dropdown = backend
        .dropdown(col, &["Alpha".into(), "Beta".into()])
        .expect("dropdown");

    let tree = backend.tree_snapshot().expect("snapshot");
    let layout = compute(&tree, 360, 280).expect("layout");
    let p_rect = layout.rect(primary).expect("primary rect");
    let s_rect = layout.rect(secondary).expect("secondary rect");
    let px = (p_rect.x + 6.0) as u32;
    let py = (p_rect.y + 6.0) as u32;
    let sx = (s_rect.x + 6.0) as u32;
    let sy = (s_rect.y + 6.0) as u32;

    let rest = backend.render_frame().expect("rest");
    let hovered_mid = backend
        .render_frame_overlay(&PresentationOverlay {
            hovered: Some(primary),
            hover_t: 0.5,
            ..Default::default()
        })
        .expect("hover mid");
    let hovered_full = backend
        .render_frame_overlay(&PresentationOverlay {
            hovered: Some(primary),
            hover_t: 1.0,
            ..Default::default()
        })
        .expect("hover full");
    let pressed_full = backend
        .render_frame_overlay(&PresentationOverlay {
            hovered: Some(primary),
            hover_t: 1.0,
            pressed: Some(primary),
            pressed_t: 1.0,
            ..Default::default()
        })
        .expect("pressed full");

    // Primary button interior pixel matches ACCENT -> ACCENT_HOVER -> ACCENT_PRESSED.
    assert_eq!(pixel(&rest, px, py), [0x83, 0x7C, 0x00, 0xFF]);
    assert_eq!(pixel(&hovered_full, px, py), [0x70, 0x6A, 0x00, 0xFF]);
    assert_eq!(pixel(&pressed_full, px, py), [0x5E, 0x58, 0x00, 0xFF]);
    assert_ne!(pixel(&hovered_mid, px, py), pixel(&rest, px, py));
    assert_ne!(pixel(&hovered_mid, px, py), pixel(&hovered_full, px, py));

    // Secondary button interior pixel transitions CONTROL_FILL -> SURFACE_SUBTLE.
    let sec_hovered = backend
        .render_frame_overlay(&PresentationOverlay {
            hovered: Some(secondary),
            hover_t: 1.0,
            ..Default::default()
        })
        .expect("secondary hovered");
    assert_eq!(pixel(&rest, sx, sy), [0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(pixel(&sec_hovered, sx, sy), [0xE6, 0xEB, 0xEC, 0xFF]);

    // Dropdown popup expand & fade transitions produce distinct intermediate frames.
    let popup_mid = backend
        .render_frame_overlay(&PresentationOverlay {
            open_dropdown: Some(dropdown),
            popup_expand_t: 0.5,
            overlay_fade_t: 0.5,
            ..Default::default()
        })
        .expect("popup mid");
    let popup_full = backend
        .render_frame_overlay(&PresentationOverlay {
            open_dropdown: Some(dropdown),
            popup_expand_t: 1.0,
            overlay_fade_t: 1.0,
            ..Default::default()
        })
        .expect("popup full");
    assert_ne!(popup_mid.pixels(), rest.pixels());
    assert_ne!(popup_mid.pixels(), popup_full.pixels());
}

#[test]
fn windowshell_tracks_mouse_move_leave_and_button_up() {
    if !cfg!(windows) {
        return;
    }
    let mut shell = WindowShell::new_with_mode(PresentationMode::Headless).expect("shell");
    shell.create_window("PointerTrack", 320, 200).expect("win");
    shell
        .post_raw_message_for_test(RawMessage::MouseMove { x: 42, y: 84 })
        .expect("post move");
    shell
        .post_raw_message_for_test(RawMessage::LeftButtonDown { x: 42, y: 84 })
        .expect("post down");
    shell
        .post_raw_message_for_test(RawMessage::LeftButtonUp { x: 42, y: 84 })
        .expect("post up");
    shell
        .post_raw_message_for_test(RawMessage::MouseLeave)
        .expect("post leave");

    let mut seen = Vec::new();
    for _ in 0..32 {
        if let Some(ev) = shell.pump_once() {
            seen.push(ev);
        }
    }
    assert!(seen.contains(&WindowEvent::PointerMoved { x: 42, y: 84 }));
    assert!(seen.contains(&WindowEvent::Clicked { x: 42, y: 84 }));
    assert!(seen.contains(&WindowEvent::LeftButtonUp { x: 42, y: 84 }));
    assert!(seen.contains(&WindowEvent::PointerLeft));
}

#[allow(clippy::too_many_lines)]
#[test]
fn interactive_motion_steps_without_waking_guest_and_snaps_when_disabled() {
    if !cfg!(windows) {
        return;
    }
    // 1. Motion enabled: hover animates over 120ms without waking wait_event.
    let backend = WindowedUiBackend::with_presentation_and_motion(
        PresentationMode::Interactive,
        MotionConfig {
            motion_enabled: true,
        },
    )
    .expect("interactive backend");
    backend
        .set_reduced_motion_for_test(false)
        .expect("clear reduced motion for test");
    let root = backend.window("Motion", 360, 240).expect("window");
    let col = backend.column(root).expect("col");
    let btn = backend
        .button_role(col, "Convert", ButtonRole::Primary)
        .expect("btn");
    assert_ne!(NodeKind::Button, NodeKind::Text);
    backend.run().expect("initial run");

    let tree = backend.tree_snapshot().expect("tree");
    let layout = compute(&tree, 360, 240).expect("layout");
    let (bx, by) = layout.rect(btn).expect("btn rect").center();

    // Drain any initial WM_SIZE / WM_PAINT before testing wait_event wakeups.
    while backend.poll_event().expect("poll").is_some() {}

    backend
        .post_raw_message_for_test(RawMessage::MouseMove {
            x: bx as i32,
            y: by as i32,
        })
        .expect("post move");
    // Wait 200ms: PointerMoved must NOT wake wait_event, while stepping the
    // 120ms ease-out hover transition to completion (hover_t == 1.0).
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(200) {
        let remaining = 200_u64.saturating_sub(start.elapsed().as_millis() as u64);
        if remaining == 0 {
            break;
        }
        if let Some(ev) = backend.wait_event(remaining).expect("wait_event") {
            assert!(
                !matches!(
                    ev,
                    WindowEvent::PointerMoved { .. }
                        | WindowEvent::PointerLeft
                        | WindowEvent::LeftButtonUp { .. }
                ),
                "pointer/motion events must never wake wait_event: {ev:?}"
            );
        }
    }

    let overlay = backend.overlay_snapshot().expect("overlay");
    assert_eq!(overlay.hovered, Some(btn));
    assert!((overlay.hover_t - 1.0).abs() < 0.001);

    let frame = backend.read_presented_frame().expect("presented");
    let rect = layout.rect(btn).expect("rect");
    assert_eq!(
        pixel(&frame, (rect.x + 6.0) as u32, (rect.y + 6.0) as u32),
        [0x70, 0x6A, 0x00, 0xFF],
        "interactive frame must display ACCENT_HOVER"
    );

    // MouseLeave fades hover back to 0.0 without waking guest.
    backend
        .post_raw_message_for_test(RawMessage::MouseLeave)
        .expect("post leave");
    let leave_start = std::time::Instant::now();
    while leave_start.elapsed() < Duration::from_millis(200) {
        let remaining = 200_u64.saturating_sub(leave_start.elapsed().as_millis() as u64);
        if remaining == 0 {
            break;
        }
        if let Some(ev) = backend.wait_event(remaining).expect("wait leave") {
            assert!(
                !matches!(
                    ev,
                    WindowEvent::PointerMoved { .. }
                        | WindowEvent::PointerLeft
                        | WindowEvent::LeftButtonUp { .. }
                ),
                "pointer/motion events must never wake wait_event: {ev:?}"
            );
        }
    }
    let after_leave = backend.overlay_snapshot().expect("overlay after leave");
    assert_eq!(after_leave.hovered, None);
    assert!((after_leave.hover_t - 0.0).abs() < 0.001);

    // 2. Motion disabled (--disable-motion / MotionConfig::disabled()): snaps instantly.
    let disabled = WindowedUiBackend::with_presentation_and_motion(
        PresentationMode::Interactive,
        MotionConfig::disabled(),
    )
    .expect("disabled motion backend");
    let droot = disabled.window("NoMotion", 360, 240).expect("window");
    let dcol = disabled.column(droot).expect("col");
    let dbtn = disabled
        .button_role(dcol, "Convert", ButtonRole::Primary)
        .expect("btn");
    disabled.run().expect("run");
    while disabled.poll_event().expect("poll").is_some() {}

    let dtree = disabled.tree_snapshot().expect("tree");
    let dlayout = compute(&dtree, 360, 240).expect("layout");
    let (dbx, dby) = dlayout.rect(dbtn).expect("rect").center();
    disabled
        .post_raw_message_for_test(RawMessage::MouseMove {
            x: dbx as i32,
            y: dby as i32,
        })
        .expect("post move");
    std::thread::sleep(Duration::from_millis(10));
    while disabled.poll_event().expect("pump").is_some() {}
    let snapped = disabled.overlay_snapshot().expect("overlay");
    assert_eq!(snapped.hovered, Some(dbtn));
    assert!((snapped.hover_t - 1.0).abs() < f32::EPSILON);

    backend.close().expect("close");
    disabled.close().expect("close disabled");
}
