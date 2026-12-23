//! The platform renderer.
//!
//! The renderer is split so that the unsafe Direct2D code lives in exactly
//! one module and the rest of the crate stays platform-neutral.

mod materials;
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod win;

use crate::error::UiBackendError;
use crate::frame::Frame;
use crate::presentation::PresentationOverlay;
use crate::theme::ThemeSpec;
use crate::tree::UiTree;

/// Releases the thread-local platform render context, if any.
pub(crate) fn clear_thread_context() {
    #[cfg(windows)]
    {
        win::clear_thread_context();
    }
}

/// Renders one frame of the tree at the requested client size.
pub(crate) fn render_frame(
    tree: &UiTree,
    width: u32,
    height: u32,
) -> Result<Frame, UiBackendError> {
    #[cfg(windows)]
    {
        win::render_frame(tree, width, height)
    }
    #[cfg(not(windows))]
    {
        unsupported::render_frame(tree, width, height)
    }
}

pub(crate) fn render_frame_overlay(
    tree: &UiTree,
    width: u32,
    height: u32,
    overlay: &PresentationOverlay,
) -> Result<Frame, UiBackendError> {
    #[cfg(windows)]
    {
        win::render_frame_with_overlay(tree, width, height, overlay)
    }
    #[cfg(not(windows))]
    {
        let _ = overlay;
        unsupported::render_frame(tree, width, height)
    }
}

pub(crate) fn render_frame_overlay_with_theme(
    tree: &UiTree,
    width: u32,
    height: u32,
    overlay: &PresentationOverlay,
    theme: ThemeSpec,
) -> Result<Frame, UiBackendError> {
    #[cfg(windows)]
    {
        win::render_frame_with_overlay_and_theme(tree, width, height, overlay, theme)
    }
    #[cfg(not(windows))]
    {
        let _ = (overlay, theme);
        unsupported::render_frame(tree, width, height)
    }
}
