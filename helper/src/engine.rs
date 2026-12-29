// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Pure-Rust Colorista-style grading engine for `mos_调色台` (`mos.colorista`).
//!
//! Strictly decoupled from protocol/JSON/IO/i18n layers for future
//! `storytold/craft-extensions` migration.
//!
//! Pipeline (applied to unpremultiplied RGBA `f32`, HDR-preserving):
//! 1. Primary (linear light): Exposure EV, Temperature/Tint white balance,
//!    Highlights/Shadows recovery, photographic S-curve Contrast, Saturation &
//!    skin-aware Vibrance.
//! 2. 3-Way Color Wheels (linear light): cubic Bernstein luminance-weighted
//!    Lift (Shadows), Gamma (Midtones), and Gain (Highlights).
//! 3. 8-Band HSL EQ (display space, HDR peak-normalized): smooth asymmetric
//!    raised-cosine hue weighting across Red / Orange / Yellow / Green / Aqua /
//!    Blue / Purple / Magenta with saturation gating.
//! 4. Optional `.cube` 3D LUT via tetrahedral interpolation (with HDR headroom
//!    preservation outside domain bounds).
//! 5. Mix blend (`0.0` = bit-exact identity), `NaN`/`Inf` sanitization, and
//!    re-premultiplication.

use crate::lut::CubeLut;
use std::f32::consts::PI;
use std::sync::Arc;
use std::thread;

pub const HSL_BAND_COUNT: usize = 8;

/// Hue centers (degrees) for Red, Orange, Yellow, Green, Aqua, Blue, Purple, Magenta.
pub const HSL_BAND_CENTERS: [f32; HSL_BAND_COUNT] =
    [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 280.0, 320.0];

const PARALLEL_PIXEL_THRESHOLD: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HslBand {
    /// -100..100 (maps to ±45° hue shift).
    pub hue: f32,
    /// -100..100 (relative saturation scale).
    pub sat: f32,
    /// -100..100 (multiplicative luminance EV shift).
    pub lum: f32,
}

impl HslBand {
    #[inline]
    pub fn is_neutral(&self) -> bool {
        self.hue == 0.0 && self.sat == 0.0 && self.lum == 0.0
    }
}

#[derive(Clone, Debug)]
pub struct Params {
    // Primary
    pub exposure: f32,
    pub contrast: f32,
    pub temperature: f32,
    pub tint: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub highlights: f32,
    pub shadows: f32,

    // 3-Way Color Wheels (swatch RGB in 0..1, neutral = [0.5, 0.5, 0.5])
    pub shadow_color: [f32; 3],
    pub shadow_lift: f32,
    pub shadow_sat: f32,
    pub midtone_color: [f32; 3],
    pub midtone_gamma: f32,
    pub midtone_sat: f32,
    pub highlight_color: [f32; 3],
    pub highlight_gain: f32,
    pub highlight_sat: f32,

    // 8-Band HSL EQ
    pub hsl_bands: [HslBand; HSL_BAND_COUNT],

    // Optional native RGB tone curve LUTs: [master, red, green, blue]
    pub tone_curve: Option<[[f32; 256]; 4]>,

    // 3D LUT
    pub lut: Option<Arc<CubeLut>>,
    pub lut_strength: f32, // 0..1

    // Output mix
    pub mix: f32, // 0..1
}

impl Default for Params {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            temperature: 0.0,
            tint: 0.0,
            saturation: 0.0,
            vibrance: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            shadow_color: [0.5, 0.5, 0.5],
            shadow_lift: 0.0,
            shadow_sat: 0.0,
            midtone_color: [0.5, 0.5, 0.5],
            midtone_gamma: 0.0,
            midtone_sat: 0.0,
            highlight_color: [0.5, 0.5, 0.5],
            highlight_gain: 0.0,
            highlight_sat: 0.0,
            hsl_bands: [HslBand::default(); HSL_BAND_COUNT],
            tone_curve: None,
            lut: None,
            lut_strength: 1.0,
            mix: 1.0,
        }
    }
}

/// Padding required around the layer bounds. Color grading is purely per-pixel.
#[inline]
pub fn padding(_params: &Params, _scale: f64) -> u32 {
    0
}

struct Prepared {
    has_primary: bool,
    has_wheels: bool,
    has_linear_stage: bool,
    has_hsl: bool,
    has_lut: bool,

    // Primary
    exposure_gain: f32,
    wb_gain: [f32; 3],
    has_wb: bool,
    has_hs: bool,
    highlights_ev: f32,
    shadows_ev: f32,
    has_contrast: bool,
    contrast_k: f32,
    contrast_at_1: f32,
    contrast_slope_1: f32,
    has_sat_vib: bool,
    sat_factor: f32,
    vib: f32,

