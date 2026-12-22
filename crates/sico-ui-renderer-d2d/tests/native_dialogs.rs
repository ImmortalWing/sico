//! Native desktop dialog contract tests (Phase A error dialog + Phase B D2D
//! `prism-v2` permission confirmation dialog).

#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use std::path::PathBuf;

use sico_ui_renderer_d2d::dialog::{
    DialogError, MAX_PERMISSION_CAPABILITIES, PERMISSION_DIALOG_HEIGHT, PERMISSION_DIALOG_WIDTH,
    PermissionDialogController, PermissionDialogDecision, PermissionPromptData,
    build_permission_tree_snapshot, render_permission_prompt_frame, validate_permission_prompt,
};
use sico_ui_renderer_d2d::events::WindowEvent;
use sico_ui_renderer_d2d::layout;
use sico_ui_renderer_d2d::theme::{ThemeAccent, ThemeMaterial, ThemeSpec};

fn sample_prompt() -> PermissionPromptData {
    PermissionPromptData {
        app_id: "dev.sico.prism.gallery-v2".to_owned(),
        app_version: "2.0.0".to_owned(),
        signer_fingerprint: "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
            .to_owned(),
        package_digest: "4b227777d4dd1fc61c6f884f48641d02b4d121d3fd328cb08b5531fcacdabf8a"
            .to_owned(),
        capabilities: vec![
            "script.ui".to_owned(),
            "script.args".to_owned(),
            "script.stdio".to_owned(),
            "storage.read-write".to_owned(),
            "fs.read".to_owned(),
            "fs.write".to_owned(),
            "network.connect".to_owned(),
            "env.read".to_owned(),
            "process.exec".to_owned(),
            "clock.monotonic".to_owned(),
            "crypto.random".to_owned(),
            "clipboard.read".to_owned(),
        ],
    }
}

#[test]
fn permission_prompt_frame_is_deterministic_across_renders() {
    if !cfg!(windows) {
        return;
    }
    let data = sample_prompt();
    let theme = ThemeSpec::default();
    let first = render_permission_prompt_frame(&data, None, 0, theme).expect("first frame");
    let second = render_permission_prompt_frame(&data, None, 0, theme).expect("second frame");
    assert_eq!(first.width(), PERMISSION_DIALOG_WIDTH);
    assert_eq!(first.height(), PERMISSION_DIALOG_HEIGHT);
    assert_eq!(first.sha256(), second.sha256());
    assert_eq!(first.pixels(), second.pixels());
}

#[test]
fn permission_prompt_focus_and_theme_change_frame() {
    if !cfg!(windows) {
        return;
    }
    let data = sample_prompt();
    let default_theme = ThemeSpec::default();
    let cobalt_prism = ThemeSpec {
        accent: ThemeAccent::Cobalt,
        material: ThemeMaterial::Prism,
    };

    let base = render_permission_prompt_frame(&data, None, 0, default_theme).expect("base");
    let focused =
        render_permission_prompt_frame(&data, Some(2), 0, default_theme).expect("focused");
    let cobalt = render_permission_prompt_frame(&data, Some(1), 0, cobalt_prism).expect("cobalt");

    assert_ne!(
        base.sha256(),
        focused.sha256(),
        "focus ring must be visible"
    );
    assert_ne!(base.sha256(), cobalt.sha256(), "cobalt theme must differ");
    assert_ne!(
        focused.sha256(),
        cobalt.sha256(),
        "focused terracotta vs cobalt prism must differ"
    );
}

#[test]
fn permission_prompt_long_digest_and_many_capabilities_stay_bounded() {
    if !cfg!(windows) {
        return;
    }
    let data = sample_prompt();
    let frame = render_permission_prompt_frame(&data, Some(2), 48, ThemeSpec::default())
        .expect("scrolled many-capabilities frame");
    assert_eq!(frame.width(), PERMISSION_DIALOG_WIDTH);
    assert_eq!(frame.height(), PERMISSION_DIALOG_HEIGHT);

    let mut over = sample_prompt();
    over.capabilities = (0..=MAX_PERMISSION_CAPABILITIES)
        .map(|i| format!("cap.{i}"))
        .collect();
    assert_eq!(
        validate_permission_prompt(&over),
        Err(DialogError::InvalidInput("too-many-capabilities"))
    );
    assert_eq!(
        render_permission_prompt_frame(&over, None, 0, ThemeSpec::default()).unwrap_err(),
        DialogError::InvalidInput("too-many-capabilities")
    );

    let mut empty_app = sample_prompt();
    empty_app.app_id.clear();
    assert_eq!(
        validate_permission_prompt(&empty_app),
        Err(DialogError::InvalidInput("app-id-empty"))
    );

    let mut nul_cap = sample_prompt();
    nul_cap.capabilities.push("bad\0cap".to_owned());
    assert_eq!(
        validate_permission_prompt(&nul_cap),
        Err(DialogError::InvalidInput("interior-nul"))
    );
}

