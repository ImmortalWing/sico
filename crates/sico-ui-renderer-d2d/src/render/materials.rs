//! Pure deterministic backdrop and blur synthesis for `prism-v2` materials.
//!
//! Zero `unsafe`, zero wall clock, zero OS theme/wallpaper reads, zero RNG.
//! Every pixel is a pure function of `(width, height, ThemePalette)`:
//!
//! - **Mica (云母)**: Calm diagonal ambient gradient + two huge low-saturation
//!   radial clouds + subtle satin micro-texture; frosted cards reuse a soft
//!   6px-blurred satin overlay so the ambient tint gently breathes through.
//! - **Prism (棱镜)**: Bright crystal canvas crossed by delicate multi-band
//!   chromatic caustic refraction beams (coral -> gold -> cyan -> cobalt) and
//!   subtle corner specular bloom; cards stay crisp white with iridescent
//!   specular borders drawn in Direct2D.
//! - **Glass (磨玻璃)**: Vibrant overlapping soft ambient mesh orbs underneath
//!   a real deterministic 3-pass separable box blur (`radius = 16px`), milky
//!   frosted white tint, and monochromatic etched-glass micro-noise.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use crate::theme::{ThemeAccent, ThemeMaterial, ThemePalette};

/// Synthesized premultiplied BGRA8 buffers for one `(width, height, ThemeSpec)`.
#[derive(Debug)]
pub(crate) struct MaterialBuffers {
    pub(crate) base_bgra: Vec<u8>,
    pub(crate) frosted_bgra: Option<Vec<u8>>,
}

#[inline]
fn split_rgb(rgb: u32) -> (f32, f32, f32) {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    (r, g, b)
}

#[inline]
fn blend_over(dst: (f32, f32, f32), src: (f32, f32, f32), alpha: f32) -> (f32, f32, f32) {
    let a = alpha.clamp(0.0, 1.0);
    (
        dst.0 + (src.0 - dst.0) * a,
        dst.1 + (src.1 - dst.1) * a,
        dst.2 + (src.2 - dst.2) * a,
    )
}

#[inline]
fn radial_falloff(dx: f32, dy: f32, rx: f32, ry: f32) -> f32 {
    let nx = dx / rx.max(1e-4);
    let ny = dy / ry.max(1e-4);
    let d2 = nx * nx + ny * ny;
    if d2 >= 1.0 {
        return 0.0;
    }
    let t = 1.0 - d2;
    t * t
}