    // 3-Way Color Wheels (in linear light)
    shadow_offset: [f32; 3],
    has_shadow_wheel: bool,
    midtone_exp: [f32; 3],
    has_midtone_wheel: bool,
    highlight_mul: [f32; 3],
    has_highlight_wheel: bool,
    shadow_sat_scale: f32,
    midtone_sat_scale: f32,
    highlight_sat_scale: f32,
    has_zone_sat: bool,

    // 8-Band HSL EQ
    hsl_bands: [HslBand; HSL_BAND_COUNT],

    // Tone curve LUT
    tone_curve: Option<[[f32; 256]; 4]>,

    // LUT
    lut: Option<Arc<CubeLut>>,
    lut_strength: f32,

    // Mix
    mix: f32,
}

impl Prepared {
    fn from_params(p: &Params) -> Self {
        let mix = sanitize(p.mix).clamp(0.0, 1.0);

        let exposure = sanitize(p.exposure).clamp(-8.0, 8.0);
        let contrast = sanitize(p.contrast).clamp(-100.0, 100.0);
        let temperature = sanitize(p.temperature).clamp(-100.0, 100.0);
        let tint = sanitize(p.tint).clamp(-100.0, 100.0);
        let saturation = sanitize(p.saturation).clamp(-100.0, 100.0);
        let vibrance = sanitize(p.vibrance).clamp(-100.0, 100.0);
        let highlights = sanitize(p.highlights).clamp(-100.0, 100.0);
        let shadows = sanitize(p.shadows).clamp(-100.0, 100.0);

        let exposure_gain = 2.0_f32.powf(exposure);

        let has_wb = temperature != 0.0 || tint != 0.0;
        let wb_gain = if has_wb {
            let t = temperature / 100.0;
            let tn = tint / 100.0;
            let r = 2.0_f32.powf(t * 0.45);
            let g = 2.0_f32.powf(-tn * 0.38);
            let b = 2.0_f32.powf(-t * 0.45);
            let lum = rec709_luma([r, g, b]).max(1e-5);
            [r / lum, g / lum, b / lum]
        } else {
            [1.0, 1.0, 1.0]
        };

        let has_hs = highlights != 0.0 || shadows != 0.0;
        let highlights_ev = (highlights / 100.0) * 1.4;
        let shadows_ev = (shadows / 100.0) * 1.4;

        let has_contrast = contrast != 0.0;
        let pivot = 0.184f32;
        let contrast_k = 2.0_f32.powf((contrast / 100.0) * 1.1);
        let contrast_at_1 = pivot * (1.0 / pivot).powf(contrast_k);
        let contrast_slope_1 = (contrast_k * contrast_at_1).clamp(0.5, 2.5);

        let has_sat_vib = saturation != 0.0 || vibrance != 0.0;
        let sat_factor = (1.0 + saturation / 100.0).max(0.0);
        let vib = vibrance / 100.0;

        let has_primary = exposure != 0.0 || has_wb || has_hs || has_contrast || has_sat_vib;

        // 3-Way Color Wheels
        let shadow_lift = sanitize(p.shadow_lift).clamp(-100.0, 100.0);
        let midtone_gamma = sanitize(p.midtone_gamma).clamp(-100.0, 100.0);
        let highlight_gain = sanitize(p.highlight_gain).clamp(-100.0, 100.0);

        let sc = wheel_chroma(p.shadow_color);
        let mc = wheel_chroma(p.midtone_color);
        let hc = wheel_chroma(p.highlight_color);

        let lift_s = (shadow_lift / 100.0) * 0.08;
        let shadow_offset = [
            lift_s + sc[0] * 0.14,
            lift_s + sc[1] * 0.14,
            lift_s + sc[2] * 0.14,
        ];
        let has_shadow_wheel = shadow_offset.iter().any(|&v| v.abs() > 1e-6);

        let exp_base = 2.0_f32.powf(-(midtone_gamma / 100.0) * 1.1);
        let midtone_exp = [
            (exp_base * 2.0_f32.powf(-mc[0] * 1.3)).clamp(0.15, 6.0),
            (exp_base * 2.0_f32.powf(-mc[1] * 1.3)).clamp(0.15, 6.0),
            (exp_base * 2.0_f32.powf(-mc[2] * 1.3)).clamp(0.15, 6.0),
        ];
        let has_midtone_wheel = midtone_exp.iter().any(|&v| (v - 1.0).abs() > 1e-6);

        let gain_base = 2.0_f32.powf((highlight_gain / 100.0) * 1.2);
        let highlight_mul = [
            (gain_base * (1.0 + hc[0] * 0.85)).max(0.05),
            (gain_base * (1.0 + hc[1] * 0.85)).max(0.05),
            (gain_base * (1.0 + hc[2] * 0.85)).max(0.05),
        ];
        let has_highlight_wheel = highlight_mul.iter().any(|&v| (v - 1.0).abs() > 1e-6);

        let shadow_sat_scale = (1.0 + sanitize(p.shadow_sat).clamp(-100.0, 100.0) / 100.0).max(0.0);
        let midtone_sat_scale = (1.0 + sanitize(p.midtone_sat).clamp(-100.0, 100.0) / 100.0).max(0.0);
        let highlight_sat_scale = (1.0 + sanitize(p.highlight_sat).clamp(-100.0, 100.0) / 100.0).max(0.0);
        let has_zone_sat = (shadow_sat_scale - 1.0).abs() > 1e-6
            || (midtone_sat_scale - 1.0).abs() > 1e-6
            || (highlight_sat_scale - 1.0).abs() > 1e-6;

        let has_wheels = has_shadow_wheel || has_midtone_wheel || has_highlight_wheel || has_zone_sat;
        let has_linear_stage = has_primary || has_wheels;

        let mut hsl_bands = [HslBand::default(); HSL_BAND_COUNT];
        let mut has_hsl = false;
        for (dst, src) in hsl_bands.iter_mut().zip(p.hsl_bands.iter()) {
            let b = HslBand {
                hue: sanitize(src.hue).clamp(-100.0, 100.0),
                sat: sanitize(src.sat).clamp(-100.0, 100.0),
                lum: sanitize(src.lum).clamp(-100.0, 100.0),
            };
            if !b.is_neutral() {
                has_hsl = true;
            }
            *dst = b;
        }

        let lut_strength = sanitize(p.lut_strength).clamp(0.0, 1.0);
        let has_lut = p.lut.is_some() && lut_strength > 0.0;

        Self {
            has_primary,
            has_wheels,
            has_linear_stage,
            has_hsl,
            has_lut,
            exposure_gain,
            wb_gain,
            has_wb,
            has_hs,
            highlights_ev,
            shadows_ev,
            has_contrast,
            contrast_k,
            contrast_at_1,
            contrast_slope_1,
            has_sat_vib,
            sat_factor,
            vib,
            shadow_offset,
            has_shadow_wheel,
            midtone_exp,
            has_midtone_wheel,
            highlight_mul,
            has_highlight_wheel,
            shadow_sat_scale,
            midtone_sat_scale,
            highlight_sat_scale,
            has_zone_sat,
            hsl_bands,
            tone_curve: p.tone_curve,
            lut: if has_lut { p.lut.clone() } else { None },
            lut_strength,
            mix,
        }
    }

