//! The frozen Prism v1 token table (STEP-0716, Sico Prism DESIGN.md §3–§5).
//!
//! Every value in this module is part of the v1 renderer contract. The table
//! is constant: no token may be derived from the environment (system theme,
//! DPI scale, locale, accent colour, clock), because the frame corpus hashes
//! the rendered output and an environment-derived token would silently change
//! those hashes.
//!
//! A token change is a new renderer version — bump [`TOKEN_SET_VERSION`],
//! re-freeze the frame corpus and publish the new digests. Pixel-perfect
//! `WinUI 3` parity is explicitly **not** claimed; this token set replaces the
//! earlier `fluent-subset-v0` (ADR-0018 §2) with the Sico Prism design system.

/// Identity of the frozen token set.
///
/// Bump this on any token change; the frame corpus records it.
pub const TOKEN_SET_VERSION: &str = "prism-v1.1";

/// The Sico Prism core colour ramp (DESIGN.md §3).
///
/// Values are `0xRRGGBB`; `to_color_f` decodes them for Direct2D.
pub mod color {
    /// Primary accent (Prism teal, `#007C83`).
    pub const ACCENT: u32 = 0x0000_7C83;
    /// Accent border / hover stroke (`#006A70`).
    pub const ACCENT_BORDER: u32 = 0x0000_6A70;
    /// Accent hover fill (`#006A70`); the explicit `accent-hover` role.
    pub const ACCENT_HOVER: u32 = 0x0000_6A70;
    /// Accent pressed fill (`#00585E`).
    pub const ACCENT_PRESSED: u32 = 0x0000_585E;
    /// Small-area brand highlight / decorative bright edge (`#18B7B0`).
    pub const ACCENT_HIGHLIGHT: u32 = 0x0018_B7B0;
    /// Window background (warm paper white, `#F5F4F0`).
    pub const BACKGROUND: u32 = 0x00F5_F4F0;
    /// Raised surface (input, preview, primary card, `#FFFFFF`).
    pub const SURFACE: u32 = 0x00FF_FFFF;
    /// Subtle surface (grouping, track, inactive content, `#ECEBE6`).
    pub const SURFACE_SUBTLE: u32 = 0x00EC_EBE6;
    /// Control fill for secondary controls (`#FFFFFF`).
    pub const CONTROL_FILL: u32 = 0x00FF_FFFF;
    /// Decorative control/divider border (`#C9CDD0`).
    pub const CONTROL_BORDER: u32 = 0x00C9_CDD0;
    /// Strong interactive-control boundary (`#858B91`).
    pub const BORDER_STRONG: u32 = 0x0085_8B91;
    /// Primary text (`#1D232A`).
    pub const TEXT_PRIMARY: u32 = 0x001D_232A;
    /// Secondary text (`#56616C`).
    pub const TEXT_SECONDARY: u32 = 0x0056_616C;
    /// Text drawn on the accent fill (`#FFFFFF`).
    pub const TEXT_ON_ACCENT: u32 = 0x00FF_FFFF;
    /// Progress track (unfilled part, `#ECEBE6`).
    pub const PROGRESS_TRACK: u32 = 0x00EC_EBE6;
    /// Image-preview placeholder fill (`#ECEBE6`).
    pub const IMAGE_PLACEHOLDER: u32 = 0x00EC_EBE6;
    /// Recoverable-warning state (`#8A4B00`).
    pub const WARNING: u32 = 0x008A_4B00;
    /// Failure / refusal / destructive state (`#B3261E`).
    pub const ERROR: u32 = 0x00B3_261E;
    /// Completed-and-confirmed state (`#237A57`).
    pub const SUCCESS: u32 = 0x0023_7A57;
}

