//! The Direct2D renderer.
//!
//! This module is one of the two unsafe modules in the crate (ADR-0018 §1:
//! the smallest isolated adapter owns all platform-specific unsafe code; the
//! shared core stays unsafe-free). The other is [`crate::shell`], which owns
//! the OS window; this module owns the offscreen frame.
//!
//! The v0 rendering path is offscreen and headless: a GDI DIB is created
//! with an explicit BGRA channel layout, bound to a Direct2D DC render
//! target, and read back after `EndDraw`. That is what makes a frame a pure
//! function of the UI tree plus the frozen token table, and therefore
//! hashable byte-stably (ADR-0018 §3).
//!
//! # Layout is the hit-testing layout (the D2 unification)
//!
//! The rectangles this renderer draws are **not** computed here. They come
//! from [`crate::layout::compute`], the same deterministic layout the runner
//! uses to hit-test a click (STEP-0592): node widths are the frozen token
//! proxy (one `BODY_SIZE` em per UTF-16 code unit), not DirectWrite glyph
//! metrics, and containers get their true content extent with the root
//! covering the whole client area. DirectWrite glyph metrics are
//! host-dependent, so a separate renderer-local measurement would diverge the
//! drawn rectangles from the hit-tested rectangles (the D2 defect); the single
//! shared pass makes the rectangles drawn exactly the rectangles hit-tested
//! and keeps both cross-machine identical.
//!
//! Two facts were measured on the evidence host and are load-bearing:
//!
//! - the DIB must be a `BITMAPV5HEADER` with `BI_BITFIELDS` and explicit
//!   BGRA masks; a plain `BI_RGB` 32-bpp DIB is rejected;
//! - the render target must be `B8G8R8A8_UNORM` / `PREMULTIPLIED`; the
//!   `UNKNOWN` pixel format is rejected with `D2D_ERR_UNSUPPORTED_PIXEL_FORMAT`.

// The layout math casts small bounded values (client size ≤ 16 384, image
// dimensions and progress fractions well under 2^32) to `f32`/`u32`; the
// values are exactly representable or the truncation is impossible in range,
// so the pedantic cast lints are noise here. These allows are behaviour-
// neutral and do not change the frozen frame corpus.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use std::cell::RefCell;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct2D::{
    Common::{
        D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
        D2D1_PIXEL_FORMAT,
    },
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1Geometry, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_BITFIELDS, BITMAPINFO, BITMAPV5HEADER, CreateCompatibleDC, CreateDIBSection, DIB_USAGE,
    DeleteDC, DeleteObject, HDC, HGDIOBJ, SelectObject,
};
use windows::core::{ComInterface, PCWSTR};

use crate::error::UiBackendError;
use crate::frame::Frame;
use crate::layout::Layout;
use crate::presentation::{PresentationOverlay, lerp_rgb, popup_rects};
use crate::tokens::{self, TextRole};
use crate::tree::{ButtonRole, NodeKind, UiTree};

/// `LCS_sRGB` — the logical colour space of the DIB.
const LCS_SRGB: u32 = 0x7352_4742;

/// The laid-out rectangle of one node.
#[derive(Clone, Copy, Debug)]
struct LayoutBox {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl LayoutBox {
    fn from_rect(rect: crate::layout::Rect) -> Self {
        Self {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        }
    }

    fn to_rect(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.width,
            bottom: self.y + self.height,
        }
    }
}

/// The four DirectWrite text formats of the frozen type ramp, prebuilt for
/// both leading and centred alignment so drawing never mutates a shared COM
/// `IDWriteTextFormat` instance.
///
/// The formats are used only to **draw** text; no glyph measurement from them
/// feeds the layout. Layout widths come from the deterministic token-proxy in
/// [`crate::layout`] (one `BODY_SIZE` em per UTF-16 code unit), which is the
/// single source of truth shared with hit-testing — DirectWrite metrics are
/// host-dependent and would diverge the drawn rectangles from the hit-tested
/// ones (the D2 defect this module now no longer has).
struct TextFormats {
    caption_leading: IDWriteTextFormat,
    caption_center: IDWriteTextFormat,
    body_leading: IDWriteTextFormat,
    body_center: IDWriteTextFormat,
    subtitle_leading: IDWriteTextFormat,
    subtitle_center: IDWriteTextFormat,
    title_leading: IDWriteTextFormat,
    title_center: IDWriteTextFormat,
}

impl TextFormats {
    fn new() -> Result<Self, UiBackendError> {
        // SAFETY: DirectWrite's shared factory is a process-wide singleton
        // and every call below is a documented COM entry point.
        unsafe {
            let dwrite = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|error| render_error("DWriteCreateFactory", &error))?;
            Ok(Self {
                caption_leading: Self::format(&dwrite, TextRole::Caption, false)?,
                caption_center: Self::format(&dwrite, TextRole::Caption, true)?,
                body_leading: Self::format(&dwrite, TextRole::Body, false)?,
                body_center: Self::format(&dwrite, TextRole::Body, true)?,
                subtitle_leading: Self::format(&dwrite, TextRole::Subtitle, false)?,
                subtitle_center: Self::format(&dwrite, TextRole::Subtitle, true)?,
                title_leading: Self::format(&dwrite, TextRole::Title, false)?,
                title_center: Self::format(&dwrite, TextRole::Title, true)?,
            })
        }
    }

    unsafe fn format(
        dwrite: &IDWriteFactory,
        role: TextRole,
        centered: bool,
    ) -> Result<IDWriteTextFormat, UiBackendError> {
        let family: Vec<u16> = tokens::typography::FONT_FAMILY
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let locale: Vec<u16> = tokens::typography::LOCALE
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: the factory is live, the strings are NUL-terminated UTF-16
        // buffers that outlive the call, and the returned format is owned.
        let format = unsafe {
            dwrite
                .CreateTextFormat(
                    PCWSTR::from_raw(family.as_ptr()),
                    None::<&IDWriteFontCollection>,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    role.size(),
                    PCWSTR::from_raw(locale.as_ptr()),
                )
                .map_err(|error| render_error("CreateTextFormat", &error))?
        };
        // SAFETY: the format is live and never mutated after construction.
        unsafe {
            format
                .SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
                .map_err(|error| render_error("SetWordWrapping", &error))?;
            format
                .SetTextAlignment(if centered {
                    DWRITE_TEXT_ALIGNMENT_CENTER
                } else {
                    DWRITE_TEXT_ALIGNMENT_LEADING
                })
                .map_err(|error| render_error("SetTextAlignment", &error))?;
            format
                .SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)
                .map_err(|error| render_error("SetParagraphAlignment", &error))?;
        }
        Ok(format)
    }

    fn format_for(&self, role: TextRole, centered: bool) -> &IDWriteTextFormat {
        match (role, centered) {
            (TextRole::Caption, false) => &self.caption_leading,
            (TextRole::Caption, true) => &self.caption_center,
            (TextRole::Body, false) => &self.body_leading,
            (TextRole::Body, true) => &self.body_center,
            (TextRole::Subtitle, false) => &self.subtitle_leading,
            (TextRole::Subtitle, true) => &self.subtitle_center,
            (TextRole::Title, false) => &self.title_leading,
            (TextRole::Title, true) => &self.title_center,
        }
    }
}

