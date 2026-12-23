//! Safe, bounded clipboard access (`CF_UNICODETEXT`) behind an isolated
//! platform adapter.
//!
//! Callers in `sico-runner` MUST enforce the default-deny `--grant-clipboard`
//! capability before exposing these functions to guest code. On non-Windows
//! hosts both operations return [`UiBackendError::UnsupportedPlatform`].

use crate::error::UiBackendError;
use crate::tree::MAX_TEXT_BYTES;

/// Reads UTF-8 text from the OS clipboard, bounded by [`MAX_TEXT_BYTES`].
///
/// Returns `Ok(None)` when the clipboard is empty or holds no Unicode text.
///
/// # Errors
///
/// Returns [`UiBackendError::UnsupportedPlatform`] off Windows,
/// [`UiBackendError::Limit`] when clipboard text exceeds [`MAX_TEXT_BYTES`], or
/// [`UiBackendError::RenderFailed`] on OS clipboard errors.
pub fn read_text() -> Result<Option<String>, UiBackendError> {
    #[cfg(windows)]
    {
        win::read_text()
    }
    #[cfg(not(windows))]
    {
        Err(UiBackendError::UnsupportedPlatform)
    }
}

/// Writes UTF-8 text to the OS clipboard, bounded by [`MAX_TEXT_BYTES`].
///
/// # Errors
///
/// Returns [`UiBackendError::UnsupportedPlatform`] off Windows,
/// [`UiBackendError::Limit`] when `text.len() > MAX_TEXT_BYTES`, or
/// [`UiBackendError::RenderFailed`] on OS clipboard errors.
pub fn write_text(text: &str) -> Result<(), UiBackendError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(UiBackendError::Limit {
            which: "clipboard-bytes",
        });
    }
    #[cfg(windows)]
    {
        win::write_text(text)
    }
    #[cfg(not(windows))]
    {
        Err(UiBackendError::UnsupportedPlatform)
    }
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    use crate::error::UiBackendError;
    use crate::tree::MAX_TEXT_BYTES;

    const CF_UNICODETEXT: u32 = 13;

    struct ClipboardGuard;

    impl ClipboardGuard {
        fn open() -> Result<Self, UiBackendError> {
            // SAFETY: null HWND opens the clipboard associated with the current task.
            unsafe { OpenClipboard(HWND(0)) }.map_err(|error| UiBackendError::RenderFailed {
                detail: format!("OpenClipboard: {}", error.code().0),
            })?;
            Ok(Self)
        }
    }

    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            // SAFETY: balanced with a successful `OpenClipboard`.
            let _ = unsafe { CloseClipboard() };
        }
    }

    struct GlobalLockGuard(HGLOBAL);

    impl Drop for GlobalLockGuard {
        fn drop(&mut self) {
            // SAFETY: balanced with a successful `GlobalLock`.
            let _ = unsafe { GlobalUnlock(self.0) };
        }
    }

    pub(super) fn read_text() -> Result<Option<String>, UiBackendError> {
        let _guard = ClipboardGuard::open()?;
        // SAFETY: clipboard is open for the duration of `_guard`.
        let Ok(handle) = (unsafe { GetClipboardData(CF_UNICODETEXT) }) else {
            return Ok(None);
        };
        if handle.0 == 0 {
            return Ok(None);
        }
        let hglobal = HGLOBAL(handle.0 as *mut core::ffi::c_void);
        // SAFETY: `hglobal` is owned by the clipboard while locked.
        let ptr = unsafe { GlobalLock(hglobal) }.cast::<u16>();
        if ptr.is_null() {
            return Ok(None);
        }
        let _lock = GlobalLockGuard(hglobal);
        // Bound scan to avoid reading unbounded memory if a foreign app wrote
        // malformed data without a NUL terminator.
        let max_units = MAX_TEXT_BYTES / 2 + 2;
        let mut len = 0usize;
        while len < max_units {
            // SAFETY: `ptr` is valid for reading up to the NUL terminator within the clipboard object.
            let unit = unsafe { *ptr.add(len) };
            if unit == 0 {
                break;
            }
            len += 1;
        }
        if len >= max_units {
            return Err(UiBackendError::Limit {
                which: "clipboard-bytes",
            });
        }
        // SAFETY: slice covers `len` initialized UTF-16 code units before the NUL.
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        let text = String::from_utf16_lossy(slice);
        if text.len() > MAX_TEXT_BYTES {
            return Err(UiBackendError::Limit {
                which: "clipboard-bytes",
            });
        }
        Ok(Some(text))
    }

    pub(super) fn write_text(text: &str) -> Result<(), UiBackendError> {
        let _guard = ClipboardGuard::open()?;
        let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            utf16
                .len()
                .checked_mul(std::mem::size_of::<u16>())
                .ok_or(UiBackendError::Limit {
                    which: "clipboard-bytes",
                })?;
        // SAFETY: allocates a movable global memory block for `SetClipboardData`.
        let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }.map_err(|error| {
            UiBackendError::RenderFailed {
                detail: format!("GlobalAlloc: {}", error.code().0),
            }
        })?;
        // SAFETY: `hglobal` was just allocated by `GlobalAlloc` with `bytes` capacity.
        let ptr = unsafe { GlobalLock(hglobal) }.cast::<u16>();
        if ptr.is_null() {
            // SAFETY: ownership not transferred to clipboard yet.
            let _ = unsafe { GlobalFree(hglobal) };
            return Err(UiBackendError::RenderFailed {
                detail: "GlobalLock returned null".to_owned(),
            });
        }
        // SAFETY: `ptr` points to `utf16.len()` writable `u16` elements.
        unsafe {
            std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
            let _ = GlobalUnlock(hglobal);
        }
        // SAFETY: clipboard is open for the duration of `_guard`.
        if let Err(error) = unsafe { EmptyClipboard() } {
            let _ = unsafe { GlobalFree(hglobal) };
            return Err(UiBackendError::RenderFailed {
                detail: format!("EmptyClipboard: {}", error.code().0),
            });
        }
        // SAFETY: on success, the clipboard takes ownership of `hglobal`.
        if let Err(error) = unsafe { SetClipboardData(CF_UNICODETEXT, HANDLE(hglobal.0 as isize)) }
        {
            let _ = unsafe { GlobalFree(hglobal) };
            return Err(UiBackendError::RenderFailed {
                detail: format!("SetClipboardData: {}", error.code().0),
            });
        }
        Ok(())
    }
}