/// Control geometry, in 96-DPI logical pixels (DESIGN.md §5.1).
pub mod geometry {
    /// Corner radius of buttons, dropdowns and the progress bar.
    pub const CORNER_RADIUS: f32 = 4.0;
    /// Corner radius of cards, preview areas and dialogs (`radius.panel`).
    pub const PANEL_RADIUS: f32 = 6.0;
    /// Border stroke width (`border.default`).
    pub const BORDER_WIDTH: f32 = 1.0;
    /// Keyboard focus ring stroke width (`border.focus`).
    pub const FOCUS_BORDER_WIDTH: f32 = 2.0;
    /// Height of a button or dropdown.
    pub const CONTROL_HEIGHT: f32 = 32.0;
    /// Horizontal padding inside a control.
    pub const CONTROL_PADDING_H: f32 = 12.0;
    /// Vertical padding inside a control.
    pub const CONTROL_PADDING_V: f32 = 6.0;
    /// Gap between sibling controls (the 4px-grid `space.3` step; the value
    /// matches STEPS.md Task 2 Step 3). DESIGN.md §5.1 names `space.4` (16px,
    /// [`SPACE_4`]) the default control spacing — the frozen corpus uses the
    /// 12px `SPACING` above, so that is the value the layout and frame corpora
    /// freeze on.
    pub const SPACING: f32 = 12.0;
    /// Padding between the window edge and its content (`space.6`).
    pub const WINDOW_PADDING: f32 = 24.0;
    /// The 4px base-grid step `space.1` (icon interior, tightly related items).
    pub const SPACE_1: f32 = 4.0;
    /// The 4px base-grid step `space.2` (control interior, adjacent states).
    pub const SPACE_2: f32 = 8.0;
    /// The 4px base-grid step `space.4` (default control spacing, DESIGN.md §5.1).
    pub const SPACE_4: f32 = 16.0;
    /// The 4px base-grid step `space.5` (group interior padding).
    pub const SPACE_5: f32 = 20.0;
    /// The 4px base-grid step `space.8` (large section gaps).
    pub const SPACE_8: f32 = 32.0;
    /// Height of a progress bar.
    pub const PROGRESS_HEIGHT: f32 = 4.0;
    /// Corner radius of a progress bar.
    pub const PROGRESS_RADIUS: f32 = 2.0;
    /// Minimum width of a button.
    pub const MIN_BUTTON_WIDTH: f32 = 80.0;
    /// Reserved width of the dropdown chevron.
    pub const DROPDOWN_CHEVRON_WIDTH: f32 = 20.0;
    /// Width of the dropdown chevron stroke.
    pub const DROPDOWN_CHEVRON_STROKE: f32 = 1.5;
    /// Maximum rendered width of a single text run before it is clipped.
    pub const TEXT_MAX_WIDTH: f32 = 4096.0;
}

/// The Segoe UI Variable type ramp (DESIGN.md §4.2).
pub mod typography {
    /// Font family requested from DirectWrite.
    pub const FONT_FAMILY: &str = "Segoe UI Variable";
    /// Locale requested from DirectWrite.
    pub const LOCALE: &str = "en-us";
    /// Display size (launch / about page, used sparingly).
    pub const DISPLAY_SIZE: f32 = 28.0;
    /// Display line height.
    pub const DISPLAY_LINE_HEIGHT: f32 = 36.0;
    /// Title size.
    pub const TITLE_SIZE: f32 = 24.0;
    /// Title line height.
    pub const TITLE_LINE_HEIGHT: f32 = 32.0;
    /// Section (content partition) size; `SUBTITLE_SIZE` is the section role.
    pub const SECTION_SIZE: f32 = 18.0;
    /// Section line height; `SUBTITLE_LINE_HEIGHT` is the section role.
    pub const SECTION_LINE_HEIGHT: f32 = 26.0;
    /// Subtitle size.
    pub const SUBTITLE_SIZE: f32 = 18.0;
    /// Subtitle line height.
    pub const SUBTITLE_LINE_HEIGHT: f32 = 26.0;
    /// Body size.
    pub const BODY_SIZE: f32 = 14.0;
    /// Body line height.
    pub const BODY_LINE_HEIGHT: f32 = 22.0;
    /// Label size (field / group label).
    pub const LABEL_SIZE: f32 = 13.0;
    /// Label line height.
    pub const LABEL_LINE_HEIGHT: f32 = 20.0;
    /// Caption size.
    pub const CAPTION_SIZE: f32 = 12.0;
    /// Caption line height.
    pub const CAPTION_LINE_HEIGHT: f32 = 18.0;
    /// Code / path / hash size.
    pub const CODE_SIZE: f32 = 13.0;
    /// Code line height.
    pub const CODE_LINE_HEIGHT: f32 = 20.0;
    /// Monospace font family requested for `TextRole::Code`.
    pub const CODE_FONT_FAMILY: &str = "Consolas";
    /// Free-for-commercial-use CJK+Latin UI font for `prism-v2` themes (SIL OFL 1.1).
    pub const V2_FONT_FAMILY: &str = "Noto Sans SC";
    /// Free-for-commercial-use monospace font for `prism-v2` `TextRole::Code` (SIL OFL 1.1).
    pub const V2_CODE_FONT_FAMILY: &str = "Cascadia Mono";
}

