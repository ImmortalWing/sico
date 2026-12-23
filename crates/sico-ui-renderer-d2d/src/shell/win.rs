//! The Win32 window shell and event pump.
//!
//! This module is the **second** unsafe module in the crate (the renderer is
//! the first; ADR-0018 §1 keeps platform-specific unsafe code inside the
//! smallest isolated adapter and the shared core unsafe-free). It owns:
//!
//! - the window class registration (one class per process, via a `OnceLock`);
//! - the `HWND` lifecycle: `CreateWindowExW` / `DestroyWindow`, with the
//!   client area sized to the requested 96-DPI logical dimensions;
//! - the message pump: `PeekMessageW` + `TranslateMessage` +
//!   `DispatchMessageW`, pump-once and drain, mapping `WM_*` messages through
//!   [`translate`](crate::events::translate);
//! - the present path: a rendered frame is copied **verbatim** into a GDI DIB
//!   (`BITMAPV5HEADER` + `BI_BITFIELDS` + explicit BGRA masks — the exact DIB
//!   form the Direct2D renderer requires, measured in STEP-0338) and blitted
//!   into the window DC with `BitBlt`. The frame bytes are never recomputed.
//!
//! Safety model: the window state lives in a boxed [`ShellState`] whose
//! pointer is handed to the static `WndProc` through `GWLP_USERDATA`. The
//! `Box` is owned by [`WinShell`] and outlives the `HWND`; the `WndProc` only
//! runs on the creating thread while the `Box` is alive, and `WM_NCDESTROY`
//! nulls the pointer before the `Box` is freed. The queue is pre-allocated to
//! [`MAX_QUEUE_EVENTS`] and a push is rejected (and reported) before any new
//! allocation.

#![allow(clippy::cast_sign_loss)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::sync::OnceLock;