/// Deterministic spatial hash mapped to `[-1.0, 1.0]` for etched-glass grain.
#[inline]
fn spatial_noise(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    ((h & 0xFFFF) as f32 / 32_767.5) - 1.0
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
fn write_bgra(buf: &mut [u8], idx: usize, rgb: (f32, f32, f32)) {
    buf[idx] = to_u8(rgb.2);
    buf[idx + 1] = to_u8(rgb.1);
    buf[idx + 2] = to_u8(rgb.0);
    buf[idx + 3] = 255;
}

/// Builds the base backdrop and optional frosted card texture for `palette`.
#[allow(clippy::too_many_lines)]
pub(crate) fn build_material_buffers(
    width: u32,
    height: u32,
    palette: ThemePalette,
) -> MaterialBuffers {
    let w = width as usize;
    let h = height as usize;
    let mut base = vec![0u8; w * h * 4];
    let bg = split_rgb(palette.background);
    let fw = width.max(1) as f32;
    let fh = height.max(1) as f32;

    match palette.spec.material {
        ThemeMaterial::Mica => {
            let (warm_cloud, cool_cloud, wash_tint, w1, w2, wash_w, spec_w, frosted_white) =
                match palette.spec.accent {
                    ThemeAccent::Cobalt => (
                        split_rgb(0x00B6_CAE3),
                        split_rgb(0x00BF_CBDD),
                        split_rgb(0x00DB_E4EF),
                        0.22_f32,
                        0.20_f32,
                        0.26_f32,
                        0.34_f32,
                        0.86_f32,
                    ),
                    ThemeAccent::Terracotta | ThemeAccent::LegacyTeal => (
                        split_rgb(0x00D7_BCA9),
                        split_rgb(0x00CF_C4B9),
                        split_rgb(0x00E7_DFD6),
                        0.16_f32,
                        0.22_f32,
                        0.22_f32,
                        0.36_f32,
                        0.88_f32,
                    ),
                };
            for y in 0..height {
                let ny = y as f32 / fh;
                for x in 0..width {
                    let nx = x as f32 / fw;
                    let diag = (nx * 0.65 + ny * 0.35).clamp(0.0, 1.0);
                    let mut c = blend_over(bg, wash_tint, wash_w * diag);
                    let r1 = radial_falloff(nx - 0.14, ny - 0.10, 0.72, 0.68);
                    c = blend_over(c, warm_cloud, r1 * w1);
                    let r2 = radial_falloff(nx - 0.88, ny - 0.90, 0.68, 0.66);
                    c = blend_over(c, cool_cloud, r2 * w2);
                    let r3 = radial_falloff(nx - 0.78, ny - 0.14, 0.46, 0.44);
                    c = blend_over(c, (1.0, 1.0, 1.0), r3 * spec_w);
                    let grain = spatial_noise(x, y) * (1.6 / 255.0);
                    c = (c.0 + grain, c.1 + grain, c.2 + grain);
                    let idx = ((y as usize) * w + (x as usize)) * 4;
                    write_bgra(&mut base, idx, c);
                }
            }
            let mut frosted = box_blur_3pass(&base, w, h, 6);
            let white = (1.0, 1.0, 1.0);
            for chunk in frosted.as_chunks_mut::<4>().0 {
                let src = (
                    f32::from(chunk[2]) / 255.0,
                    f32::from(chunk[1]) / 255.0,
                    f32::from(chunk[0]) / 255.0,
                );
                let out = blend_over(src, white, frosted_white);
                chunk[0] = to_u8(out.2);
                chunk[1] = to_u8(out.1);
                chunk[2] = to_u8(out.0);
                chunk[3] = 255;
            }
            MaterialBuffers {
                base_bgra: base,
                frosted_bgra: Some(frosted),
            }
        }
        ThemeMaterial::Prism => {
            let (band_a, band_b, band_c, band_d, wa, wb, wc, wd, top_lift) =
                match palette.spec.accent {
                    ThemeAccent::Cobalt => (
                        split_rgb(0x0060_A5FA),
                        split_rgb(0x0038_BDF8),
                        split_rgb(0x00A5_B4FC),
                        split_rgb(0x0093_C5FD),
                        0.08_f32,
                        0.07_f32,
                        0.07_f32,
                        0.05_f32,
                        0.55_f32,
                    ),
                    ThemeAccent::Terracotta | ThemeAccent::LegacyTeal => (
                        split_rgb(0x00E2_A898),
                        split_rgb(0x00CB_D5E1),
                        split_rgb(0x0093_C5FD),
                        split_rgb(0x00D6_D3D1),
                        0.06_f32,
                        0.06_f32,
                        0.05_f32,
                        0.04_f32,
                        0.50_f32,
                    ),
                };
            let white = (1.0, 1.0, 1.0);
            for y in 0..height {
                let ny = y as f32 / fh;
                for x in 0..width {
                    let nx = x as f32 / fw;
                    let mut c = blend_over(bg, white, top_lift * (1.0 - ny));
                    // Delicate optical caustic refraction beam #1 (diagonal).
                    let d1 = nx * 0.72 + ny * 0.68 - 0.36;
                    c = blend_over(c, band_a, (-((d1 + 0.08) / 0.11).powi(2)).exp() * wa);
                    c = blend_over(c, band_b, (-(d1 / 0.09).powi(2)).exp() * wb);
                    c = blend_over(c, band_c, (-((d1 - 0.09) / 0.12).powi(2)).exp() * wc);
                    // Secondary softer refraction ribbon on the bottom-right corner.
                    let d2 = nx * 0.62 - ny * 0.52 - 0.18;
                    c = blend_over(c, band_d, (-(d2 / 0.14).powi(2)).exp() * wd);
                    // Fade each cut into the sheet on one side, leaving a crisp leading edge.
                    for (distance, tint) in [(d1, band_a), (d2, band_c), (d1 - 0.61, band_a)] {
                        if (0.0..0.18).contains(&distance) {
                            c = blend_over(c, tint, 0.18 * (1.0 - distance / 0.18));
                        }
                    }
                    // Corner specular bloom.
                    let sp1 = radial_falloff(nx - 0.06, ny - 0.04, 0.42, 0.40);
                    c = blend_over(c, white, sp1 * 0.42);
                    let idx = ((y as usize) * w + (x as usize)) * 4;
                    write_bgra(&mut base, idx, c);
                }
            }
            MaterialBuffers {
                base_bgra: base,
                frosted_bgra: None,
            }
        }
        ThemeMaterial::Glass => {
            let (base_canvas, orb_a, orb_b, orb_c, w1, w2, w3, w4, w5, frost_white) =
                match palette.spec.accent {
                    ThemeAccent::Cobalt => (
                        split_rgb(0x00F1_F5FB),
                        split_rgb(0x0060_A5FA),
                        split_rgb(0x0038_BDF8),
                        split_rgb(0x008C_8EFA),
                        0.48_f32,
                        0.44_f32,
                        0.50_f32,
                        0.22_f32,
                        0.22_f32,
                        0.62_f32,
                    ),
                    ThemeAccent::Terracotta | ThemeAccent::LegacyTeal => (
                        split_rgb(0x00F5_F4F2),
                        split_rgb(0x00F4_905E),
                        split_rgb(0x00FF_C481),
                        split_rgb(0x00DB_8F94),
                        0.44_f32,
                        0.50_f32,
                        0.44_f32,
                        0.20_f32,
                        0.20_f32,
                        0.62_f32,
                    ),
                };
            for y in 0..height {
                let ny = y as f32 / fh;
                for x in 0..width {
                    let nx = x as f32 / fw;
                    let mut c = base_canvas;
                    // Overlapping ambient mist orbs blurred through frosted glass.
                    let r1 = radial_falloff(nx - 0.14, ny - 0.22, 0.46, 0.58);
                    c = blend_over(c, orb_a, r1 * w1);
                    let r2 = radial_falloff(nx - 0.84, ny - 0.18, 0.42, 0.54);
                    c = blend_over(c, orb_b, r2 * w2);
                    let r3 = radial_falloff(nx - 0.52, ny - 0.86, 0.54, 0.52);
                    c = blend_over(c, orb_c, r3 * w3);
                    // Subtle inner mist hints so the 16px glass blur reads cleanly.
                    let r4 = radial_falloff(nx - 0.34, ny - 0.54, 0.24, 0.32);
                    c = blend_over(c, orb_b, r4 * w4);
                    let r5 = radial_falloff(nx - 0.72, ny - 0.62, 0.26, 0.34);
                    c = blend_over(c, orb_a, r5 * w5);
                    let idx = ((y as usize) * w + (x as usize)) * 4;
                    write_bgra(&mut base, idx, c);
                }
            }
            let radius = usize::from(palette.glass_blur_px).clamp(1, 32);
            let mut frosted = box_blur_3pass(&base, w, h, radius);
            let white = (1.0, 1.0, 1.0);
            for y in 0..height {
                for x in 0..width {
                    let idx = ((y as usize) * w + (x as usize)) * 4;
                    let src = (
                        f32::from(frosted[idx + 2]) / 255.0,
                        f32::from(frosted[idx + 1]) / 255.0,
                        f32::from(frosted[idx]) / 255.0,
                    );
                    let tinted = blend_over(src, white, frost_white);
                    let grain = spatial_noise(x, y) * (2.5 / 255.0);
                    let out = (tinted.0 + grain, tinted.1 + grain, tinted.2 + grain);
                    write_bgra(&mut frosted, idx, out);
                }
            }
            MaterialBuffers {
                base_bgra: base,
                frosted_bgra: Some(frosted),
            }
        }
    }
}

/// Deterministic 3-pass separable box blur (approximates a Gaussian blur in O(W×H)).
fn box_blur_3pass(src: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    if w == 0 || h == 0 || radius == 0 {
        return src.to_vec();
    }
    let mut a = src.to_vec();
    let mut b = vec![0u8; src.len()];
    for _ in 0..3 {
        box_blur_h(&a, &mut b, w, h, radius);
        box_blur_v(&b, &mut a, w, h, radius);
    }
    a
}

#[allow(clippy::cast_possible_truncation)]
fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let win = (radius * 2 + 1) as u32;
    let max_x = w - 1;
    for y in 0..h {
        let row = y * w * 4;
        let mut sb = 0u32;
        let mut sg = 0u32;
        let mut sr = 0u32;
        for dx in 0..=(radius * 2) {
            let sx = dx.saturating_sub(radius).min(max_x);
            let idx = row + sx * 4;
            sb += u32::from(src[idx]);
            sg += u32::from(src[idx + 1]);
            sr += u32::from(src[idx + 2]);
        }
        for x in 0..w {
            let out = row + x * 4;
            dst[out] = (sb / win) as u8;
            dst[out + 1] = (sg / win) as u8;
            dst[out + 2] = (sr / win) as u8;
            dst[out + 3] = 255;

            let rem_x = x.saturating_sub(radius);
            let add_x = (x + radius + 1).min(max_x);
            let ri = row + rem_x * 4;
            let ai = row + add_x * 4;
            sb = sb + u32::from(src[ai]) - u32::from(src[ri]);
            sg = sg + u32::from(src[ai + 1]) - u32::from(src[ri + 1]);
            sr = sr + u32::from(src[ai + 2]) - u32::from(src[ri + 2]);
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let win = (radius * 2 + 1) as u32;
    let max_y = h - 1;
    let stride = w * 4;
    for x in 0..w {
        let col = x * 4;
        let mut sb = 0u32;
        let mut sg = 0u32;
        let mut sr = 0u32;
        for dy in 0..=(radius * 2) {
            let sy = dy.saturating_sub(radius).min(max_y);
            let idx = sy * stride + col;
            sb += u32::from(src[idx]);
            sg += u32::from(src[idx + 1]);
            sr += u32::from(src[idx + 2]);
        }
        for y in 0..h {
            let out = y * stride + col;
            dst[out] = (sb / win) as u8;
            dst[out + 1] = (sg / win) as u8;
            dst[out + 2] = (sr / win) as u8;
            dst[out + 3] = 255;

            let rem_y = y.saturating_sub(radius);
            let add_y = (y + radius + 1).min(max_y);
            let ri = rem_y * stride + col;
            let ai = add_y * stride + col;
            sb = sb + u32::from(src[ai]) - u32::from(src[ri]);
            sg = sg + u32::from(src[ai + 1]) - u32::from(src[ri + 1]);
            sr = sr + u32::from(src[ai + 2]) - u32::from(src[ri + 2]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::build_material_buffers;
    use crate::theme::{ThemeAccent, ThemeMaterial, ThemeSpec};

    #[test]
    fn v2_backdrops_separate_paper_facets_and_glass() {
        for accent in [ThemeAccent::Cobalt, ThemeAccent::Terracotta] {
            let backdrop = |material| {
                build_material_buffers(160, 100, ThemeSpec { accent, material }.resolve()).base_bgra
            };
            let mica = backdrop(ThemeMaterial::Mica);
            let prism = backdrop(ThemeMaterial::Prism);
            let glass = backdrop(ThemeMaterial::Glass);
            // Paper stays quiet, crystal has crisp facets, glass has broad colour variation.
            let edge = |pixels: &[u8]| {
                pixels
                    .as_chunks::<{ 160 * 4 }>()
                    .0
                    .iter()
                    .flat_map(|row| row.iter().zip(&row[4..]))
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .unwrap()
            };
            assert!(edge(&mica) <= 5);
            assert!(edge(&prism) >= 10);
            assert!(edge(&glass) < edge(&prism));
            assert!(glass.iter().min().unwrap() + 25 < *mica.iter().min().unwrap());
        }
    }

    #[test]
    fn material_buffers_are_deterministic_and_distinct() {
        let mica = ThemeSpec {
            accent: ThemeAccent::Terracotta,
            material: ThemeMaterial::Mica,
        }
        .resolve();
        let prism = ThemeSpec {
            accent: ThemeAccent::Terracotta,
            material: ThemeMaterial::Prism,
        }
        .resolve();
        let glass = ThemeSpec {
            accent: ThemeAccent::Terracotta,
            material: ThemeMaterial::Glass,
        }
        .resolve();

        let m1 = build_material_buffers(96, 64, mica);
        let m2 = build_material_buffers(96, 64, mica);
        assert_eq!(m1.base_bgra, m2.base_bgra);
        assert_eq!(m1.frosted_bgra, m2.frosted_bgra);
        assert!(m1.frosted_bgra.is_some());

        let p = build_material_buffers(96, 64, prism);
        assert!(p.frosted_bgra.is_none());

        let g1 = build_material_buffers(96, 64, glass);
        let g2 = build_material_buffers(96, 64, glass);
        assert_eq!(g1.base_bgra, g2.base_bgra);
        assert_eq!(g1.frosted_bgra, g2.frosted_bgra);
        assert!(g1.frosted_bgra.is_some());

        assert_ne!(m1.base_bgra, p.base_bgra);
        assert_ne!(m1.base_bgra, g1.base_bgra);
        assert_ne!(p.base_bgra, g1.base_bgra);
    }
}