/// The five text roles the renderer draws (`Body` is the frozen v1 default).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextRole {
    /// Small secondary text.
    Caption,
    /// Default body text.
    Body,
    /// Emphasised section heading text.
    Subtitle,
    /// Page heading text.
    Title,
    /// Monospace code / path / token text.
    Code,
}

impl TextRole {
    /// Decodes a numeric `ui@2` text-role discriminant (`0=Body`, `1=Title`,
    /// `2=Subtitle`, `3=Caption`, `4=Code`). Returns `None` for out-of-range.
    #[must_use]
    pub const fn from_u64(code: u64) -> Option<Self> {
        match code {
            0 => Some(Self::Body),
            1 => Some(Self::Title),
            2 => Some(Self::Subtitle),
            3 => Some(Self::Caption),
            4 => Some(Self::Code),
            _ => None,
        }
    }

    /// Font size in logical pixels.
    #[must_use]
    pub const fn size(self) -> f32 {
        match self {
            Self::Caption => typography::CAPTION_SIZE,
            Self::Body => typography::BODY_SIZE,
            Self::Subtitle => typography::SUBTITLE_SIZE,
            Self::Title => typography::TITLE_SIZE,
            Self::Code => typography::CODE_SIZE,
        }
    }

    /// Line height in logical pixels.
    #[must_use]
    pub const fn line_height(self) -> f32 {
        match self {
            Self::Caption => typography::CAPTION_LINE_HEIGHT,
            Self::Body => typography::BODY_LINE_HEIGHT,
            Self::Subtitle => typography::SUBTITLE_LINE_HEIGHT,
            Self::Title => typography::TITLE_LINE_HEIGHT,
            Self::Code => typography::CODE_LINE_HEIGHT,
        }
    }
}

/// Semantic tone for a `Badge` status pill primitive (`ui@2`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BadgeTone {
    /// Neutral informational tag.
    Neutral,
    /// Active theme accent tag.
    Accent,
    /// Positive / verified state tag.
    Success,
    /// Caution / recoverable warning tag.
    Warning,
    /// Error / refusal state tag.
    Error,
}

impl BadgeTone {
    /// Decodes a numeric `ui@2` badge-tone discriminant (`0..=4`).
    #[must_use]
    pub const fn from_u64(code: u64) -> Option<Self> {
        match code {
            0 => Some(Self::Neutral),
            1 => Some(Self::Accent),
            2 => Some(Self::Success),
            3 => Some(Self::Warning),
            4 => Some(Self::Error),
            _ => None,
        }
    }
}

/// Splits a packed `0xRRGGBB` token into normalised D2D colour channels.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn to_color_f(rgb: u32) -> (f32, f32, f32, f32) {
    let red = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let green = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let blue = (rgb & 0xFF) as f32 / 255.0;
    (red, green, blue, 1.0)
}

#[cfg(test)]
mod tests {
    use super::{TOKEN_SET_VERSION, color, geometry, typography};

    #[test]
    fn prism_v1_tokens_are_frozen() {
        assert_eq!(TOKEN_SET_VERSION, "prism-v1.1");
        assert_eq!(color::ACCENT, 0x0000_7C83);
        assert_eq!(color::BORDER_STRONG, 0x0085_8B91);
        assert_eq!(color::BACKGROUND, 0x00F5_F4F0);
        assert_eq!(color::TEXT_PRIMARY, 0x001D_232A);
        assert_eq!(color::TEXT_SECONDARY, 0x0056_616C);
        assert_eq!(color::SUCCESS, 0x0023_7A57);
        assert_eq!(geometry::WINDOW_PADDING, 24.0);
        assert_eq!(geometry::MIN_BUTTON_WIDTH, 80.0);
        assert_eq!(typography::TITLE_SIZE, 24.0);
        assert_eq!(typography::BODY_LINE_HEIGHT, 22.0);
    }
}