#[test]
fn permission_prompt_pointer_hit_test_and_close() {
    if !cfg!(windows) {
        return;
    }
    let data = sample_prompt();
    let (tree, handles) = build_permission_tree_snapshot(&data, 0).expect("tree snapshot");
    let computed =
        layout::compute(&tree, PERMISSION_DIALOG_WIDTH, PERMISSION_DIALOG_HEIGHT).expect("layout");

    // Pointer hit-tests on the geometric center of each action button.
    let expected = [
        (handles.allow_once_btn, PermissionDialogDecision::AllowOnce),
        (
            handles.allow_always_btn,
            PermissionDialogDecision::AllowPersistent,
        ),
        (handles.deny_btn, PermissionDialogDecision::Deny),
    ];
    for (handle, decision) in expected {
        let rect = computed.rect(handle).expect("button rect");
        let (cx, cy) = rect.center();
        assert!(
            cx >= 0.0
                && cx < PERMISSION_DIALOG_WIDTH as f32
                && cy >= 0.0
                && cy < PERMISSION_DIALOG_HEIGHT as f32,
            "button {handle} center ({cx}, {cy}) outside dialog viewport"
        );
        let mut ctrl = PermissionDialogController::new(handles, Some(2), 0);
        assert_eq!(
            ctrl.handle_event(
                WindowEvent::Clicked {
                    x: cx.round() as i32,
                    y: cy.round() as i32,
                },
                &computed,
            ),
            Some(decision)
        );
    }

    // Close and Escape always fail closed to Deny.
    let mut ctrl = PermissionDialogController::new(handles, Some(1), 0);
    assert_eq!(
        ctrl.handle_event(WindowEvent::Closed, &computed),
        Some(PermissionDialogDecision::Deny)
    );
    assert_eq!(
        ctrl.handle_event(
            WindowEvent::KeyDown {
                key: 0x1B,
                shift: false,
            },
            &computed,
        ),
        Some(PermissionDialogDecision::Deny)
    );
}

#[test]
fn permission_prompt_keyboard_navigation_and_scroll() {
    if !cfg!(windows) {
        return;
    }
    let data = sample_prompt();
    let (tree, handles) = build_permission_tree_snapshot(&data, 0).expect("tree snapshot");
    let computed =
        layout::compute(&tree, PERMISSION_DIALOG_WIDTH, PERMISSION_DIALOG_HEIGHT).expect("layout");

    // Tab / Shift+Tab cycling and Enter / Space activation.
    let mut ctrl = PermissionDialogController::new(handles, Some(2), 0);
    assert_eq!(
        ctrl.handle_event(
            WindowEvent::KeyDown {
                key: 0x09,
                shift: false,
            },
            &computed,
        ),
        None
    );
    assert_eq!(ctrl.focused_index(), 0);
    assert_eq!(
        ctrl.handle_event(
            WindowEvent::KeyDown {
                key: 0x0D,
                shift: false,
            },
            &computed,
        ),
        Some(PermissionDialogDecision::AllowOnce)
    );

    assert_eq!(
        ctrl.handle_event(
            WindowEvent::KeyDown {
                key: 0x09,
                shift: true,
            },
            &computed,
        ),
        None
    );
    assert_eq!(ctrl.focused_index(), 2);
    assert_eq!(
        ctrl.handle_event(
            WindowEvent::KeyDown {
                key: 0x20,
                shift: false,
            },
            &computed,
        ),
        Some(PermissionDialogDecision::Deny)
    );

    // Up/Down scroll navigation stays clamped within [0, max_scroll_y].
    let mut ctrl = PermissionDialogController::new(handles, Some(2), 0);
    assert!(ctrl.max_scroll_y() > 0);
    assert_eq!(
        ctrl.handle_event(
            WindowEvent::KeyDown {
                key: 0x26,
                shift: false,
            },
            &computed,
        ),
        None
    );
    assert_eq!(ctrl.scroll_y(), 0);
    for _ in 0..50 {
        let _ = ctrl.handle_event(
            WindowEvent::KeyDown {
                key: 0x28,
                shift: false,
            },
            &computed,
        );
    }
    assert_eq!(ctrl.scroll_y(), ctrl.max_scroll_y());
}

#[test]
#[ignore = "writes BGRA frames for visual inspection; set SICO_DUMP_PERMISSION_FRAMES_DIR"]
fn export_permission_dialog_reference_frames() {
    let dir = PathBuf::from(
        std::env::var_os("SICO_DUMP_PERMISSION_FRAMES_DIR")
            .expect("SICO_DUMP_PERMISSION_FRAMES_DIR must be set"),
    );
    std::fs::create_dir_all(&dir).expect("create output dir");
    let data = sample_prompt();
    let cases = [
        (
            "perm-terracotta-mica-default",
            None,
            0_u64,
            ThemeSpec {
                accent: ThemeAccent::Terracotta,
                material: ThemeMaterial::Mica,
            },
        ),
        (
            "perm-terracotta-mica-focused-scroll",
            Some(2),
            64_u64,
            ThemeSpec {
                accent: ThemeAccent::Terracotta,
                material: ThemeMaterial::Mica,
            },
        ),
        (
            "perm-cobalt-prism",
            Some(1),
            0_u64,
            ThemeSpec {
                accent: ThemeAccent::Cobalt,
                material: ThemeMaterial::Prism,
            },
        ),
    ];
    for (name, focus, scroll_y, theme) in cases {
        let frame = render_permission_prompt_frame(&data, focus, scroll_y, theme).expect("render");
        let path = dir.join(format!("{name}.bgra"));
        std::fs::write(&path, frame.pixels()).expect("write bgra");
        println!(
            "DUMP {} {}x{} sha256={}",
            path.display(),
            frame.width(),
            frame.height(),
            frame.sha256()
        );
    }
}