    #[inline]
    fn is_noop(&self) -> bool {
        self.mix <= 0.0 || (!self.has_linear_stage && !self.has_hsl && !self.has_lut && self.tone_curve.is_none())
    }
}

/// Processes a premultiplied RGBA `f32` frame buffer in place.
pub fn render(px: &mut [f32], w: usize, h: usize, params: &Params) {
    let pixel_count = w.saturating_mul(h);
    if pixel_count == 0 || px.len() < pixel_count * 4 {
        return;
    }

    let prep = Prepared::from_params(params);
    if prep.is_noop() {
        return;
    }

    let active = &mut px[..pixel_count * 4];
    if pixel_count < PARALLEL_PIXEL_THRESHOLD {
        process_slice(active, &prep);
        return;
    }

    let threads = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(h)
        .max(1);
    if threads <= 1 {
        process_slice(active, &prep);
        return;
    }

    let row_len = w * 4;
    let rows_per_chunk = h.div_ceil(threads);
    let prep_ref = &prep;
    thread::scope(|scope| {
        for chunk in active.chunks_mut(rows_per_chunk * row_len) {
            scope.spawn(move || {
                process_slice(chunk, prep_ref);
            });
        }
    });
}

fn process_slice(slice: &mut [f32], prep: &Prepared) {
    for p in slice.chunks_exact_mut(4) {
        let a = sanitize(p[3]).clamp(0.0, 1.0);
        if a <= 0.0 {
            p[0] = 0.0;
            p[1] = 0.0;
            p[2] = 0.0;
            p[3] = 0.0;
            continue;
        }

        let inv_a = if a > 1e-6 { 1.0 / a } else { 0.0 };
        let orig = [
            sanitize(p[0]) * inv_a,
            sanitize(p[1]) * inv_a,
            sanitize(p[2]) * inv_a,
        ];
        let mut rgb = orig;

        if prep.has_linear_stage {
            rgb = [
                srgb_to_linear(rgb[0]),
                srgb_to_linear(rgb[1]),
                srgb_to_linear(rgb[2]),
            ];

            if prep.has_primary {
                rgb = apply_primary(rgb, prep);
            }
            if prep.has_wheels {
                rgb = apply_wheels(rgb, prep);
            }

            rgb = [
                linear_to_srgb(rgb[0]),
                linear_to_srgb(rgb[1]),
                linear_to_srgb(rgb[2]),
            ];
        }

        if let Some(ref luts) = prep.tone_curve {
            rgb = [
                sample_lut_hdr(&luts[1], sample_lut_hdr(&luts[0], rgb[0])),
                sample_lut_hdr(&luts[2], sample_lut_hdr(&luts[0], rgb[1])),
                sample_lut_hdr(&luts[3], sample_lut_hdr(&luts[0], rgb[2])),
            ];
        }

        if prep.has_hsl {
            rgb = apply_hsl_eq(rgb, &prep.hsl_bands);
        }

        if let Some(lut) = prep.lut.as_deref() {
            let mapped = lut.sample_tetrahedral(rgb);
            let s = prep.lut_strength;
            rgb = [
                rgb[0] + (mapped[0] - rgb[0]) * s,
                rgb[1] + (mapped[1] - rgb[1]) * s,
                rgb[2] + (mapped[2] - rgb[2]) * s,
            ];
        }

        let m = prep.mix;
        let out = if m < 1.0 {
            [
                orig[0] + (rgb[0] - orig[0]) * m,
                orig[1] + (rgb[1] - orig[1]) * m,
                orig[2] + (rgb[2] - orig[2]) * m,
            ]
        } else {
            rgb
        };

        p[0] = sanitize(out[0]) * a;
        p[1] = sanitize(out[1]) * a;
        p[2] = sanitize(out[2]) * a;
        p[3] = a;
    }
}