use windows::Win32::Foundation::{
    BOOL, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_FAILED, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Globalization::HIMC;
use windows::Win32::Graphics::Gdi::{
    BI_BITFIELDS, BITMAPINFO, BITMAPV5HEADER, BeginPaint, BitBlt, CreateCompatibleDC,
    CreateDIBSection, DIB_USAGE, DeleteDC, DeleteObject, EndPaint, GetDC, HBITMAP, HBRUSH, HDC,
    HGDIOBJ, PAINTSTRUCT, ReleaseDC, SRCCOPY, ScreenToClient, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_UNAWARE,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::Ime::{
    GCS_COMPSTR, GCS_RESULTSTR, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW,
    DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetClientRect, GetCursorPos,
    GetWindowLongPtrW, HICON, HMENU, IDC_ARROW, IMAGE_ICON, IsWindow, LR_DEFAULTSIZE,
    LR_LOADFROMFILE, LoadCursorW, LoadImageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE,
    PeekMessageW, PostMessageW, QS_ALLINPUT, RegisterClassW, SPI_GETCLIENTAREAANIMATION,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetWindowLongPtrW, SetWindowTextW, ShowWindow, SystemParametersInfoW, TranslateMessage,
    WINDOW_EX_STYLE, WM_APP, WM_CHAR, WM_CLOSE, WM_DROPFILES, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_PAINT,
    WM_QUIT, WM_RBUTTONDOWN, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows::core::PCWSTR;

use super::PresentationMode;
use crate::error::UiBackendError;
use crate::events::{MAX_QUEUE_EVENTS, RawMessage, WindowEvent, translate};
use crate::frame::Frame;

/// The registered window class name.
const CLASS_NAME: &str = "sico-ui-renderer-d2d-v0";

/// `LCS_sRGB` — the logical colour space of the DIB (same as the renderer).
const LCS_SRGB: u32 = 0x7352_4742;

/// `WM_MOUSELEAVE` (`winuser.h`, `0x02A3`) — paired with `TrackMouseEvent(TME_LEAVE)`.
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_IME_ENDCOMPOSITION: u32 = 0x010E;
const WM_IME_COMPOSITION: u32 = 0x010F;
const WM_LBUTTONDBLCLK_MSG: u32 = 0x0203;
const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const TRAY_ICON_ID: u32 = 1;

struct ImmContextGuard {
    hwnd: HWND,
    himc: HIMC,
}

impl Drop for ImmContextGuard {
    fn drop(&mut self) {
        if self.himc.0 != 0 {
            // SAFETY: balanced with a successful `ImmGetContext`.
            let _ = unsafe { ImmReleaseContext(self.hwnd, self.himc) };
        }
    }
}

struct DropHandleGuard(HDROP);

impl Drop for DropHandleGuard {
    fn drop(&mut self) {
        // SAFETY: balanced with a live `WM_DROPFILES` `HDROP`.
        unsafe { DragFinish(self.0) };
    }
}

unsafe fn read_ime_string(hwnd: HWND, himc: HIMC, flag: u32) -> Option<String> {
    let _ = hwnd;
    // SAFETY: queries byte length for the IME string.
    let byte_len = unsafe {
        ImmGetCompositionStringW(
            himc,
            windows::Win32::UI::Input::Ime::IME_COMPOSITION_STRING(flag),
            None,
            0,
        )
    };
    if byte_len <= 0 {
        return None;
    }
    let byte_len = byte_len as usize;
    if byte_len > crate::tree::MAX_TEXT_BYTES * 2 {
        return None;
    }
    let mut buf = vec![0u8; byte_len];
    let copied = unsafe {
        ImmGetCompositionStringW(
            himc,
            windows::Win32::UI::Input::Ime::IME_COMPOSITION_STRING(flag),
            Some(buf.as_mut_ptr().cast::<c_void>()),
            u32::try_from(byte_len).ok()?,
        )
    };
    if copied <= 0 {
        return None;
    }
    let units: Vec<u16> = buf[..(copied as usize).min(buf.len())]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let s = String::from_utf16_lossy(&units);
    if s.len() > crate::tree::MAX_TEXT_BYTES {
        None
    } else {
        Some(s)
    }
}

/// The boxed per-window state the `WndProc` mutates through `GWLP_USERDATA`.
struct ShellState {
    /// The bounded, pre-allocated delivered-event queue.
    queue: VecDeque<WindowEvent>,
    /// True when the queue cap was hit since the last drain.
    overflow: bool,
    /// The last known client size in 96-DPI logical pixels.
    client: (u32, u32),
    /// True once `WM_NCDESTROY` arrived (the window is gone).
    destroyed: bool,
    /// True once `TrackMouseEvent(TME_LEAVE)` has been armed for the current
    /// hover span; cleared on `WM_MOUSELEAVE`.
    tracking_leave: bool,
    /// The held GDI DIB used to present frames.
    ///
    /// Owned here so the static `WndProc` — which reaches this state through
    /// `GWLP_USERDATA`, not through [`WinShell`] — can re-present the cached
    /// frame on `WM_PAINT` without the guest calling `run()` again (audit item
    /// D3). [`WinShell`] reaches the DIB through this state; both live on the
    /// shell thread, so thread affinity is preserved. The DIB's raw `bits`
    /// pointer makes this state `!Send + !Sync`, which (together with the
    /// deliberate marker on [`WinShell`]) pins the shell's thread affinity even
    /// when no frame has been presented yet.
    dib: Option<Dib>,
}

impl ShellState {
    fn new() -> Self {
        Self {
            queue: VecDeque::with_capacity(MAX_QUEUE_EVENTS),
            overflow: false,
            client: (0, 0),
            destroyed: false,
            tracking_leave: false,
            dib: None,
        }
    }

    /// Queues one event, coalescing by kind and reporting an overflow instead
    /// of dropping an event silently (RFC-0052 §3: coalesce by kind, never
    /// drop silently into wrong delivery).
    fn push(&mut self, event: WindowEvent) {
        // `Closed` is terminal: once queued, later events carry no meaning
        // and are ignored, and a duplicate `Closed` coalesces to one.
        if matches!(event, WindowEvent::Closed) {
            if !self.queue.iter().any(|e| matches!(e, WindowEvent::Closed)) {
                if self.queue.len() >= MAX_QUEUE_EVENTS {
                    self.queue.pop_front();
                    self.overflow = true;
                }
                self.queue.push_back(event);
            }
            return;
        }
        if self.queue.iter().any(|e| matches!(e, WindowEvent::Closed)) {
            return;
        }
        // Coalesce consecutive pointer moves/leaves losslessly at the tail so
        // continuous pointer tracking never starves or overflows the bounded queue.
        if matches!(event, WindowEvent::PointerMoved { .. })
            && let Some(WindowEvent::PointerMoved { .. }) = self.queue.back()
        {
            if let Some(slot) = self.queue.back_mut() {
                *slot = event;
            }
            return;
        }
        if matches!(event, WindowEvent::PointerLeft)
            && matches!(self.queue.back(), Some(WindowEvent::PointerLeft))
        {
            return;
        }
        if self.queue.len() < MAX_QUEUE_EVENTS {
            self.queue.push_back(event);
            return;
        }
        match event {
            // A repaint request coalesces losslessly onto a pending one.
            WindowEvent::Paint => {
                if !self.queue.iter().any(|e| matches!(e, WindowEvent::Paint)) {
                    self.overflow = true;
                }
            }
            // A resize coalesces onto a pending one (latest size wins).
            WindowEvent::Resized { .. } => {
                if let Some(slot) = self
                    .queue
                    .iter_mut()
                    .find(|e| matches!(e, WindowEvent::Resized { .. }))
                {
                    *slot = event;
                } else {
                    self.overflow = true;
                }
            }
            WindowEvent::PointerMoved { .. } => {
                if let Some(slot) = self
                    .queue
                    .iter_mut()
                    .rfind(|e| matches!(e, WindowEvent::PointerMoved { .. }))
                {
                    *slot = event;
                } else {
                    self.overflow = true;
                }
            }
            WindowEvent::PointerLeft => {
                if !self
                    .queue
                    .iter()
                    .any(|e| matches!(e, WindowEvent::PointerLeft))
                {
                    self.overflow = true;
                }
            }
            // A click/release/key/char/wheel/focus-lost/right-click/IME/drop/tray/shortcut
            // cannot coalesce; a full queue is reported (never silent).
            WindowEvent::Clicked { .. }
            | WindowEvent::LeftButtonUp { .. }
            | WindowEvent::RightClicked { .. }
            | WindowEvent::KeyDown { .. }
            | WindowEvent::CharInput(_)
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::ImeCompose(_)
            | WindowEvent::ImeCommit(_)
            | WindowEvent::FilesDropped(_)
            | WindowEvent::TrayActivated
            | WindowEvent::ClipboardShortcut(_)
            | WindowEvent::FocusLost => {
                self.overflow = true;
            }
            WindowEvent::Closed => {}
        }
    }

    fn take_overflow(&mut self) -> bool {
        std::mem::take(&mut self.overflow)
    }

    /// Ensures a DIB of `width`×`height` exists, creating one if the held DIB
    /// has a different size.
    fn ensure_dib(
        &mut self,
        width: u32,
        height: u32,
        window_dc: HDC,
    ) -> Result<(), UiBackendError> {
        if let Some(dib) = &self.dib
            && dib.width == width
            && dib.height == height
        {
            return Ok(());
        }
        self.recreate_dib(width, height, window_dc)
    }

    /// Replaces the held DIB with a freshly created `width`×`height` one.
    fn recreate_dib(
        &mut self,
        width: u32,
        height: u32,
        window_dc: HDC,
    ) -> Result<(), UiBackendError> {
        self.dib = None;
        let mem_dc = unsafe { CreateCompatibleDC(window_dc) };
        if mem_dc.0 == 0 {
            return Err(UiBackendError::RenderFailed {
                detail: "CreateCompatibleDC returned a null DC".to_owned(),
            });
        }
        let info = BitmapInfoV5::new(
            i32::try_from(width).map_err(|_| UiBackendError::InvalidArgument {
                which: "frame-size",
            })?,
            i32::try_from(height).map_err(|_| UiBackendError::InvalidArgument {
                which: "frame-size",
            })?,
        );
        let bmi: *const BITMAPINFO = (&raw const info.header).cast::<BITMAPINFO>();
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap =
            unsafe { CreateDIBSection(mem_dc, bmi, DIB_USAGE(0), &raw mut bits, HANDLE(0), 0) };
        let bitmap = match bitmap {
            Ok(bitmap) => bitmap,
            Err(error) => {
                unsafe {
                    DeleteDC(mem_dc);
                }
                return Err(render_error("CreateDIBSection", &error));
            }
        };
        unsafe {
            SelectObject(mem_dc, HGDIOBJ(bitmap.0));
        }
        self.dib = Some(Dib {
            dc: mem_dc,
            bitmap,
            bits,
            width,
            height,
        });
        Ok(())
    }

    /// Blits the held DIB into `window_dc` verbatim (`SRCCOPY`), restoring the
    /// cached frame.
    ///
    /// This is the re-present path used by the `WndProc` on `WM_PAINT` (audit
    /// item D3): an uncovered or resized window is repainted immediately from
    /// the already-rendered DIB, without the guest calling `run()` again. When
    /// nothing has been presented yet (`dib` is `None`) it is a no-op success:
    /// the caller still validates the damaged region so `WM_PAINT` does not
    /// re-fire.
    fn blit_to(&self, window_dc: HDC) -> Result<(), UiBackendError> {
        let Some(dib) = &self.dib else {
            // No cached frame yet; nothing to restore, the caller validates.
            return Ok(());
        };
        // SAFETY: the DIB is alive and its `bits` buffer is `width*height*4`
        // bytes, which is exactly what `BitBlt` reads from it (`SRCCOPY`, no
        // scaling — the same verbatim present path as `present_frame_into`).
        unsafe {
            BitBlt(
                window_dc,
                0,
                0,
                i32::try_from(dib.width).map_err(|_| UiBackendError::InvalidArgument {
                    which: "frame-size",
                })?,
                i32::try_from(dib.height).map_err(|_| UiBackendError::InvalidArgument {
                    which: "frame-size",
                })?,
                dib.dc,
                0,
                0,
                SRCCOPY,
            )
            .map_err(|error| render_error("BitBlt", &error))
        }
    }

    /// Reads back the last presented frame from the held DIB.
    fn read_presented_frame(&self) -> Result<Frame, UiBackendError> {
        let dib = self.dib.as_ref().ok_or(UiBackendError::NoWindow)?;
        let byte_len = (dib.width as usize)
            .checked_mul(dib.height as usize)
            .and_then(|area| area.checked_mul(4))
            .ok_or(UiBackendError::RenderFailed {
                detail: "present frame size overflow".to_owned(),
            })?;
        // SAFETY: the DIB is alive and its `bits` buffer is `byte_len` bytes
        // (the exact payload a `Frame` of this size holds).
        let pixels =
            unsafe { std::slice::from_raw_parts(dib.bits.cast::<u8>(), byte_len).to_vec() };
        Frame::new(dib.width, dib.height, pixels)
            .map_err(|detail| UiBackendError::RenderFailed { detail })
    }
}

/// The held GDI DIB used to present frames.
struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut c_void,
    width: u32,
    height: u32,
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: the DC and the bitmap are owned here; the DC is deleted
        // first so the bitmap is no longer selected when it is deleted.
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(HGDIOBJ(self.bitmap.0));
        }
    }
}

