//! Windows native `MessageBoxW` adapter for error dialogs.
//!
//! All Win32 `unsafe` code for native error dialogs lives strictly in this
//! module, using the pinned `windows` 0.52 bindings (`Win32_UI_WindowsAndMessaging`).

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
use windows::core::PCWSTR;

use super::DialogError;

pub(super) fn show_error_dialog(title: &str, message: &str) -> Result<(), DialogError> {
    let mut title_wide: Vec<u16> = title.encode_utf16().collect();
    title_wide.push(0);
    let mut message_wide: Vec<u16> = message.encode_utf16().collect();
    message_wide.push(0);

    // SAFETY: both buffers are null-terminated UTF-16 slices live for the full
    // synchronous `MessageBoxW` call, and `HWND(0)` requests an unowned modal
    // dialog box.
    let result = unsafe {
        MessageBoxW(
            HWND(0),
            PCWSTR(message_wide.as_ptr()),
            PCWSTR(title_wide.as_ptr()),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
    if result.0 == 0 {
        return Err(DialogError::PlatformFailed(format!(
            "MessageBoxW failed: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}