#[inline]
fn apply_primary(mut rgb: [f32; 3], prep: &Prepared) -> [f32; 3] {
    // Exposure (EV)
    if prep.exposure_gain != 1.0 {
        rgb[0] *= prep.exposure_gain;
        rgb[1] *= prep.exposure_gain;
        rgb[2] *= prep.exposure_gain;
    }

    // White Balance (Temperature & Tint), luminance-balanced
    if prep.has_wb {
        rgb[0] *= prep.wb_gain[0];
        rgb[1] *= prep.wb_gain[1];
        rgb[2] *= prep.wb_gain[2];
    }

    // Highlights & Shadows recovery (hue-preserving multiplicative scale)
    if prep.has_hs {
        let y = rec709_luma(rgb).max(0.0);
        let u = (y / (y + 0.25)).clamp(0.0, 1.0);
        let s_t = 1.0 - smoothstep(0.0, 0.55, u);
        let s_mask = s_t * s_t;
        let h_mask = smoothstep(0.45, 0.92, u);
        let mul = 2.0_f32.powf(prep.shadows_ev * s_mask + prep.highlights_ev * h_mask);
        rgb[0] *= mul;
        rgb[1] *= mul;
        rgb[2] *= mul;
    }

    // Contrast around photographic 18% middle gray with HDR C1 linear tangent
    if prep.has_contrast {
        let pivot = 0.184f32;
        for v in &mut rgb {
            if *v > 0.0 {
                if *v <= 1.0 {
                    *v = pivot * (*v / pivot).powf(prep.contrast_k);
                } else {
                    *v = prep.contrast_at_1 + (*v - 1.0) * prep.contrast_slope_1;
                }
            }
        }
    }

    // Saturation & skin-tone-aware Vibrance
    if prep.has_sat_vib {
        let y = rec709_luma(rgb);
        let vib_factor = if prep.vib != 0.0 {
            let d = [
                linear_to_srgb_pos(rgb[0].max(0.0)),
                linear_to_srgb_pos(rgb[1].max(0.0)),
                linear_to_srgb_pos(rgb[2].max(0.0)),
            ];
            let peak = d[0].max(d[1]).max(d[2]).max(1.0);
            let nd = [d[0] / peak, d[1] / peak, d[2] / peak];
            let max_c = nd[0].max(nd[1]).max(nd[2]);
            let min_c = nd[0].min(nd[1]).min(nd[2]);
            let sat_est = if max_c > 1e-5 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };
            let w_vib = if prep.vib >= 0.0 {
                let (h_deg, s_hsl, _) = rgb_to_hsl(nd);
                let skin = skin_weight(h_deg, s_hsl);
                (1.0 - sat_est).powf(1.3) * (1.0 - 0.35 * skin)
            } else {
                0.5 + 0.5 * sat_est
            };
            (1.0 + prep.vib * w_vib * 1.15).max(0.0)
        } else {
            1.0
        };
        let scale = prep.sat_factor * vib_factor;
        rgb[0] = (y + (rgb[0] - y) * scale).max(0.0);
        rgb[1] = (y + (rgb[1] - y) * scale).max(0.0);
        rgb[2] = (y + (rgb[2] - y) * scale).max(0.0);
    }

    rgb
}

