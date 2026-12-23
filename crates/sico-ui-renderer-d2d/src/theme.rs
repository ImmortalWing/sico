//! `prism-v2` theme palettes and surface materials (DESIGN.md §7).
//!
//! This module is intentionally **additive and pure**: it does not alter the
//! frozen [`crate::tokens`] `prism-v1.1` baseline, and it reads zero ambient
//! environment state (no wall clock, system theme, wallpaper, locale, or live
//! DPI). Every [`ThemePalette`] is a pure function of `(ThemeAccent,
//! ThemeMaterial)`.
//!
//! Material engine note: `prism-v2` themes (`Terracotta`/`Cobalt`) render
//! pure deterministic Mica satin gradients, Prism crystal caustic bands +
//! iridescent edges, and Glass 16px box-blurred frosted backdrops with subtle
//! etched noise and 135° specular rims — with zero desktop wallpaper, clock,
//! OS theme, or RNG reads. `LegacyTeal` (`prism-v1.1`) remains strictly
//! opaque and byte-identical to its frozen baseline.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::tokens::color as v1;

/// Token-set identity for the additive `prism-v2` theme definitions.
pub const THEME_V2_VERSION: &str = "prism-v2-draft";

/// Default runtime theme id: keeps frozen `prism-v1.1` byte-identical unless
/// the caller explicitly selects a `prism-v2` theme via [`set_active_theme`].
static ACTIVE_THEME_CODE: AtomicU8 = AtomicU8::new(0);

/// List of valid CLI/API theme names accepted by [`ThemeSpec::parse`].
pub const SUPPORTED_THEME_NAMES: &str = "v1, prism-v1.1, terracotta-mica, terracotta-prism, terracotta-glass, cobalt-mica, cobalt-prism, cobalt-glass";

const fn encode_theme(spec: ThemeSpec) -> u8 {
    let accent = match spec.accent {
        ThemeAccent::LegacyTeal => 0,
        ThemeAccent::Terracotta => 1,
        ThemeAccent::Cobalt => 2,
    };
    let material = match spec.material {
        ThemeMaterial::Prism => 0,
        ThemeMaterial::Mica => 1,
        ThemeMaterial::Glass => 2,
    };
    accent * 3 + material
}

const fn decode_theme(code: u8) -> ThemeSpec {
    let accent = match code / 3 {
        1 => ThemeAccent::Terracotta,
        2 => ThemeAccent::Cobalt,
        _ => ThemeAccent::LegacyTeal,
    };
    let material = match code % 3 {
        1 => ThemeMaterial::Mica,
        2 => ThemeMaterial::Glass,
        _ => ThemeMaterial::Prism,
    };
    ThemeSpec { accent, material }
}

/// Returns the currently selected renderer theme (`LegacyTeal` + `Prism` by
/// default so existing frozen `prism-v1.1` corpora remain byte-identical).
#[must_use]
pub fn active_theme() -> ThemeSpec {
    decode_theme(ACTIVE_THEME_CODE.load(Ordering::Relaxed))
}

/// Sets the active renderer theme explicitly (no environment/clock reads).
pub fn set_active_theme(spec: ThemeSpec) {
    ACTIVE_THEME_CODE.store(encode_theme(spec), Ordering::Relaxed);
}

/// First-class accent families (orthogonal to [`ThemeMaterial`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThemeAccent {
    /// Frozen `prism-v1.1` teal accent (`#007C83`). Retained for v1 parity only.
    LegacyTeal,
    /// Warm Terracotta accent (`#C2410C`), `prism-v2` default warm theme.
    Terracotta,
    /// Cool Cobalt accent (`#2563EB`), `prism-v2` engineering theme.
    Cobalt,
}

/// Surface material themes (orthogonal to [`ThemeAccent`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThemeMaterial {
    /// Low-saturation layered paper/cool-neutral surface with crisp 1px edges.
    Mica,
    /// Crisp pure-white elevated cards with geometric separators and accent edge.
    Prism,
    /// Frosted-glass target contract (degrades honestly to opaque until blur exists).
    Glass,
}

/// Complete deterministic theme selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThemeSpec {
    pub accent: ThemeAccent,
    pub material: ThemeMaterial,
}

impl Default for ThemeSpec {
    fn default() -> Self {
        Self {
            accent: ThemeAccent::Terracotta,
            material: ThemeMaterial::Mica,
        }
    }
}

