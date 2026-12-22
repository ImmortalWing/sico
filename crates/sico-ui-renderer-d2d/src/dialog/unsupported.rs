//! Non-Windows stub for native desktop dialogs.

use super::DialogError;

pub(super) fn show_error_dialog(_title: &str, _message: &str) -> Result<(), DialogError> {
    Err(DialogError::UnsupportedPlatform)
}