#[inline]
fn apply_wheels(mut rgb: [f32; 3], prep: &Prepared) -> [f32; 3] {
    let y = rec709_luma(rgb).max(0.0);
    let u = linear_to_srgb_pos(y).clamp(0.0, 1.0);
    let one_minus_u = 1.0 - u;
    let w_s = one_minus_u * one_minus_u * one_minus_u;
    let w_h = u * u * u;
    let w_m = (1.0 - w_s - w_h).max(0.0);

    if prep.has_shadow_wheel && w_s > 0.0 {
        for c in 0..3 {
            rgb[c] = (rgb[c] + w_s * prep.shadow_offset[c]).max(0.0);
        }
    }

    if prep.has_midtone_wheel && w_m > 0.0 {
        for c in 0..3 {
            if rgb[c] > 0.0 {
                rgb[c] = rgb[c] + w_m * (rgb[c].powf(prep.midtone_exp[c]) - rgb[c]);
            }
        }
    }

    if prep.has_highlight_wheel && w_h > 0.0 {
        for c in 0..3 {
            rgb[c] = (rgb[c] * (1.0 + w_h * (prep.highlight_mul[c] - 1.0))).max(0.0);
        }
    }

    if prep.has_zone_sat {
        let y = rec709_luma(rgb).max(0.0);
        let sat_mul = 1.0
            + w_s * (prep.shadow_sat_scale - 1.0)
            + w_m * (prep.midtone_sat_scale - 1.0)
            + w_h * (prep.highlight_sat_scale - 1.0);
        for c in 0..3 {
            rgb[c] = (y + (rgb[c] - y) * sat_mul).max(0.0);
        }
    }

    rgb
}

/// Computes asymmetric raised-cosine hue weights over `HSL_BAND_CENTERS`.
/// Forms an exact C1 partition of unity everywhere around the 360° circle.
#[inline]
pub fn hsl_band_weights(h_deg: f32) -> [f32; HSL_BAND_COUNT] {
    let h = h_deg.rem_euclid(360.0);
    let mut w = [0.0f32; HSL_BAND_COUNT];
    for i in 0..HSL_BAND_COUNT {
        let prev = HSL_BAND_CENTERS[(i + HSL_BAND_COUNT - 1) % HSL_BAND_COUNT];
        let curr = HSL_BAND_CENTERS[i];
        let next = HSL_BAND_CENTERS[(i + 1) % HSL_BAND_COUNT];
        let d_left = (curr - prev).rem_euclid(360.0);
        let d_right = (next - curr).rem_euclid(360.0);

        let delta = signed_hue_delta(h, curr);
        if delta <= 0.0 && -delta < d_left {
            w[i] = 0.5 * (1.0 + (PI * (-delta) / d_left).cos());
        } else if delta > 0.0 && delta < d_right {
            w[i] = 0.5 * (1.0 + (PI * delta / d_right).cos());
        }
    }
    w
}

#[inline]
fn apply_hsl_eq(rgb: [f32; 3], bands: &[HslBand; HSL_BAND_COUNT]) -> [f32; 3] {
    let peak = rgb[0].max(rgb[1]).max(rgb[2]).max(1.0);
    let nr = [
        (rgb[0] / peak).clamp(0.0, 1.0),
        (rgb[1] / peak).clamp(0.0, 1.0),
        (rgb[2] / peak).clamp(0.0, 1.0),
    ];

    // Preserve negative superblack offsets unchanged if any.
    let neg = [
        rgb[0].min(0.0),
        rgb[1].min(0.0),
        rgb[2].min(0.0),
    ];

    let (h_deg, s, l) = rgb_to_hsl(nr);
    let sat_gate = smoothstep(0.02, 0.15, s);
    if sat_gate <= 0.0 {
        return rgb;
    }

    let weights = hsl_band_weights(h_deg);
    let mut dh_deg = 0.0f32;
    let mut ds = 0.0f32;
    let mut dl = 0.0f32;
    for i in 0..HSL_BAND_COUNT {
        let wi = weights[i];
        if wi > 0.0 {
            dh_deg += wi * (bands[i].hue / 100.0) * 45.0;
            ds += wi * (bands[i].sat / 100.0);
            dl += wi * (bands[i].lum / 100.0);
        }
    }

    if dh_deg == 0.0 && ds == 0.0 && dl == 0.0 {
        return rgb;
    }

    let h_new = (h_deg + dh_deg * sat_gate).rem_euclid(360.0);
    let s_new = (s * (1.0 + ds * sat_gate)).clamp(0.0, 1.0);
    let out_nr = hsl_to_rgb(h_new, s_new, l);
    let lum_gain = 2.0_f32.powf(dl * sat_gate * 0.9);
    [
        out_nr[0] * peak * lum_gain + neg[0],
        out_nr[1] * peak * lum_gain + neg[1],
        out_nr[2] * peak * lum_gain + neg[2],
    ]
}