/// Physical motion profile bound to each surface material (interactive mode only).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MotionProfile {
    /// Frozen `prism-v1.1` cubic ease-out (`120 / 160 / 180 ms`).
    Legacy,
    /// Mica: calm quartic deceleration with zero overshoot (`140 / 180 / 200 ms`).
    MicaCalm,
    /// Prism: crisp optical quintic snap (`75 / 110 / 120 ms`).
    PrismSnap,
    /// Glass: underdamped liquid spring with gentle ~5.8% settle (`220 / 260 / 240 ms`).
    GlassSpring,
}

impl MotionProfile {
    /// Hover / press transition duration in milliseconds.
    #[must_use]
    pub const fn hover_press_ms(self) -> u64 {
        match self {
            Self::Legacy => 120,
            Self::MicaCalm => 140,
            Self::PrismSnap => 75,
            Self::GlassSpring => 220,
        }
    }

    /// Popup expand transition duration in milliseconds.
    #[must_use]
    pub const fn popup_expand_ms(self) -> u64 {
        match self {
            Self::Legacy => 160,
            Self::MicaCalm => 180,
            Self::PrismSnap => 110,
            Self::GlassSpring => 260,
        }
    }

    /// Focus / overlay fade transition duration in milliseconds.
    #[must_use]
    pub const fn overlay_fade_ms(self) -> u64 {
        match self {
            Self::Legacy => 180,
            Self::MicaCalm => 200,
            Self::PrismSnap => 120,
            Self::GlassSpring => 240,
        }
    }
}

/// Resolved concrete colour and geometry tokens for one [`ThemeSpec`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThemePalette {
    pub spec: ThemeSpec,
    pub accent: u32,
    pub accent_border: u32,
    pub accent_hover: u32,
    pub accent_pressed: u32,
    pub accent_highlight: u32,
    pub background: u32,
    pub surface: u32,
    pub surface_subtle: u32,
    pub control_border: u32,
    pub border_strong: u32,
    pub accent_tint: u32,
    pub track_border: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_on_accent: u32,
    pub warning: u32,
    pub error: u32,
    pub success: u32,
    pub control_radius_px: u8,
    pub panel_radius_px: u8,
    /// Proposed blur radius for `Glass` when the backend implements backdrop blur.
    pub glass_blur_px: u8,
    /// Explicit honesty flag: `true` for v2 Glass (16px offline box blur).
    pub supports_backdrop_blur: bool,
    /// Interactive motion curve & timing profile bound to this material.
    pub motion: MotionProfile,
}

