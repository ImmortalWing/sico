//! Native desktop dialogs isolated inside the UI renderer crate.
//!
//! Phase A (`native-desktop-dialogs.md`): replaces the PowerShell `WinForms`
//! error message box with a direct Win32 `MessageBoxW` call confined to
//! `dialog::win`, while keeping `sico-desktop-host` strictly
//! `#![forbid(unsafe_code)]`.
//!
//! Input validation (empty title, `limit+1` byte budgets, interior NUL bytes)
//! runs before any UTF-16 allocation or OS call, including when the headless
//! test capture seam (`SICO_TEST_ERROR_DIALOG_CAPTURE`) is active.

pub mod permission;
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod win;

pub use permission::{
    MAX_PERMISSION_CAPABILITIES, PERMISSION_DIALOG_HEIGHT, PERMISSION_DIALOG_WIDTH,
    PermissionDialogController, PermissionDialogDecision, PermissionPromptData,
    PermissionTreeHandles, build_permission_tree_snapshot, render_permission_prompt_frame,
    show_permission_dialog, validate_permission_prompt,
};

use std::fmt;
use std::path::Path;

/// Maximum UTF-8 byte length of a native dialog title.
pub const MAX_DIALOG_TITLE_BYTES: usize = 256;

/// Maximum UTF-8 byte length of a native dialog message body.
pub const MAX_DIALOG_MESSAGE_BYTES: usize = 8 * 1024;

/// Environment variable that captures error dialog invocations in headless tests.
pub const TEST_ERROR_DIALOG_CAPTURE_ENV: &str = "SICO_TEST_ERROR_DIALOG_CAPTURE";

/// Typed refusal / failure returned by native dialog entrypoints.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DialogError {
    /// Input failed validation before any allocation or OS side effect.
    InvalidInput(&'static str),
    /// Native desktop dialogs are unavailable on this platform.
    UnsupportedPlatform,
    /// The platform dialog call or headless capture write failed.
    PlatformFailed(String),
}

impl fmt::Display for DialogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(reason) => write!(formatter, "dialog invalid input: {reason}"),
            Self::UnsupportedPlatform => formatter.write_str("native dialogs are unavailable"),
            Self::PlatformFailed(detail) => write!(formatter, "dialog platform failure: {detail}"),
        }
    }
}

impl std::error::Error for DialogError {}

/// Validates a dialog title and message before UTF-16 conversion or OS calls.
///
/// # Errors
///
/// Rejects empty titles, titles exceeding [`MAX_DIALOG_TITLE_BYTES`], messages
/// exceeding [`MAX_DIALOG_MESSAGE_BYTES`], and interior `'\0'` bytes.
pub fn validate_dialog_text(title: &str, message: &str) -> Result<(), DialogError> {
    if title.is_empty() {
        return Err(DialogError::InvalidInput("title-empty"));
    }
    if title.len() > MAX_DIALOG_TITLE_BYTES {
        return Err(DialogError::InvalidInput("title-too-long"));
    }
    if message.len() > MAX_DIALOG_MESSAGE_BYTES {
        return Err(DialogError::InvalidInput("message-too-long"));
    }
    if title.contains('\0') || message.contains('\0') {
        return Err(DialogError::InvalidInput("interior-nul"));
    }
    Ok(())
}

/// Strips NUL bytes and truncates `message` to at most `max_bytes` UTF-8 bytes
/// on a valid character boundary, appending `"..."` when truncated and space
/// permits.
#[must_use]
pub fn bound_dialog_message(message: &str, max_bytes: usize) -> String {
    const ELLIPSIS: &str = "...";
    let cleaned: String = message.chars().filter(|&ch| ch != '\0').collect();
    if cleaned.len() <= max_bytes {
        return cleaned;
    }
    if max_bytes <= ELLIPSIS.len() {
        let mut end = max_bytes;
        while end > 0 && !cleaned.is_char_boundary(end) {
            end -= 1;
        }
        return cleaned[..end].to_owned();
    }
    let mut end = max_bytes - ELLIPSIS.len();
    while end > 0 && !cleaned.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end + ELLIPSIS.len());
    out.push_str(&cleaned[..end]);
    out.push_str(ELLIPSIS);
    out
}