#[inline]
fn signed_hue_delta(h_deg: f32, center_deg: f32) -> f32 {
    let mut d = (h_deg - center_deg).rem_euclid(360.0);
    if d > 180.0 {
        d -= 360.0;
    }
    d
}

#[inline]
fn skin_weight(h_deg: f32, s: f32) -> f32 {
    let dist = signed_hue_delta(h_deg, 28.0).abs();
    let hue_w = 1.0 - smoothstep(10.0, 36.0, dist);
    let sat_w = smoothstep(0.06, 0.25, s) * (1.0 - smoothstep(0.65, 0.92, s));
    hue_w * sat_w
}

#[inline]
fn wheel_chroma(swatch_srgb: [f32; 3]) -> [f32; 3] {
    let lin = [
        srgb_to_linear(sanitize(swatch_srgb[0]).clamp(0.0, 1.0)),
        srgb_to_linear(sanitize(swatch_srgb[1]).clamp(0.0, 1.0)),
        srgb_to_linear(sanitize(swatch_srgb[2]).clamp(0.0, 1.0)),
    ];
    let y = rec709_luma(lin);
    [lin[0] - y, lin[1] - y, lin[2] - y]
}

#[inline]
fn rec709_luma(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

#[inline]
fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn srgb_to_linear_pos(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb_pos(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn srgb_to_linear(v: f32) -> f32 {
    if v >= 0.0 {
        srgb_to_linear_pos(v)
    } else {
        -srgb_to_linear_pos(-v)
    }
}

#[inline]
fn linear_to_srgb(v: f32) -> f32 {
    if v >= 0.0 {
        linear_to_srgb_pos(v)
    } else {
        -linear_to_srgb_pos(-v)
    }
}

#[inline]
fn rgb_to_hsl(rgb: [f32; 3]) -> (f32, f32, f32) {
    let r = rgb[0];
    let g = rgb[1];
    let b = rgb[2];
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let delta = max_c - min_c;
    let l = 0.5 * (max_c + min_c);

    if delta <= 1e-6 {
        return (0.0, 0.0, l);
    }

    let denom = 1.0 - (2.0 * l - 1.0).abs();
    let s = if denom > 1e-6 {
        (delta / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let mut h = if max_c == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max_c == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    h = (h * 60.0).rem_euclid(360.0);
    (h, s, l)
}

#[inline]
fn hsl_to_rgb(h_deg: f32, s: f32, l: f32) -> [f32; 3] {
    if s <= 1e-6 {
        return [l, l, l];
    }
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h_prime = h_deg.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h_prime.rem_euclid(2.0) - 1.0).abs());
    let m = l - 0.5 * c;

    let (r1, g1, b1) = match h_prime.floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r1 + m, g1 + m, b1 + m]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_one(pixel: [f32; 4], params: &Params) -> [f32; 4] {
        let mut buf = pixel;
        render(&mut buf, 1, 1, params);
        buf
    }

    #[test]
    fn default_and_mix_zero_are_bit_exact_identity() {
        let src = [0.2, 0.5, 0.9, 1.0, 1.8, 0.4, 0.1, 1.0, 0.1, 0.2, 0.3, 0.5, 0.0, 0.0, 0.0, 0.0];
        let mut out_default = src;
        render(&mut out_default, 4, 1, &Params::default());
        assert_eq!(out_default, src);

        let mut crazy = Params {
            exposure: 2.5,
            contrast: 80.0,
            temperature: 60.0,
            shadow_color: [0.1, 0.3, 0.9],
            shadow_lift: 40.0,
            mix: 0.0,
            ..Params::default()
        };
        crazy.hsl_bands[0].sat = -100.0;
        let mut out_mix0 = src;
        render(&mut out_mix0, 4, 1, &crazy);
        assert_eq!(out_mix0, src);
    }

    #[test]
    fn exposure_contrast_wb_and_mix_half() {
        let gray = [0.5, 0.5, 0.5, 1.0];
        let p_ev = Params {
            exposure: 1.0,
            ..Params::default()
        };
        let out_ev = render_one(gray, &p_ev);
        let lin_in = srgb_to_linear(0.5);
        let lin_out = srgb_to_linear(out_ev[0]);
        assert!((lin_out - lin_in * 2.0).abs() < 1e-4, "lin_in={lin_in} lin_out={lin_out}");

        // Contrast pulls dark below pivot down and bright above pivot up; HDR stays bounded.
        let p_c = Params {
            contrast: 60.0,
            ..Params::default()
        };
        assert!(render_one([0.2, 0.2, 0.2, 1.0], &p_c)[0] < 0.2);
        assert!(render_one([0.8, 0.8, 0.8, 1.0], &p_c)[0] > 0.8);
        let hdr_c = render_one([2.5, 2.5, 2.5, 1.0], &p_c);
        assert!(hdr_c[0].is_finite() && hdr_c[0] > 1.0 && hdr_c[0] < 10.0);

        // Temperature & tint
        let warm = render_one(gray, &Params { temperature: 70.0, ..Params::default() });
        assert!(warm[0] > warm[1] && warm[1] > warm[2]);
        let cool = render_one(gray, &Params { temperature: -70.0, ..Params::default() });
        assert!(cool[2] > cool[1] && cool[1] > cool[0]);
        let green = render_one(gray, &Params { tint: -70.0, ..Params::default() });
        assert!(green[1] > green[0] && green[1] > green[2]);
        let magenta = render_one(gray, &Params { tint: 70.0, ..Params::default() });
        assert!(magenta[0] > magenta[1] && magenta[2] > magenta[1]);

        // Mix 0.5 matches midpoint.
        let p_half = Params {
            exposure: 1.0,
            mix: 0.5,
            ..Params::default()
        };
        let out_half = render_one(gray, &p_half);
        assert!((out_half[0] - (0.5 + 0.5 * (out_ev[0] - 0.5))).abs() < 1e-5);
    }

    #[test]
    fn saturation_vibrance_highlights_and_shadows() {
        let p_desat = Params {
            saturation: -100.0,
            ..Params::default()
        };
        let g = render_one([0.9, 0.2, 0.1, 1.0], &p_desat);
        assert!((g[0] - g[1]).abs() < 1e-5 && (g[1] - g[2]).abs() < 1e-5);

        // Vibrance boosts muted color more strongly than already-saturated color.
        let p_vib = Params {
            vibrance: 80.0,
            ..Params::default()
        };
        let muted = render_one([0.55, 0.45, 0.45, 1.0], &p_vib);
        let vivid = render_one([0.95, 0.15, 0.15, 1.0], &p_vib);
        let muted_gain = (muted[0] - muted[1]) / (0.55 - 0.45);
        let vivid_gain = (vivid[0] - vivid[1]) / (0.95 - 0.15);
        assert!(muted_gain > vivid_gain);

        // Shadows lift darks much more than white; Highlights recover brights much more than darks.
        let p_sh = Params {
            shadows: 100.0,
            ..Params::default()
        };
        let dark_up = render_one([0.2, 0.2, 0.2, 1.0], &p_sh)[0] - 0.2;
        let bright_up = render_one([0.95, 0.95, 0.95, 1.0], &p_sh)[0] - 0.95;
        assert!(dark_up > 0.05 && bright_up < 0.01);

        let p_hi = Params {
            highlights: -100.0,
            ..Params::default()
        };
        let bright_dn = 0.95 - render_one([0.95, 0.95, 0.95, 1.0], &p_hi)[0];
        let dark_dn = 0.2 - render_one([0.2, 0.2, 0.2, 1.0], &p_hi)[0];
        assert!(bright_dn > 0.1 && dark_dn < 0.01);
    }

    #[test]
    fn three_way_wheels_are_luminance_localized() {
        let p_s = Params {
            shadow_color: [0.1, 0.4, 0.95],
            ..Params::default()
        };
        let sh = render_one([0.18, 0.18, 0.18, 1.0], &p_s);
        let wh = render_one([1.0, 1.0, 1.0, 1.0], &p_s);
        assert!(sh[2] > sh[0] + 0.05, "shadow tinted blue: {sh:?}");
        assert!((wh[0] - 1.0).abs() < 1e-5 && (wh[2] - 1.0).abs() < 1e-5);

        let p_m = Params {
            midtone_gamma: 60.0,
            midtone_color: [0.95, 0.6, 0.2],
            ..Params::default()
        };
        let md = render_one([0.5, 0.5, 0.5, 1.0], &p_m);
        let bk = render_one([0.0, 0.0, 0.0, 1.0], &p_m);
        assert!(md[0] > md[2] + 0.04 && md[1] > 0.55, "midtone lifted & warm: {md:?}");
        assert_eq!(bk, [0.0, 0.0, 0.0, 1.0]);

        let p_h = Params {
            highlight_gain: 50.0,
            highlight_color: [1.0, 0.7, 0.3],
            ..Params::default()
        };
        let hi = render_one([0.9, 0.9, 0.9, 1.0], &p_h);
        let bk2 = render_one([0.0, 0.0, 0.0, 1.0], &p_h);
        assert!(hi[0] > hi[2] + 0.08 && hi[0] > 1.0, "HDR highlight gain & tint: {hi:?}");
        assert_eq!(bk2, [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn hsl_eq_partition_of_unity_and_isolation() {
        for deg in 0..360 {
            let w = hsl_band_weights(deg as f32);
            let sum: f32 = w.iter().sum();
            assert!((sum - 1.0).abs() < 1e-5, "deg={deg} sum={sum}");
            for v in w {
                assert!((-1e-6..=1.0 + 1e-6).contains(&v));
            }
        }
        for (i, &c) in HSL_BAND_CENTERS.iter().enumerate() {
            let w = hsl_band_weights(c);
            assert!((w[i] - 1.0).abs() < 1e-5);
        }

        // Red band sat = -100 desaturates red while leaving blue and gray untouched.
        let mut p = Params::default();
        p.hsl_bands[0].sat = -100.0;
        let red_out = render_one([0.9, 0.1, 0.1, 1.0], &p);
        assert!((red_out[0] - red_out[1]).abs() < 1e-4 && (red_out[1] - red_out[2]).abs() < 1e-4);

        let blue_in = [0.1, 0.1, 0.9, 1.0];
        assert_eq!(render_one(blue_in, &p), blue_in);

        let gray_in = [0.5, 0.5, 0.5, 1.0];
        assert_eq!(render_one(gray_in, &p), gray_in);

        // HDR hue shift preserves peak > 1.0.
        let mut p_hue = Params::default();
        p_hue.hsl_bands[0].hue = 100.0; // +45° red -> yellow-orange
        let hdr_red = render_one([2.0, 0.2, 0.2, 1.0], &p_hue);
        assert!(hdr_red[0] > 1.5 && hdr_red[1] > 1.0 && hdr_red[2] < 0.3);
    }

    #[test]
    fn lut_stage_alpha_premul_and_nan_safety() {
        let mut swap_text = String::from("LUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    swap_text.push_str(&format!("{b} {g} {r}\n"));
                }
            }
        }
        let lut = Arc::new(CubeLut::parse(&swap_text).unwrap());

        let p = Params {
            lut: Some(lut),
            lut_strength: 1.0,
            ..Params::default()
        };
        // Premultiplied pixel with alpha = 0.5 representing straight [0.8, 0.2, 0.1]
        let out = render_one([0.4, 0.1, 0.05, 0.5], &p);
        assert!((out[0] - 0.05).abs() < 1e-5);
        assert!((out[1] - 0.10).abs() < 1e-5);
        assert!((out[2] - 0.40).abs() < 1e-5);
        assert!((out[3] - 0.50).abs() < 1e-5);

        // Transparent pixel stays zero.
        let trans = render_one([0.5, 0.2, 0.1, 0.0], &p);
        assert_eq!(trans, [0.0, 0.0, 0.0, 0.0]);

        // NaN / Inf inputs sanitized to finite numbers.
        let bad = render_one([f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0], &Params {
            exposure: 0.5,
            ..Params::default()
        });
        assert!(bad.iter().all(|v| v.is_finite()));

        // Multithreaded path equals single-pixel path.
        let mut big = vec![0.4f32, 0.1, 0.05, 0.5].repeat(8192);
        render(&mut big, 128, 64, &p);
        for chunk in big.chunks_exact(4) {
            assert!((chunk[0] - out[0]).abs() < 1e-6);
            assert!((chunk[2] - out[2]).abs() < 1e-6);
            assert!((chunk[3] - out[3]).abs() < 1e-6);
        }
    }

    #[test]
    fn tone_curve_identity_and_lift() {
        let mut id_lut = [0.0_f32; 256];
        for i in 0..256 {
            id_lut[i] = i as f32 / 255.0;
        }
        let p_id = Params {
            tone_curve: Some([id_lut; 4]),
            ..Params::default()
        };
        let src = [0.25, 0.5, 0.75, 1.0];
        let out_id = render_one(src, &p_id);
        for c in 0..4 {
            assert!((out_id[c] - src[c]).abs() < 1e-6);
        }

        let mut lift = id_lut;
        for i in 0..256 {
            let x = i as f32 / 255.0;
            lift[i] = x.powf(0.5);
        }
        let p_lift = Params {
            tone_curve: Some([lift, id_lut, id_lut, id_lut]),
            ..Params::default()
        };
        let out_lift = render_one([0.25, 0.25, 0.25, 1.0], &p_lift);
        assert!(out_lift[0] > 0.48 && out_lift[0] < 0.52);
    }
}

#[inline]
fn sample_lut_hdr(lut: &[f32; 256], v: f32) -> f32 {
    if v <= 0.0 {
        return lut[0].max(0.0);
    }
    if v >= 1.0 {
        let slope = (lut[255] - lut[251]) * (255.0 / 4.0);
        return (lut[255] + (v - 1.0) * slope.max(0.0)).max(0.0);
    }
    let pos = v * 255.0;
    let i = (pos as usize).min(254);
    let f = pos - i as f32;
    lut[i] + (lut[i + 1] - lut[i]) * f
}
