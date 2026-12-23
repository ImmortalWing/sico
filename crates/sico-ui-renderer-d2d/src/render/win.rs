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
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_GRADIENT_STOP, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1Geometry,
    ID2D1LinearGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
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
use crate::theme::{ThemeAccent, ThemeMaterial};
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
    caption_semibold_center: IDWriteTextFormat,
    body_leading: IDWriteTextFormat,
    body_center: IDWriteTextFormat,
    body_semibold_leading: IDWriteTextFormat,
    body_semibold_center: IDWriteTextFormat,
    subtitle_leading: IDWriteTextFormat,
    subtitle_center: IDWriteTextFormat,
    title_leading: IDWriteTextFormat,
    title_center: IDWriteTextFormat,
    code_leading: IDWriteTextFormat,
    code_center: IDWriteTextFormat,
}

impl TextFormats {
    fn new() -> Result<Self, UiBackendError> {
        Self::new_for_families(
            tokens::typography::FONT_FAMILY,
            tokens::typography::CODE_FONT_FAMILY,
        )
    }

    fn new_v2() -> Result<Self, UiBackendError> {
        Self::new_for_families(
            tokens::typography::V2_FONT_FAMILY,
            tokens::typography::V2_CODE_FONT_FAMILY,
        )
    }

    fn new_for_families(ui_family: &str, code_family: &str) -> Result<Self, UiBackendError> {
        // SAFETY: DirectWrite's shared factory is a process-wide singleton
        // and every call below is a documented COM entry point.
        unsafe {
            let dwrite = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|error| render_error("DWriteCreateFactory", &error))?;
            Ok(Self {
                caption_leading: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Caption,
                    false,
                    DWRITE_FONT_WEIGHT_NORMAL,
                )?,
                caption_center: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Caption,
                    true,
                    DWRITE_FONT_WEIGHT_NORMAL,
                )?,
                caption_semibold_center: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Caption,
                    true,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                )?,
                body_leading: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Body,
                    false,
                    DWRITE_FONT_WEIGHT_NORMAL,
                )?,
                body_center: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Body,
                    true,
                    DWRITE_FONT_WEIGHT_NORMAL,
                )?,
                body_semibold_leading: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Body,
                    false,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                )?,
                body_semibold_center: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Body,
                    true,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                )?,
                subtitle_leading: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Subtitle,
                    false,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                )?,
                subtitle_center: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Subtitle,
                    true,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                )?,
                title_leading: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Title,
                    false,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                )?,
                title_center: Self::format_with_family_weight(
                    &dwrite,
                    ui_family,
                    TextRole::Title,
                    true,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                )?,
                code_leading: Self::format_with_family_weight(
                    &dwrite,
                    code_family,
                    TextRole::Code,
                    false,
                    DWRITE_FONT_WEIGHT_NORMAL,
                )?,
                code_center: Self::format_with_family_weight(
                    &dwrite,
                    code_family,
                    TextRole::Code,
                    true,
                    DWRITE_FONT_WEIGHT_NORMAL,
                )?,
            })
        }
    }

    unsafe fn format_with_family_weight(
        dwrite: &IDWriteFactory,
        font_family: &str,
        role: TextRole,
        centered: bool,
        weight: DWRITE_FONT_WEIGHT,
    ) -> Result<IDWriteTextFormat, UiBackendError> {
        let family: Vec<u16> = font_family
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
                    weight,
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
            (TextRole::Code, false) => &self.code_leading,
            (TextRole::Code, true) => &self.code_center,
        }
    }

    fn format_caption_semibold_center(&self) -> &IDWriteTextFormat {
        &self.caption_semibold_center
    }

    fn format_for_semibold(&self, centered: bool) -> &IDWriteTextFormat {
        if centered {
            &self.body_semibold_center
        } else {
            &self.body_semibold_leading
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
    accent_tint: ID2D1SolidColorBrush,
    control_fill: ID2D1SolidColorBrush,
    control_border: ID2D1SolidColorBrush,
    track_border: ID2D1SolidColorBrush,
    border_strong: ID2D1SolidColorBrush,
    surface_subtle: ID2D1SolidColorBrush,
    image_placeholder: ID2D1SolidColorBrush,
    progress_track: ID2D1SolidColorBrush,
    shadow_soft: ID2D1SolidColorBrush,
    shadow_mid: ID2D1SolidColorBrush,
    sheen: ID2D1SolidColorBrush,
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
            accent_tint: solid_brush(render_target, palette.accent_tint)?,
            control_fill: solid_brush(render_target, palette.surface)?,
            control_border: solid_brush(render_target, palette.control_border)?,
            track_border: solid_brush(render_target, palette.track_border)?,
            border_strong: solid_brush(render_target, palette.border_strong)?,
            surface_subtle: solid_brush(render_target, palette.surface_subtle)?,
            image_placeholder: solid_brush(render_target, palette.surface_subtle)?,
            progress_track: solid_brush(render_target, palette.surface_subtle)?,
            shadow_soft: solid_brush_rgba(render_target, 0x001B_222B, 0.055)?,
            shadow_mid: solid_brush_rgba(render_target, 0x001B_222B, 0.095)?,
            sheen: solid_brush_rgba(render_target, 0x00FF_FFFF, 0.22)?,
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
struct MaterialBackdrop {
    width: u32,
    height: u32,
    theme: crate::theme::ThemeSpec,
    base: ID2D1Bitmap,
    frosted: Option<ID2D1Bitmap>,
}

fn upload_bgra_bitmap(
    render_target: &ID2D1RenderTarget,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<ID2D1Bitmap, UiBackendError> {
    let properties = windows::Win32::Graphics::Direct2D::D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    // SAFETY: `pixels` holds `width * height * 4` premultiplied BGRA8 bytes.
    unsafe {
        render_target
            .CreateBitmap(
                D2D_SIZE_U { width, height },
                Some(pixels.as_ptr().cast::<core::ffi::c_void>()),
                width * 4,
                &raw const properties,
            )
            .map_err(|error| render_error("CreateBitmap(material)", &error))
    }
}

struct D2dRenderContext {
    // Drop dependent resources (bitmaps, brushes, targets, GDI surface) before
    // the Direct2D/DirectWrite factories that created them.
    material: Option<MaterialBackdrop>,
    bitmaps: BitmapCache,
    brushes: PaletteBrushes,
    render_target: ID2D1RenderTarget,
    dc_target: ID2D1DCRenderTarget,
    surface: Option<OffscreenSurface>,
    formats: TextFormats,
    formats_v2: TextFormats,
    factory: ID2D1Factory,
    _not_send_sync: PhantomData<*mut ()>,
}

impl D2dRenderContext {
    fn new() -> Result<Self, UiBackendError> {
        let formats = TextFormats::new()?;
        let formats_v2 = TextFormats::new_v2()?;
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
                formats_v2,
                dc_target,
                render_target,
                brushes,
                material: None,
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
        let is_v2 = desired_theme.accent != ThemeAccent::LegacyTeal;
        if is_v2 {
            let needs_mat = self
                .material
                .as_ref()
                .is_none_or(|m| m.width != width || m.height != height || m.theme != desired_theme);
            if needs_mat {
                self.material = None;
                let buffers = super::materials::build_material_buffers(
                    width,
                    height,
                    desired_theme.resolve(),
                );
                let base =
                    upload_bgra_bitmap(&self.render_target, width, height, &buffers.base_bgra)?;
                let frosted = match buffers.frosted_bgra {
                    Some(px) => Some(upload_bgra_bitmap(&self.render_target, width, height, &px)?),
                    None => None,
                };
                self.material = Some(MaterialBackdrop {
                    width,
                    height,
                    theme: desired_theme,
                    base,
                    frosted,
                });
            }
        } else {
            self.material = None;
        }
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
            if let Some(mat) = &self.material {
                let full_rect = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: width as f32,
                    bottom: height as f32,
                };
                self.render_target.DrawBitmap(
                    &mat.base,
                    Some(&raw const full_rect),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    Some(&raw const full_rect),
                );
            }
            let frosted_ref = self.material.as_ref().and_then(|m| m.frosted.as_ref());
            let active_formats = if is_v2 {
                &self.formats_v2
            } else {
                &self.formats
            };

            if let Err(error) = draw_tree(
                tree,
                &self.render_target,
                &self.factory,
                &boxes,
                overlay,
                active_formats,
                &self.brushes,
                &mut self.bitmaps,
                frosted_ref,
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
    frosted_backdrop: Option<&ID2D1Bitmap>,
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
            frosted_backdrop,
        )?;
    }
    if let Some(focused) = overlay.focused
        && let Some(rect) = boxes.rect(focused)
    {
        let fade = overlay.overlay_fade_t.clamp(0.0, 1.0);
        if fade > 0.0 {
            let is_v2 = brushes.palette.spec.accent != ThemeAccent::LegacyTeal;
            let ring_r = if is_v2 {
                f32::from(brushes.palette.control_radius_px) + 2.0
            } else {
                tokens::geometry::CORNER_RADIUS + 2.0
            };
            let ring = LayoutBox {
                x: rect.x - 2.0,
                y: rect.y - 2.0,
                width: rect.width + 4.0,
                height: rect.height + 4.0,
            };
            let ring_shape = rounded(ring, ring_r);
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
            let is_v2 = brushes.palette.spec.accent != ThemeAccent::LegacyTeal;
            let popup_r = if is_v2 {
                f32::from(brushes.palette.control_radius_px)
            } else {
                tokens::geometry::CORNER_RADIUS
            };
            for (index, rect) in rects {
                let box_ = LayoutBox::from_rect(rect);
                if is_v2 {
                    draw_material_surface(
                        render_target,
                        factory,
                        box_,
                        popup_r,
                        brushes,
                        frosted_backdrop,
                        true,
                    )?;
                } else {
                    let shape = rounded(box_, popup_r);
                    unsafe {
                        render_target.FillRoundedRectangle(&raw const shape, fill_ref);
                        render_target.DrawRoundedRectangle(
                            &raw const shape,
                            border_ref,
                            tokens::geometry::BORDER_WIDTH,
                            None::<&ID2D1StrokeStyle>,
                        );
                    }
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
    draw_overlays(
        tree,
        render_target,
        factory,
        boxes,
        overlay,
        formats,
        brushes,
        bitmaps,
        frosted_backdrop,
    )?;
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
    frosted_backdrop: Option<&ID2D1Bitmap>,
) -> Result<(), UiBackendError> {
    let Some(node) = tree.node(handle) else {
        return Ok(());
    };
    let Some(rect) = boxes.rect(handle) else {
        return Ok(());
    };
    let box_ = LayoutBox::from_rect(rect);
    let is_v2 = brushes.palette.spec.accent != ThemeAccent::LegacyTeal;
    let ctrl_r = if is_v2 {
        f32::from(brushes.palette.control_radius_px)
    } else {
        tokens::geometry::CORNER_RADIUS
    };
    let panel_r = if is_v2 {
        f32::from(brushes.palette.panel_radius_px)
    } else {
        tokens::geometry::PANEL_RADIUS
    };
    match node.kind {
        NodeKind::Root
        | NodeKind::Column
        | NodeKind::Row
        | NodeKind::Spacer
        | NodeKind::Split
        | NodeKind::ContextMenu
        | NodeKind::Modal
        | NodeKind::Toast => {}
        NodeKind::Card => {
            if is_v2 {
                draw_material_surface(
                    render_target,
                    factory,
                    box_,
                    panel_r,
                    brushes,
                    frosted_backdrop,
                    true,
                )?;
            } else {
                let shape = rounded(box_, panel_r);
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
        }
        NodeKind::Divider => {
            if box_.height > box_.width {
                let inset = if is_v2 { 4.0 } else { 0.0 };
                let rect = D2D_RECT_F {
                    left: box_.x,
                    top: box_.y + inset,
                    right: box_.x + box_.width,
                    bottom: (box_.y + box_.height - inset).max(box_.y + inset),
                };
                unsafe {
                    render_target.FillRectangle(&raw const rect, &brushes.control_border);
                }
            } else {
                let inset = if is_v2 { 6.0 } else { 0.0 };
                let rect = D2D_RECT_F {
                    left: box_.x + inset,
                    top: box_.y,
                    right: (box_.x + box_.width - inset).max(box_.x + inset),
                    bottom: box_.y + box_.height,
                };
                // SAFETY: `render_target` and `brushes.control_border` are live.
                unsafe {
                    render_target.FillRectangle(&raw const rect, &brushes.control_border);
                }
            }
        }
        NodeKind::NavList => {
            draw_nav_list(
                render_target,
                formats,
                node,
                box_,
                brushes,
                overlay.focused == Some(handle),
            )?;
        }
        NodeKind::Table => {
            draw_table(render_target, formats, node, box_, brushes, ctrl_r)?;
        }
        NodeKind::TreeView => {
            draw_tree_view(render_target, formats, node, box_, brushes, ctrl_r)?;
        }
        NodeKind::TextArea => {
            draw_text_area(
                render_target,
                formats,
                node,
                box_,
                brushes,
                ctrl_r,
                overlay.focused == Some(handle),
            )?;
        }
        NodeKind::Checkbox => {
            if is_v2 {
                draw_checkbox_v2(render_target, formats, node, box_, brushes, overlay, handle)?;
            } else {
                draw_checkbox_v1(render_target, formats, node, box_, brushes, overlay, handle)?;
            }
        }
        NodeKind::Toggle => {
            if is_v2 {
                draw_toggle_v2(render_target, formats, node, box_, brushes, overlay, handle)?;
            } else {
                draw_toggle_v1(render_target, formats, node, box_, brushes, overlay, handle)?;
            }
        }
        NodeKind::Slider => {
            if is_v2 {
                draw_slider_v2(render_target, node, box_, brushes, overlay, handle)?;
            } else {
                draw_slider_v1(render_target, node, box_, brushes, overlay, handle)?;
            }
        }
        NodeKind::TextInput => {
            if is_v2 {
                draw_text_input_v2(
                    render_target,
                    formats,
                    node,
                    box_,
                    brushes,
                    overlay,
                    handle,
                    overlay.focused == Some(handle),
                )?;
            } else {
                draw_text_input_v1(render_target, formats, node, box_, brushes, overlay, handle)?;
            }
        }
        NodeKind::Scroll => {
            let shape = rounded(box_, panel_r);
            unsafe {
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    &brushes.control_border,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
            if is_v2 && box_.width > 24.0 && box_.height > 32.0 {
                let offset_y = node.scroll_offset.1 as f32;
                let mut content_bottom = box_.y;
                for &child in &node.children {
                    if let Some(cr) = boxes.rect(child) {
                        content_bottom = content_bottom.max(cr.y + cr.height + offset_y);
                    }
                }
                let content_h = (content_bottom - box_.y).max(box_.height);
                let track = LayoutBox {
                    x: box_.x + box_.width - 9.0,
                    y: box_.y + 6.0,
                    width: 5.0,
                    height: (box_.height - 12.0).max(8.0),
                };
                let thumb_frac = (box_.height / content_h).clamp(0.18, 1.0);
                let thumb_h = (track.height * thumb_frac).max(20.0).min(track.height);
                let max_scroll = (content_h - box_.height).max(0.0);
                let scroll_frac = if max_scroll > 0.0 {
                    (offset_y / max_scroll).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let thumb = LayoutBox {
                    x: track.x,
                    y: track.y + (track.height - thumb_h) * scroll_frac,
                    width: track.width,
                    height: thumb_h,
                };
                let track_shape = rounded(track, 2.5);
                let thumb_shape = rounded(thumb, 2.5);
                unsafe {
                    render_target
                        .FillRoundedRectangle(&raw const track_shape, &brushes.surface_subtle);
                    render_target
                        .FillRoundedRectangle(&raw const thumb_shape, &brushes.track_border);
                }
            }
        }
        NodeKind::Tabs => {
            if is_v2 {
                draw_tabs_v2(
                    tree,
                    render_target,
                    factory,
                    formats,
                    node,
                    box_,
                    brushes,
                    frosted_backdrop,
                )?;
            } else {
                draw_tabs_v1(tree, render_target, formats, node, box_, brushes);
            }
        }
        NodeKind::Text => {
            let text_brush = if node.text_role == TextRole::Caption {
                &brushes.text_secondary
            } else {
                &brushes.text_primary
            };
            draw_text(
                render_target,
                formats,
                &node.text,
                node.text_role,
                box_,
                text_brush,
                false,
            );
        }
        NodeKind::Badge => {
            draw_badge(render_target, formats, node, box_, brushes)?;
        }
        NodeKind::RadioGroup => {
            draw_radio_group(
                render_target,
                formats,
                node,
                box_,
                brushes,
                overlay.focused == Some(handle),
            );
        }
        NodeKind::Button => {
            if is_v2 {
                draw_button_v2(render_target, formats, node, box_, brushes, overlay, handle)?;
            } else {
                draw_button_v1(
                    render_target,
                    formats,
                    node,
                    box_,
                    ctrl_r,
                    brushes,
                    overlay,
                    handle,
                )?;
            }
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
                if is_v2 && node.enabled {
                    draw_soft_shadow(render_target, box_, ctrl_r, brushes, false);
                }
                render_target.FillRoundedRectangle(&rounded(box_, ctrl_r), fill);
                render_target.DrawRoundedRectangle(
                    &rounded(box_, ctrl_r),
                    if is_v2 {
                        &brushes.track_border
                    } else {
                        &brushes.border_strong
                    },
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
            let display_text = if !node.text.is_empty() {
                node.text.as_str()
            } else if let Some(selected) = node.options.get(node.selected_index) {
                selected.as_str()
            } else {
                node.options.first().map_or("", String::as_str)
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
            if is_v2 {
                draw_progress_v2(render_target, box_, ratio, brushes)?;
            } else {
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
                frosted_backdrop,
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
                frosted_backdrop,
            )?;
        }
    } else if node.kind == NodeKind::Modal {
        // Modal children are rendered in the top overlay pass when open.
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
                frosted_backdrop,
            )?;
        }
    }
    Ok(())
}

fn rgba_color(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    let (r, g, b, _) = tokens::to_color_f(rgb);
    D2D1_COLOR_F {
        r,
        g,
        b,
        a: alpha.clamp(0.0, 1.0),
    }
}

fn linear_gradient_brush(
    render_target: &ID2D1RenderTarget,
    start: D2D_POINT_2F,
    end: D2D_POINT_2F,
    stops: &[D2D1_GRADIENT_STOP],
) -> Result<ID2D1LinearGradientBrush, UiBackendError> {
    // SAFETY: `render_target` is live and `stops` outlives collection creation.
    unsafe {
        let collection = render_target
            .CreateGradientStopCollection(stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            .map_err(|error| render_error("CreateGradientStopCollection", &error))?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: start,
            endPoint: end,
        };
        render_target
            .CreateLinearGradientBrush(&raw const props, None, &collection)
            .map_err(|error| render_error("CreateLinearGradientBrush", &error))
    }
}

/// Renders an authentic `prism-v2` material surface (Mica satin backdrop,
/// Prism crystal iridescent edge + caustic sheen, or Glass 16px blurred
/// frosted backdrop + white 135° specular rim).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_material_surface(
    render_target: &ID2D1RenderTarget,
    factory: &ID2D1Factory,
    box_: LayoutBox,
    radius: f32,
    brushes: &PaletteBrushes,
    frosted_backdrop: Option<&ID2D1Bitmap>,
    elevated: bool,
) -> Result<(), UiBackendError> {
    let shape = rounded(box_, radius);
    let rect = box_.to_rect();
    let material = brushes.palette.spec.material;
    let accent = brushes.palette.spec.accent;

    draw_soft_shadow(render_target, box_, radius, brushes, elevated);

    // Clip material interior cleanly to the rounded rectangle.
    let (mask, layer) = unsafe {
        (
            factory
                .CreateRoundedRectangleGeometry(&raw const shape)
                .map_err(|error| render_error("CreateRoundedRectangleGeometry(mat)", &error))?,
            render_target
                .CreateLayer(None)
                .map_err(|error| render_error("CreateLayer(mat)", &error))?,
        )
    };
    let mask = mask
        .cast::<ID2D1Geometry>()
        .map_err(|error| render_error("geometry cast(mat)", &error))?;
    let mut params = D2D1_LAYER_PARAMETERS {
        contentBounds: rect,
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

    let inner_res: Result<(), UiBackendError> = unsafe {
        render_target.PushLayer(&raw const params, &layer);
        let result = match material {
            ThemeMaterial::Glass => {
                if let Some(frosted) = frosted_backdrop {
                    render_target.DrawBitmap(
                        frosted,
                        Some(&raw const rect),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        Some(&raw const rect),
                    );
                } else {
                    render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
                }
                let gloss_stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: rgba_color(0x00FF_FFFF, 0.34),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.45,
                        color: rgba_color(0x00FF_FFFF, 0.08),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: rgba_color(0x00FF_FFFF, 0.14),
                    },
                ];
                let gloss = linear_gradient_brush(
                    render_target,
                    D2D_POINT_2F {
                        x: box_.x,
                        y: box_.y,
                    },
                    D2D_POINT_2F {
                        x: box_.x,
                        y: box_.y + box_.height,
                    },
                    &gloss_stops,
                )?;
                render_target.FillRectangle(&raw const rect, &gloss);
                Ok(())
            }
            ThemeMaterial::Mica => {
                if let Some(frosted) = frosted_backdrop {
                    render_target.DrawBitmap(
                        frosted,
                        Some(&raw const rect),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        Some(&raw const rect),
                    );
                } else {
                    render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
                }
                let top_sheen = D2D_RECT_F {
                    left: box_.x,
                    top: box_.y,
                    right: box_.x + box_.width,
                    bottom: box_.y + 2.0,
                };
                let sheen_brush = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.85)?;
                render_target.FillRectangle(&raw const top_sheen, &sheen_brush);
                Ok(())
            }
            ThemeMaterial::Prism => {
                render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
                let (c1, c2) = if accent == ThemeAccent::Cobalt {
                    (0x0060_A5FA, 0x00A7_8BFA)
                } else {
                    (0x00FB_923C, 0x0038_BDF8)
                };
                let caustic_stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: rgba_color(c1, 0.10),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.28,
                        color: rgba_color(0x00FF_FFFF, 0.0),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.72,
                        color: rgba_color(0x00FF_FFFF, 0.0),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: rgba_color(c2, 0.09),
                    },
                ];
                let wash = linear_gradient_brush(
                    render_target,
                    D2D_POINT_2F {
                        x: box_.x,
                        y: box_.y,
                    },
                    D2D_POINT_2F {
                        x: box_.x + box_.width,
                        y: box_.y + box_.height,
                    },
                    &caustic_stops,
                )?;
                render_target.FillRectangle(&raw const rect, &wash);
                // Crisp top chromatic refraction hairline.
                let hairline_stops = match accent {
                    ThemeAccent::Cobalt => [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: rgba_color(0x0025_63EB, 0.90),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 0.5,
                            color: rgba_color(0x0022_D3EE, 0.90),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: rgba_color(0x00A7_8BFA, 0.90),
                        },
                    ],
                    _ => [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: rgba_color(0x00EA_580C, 0.90),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 0.5,
                            color: rgba_color(0x00FB_BF24, 0.90),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: rgba_color(0x0038_BDF8, 0.90),
                        },
                    ],
                };
                let hairline_brush = linear_gradient_brush(
                    render_target,
                    D2D_POINT_2F {
                        x: box_.x,
                        y: box_.y,
                    },
                    D2D_POINT_2F {
                        x: box_.x + box_.width,
                        y: box_.y,
                    },
                    &hairline_stops,
                )?;
                let hairline = D2D_RECT_F {
                    left: box_.x,
                    top: box_.y,
                    right: box_.x + box_.width,
                    bottom: box_.y + 2.5,
                };
                render_target.FillRectangle(&raw const hairline, &hairline_brush);
                Ok(())
            }
        };
        render_target.PopLayer();
        result
    };
    drop(layer);
    unsafe {
        ManuallyDrop::drop(&mut params.geometricMask);
    }
    inner_res?;

    // Outer specular edge / rim per material.
    match material {
        ThemeMaterial::Glass => {
            let rim_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba_color(0x00FF_FFFF, 0.95),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.48,
                    color: rgba_color(0x00FF_FFFF, 0.30),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba_color(0x00FF_FFFF, 0.72),
                },
            ];
            let rim = linear_gradient_brush(
                render_target,
                D2D_POINT_2F {
                    x: box_.x,
                    y: box_.y,
                },
                D2D_POINT_2F {
                    x: box_.x + box_.width,
                    y: box_.y + box_.height,
                },
                &rim_stops,
            )?;
            let outer_rim = solid_brush_rgba(render_target, 0x001B_222B, 0.14)?;
            let outer_shape = rounded(
                LayoutBox {
                    x: box_.x - 0.5,
                    y: box_.y - 0.5,
                    width: box_.width + 1.0,
                    height: box_.height + 1.0,
                },
                radius + 0.5,
            );
            unsafe {
                render_target.DrawRoundedRectangle(
                    &raw const outer_shape,
                    &outer_rim,
                    0.75,
                    None::<&ID2D1StrokeStyle>,
                );
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    &rim,
                    1.75,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
        ThemeMaterial::Prism => {
            let border_stops = match accent {
                ThemeAccent::Cobalt => [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: rgba_color(0x0025_63EB, 0.58),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.38,
                        color: rgba_color(0x0006_B6D4, 0.46),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.72,
                        color: rgba_color(0x008B_5CF6, 0.44),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: rgba_color(0x0094_A3B8, 0.42),
                    },
                ],
                _ => [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: rgba_color(0x00EA_580C, 0.56),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.38,
                        color: rgba_color(0x00F5_9E0B, 0.45),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.72,
                        color: rgba_color(0x000E_A5E9, 0.44),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: rgba_color(0x0063_66F1, 0.42),
                    },
                ],
            };
            let border = linear_gradient_brush(
                render_target,
                D2D_POINT_2F {
                    x: box_.x,
                    y: box_.y,
                },
                D2D_POINT_2F {
                    x: box_.x + box_.width,
                    y: box_.y + box_.height,
                },
                &border_stops,
            )?;
            unsafe {
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    &border,
                    1.5,
                    None::<&ID2D1StrokeStyle>,
                );
                // Precision L-shaped corner registration ticks (optical instrument cue).
                let tick_brush =
                    solid_brush_rgba(render_target, brushes.palette.accent_highlight, 0.82)?;
                let len = 6.0_f32.min(box_.width * 0.25).min(box_.height * 0.25);
                let l = box_.x;
                let t = box_.y;
                let r = box_.x + box_.width;
                let b = box_.y + box_.height;
                for (p0, p1) in [
                    (
                        D2D_POINT_2F { x: l, y: t },
                        D2D_POINT_2F { x: l + len, y: t },
                    ),
                    (
                        D2D_POINT_2F { x: l, y: t },
                        D2D_POINT_2F { x: l, y: t + len },
                    ),
                    (
                        D2D_POINT_2F { x: r, y: t },
                        D2D_POINT_2F { x: r - len, y: t },
                    ),
                    (
                        D2D_POINT_2F { x: r, y: t },
                        D2D_POINT_2F { x: r, y: t + len },
                    ),
                    (
                        D2D_POINT_2F { x: l, y: b },
                        D2D_POINT_2F { x: l + len, y: b },
                    ),
                    (
                        D2D_POINT_2F { x: l, y: b },
                        D2D_POINT_2F { x: l, y: b - len },
                    ),
                    (
                        D2D_POINT_2F { x: r, y: b },
                        D2D_POINT_2F { x: r - len, y: b },
                    ),
                    (
                        D2D_POINT_2F { x: r, y: b },
                        D2D_POINT_2F { x: r, y: b - len },
                    ),
                ] {
                    render_target.DrawLine(p0, p1, &tick_brush, 2.0, None::<&ID2D1StrokeStyle>);
                }
            }
        }
        ThemeMaterial::Mica => unsafe {
            render_target.DrawRoundedRectangle(
                &raw const shape,
                &brushes.control_border,
                tokens::geometry::BORDER_WIDTH,
                None::<&ID2D1StrokeStyle>,
            );
        },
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

/// Deterministic two-layer soft elevation shadow used by `prism-v2` surfaces
/// and interactive controls (pure geometric fills, zero live blur).
fn draw_soft_shadow(
    render_target: &ID2D1RenderTarget,
    box_: LayoutBox,
    radius: f32,
    brushes: &PaletteBrushes,
    elevated: bool,
) {
    let near = rounded(
        LayoutBox {
            x: box_.x,
            y: box_.y + if elevated { 2.0 } else { 1.0 },
            width: box_.width,
            height: box_.height,
        },
        radius,
    );
    // SAFETY: render target and prebuilt brushes are live for this frame.
    unsafe {
        if elevated {
            let far = rounded(
                LayoutBox {
                    x: box_.x - 1.0,
                    y: box_.y + 5.0,
                    width: box_.width + 2.0,
                    height: box_.height,
                },
                radius + 1.0,
            );
            render_target.FillRoundedRectangle(&raw const far, &brushes.shadow_soft);
        }
        render_target.FillRoundedRectangle(&raw const near, &brushes.shadow_mid);
    }
}

fn draw_badge(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
) -> Result<(), UiBackendError> {
    let (bg_rgb, border_rgb, fg_rgb) = match node.badge_tone {
        tokens::BadgeTone::Neutral => (
            brushes.palette.surface_subtle,
            brushes.palette.control_border,
            brushes.palette.text_secondary,
        ),
        tokens::BadgeTone::Accent => (
            brushes.palette.accent_tint,
            brushes.palette.accent_highlight,
            brushes.palette.accent_border,
        ),
        tokens::BadgeTone::Success => (0x00E7_F5EE, 0x00A3_D3BA, brushes.palette.success),
        tokens::BadgeTone::Warning => (0x00FE_F3E2, 0x00EB_C28C, brushes.palette.warning),
        tokens::BadgeTone::Error => (0x00FD_ECEB, 0x00E6_ABA7, brushes.palette.error),
    };
    let bg = solid_brush(render_target, bg_rgb)?;
    let border = solid_brush(render_target, border_rgb)?;
    let fg = solid_brush(render_target, fg_rgb)?;
    let mat = brushes.palette.spec.material;
    let is_v2 = brushes.palette.spec.accent != ThemeAccent::LegacyTeal;
    let badge_r = if is_v2 {
        match mat {
            ThemeMaterial::Mica => 6.0,
            ThemeMaterial::Prism => 3.0,
            ThemeMaterial::Glass => box_.height / 2.0,
        }
    } else {
        box_.height / 2.0
    };
    let pill = rounded(box_, badge_r);
    // SAFETY: brushes and target are live for the duration of the call.
    unsafe {
        render_target.FillRoundedRectangle(&raw const pill, &bg);
        if is_v2 && mat == ThemeMaterial::Glass {
            let sheen = LayoutBox {
                x: box_.x + badge_r * 0.55,
                y: box_.y + 1.0,
                width: (box_.width - badge_r * 1.1).max(0.0),
                height: 1.5,
            };
            let s = rounded(sheen, 0.75);
            render_target.FillRoundedRectangle(&raw const s, &brushes.sheen);
        }
        render_target.DrawRoundedRectangle(
            &raw const pill,
            &border,
            tokens::geometry::BORDER_WIDTH,
            None::<&ID2D1StrokeStyle>,
        );
        if !node.text.is_empty() {
            let utf16: Vec<u16> = node.text.encode_utf16().collect();
            render_target.DrawText(
                &utf16,
                formats.format_caption_semibold_center(),
                &box_.to_rect(),
                &fg,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
    Ok(())
}

fn draw_diamond(
    render_target: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    radius: f32,
    fill: Option<&ID2D1SolidColorBrush>,
    stroke: Option<(&ID2D1SolidColorBrush, f32)>,
) {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    if let Some(fill_brush) = fill {
        let half = radius * s;
        let rect = D2D_RECT_F {
            left: cx - half,
            top: cy - half,
            right: cx + half,
            bottom: cy + half,
        };
        let rot = Matrix3x2 {
            M11: s,
            M12: s,
            M21: -s,
            M22: s,
            M31: cx - cx * s + cy * s,
            M32: cy - cx * s - cy * s,
        };
        let mut prev = Matrix3x2::default();
        unsafe {
            render_target.GetTransform(&raw mut prev);
            render_target.SetTransform(&raw const rot);
            render_target.FillRectangle(&raw const rect, fill_brush);
            render_target.SetTransform(&raw const prev);
        }
    }
    if let Some((stroke_brush, width)) = stroke {
        let top = D2D_POINT_2F {
            x: cx,
            y: cy - radius,
        };
        let right = D2D_POINT_2F {
            x: cx + radius,
            y: cy,
        };
        let bottom = D2D_POINT_2F {
            x: cx,
            y: cy + radius,
        };
        let left = D2D_POINT_2F {
            x: cx - radius,
            y: cy,
        };
        unsafe {
            render_target.DrawLine(top, right, stroke_brush, width, None::<&ID2D1StrokeStyle>);
            render_target.DrawLine(
                right,
                bottom,
                stroke_brush,
                width,
                None::<&ID2D1StrokeStyle>,
            );
            render_target.DrawLine(bottom, left, stroke_brush, width, None::<&ID2D1StrokeStyle>);
            render_target.DrawLine(left, top, stroke_brush, width, None::<&ID2D1StrokeStyle>);
        }
    }
}

fn draw_checkmark(
    render_target: &ID2D1RenderTarget,
    indicator: LayoutBox,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let p0 = D2D_POINT_2F {
        x: indicator.x + size * 0.24,
        y: indicator.y + size * 0.52,
    };
    let p1 = D2D_POINT_2F {
        x: indicator.x + size * 0.44,
        y: indicator.y + size * 0.72,
    };
    let p2 = D2D_POINT_2F {
        x: indicator.x + size * 0.77,
        y: indicator.y + size * 0.30,
    };
    unsafe {
        render_target.DrawLine(p0, p1, brush, 2.0, None::<&ID2D1StrokeStyle>);
        render_target.DrawLine(p1, p2, brush, 2.0, None::<&ID2D1StrokeStyle>);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_checkbox_v1(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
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
    let transient = if state_t > 0.0 {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                brushes.palette.surface,
                brushes.palette.surface_subtle,
                state_t,
            ),
        )?)
    } else {
        None
    };
    let (fill, border) = if !node.enabled {
        (&brushes.surface_subtle, &brushes.control_border)
    } else if node.checked {
        (&brushes.accent, &brushes.accent_border)
    } else {
        (
            transient.as_ref().unwrap_or(&brushes.control_fill),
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
        if node.checked {
            draw_checkmark(render_target, indicator, size, &brushes.text_on_accent);
        }
    }
    let text_box = LayoutBox {
        x: box_.x + size + tokens::geometry::SPACE_2,
        y: box_.y,
        width: (box_.width - size - tokens::geometry::SPACE_2).max(0.0),
        height: box_.height,
    };
    draw_text(
        render_target,
        formats,
        &node.text,
        TextRole::Body,
        text_box,
        if node.enabled {
            &brushes.text_primary
        } else {
            &brushes.text_secondary
        },
        false,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_checkbox_v2(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
    let mat = brushes.palette.spec.material;
    let size = 18.0;
    let cb_r = match mat {
        ThemeMaterial::Mica => 5.0,
        ThemeMaterial::Prism => 2.0,
        ThemeMaterial::Glass => size / 2.0,
    };
    let indicator = LayoutBox {
        x: box_.x,
        y: box_.y + (box_.height - size) / 2.0,
        width: size,
        height: size,
    };
    let shape = rounded(indicator, cb_r);
    let state_t = if node.enabled && !node.checked {
        control_state_t(overlay, handle)
    } else {
        0.0
    };
    let glass_bg = if !node.checked && node.enabled && mat == ThemeMaterial::Glass {
        Some(solid_brush_rgba(render_target, 0x00FF_FFFF, 0.72)?)
    } else {
        None
    };
    let transient = if state_t > 0.0 && glass_bg.is_none() {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                brushes.palette.surface,
                brushes.palette.surface_subtle,
                state_t,
            ),
        )?)
    } else {
        None
    };
    let (fill, border) = if !node.enabled {
        (&brushes.surface_subtle, &brushes.control_border)
    } else if node.checked {
        (&brushes.accent, &brushes.accent_border)
    } else {
        (
            glass_bg
                .as_ref()
                .or(transient.as_ref())
                .unwrap_or(&brushes.control_fill),
            &brushes.track_border,
        )
    };
    unsafe {
        if mat == ThemeMaterial::Glass && node.enabled {
            draw_soft_shadow(render_target, indicator, cb_r, brushes, false);
        }
        render_target.FillRoundedRectangle(&raw const shape, fill);
        if node.checked && mat == ThemeMaterial::Prism {
            let top = D2D_RECT_F {
                left: indicator.x,
                top: indicator.y,
                right: indicator.x + size,
                bottom: indicator.y + 1.5,
            };
            let hl = solid_brush(render_target, brushes.palette.accent_highlight)?;
            render_target.FillRectangle(&raw const top, &hl);
        }
        if mat == ThemeMaterial::Glass && node.checked {
            let dot = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: indicator.x + size * 0.48,
                    y: indicator.y + 3.5,
                },
                radiusX: 4.5,
                radiusY: 1.5,
            };
            render_target.FillEllipse(&raw const dot, &brushes.sheen);
        }
        let stroke_w = if mat == ThemeMaterial::Glass && !node.checked {
            1.75
        } else {
            1.5
        };
        render_target.DrawRoundedRectangle(
            &raw const shape,
            border,
            stroke_w,
            None::<&ID2D1StrokeStyle>,
        );
        if node.checked {
            draw_checkmark(render_target, indicator, size, &brushes.text_on_accent);
        }
    }
    let text_box = LayoutBox {
        x: box_.x + size + tokens::geometry::SPACE_2,
        y: box_.y,
        width: (box_.width - size - tokens::geometry::SPACE_2).max(0.0),
        height: box_.height,
    };
    draw_text(
        render_target,
        formats,
        &node.text,
        TextRole::Body,
        text_box,
        if node.enabled {
            &brushes.text_primary
        } else {
            &brushes.text_secondary
        },
        false,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_v1(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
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
    let knob_shape = rounded(
        LayoutBox {
            x: knob_x,
            y: track.y + 3.0,
            width: knob_size,
            height: knob_size,
        },
        knob_size / 2.0,
    );
    let state_t = if node.enabled {
        control_state_t(overlay, handle)
    } else {
        0.0
    };
    let transient = if state_t > 0.0 {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                brushes.palette.surface,
                brushes.palette.surface_subtle,
                state_t,
            ),
        )?)
    } else {
        None
    };
    unsafe {
        render_target.FillRoundedRectangle(&raw const track_shape, track_fill);
        render_target.FillRoundedRectangle(
            &raw const knob_shape,
            transient.as_ref().unwrap_or(&brushes.control_fill),
        );
    }
    let text_box = LayoutBox {
        x: box_.x + track_w + tokens::geometry::SPACE_2,
        y: box_.y,
        width: (box_.width - track_w - tokens::geometry::SPACE_2).max(0.0),
        height: box_.height,
    };
    draw_text(
        render_target,
        formats,
        &node.text,
        TextRole::Body,
        text_box,
        if node.enabled {
            &brushes.text_primary
        } else {
            &brushes.text_secondary
        },
        false,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_toggle_v2(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
    let mat = brushes.palette.spec.material;
    let (track_w, track_h, track_r, knob_size, knob_r) = match mat {
        ThemeMaterial::Mica => (40.0, 22.0, 11.0, 16.0, 8.0),
        ThemeMaterial::Prism => (42.0, 22.0, 3.0, 16.0, 2.0),
        ThemeMaterial::Glass => (44.0, 24.0, 12.0, 18.0, 9.0),
    };
    let track = LayoutBox {
        x: box_.x,
        y: box_.y + (box_.height - track_h) / 2.0,
        width: track_w,
        height: track_h,
    };
    let track_shape = rounded(track, track_r);
    let glass_off = if !node.checked && node.enabled && mat == ThemeMaterial::Glass {
        Some(solid_brush_rgba(render_target, 0x00FF_FFFF, 0.62)?)
    } else {
        None
    };
    let track_fill = if !node.enabled {
        &brushes.surface_subtle
    } else if node.checked {
        &brushes.accent
    } else {
        glass_off.as_ref().unwrap_or(&brushes.progress_track)
    };
    let pad = (track_h - knob_size) / 2.0;
    let knob_x = if node.checked {
        track.x + track_w - knob_size - pad
    } else {
        track.x + pad
    };
    let knob = LayoutBox {
        x: knob_x,
        y: track.y + pad,
        width: knob_size,
        height: knob_size,
    };
    let knob_shape = rounded(knob, knob_r);
    let state_t = if node.enabled {
        control_state_t(overlay, handle)
    } else {
        0.0
    };
    let transient = if state_t > 0.0 {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                brushes.palette.surface,
                brushes.palette.surface_subtle,
                state_t,
            ),
        )?)
    } else {
        None
    };
    let knob_fill = transient.as_ref().unwrap_or(&brushes.control_fill);
    unsafe {
        if mat == ThemeMaterial::Glass && node.enabled {
            draw_soft_shadow(render_target, track, track_r, brushes, false);
        }
        render_target.FillRoundedRectangle(&raw const track_shape, track_fill);
        if mat == ThemeMaterial::Glass {
            let reflect = LayoutBox {
                x: track.x + track_r * 0.5,
                y: track.y + 1.5,
                width: (track.width - track_r).max(0.0),
                height: 1.5,
            };
            let rs = rounded(reflect, 0.75);
            render_target.FillRoundedRectangle(&raw const rs, &brushes.sheen);
        }
        if !node.checked {
            render_target.DrawRoundedRectangle(
                &raw const track_shape,
                &brushes.track_border,
                1.5,
                None::<&ID2D1StrokeStyle>,
            );
        } else if mat == ThemeMaterial::Prism {
            render_target.DrawRoundedRectangle(
                &raw const track_shape,
                &brushes.accent_border,
                1.0,
                None::<&ID2D1StrokeStyle>,
            );
        }
        let knob_shadow = rounded(
            LayoutBox {
                x: knob.x,
                y: knob.y + 1.2,
                width: knob.width,
                height: knob.height,
            },
            knob_r,
        );
        render_target.FillRoundedRectangle(&raw const knob_shadow, &brushes.shadow_mid);
        render_target.FillRoundedRectangle(&raw const knob_shape, knob_fill);
        if mat == ThemeMaterial::Prism {
            // Precision vertical optical tick centered on the rectangular crystal slider.
            let mid_x = knob.x + knob.width / 2.0;
            let tick_brush = if node.checked {
                &brushes.accent
            } else {
                &brushes.track_border
            };
            render_target.DrawLine(
                D2D_POINT_2F {
                    x: mid_x,
                    y: knob.y + 4.0,
                },
                D2D_POINT_2F {
                    x: mid_x,
                    y: knob.y + knob.height - 4.0,
                },
                tick_brush,
                1.5,
                None::<&ID2D1StrokeStyle>,
            );
        } else if mat == ThemeMaterial::Glass {
            let arc = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: knob.x + knob.width / 2.0,
                    y: knob.y + 4.0,
                },
                radiusX: 4.5,
                radiusY: 1.8,
            };
            let white_hi = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.92)?;
            render_target.FillEllipse(&raw const arc, &white_hi);
            render_target.DrawRoundedRectangle(
                &raw const knob_shape,
                &brushes.control_border,
                0.75,
                None::<&ID2D1StrokeStyle>,
            );
        } else if !node.checked {
            render_target.DrawRoundedRectangle(
                &raw const knob_shape,
                &brushes.control_border,
                1.0,
                None::<&ID2D1StrokeStyle>,
            );
        }
    }
    let text_box = LayoutBox {
        x: box_.x + track_w + tokens::geometry::SPACE_2,
        y: box_.y,
        width: (box_.width - track_w - tokens::geometry::SPACE_2).max(0.0),
        height: box_.height,
    };
    draw_text(
        render_target,
        formats,
        &node.text,
        TextRole::Body,
        text_box,
        if node.enabled {
            &brushes.text_primary
        } else {
            &brushes.text_secondary
        },
        false,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_slider_v1(
    render_target: &ID2D1RenderTarget,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
    let track_h = tokens::geometry::PROGRESS_HEIGHT;
    let track_r = tokens::geometry::PROGRESS_RADIUS;
    let track = LayoutBox {
        x: box_.x,
        y: box_.y + (box_.height - track_h) / 2.0,
        width: box_.width,
        height: track_h,
    };
    let fraction = match node.slider_range {
        Some((min, max)) if max > min => {
            ((node.slider_value - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
        }
        _ => 0.0,
    };
    let fill = LayoutBox {
        width: track.width * fraction,
        ..track
    };
    let knob_size = 14.0;
    let knob = LayoutBox {
        x: (track.x + track.width * fraction - knob_size / 2.0)
            .clamp(track.x, (track.x + track.width - knob_size).max(track.x)),
        y: box_.y + (box_.height - knob_size) / 2.0,
        width: knob_size,
        height: knob_size,
    };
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
    let transient = if state_t > 0.0 {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                brushes.palette.surface,
                brushes.palette.surface_subtle,
                state_t,
            ),
        )?)
    } else {
        None
    };
    unsafe {
        render_target.FillRoundedRectangle(&rounded(track, track_r), &brushes.progress_track);
        if fraction > 0.0 {
            render_target.FillRoundedRectangle(&rounded(fill, track_r), active_brush);
        }
        render_target.FillRoundedRectangle(
            &rounded(knob, knob_size / 2.0),
            transient.as_ref().unwrap_or(&brushes.control_fill),
        );
        render_target.DrawRoundedRectangle(
            &rounded(knob, knob_size / 2.0),
            active_brush,
            tokens::geometry::BORDER_WIDTH,
            None::<&ID2D1StrokeStyle>,
        );
    }
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::similar_names
)]
fn draw_slider_v2(
    render_target: &ID2D1RenderTarget,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
    let mat = brushes.palette.spec.material;
    let (track_h, track_r, knob_size) = match mat {
        ThemeMaterial::Mica => (5.0, 2.5, 18.0),
        ThemeMaterial::Prism => (4.0, 1.0, 18.0),
        ThemeMaterial::Glass => (8.0, 4.0, 20.0),
    };
    let track = LayoutBox {
        x: box_.x,
        y: box_.y + (box_.height - track_h) / 2.0,
        width: box_.width,
        height: track_h,
    };
    let track_shape = rounded(track, track_r);
    let fraction = match node.slider_range {
        Some((min, max)) if max > min => {
            ((node.slider_value - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
        }
        _ => 0.0,
    };
    let fill = LayoutBox {
        width: (track.width * fraction).max(if fraction > 0.0 { track_h } else { 0.0 }),
        ..track
    };
    let fill_shape = rounded(fill, track_r);
    let knob_cx = (track.x + track.width * fraction).clamp(
        track.x + knob_size / 2.0,
        (track.x + track.width - knob_size / 2.0).max(track.x + knob_size / 2.0),
    );
    let knob_cy = box_.y + box_.height / 2.0;
    let knob = LayoutBox {
        x: knob_cx - knob_size / 2.0,
        y: knob_cy - knob_size / 2.0,
        width: knob_size,
        height: knob_size,
    };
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
    let transient = if state_t > 0.0 {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                brushes.palette.surface,
                brushes.palette.surface_subtle,
                state_t,
            ),
        )?)
    } else {
        None
    };
    let knob_fill = transient.as_ref().unwrap_or(&brushes.control_fill);
    unsafe {
        let glass_track = if mat == ThemeMaterial::Glass {
            Some(solid_brush_rgba(render_target, 0x00FF_FFFF, 0.52)?)
        } else {
            None
        };
        render_target.FillRoundedRectangle(
            &raw const track_shape,
            glass_track.as_ref().unwrap_or(&brushes.progress_track),
        );
        render_target.DrawRoundedRectangle(
            &raw const track_shape,
            &brushes.track_border,
            1.0,
            None::<&ID2D1StrokeStyle>,
        );
        if mat == ThemeMaterial::Prism {
            for step in 1..5 {
                let tx = track.x + track.width * (step as f32 / 5.0);
                render_target.DrawLine(
                    D2D_POINT_2F {
                        x: tx,
                        y: track.y - 4.0,
                    },
                    D2D_POINT_2F {
                        x: tx,
                        y: track.y + track.height + 4.0,
                    },
                    &brushes.track_border,
                    1.0,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
        if fraction > 0.0 {
            render_target.FillRoundedRectangle(&raw const fill_shape, active_brush);
            if mat == ThemeMaterial::Glass {
                let sheen = LayoutBox {
                    x: fill.x + 2.0,
                    y: fill.y + 1.2,
                    width: (fill.width - 4.0).max(0.0),
                    height: 1.8,
                };
                render_target.FillRoundedRectangle(&rounded(sheen, 0.9), &brushes.sheen);
            }
        }
        if mat == ThemeMaterial::Prism {
            let r = knob_size / 2.0;
            draw_diamond(
                render_target,
                knob_cx,
                knob_cy + 1.2,
                r,
                Some(&brushes.shadow_mid),
                None,
            );
            draw_diamond(
                render_target,
                knob_cx,
                knob_cy,
                r,
                Some(knob_fill),
                Some((active_brush, 2.0)),
            );
            draw_diamond(
                render_target,
                knob_cx,
                knob_cy,
                3.6,
                Some(active_brush),
                None,
            );
        } else {
            let knob_shape = rounded(knob, knob_size / 2.0);
            let knob_shadow = rounded(
                LayoutBox {
                    x: knob.x,
                    y: knob.y
                        + if mat == ThemeMaterial::Glass {
                            2.5
                        } else {
                            1.5
                        },
                    width: knob.width,
                    height: knob.height,
                },
                knob_size / 2.0,
            );
            render_target.FillRoundedRectangle(&raw const knob_shadow, &brushes.shadow_mid);
            render_target.FillRoundedRectangle(&raw const knob_shape, knob_fill);
            render_target.DrawRoundedRectangle(
                &raw const knob_shape,
                active_brush,
                if mat == ThemeMaterial::Glass {
                    2.0
                } else {
                    2.5
                },
                None::<&ID2D1StrokeStyle>,
            );
            if mat == ThemeMaterial::Glass {
                let spec = D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: knob_cx,
                        y: knob.y + 4.5,
                    },
                    radiusX: 4.5,
                    radiusY: 1.8,
                };
                let hi = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.85)?;
                render_target.FillEllipse(&raw const spec, &hi);
            } else {
                let dot = D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: knob_cx,
                        y: knob_cy,
                    },
                    radiusX: 3.0,
                    radiusY: 3.0,
                };
                render_target.FillEllipse(&raw const dot, active_brush);
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_text_input_v1(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
    let shape = rounded(box_, tokens::geometry::CORNER_RADIUS);
    let state_t = if node.enabled {
        control_state_t(overlay, handle)
    } else {
        0.0
    };
    let transient = if state_t > 0.0 {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                brushes.palette.surface,
                brushes.palette.surface_subtle,
                state_t,
            ),
        )?)
    } else {
        None
    };
    let fill = if node.enabled {
        transient.as_ref().unwrap_or(&brushes.control_fill)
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
    } else {
        (node.text.as_str(), &brushes.text_primary)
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
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_text_input_v2(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
    focused: bool,
) -> Result<(), UiBackendError> {
    let mat = brushes.palette.spec.material;
    let r = match mat {
        ThemeMaterial::Mica => 6.0,
        ThemeMaterial::Prism => 3.0,
        ThemeMaterial::Glass => 14.0,
    };
    let shape = rounded(box_, r);
    let state_t = if node.enabled {
        control_state_t(overlay, handle)
    } else {
        0.0
    };
    let glass_fill = if node.enabled && mat == ThemeMaterial::Glass {
        Some(solid_brush_rgba(
            render_target,
            0x00FF_FFFF,
            if focused { 0.84 } else { 0.60 },
        )?)
    } else {
        None
    };
    let transient = if state_t > 0.0 && glass_fill.is_none() {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                brushes.palette.surface,
                brushes.palette.surface_subtle,
                state_t,
            ),
        )?)
    } else {
        None
    };
    let fill = if node.enabled {
        glass_fill
            .as_ref()
            .or(transient.as_ref())
            .unwrap_or(&brushes.control_fill)
    } else {
        &brushes.surface_subtle
    };
    unsafe {
        if focused && mat == ThemeMaterial::Glass {
            let halo = rounded(
                LayoutBox {
                    x: box_.x - 2.0,
                    y: box_.y - 2.0,
                    width: box_.width + 4.0,
                    height: box_.height + 4.0,
                },
                r + 2.0,
            );
            let halo_brush = solid_brush_rgba(render_target, brushes.palette.accent, 0.20)?;
            render_target.FillRoundedRectangle(&raw const halo, &halo_brush);
        } else if node.enabled && mat != ThemeMaterial::Glass {
            draw_soft_shadow(render_target, box_, r, brushes, false);
        }
        render_target.FillRoundedRectangle(&raw const shape, fill);
        let border = if focused {
            &brushes.accent
        } else if mat == ThemeMaterial::Glass {
            &brushes.track_border
        } else {
            &brushes.control_border
        };
        render_target.DrawRoundedRectangle(
            &raw const shape,
            border,
            if focused { 1.5 } else { 1.0 },
            None::<&ID2D1StrokeStyle>,
        );
        if node.enabled {
            match mat {
                ThemeMaterial::Mica => {
                    let bottom = D2D_RECT_F {
                        left: box_.x + r * 0.5,
                        top: box_.y + box_.height - if focused { 2.5 } else { 2.0 },
                        right: (box_.x + box_.width - r * 0.5).max(box_.x + r * 0.5),
                        bottom: box_.y + box_.height,
                    };
                    render_target.FillRectangle(
                        &raw const bottom,
                        if focused {
                            &brushes.accent
                        } else {
                            &brushes.track_border
                        },
                    );
                }
                ThemeMaterial::Prism => {
                    let left_bar = D2D_RECT_F {
                        left: box_.x,
                        top: box_.y + 2.0,
                        right: box_.x + 3.0,
                        bottom: box_.y + box_.height - 2.0,
                    };
                    render_target.FillRectangle(
                        &raw const left_bar,
                        if focused {
                            &brushes.accent
                        } else {
                            &brushes.track_border
                        },
                    );
                }
                ThemeMaterial::Glass => {
                    let white_edge = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.88)?;
                    let b = D2D_RECT_F {
                        left: box_.x + r * 0.6,
                        top: box_.y + box_.height - 1.25,
                        right: (box_.x + box_.width - r * 0.6).max(box_.x + r * 0.6),
                        bottom: box_.y + box_.height,
                    };
                    render_target.FillRectangle(&raw const b, &white_edge);
                }
            }
        }
    }
    let left_pad = if mat == ThemeMaterial::Prism {
        14.0
    } else {
        tokens::geometry::CONTROL_PADDING_H
    };
    let text_box = LayoutBox {
        x: box_.x + left_pad,
        y: box_.y,
        width: (box_.width - left_pad - tokens::geometry::CONTROL_PADDING_H).max(0.0),
        height: box_.height,
    };
    let (content, brush) = if node.text.is_empty() {
        (node.placeholder.as_str(), &brushes.text_secondary)
    } else {
        (node.text.as_str(), &brushes.text_primary)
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
    Ok(())
}