/// The BGRA top-down DIB description (`BITMAPV5HEADER` + `BI_BITFIELDS`).
#[repr(C)]
struct BitmapInfoV5 {
    header: BITMAPV5HEADER,
    masks: [u32; 3],
}

impl BitmapInfoV5 {
    fn new(width: i32, height: i32) -> Self {
        let mut info = Self {
            header: BITMAPV5HEADER::default(),
            masks: [0x00FF_0000, 0x0000_FF00, 0x0000_00FF],
        };
        info.header.bV5Size =
            u32::try_from(std::mem::size_of::<BITMAPV5HEADER>()).expect("BITMAPV5HEADER fits u32");
        info.header.bV5Width = width;
        info.header.bV5Height = -height;
        info.header.bV5Planes = 1;
        info.header.bV5BitCount = 32;
        info.header.bV5Compression = BI_BITFIELDS;
        info.header.bV5RedMask = 0x00FF_0000;
        info.header.bV5GreenMask = 0x0000_FF00;
        info.header.bV5BlueMask = 0x0000_00FF;
        info.header.bV5AlphaMask = 0xFF00_0000;
        info.header.bV5CSType = LCS_SRGB;
        info
    }
}

fn render_error(stage: &str, error: &windows::core::Error) -> UiBackendError {
    UiBackendError::RenderFailed {
        detail: format!("{stage}: {}", error.code().0),
    }
}

/// Runs `body` against the live per-window state, if the window still has one.
fn with_state(hwnd: HWND, body: impl FnOnce(&mut ShellState)) {
    let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ShellState };
    if !state_ptr.is_null() {
        // SAFETY: the pointer was stored on `WM_NCCREATE` and points into the
        // `Box` owned by the `WinShell`; the `Box` is only freed after the
        // `HWND` is destroyed (the pointer is nulled on `WM_NCDESTROY` first),
        // so it is alive for the whole of this call on the creating thread.
        let state = unsafe { &mut *state_ptr };
        body(state);
    }
}