/// Prebuilt solid-colour brushes for the frozen token palette, owned by the
/// persistent render target so drawing a tree performs zero brush COM
/// allocations per node.
struct PaletteBrushes {
    palette: crate::theme::ThemePalette,
    text_primary: ID2D1SolidColorBrush,
    text_secondary: ID2D1SolidColorBrush,
    text_on_accent: ID2D1SolidColorBrush,
    accent: ID2D1SolidColorBrush,
    accent_border: ID2D1SolidColorBrush,
    control_fill: ID2D1SolidColorBrush,
    control_border: ID2D1SolidColorBrush,
    border_strong: ID2D1SolidColorBrush,
    surface_subtle: ID2D1SolidColorBrush,
    image_placeholder: ID2D1SolidColorBrush,
    progress_track: ID2D1SolidColorBrush,
}

impl PaletteBrushes {
    fn new(
        render_target: &ID2D1RenderTarget,
        palette: crate::theme::ThemePalette,
    ) -> Result<Self, UiBackendError> {
        Ok(Self {
            text_primary: solid_brush(render_target, palette.text_primary)?,
            text_secondary: solid_brush(render_target, palette.text_secondary)?,
            text_on_accent: solid_brush(render_target, palette.text_on_accent)?,
            accent: solid_brush(render_target, palette.accent)?,
            accent_border: solid_brush(render_target, palette.accent_border)?,
            control_fill: solid_brush(render_target, palette.surface)?,
            control_border: solid_brush(render_target, palette.control_border)?,
            border_strong: solid_brush(render_target, palette.border_strong)?,
            surface_subtle: solid_brush(render_target, palette.surface_subtle)?,
            image_placeholder: solid_brush(render_target, palette.surface_subtle)?,
            progress_track: solid_brush(render_target, palette.surface_subtle)?,
            palette,
        })
    }
}

fn render_error(stage: &str, error: &windows::core::Error) -> UiBackendError {
    UiBackendError::RenderFailed {
        detail: format!("{stage}: {}", error.code().0),
    }
}

fn color(rgb: u32) -> D2D1_COLOR_F {
    let (red, green, blue, alpha) = tokens::to_color_f(rgb);
    D2D1_COLOR_F {
        r: red,
        g: green,
        b: blue,
        a: alpha,
    }
}

/// The BGRA DIB description the Direct2D DC render target accepts.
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
        info.header.bV5Size = std::mem::size_of::<BITMAPV5HEADER>() as u32;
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

/// Owned offscreen GDI DIB surface reused across frames of the same client
/// size.
///
/// The memory DC, the DIB section bitmap and the previously selected object
/// are owned here; `Drop` restores the previous object, then deletes the
/// bitmap, then the DC. Restoring first means the bitmap is no longer selected
/// when it is deleted (the ordering `shell/win.rs` `Dib::drop` documents), and
/// the DC is deleted last, after the bitmap is gone. Explicitly `!Send` and
/// `!Sync` because GDI handles and the raw pixel pointer are thread-local to
/// the single-threaded Direct2D context that owns them.
struct OffscreenSurface {
    width: u32,
    height: u32,
    dc: HDC,
    bitmap: HGDIOBJ,
    previous: HGDIOBJ,
    bits: *mut core::ffi::c_void,
    byte_len: usize,
    _not_send_sync: PhantomData<*mut ()>,
}

impl OffscreenSurface {
    fn new(width: u32, height: u32) -> Result<Self, UiBackendError> {
        let byte_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|area| area.checked_mul(4))
            .ok_or(UiBackendError::RenderFailed {
                detail: "frame size overflow".to_owned(),
            })?;
        // SAFETY: every GDI call below is a documented Windows entry point;
        // every partial-failure path releases previously acquired handles.
        unsafe {
            let dc = CreateCompatibleDC(HDC(0));
            if dc.0 == 0 {
                return Err(UiBackendError::RenderFailed {
                    detail: "CreateCompatibleDC returned a null DC".to_owned(),
                });
            }
            let info = BitmapInfoV5::new(width.cast_signed(), height.cast_signed());
            let bmi: *const BITMAPINFO = (&raw const info.header).cast::<BITMAPINFO>();
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(dc, bmi, DIB_USAGE(0), &raw mut bits, HANDLE(0), 0)
            {
                Ok(bitmap) => bitmap,
                Err(error) => {
                    let _ = DeleteDC(dc);
                    return Err(render_error("CreateDIBSection", &error));
                }
            };
            if bits.is_null() {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(dc);
                return Err(UiBackendError::RenderFailed {
                    detail: "CreateDIBSection returned a null pixel buffer".to_owned(),
                });
            }
            let previous = SelectObject(dc, HGDIOBJ(bitmap.0));
            if previous.0 == 0 {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(dc);
                return Err(UiBackendError::RenderFailed {
                    detail: "SelectObject failed to bind offscreen DIB".to_owned(),
                });
            }
            Ok(Self {
                width,
                height,
                dc,
                bitmap: HGDIOBJ(bitmap.0),
                previous,
                bits,
                byte_len,
                _not_send_sync: PhantomData,
            })
        }
    }

    fn pixels(&self) -> Vec<u8> {
        // SAFETY: `self.bits` points to the live DIB section owned by `self`
        // with exactly `self.byte_len` bytes (`width * height * 4`).
        unsafe { std::slice::from_raw_parts(self.bits.cast::<u8>(), self.byte_len).to_vec() }
    }
}