fn draw_tabs_v1(
    tree: &UiTree,
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
) {
    let bar = LayoutBox {
        height: tokens::geometry::CONTROL_HEIGHT,
        ..box_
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
                render_target.FillRectangle(&raw const bottom_line, &brushes.control_border);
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
        draw_text(
            render_target,
            formats,
            label,
            TextRole::Body,
            seg,
            if is_active {
                &brushes.text_primary
            } else {
                &brushes.text_secondary
            },
            true,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_tabs_v2(
    tree: &UiTree,
    render_target: &ID2D1RenderTarget,
    factory: &ID2D1Factory,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    frosted_backdrop: Option<&ID2D1Bitmap>,
) -> Result<(), UiBackendError> {
    let mat = brushes.palette.spec.material;
    let bar = LayoutBox {
        height: tokens::geometry::CONTROL_HEIGHT,
        ..box_
    };
    let outer_r = match mat {
        ThemeMaterial::Mica => 6.0,
        ThemeMaterial::Prism => 3.0,
        ThemeMaterial::Glass => bar.height / 2.0,
    };
    draw_material_surface(
        render_target,
        factory,
        bar,
        outer_r,
        brushes,
        frosted_backdrop,
        false,
    )?;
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
        if index > 0 && mat == ThemeMaterial::Prism {
            let sep = D2D_RECT_F {
                left: seg.x,
                top: seg.y + 6.0,
                right: seg.x + 1.0,
                bottom: seg.y + seg.height - 6.0,
            };
            unsafe {
                render_target.FillRectangle(&raw const sep, &brushes.control_border);
            }
        }
        if is_active {
            match mat {
                ThemeMaterial::Mica => {
                    let pill = LayoutBox {
                        x: seg.x + 3.0,
                        y: seg.y + 3.0,
                        width: (seg.width - 6.0).max(4.0),
                        height: (seg.height - 6.0).max(4.0),
                    };
                    let ps = rounded(pill, 5.0);
                    let ind_w = (pill.width * 0.34).clamp(18.0, 40.0);
                    let ind = rounded(
                        LayoutBox {
                            x: pill.x + (pill.width - ind_w) / 2.0,
                            y: pill.y + pill.height - 3.0,
                            width: ind_w,
                            height: 3.0,
                        },
                        1.5,
                    );
                    unsafe {
                        render_target.FillRoundedRectangle(&raw const ps, &brushes.accent_tint);
                        render_target.FillRoundedRectangle(&raw const ind, &brushes.accent);
                    }
                }
                ThemeMaterial::Prism => {
                    let pill = LayoutBox {
                        x: seg.x + 2.0,
                        y: seg.y + 2.0,
                        width: (seg.width - 4.0).max(4.0),
                        height: (seg.height - 4.0).max(4.0),
                    };
                    let ps = rounded(pill, 2.0);
                    let top_bar = D2D_RECT_F {
                        left: pill.x,
                        top: pill.y,
                        right: pill.x + pill.width,
                        bottom: pill.y + 2.5,
                    };
                    unsafe {
                        render_target.FillRoundedRectangle(&raw const ps, &brushes.accent_tint);
                        render_target.FillRectangle(&raw const top_bar, &brushes.accent);
                    }
                }
                ThemeMaterial::Glass => {
                    let pill = LayoutBox {
                        x: seg.x + 3.0,
                        y: seg.y + 3.0,
                        width: (seg.width - 6.0).max(4.0),
                        height: (seg.height - 6.0).max(4.0),
                    };
                    let pr = pill.height / 2.0;
                    let ps = rounded(pill, pr);
                    draw_soft_shadow(render_target, pill, pr, brushes, false);
                    let white_pill = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.90)?;
                    let rim = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.98)?;
                    unsafe {
                        render_target.FillRoundedRectangle(&raw const ps, &white_pill);
                        render_target.DrawRoundedRectangle(
                            &raw const ps,
                            &rim,
                            1.25,
                            None::<&ID2D1StrokeStyle>,
                        );
                    }
                }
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
        if is_active {
            draw_text_semibold(render_target, formats, label, seg, &brushes.accent, true);
        } else {
            draw_text(
                render_target,
                formats,
                label,
                TextRole::Body,
                seg,
                &brushes.text_secondary,
                true,
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_button_v1(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    ctrl_r: f32,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
    let shape = rounded(box_, ctrl_r);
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
    let transient = if !node.enabled {
        None
    } else if node.role == ButtonRole::Primary && (hover_t > 0.0 || press_t > 0.0) {
        let hrgb = lerp_rgb(
            brushes.palette.accent,
            brushes.palette.accent_hover,
            hover_t,
        );
        Some(solid_brush(
            render_target,
            lerp_rgb(hrgb, brushes.palette.accent_pressed, press_t),
        )?)
    } else if node.role != ButtonRole::Primary && hover_t.max(press_t) > 0.0 {
        Some(solid_brush(
            render_target,
            lerp_rgb(
                tokens::color::CONTROL_FILL,
                tokens::color::SURFACE_SUBTLE,
                hover_t.max(press_t),
            ),
        )?)
    } else {
        None
    };
    let (fill, border, text) = if !node.enabled {
        (
            &brushes.surface_subtle,
            &brushes.border_strong,
            &brushes.text_secondary,
        )
    } else if node.role == ButtonRole::Primary {
        (
            transient.as_ref().unwrap_or(&brushes.accent),
            &brushes.accent_border,
            &brushes.text_on_accent,
        )
    } else {
        (
            transient.as_ref().unwrap_or(&brushes.control_fill),
            &brushes.border_strong,
            &brushes.text_primary,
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
    draw_text(
        render_target,
        formats,
        &node.text,
        TextRole::Body,
        box_,
        text,
        true,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_button_v2(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    overlay: &PresentationOverlay,
    handle: u64,
) -> Result<(), UiBackendError> {
    let mat = brushes.palette.spec.material;
    let r = match mat {
        ThemeMaterial::Mica => 6.0,
        ThemeMaterial::Prism => 3.0,
        ThemeMaterial::Glass => box_.height / 2.0,
    };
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
    let b = if mat == ThemeMaterial::Mica && press_t > 0.25 {
        LayoutBox {
            y: box_.y + 0.5,
            ..box_
        }
    } else {
        box_
    };
    let shape = rounded(b, r);
    let is_pri = node.role == ButtonRole::Primary;
    let text_brush = if !node.enabled {
        &brushes.text_secondary
    } else if is_pri {
        &brushes.text_on_accent
    } else {
        &brushes.text_primary
    };
    unsafe {
        if node.enabled {
            draw_soft_shadow(
                render_target,
                b,
                r,
                brushes,
                is_pri || mat == ThemeMaterial::Glass,
            );
        }
        if !node.enabled {
            render_target.FillRoundedRectangle(&raw const shape, &brushes.surface_subtle);
            render_target.DrawRoundedRectangle(
                &raw const shape,
                &brushes.control_border,
                1.0,
                None::<&ID2D1StrokeStyle>,
            );
        } else if is_pri {
            match mat {
                ThemeMaterial::Mica => {
                    let hrgb = lerp_rgb(
                        brushes.palette.accent,
                        brushes.palette.accent_hover,
                        hover_t,
                    );
                    let rgb = lerp_rgb(hrgb, brushes.palette.accent_pressed, press_t);
                    let fb = solid_brush(render_target, rgb)?;
                    render_target.FillRoundedRectangle(&raw const shape, &fb);
                    let lip = D2D_RECT_F {
                        left: b.x + r * 0.45,
                        top: b.y + b.height - 2.0,
                        right: (b.x + b.width - r * 0.45).max(b.x + r * 0.45),
                        bottom: b.y + b.height,
                    };
                    let lip_b = solid_brush(render_target, brushes.palette.accent_pressed)?;
                    render_target.FillRectangle(&raw const lip, &lip_b);
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        &brushes.accent_border,
                        1.0,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
                ThemeMaterial::Prism => {
                    let stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: rgba_color(brushes.palette.accent, 1.0),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: rgba_color(brushes.palette.accent_border, 1.0),
                        },
                    ];
                    let grad = linear_gradient_brush(
                        render_target,
                        D2D_POINT_2F { x: b.x, y: b.y },
                        D2D_POINT_2F {
                            x: b.x + b.width,
                            y: b.y + b.height,
                        },
                        &stops,
                    )?;
                    render_target.FillRoundedRectangle(&raw const shape, &grad);
                    // Crisp left prism highlight edge.
                    let edge = D2D_RECT_F {
                        left: b.x,
                        top: b.y + 1.0,
                        right: b.x + 3.0,
                        bottom: b.y + b.height - 1.0,
                    };
                    let edge_b = solid_brush(render_target, brushes.palette.accent_highlight)?;
                    render_target.FillRectangle(&raw const edge, &edge_b);
                    if hover_t > 0.01 {
                        let sweep_x = b.x + (b.width * 0.8) * hover_t;
                        let sweep = D2D_RECT_F {
                            left: sweep_x,
                            top: b.y + 1.0,
                            right: (sweep_x + 14.0).min(b.x + b.width),
                            bottom: b.y + b.height - 1.0,
                        };
                        let sw_b = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.24)?;
                        render_target.FillRectangle(&raw const sweep, &sw_b);
                    }
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        &brushes.accent_border,
                        1.0,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
                ThemeMaterial::Glass => {
                    let glow = rounded(
                        LayoutBox {
                            x: b.x,
                            y: b.y + 3.0,
                            width: b.width,
                            height: b.height,
                        },
                        r,
                    );
                    let glow_b = solid_brush_rgba(render_target, brushes.palette.accent, 0.24)?;
                    render_target.FillRoundedRectangle(&raw const glow, &glow_b);
                    let hrgb = lerp_rgb(
                        brushes.palette.accent,
                        brushes.palette.accent_hover,
                        hover_t,
                    );
                    let rgb = lerp_rgb(hrgb, brushes.palette.accent_pressed, press_t);
                    let fb = solid_brush(render_target, rgb)?;
                    render_target.FillRoundedRectangle(&raw const shape, &fb);
                    let sheen = rounded(
                        LayoutBox {
                            x: b.x + r * 0.5,
                            y: b.y + 1.5,
                            width: (b.width - r).max(0.0),
                            height: 4.0,
                        },
                        2.0,
                    );
                    let sb = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.34)?;
                    render_target.FillRoundedRectangle(&raw const sheen, &sb);
                    let rim = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.55)?;
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        &rim,
                        1.25,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
            }
        } else {
            match mat {
                ThemeMaterial::Mica => {
                    let rgb = lerp_rgb(
                        brushes.palette.surface,
                        brushes.palette.surface_subtle,
                        hover_t.max(press_t),
                    );
                    let fb = solid_brush(render_target, rgb)?;
                    render_target.FillRoundedRectangle(&raw const shape, &fb);
                    let lip = D2D_RECT_F {
                        left: b.x + r * 0.45,
                        top: b.y + b.height - 1.5,
                        right: (b.x + b.width - r * 0.45).max(b.x + r * 0.45),
                        bottom: b.y + b.height,
                    };
                    render_target.FillRectangle(&raw const lip, &brushes.track_border);
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        &brushes.control_border,
                        1.0,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
                ThemeMaterial::Prism => {
                    let rgb = lerp_rgb(
                        brushes.palette.surface,
                        brushes.palette.accent_tint,
                        hover_t.max(press_t),
                    );
                    let fb = solid_brush(render_target, rgb)?;
                    render_target.FillRoundedRectangle(&raw const shape, &fb);
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        if hover_t > 0.1 {
                            &brushes.accent
                        } else {
                            &brushes.track_border
                        },
                        1.0,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
                ThemeMaterial::Glass => {
                    let fb = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.72 + hover_t * 0.16)?;
                    let rim = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.94)?;
                    render_target.FillRoundedRectangle(&raw const shape, &fb);
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        &brushes.control_border,
                        0.75,
                        None::<&ID2D1StrokeStyle>,
                    );
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        &rim,
                        1.5,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
            }
        }
    }
    draw_text_semibold(render_target, formats, &node.text, b, text_brush, true);
    Ok(())
}

fn draw_progress_v2(
    render_target: &ID2D1RenderTarget,
    box_: LayoutBox,
    ratio: f32,
    brushes: &PaletteBrushes,
) -> Result<(), UiBackendError> {
    let mat = brushes.palette.spec.material;
    let (bar_h, bar_r) = match mat {
        ThemeMaterial::Mica => (5.0, 2.5),
        ThemeMaterial::Prism => (5.0, 1.0),
        ThemeMaterial::Glass => (8.0, 4.0),
    };
    let bar = LayoutBox {
        x: box_.x,
        y: box_.y + (box_.height - bar_h) / 2.0,
        width: box_.width,
        height: bar_h,
    };
    let bar_shape = rounded(bar, bar_r);
    unsafe {
        let glass_tr = if mat == ThemeMaterial::Glass {
            Some(solid_brush_rgba(render_target, 0x00FF_FFFF, 0.50)?)
        } else {
            None
        };
        render_target.FillRoundedRectangle(
            &raw const bar_shape,
            glass_tr.as_ref().unwrap_or(&brushes.progress_track),
        );
        render_target.DrawRoundedRectangle(
            &raw const bar_shape,
            &brushes.control_border,
            0.75,
            None::<&ID2D1StrokeStyle>,
        );
        if mat == ThemeMaterial::Prism {
            for step in 1..4 {
                let tx = bar.x + bar.width * (step as f32 / 4.0);
                render_target.DrawLine(
                    D2D_POINT_2F { x: tx, y: bar.y },
                    D2D_POINT_2F {
                        x: tx,
                        y: bar.y + bar.height,
                    },
                    &brushes.track_border,
                    1.0,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
        if ratio > 0.0 {
            let filled = LayoutBox {
                width: (bar.width * ratio).max(bar_h).min(bar.width),
                ..bar
            };
            let filled_shape = rounded(filled, bar_r);
            render_target.FillRoundedRectangle(&raw const filled_shape, &brushes.accent);
            if mat == ThemeMaterial::Prism {
                let cap = D2D_RECT_F {
                    left: (filled.x + filled.width - 3.0).max(filled.x),
                    top: filled.y,
                    right: filled.x + filled.width,
                    bottom: filled.y + filled.height,
                };
                let hl = solid_brush(render_target, brushes.palette.accent_highlight)?;
                render_target.FillRectangle(&raw const cap, &hl);
            } else if mat == ThemeMaterial::Glass {
                let sheen = rounded(
                    LayoutBox {
                        x: filled.x + 3.0,
                        y: filled.y + 1.2,
                        width: (filled.width - 6.0).max(0.0),
                        height: 2.0,
                    },
                    1.0,
                );
                render_target.FillRoundedRectangle(&raw const sheen, &brushes.sheen);
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn draw_nav_list(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    focused: bool,
) -> Result<(), UiBackendError> {
    let mat = brushes.palette.spec.material;
    let list_rect = crate::layout::Rect {
        x: box_.x,
        y: box_.y,
        width: box_.width,
        height: box_.height,
    };
    let rects = crate::layout::nav_item_rects(list_rect, &node.options);
    for (idx, (label, item_rect)) in node.options.iter().zip(rects.iter()).enumerate() {
        let selected = idx == node.selected_index;
        let ibox = LayoutBox::from_rect(*item_rect);
        if selected {
            match mat {
                ThemeMaterial::Mica => {
                    let s = rounded(ibox, 6.0);
                    let ind = rounded(
                        LayoutBox {
                            x: ibox.x + 3.0,
                            y: ibox.y + 8.0,
                            width: 3.0,
                            height: ibox.height - 16.0,
                        },
                        1.5,
                    );
                    unsafe {
                        render_target.FillRoundedRectangle(&raw const s, &brushes.accent_tint);
                        render_target.FillRoundedRectangle(&raw const ind, &brushes.accent);
                    }
                }
                ThemeMaterial::Prism => {
                    let s = rounded(ibox, 3.0);
                    let ind = D2D_RECT_F {
                        left: ibox.x,
                        top: ibox.y + 2.0,
                        right: ibox.x + 3.0,
                        bottom: ibox.y + ibox.height - 2.0,
                    };
                    unsafe {
                        render_target.FillRoundedRectangle(&raw const s, &brushes.accent_tint);
                        render_target.FillRectangle(&raw const ind, &brushes.accent);
                        let dot = D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: ibox.x + ibox.width - 10.0,
                                y: ibox.y + ibox.height / 2.0,
                            },
                            radiusX: 2.5,
                            radiusY: 2.5,
                        };
                        let hl = solid_brush(render_target, brushes.palette.accent_highlight)?;
                        render_target.FillEllipse(&raw const dot, &hl);
                    }
                }
                ThemeMaterial::Glass => {
                    let r = ibox.height / 2.0;
                    let s = rounded(ibox, r);
                    draw_soft_shadow(render_target, ibox, r, brushes, false);
                    let white_bg = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.86)?;
                    let rim = solid_brush_rgba(render_target, 0x00FF_FFFF, 0.96)?;
                    unsafe {
                        render_target.FillRoundedRectangle(&raw const s, &white_bg);
                        render_target.DrawRoundedRectangle(
                            &raw const s,
                            &rim,
                            1.25,
                            None::<&ID2D1StrokeStyle>,
                        );
                    }
                }
            }
        }
        if focused && selected {
            let fs = rounded(
                ibox,
                match mat {
                    ThemeMaterial::Prism => 3.0,
                    ThemeMaterial::Glass => ibox.height / 2.0,
                    ThemeMaterial::Mica => 6.0,
                },
            );
            unsafe {
                render_target.DrawRoundedRectangle(
                    &raw const fs,
                    &brushes.accent,
                    1.5,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
        let tbox = LayoutBox {
            x: ibox.x + 14.0,
            y: ibox.y,
            width: (ibox.width - 22.0).max(0.0),
            height: ibox.height,
        };
        if selected {
            draw_text_semibold(render_target, formats, label, tbox, &brushes.accent, false);
        } else {
            draw_text(
                render_target,
                formats,
                label,
                TextRole::Body,
                tbox,
                &brushes.text_secondary,
                false,
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn draw_radio_group(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    focused: bool,
) {
    let mat = brushes.palette.spec.material;
    let is_v2 = brushes.palette.spec.accent != ThemeAccent::LegacyTeal;
    let group_rect = crate::layout::Rect {
        x: box_.x,
        y: box_.y,
        width: box_.width,
        height: box_.height,
    };
    let rects = crate::layout::radio_option_rects(group_rect, &node.options);
    let diameter = crate::layout::RADIO_CIRCLE_SIZE;
    let radius = diameter / 2.0;
    for (idx, (label, opt_rect)) in node.options.iter().zip(rects.iter()).enumerate() {
        let selected = idx == node.selected_index;
        let cy = opt_rect.y + opt_rect.height / 2.0;
        let cx = opt_rect.x + radius;
        let fill = if node.enabled {
            if selected {
                &brushes.accent_tint
            } else {
                &brushes.control_fill
            }
        } else {
            &brushes.surface_subtle
        };
        let border = if !node.enabled {
            &brushes.control_border
        } else if selected || focused {
            &brushes.accent
        } else {
            &brushes.border_strong
        };
        if is_v2 && mat == ThemeMaterial::Prism {
            draw_diamond(
                render_target,
                cx,
                cy,
                radius,
                Some(fill),
                Some((border, if selected { 1.75 } else { 1.25 })),
            );
            if selected {
                draw_diamond(
                    render_target,
                    cx,
                    cy,
                    4.0,
                    Some(if node.enabled {
                        &brushes.accent
                    } else {
                        &brushes.text_secondary
                    }),
                    None,
                );
            }
        } else {
            let outer = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                render_target.FillEllipse(&raw const outer, fill);
                render_target.DrawEllipse(
                    &raw const outer,
                    border,
                    if selected { 1.75 } else { 1.25 },
                    None::<&ID2D1StrokeStyle>,
                );
                if selected {
                    let dot = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: 4.0,
                        radiusY: 4.0,
                    };
                    render_target.FillEllipse(
                        &raw const dot,
                        if node.enabled {
                            &brushes.accent
                        } else {
                            &brushes.text_secondary
                        },
                    );
                    if is_v2 && mat == ThemeMaterial::Glass {
                        let hi = D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: cx - 1.0,
                                y: cy - 2.0,
                            },
                            radiusX: 1.5,
                            radiusY: 1.0,
                        };
                        render_target.FillEllipse(&raw const hi, &brushes.sheen);
                    }
                }
            }
        }
        if !label.is_empty() {
            let label_box = LayoutBox {
                x: opt_rect.x + diameter + 6.0,
                y: opt_rect.y,
                width: (opt_rect.width - diameter - 6.0).max(0.0),
                height: opt_rect.height,
            };
            draw_text(
                render_target,
                formats,
                label,
                TextRole::Body,
                label_box,
                if node.enabled {
                    &brushes.text_primary
                } else {
                    &brushes.text_secondary
                },
                false,
            );
        }
    }
}

fn draw_text_semibold(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    text: &str,
    box_: LayoutBox,
    brush: &ID2D1SolidColorBrush,
    centered: bool,
) {
    if text.is_empty() {
        return;
    }
    let format = formats.format_for_semibold(centered);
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

    #[test]
    fn v2_materials_render_distinct_deterministic_control_frames() -> Result<(), UiBackendError> {
        let mut tree = UiTree::default();
        let root = tree.insert(NodeKind::Root, None)?;
        let split = tree.insert(NodeKind::Split, Some(root))?;
        tree.set_split_width(split, 140)?;
        let left = tree.insert(NodeKind::Card, Some(split))?;
        let nav = tree.insert(NodeKind::NavList, Some(left))?;
        tree.set_nav_items(nav, &["Overview".to_owned(), "Controls".to_owned()])?;
        let right = tree.insert(NodeKind::Card, Some(split))?;
        let btn = tree.insert(NodeKind::Button, Some(right))?;
        tree.set_text(btn, "Run")?;
        tree.set_role(btn, ButtonRole::Primary)?;
        let toggle = tree.insert(NodeKind::Toggle, Some(right))?;
        tree.set_text(toggle, "FX")?;
        tree.set_checked(toggle, true)?;
        let radio = tree.insert(NodeKind::RadioGroup, Some(right))?;
        tree.set_radio_options(radio, &["A".to_owned(), "B".to_owned()])?;
        let slider = tree.insert(NodeKind::Slider, Some(right))?;
        tree.set_slider_range(slider, 0, 100, 60)?;

        let overlay = PresentationOverlay::default();
        let mica = render_frame_with_overlay_and_theme(
            &tree,
            520,
            280,
            &overlay,
            crate::theme::ThemeSpec::parse("terracotta-mica").expect("mica"),
        )?;
        let prism = render_frame_with_overlay_and_theme(
            &tree,
            520,
            280,
            &overlay,
            crate::theme::ThemeSpec::parse("terracotta-prism").expect("prism"),
        )?;
        let glass = render_frame_with_overlay_and_theme(
            &tree,
            520,
            280,
            &overlay,
            crate::theme::ThemeSpec::parse("terracotta-glass").expect("glass"),
        )?;
        let glass2 = render_frame_with_overlay_and_theme(
            &tree,
            520,
            280,
            &overlay,
            crate::theme::ThemeSpec::parse("terracotta-glass").expect("glass"),
        )?;
        assert_ne!(mica.pixels(), prism.pixels());
        assert_ne!(prism.pixels(), glass.pixels());
        assert_ne!(mica.pixels(), glass.pixels());
        assert_eq!(glass.pixels(), glass2.pixels());
        Ok(())
    }

    #[test]
    fn six_desktop_controls_render_deterministically() -> Result<(), UiBackendError> {
        let mut tree = UiTree::new();
        let root = tree.insert(NodeKind::Root, None)?;
        let col = tree.insert(NodeKind::Column, Some(root))?;

        let table = tree.insert(NodeKind::Table, Some(col))?;
        tree.set_table_columns(table, &["File".into(), "Status".into()], 3)?;
        tree.set_table_rows(
            table,
            vec![
                vec!["main.sico".into(), "OK".into()],
                vec!["ui.sico".into(), "Warn".into()],
                vec!["data.sico".into(), "OK".into()],
                vec!["extra.sico".into(), "OK".into()],
            ],
        )?;
        tree.set_selected(table, 1)?;

        let tv = tree.insert(NodeKind::TreeView, Some(col))?;
        tree.set_tree_visible_rows(tv, 3)?;
        tree.set_tree_items(
            tv,
            vec![
                crate::tree::TreeItem {
                    label: "apps".into(),
                    depth: 0,
                    expanded: true,
                    has_children: true,
                },
                crate::tree::TreeItem {
                    label: "gallery-v2.sico".into(),
                    depth: 1,
                    expanded: false,
                    has_children: false,
                },
            ],
        )?;

        let ta = tree.insert(NodeKind::TextArea, Some(col))?;
        tree.set_textarea_rows(ta, 3)?;
        tree.set_text(ta, "line one\nline two")?;
        tree.set_ime_composition(ta, "拼")?;

        let modal = tree.insert(NodeKind::Modal, Some(col))?;
        tree.set_text(modal, "Confirm")?;
        let mtxt = tree.insert(NodeKind::Text, Some(modal))?;
        tree.set_text(mtxt, "Apply changes?")?;
        tree.set_overlay_open(modal, true)?;

        let menu = tree.insert(NodeKind::ContextMenu, Some(col))?;
        tree.set_context_menu_options(menu, &["Copy".into(), "Paste".into()])?;
        tree.set_overlay_anchor(menu, 80, 90)?;
        tree.set_overlay_open(menu, true)?;

        let toast = tree.insert(NodeKind::Toast, Some(col))?;
        tree.push_toast(toast, "Saved cleanly", crate::tokens::BadgeTone::Success)?;

        let overlay = PresentationOverlay::default();
        let theme = crate::theme::ThemeSpec::parse("cobalt-mica").expect("theme");
        let f1 = render_frame_with_overlay_and_theme(&tree, 640, 480, &overlay, theme)?;
        let f2 = render_frame_with_overlay_and_theme(&tree, 640, 480, &overlay, theme)?;
        assert_eq!(f1.pixels(), f2.pixels());
        Ok(())
    }
}

#[allow(clippy::too_many_lines, clippy::items_after_test_module)]
fn draw_table(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    radius: f32,
) -> Result<(), UiBackendError> {
    let shape = rounded(box_, radius);
    unsafe {
        render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
        render_target.DrawRoundedRectangle(
            &raw const shape,
            &brushes.control_border,
            tokens::geometry::BORDER_WIDTH,
            None::<&ID2D1StrokeStyle>,
        );
    }
    let clip = box_.to_rect();
    unsafe {
        render_target.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    let header_h = crate::layout::TABLE_HEADER_HEIGHT;
    let row_h = crate::layout::TABLE_ROW_HEIGHT;
    let header_rect = D2D_RECT_F {
        left: box_.x,
        top: box_.y,
        right: box_.x + box_.width,
        bottom: box_.y + header_h,
    };
    unsafe {
        render_target.FillRectangle(&raw const header_rect, &brushes.surface_subtle);
    }
    let cols = node.table_columns.len().max(1);
    let has_scroll = node.table_rows.len() > node.visible_rows as usize;
    let inner_w = (box_.width - if has_scroll { 8.0 } else { 0.0 }).max(1.0);
    let col_w = inner_w / cols as f32;
    for (ci, col_name) in node.table_columns.iter().enumerate() {
        let cell = LayoutBox {
            x: box_.x + ci as f32 * col_w + 8.0,
            y: box_.y,
            width: (col_w - 14.0).max(0.0),
            height: header_h,
        };
        let cell_clip = cell.to_rect();
        unsafe {
            render_target
                .PushAxisAlignedClip(&raw const cell_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        draw_text(
            render_target,
            formats,
            col_name,
            TextRole::Caption,
            cell,
            &brushes.text_secondary,
            false,
        );
        unsafe {
            render_target.PopAxisAlignedClip();
        }
        if ci > 0 {
            let line = D2D_RECT_F {
                left: box_.x + ci as f32 * col_w,
                top: box_.y,
                right: box_.x + ci as f32 * col_w + 1.0,
                bottom: box_.y + box_.height,
            };
            unsafe {
                render_target.FillRectangle(&raw const line, &brushes.control_border);
            }
        }
    }
    let sep = D2D_RECT_F {
        left: box_.x,
        top: box_.y + header_h - 1.0,
        right: box_.x + box_.width,
        bottom: box_.y + header_h,
    };
    unsafe {
        render_target.FillRectangle(&raw const sep, &brushes.control_border);
    }
    let zebra_brush = solid_brush_rgba(render_target, brushes.palette.surface_subtle, 0.45)?;
    let visible = node.visible_rows as usize;
    for rel in 0..visible {
        let row_idx = node.scroll_row.saturating_add(rel);
        let Some(row) = node.table_rows.get(row_idx) else {
            break;
        };
        let ry = box_.y + header_h + rel as f32 * row_h;
        let rrect = D2D_RECT_F {
            left: box_.x,
            top: ry,
            right: box_.x + inner_w,
            bottom: ry + row_h,
        };
        if row_idx == node.selected_index {
            unsafe {
                render_target.FillRectangle(&raw const rrect, &brushes.accent_tint);
            }
        } else if rel % 2 == 1 {
            unsafe {
                render_target.FillRectangle(&raw const rrect, &zebra_brush);
            }
        }
        for (ci, val) in row.iter().take(cols).enumerate() {
            let cell = LayoutBox {
                x: box_.x + ci as f32 * col_w + 8.0,
                y: ry,
                width: (col_w - 14.0).max(0.0),
                height: row_h,
            };
            let cell_clip = cell.to_rect();
            unsafe {
                render_target
                    .PushAxisAlignedClip(&raw const cell_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            draw_text(
                render_target,
                formats,
                val,
                TextRole::Body,
                cell,
                if row_idx == node.selected_index {
                    &brushes.accent
                } else {
                    &brushes.text_primary
                },
                false,
            );
            unsafe {
                render_target.PopAxisAlignedClip();
            }
        }
        let rline = D2D_RECT_F {
            left: box_.x,
            top: ry + row_h - 1.0,
            right: box_.x + inner_w,
            bottom: ry + row_h,
        };
        unsafe {
            render_target.FillRectangle(&raw const rline, &brushes.surface_subtle);
        }
    }
    if has_scroll {
        let track_y = box_.y + header_h + 4.0;
        let track_h = (box_.height - header_h - 8.0).max(12.0);
        let total = node.table_rows.len() as f32;
        let thumb_h = (track_h * (visible as f32 / total)).clamp(16.0, track_h);
        let max_scroll = (node.table_rows.len().saturating_sub(visible)) as f32;
        let frac = if max_scroll > 0.0 {
            (node.scroll_row as f32 / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb = LayoutBox {
            x: box_.x + box_.width - 6.0,
            y: track_y + (track_h - thumb_h) * frac,
            width: 4.0,
            height: thumb_h,
        };
        unsafe {
            render_target.FillRoundedRectangle(&rounded(thumb, 2.0), &brushes.track_border);
        }
    }
    unsafe {
        render_target.PopAxisAlignedClip();
    }
    Ok(())
}

#[allow(clippy::unnecessary_wraps, clippy::items_after_test_module)]
fn draw_tree_view(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    radius: f32,
) -> Result<(), UiBackendError> {
    let shape = rounded(box_, radius);
    unsafe {
        render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
        render_target.DrawRoundedRectangle(
            &raw const shape,
            &brushes.control_border,
            tokens::geometry::BORDER_WIDTH,
            None::<&ID2D1StrokeStyle>,
        );
    }
    let clip = box_.to_rect();
    unsafe {
        render_target.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    let visible = crate::layout::visible_tree_indices(&node.tree_items);
    let row_h = crate::layout::TREE_ROW_HEIGHT;
    for rel in 0..(node.visible_rows as usize) {
        let Some(&idx) = visible.get(node.scroll_row.saturating_add(rel)) else {
            break;
        };
        let item = &node.tree_items[idx];
        let ry = box_.y + rel as f32 * row_h;
        if idx == node.selected_index {
            let rrect = D2D_RECT_F {
                left: box_.x + 2.0,
                top: ry + 2.0,
                right: box_.x + box_.width - 2.0,
                bottom: ry + row_h - 2.0,
            };
            unsafe {
                render_target.FillRectangle(&raw const rrect, &brushes.accent_tint);
            }
        }
        let indent = f32::from(item.depth) * crate::layout::TREE_INDENT_PX + 10.0;
        let prefix = if item.has_children {
            if item.expanded { "▾ " } else { "▸ " }
        } else {
            "  "
        };
        let label = format!("{prefix}{}", item.label);
        let cell = LayoutBox {
            x: box_.x + indent,
            y: ry,
            width: (box_.width - indent - 8.0).max(0.0),
            height: row_h,
        };
        draw_text(
            render_target,
            formats,
            &label,
            TextRole::Body,
            cell,
            if idx == node.selected_index {
                &brushes.accent
            } else {
                &brushes.text_primary
            },
            false,
        );
    }
    unsafe {
        render_target.PopAxisAlignedClip();
    }
    Ok(())
}

#[allow(
    clippy::too_many_lines,
    clippy::unnecessary_wraps,
    clippy::items_after_test_module
)]
fn draw_text_area(
    render_target: &ID2D1RenderTarget,
    formats: &TextFormats,
    node: &crate::tree::UiNode,
    box_: LayoutBox,
    brushes: &PaletteBrushes,
    radius: f32,
    focused: bool,
) -> Result<(), UiBackendError> {
    let shape = rounded(box_, radius);
    unsafe {
        render_target.FillRoundedRectangle(
            &raw const shape,
            if node.enabled {
                &brushes.control_fill
            } else {
                &brushes.surface_subtle
            },
        );
        render_target.DrawRoundedRectangle(
            &raw const shape,
            if focused {
                &brushes.accent
            } else {
                &brushes.track_border
            },
            if focused {
                1.5
            } else {
                tokens::geometry::BORDER_WIDTH
            },
            None::<&ID2D1StrokeStyle>,
        );
    }
    let clip = box_.to_rect();
    unsafe {
        render_target.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    let pad_x = tokens::geometry::CONTROL_PADDING_H;
    let pad_y = tokens::geometry::CONTROL_PADDING_V;
    let line_h = crate::layout::TEXTAREA_LINE_HEIGHT;
    let combined = if node.ime_composition.is_empty() {
        node.text.clone()
    } else {
        format!("{}{}", node.text, node.ime_composition)
    };
    if combined.is_empty() {
        let cell = LayoutBox {
            x: box_.x + pad_x,
            y: box_.y + pad_y,
            width: (box_.width - pad_x * 2.0).max(0.0),
            height: line_h,
        };
        draw_text(
            render_target,
            formats,
            &node.placeholder,
            TextRole::Body,
            cell,
            &brushes.text_secondary,
            false,
        );
    } else {
        let lines: Vec<&str> = combined.split('\n').collect();
        for (rel, line) in lines
            .iter()
            .skip(node.scroll_row)
            .take(node.textarea_rows as usize)
            .enumerate()
        {
            let cell = LayoutBox {
                x: box_.x + pad_x,
                y: box_.y + pad_y + rel as f32 * line_h,
                width: (box_.width - pad_x * 2.0).max(0.0),
                height: line_h,
            };
            draw_text(
                render_target,
                formats,
                line,
                TextRole::Body,
                cell,
                &brushes.text_primary,
                false,
            );
        }
        if focused || !node.ime_composition.is_empty() {
            let last_vis = lines
                .len()
                .saturating_sub(1)
                .saturating_sub(node.scroll_row)
                .min(node.textarea_rows.saturating_sub(1) as usize);
            let last_line = lines.last().copied().unwrap_or("");
            let caret_x = (box_.x + pad_x + last_line.chars().count() as f32 * 8.0)
                .min(box_.x + box_.width - pad_x);
            let caret_y = box_.y + pad_y + last_vis as f32 * line_h + 2.0;
            if !node.ime_composition.is_empty() {
                let comp_w = (node.ime_composition.chars().count() as f32 * 14.0).max(12.0);
                let uline = D2D_RECT_F {
                    left: (caret_x - comp_w).max(box_.x + pad_x),
                    top: caret_y + line_h - 4.0,
                    right: caret_x,
                    bottom: caret_y + line_h - 2.0,
                };
                unsafe {
                    render_target.FillRectangle(&raw const uline, &brushes.accent);
                }
            }
            let caret = D2D_RECT_F {
                left: caret_x,
                top: caret_y,
                right: caret_x + 1.5,
                bottom: caret_y + line_h - 4.0,
            };
            unsafe {
                render_target.FillRectangle(&raw const caret, &brushes.accent);
            }
        }
    }
    unsafe {
        render_target.PopAxisAlignedClip();
    }
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::items_after_test_module
)]
fn draw_overlays(
    tree: &UiTree,
    render_target: &ID2D1RenderTarget,
    factory: &ID2D1Factory,
    boxes: &Layout,
    overlay: &PresentationOverlay,
    formats: &TextFormats,
    brushes: &PaletteBrushes,
    bitmaps: &mut BitmapCache,
    frosted_backdrop: Option<&ID2D1Bitmap>,
) -> Result<(), UiBackendError> {
    let is_v2 = brushes.palette.spec.accent != ThemeAccent::LegacyTeal;
    let panel_r = if is_v2 {
        f32::from(brushes.palette.panel_radius_px)
    } else {
        tokens::geometry::PANEL_RADIUS
    };
    let ctrl_r = if is_v2 {
        f32::from(brushes.palette.control_radius_px)
    } else {
        tokens::geometry::CORNER_RADIUS
    };
    // 1. Open Modals (dimmed scrim + card + title + close + children).
    for (handle, node) in tree.iter() {
        if node.kind == NodeKind::Modal
            && node.overlay_open
            && let Some(rect) = boxes.rect(handle)
            && rect.width > 0.0
        {
            let scrim = solid_brush_rgba(render_target, 0x0011_1827, 0.34)?;
            let full = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: boxes.width() as f32,
                bottom: boxes.height() as f32,
            };
            unsafe {
                render_target.FillRectangle(&raw const full, &scrim);
            }
            let box_ = LayoutBox::from_rect(rect);
            draw_soft_shadow(render_target, box_, panel_r, brushes, true);
            let shape = rounded(box_, panel_r);
            unsafe {
                render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    &brushes.border_strong,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
            let title_box = LayoutBox {
                x: box_.x + 20.0,
                y: box_.y + 6.0,
                width: (box_.width - 64.0).max(0.0),
                height: crate::layout::MODAL_HEADER_HEIGHT - 8.0,
            };
            draw_text(
                render_target,
                formats,
                &node.text,
                TextRole::Subtitle,
                title_box,
                &brushes.text_primary,
                false,
            );
            let close_r = LayoutBox::from_rect(crate::layout::modal_close_rect(rect));
            draw_text(
                render_target,
                formats,
                "×",
                TextRole::Subtitle,
                close_r,
                &brushes.text_secondary,
                true,
            );
            let hline = D2D_RECT_F {
                left: box_.x,
                top: box_.y + crate::layout::MODAL_HEADER_HEIGHT,
                right: box_.x + box_.width,
                bottom: box_.y + crate::layout::MODAL_HEADER_HEIGHT + 1.0,
            };
            unsafe {
                render_target.FillRectangle(&raw const hline, &brushes.control_border);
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
                    frosted_backdrop,
                )?;
            }
        }
    }
    // 2. Active Toast notifications (top-right stack).
    for (handle, node) in tree.iter() {
        if node.kind == NodeKind::Toast
            && !node.toasts.is_empty()
            && let Some(rect) = boxes.rect(handle)
        {
            let rects = crate::layout::toast_item_rects(rect, node.toasts.len());
            for (item, trect) in node.toasts.iter().zip(rects.iter()) {
                let tbox = LayoutBox::from_rect(*trect);
                draw_soft_shadow(render_target, tbox, ctrl_r, brushes, true);
                let shape = rounded(tbox, ctrl_r);
                unsafe {
                    render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
                    render_target.DrawRoundedRectangle(
                        &raw const shape,
                        &brushes.control_border,
                        tokens::geometry::BORDER_WIDTH,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
                let tone_rgb = match item.tone {
                    crate::tokens::BadgeTone::Neutral => brushes.palette.text_secondary,
                    crate::tokens::BadgeTone::Accent => brushes.palette.accent,
                    crate::tokens::BadgeTone::Success => brushes.palette.success,
                    crate::tokens::BadgeTone::Warning => brushes.palette.warning,
                    crate::tokens::BadgeTone::Error => brushes.palette.error,
                };
                let bar_brush = solid_brush(render_target, tone_rgb)?;
                let bar = D2D_RECT_F {
                    left: tbox.x,
                    top: tbox.y + 4.0,
                    right: tbox.x + 4.0,
                    bottom: tbox.y + tbox.height - 4.0,
                };
                unsafe {
                    render_target.FillRectangle(&raw const bar, &bar_brush);
                }
                let text_box = LayoutBox {
                    x: tbox.x + 12.0,
                    y: tbox.y,
                    width: (tbox.width - 20.0).max(0.0),
                    height: tbox.height,
                };
                draw_text(
                    render_target,
                    formats,
                    &item.message,
                    TextRole::Body,
                    text_box,
                    &brushes.text_primary,
                    false,
                );
            }
        }
    }
    // 3. Open ContextMenus (topmost overlay).
    for (handle, node) in tree.iter() {
        if node.kind == NodeKind::ContextMenu
            && node.overlay_open
            && let Some(rect) = boxes.rect(handle)
            && rect.width > 0.0
        {
            let mbox = LayoutBox::from_rect(rect);
            draw_soft_shadow(render_target, mbox, ctrl_r, brushes, true);
            let shape = rounded(mbox, ctrl_r);
            unsafe {
                render_target.FillRoundedRectangle(&raw const shape, &brushes.control_fill);
                render_target.DrawRoundedRectangle(
                    &raw const shape,
                    &brushes.border_strong,
                    tokens::geometry::BORDER_WIDTH,
                    None::<&ID2D1StrokeStyle>,
                );
            }
            for (idx, opt) in node.options.iter().enumerate() {
                let iy = mbox.y + 4.0 + idx as f32 * crate::layout::CONTEXT_MENU_ITEM_HEIGHT;
                if idx == node.selected_index {
                    let hl = D2D_RECT_F {
                        left: mbox.x + 4.0,
                        top: iy,
                        right: mbox.x + mbox.width - 4.0,
                        bottom: iy + crate::layout::CONTEXT_MENU_ITEM_HEIGHT,
                    };
                    unsafe {
                        render_target.FillRectangle(&raw const hl, &brushes.accent_tint);
                    }
                }
                let cell = LayoutBox {
                    x: mbox.x + 12.0,
                    y: iy,
                    width: (mbox.width - 24.0).max(0.0),
                    height: crate::layout::CONTEXT_MENU_ITEM_HEIGHT,
                };
                draw_text(
                    render_target,
                    formats,
                    opt,
                    TextRole::Body,
                    cell,
                    if idx == node.selected_index {
                        &brushes.accent
                    } else {
                        &brushes.text_primary
                    },
                    false,
                );
            }
        }
    }
    Ok(())
}