impl ThemeSpec {
    /// Parses an explicit theme identifier (case-insensitive ASCII).
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        let spec = match lower.as_str() {
            "v1" | "prism-v1.1" | "teal" => Self {
                accent: ThemeAccent::LegacyTeal,
                material: ThemeMaterial::Prism,
            },
            "terracotta" | "terracotta-mica" => Self {
                accent: ThemeAccent::Terracotta,
                material: ThemeMaterial::Mica,
            },
            "terracotta-prism" => Self {
                accent: ThemeAccent::Terracotta,
                material: ThemeMaterial::Prism,
            },
            "terracotta-glass" => Self {
                accent: ThemeAccent::Terracotta,
                material: ThemeMaterial::Glass,
            },
            "cobalt" | "cobalt-prism" => Self {
                accent: ThemeAccent::Cobalt,
                material: ThemeMaterial::Prism,
            },
            "cobalt-mica" => Self {
                accent: ThemeAccent::Cobalt,
                material: ThemeMaterial::Mica,
            },
            "cobalt-glass" => Self {
                accent: ThemeAccent::Cobalt,
                material: ThemeMaterial::Glass,
            },
            _ => return None,
        };
        Some(spec)
    }

    /// Resolves this theme spec into a deterministic [`ThemePalette`].
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub const fn resolve(self) -> ThemePalette {
        let (accent, accent_border, accent_hover, accent_pressed, accent_highlight, warm_bg) =
            match self.accent {
                ThemeAccent::LegacyTeal => (
                    v1::ACCENT,
                    v1::ACCENT_BORDER,
                    v1::ACCENT_HOVER,
                    v1::ACCENT_PRESSED,
                    v1::ACCENT_HIGHLIGHT,
                    v1::BACKGROUND,
                ),
                ThemeAccent::Terracotta => (
                    0x00C2_410C,
                    0x009A_3412,
                    0x009A_3412,
                    0x007C_2D12,
                    0x00FB_923C,
                    0x00F8_F7F5,
                ),
                ThemeAccent::Cobalt => (
                    0x0025_63EB,
                    0x001D_4ED8,
                    0x001D_4ED8,
                    0x001E_40AF,
                    0x0060_A5FA,
                    0x00F6_F9FC,
                ),
            };

        let (background, surface, surface_subtle, control_border, glass_blur_px) = match self
            .material
        {
            ThemeMaterial::Mica => match self.accent {
                ThemeAccent::LegacyTeal => (
                    warm_bg,
                    v1::SURFACE,
                    v1::SURFACE_SUBTLE,
                    v1::CONTROL_BORDER,
                    0,
                ),
                ThemeAccent::Terracotta => (0x00F6_F5F4, 0x00FF_FFFF, 0x00EE_ECE9, 0x00DA_D6D0, 0),
                ThemeAccent::Cobalt => (0x00F3_F6FA, 0x00FF_FFFF, 0x00EA_EFF6, 0x00CF_D8E4, 0),
            },
            ThemeMaterial::Prism => match self.accent {
                ThemeAccent::LegacyTeal => (
                    warm_bg,
                    v1::SURFACE,
                    v1::SURFACE_SUBTLE,
                    v1::CONTROL_BORDER,
                    0,
                ),
                ThemeAccent::Terracotta => (0x00F9_F8F7, v1::SURFACE, 0x00F1_EFEC, 0x00D5_D1CA, 0),
                ThemeAccent::Cobalt => (0x00F8_FAFC, v1::SURFACE, 0x00EC_F0F6, 0x00CB_D5E1, 0),
            },
            // Real deterministic 16px offline box blur for Terracotta/Cobalt;
            // LegacyTeal stays opaque for frozen prism-v1.1 parity.
            ThemeMaterial::Glass => match self.accent {
                ThemeAccent::LegacyTeal => (
                    warm_bg,
                    v1::SURFACE,
                    v1::SURFACE_SUBTLE,
                    v1::CONTROL_BORDER,
                    16,
                ),
                ThemeAccent::Terracotta => (0x00F6_F5F3, 0x00FF_FFFF, 0x00F0_EEEB, 0x00D4_CFC8, 16),
                ThemeAccent::Cobalt => (0x00F2_F6FC, 0x00FF_FFFF, 0x00EB_F0F7, 0x00CB_D5E1, 16),
            },
        };

        let (accent_tint, track_border) = match self.accent {
            ThemeAccent::LegacyTeal => (v1::SURFACE_SUBTLE, v1::CONTROL_BORDER),
            ThemeAccent::Terracotta => (0x00FB_F1EC, 0x00C9_C3BC),
            ThemeAccent::Cobalt => (0x00EE_F4FF, 0x00BC_C7D6),
        };

        let (control_radius_px, panel_radius_px, motion) = match (self.accent, self.material) {
            (ThemeAccent::LegacyTeal, _) => (4, 6, MotionProfile::Legacy),
            (_, ThemeMaterial::Mica) => (6, 10, MotionProfile::MicaCalm),
            (_, ThemeMaterial::Prism) => (3, 4, MotionProfile::PrismSnap),
            (_, ThemeMaterial::Glass) => (16, 18, MotionProfile::GlassSpring),
        };

        ThemePalette {
            spec: self,
            accent,
            accent_border,
            accent_hover,
            accent_pressed,
            accent_highlight,
            background,
            surface,
            surface_subtle,
            control_border,
            border_strong: v1::BORDER_STRONG,
            accent_tint,
            track_border,
            text_primary: v1::TEXT_PRIMARY,
            text_secondary: v1::TEXT_SECONDARY,
            text_on_accent: v1::TEXT_ON_ACCENT,
            warning: v1::WARNING,
            error: v1::ERROR,
            success: v1::SUCCESS,
            control_radius_px,
            panel_radius_px,
            glass_blur_px,
            supports_backdrop_blur: matches!(
                (self.accent, self.material),
                (
                    ThemeAccent::Terracotta | ThemeAccent::Cobalt,
                    ThemeMaterial::Glass
                )
            ),
            motion,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{THEME_V2_VERSION, ThemeAccent, ThemeMaterial, ThemeSpec};

    fn channel_lum(c: u32) -> f64 {
        let s = f64::from(c) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_lum(rgb: u32) -> f64 {
        let r = (rgb >> 16) & 0xFF;
        let g = (rgb >> 8) & 0xFF;
        let b = rgb & 0xFF;
        0.2126 * channel_lum(r) + 0.7152 * channel_lum(g) + 0.0722 * channel_lum(b)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let la = relative_lum(a);
        let lb = relative_lum(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn v2_version_and_default_use_terracotta_mica() {
        assert_eq!(THEME_V2_VERSION, "prism-v2-draft");
        let palette = ThemeSpec::default().resolve();
        assert_eq!(palette.spec.accent, ThemeAccent::Terracotta);
        assert_eq!(palette.spec.material, ThemeMaterial::Mica);
        assert_eq!(palette.accent, 0x00C2_410C);
        assert_eq!(palette.control_radius_px, 6);
        assert_eq!(palette.panel_radius_px, 10);
        assert_eq!(palette.motion, super::MotionProfile::MicaCalm);
        assert!(!palette.supports_backdrop_blur);
    }

    #[test]
    fn v2_materials_have_distinct_geometry_and_motion_profiles() {
        let mica = ThemeSpec {
            accent: ThemeAccent::Terracotta,
            material: ThemeMaterial::Mica,
        }
        .resolve();
        let prism = ThemeSpec {
            accent: ThemeAccent::Cobalt,
            material: ThemeMaterial::Prism,
        }
        .resolve();
        let glass = ThemeSpec {
            accent: ThemeAccent::Terracotta,
            material: ThemeMaterial::Glass,
        }
        .resolve();
        assert_eq!((mica.control_radius_px, mica.panel_radius_px), (6, 10));
        assert_eq!((prism.control_radius_px, prism.panel_radius_px), (3, 4));
        assert_eq!((glass.control_radius_px, glass.panel_radius_px), (16, 18));
        assert_ne!(mica.motion, prism.motion);
        assert_ne!(prism.motion, glass.motion);
        assert_ne!(mica.motion, glass.motion);
        assert!(prism.motion.hover_press_ms() < mica.motion.hover_press_ms());
        assert!(mica.motion.hover_press_ms() < glass.motion.hover_press_ms());
    }

    #[test]
    fn legacy_teal_matches_frozen_v1_constants() {
        let p = ThemeSpec {
            accent: ThemeAccent::LegacyTeal,
            material: ThemeMaterial::Prism,
        }
        .resolve();
        assert_eq!(p.accent, crate::tokens::color::ACCENT);
        assert_eq!(p.background, crate::tokens::color::BACKGROUND);
        assert_eq!(p.control_radius_px, 4);
        assert_eq!(p.panel_radius_px, 6);
    }

    #[test]
    fn all_v2_accent_material_pairs_meet_wcag_aa() {
        for accent in [ThemeAccent::Terracotta, ThemeAccent::Cobalt] {
            for material in [
                ThemeMaterial::Mica,
                ThemeMaterial::Prism,
                ThemeMaterial::Glass,
            ] {
                let p = ThemeSpec { accent, material }.resolve();
                assert!(
                    contrast(p.text_on_accent, p.accent) >= 4.5,
                    "on_accent/accent failed for {accent:?}/{material:?}"
                );
                assert!(
                    contrast(p.text_on_accent, p.accent_hover) >= 4.5,
                    "on_accent/hover failed for {accent:?}/{material:?}"
                );
                assert!(
                    contrast(p.text_on_accent, p.accent_pressed) >= 4.5,
                    "on_accent/pressed failed for {accent:?}/{material:?}"
                );
                assert!(
                    contrast(p.accent, p.background) >= 4.5,
                    "accent/background failed for {accent:?}/{material:?}"
                );
                assert!(
                    contrast(p.text_primary, p.background) >= 4.5,
                    "text_primary/background failed for {accent:?}/{material:?}"
                );
                assert!(
                    contrast(p.border_strong, p.background) >= 3.0,
                    "border_strong/background failed for {accent:?}/{material:?}"
                );
                assert_eq!(
                    p.supports_backdrop_blur,
                    material == ThemeMaterial::Glass,
                    "supports_backdrop_blur must reflect real Glass blur support for {accent:?}/{material:?}"
                );
                if material == ThemeMaterial::Glass {
                    assert_eq!(p.glass_blur_px, 16);
                } else {
                    assert_eq!(p.glass_blur_px, 0);
                }
            }
        }
    }
}