impl Drop for OffscreenSurface {
    fn drop(&mut self) {
        // SAFETY: the DC, the bitmap and the previously selected object are
        // owned here. The previous object is restored first so the bitmap is
        // no longer selected when it is deleted; the DC is deleted last.
        unsafe {
            // Restoring the original stock object during teardown has no
            // recovery path if GDI already invalidated the DC.
            let _ = SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Bounded LRU cache of uploaded Direct2D bitmaps owned by one persistent
/// render target so unchanged image previews do not re-upload up to 64 MiB of
/// BGRA8 pixels every frame.
const MAX_CACHED_BITMAPS: usize = 8;
const MAX_CACHED_BITMAP_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Eq, PartialEq)]
struct BitmapKey {
    width: u32,
    height: u32,
    digest: [u8; 32],
}

struct CachedBitmap {
    key: BitmapKey,
    byte_len: usize,
    bitmap: ID2D1Bitmap,
}

#[derive(Default)]
struct BitmapCache {
    entries: Vec<CachedBitmap>,
    total_bytes: usize,
}

impl BitmapCache {
    fn get_or_create(
        &mut self,
        render_target: &ID2D1RenderTarget,
        image: &crate::tree::ImageData,
    ) -> Result<ID2D1Bitmap, UiBackendError> {
        let width = u32::try_from(image.width).unwrap_or(u32::MAX);
        let height = u32::try_from(image.height).unwrap_or(u32::MAX);
        let key = BitmapKey {
            width,
            height,
            digest: image.digest(),
        };
        if let Some(position) = self.entries.iter().position(|entry| entry.key == key) {
            let entry = self.entries.remove(position);
            let bitmap = entry.bitmap.clone();
            self.entries.push(entry);
            return Ok(bitmap);
        }
        let properties = windows::Win32::Graphics::Direct2D::D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        // SAFETY: the pixel buffer is a live BGRA8 allocation whose length was
        // validated against the declared dimensions when it was attached.
        let bitmap = unsafe {
            render_target
                .CreateBitmap(
                    D2D_SIZE_U { width, height },
                    Some(image.pixels.as_ptr().cast::<core::ffi::c_void>()),
                    width * 4,
                    &raw const properties,
                )
                .map_err(|error| render_error("CreateBitmap", &error))?
        };
        let byte_len = image.pixels.len();
        while !self.entries.is_empty()
            && (self.entries.len() >= MAX_CACHED_BITMAPS
                || self.total_bytes.saturating_add(byte_len) > MAX_CACHED_BITMAP_BYTES)
        {
            let evicted = self.entries.remove(0);
            self.total_bytes = self.total_bytes.saturating_sub(evicted.byte_len);
        }
        if byte_len <= MAX_CACHED_BITMAP_BYTES {
            self.total_bytes = self.total_bytes.saturating_add(byte_len);
            self.entries.push(CachedBitmap {
                key,
                byte_len,
                bitmap: bitmap.clone(),
            });
        }
        Ok(bitmap)
    }
}

/// Thread-local persistent Direct2D / DirectWrite render context.
///
/// Reuses the single-threaded factory, prebuilt immutable text formats,
/// DC render target, frozen-palette brushes, bounded bitmap cache and
/// same-size offscreen DIB across frames while keeping every rendered frame a
/// pure function of `(tree, width, height)` (each frame binds the DC, clears
/// to `BACKGROUND`, redraws the full tree and reads back the DIB). Explicitly
/// `!Send` and `!Sync` because single-threaded Direct2D factories and GDI
/// surfaces are thread-affine.
struct D2dRenderContext {
    // Drop dependent resources (bitmaps, brushes, targets, GDI surface) before
    // the Direct2D/DirectWrite factories that created them.
    bitmaps: BitmapCache,
    brushes: PaletteBrushes,
    render_target: ID2D1RenderTarget,
    dc_target: ID2D1DCRenderTarget,
    surface: Option<OffscreenSurface>,
    formats: TextFormats,
    factory: ID2D1Factory,
    _not_send_sync: PhantomData<*mut ()>,
}

impl D2dRenderContext {
    fn new() -> Result<Self, UiBackendError> {
        let formats = TextFormats::new()?;
        // SAFETY: single-threaded Direct2D factory and DC render target are
        // created and kept on the current thread for the context's lifetime.
        unsafe {
            let factory =
                D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|error| render_error("D2D1CreateFactory", &error))?;
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let dc_target = factory
                .CreateDCRenderTarget(&raw const properties)
                .map_err(|error| render_error("CreateDCRenderTarget", &error))?;
            let render_target: ID2D1RenderTarget = dc_target
                .cast()
                .map_err(|error| render_error("ID2D1RenderTarget cast", &error))?;
            let palette = crate::theme::active_theme().resolve();
            let brushes = PaletteBrushes::new(&render_target, palette)?;
            Ok(Self {
                factory,
                formats,
                dc_target,
                render_target,
                brushes,
                bitmaps: BitmapCache::default(),
                surface: None,
                _not_send_sync: PhantomData,
            })
        }
    }

    fn ensure_surface(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<&OffscreenSurface, UiBackendError> {
        let needs_new = self
            .surface
            .as_ref()
            .is_none_or(|surface| surface.width != width || surface.height != height);
        if needs_new {
            // Drop the previous GDI DIB before allocating the new one so peak
            // GDI handle and pixel memory stay bounded.
            self.surface = None;
            self.surface = Some(OffscreenSurface::new(width, height)?);
        }
        self.surface.as_ref().ok_or(UiBackendError::RenderFailed {
            detail: "offscreen surface missing after allocation".to_owned(),
        })
    }

    #[cfg(test)]
    fn render(&mut self, tree: &UiTree, width: u32, height: u32) -> Result<Frame, UiBackendError> {
        self.render_with_overlay_and_theme(
            tree,
            width,
            height,
            &PresentationOverlay::default(),
            crate::theme::active_theme(),
        )
    }

    fn render_with_overlay_and_theme(
        &mut self,
        tree: &UiTree,
        width: u32,
        height: u32,
        overlay: &PresentationOverlay,
        desired_theme: crate::theme::ThemeSpec,
    ) -> Result<Frame, UiBackendError> {
        if self.brushes.palette.spec != desired_theme {
            self.brushes = PaletteBrushes::new(&self.render_target, desired_theme.resolve())?;
        }
        // Compute layout before entering BeginDraw so any refusal returns
        // cleanly without touching the render target state.
        let boxes = crate::layout::compute(tree, width, height)?;
        let dc = self.ensure_surface(width, height)?.dc;
        let bounds = RECT {
            left: 0,
            top: 0,
            right: width.cast_signed(),
            bottom: height.cast_signed(),
        };
        // SAFETY: `dc` is owned by `self.surface` for the full BindDC..EndDraw
        // span, and every COM object belongs to this single-threaded context.
        unsafe {
            self.dc_target
                .BindDC(dc, &raw const bounds)
                .map_err(|error| render_error("BindDC", &error))?;
            self.render_target
                .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.render_target.BeginDraw();
            self.render_target
                .Clear(Some(&color(self.brushes.palette.background)));

            if let Err(error) = draw_tree(
                tree,
                &self.render_target,
                &self.factory,
                &boxes,
                overlay,
                &self.formats,
                &self.brushes,
                &mut self.bitmaps,
            ) {
                let _ = self.render_target.EndDraw(None, None);
                return Err(error);
            }
            self.render_target
                .EndDraw(None, None)
                .map_err(|error| render_error("EndDraw", &error))?;
        }

        let pixels = self
            .surface
            .as_ref()
            .ok_or(UiBackendError::RenderFailed {
                detail: "offscreen surface missing after EndDraw".to_owned(),
            })?
            .pixels();
        Frame::new(width, height, pixels).map_err(|detail| UiBackendError::RenderFailed { detail })
    }
}

thread_local! {
    static RENDER_CONTEXT: RefCell<Option<D2dRenderContext>> = const { RefCell::new(None) };
}

/// Releases the thread-local Direct2D render context before process teardown.
pub(crate) fn clear_thread_context() {
    let _ = RENDER_CONTEXT.try_with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            *slot = None;
        }
    });
}

/// Renders one frame of the tree.
pub(crate) fn render_frame(
    tree: &UiTree,
    width: u32,
    height: u32,
) -> Result<Frame, UiBackendError> {
    render_frame_with_overlay(tree, width, height, &PresentationOverlay::default())
}

pub(crate) fn render_frame_with_overlay(
    tree: &UiTree,
    width: u32,
    height: u32,
    overlay: &PresentationOverlay,
) -> Result<Frame, UiBackendError> {
    render_frame_with_overlay_and_theme(tree, width, height, overlay, crate::theme::active_theme())
}

pub(crate) fn render_frame_with_overlay_and_theme(
    tree: &UiTree,
    width: u32,
    height: u32,
    overlay: &PresentationOverlay,
    theme: crate::theme::ThemeSpec,
) -> Result<Frame, UiBackendError> {
    RENDER_CONTEXT.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(D2dRenderContext::new()?);
        }
        let result = match slot.as_mut() {
            Some(ctx) => ctx.render_with_overlay_and_theme(tree, width, height, overlay, theme),
            None => Err(UiBackendError::RenderFailed {
                detail: "render context missing after initialization".to_owned(),
            }),
        };
        if result.is_err() {
            // Discard the cached context on any COM/GDI/device-lost error so
            // the next frame starts from a fresh factory, target and surface.
            *slot = None;
        }
        result
    })
}