/// Shows a native error dialog without flashing a console window or launching
/// PowerShell.
///
/// When `SICO_TEST_ERROR_DIALOG_CAPTURE` is set to a non-empty file path, the
/// validated title and message are written to that file instead of displaying a
/// modal OS dialog.
///
/// # Errors
///
/// Returns [`DialogError::InvalidInput`] on invalid text,
/// [`DialogError::UnsupportedPlatform`] on non-Windows hosts without the test
/// capture seam, or [`DialogError::PlatformFailed`] if the OS call or capture
/// write fails.
pub fn show_error_dialog(title: &str, message: &str) -> Result<(), DialogError> {
    validate_dialog_text(title, message)?;
    if let Some(capture_path) = std::env::var_os(TEST_ERROR_DIALOG_CAPTURE_ENV)
        && !capture_path.is_empty()
    {
        return write_capture(Path::new(&capture_path), title, message);
    }
    #[cfg(windows)]
    {
        win::show_error_dialog(title, message)
    }
    #[cfg(not(windows))]
    {
        unsupported::show_error_dialog(title, message)
    }
}

fn write_capture(path: &Path, title: &str, message: &str) -> Result<(), DialogError> {
    let payload = format!("{title}\n{message}");
    std::fs::write(path, payload)
        .map_err(|error| DialogError::PlatformFailed(format!("dialog capture write: {error}")))
}

#[cfg(test)]
mod tests {
    use super::{
        DialogError, MAX_DIALOG_MESSAGE_BYTES, MAX_DIALOG_TITLE_BYTES, bound_dialog_message,
        show_error_dialog, validate_dialog_text,
    };

    #[test]
    fn empty_title_is_refused() {
        assert_eq!(
            validate_dialog_text("", "boom"),
            Err(DialogError::InvalidInput("title-empty"))
        );
        assert_eq!(
            show_error_dialog("", "boom"),
            Err(DialogError::InvalidInput("title-empty"))
        );
    }

    #[test]
    fn limit_plus_one_title_and_message_are_refused() {
        let over_title = "T".repeat(MAX_DIALOG_TITLE_BYTES + 1);
        assert_eq!(
            validate_dialog_text(&over_title, "ok"),
            Err(DialogError::InvalidInput("title-too-long"))
        );
        let max_title = "T".repeat(MAX_DIALOG_TITLE_BYTES);
        assert_eq!(validate_dialog_text(&max_title, "ok"), Ok(()));

        let over_message = "M".repeat(MAX_DIALOG_MESSAGE_BYTES + 1);
        assert_eq!(
            validate_dialog_text("Error", &over_message),
            Err(DialogError::InvalidInput("message-too-long"))
        );
        let max_message = "M".repeat(MAX_DIALOG_MESSAGE_BYTES);
        assert_eq!(validate_dialog_text("Error", &max_message), Ok(()));
    }

    #[test]
    fn interior_nul_is_refused() {
        assert_eq!(
            validate_dialog_text("Bad\0Title", "ok"),
            Err(DialogError::InvalidInput("interior-nul"))
        );
        assert_eq!(
            validate_dialog_text("Title", "bad\0message"),
            Err(DialogError::InvalidInput("interior-nul"))
        );
    }

    #[test]
    fn bound_dialog_message_strips_nul_and_respects_utf8_boundaries() {
        let raw = "错误\0信息：启动失败！";
        let cleaned = bound_dialog_message(raw, 64);
        assert!(!cleaned.contains('\0'));
        assert_eq!(cleaned, "错误信息：启动失败！");

        let truncated = bound_dialog_message(raw, 10);
        assert!(truncated.len() <= 10);
        assert!(truncated.ends_with("..."));
        assert!(validate_dialog_text("Sico", &truncated).is_ok());

        let tiny = bound_dialog_message("错误", 2);
        assert!(tiny.len() <= 2);
    }
}