/// The static window procedure.
///
/// Every message is handled on the creating thread while the boxed
/// [`ShellState`] is alive; the pointer is nulled on `WM_NCDESTROY` before the
/// `Box` is freed.
#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
#[allow(clippy::too_many_lines)]
unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: this is the window procedure registered with the class. The
    // `HWND`, `WPARAM` and `LPARAM` come from the OS; the boxed state pointer
    // in `GWLP_USERDATA` (if any) is owned by the `WinShell` for the window's
    // whole lifetime and is nulled on `WM_NCDESTROY` before the `Box` is
    // freed, so every dereference below is valid on the creating thread.
    unsafe {
        match msg {
            WM_NCCREATE => {
                // `lParam` points to the `CREATESTRUCTW` whose `lpCreateParams`
                // is the boxed state pointer we passed to `CreateWindowExW`.
                let create = &*(lparam.0 as *const CREATESTRUCTW);
                let state_ptr = create.lpCreateParams.cast::<ShellState>();
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
                LRESULT(1)
            }
            WM_CLOSE => {
                with_state(hwnd, |state| state.push(WindowEvent::Closed));
                // `DefWindowProcW` turns `WM_CLOSE` into `DestroyWindow`, which
                // sends `WM_DESTROY` (→ `PostQuitMessage`) and `WM_NCDESTROY`.
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SIZE => {
                let width = low_word(lparam.0);
                let height = high_word(lparam.0);
                with_state(hwnd, |state| {
                    state.client = (width, height);
                    if let Some(event) = translate(RawMessage::Resize { width, height }) {
                        state.push(event);
                    }
                });
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_PAINT => {
                // Validate the damaged region so `WM_PAINT` does not re-fire.
                // `BeginPaint` returns the paint DC directly in the `windows`
                // 0.52 binding; a null DC means the begin failed.
                let mut ps = PAINTSTRUCT::default();
                let paint_dc = BeginPaint(hwnd, &raw mut ps);
                if paint_dc.0 != 0 {
                    // Re-present the held DIB into the paint DC so an
                    // uncovered or resized window restores the cached frame
                    // immediately, without the guest calling `run()` again
                    // (audit item D3). The blit runs between `BeginPaint` and
                    // `EndPaint`, while the paint DC is valid, and `EndPaint`
                    // below validates the region in the same step.
                    with_state(hwnd, |state| {
                        // A failed re-present is best-effort and intentionally
                        // not surfaced: a static `WndProc` has no typed error
                        // channel back to the caller, the region is still
                        // validated by `EndPaint` below, and the next
                        // invalidation/present restores the pixels (AGENTS §7:
                        // the failure is documented as ignorable here). When
                        // nothing has been presented yet, `blit_to` is a
                        // no-op and the region is simply validated.
                        let _ = state.blit_to(paint_dc);
                    });
                    // SAFETY: `EndPaint` pairs with a successful `BeginPaint`
                    // on the same window and `PAINTSTRUCT`; the returned paint
                    // DC is released by `EndPaint` (never released again here).
                    //
                    // The `EndPaint` result is intentionally ignored: it is
                    // the last step of the paint tear-down, there is no
                    // recovery action and no dereference follows, and the OS
                    // reclaims the paint state when the window is destroyed —
                    // an ignored result here cannot make a later use unsafe
                    // (STEP-0585 low (b), AGENTS §7).
                    let _ = EndPaint(hwnd, &raw const ps);
                } else {
                    // STEP-0585 low (b): a failed `BeginPaint` leaves no valid
                    // paint state, so `EndPaint` must NOT be called (an
                    // invalid `PAINTSTRUCT` is Win32 API misuse). The damaged
                    // region is not validated, so `WM_PAINT` may re-fire — the
                    // honest Win32 behaviour. The repaint need is still
                    // reported as a `Paint` event below.
                }
                with_state(hwnd, |state| state.push(WindowEvent::Paint));
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = i32::from(low_word(lparam.0) as u16 as i16);
                let y = i32::from(high_word(lparam.0) as u16 as i16);
                with_state(hwnd, |state| {
                    if let Some(event) = translate(RawMessage::LeftButtonDown { x, y }) {
                        state.push(event);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x = i32::from(low_word(lparam.0) as u16 as i16);
                let y = i32::from(high_word(lparam.0) as u16 as i16);
                with_state(hwnd, |state| {
                    if let Some(event) = translate(RawMessage::LeftButtonUp { x, y }) {
                        state.push(event);
                    }
                });
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                let x = i32::from(low_word(lparam.0) as u16 as i16);
                let y = i32::from(high_word(lparam.0) as u16 as i16);
                with_state(hwnd, |state| {
                    if let Some(event) = translate(RawMessage::RightButtonDown { x, y }) {
                        state.push(event);
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = i32::from(low_word(lparam.0) as u16 as i16);
                let y = i32::from(high_word(lparam.0) as u16 as i16);
                with_state(hwnd, |state| {
                    if !state.tracking_leave && cursor_in_client(hwnd) {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: u32::try_from(std::mem::size_of::<TRACKMOUSEEVENT>())
                                .unwrap_or(0),
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        if TrackMouseEvent(&raw mut tme).is_ok() {
                            state.tracking_leave = true;
                        }
                    }
                    if let Some(event) = translate(RawMessage::MouseMove { x, y }) {
                        state.push(event);
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_state(hwnd, |state| {
                    state.tracking_leave = false;
                    if let Some(event) = translate(RawMessage::MouseLeave) {
                        state.push(event);
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let shift = GetKeyState(0x10) < 0;
                let ctrl = GetKeyState(0x11) < 0;
                let vk = wparam.0 as u32;
                if ctrl && matches!(vk, 0x41 | 0x43 | 0x56 | 0x58) {
                    with_state(hwnd, |state| {
                        state.push(WindowEvent::ClipboardShortcut(vk as u8));
                    });
                    return LRESULT(0);
                }
                with_state(hwnd, |state| {
                    state.push(WindowEvent::KeyDown { key: vk, shift });
                });
                LRESULT(0)
            }
            WM_IME_COMPOSITION => {
                let flags = lparam.0 as u32;
                let himc = ImmGetContext(hwnd);
                if himc.0 != 0 {
                    let _guard = ImmContextGuard { hwnd, himc };
                    if (flags & GCS_RESULTSTR.0) != 0
                        && let Some(text) = read_ime_string(hwnd, himc, GCS_RESULTSTR.0)
                    {
                        with_state(hwnd, |state| {
                            if let Some(event) = translate(RawMessage::ImeCommit(text)) {
                                state.push(event);
                            }
                        });
                    }
                    if (flags & GCS_COMPSTR.0) != 0 {
                        let text = read_ime_string(hwnd, himc, GCS_COMPSTR.0).unwrap_or_default();
                        with_state(hwnd, |state| {
                            if let Some(event) = translate(RawMessage::ImeCompose(text)) {
                                state.push(event);
                            }
                        });
                    }
                }
                LRESULT(0)
            }
            WM_IME_ENDCOMPOSITION => {
                with_state(hwnd, |state| {
                    state.push(WindowEvent::ImeCompose(String::new()));
                });
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as isize);
                let _drop_guard = DropHandleGuard(hdrop);
                let count = DragQueryFileW(hdrop, u32::MAX, None) as usize;
                let capped = count.min(crate::tree::MAX_DROPPED_FILES);
                let mut paths = Vec::with_capacity(capped);
                for idx in 0..capped {
                    let len = DragQueryFileW(hdrop, idx as u32, None) as usize;
                    if len == 0 || len * 2 > crate::tree::MAX_TEXT_BYTES {
                        continue;
                    }
                    let mut buf = vec![0u16; len + 1];
                    let copied = DragQueryFileW(hdrop, idx as u32, Some(&mut buf)) as usize;
                    if copied > 0 {
                        let s = String::from_utf16_lossy(&buf[..copied.min(buf.len())]);
                        if s.len() <= crate::tree::MAX_TEXT_BYTES {
                            paths.push(s);
                        }
                    }
                }
                with_state(hwnd, |state| {
                    if let Some(event) = translate(RawMessage::FilesDropped(paths)) {
                        state.push(event);
                    }
                });
                LRESULT(0)
            }
            WM_TRAY_CALLBACK => {
                let inner = lparam.0 as u32;
                if inner == WM_LBUTTONDOWN || inner == WM_LBUTTONDBLCLK_MSG {
                    with_state(hwnd, |state| state.push(WindowEvent::TrayActivated));
                }
                LRESULT(0)
            }
            WM_CHAR => {
                with_state(hwnd, |state| {
                    if let Some(event) = translate(RawMessage::CharInput {
                        codepoint: wparam.0 as u32,
                    }) {
                        state.push(event);
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as u16) as i16;
                let mut pt = POINT {
                    x: i32::from(low_word(lparam.0) as u16 as i16),
                    y: i32::from(high_word(lparam.0) as u16 as i16),
                };
                let _ = ScreenToClient(hwnd, &raw mut pt);
                with_state(hwnd, |state| {
                    if let Some(event) = translate(RawMessage::MouseWheel {
                        x: pt.x,
                        y: pt.y,
                        delta,
                    }) {
                        state.push(event);
                    }
                });
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                with_state(hwnd, |state| state.push(WindowEvent::FocusLost));
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_NCDESTROY => {
                let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ShellState;
                if !state_ptr.is_null() {
                    // SAFETY: as above; the pointer is still valid here.
                    (*state_ptr).destroyed = true;
                }
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// The low 16 bits of a packed message `LPARAM`, as an unsigned width.
fn low_word(value: isize) -> u32 {
    (value as u64 & 0xFFFF) as u32
}

/// Returns true only when the live OS cursor is currently inside `hwnd`'s
/// client rect, preventing `TrackMouseEvent(TME_LEAVE)` from posting an
/// immediate synthetic `WM_MOUSELEAVE` on `PostMessageW` test injections.
unsafe fn cursor_in_client(hwnd: HWND) -> bool {
    let mut pt = POINT::default();
    let mut rect = RECT::default();
    unsafe {
        if GetCursorPos(&raw mut pt).is_err() || !ScreenToClient(hwnd, &raw mut pt).as_bool() {
            return false;
        }
        if GetClientRect(hwnd, &raw mut rect).is_err() {
            return false;
        }
    }
    pt.x >= rect.left && pt.x < rect.right && pt.y >= rect.top && pt.y < rect.bottom
}

/// The high 16 bits of a packed message `LPARAM`, as an unsigned height.
fn high_word(value: isize) -> u32 {
    ((value as u64 >> 16) & 0xFFFF) as u32
}

/// Registers the window class once per process.
fn register_class() -> Result<u16, UiBackendError> {
    static ATOM: OnceLock<Result<u16, ()>> = OnceLock::new();
    let atom = ATOM.get_or_init(register_class_inner);
    atom.as_ref()
        .map_err(|()| UiBackendError::RenderFailed {
            detail: "window-class-registration".to_owned(),
        })
        .copied()
}

fn load_window_icon() -> HICON {
    let Ok(exe) = std::env::current_exe() else {
        return HICON(0);
    };
    let Some(dir) = exe.parent() else {
        return HICON(0);
    };
    let candidates = [
        dir.join("sico-file.ico"),
        dir.join("..")
            .join("..")
            .join("assets")
            .join("desktop")
            .join("sico-file.ico"),
    ];
    for candidate in candidates {
        if !candidate.is_file() {
            continue;
        }
        let wide: Vec<u16> = candidate
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a live NUL-terminated UTF-16 path; `LoadImageW`
        // returns an `HICON` handle owned by the process window class when it
        // succeeds, and falls back to `HICON(0)` if missing or invalid.
        if let Ok(handle) = unsafe {
            LoadImageW(
                None,
                PCWSTR::from_raw(wide.as_ptr()),
                IMAGE_ICON,
                0,
                0,
                LR_LOADFROMFILE | LR_DEFAULTSIZE,
            )
        } {
            return HICON(handle.0);
        }
    }
    HICON(0)
}

fn register_class_inner() -> Result<u16, ()> {
    // SAFETY: every call below is a documented Win32 entry point.
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|_| ())?;
        let cursor = LoadCursorW(None, IDC_ARROW).map_err(|_| ())?;
        let class_name: Vec<u16> = CLASS_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: HINSTANCE(instance.0),
            hIcon: load_window_icon(),
            hCursor: cursor,
            hbrBackground: HBRUSH(0),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR::from_raw(class_name.as_ptr()),
        };
        let atom = RegisterClassW(&raw const class);
        if atom == 0 {
            return Err(());
        }
        Ok(atom)
    }
}

/// The native shell on Windows.
///
/// Thread affinity is a **deliberate** invariant (STEP-0585, from the
/// STEP-0577 independent safety review): a Win32 window's message pump must
/// run on the thread that created the window, so the shell must never cross a
/// thread. The `windows` 0.52 handle types (`HWND`, `HDC`, `HBITMAP`, ...)
/// are `pub struct(pub isize)` and are themselves `Send + Sync`, and the DIB
/// is owned by the per-window [`ShellState`] reached through `GWLP_USERDATA`
/// (audit item D3), so the affinity must **not** rest on an accidental field
/// alone. The DIB's raw `bits` pointer is one such field (it makes
/// [`ShellState`] — and therefore this shell — `!Send + !Sync` even before
/// any frame is presented), and a refactor that swaps the DIB to owned storage
/// would leave only the marker. [`PhantomData<*mut ()>`] is `!Send + !Sync`
/// and pins the invariant regardless of the DIB representation, and the test
/// module asserts both the pin and that a marker-free, owned-storage mirror
/// would be `Send + Sync`.
pub(crate) struct WinShell {
    hwnd: Option<HWND>,
    state: Option<Box<ShellState>>,
    quit: bool,
    mode: PresentationMode,
    reduced_motion: bool,
    tray_active: bool,
    /// Deliberate `!Send + !Sync` pin; never read, never leaves the thread.
    _not_send_sync: PhantomData<*mut ()>,
}

/// Converts a `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)` query result
/// into `reduced_motion`. Fail-safe accessible: `FALSE` or any Win32 failure
/// degrades to `reduced_motion = true` (ADR-0022 §Decision 3).
pub(crate) const fn reduced_motion_from_spi_result(result: Result<bool, ()>) -> bool {
    match result {
        Ok(enabled) => !enabled,
        Err(()) => true,
    }
}

fn query_reduced_motion() -> bool {
    let mut enabled = BOOL(0);
    // SAFETY: `enabled` is a live `BOOL` out-parameter of `u32`-aligned size
    // matching `SPI_GETCLIENTAREAANIMATION`.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    reduced_motion_from_spi_result(result.map(|()| enabled.as_bool()).map_err(|_| ()))
}

impl WinShell {
    pub(crate) fn new() -> Result<Self, UiBackendError> {
        Self::new_with_mode(PresentationMode::Headless)
    }

    pub(crate) fn new_with_mode(mode: PresentationMode) -> Result<Self, UiBackendError> {
        let _ = register_class()?;
        // Interactive live windows opt into Per-Monitor V2 DPI awareness so
        // Windows does not bitmap-stretch 96-DPI text on high-DPI displays.
        // Headless/offline modes stay DPI-unaware for deterministic 96-DPI
        // coordinate frames.
        let awareness = if mode == PresentationMode::Interactive {
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
        } else {
            DPI_AWARENESS_CONTEXT_UNAWARE
        };
        unsafe {
            let _ = SetProcessDpiAwarenessContext(awareness);
        }
        let reduced_motion = if mode == PresentationMode::Interactive {
            query_reduced_motion()
        } else {
            false
        };
        Ok(Self {
            hwnd: None,
            state: None,
            quit: false,
            mode,
            reduced_motion,
            tray_active: false,
            _not_send_sync: PhantomData,
        })
    }

    pub(crate) fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    pub(crate) fn set_reduced_motion_for_test(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        clippy::needless_pass_by_value
    )]
    pub(crate) fn post_raw_message_for_test(
        &self,
        message: RawMessage,
    ) -> Result<(), UiBackendError> {
        let hwnd = self.hwnd.ok_or(UiBackendError::NoWindow)?;
        let pack_point = |x: i32, y: i32| -> LPARAM {
            let lx = (i64::from(x) & 0xFFFF) as isize;
            let ly = ((i64::from(y) & 0xFFFF) << 16) as isize;
            LPARAM(lx | ly)
        };
        let (msg, wparam, lparam) = match message {
            RawMessage::Close => (WM_CLOSE, WPARAM(0), LPARAM(0)),
            RawMessage::Paint => (WM_PAINT, WPARAM(0), LPARAM(0)),
            RawMessage::LeftButtonDown { x, y } => (WM_LBUTTONDOWN, WPARAM(0), pack_point(x, y)),
            RawMessage::LeftButtonUp { x, y } => (WM_LBUTTONUP, WPARAM(0), pack_point(x, y)),
            RawMessage::MouseMove { x, y } => (WM_MOUSEMOVE, WPARAM(0), pack_point(x, y)),
            RawMessage::MouseLeave => (WM_MOUSELEAVE, WPARAM(0), LPARAM(0)),
            RawMessage::KeyDown { key, .. } => (WM_KEYDOWN, WPARAM(key as usize), LPARAM(0)),
            RawMessage::FocusLost => (WM_KILLFOCUS, WPARAM(0), LPARAM(0)),
            RawMessage::CharInput { codepoint } => (WM_CHAR, WPARAM(codepoint as usize), LPARAM(0)),
            RawMessage::MouseWheel { x, y, delta } => (
                WM_MOUSEWHEEL,
                WPARAM((u32::from(delta.cast_unsigned()) << 16) as usize),
                pack_point(x, y),
            ),
            RawMessage::RightButtonDown { x, y } => (WM_RBUTTONDOWN, WPARAM(0), pack_point(x, y)),
            RawMessage::TrayActivated => {
                (WM_TRAY_CALLBACK, WPARAM(0), LPARAM(WM_LBUTTONDOWN as isize))
            }
            RawMessage::Resize { .. }
            | RawMessage::ImeCompose(_)
            | RawMessage::ImeCommit(_)
            | RawMessage::FilesDropped(_)
            | RawMessage::ClipboardShortcut(_) => {
                return Err(UiBackendError::InvalidArgument {
                    which: "raw-message",
                });
            }
        };
        unsafe { PostMessageW(hwnd, msg, wparam, lparam) }
            .map_err(|error| render_error("PostMessageW", &error))
    }

    pub(crate) fn create_window(
        &mut self,
        title: &str,
        width: u32,
        height: u32,
    ) -> Result<(), UiBackendError> {
        if self.hwnd.is_some() {
            return Err(UiBackendError::WrongParentKind);
        }
        let atom = register_class()?;
        let instance = unsafe { GetModuleHandleW(None) }
            .map_err(|error| render_error("GetModuleHandleW", &error))?;
        let instance = HINSTANCE(instance.0);
        let class_name: Vec<u16> = CLASS_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let title_utf16: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        // Size the outer window so the client area is exactly width×height in
        // 96-DPI logical pixels.
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: i32::try_from(width).map_err(|_| UiBackendError::InvalidArgument {
                which: "window-size",
            })?,
            bottom: i32::try_from(height).map_err(|_| UiBackendError::InvalidArgument {
                which: "window-size",
            })?,
        };
        unsafe {
            AdjustWindowRectEx(
                &raw mut rect,
                WS_OVERLAPPEDWINDOW,
                false,
                WINDOW_EX_STYLE(0),
            )
        }
        .map_err(|error| render_error("AdjustWindowRectEx", &error))?;

        let mut state = Box::new(ShellState::new());
        let state_ptr: *mut ShellState = &raw mut *state;
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR::from_raw(class_name.as_ptr()),
                PCWSTR::from_raw(title_utf16.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                HWND::default(),
                HMENU::default(),
                instance,
                Some(state_ptr.cast::<c_void>()),
            )
        };
        if hwnd.0 == 0 {
            // A partially created window is destroyed by the OS (and its
            // `WM_NCDESTROY` nulls the user-data pointer), so the boxed state
            // is safe to drop here.
            return Err(UiBackendError::RenderFailed {
                detail: "CreateWindowExW returned a null handle".to_owned(),
            });
        }
        let _ = atom;
        self.state = Some(state);
        self.hwnd = Some(hwnd);
        if self.mode == PresentationMode::Interactive {
            unsafe {
                DragAcceptFiles(hwnd, true);
                ShowWindow(hwnd, SW_SHOW);
            }
        }
        Ok(())
    }

    pub(crate) fn pump_once(&mut self) -> Option<WindowEvent> {
        // Deliver a queued event first; only touch the OS queue when empty.
        if let Some(event) = self.state.as_mut().and_then(|s| s.queue.pop_front()) {
            return Some(event);
        }
        loop {
            let destroyed = self.state.as_ref().is_some_and(|s| s.destroyed);
            if destroyed {
                // The window is gone (`WM_CLOSE` → `DestroyWindow`). The
                // default `WM_DESTROY` handling posts `WM_QUIT`, which is
                // queued by now; peek it once (non-blocking) so the loop
                // terminates deterministically instead of spinning on the
                // destroyed flag and never observing `WM_QUIT`.
                let mut quit_msg = MSG::default();
                // SAFETY: `MSG` is a plain value; `PeekMessageW` fills it in.
                if unsafe { PeekMessageW(&raw mut quit_msg, None, 0, 0, PM_REMOVE) }.as_bool()
                    && quit_msg.message == WM_QUIT
                {
                    self.quit = true;
                }
                return None;
            }
            let mut msg = MSG::default();
            // SAFETY: `MSG` is a plain value; `PeekMessageW` fills it in.
            if !unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                return None;
            }
            if msg.message == WM_QUIT {
                self.quit = true;
                return None;
            }
            // SAFETY: the message is live and the dispatch delivers it to the
            // `WndProc`, which mutates the state through `GWLP_USERDATA`.
            unsafe {
                TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
            if let Some(event) = self.state.as_mut().and_then(|s| s.queue.pop_front()) {
                return Some(event);
            }
            if self
                .hwnd
                .is_some_and(|hwnd| unsafe { !IsWindow(hwnd).as_bool() })
            {
                self.hwnd = None;
            }
        }
    }

    /// Blocks the shell thread until a message is in its queue or the bounded
    /// `timeout_ms` deadline elapses, then pumps once and returns the next
    /// delivered event.
    ///
    /// The wait is `MsgWaitForMultipleObjects(0, NULL, false, timeout_ms,
    /// QS_ALLINPUT)` with **no** `MWMO_INPUTAVAILABLE`: `QS_ALLINPUT` matches
    /// every message kind the shell pumps — pointer input (`WM_LBUTTONDOWN`),
    /// lifecycle (`WM_CLOSE`, `WM_SIZE`, `WM_QUIT`) and paint (`WM_PAINT`) —
    /// so no posted message is missed while the thread sleeps. The thread
    /// sleeps (no busy-poll, no fixed timer); it wakes only on a real message
    /// or on the deadline. A `WAIT_TIMEOUT` is **not** an error: it is the
    /// bounded non-spinning wait completing with no event, and it is returned
    /// as `Ok(None)`.
    ///
    /// An already-delivered queued event is returned immediately without
    /// touching the OS queue (the same precedence [`Self::pump_once`] gives).
    ///
    /// # Errors
    ///
    /// Returns [`UiBackendError::RenderFailed`] when `MsgWaitForMultipleObjects`
    /// itself fails (the shell thread cannot block) — never a fabricated event.
    pub(crate) fn wait_pump(
        &mut self,
        timeout_ms: u32,
    ) -> Result<Option<WindowEvent>, UiBackendError> {
        // Deliver a queued event first; never block when one is already
        // pending (a wait is a wait for *new* input, not for a queued event).
        if let Some(event) = self.state.as_mut().and_then(|s| s.queue.pop_front()) {
            return Ok(Some(event));
        }
        let waited = unsafe { MsgWaitForMultipleObjects(None, false, timeout_ms, QS_ALLINPUT) };
        if waited == WAIT_FAILED {
            return Err(UiBackendError::RenderFailed {
                detail: "MsgWaitForMultipleObjects failed".to_owned(),
            });
        }
        if waited == WAIT_TIMEOUT {
            return Ok(None);
        }
        // A message is in the queue (or a message that was dispatched during
        // the wait produced a queued event). Pump once to deliver it.
        Ok(self.pump_once())
    }

    pub(crate) fn drain(&mut self, max_events: usize) -> (Vec<WindowEvent>, bool) {
        let mut events = Vec::new();
        for _ in 0..max_events {
            match self.pump_once() {
                Some(event) => events.push(event),
                None => break,
            }
        }
        let overflow = self.state.as_mut().is_some_and(|s| s.take_overflow());
        (events, overflow)
    }

    pub(crate) fn present_frame(&mut self, frame: &Frame) -> Result<(), UiBackendError> {
        let hwnd = self.hwnd.ok_or(UiBackendError::NoWindow)?;
        let window_dc = unsafe { GetDC(hwnd) };
        if window_dc.0 == 0 {
            return Err(UiBackendError::RenderFailed {
                detail: "GetDC returned a null DC".to_owned(),
            });
        }
        let result = self.present_frame_into(window_dc, frame);
        unsafe {
            ReleaseDC(hwnd, window_dc);
        }
        result
    }

    fn present_frame_into(&mut self, window_dc: HDC, frame: &Frame) -> Result<(), UiBackendError> {
        let state = self.state.as_mut().ok_or(UiBackendError::NoWindow)?;
        state.ensure_dib(frame.width(), frame.height(), window_dc)?;
        let dib = state.dib.as_ref().ok_or(UiBackendError::RenderFailed {
            detail: "present DIB missing".to_owned(),
        })?;
        let dib_dc = dib.dc;
        let bits = dib.bits;
        // SAFETY: the DIB is alive and its `bits` buffer is `width*height*4`
        // bytes, which matches the validated frame payload length exactly.
        unsafe {
            std::ptr::copy_nonoverlapping(
                frame.pixels().as_ptr(),
                bits.cast::<u8>(),
                frame.pixels().len(),
            );
            BitBlt(
                window_dc,
                0,
                0,
                i32::try_from(frame.width()).map_err(|_| UiBackendError::InvalidArgument {
                    which: "frame-size",
                })?,
                i32::try_from(frame.height()).map_err(|_| UiBackendError::InvalidArgument {
                    which: "frame-size",
                })?,
                dib_dc,
                0,
                0,
                SRCCOPY,
            )
            .map_err(|error| render_error("BitBlt", &error))
        }
    }

    pub(crate) fn read_presented_frame(&self) -> Result<Frame, UiBackendError> {
        self.state
            .as_ref()
            .ok_or(UiBackendError::NoWindow)?
            .read_presented_frame()
    }

    pub(crate) fn close(&self) -> Result<(), UiBackendError> {
        let hwnd = self.hwnd.ok_or(UiBackendError::NoWindow)?;
        unsafe { PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) }
            .map_err(|error| render_error("PostMessageW", &error))
    }

    pub(crate) fn should_quit(&self) -> bool {
        self.quit
    }

    pub(crate) fn client_size(&self) -> Result<(u32, u32), UiBackendError> {
        let hwnd = self.hwnd.ok_or(UiBackendError::NoWindow)?;
        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &raw mut rect) }
            .map_err(|error| render_error("GetClientRect", &error))?;
        Ok((
            u32::try_from(rect.right - rect.left).map_err(|_| UiBackendError::InvalidArgument {
                which: "window-size",
            })?,
            u32::try_from(rect.bottom - rect.top).map_err(|_| UiBackendError::InvalidArgument {
                which: "window-size",
            })?,
        ))
    }

    pub(crate) fn set_title(&mut self, title: &str) -> Result<(), UiBackendError> {
        let hwnd = self.hwnd.ok_or(UiBackendError::NoWindow)?;
        let utf16: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { SetWindowTextW(hwnd, PCWSTR::from_raw(utf16.as_ptr())) }
            .map_err(|error| render_error("SetWindowTextW", &error))
    }

    pub(crate) fn set_window_state(
        &mut self,
        state: super::WindowState,
    ) -> Result<(), UiBackendError> {
        let hwnd = self.hwnd.ok_or(UiBackendError::NoWindow)?;
        let cmd = match state {
            super::WindowState::Normal => SW_RESTORE,
            super::WindowState::Minimized => SW_MINIMIZE,
            super::WindowState::Maximized => SW_MAXIMIZE,
        };
        unsafe {
            let _ = ShowWindow(hwnd, cmd);
        }
        Ok(())
    }

    pub(crate) fn tray_set(&mut self, tooltip: &str) -> Result<(), UiBackendError> {
        let hwnd = self.hwnd.ok_or(UiBackendError::NoWindow)?;
        let mut tip = [0u16; 128];
        for (idx, unit) in tooltip.encode_utf16().take(127).enumerate() {
            tip[idx] = unit;
        }
        let nid = NOTIFYICONDATAW {
            cbSize: u32::try_from(std::mem::size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
            hWnd: hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: load_window_icon(),
            szTip: tip,
            ..Default::default()
        };
        let action = if self.tray_active {
            NIM_MODIFY
        } else {
            NIM_ADD
        };
        let ok = unsafe { Shell_NotifyIconW(action, &raw const nid).as_bool() };
        if !ok {
            return Err(UiBackendError::RenderFailed {
                detail: "Shell_NotifyIconW failed".to_owned(),
            });
        }
        self.tray_active = true;
        Ok(())
    }

    #[allow(clippy::unnecessary_wraps)]
    pub(crate) fn tray_clear(&mut self) -> Result<(), UiBackendError> {
        if !self.tray_active {
            return Ok(());
        }
        if let Some(hwnd) = self.hwnd {
            let nid = NOTIFYICONDATAW {
                cbSize: u32::try_from(std::mem::size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
                hWnd: hwnd,
                uID: TRAY_ICON_ID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &raw const nid);
            }
        }
        self.tray_active = false;
        Ok(())
    }

    pub(crate) fn destroy(&mut self) -> Result<(), UiBackendError> {
        let _ = self.tray_clear();
        let hwnd = self.hwnd.ok_or(UiBackendError::NoWindow)?;
        // SAFETY: `IsWindow` is a documented Win32 entry point.
        if unsafe { !IsWindow(hwnd).as_bool() } {
            // The window is already gone (the `WM_CLOSE` → `DestroyWindow`
            // path destroyed it and `WM_NCDESTROY` orphaned the boxed state);
            // destroy is idempotent, so clear the shell and report success
            // instead of double-destroying the handle. Dropping the boxed
            // state here tears down the held DIB (via `Dib::drop`) exactly
            // once.
            self.hwnd = None;
            self.state = None;
            return Ok(());
        }
        // On success, `DestroyWindow` synchronously sends `WM_DESTROY` and
        // `WM_NCDESTROY`, which nulls the `GWLP_USERDATA` pointer before the
        // boxed state below is freed. On failure the `?` returns early with
        // `self.hwnd` and `self.state` intact, so the boxed state stays alive
        // and still reachable through `GWLP_USERDATA` — a failed destroy
        // never frees memory a live window references (STEP-0585 low (a)).
        unsafe { DestroyWindow(hwnd) }.map_err(|error| render_error("DestroyWindow", &error))?;
        self.hwnd = None;
        // The `WM_NCDESTROY` has nulled the user-data pointer; the boxed state
        // is no longer reachable and can be freed here. Dropping it tears down
        // the held DIB (via `Dib::drop`) exactly once.
        self.state = None;
        Ok(())
    }
}

impl Drop for WinShell {
    fn drop(&mut self) {
        let _ = self.tray_clear();
        if let Some(hwnd) = self.hwnd {
            // SAFETY: guard against a handle the OS already destroyed; the
            // boxed state is still alive for a live window.
            let alive = unsafe { IsWindow(hwnd).as_bool() };
            if alive {
                // SAFETY: the handle is alive, so `DestroyWindow` is a
                // documented Win32 entry point on a live window.
                let destroyed = unsafe { DestroyWindow(hwnd) }.is_ok();
                if !destroyed {
                    // STEP-0585 low (a): the window survived the destroy
                    // request, but its `GWLP_USERDATA` still points into the
                    // boxed `ShellState`. `Drop` cannot return a typed error,
                    // so the boxed state is **deliberately leaked** (never
                    // freed) rather than released while a live window still
                    // references it — freeing it would leave `WndProc` with a
                    // dangling `GWLP_USERDATA` dereference (UB). A later
                    // `DestroyWindow` on the still-live window is the only
                    // correct teardown; leaking the small boxed state is the
                    // memory-safe choice. The boxed state owns the DIB (audit
                    // item D3), so the DIB is leaked together with it — the
                    // window must not be left referencing a freed DIB either.
                    // The handle is a plain owned value and drops normally.
                    std::mem::forget(self.state.take());
                }
            }
        }
    }
}

/// The process CPU time (user + kernel, in 100-ns `FILETIME` ticks) sampled
/// via `GetProcessTimes`.
///
/// This is the per-process measurement basis for the interactive idle-CPU
/// budget (ADR-0022 decision / M28 §6.2, RFC-0064 validation 3): an
/// interactive run's idle CPU is `(cpu_after - cpu_before) / wall_elapsed`,
/// measured **on the interactive process itself**, never inferred from
/// system-level idle (which other concurrent builds pollute — the tower's
/// M29 constraint). It is a read-only audit affordance; it is **not** part of
/// any guest-visible contract and never feeds a frame.
///
/// # Errors
///
/// Returns [`UiBackendError::RenderFailed`] when `GetProcessTimes` fails
/// (never a fabricated number).
pub(crate) fn process_cpu_ticks() -> Result<u128, UiBackendError> {
    let mut creation = windows::Win32::Foundation::FILETIME::default();
    let mut exit = windows::Win32::Foundation::FILETIME::default();
    let mut kernel = windows::Win32::Foundation::FILETIME::default();
    let mut user = windows::Win32::Foundation::FILETIME::default();
    // SAFETY: the process pseudo-handle is always valid and the four
    // `FILETIME` out-parameters are live for the duration of the call.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut creation,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
    }
    .map_err(|error| UiBackendError::RenderFailed {
        detail: format!("GetProcessTimes: {error}"),
    })?;
    let to_ticks = |t: windows::Win32::Foundation::FILETIME| {
        (u128::from(t.dwHighDateTime) << 32) | u128::from(t.dwLowDateTime)
    };
    Ok(to_ticks(kernel) + to_ticks(user))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clicked(index: usize) -> WindowEvent {
        WindowEvent::Clicked {
            x: i32::try_from(index).unwrap_or(0),
            y: i32::try_from(index).unwrap_or(0),
        }
    }

    #[test]
    fn a_full_queue_reports_an_overflow_instead_of_silently_dropping() {
        let mut state = ShellState::new();
        for index in 0..MAX_QUEUE_EVENTS {
            state.push(clicked(index));
            assert!(!state.overflow, "no overflow below the cap");
        }
        assert_eq!(state.queue.len(), MAX_QUEUE_EVENTS);
        // A point event cannot coalesce; the cap overrun is reported, never
        // dropped silently into a wrong delivery.
        state.push(clicked(MAX_QUEUE_EVENTS));
        assert!(state.overflow, "the overrun must be reported");
        assert_eq!(state.queue.len(), MAX_QUEUE_EVENTS);
        assert!(state.take_overflow());
        assert!(!state.overflow, "the overflow flag is one-shot");
    }

    #[test]
    fn a_paint_with_no_pending_paint_is_reported_not_silently_lost() {
        let mut state = ShellState::new();
        for index in 0..MAX_QUEUE_EVENTS {
            state.push(clicked(index));
        }
        state.push(WindowEvent::Paint);
        assert!(
            state.overflow,
            "a repaint with no pending paint is reported, not silently lost"
        );
        assert!(
            !state
                .queue
                .iter()
                .any(|event| matches!(event, WindowEvent::Paint)),
            "the dropped repaint is never silently added"
        );
    }

    #[test]
    fn a_paint_coalesces_losslessly_onto_a_pending_one() {
        let mut state = ShellState::new();
        state.push(WindowEvent::Paint);
        for index in 0..(MAX_QUEUE_EVENTS - 1) {
            state.push(clicked(index));
        }
        assert_eq!(state.queue.len(), MAX_QUEUE_EVENTS);
        // A second repaint with a pending Paint is coalesced losslessly.
        state.push(WindowEvent::Paint);
        assert!(!state.overflow, "a coalesced repaint is not an overflow");
        assert_eq!(
            state
                .queue
                .iter()
                .filter(|event| matches!(event, WindowEvent::Paint))
                .count(),
            1,
            "the queue holds exactly one Paint"
        );
    }

    #[test]
    fn a_resize_coalesces_onto_a_pending_one_latest_wins() {
        let mut state = ShellState::new();
        state.push(WindowEvent::Resized {
            width: 100,
            height: 50,
        });
        for index in 0..(MAX_QUEUE_EVENTS - 1) {
            state.push(clicked(index));
        }
        assert_eq!(state.queue.len(), MAX_QUEUE_EVENTS);
        state.push(WindowEvent::Resized {
            width: 200,
            height: 100,
        });
        assert!(!state.overflow, "a coalesced resize is not an overflow");
        assert!(
            state.queue.iter().any(|event| *event
                == WindowEvent::Resized {
                    width: 200,
                    height: 100
                }),
            "the latest size wins"
        );
    }

    #[test]
    fn closed_is_terminal_and_idempotent() {
        let mut state = ShellState::new();
        state.push(WindowEvent::Closed);
        state.push(WindowEvent::Closed);
        assert_eq!(
            state
                .queue
                .iter()
                .filter(|event| **event == WindowEvent::Closed)
                .count(),
            1,
            "a duplicate Closed coalesces to one"
        );
        // After Closed, later events carry no meaning and are ignored.
        state.push(WindowEvent::Paint);
        state.push(clicked(1));
        assert!(
            state
                .queue
                .iter()
                .all(|event| *event == WindowEvent::Closed),
            "no event after Closed is delivered"
        );
        assert!(!state.overflow);
    }

    /// Compile-time negative trait assertion: proves `$x` implements **neither**
    /// `Send` nor `Sync`.
    ///
    /// Hand-rolled `static_assertions`-style `assert_not_impl_any!` (no new
    /// dependency, STEP-0585): [`AmbiguousIfImpl`] has a blanket impl for every
    /// type at `A = ()` and a second impl for any type implementing the
    /// asserted trait at `A = Invalid`. If `$x` implements the asserted trait,
    /// `<T as AmbiguousIfImpl<_>>::some_item` has two candidate impls and the
    /// inference of `_` is ambiguous — a compile error. If it does **not**, only
    /// the blanket applies and the invocation compiles.
    macro_rules! assert_not_impl_any {
        ($x:ty: $($t:path),+ $(,)?) => {
            const _: fn() = || {
                trait AmbiguousIfImpl<A> {
                    fn some_item() {}
                }
                impl<T: ?Sized> AmbiguousIfImpl<()> for T {}
                $({
                    struct Invalid;
                    impl<T: ?Sized + $t> AmbiguousIfImpl<Invalid> for T {}
                })+
                let _ = <$x as AmbiguousIfImpl<_>>::some_item;
            };
        };
    }

    // Compile-time proof that `WinShell` is `!Send + !Sync`. If a refactor ever
    // makes it `Send` or `Sync`, this fails the build (STEP-0585).
    assert_not_impl_any!(WinShell: Send, Sync);

    /// The field set `ShellState` would have if a refactor swapped the DIB's
    /// raw `bits` pointer for owned storage (`Vec<u8>`). Every field is `Send + Sync`
    /// (the `windows` 0.52 handles are `pub struct(pub isize)` wrappers that are
    /// themselves `Send + Sync`), so this state mirror is `Send + Sync`.
    #[allow(dead_code)]
    struct ShellStateMarkerFreeMirror {
        queue: VecDeque<WindowEvent>,
        overflow: bool,
        client: (u32, u32),
        destroyed: bool,
        pixels: Option<Vec<u8>>,
    }

    /// The field set `WinShell` would have if a refactor swapped the DIB's raw
    /// `bits` pointer for owned storage (`Vec<u8>`/`usize`) **and** the
    /// deliberate `!Send + !Sync` marker were absent. Every field is `Send +
    /// Sync` (the `windows` 0.52 handles are `pub struct(pub isize)` wrappers
    /// that are themselves `Send + Sync`, and the mirrored state above is too),
    /// so this mirror is `Send + Sync` — exactly the silent soundness
    /// regression the STEP-0577 review flagged. It is the compile-time proof
    /// that the deliberate marker, not an accidental pointer field, carries the
    /// thread-affinity invariant once the DIB becomes owned storage. The fields
    /// are never read (the mirror is used only as a `Send + Sync` witness), so
    /// `dead_code` is allowed deliberately.
    #[allow(dead_code)]
    struct WinShellMarkerFreeMirror {
        hwnd: Option<HWND>,
        state: Option<Box<ShellStateMarkerFreeMirror>>,
        quit: bool,
    }

    /// Compile-time proof that `T` is `Send + Sync` (used only on the mirror).
    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn winshell_is_deliberately_not_send_sync() {
        // The real evidence is the `assert_not_impl_any!(WinShell: Send, Sync)`
        // invocation at module scope: a compile-time check that fails the build
        // if `WinShell` is `Send` or `Sync`. This test re-confirms the
        // deliberate marker is zero-sized (it must not cost a field).
        assert_eq!(std::mem::size_of::<PhantomData<*mut ()>>(), 0);
    }

    #[test]
    fn marker_free_refactor_mirror_would_be_send_sync() {
        // The mirror (owned DIB storage, no deliberate marker) is `Send + Sync`;
        // the real `WinShell` is `!Send + !Sync` (asserted above at compile
        // time). Together these prove the marker is the only thing keeping the
        // shell thread-affine, so a refactor cannot silently turn it `Send +
        // Sync` (STEP-0585).
        assert_send_sync::<WinShellMarkerFreeMirror>();
    }

    #[test]
    fn spi_reduced_motion_is_fail_safe_accessible() {
        assert!(!reduced_motion_from_spi_result(Ok(true)));
        assert!(reduced_motion_from_spi_result(Ok(false)));
        assert!(reduced_motion_from_spi_result(Err(())));
    }

    #[test]
    fn pointer_moves_and_leaves_coalesce_without_overflow() {
        let mut state = ShellState::new();
        for index in 0..1000 {
            state.push(WindowEvent::PointerMoved { x: index, y: index });
        }
        assert!(!state.overflow);
        assert_eq!(state.queue.len(), 1);
        assert_eq!(
            state.queue.front(),
            Some(&WindowEvent::PointerMoved { x: 999, y: 999 })
        );

        state.push(WindowEvent::PointerLeft);
        state.push(WindowEvent::PointerLeft);
        assert_eq!(state.queue.len(), 2);
        assert!(!state.overflow);
    }
}