/// Draws every node of the tree.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_tree(
    tree: &UiTree,
    render_target: &ID2D1RenderTarget,
    factory: &ID2D1Factory,
    boxes: &Layout,
    overlay: &PresentationOverlay,
    formats: &TextFormats,
    brushes: &PaletteBrushes,
    bitmaps: &mut BitmapCache,
) -> Result<(), UiBackendError> {
    if let Some(root) = tree.root() {
        draw_node(
            tree,
            root,
            render_target,
            factory,
            boxes,
            overlay,
            formats,
            brushes,
            bitmaps,
        )?;
    }
    if let Some(focused) = overlay.focused
        && let Some(rect) = boxes.rect(focused)
    {
        let fade = overlay.overlay_fade_t.clamp(0.0, 1.0);
        if fade > 0.0 {
            let ring = LayoutBox {
                x: rect.x - 2.0,
                y: rect.y - 2.0,
                width: rect.width + 4.0,
                height: rect.height + 4.0,
            };
            let ring_shape = rounded(ring, tokens::geometry::CORNER_RADIUS + 2.0);
            let fade_brush = if (fade - 1.0).abs() > f32::EPSILON {
                Some(solid_brush_rgba(
                    render_target,
                    brushes.palette.accent,
                    fade,
                )?)
            } else {
                None
            };
            let brush = fade_brush.as_ref().unwrap_or(&brushes.accent);
            unsafe {
                render_target.DrawRoundedRectangle(
                    &raw const ring_shape,
                    brush,
                    tokens::geometry::FOCUS_BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
    }
    if let Some(dropdown) = overlay.open_dropdown
        && let Some(node) = tree.node(dropdown)
    {
        let rects = popup_rects(tree, boxes, dropdown, overlay.dropdown_scroll);
        let expand = overlay.popup_expand_t.clamp(0.0, 1.0);
        let fade = overlay.overlay_fade_t.clamp(0.0, 1.0);
        if !rects.is_empty() && expand > 0.0 && fade > 0.0 {
            let first = rects[0].1;
            let last = rects[rects.len() - 1].1;
            let full_height = (last.y + last.height - first.y).max(0.0);
            let clip_rect = D2D_RECT_F {
                left: first.x - 1.0,
                top: first.y - 1.0,
                right: first.x + first.width + 1.0,
                bottom: first.y + full_height * expand + 1.0,
            };
            let (fill_brush, border_brush, text_brush) = if (fade - 1.0).abs() > f32::EPSILON {
                (
                    Some(solid_brush_rgba(
                        render_target,
                        brushes.palette.surface,
                        fade,
                    )?),
                    Some(solid_brush_rgba(
                        render_target,
                        brushes.palette.border_strong,
                        fade,
                    )?),
                    Some(solid_brush_rgba(
                        render_target,
                        brushes.palette.text_primary,
                        fade,
                    )?),
                )
            } else {
                (None, None, None)
            };
            let fill_ref = fill_brush.as_ref().unwrap_or(&brushes.control_fill);
            let border_ref = border_brush.as_ref().unwrap_or(&brushes.border_strong);
            let text_ref = text_brush.as_ref().unwrap_or(&brushes.text_primary);
            unsafe {
                render_target
                    .PushAxisAlignedClip(&raw const clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            for (index, rect) in rects {
                let box_ = LayoutBox::from_rect(rect);
                let shape = rounded(box_, tokens::geometry::CORNER_RADIUS);
                unsafe {
                    render_target.FillRoundedRectangle(&raw const shape, fill_ref);
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        border_ref,
                        tokens::geometry::BORDER_WIDTH,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
                if let Some(option) = node.options.get(index as usize) {
                    let text_box = LayoutBox {
                        x: box_.x + tokens::geometry::CONTROL_PADDING_H,
                        y: box_.y,
                        width: (box_.width - tokens::geometry::CONTROL_PADDING_H * 2.0).max(0.0),
                        height: box_.height,
                    };
                    draw_text(
                        render_target,
                        formats,
                        option,
                        TextRole::Body,
                        text_box,
                        text_ref,
                        false,
                    );
                }
            }
            unsafe {
                render_target.PopAxisAlignedClip();
            }
        }
    }
    Ok(())
}

fn control_state_t(overlay: &PresentationOverlay, handle: u64) -> f32 {
    let hover = if overlay.hovered == Some(handle) {
        overlay.hover_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let press = if overlay.pressed == Some(handle) {
        overlay.pressed_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    hover.max(press)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_node(
    tree: &UiTree,
    handle: u64,
    render_target: &ID2D1RenderTarget,
    factory: &ID2D1Factory,
    boxes: &Layout,
    overlay: &PresentationOverlay,
    formats: &TextFormats,
    brushes: &PaletteBrushes,
    bitmaps: &mut BitmapCache,
) -> Result<(), UiBackendError> {
    let Some(node) = tree.node(handle) else {
        return Ok(());
    };
    let Some(rect) = boxes.rect(handle) else {
        return Ok(());
    };
    let box_ = LayoutBox::from_rect(rect);
    match node.kind {
        NodeKind::Root | NodeKind::Column | NodeKind::Row => {}
        NodeKind::Card => {
            let shape = rounded(box_, tokens::geometry::PANEL_RADIUS);
            // SAFETY: `render_target` and brushes are live for this pass.
            unsafe {
                render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    &brushes.control_border,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
        NodeKind::Divider => {
            let rect = box_.to_rect();
            // SAFETY: `render_target` and `brushes.control_border` are live.
            unsafe {
                render_target.FillRectangle(&raw const rect, &brushes.control_border);
            }
        }
        NodeKind::Checkbox => {
            let size = 16.0;
            let indicator = LayoutBox {
                x: box_.x,
                y: box_.y + (box_.height - size) / 2.0,
                width: size,
                height: size,
            };
            let shape = rounded(indicator, tokens::geometry::CORNER_RADIUS);
            let state_t = if node.enabled && !node.checked {
                control_state_t(overlay, handle)
            } else {
                0.0
            };
            let transient_fill = if state_t > 0.0 {
                let rgb = lerp_rgb(
                    brushes.palette.surface,
                    brushes.palette.surface_subtle,
                    state_t,
                );
                Some(solid_brush(render_target, rgb)?)
            } else {
                None
            };
            let (fill, border) = if !node.enabled {
                (&brushes.surface_subtle, &brushes.border_strong)
            } else if node.checked {
                (&brushes.accent, &brushes.accent_border)
            } else {
                (
                    transient_fill.as_ref().unwrap_or(&brushes.control_fill),
                    &brushes.border_strong,
                )
            };
            unsafe {
                render_target.FillRoundedRectangle(&raw const shape, fill);
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    border,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
            let text_box = LayoutBox {
                x: box_.x + size + tokens::geometry::SPACE_2,
                y: box_.y,
                width: (box_.width - size - tokens::geometry::SPACE_2).max(0.0),
                height: box_.height,
            };
            let text_brush = if node.enabled {
                &brushes.text_primary
            } else {
                &brushes.text_secondary
            };
            draw_text(
                render_target,
                formats,
                &node.text,
                TextRole::Body,
                text_box,
                text_brush,
                false,
            );
        }
        NodeKind::Toggle => {
            let track_w = 36.0;
            let track_h = 20.0;
            let track = LayoutBox {
                x: box_.x,
                y: box_.y + (box_.height - track_h) / 2.0,
                width: track_w,
                height: track_h,
            };
            let track_shape = rounded(track, track_h / 2.0);
            let track_fill = if !node.enabled {
                &brushes.surface_subtle
            } else if node.checked {
                &brushes.accent
            } else {
                &brushes.progress_track
            };
            let knob_size = 14.0;
            let knob_x = if node.checked {
                track.x + track_w - knob_size - 3.0
            } else {
                track.x + 3.0
            };
            let knob = LayoutBox {
                x: knob_x,
                y: track.y + 3.0,
                width: knob_size,
                height: knob_size,
            };
            let knob_shape = rounded(knob, knob_size / 2.0);
            let state_t = if node.enabled {
                control_state_t(overlay, handle)
            } else {
                0.0
            };
            let transient_knob = if state_t > 0.0 {
                let rgb = lerp_rgb(
                    brushes.palette.surface,
                    brushes.palette.surface_subtle,
                    state_t,
                );
                Some(solid_brush(render_target, rgb)?)
            } else {
                None
            };
            let knob_fill = transient_knob.as_ref().unwrap_or(&brushes.control_fill);
            unsafe {
                render_target.FillRoundedRectangle(&raw const track_shape, track_fill);
                render_target.FillRoundedRectangle(&raw const knob_shape, knob_fill);
            }
            let text_box = LayoutBox {
                x: box_.x + track_w + tokens::geometry::SPACE_2,
                y: box_.y,
                width: (box_.width - track_w - tokens::geometry::SPACE_2).max(0.0),
                height: box_.height,
            };
            let text_brush = if node.enabled {
                &brushes.text_primary
            } else {
                &brushes.text_secondary
            };
            draw_text(
                render_target,
                formats,
                &node.text,
                TextRole::Body,
                text_box,
                text_brush,
                false,
            );
        }
        NodeKind::Slider => {
            let track_h = tokens::geometry::PROGRESS_HEIGHT;
            let track = LayoutBox {
                x: box_.x,
                y: box_.y + (box_.height - track_h) / 2.0,
                width: box_.width,
                height: track_h,
            };
            let track_shape = rounded(track, tokens::geometry::PROGRESS_RADIUS);
            let fraction = match node.slider_range {
                Some((min, max)) if max > min => {
                    ((node.slider_value - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
                }
                _ => 0.0,
            };
            let fill = LayoutBox {
                x: track.x,
                y: track.y,
                width: track.width * fraction,
                height: track_h,
            };
            let fill_shape = rounded(fill, tokens::geometry::PROGRESS_RADIUS);
            let knob_size = 14.0;
            let knob = LayoutBox {
                x: (track.x + track.width * fraction - knob_size / 2.0)
                    .clamp(track.x, (track.x + track.width - knob_size).max(track.x)),
                y: box_.y + (box_.height - knob_size) / 2.0,
                width: knob_size,
                height: knob_size,
            };
            let knob_shape = rounded(knob, knob_size / 2.0);
            let active_brush = if node.enabled {
                &brushes.accent
            } else {
                &brushes.border_strong
            };
            let state_t = if node.enabled {
                control_state_t(overlay, handle)
            } else {
                0.0
            };
            let transient_knob = if state_t > 0.0 {
                let rgb = lerp_rgb(
                    brushes.palette.surface,
                    brushes.palette.surface_subtle,
                    state_t,
                );
                Some(solid_brush(render_target, rgb)?)
            } else {
                None
            };
            let knob_fill = transient_knob.as_ref().unwrap_or(&brushes.control_fill);
            unsafe {
                render_target.FillRoundedRectangle(&raw const track_shape, &brushes.progress_track);
                render_target.FillRoundedRectangle(&raw const fill_shape, active_brush);
                render_target.FillRoundedRectangle(&raw const knob_shape, knob_fill);
                render_target.DrawRoundedRectangle(
                    &raw const knob_shape,
                    active_brush,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
        NodeKind::TextInput => {
            let shape = rounded(box_, tokens::geometry::CORNER_RADIUS);
            let state_t = if node.enabled {
                control_state_t(overlay, handle)
            } else {
                0.0
            };
            let transient_fill = if state_t > 0.0 {
                let rgb = lerp_rgb(
                    brushes.palette.surface,
                    brushes.palette.surface_subtle,
                    state_t,
                );
                Some(solid_brush(render_target, rgb)?)
            } else {
                None
            };
            let fill = if node.enabled {
                transient_fill.as_ref().unwrap_or(&brushes.control_fill)
            } else {
                &brushes.surface_subtle
            };
            unsafe {
                render_target.FillRoundedRectangle(&raw const shape, fill);
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    &brushes.border_strong,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
            let text_box = LayoutBox {
                x: box_.x + tokens::geometry::CONTROL_PADDING_H,
                y: box_.y,
                width: (box_.width - tokens::geometry::CONTROL_PADDING_H * 2.0).max(0.0),
                height: box_.height,
            };
            let (content, brush) = if node.text.is_empty() {
                (node.placeholder.as_str(), &brushes.text_secondary)
            } else if node.enabled {
                (node.text.as_str(), &brushes.text_primary)
            } else {
                (node.text.as_str(), &brushes.text_secondary)
            };
            draw_text(
                render_target,
                formats,
                content,
                TextRole::Body,
                text_box,
                brush,
                false,
            );
        }
        NodeKind::Scroll => {
            let shape = rounded(box_, tokens::geometry::PANEL_RADIUS);
            unsafe {
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    &brushes.control_border,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
        NodeKind::Tabs => {
            let bar = LayoutBox {
                x: box_.x,
                y: box_.y,
                width: box_.width,
                height: tokens::geometry::CONTROL_HEIGHT,
            };
            let rect = bar.to_rect();
            unsafe {
                render_target.FillRectangle(&raw const rect, &brushes.surface_subtle);
            }
            let count = node.children.len().max(1);
            #[allow(clippy::cast_precision_loss)]
            let seg_w = (bar.width / count as f32).max(1.0);
            for (index, child_handle) in node.children.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let seg_x = bar.x + seg_w * index as f32;
                let seg = LayoutBox {
                    x: seg_x,
                    y: bar.y,
                    width: if index + 1 == count {
                        (bar.x + bar.width - seg_x).max(1.0)
                    } else {
                        seg_w
                    },
                    height: bar.height,
                };
                let is_active = index == node.active_tab;
                if is_active {
                    let active_rect = seg.to_rect();
                    let indicator = D2D_RECT_F {
                        left: seg.x,
                        top: seg.y + seg.height - 2.0,
                        right: seg.x + seg.width,
                        bottom: seg.y + seg.height,
                    };
                    unsafe {
                        render_target.FillRectangle(&raw const active_rect, &brushes.control_fill);
                        render_target.FillRectangle(&raw const indicator, &brushes.accent);
                    }
                } else {
                    let bottom_line = D2D_RECT_F {
                        left: seg.x,
                        top: seg.y + seg.height - 1.0,
                        right: seg.x + seg.width,
                        bottom: seg.y + seg.height,
                    };
                    unsafe {
                        render_target
                            .FillRectangle(&raw const bottom_line, &brushes.control_border);
                    }
                }
                let label_owned;
                let label = match tree.node(*child_handle) {
                    Some(child) if !child.text.is_empty() => child.text.as_str(),
                    _ => {
                        label_owned = format!("Tab {}", index + 1);
                        label_owned.as_str()
                    }
                };
                let label_brush = if is_active {
                    &brushes.text_primary
                } else {
                    &brushes.text_secondary
                };
                draw_text(
                    render_target,
                    formats,
                    label,
                    TextRole::Body,
                    seg,
                    label_brush,
                    true,
                );
            }
        }
        NodeKind::Text => {
            draw_text(
                render_target,
                formats,
                &node.text,
                TextRole::Body,
                box_,
                &brushes.text_primary,
                false,
            );
        }
        NodeKind::Button => {
            let shape = rounded(box_, tokens::geometry::CORNER_RADIUS);
            let hover_t = if node.enabled && overlay.hovered == Some(handle) {
                overlay.hover_t.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let press_t = if node.enabled && overlay.pressed == Some(handle) {
                overlay.pressed_t.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let transient_fill = if !node.enabled {
                None
            } else if node.role == ButtonRole::Primary {
                if hover_t > 0.0 || press_t > 0.0 {
                    let hovered_rgb = lerp_rgb(
                        brushes.palette.accent,
                        brushes.palette.accent_hover,
                        hover_t,
                    );
                    let rgb = lerp_rgb(hovered_rgb, brushes.palette.accent_pressed, press_t);
                    Some(solid_brush(render_target, rgb)?)
                } else {
                    None
                }
            } else {
                let state_t = hover_t.max(press_t);
                if state_t > 0.0 {
                    let rgb = lerp_rgb(
                        tokens::color::CONTROL_FILL,
                        tokens::color::SURFACE_SUBTLE,
                        state_t,
                    );
                    Some(solid_brush(render_target, rgb)?)
                } else {
                    None
                }
            };
            let (fill, border, text) = if !node.enabled {
                (
                    &brushes.surface_subtle,
                    &brushes.border_strong,
                    &brushes.text_secondary,
                )
            } else if node.role == ButtonRole::Primary {
                (
                    transient_fill.as_ref().unwrap_or(&brushes.accent),
                    &brushes.accent_border,
                    &brushes.text_on_accent,
                )
            } else {
                (
                    transient_fill.as_ref().unwrap_or(&brushes.control_fill),
                    &brushes.border_strong,
                    &brushes.text_primary,
                )
            };
            // SAFETY: the rounded rectangle and prebuilt brushes are live
            // for the duration of the call.
            unsafe {
                render_target.FillRoundedRectangle(&raw const shape, fill);
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    border,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
            draw_text(
                render_target,
                formats,
                &node.text,
                TextRole::Body,
                box_,
                text,
                true,
            );
        }
        NodeKind::Dropdown => {
            let state_t = if node.enabled {
                control_state_t(overlay, handle)
            } else {
                0.0
            };
            let transient_fill = if state_t > 0.0 {
                let rgb = lerp_rgb(
                    brushes.palette.surface,
                    brushes.palette.surface_subtle,
                    state_t,
                );
                Some(solid_brush(render_target, rgb)?)
            } else {
                None
            };
            let fill = if node.enabled {
                transient_fill.as_ref().unwrap_or(&brushes.control_fill)
            } else {
                &brushes.surface_subtle
            };
            // SAFETY: as above.
            unsafe {
                render_target
                    .FillRoundedRectangle(&rounded(box_, tokens::geometry::CORNER_RADIUS), fill);
                render_target.DrawRoundedRectangle(
                    &rounded(box_, tokens::geometry::CORNER_RADIUS),
                    &brushes.border_strong,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
            let text_box = LayoutBox {
                x: box_.x + tokens::geometry::CONTROL_PADDING_H,
                y: box_.y,
                width: (box_.width - tokens::geometry::DROPDOWN_CHEVRON_WIDTH).max(0.0),
                height: box_.height,
            };
            let display_text = if node.text.is_empty() {
                node.options.first().map_or("", String::as_str)
            } else {
                node.text.as_str()
            };
            draw_text(
                render_target,
                formats,
                display_text,
                TextRole::Body,
                text_box,
                if node.enabled {
                    &brushes.text_primary
                } else {
                    &brushes.text_secondary
                },
                false,
            );
            draw_chevron(render_target, box_, &brushes.text_secondary);
        }
        NodeKind::ImagePreview => {
            draw_image_preview(
                render_target,
                factory,
                formats,
                bitmaps,
                box_,
                node,
                brushes,
            )?;
        }
        NodeKind::Progress => {
            let (done, of) = node.progress.unwrap_or((0, 1));
            let ratio = if of == 0 {
                0.0
            } else {
                (done as f32 / of as f32).clamp(0.0, 1.0)
            };
            // SAFETY: as above.
            unsafe {
                render_target.FillRoundedRectangle(
                    &rounded(box_, tokens::geometry::PROGRESS_RADIUS),
                    &brushes.progress_track,
                );
                if ratio > 0.0 {
                    let filled = LayoutBox {
                        width: box_.width * ratio,
                        ..box_
                    };
                    render_target.FillRoundedRectangle(
                        &rounded(filled, tokens::geometry::PROGRESS_RADIUS),
                        &brushes.accent,
                    );
                }
            }
        }
    }
    if node.kind == NodeKind::Scroll {
        let clip = box_.to_rect();
        // SAFETY: `render_target` is live and clip push/pop are balanced.
        unsafe {
            render_target.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        for &child in &node.children {
            draw_node(
                tree,
                child,
                render_target,
                factory,
                boxes,
                overlay,
                formats,
                brushes,
                bitmaps,
            )?;
        }
        unsafe {
            render_target.PopAxisAlignedClip();
        }
    } else if node.kind == NodeKind::Tabs {
        if let Some(&active) = node.children.get(node.active_tab) {
            draw_node(
                tree,
                active,
                render_target,
                factory,
                boxes,
                overlay,
                formats,
                brushes,
                bitmaps,
            )?;
        }
    } else {
        for &child in &node.children {
            draw_node(
                tree,
                child,
                render_target,
                factory,
                boxes,
                overlay,
                formats,
                brushes,
                bitmaps,
            )?;
        }
    }
    Ok(())
}

fn rounded(box_: LayoutBox, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: box_.to_rect(),
        radiusX: radius,
        radiusY: radius,
    }
}

fn solid_brush(
    render_target: &ID2D1RenderTarget,
    rgb: u32,
) -> Result<ID2D1SolidColorBrush, UiBackendError> {
    // SAFETY: the render target is live and the colour is a plain value.
    unsafe {
        render_target
            .CreateSolidColorBrush(&color(rgb), None)
            .map_err(|error| render_error("CreateSolidColorBrush", &error))
    }
}

fn solid_brush_rgba(
    render_target: &ID2D1RenderTarget,
    rgb: u32,
    alpha: f32,
) -> Result<ID2D1SolidColorBrush, UiBackendError> {
    let (red, green, blue, _) = tokens::to_color_f(rgb);
    let rgba = D2D1_COLOR_F {
        r: red,
        g: green,
        b: blue,
        a: alpha.clamp(0.0, 1.0),
    };
    // SAFETY: the render target is live and the colour is a plain value.
    unsafe {
        render_target
            .CreateSolidColorBrush(&raw const rgba, None)
            .map_err(|error| render_error("CreateSolidColorBrush", &error))
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    text: &str,
    role: TextRole,
    box_: LayoutBox,
    brush: &ID2D1SolidColorBrush,
    centered: bool,
) {
    if text.is_empty() {
        return;
    }
    let format = formats.format_for(role, centered);
    // SAFETY: the prebuilt format is immutable and live for the context's
    // lifetime.
    unsafe {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        render_target.DrawText(
            &utf16,
            format,
            &box_.to_rect(),
            brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn draw_chevron(render_target: &ID2D1RenderTarget, box_: LayoutBox, brush: &ID2D1SolidColorBrush) {
    let center_x = box_.x + box_.width
        - tokens::geometry::CONTROL_PADDING_H
        - tokens::geometry::DROPDOWN_CHEVRON_WIDTH / 2.0;
    let center_y = box_.y + box_.height / 2.0;
    let half = tokens::geometry::DROPDOWN_CHEVRON_WIDTH / 4.0;
    // SAFETY: both points are plain values and the brush is live.
    unsafe {
        render_target.DrawLine(
            D2D_POINT_2F {
                x: center_x - half,
                y: center_y - half / 2.0,
            },
            D2D_POINT_2F {
                x: center_x,
                y: center_y + half / 2.0,
            },
            brush,
            tokens::geometry::DROPDOWN_CHEVRON_STROKE,
            None::<&ID2D1StrokeStyle>,
        );
        render_target.DrawLine(
            D2D_POINT_2F {
                x: center_x,
                y: center_y + half / 2.0,
            },
            D2D_POINT_2F {
                x: center_x + half,
                y: center_y - half / 2.0,
            },
            brush,
            tokens::geometry::DROPDOWN_CHEVRON_STROKE,
            None::<&ID2D1StrokeStyle>,
        );
    }
}

/// The frozen empty-state caption of an image preview (Sico Prism DESIGN.md
/// §6.5). It is drawn with the existing [`TextRole::Caption`]; no new token is
/// introduced (STEP-0717).
const IMAGE_EMPTY_CAPTION: &str = "选择图片后在此预览";

/// Draws one image-preview node: the rounded placeholder, the clipped content
/// (the aspect-fit payload or the empty-state glyph + caption) and the 1px
/// rounded border (STEP-0717, DESIGN.md §6.5).
///
/// The panel is clipped to the 6px [`tokens::geometry::PANEL_RADIUS`] rounded
/// rectangle so no square corner of a payload that fills the box leaks outside
/// the rounded border.
fn draw_image_preview(
    render_target: &ID2D1RenderTarget,
    factory: &ID2D1Factory,
    formats: &TextFormats,
    bitmaps: &mut BitmapCache,
    box_: LayoutBox,
    node: &crate::tree::UiNode,
    brushes: &PaletteBrushes,
) -> Result<(), UiBackendError> {
    let panel = rounded(box_, tokens::geometry::PANEL_RADIUS);
    // SAFETY: the rounded rectangle and prebuilt brush are live for the
    // duration of the call.
    unsafe {
        render_target.FillRoundedRectangle(&raw const panel, &brushes.image_placeholder);
    }

    // Clip the content to the rounded panel. The mask geometry and the layer
    // are created per preview; both are bounded by the node-count budget. The
    // mask is released by hand after `PopLayer` (STEP-0717 review round 1)
    // because `D2D1_LAYER_PARAMETERS` has no `Drop` impl and would otherwise
    // leak one geometry per preview per frame.
    let (mask, layer) = unsafe {
        // SAFETY: `factory` and `render_target` are live for this frame and the
        // rounded rectangle is a plain value; the COM calls are documented
        // Direct2D entry points.
        (
            factory
                .CreateRoundedRectangleGeometry(&raw const panel)
                .map_err(|error| render_error("CreateRoundedRectangleGeometry", &error))?,
            render_target
                .CreateLayer(None)
                .map_err(|error| render_error("CreateLayer", &error))?,
        )
    };
    let mask = mask
        .cast::<ID2D1Geometry>()
        .map_err(|error| render_error("geometry cast", &error))?;
    let mut parameters = D2D1_LAYER_PARAMETERS {
        contentBounds: box_.to_rect(),
        geometricMask: ManuallyDrop::new(Some(mask)),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: 0.0,
            M32: 0.0,
        },
        opacity: 1.0,
        opacityBrush: ManuallyDrop::default(),
        layerOptions: D2D1_LAYER_OPTIONS_NONE,
    };
    // SAFETY: the mask, the layer and the parameters live for the
    // PushLayer..PopLayer span, and every draw call below uses prebuilt brushes
    // and plain values.
    let content: Result<(), UiBackendError> = unsafe {
        render_target.PushLayer(&raw const parameters, &layer);
        let result = if node
            .image
            .as_ref()
            .is_some_and(|image| !image.pixels.is_empty())
        {
            draw_image(render_target, bitmaps, box_, node)
        } else {
            draw_empty_image_preview(render_target, formats, box_, brushes);
            Ok(())
        };
        render_target.PopLayer();
        result
    };
    // `D2D1_LAYER_PARAMETERS` has no `Drop` impl, so `geometricMask` would leak
    // one geometry per preview per frame; release it by hand — after the layer
    // that referenced it — exactly once, including the `draw_image` error path
    // (`PopLayer` above always runs before the branch is returned).
    drop(layer);
    // SAFETY: releasing the mask geometry is a documented Direct2D entry point
    // and happens exactly once per preview per frame.
    unsafe {
        ManuallyDrop::drop(&mut parameters.geometricMask);
    }
    // SAFETY: as above.
    unsafe {
        render_target.DrawRoundedRectangle(
            &raw const panel,
            &brushes.border_strong,
            tokens::geometry::BORDER_WIDTH,
            None::<&ID2D1StrokeStyle>,
        );
    }
    content
}

/// Draws the empty state of an image preview: a placeholder glyph plus the
/// frozen caption `选择图片后在此预览` in the existing [`TextRole::Caption`].
///
/// The glyph is a small outlined picture frame with a sun and a mountain line,
/// drawn with existing primitives and tokens (no new token); the caption sits
/// bottom-aligned inside the box. Both are clipped to the rounded panel by the
/// caller.
fn draw_empty_image_preview(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
) {
    let caption_line = TextRole::Caption.line_height();
    let icon_zone_height = (box_.height - caption_line - 8.0).max(8.0);
    let icon_size = icon_zone_height.min(box_.width).clamp(12.0, 48.0);
    let center_x = box_.x + box_.width / 2.0;
    let icon_center_y = box_.y + icon_zone_height / 2.0;
    let frame_top = icon_center_y - icon_size * 0.36;
    let frame_bottom = icon_center_y + icon_size * 0.36;
    let frame_left = center_x - icon_size / 2.0;
    let frame_right = center_x + icon_size / 2.0;
    // SAFETY: every draw call uses a prebuilt brush and plain values.
    unsafe {
        render_target.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: frame_left,
                    top: frame_top,
                    right: frame_right,
                    bottom: frame_bottom,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &brushes.control_border,
            tokens::geometry::BORDER_WIDTH,
            None::<&ID2D1StrokeStyle>,
        );
        render_target.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: frame_left + icon_size * 0.22,
                    y: frame_top + icon_size * 0.22,
                },
                radiusX: icon_size * 0.07,
                radiusY: icon_size * 0.07,
            },
            &brushes.text_secondary,
        );
        render_target.DrawLine(
            D2D_POINT_2F {
                x: frame_left + icon_size * 0.12,
                y: frame_bottom - icon_size * 0.10,
            },
            D2D_POINT_2F {
                x: center_x,
                y: frame_top + icon_size * 0.24,
            },
            &brushes.text_secondary,
            tokens::geometry::BORDER_WIDTH,
            None::<&ID2D1StrokeStyle>,
        );
        render_target.DrawLine(
            D2D_POINT_2F {
                x: center_x,
                y: frame_top + icon_size * 0.24,
            },
            D2D_POINT_2F {
                x: frame_right - icon_size * 0.12,
                y: frame_bottom - icon_size * 0.10,
            },
            &brushes.text_secondary,
            tokens::geometry::BORDER_WIDTH,
            None::<&ID2D1StrokeStyle>,
        );
    }
    let caption_box = LayoutBox {
        x: box_.x,
        y: box_.y + box_.height - caption_line,
        width: box_.width,
        height: caption_line,
    };
    draw_text(
        render_target,
        formats,
        IMAGE_EMPTY_CAPTION,
        TextRole::Caption,
        caption_box,
        &brushes.text_secondary,
        true,
    );
}

/// The aspect-fit destination rectangle of a payload inside its declared box.
///
/// The scale is the single limiting factor of the two axes, so the payload is
/// never stretched: a wide payload fills the box width and letterboxes top and
/// bottom, a tall one fills the height and letterboxes left and right. The
/// result is centred on both axes (STEP-0717, DESIGN.md §6.5).
fn aspect_fit(box_: LayoutBox, width: u64, height: u64) -> LayoutBox {
    let payload_width = width as f32;
    let payload_height = height as f32;
    if payload_width <= 0.0 || payload_height <= 0.0 || box_.width <= 0.0 || box_.height <= 0.0 {
        return box_;
    }
    let scale = (box_.width / payload_width).min(box_.height / payload_height);
    let dest_width = payload_width * scale;
    let dest_height = payload_height * scale;
    LayoutBox {
        x: box_.x + (box_.width - dest_width) / 2.0,
        y: box_.y + (box_.height - dest_height) / 2.0,
        width: dest_width,
        height: dest_height,
    }
}

/// Draws one payload aspect-fit inside its declared preview box.
///
/// The destination is centred on both axes and never stretched; the letterbox
/// bands show the placeholder surface the caller already painted. Downscaling
/// uses [`D2D1_BITMAP_INTERPOLATION_MODE_LINEAR`], so the same tree renders
/// byte-identically in every process (a fixed interpolation mode, no random
/// source, STEP-0717).
fn draw_image(
    render_target: &ID2D1RenderTarget,
    bitmaps: &mut BitmapCache,
    box_: LayoutBox,
    node: &crate::tree::UiNode,
) -> Result<(), UiBackendError> {
    let Some(image) = node.image.as_ref() else {
        return Ok(());
    };
    if image.pixels.is_empty() {
        return Ok(());
    }
    let bitmap = bitmaps.get_or_create(render_target, image)?;
    let destination = aspect_fit(box_, image.width, image.height);
    // SAFETY: `bitmap` is owned by the live render target for this frame.
    unsafe {
        render_target.DrawBitmap(
            &bitmap,
            Some(&destination.to_rect()),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DESIGN.md §6.5 freezes the empty-state caption; the renderer must use
    /// exactly those bytes (STEP-0717 review round 1, P2-2).
    #[test]
    fn empty_caption_is_the_frozen_design_string() {
        assert_eq!(IMAGE_EMPTY_CAPTION, "选择图片后在此预览");
    }

    #[test]
    fn context_and_surface_are_explicitly_not_send_or_sync() {
        struct SendProbe<T: ?Sized>(PhantomData<T>);
        trait FallbackNotSend {
            const NOT_SEND: bool = true;
        }
        impl<T: ?Sized> FallbackNotSend for SendProbe<T> {}
        #[allow(dead_code)]
        impl<T: Send + ?Sized> SendProbe<T> {
            const NOT_SEND: bool = false;
        }

        struct SyncProbe<T: ?Sized>(PhantomData<T>);
        trait FallbackNotSync {
            const NOT_SYNC: bool = true;
        }
        impl<T: ?Sized> FallbackNotSync for SyncProbe<T> {}
        #[allow(dead_code)]
        impl<T: Sync + ?Sized> SyncProbe<T> {
            const NOT_SYNC: bool = false;
        }

        const {
            assert!(SendProbe::<D2dRenderContext>::NOT_SEND);
            assert!(SyncProbe::<D2dRenderContext>::NOT_SYNC);
            assert!(SendProbe::<OffscreenSurface>::NOT_SEND);
            assert!(SyncProbe::<OffscreenSurface>::NOT_SYNC);
        }
    }

    #[test]
    fn persistent_context_reuses_surface_and_preserves_byte_determinism()
    -> Result<(), UiBackendError> {
        let mut tree_a = UiTree::default();
        let root_a = tree_a.insert(NodeKind::Root, None)?;
        let col_a = tree_a.insert(NodeKind::Column, Some(root_a))?;
        let text_a = tree_a.insert(NodeKind::Text, Some(col_a))?;
        tree_a.set_text(text_a, "Leading label")?;
        let btn_a = tree_a.insert(NodeKind::Button, Some(col_a))?;
        tree_a.set_text(btn_a, "Centered")?;
        let prog_a = tree_a.insert(NodeKind::Progress, Some(col_a))?;
        tree_a.set_progress(prog_a, 3, 4)?;

        let mut tree_b = UiTree::default();
        let root_b = tree_b.insert(NodeKind::Root, None)?;
        let text_b = tree_b.insert(NodeKind::Text, Some(root_b))?;
        tree_b.set_text(text_b, "Different scene")?;

        // First render initializes the thread-local context and surface.
        let frame_a1 = render_frame(&tree_a, 320, 180)?;
        // Same size, same scene: reuses both context and DIB surface.
        let frame_a2 = render_frame(&tree_a, 320, 180)?;
        assert_eq!(frame_a1.pixels(), frame_a2.pixels());

        // Different size forces surface reallocation; switching back must still
        // produce byte-identical output with no stale pixels or alignment drift.
        let frame_b = render_frame(&tree_b, 240, 120)?;
        assert_eq!(frame_b.width(), 240);
        assert_eq!(frame_b.height(), 120);

        let frame_a3 = render_frame(&tree_a, 320, 180)?;
        assert_eq!(frame_a1.pixels(), frame_a3.pixels());

        // Fresh context built from scratch must match the reused context byte-for-byte.
        let mut fresh = D2dRenderContext::new()?;
        let frame_fresh = fresh.render(&tree_a, 320, 180)?;
        assert_eq!(frame_a1.pixels(), frame_fresh.pixels());
        Ok(())
    }

    #[test]
    fn bitmap_cache_reuses_entries_updates_on_change_and_enforces_bound()
    -> Result<(), UiBackendError> {
        let mut ctx = D2dRenderContext::new()?;
        let mut tree = UiTree::default();
        let root = tree.insert(NodeKind::Root, None)?;
        let img = tree.insert(NodeKind::ImagePreview, Some(root))?;
        tree.set_image_box(img, 2, 2)?;

        // Cloning the tree must share the underlying Arc<[u8]> pixel buffer
        // without copying.
        tree.set_image(img, 2, 2, vec![0xFF; 16])?;
        let cloned = tree.clone();
        let orig_ptr = tree
            .node(img)
            .and_then(|n| n.image.as_ref())
            .map(|i| i.pixels.as_ptr());
        let cloned_ptr = cloned
            .node(img)
            .and_then(|n| n.image.as_ref())
            .map(|i| i.pixels.as_ptr());
        assert_eq!(orig_ptr, cloned_ptr);

        // Two renders of the same image produce identical pixels and only one
        // cached bitmap entry.
        let frame1 = ctx.render(&tree, 120, 120)?;
        let frame2 = ctx.render(&tree, 120, 120)?;
        assert_eq!(frame1.pixels(), frame2.pixels());
        assert_eq!(ctx.bitmaps.entries.len(), 1);

        // Updating pixels inserts a new entry and changes the rendered output.
        tree.set_image(img, 2, 2, [0x20, 0x40, 0x80, 0xFF].repeat(4))?;
        let frame3 = ctx.render(&tree, 120, 120)?;
        assert_ne!(frame1.pixels(), frame3.pixels());
        assert_eq!(ctx.bitmaps.entries.len(), 2);

        // Rendering more distinct images than MAX_CACHED_BITMAPS stays bounded.
        for byte in 0u8..12 {
            tree.set_image(img, 2, 2, [byte, byte, byte, 0xFF].repeat(4))?;
            let _ = ctx.render(&tree, 120, 120)?;
        }
        assert!(ctx.bitmaps.entries.len() <= MAX_CACHED_BITMAPS);
        assert!(ctx.bitmaps.total_bytes <= MAX_CACHED_BITMAP_BYTES);
        Ok(())
    }
}
