// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Full-width borderless Colorista V-style inline Effect Controls panels for `mos_colorista`:
//! - `color_wheels_ui` (`height: 410.0`): large shoulder-to-shoulder Pyramid 3-Way Color Wheels
//!   (Shadows left & Highlights right filling the full width, Midtones raised high and enlarged).
//! - `hsl_eq_ui` (`height: 248.0`): dedicated enlarged Dual 8-band HSL Spider Wheels + 8 chunky
//!   vertical Luminance EQ faders.
//!
//! Both stay strictly under EffectCraft-m's 512px inline texture cap for 1:1 sharpness and ignore
//! wheel scroll events so scrolling Effect Controls never mutates grading values.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WheelDrag {
    Wheel(usize),
    RingSat(usize),
    RingLuma(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HslDrag {
    Hue(usize),
    Sat(usize),
    Lum(usize),
}

fn default_sel() -> usize { 1 }
fn default_grey() -> [f32; 3] { [0.5, 0.5, 0.5] }
fn default_hsl() -> [[f32; 3]; 8] { [[0.0; 3]; 8] }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WheelsState {
    #[serde(default = "default_sel")]
    pub sel: usize,
    #[serde(default)]
    pub drag: Option<WheelDrag>,
    #[serde(default = "default_grey")]
    pub shadow_color: [f32; 3],
    #[serde(default)]
    pub shadow_lift: f32,
    #[serde(default)]
    pub shadow_sat: f32,
    #[serde(default = "default_grey")]
    pub midtone_color: [f32; 3],
    #[serde(default)]
    pub midtone_gamma: f32,
    #[serde(default)]
    pub midtone_sat: f32,
    #[serde(default = "default_grey")]
    pub highlight_color: [f32; 3],
    #[serde(default)]
    pub highlight_gain: f32,
    #[serde(default)]
    pub highlight_sat: f32,
    /// Legacy field kept for backward-compatible parsing when `hsl_eq_ui` is empty.
    #[serde(default = "default_hsl")]
    pub hsl: [[f32; 3]; 8],
}

impl Default for WheelsState {
    fn default() -> Self {
        Self {
            sel: 1,
            drag: None,
            shadow_color: default_grey(),
            shadow_lift: 0.0,
            shadow_sat: 0.0,
            midtone_color: default_grey(),
            midtone_gamma: 0.0,
            midtone_sat: 0.0,
            highlight_color: default_grey(),
            highlight_gain: 0.0,
            highlight_sat: 0.0,
            hsl: default_hsl(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HslState {
    #[serde(default = "default_hsl")]
    pub hsl: [[f32; 3]; 8],
    #[serde(default)]
    pub drag: Option<HslDrag>,
}

impl Default for HslState {
    fn default() -> Self {
        Self { hsl: default_hsl(), drag: None }
    }
}

pub fn default_wheels_json() -> String {
    serde_json::to_string(&WheelsState::default()).unwrap_or_else(|_| r#"{"sel":1}"#.to_string())
}

pub fn default_hsl_json() -> String {
    serde_json::to_string(&HslState::default()).unwrap_or_else(|_| "{}".to_string())
}

pub fn decode_wheels(state: &str) -> WheelsState {
    let mut s: WheelsState = serde_json::from_str(state).unwrap_or_default();
    s.sel = s.sel.min(2);
    for c in [&mut s.shadow_color, &mut s.midtone_color, &mut s.highlight_color] {
        for ch in c.iter_mut() {
            *ch = if ch.is_finite() { ch.clamp(0.0, 1.0) } else { 0.5 };
        }
    }
    for m in [&mut s.shadow_lift, &mut s.midtone_gamma, &mut s.highlight_gain] {
        *m = if m.is_finite() { m.clamp(-100.0, 100.0) } else { 0.0 };
    }
    for sv in [&mut s.shadow_sat, &mut s.midtone_sat, &mut s.highlight_sat] {
        *sv = if sv.is_finite() { sv.clamp(-100.0, 100.0) } else { 0.0 };
    }
    for band in &mut s.hsl {
        for ch in band.iter_mut() {
            *ch = if ch.is_finite() { ch.clamp(-100.0, 100.0) } else { 0.0 };
        }
    }
    s
}

pub fn decode_hsl(state: &str) -> HslState {
    let mut s: HslState = serde_json::from_str(state).unwrap_or_default();
    for band in &mut s.hsl {
        for ch in band.iter_mut() {
            *ch = if ch.is_finite() { ch.clamp(-100.0, 100.0) } else { 0.0 };
        }
    }
    s
}

const WHEEL_LABELS: [&str; 3] = ["阴影 Lift", "中间调 Gamma", "高光 Gain"];
const WHEEL_SHORT: [&str; 3] = ["阴影 Lift", "中间调", "高光 Gain"];
const ACCENT: [f32; 3] = [0.34, 0.80, 0.98]; // Studio Cyan

const HSL_BANDS: [(&str, f32, [f32; 3]); 8] = [
    ("红", 0.0, [0.90, 0.30, 0.32]),
    ("橙", 30.0, [0.92, 0.56, 0.26]),
    ("黄", 60.0, [0.88, 0.78, 0.28]),
    ("绿", 120.0, [0.32, 0.80, 0.46]),
    ("青", 180.0, [0.26, 0.78, 0.82]),
    ("蓝", 240.0, [0.34, 0.54, 0.92]),
    ("紫", 280.0, [0.62, 0.42, 0.90]),
    ("品", 320.0, [0.86, 0.36, 0.74]),
];

fn wheel_rgb(st: &WheelsState, idx: usize) -> [f32; 3] {
    match idx { 0 => st.shadow_color, 1 => st.midtone_color, _ => st.highlight_color }
}
fn set_wheel_rgb(st: &mut WheelsState, idx: usize, rgb: [f32; 3]) {
    let c = [rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0)];
    match idx { 0 => st.shadow_color = c, 1 => st.midtone_color = c, _ => st.highlight_color = c }
}
fn wheel_master(st: &WheelsState, idx: usize) -> f32 {
    match idx { 0 => st.shadow_lift, 1 => st.midtone_gamma, _ => st.highlight_gain }
}
fn set_wheel_master(st: &mut WheelsState, idx: usize, val: f32) {
    let v = val.clamp(-100.0, 100.0);
    match idx { 0 => st.shadow_lift = v, 1 => st.midtone_gamma = v, _ => st.highlight_gain = v }
}
fn wheel_sat(st: &WheelsState, idx: usize) -> f32 {
    match idx { 0 => st.shadow_sat, 1 => st.midtone_sat, _ => st.highlight_sat }
}
fn set_wheel_sat(st: &mut WheelsState, idx: usize, val: f32) {
    let v = val.clamp(-100.0, 100.0);
    match idx { 0 => st.shadow_sat = v, 1 => st.midtone_sat = v, _ => st.highlight_sat = v }
}
fn wheel_dirty(st: &WheelsState, idx: usize) -> bool {
    let rgb = wheel_rgb(st, idx);
    (rgb[0] - 0.5).abs() >= 0.006
        || (rgb[1] - 0.5).abs() >= 0.006
        || (rgb[2] - 0.5).abs() >= 0.006
        || wheel_master(st, idx).abs() >= 0.5
        || wheel_sat(st, idx).abs() >= 0.5
}
fn hsl_dirty(st: &HslState) -> bool {
    st.hsl.iter().any(|b| b[0].abs() >= 0.5 || b[1].abs() >= 0.5 || b[2].abs() >= 0.5)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let i = h6.floor() as i32;
    let f = h6 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i.rem_euclid(6) {
        0 => [v, t, p], 1 => [q, v, p], 2 => [p, v, t],
        3 => [p, q, v], 4 => [t, p, v], _ => [v, p, q],
    }
}

fn balanced_hue_rgb(hue: f32, sat: f32, val: f32) -> [f32; 3] {
    let pure = hsv_to_rgb(hue, sat, 1.0);
    let lum = 0.2126 * pure[0] + 0.7152 * pure[1] + 0.0722 * pure[2];
    let target = (0.50 / lum.max(0.20)).clamp(0.64, 1.06);
    let k = (val * (0.34 + 0.66 * target)).clamp(0.0, 1.0);
    [(pure[0] * k).clamp(0.0, 1.0), (pure[1] * k).clamp(0.0, 1.0), (pure[2] * k).clamp(0.0, 1.0)]
}

fn rgb_to_wheel_xy(rgb: [f32; 3]) -> (f32, f32) {
    let luma = (rgb[0] + rgb[1] + rgb[2]) / 3.0;
    let dr = rgb[0] - luma; let dg = rgb[1] - luma; let db = rgb[2] - luma;
    let dx = ((dr - 0.5 * dg - 0.5 * db) * 2.0).clamp(-1.0, 1.0);
    let dy = ((-0.866_025_4 * dg + 0.866_025_4 * db) * 2.0).clamp(-1.0, 1.0);
    let mag = dx.hypot(dy);
    if mag > 1.0 { (dx / mag, dy / mag) } else { (dx, dy) }
}

fn wheel_xy_to_rgb(dx: f32, dy: f32) -> [f32; 3] {
    let mag = dx.hypot(dy);
    let (cx, cy) = if mag > 1.0 { (dx / mag, dy / mag) } else { (dx, dy) };
    [
        (0.5 + cx * 0.333_333_3).clamp(0.0, 1.0),
        (0.5 - cx * 0.166_666_7 - cy * 0.288_675_1).clamp(0.0, 1.0),
        (0.5 - cx * 0.166_666_7 + cy * 0.288_675_1).clamp(0.0, 1.0),
    ]
}

const ACCENT_VIOLET: [f32; 3] = [0.60, 0.44, 0.98]; // MOSSLS Violet/Cyan Sat accent
const HALF_SPAN: f32 = PI * 0.5 - 0.28; // ~1.29 rad — clean gaps at 12 and 6 o'clock
const HUE_RING_R: f32 = 0.68;
const HUE_SPAN_RAD: f32 = 0.52; // ±30° tangential shift

#[inline]
fn wrap_pi(mut a: f32) -> f32 {
    while a > PI { a -= TAU; }
    while a < -PI { a += TAU; }
    a
}

fn sat_to_left_ang(sat: f32) -> f32 {
    PI + (sat / 100.0).clamp(-1.0, 1.0) * HALF_SPAN
}
fn pos_to_sat(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    let rel = (-(y - cy)).atan2(-(x - cx));
    ((rel / HALF_SPAN).clamp(-1.0, 1.0) * 100.0).round()
}
fn master_to_right_ang(val: f32) -> f32 {
    -(val / 100.0).clamp(-1.0, 1.0) * HALF_SPAN
}
fn pos_to_master(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    let rel = (-(y - cy)).atan2(x - cx);
    ((rel / HALF_SPAN).clamp(-1.0, 1.0) * 100.0).round()
}

// --- Layouts ---
struct WheelsLayout {
    reset_btn: [f32; 4],
    centers: [[f32; 2]; 3],
    wheel_r: f32,
    ring_in: f32,
    ring_out: f32,
}

fn wheels_layout(w: f32, h: f32) -> WheelsLayout {
    let pad_l = 36.0_f32.min(w * 0.12);
    let pad_r = 12.0_f32;
    let cw = (w - pad_l - pad_r).max(210.0);
    let mid_x = pad_l + cw * 0.5;
    let reset_btn = [w - pad_r - 56.0, 2.0, w - pad_r, 20.0];

    // Huge shoulder-to-shoulder triangle filling the full width (e.g. 172px diameter at w=420!)
    let ring_out = ((cw - 24.0) / 4.0).clamp(58.0, 86.0);
    let ring_in = ring_out - 9.0;
    let wheel_r = ring_in - 3.5;
    let max_span_x = (cw * 0.5 - ring_out - 4.0).max(ring_out + 4.0);
    let span_x = (ring_out + 10.0).min(max_span_x);

    // Raise top wheel high and enlarge equally; pack bottom two shoulder-to-shoulder below.
    let top_y = 36.0 + ring_out;
    let sep = 2.0 * ring_out + 18.0;
    let dy = (sep * sep - span_x * span_x).max(0.0).sqrt();
    let bot_y = (top_y + dy).min((h - ring_out - 28.0).max(top_y + ring_out * 1.15));

    WheelsLayout {
        reset_btn,
        centers: [[mid_x - span_x, bot_y], [mid_x, top_y], [mid_x + span_x, bot_y]],
        wheel_r,
        ring_in,
        ring_out,
    }
}

struct HslLayout {
    reset_btn: [f32; 4],
    hsl_hue_c: [f32; 2],
    hsl_sat_c: [f32; 2],
    hsl_r: f32,
    lum_faders: [[f32; 4]; 8],
}

fn hsl_layout(w: f32, h: f32) -> HslLayout {
    let pad_l = 36.0_f32.min(w * 0.12);
    let pad_r = 12.0_f32;
    let cw = (w - pad_l - pad_r).max(210.0);
    let mid_x = pad_l + cw * 0.5;
    let reset_btn = [w - pad_r - 56.0, 2.0, w - pad_r, 20.0];

    let hsl_r = ((cw - 48.0) / 4.0).clamp(38.0, 56.0);
    let hsl_y = 40.0 + hsl_r;
    let offset_x = (hsl_r + 22.0).min(cw * 0.5 - hsl_r - 8.0);
    let hsl_hue_c = [mid_x - offset_x, hsl_y];
    let hsl_sat_c = [mid_x + offset_x, hsl_y];

    let f_pad_x = 8.0;
    let f_w = (cw - f_pad_x * 2.0) / 8.0;
    let f_y0 = hsl_y + hsl_r + 16.0;
    let f_y1 = (h - 20.0).max(f_y0 + 48.0);
    let mut lum_faders = [[0.0; 4]; 8];
    for bi in 0..8 {
        let cx = pad_l + f_pad_x + f_w * (bi as f32 + 0.5);
        lum_faders[bi] = [cx - 5.0, f_y0, cx + 5.0, f_y1];
    }

    HslLayout { reset_btn, hsl_hue_c, hsl_sat_c, hsl_r, lum_faders }
}

// --- SDF & pixel helpers ---
#[inline]
fn hit_rect(x: f32, y: f32, r: [f32; 4], pad: f32) -> bool {
    r[2] > r[0] && r[3] > r[1] && x >= r[0] - pad && x <= r[2] + pad && y >= r[1] - pad && y <= r[3] + pad
}
#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
#[inline]
fn sd_round_rect(px: f32, py: f32, r: [f32; 4], rad: f32) -> f32 {
    let cx = (r[0] + r[2]) * 0.5; let cy = (r[1] + r[3]) * 0.5;
    let hx = ((r[2] - r[0]) * 0.5 - rad).max(0.0);
    let hy = ((r[3] - r[1]) * 0.5 - rad).max(0.0);
    let qx = (px - cx).abs() - hx; let qy = (py - cy).abs() - hy;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad
}
#[inline]
fn composite_px(rgba: &mut [u8], o: usize, sr: f32, sg: f32, sb: f32, sa: f32) {
    let sa = sa.clamp(0.0, 1.0);
    if sa <= 0.001 { return; }
    let da = rgba[o + 3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-5 { return; }
    let inv = da * (1.0 - sa);
    rgba[o] = (((sr * sa + rgba[o] as f32 / 255.0 * inv) / out_a) * 255.0).round().clamp(0.0, 255.0) as u8;
    rgba[o + 1] = (((sg * sa + rgba[o + 1] as f32 / 255.0 * inv) / out_a) * 255.0).round().clamp(0.0, 255.0) as u8;
    rgba[o + 2] = (((sb * sa + rgba[o + 2] as f32 / 255.0 * inv) / out_a) * 255.0).round().clamp(0.0, 255.0) as u8;
    rgba[o + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn paint_wheel_with_ring(
    rgba: &mut [u8], w: usize, h: usize, center: [f32; 2], r: f32, ring_in: f32, ring_out: f32, rgb: [f32; 3], sat: f32, master: f32, is_sel: bool,
) {
    let (puck_dx, puck_dy) = rgb_to_wheel_xy(rgb);
    let puck_mag = puck_dx.hypot(puck_dy).min(1.0);
    let spot_col = balanced_hue_rgb(((-puck_dy).atan2(puck_dx) / TAU).rem_euclid(1.0), 0.80, 0.90);
    let m_norm = (master / 100.0).clamp(-1.0, 1.0);
    let s_norm = (sat / 100.0).clamp(-1.0, 1.0);
    let dish_luma = 0.095 + 0.032 * m_norm;

    let x0 = (center[0] - ring_out - 4.0).floor().max(0.0) as usize;
    let x1 = (center[0] + ring_out + 4.0).ceil().min(w as f32) as usize;
    let y0 = (center[1] - ring_out - 4.0).floor().max(0.0) as usize;
    let y1 = (center[1] + ring_out + 4.0).ceil().min(h as f32) as usize;
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - center[1];
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - center[0];
            let dist = dx.hypot(dy);
            if dist > ring_out + 3.2 { continue; }
            let o = (y * w + x) * 4;
            if is_sel && dist > ring_out - 0.5 && dist <= ring_out + 3.2 {
                let g = (1.0 - (dist - (ring_out - 0.5)) / 3.7).clamp(0.0, 1.0);
                composite_px(rgba, o, ACCENT[0], ACCENT[1], ACCENT[2], g * g * 0.24);
            }
            if dist >= ring_in - 0.8 && dist <= ring_out + 0.8 {
                let cov = smoothstep(ring_in - 0.8, ring_in + 0.1, dist) * (1.0 - smoothstep(ring_out - 0.1, ring_out + 0.8, dist));
                if dx < 0.0 {
                    // Left semicircle: Saturation (-100 bottom-left .. 0 at 9 o'clock .. +100 top-left)
                    let rel = (-dy).atan2(-dx);
                    if rel.abs() <= HALF_SPAN + 0.08 {
                        let frac = (rel / HALF_SPAN).clamp(-1.0, 1.0) * 0.5 + 0.5;
                        // Desaturated charcoal -> neutral gray -> vibrant violet/cyan chroma
                        let (mut cr, mut cg, mut cb) = if frac < 0.5 {
                            let t = frac * 2.0;
                            (0.08 + 0.10 * t, 0.085 + 0.105 * t, 0.10 + 0.12 * t)
                        } else {
                            let t = (frac - 0.5) * 2.0;
                            let target_r = ACCENT_VIOLET[0] * 0.65 + ACCENT[0] * 0.35;
                            let target_g = ACCENT_VIOLET[1] * 0.65 + ACCENT[1] * 0.35;
                            let target_b = ACCENT_VIOLET[2] * 0.65 + ACCENT[2] * 0.35;
                            (
                                0.18 + (target_r - 0.18) * t,
                                0.19 + (target_g - 0.19) * t,
                                0.22 + (target_b - 0.22) * t,
                            )
                        };
                        let lo = 0.0_f32.min(s_norm * HALF_SPAN);
                        let hi = 0.0_f32.max(s_norm * HALF_SPAN);
                        if rel >= lo && rel <= hi && (hi - lo) > 0.03 {
                            let km = if is_sel { 0.84 } else { 0.56 };
                            let ar = ACCENT_VIOLET[0] * 0.55 + ACCENT[0] * 0.45;
                            let ag = ACCENT_VIOLET[1] * 0.55 + ACCENT[1] * 0.45;
                            let ab = ACCENT_VIOLET[2] * 0.55 + ACCENT[2] * 0.45;
                            cr = cr * (1.0 - km) + ar * km;
                            cg = cg * (1.0 - km) + ag * km;
                            cb = cb * (1.0 - km) + ab * km;
                        }
                        composite_px(rgba, o, cr, cg, cb, cov);
                    }
                } else {
                    // Right semicircle: Brightness/Luma (-100 bottom-right .. 0 at 3 o'clock .. +100 top-right)
                    let rel = (-dy).atan2(dx);
                    if rel.abs() <= HALF_SPAN + 0.08 {
                        let frac = (rel / HALF_SPAN).clamp(-1.0, 1.0) * 0.5 + 0.5;
                        let base = 0.065 + 0.44 * frac * frac;
                        let (mut cr, mut cg, mut cb) = (base, base + 0.008, base + 0.018);
                        let lo = 0.0_f32.min(m_norm * HALF_SPAN);
                        let hi = 0.0_f32.max(m_norm * HALF_SPAN);
                        if rel >= lo && rel <= hi && (hi - lo) > 0.03 {
                            let km = if is_sel { 0.82 } else { 0.54 };
                            cr = cr * (1.0 - km) + ACCENT[0] * km;
                            cg = cg * (1.0 - km) + ACCENT[1] * km;
                            cb = cb * (1.0 - km) + ACCENT[2] * km;
                        }
                        composite_px(rgba, o, cr, cg, cb, cov);
                    }
                }
            }
            if dist <= r + 0.6 {
                let aa = (r + 0.6 - dist).clamp(0.0, 1.0);
                let u = (dist / r).clamp(0.0, 1.0);
                let hcol = balanced_hue_rgb(((-dy).atan2(dx) / TAU).rem_euclid(1.0), 0.84, 0.78 + 0.12 * m_norm);
                let dish_sat = 0.035 + 0.25 * (u / 0.80).min(1.0).powf(1.50);
                let ring_t = smoothstep(0.74, 0.88, u);
                let col_mix = (dish_sat * (1.0 - ring_t) + 0.76 * ring_t).clamp(0.0, 1.0);
                let light = 1.0 + 0.07 * ((-dx - dy) / (r * 1.5)).clamp(-0.6, 0.8);
                let rim_ao = 1.0 - 0.24 * smoothstep(0.86, 1.0, u);
                let mut cr = (dish_luma * (1.0 - col_mix) + hcol[0] * col_mix) * light * rim_ao;
                let mut cg = ((dish_luma + 0.008) * (1.0 - col_mix) + hcol[1] * col_mix) * light * rim_ao;
                let mut cb = ((dish_luma + 0.022) * (1.0 - col_mix) + hcol[2] * col_mix) * light * rim_ao;
                if puck_mag > 0.03 && u < 0.88 {
                    let ndx = dx / r - puck_dx * 0.82;
                    let ndy = dy / r - puck_dy * 0.82;
                    let spot = (-(ndx * ndx + ndy * ndy) * 5.0).exp() * puck_mag * 0.28 * (1.0 - ring_t);
                    cr += spot_col[0] * spot; cg += spot_col[1] * spot; cb += spot_col[2] * spot;
                }
                composite_px(rgba, o, cr, cg, cb, aa);
            }
        }
    }
}

fn paint_hsl_dish(rgba: &mut [u8], w: usize, h: usize, center: [f32; 2], r: f32, is_hue: bool) {
    let x0 = (center[0] - r - 3.0).floor().max(0.0) as usize;
    let x1 = (center[0] + r + 3.0).ceil().min(w as f32) as usize;
    let y0 = (center[1] - r - 3.0).floor().max(0.0) as usize;
    let y1 = (center[1] + r + 3.0).ceil().min(h as f32) as usize;
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - center[1];
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - center[0];
            let dist = dx.hypot(dy);
            if dist > r + 1.5 { continue; }
            let aa = (r + 0.8 - dist).clamp(0.0, 1.0);
            let u = (dist / r).clamp(0.0, 1.0);
            let hcol = balanced_hue_rgb(((-dy).atan2(dx) / TAU).rem_euclid(1.0), 0.82, 0.78);
            let col_mix = if is_hue { 0.04 + 0.68 * smoothstep(0.76, 0.90, u) } else { 0.04 + 0.52 * u.powf(1.35) };
            let base = 0.068 + 0.018 * (1.0 - u);
            composite_px(rgba, (y * w + x) * 4, base * (1.0 - col_mix) + hcol[0] * col_mix, (base + 0.006) * (1.0 - col_mix) + hcol[1] * col_mix, (base + 0.016) * (1.0 - col_mix) + hcol[2] * col_mix, aa);
        }
    }
}

fn paint_vertical_fader(rgba: &mut [u8], w: usize, h: usize, rect: [f32; 4], val: f32, col: [f32; 3]) {
    let rad = (rect[2] - rect[0]) * 0.5;
    let mid_y = (rect[1] + rect[3]) * 0.5;
    let fh = (rect[3] - rect[1]).max(1.0);
    let ky = rect[3] - ((val + 100.0) / 200.0).clamp(0.0, 1.0) * fh;
    let f0 = mid_y.min(ky); let f1 = mid_y.max(ky);
    let x0 = (rect[0] - 1.0).floor().max(0.0) as usize;
    let x1 = (rect[2] + 1.0).ceil().min(w as f32) as usize;
    let y0 = (rect[1] - 1.0).floor().max(0.0) as usize;
    let y1 = (rect[3] + 1.0).ceil().min(h as f32) as usize;
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let d = sd_round_rect(px, py, rect, rad);
            if d < 1.0 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                let (cr, cg, cb) = if py >= f0 && py <= f1 && (f1 - f0) > 1.0 {
                    (col[0] * 0.88, col[1] * 0.88, col[2] * 0.88)
                } else {
                    (0.064, 0.072, 0.092)
                };
                composite_px(rgba, (y * w + x) * 4, cr, cg, cb, cov);
            }
        }
    }
}

fn hsl_hue_pt(c: [f32; 2], r: f32, band_idx: usize, val: f32) -> [f32; 2] {
    let ang = HSL_BANDS[band_idx].1.to_radians() + (val / 100.0).clamp(-1.0, 1.0) * HUE_SPAN_RAD;
    let rad = r * HUE_RING_R;
    [c[0] + ang.cos() * rad, c[1] - ang.sin() * rad]
}
fn hsl_sat_pt(c: [f32; 2], r: f32, band_idx: usize, val: f32) -> [f32; 2] {
    let ang = HSL_BANDS[band_idx].1.to_radians();
    let rad = r * (0.56 + (val / 100.0).clamp(-1.0, 1.0) * 0.34).clamp(0.16, 0.92);
    [c[0] + ang.cos() * rad, c[1] - ang.sin() * rad]
}

// --- Public routing for both `color_wheels_ui` and `hsl_eq_ui` ---
pub fn render_pixels(param_id: &str, width: u32, height: u32, _flat: &[f64], state: &str) -> Option<Vec<u8>> {
    let w = width.clamp(1, 1024) as usize;
    let h = height.clamp(1, 1024) as usize;
    let mut rgba = vec![0u8; w * h * 4];
    if param_id == "hsl_eq_ui" {
        let st = decode_hsl(state);
        let lay = hsl_layout(w as f32, h as f32);
        paint_hsl_dish(&mut rgba, w, h, lay.hsl_hue_c, lay.hsl_r, true);
        paint_hsl_dish(&mut rgba, w, h, lay.hsl_sat_c, lay.hsl_r, false);
        for (bi, band) in HSL_BANDS.iter().enumerate() {
            paint_vertical_fader(&mut rgba, w, h, lay.lum_faders[bi], st.hsl[bi][2], band.2);
        }
    } else {
        let st = decode_wheels(state);
        let lay = wheels_layout(w as f32, h as f32);
        for i in 0..3 {
            paint_wheel_with_ring(&mut rgba, w, h, lay.centers[i], lay.wheel_r, lay.ring_in, lay.ring_out, wheel_rgb(&st, i), wheel_sat(&st, i), wheel_master(&st, i), st.sel == i);
        }
    }
    Some(rgba)
}

pub fn draw(param_id: &str, size: [f32; 2], _flat: &[f64], state: &str, _histogram: Option<&[u32]>) -> Value {
    if param_id == "hsl_eq_ui" {
        return draw_hsl(size[0].max(240.0), size[1].max(220.0), state);
    }
    draw_wheels(size[0].max(240.0), size[1].max(320.0), state)
}

fn draw_wheels(w: f32, h: f32, state: &str) -> Value {
    let st = decode_wheels(state);
    let lay = wheels_layout(w, h);
    let mut ops = Vec::with_capacity(96);

    let sel_rgb = wheel_rgb(&st, st.sel);
    ops.push(json!({"kind":"circle","center":[10.0,11.0],"radius":3.4,"fill":[ACCENT[0],ACCENT[1],ACCENT[2],1.0]}));
    ops.push(json!({"kind":"text","at":[19.0,11.0],"text":WHEEL_SHORT[st.sel],"size":10.2,"color":[0.94,0.95,0.98,0.96],"align":"left"}));
    ops.push(json!({
        "kind":"text","at":[82.0,11.0],
        "text":format!("R{:+.2} G{:+.2} B{:+.2}", (sel_rgb[0]-0.5)*2.0, (sel_rgb[1]-0.5)*2.0, (sel_rgb[2]-0.5)*2.0),
        "size":9.0,"color":[0.60,0.66,0.76,0.92],"align":"left","mono":true
    }));
    let dirty = (0..3).any(|i| wheel_dirty(&st, i));
    ops.push(json!({
        "kind":"rect","min":[lay.reset_btn[0],lay.reset_btn[1]],"max":[lay.reset_btn[2],lay.reset_btn[3]],
        "fill": if dirty { [0.18,0.21,0.27,0.96] } else { [0.12,0.135,0.175,0.80] },
        "stroke": if dirty { [ACCENT[0],ACCENT[1],ACCENT[2],0.58] } else { [0.24,0.27,0.34,0.60] },
        "stroke_width":0.8,"rounding":9.0
    }));
    ops.push(json!({"kind":"text","at":[(lay.reset_btn[0]+lay.reset_btn[2])*0.5,11.0],"text":"复位色轮","size":8.8,"color": if dirty { [0.95,0.96,0.98,0.95] } else { [0.54,0.58,0.66,0.82] },"align":"center"}));

    for i in 0..3 {
        let c = lay.centers[i];
        let r = lay.wheel_r;
        let rgb = wheel_rgb(&st, i);
        let (dx, dy) = rgb_to_wheel_xy(rgb);
        let sat = wheel_sat(&st, i);
        let master = wheel_master(&st, i);
        let is_sel = st.sel == i;

        let lbl_y = if i == 1 { c[1] - lay.ring_out - 10.0 } else { c[1] + lay.ring_out + 11.0 };
        ops.push(json!({
            "kind":"text","at":[c[0], lbl_y],
            "text": if i == 1 { WHEEL_LABELS[i] } else { WHEEL_SHORT[i] },
            "size":10.2,"color": if is_sel { [ACCENT[0],ACCENT[1],ACCENT[2],1.0] } else { [0.78,0.82,0.90,0.94] },"align":"center"
        }));
        let val_y = if i == 1 { c[1] + lay.ring_out + 11.0 } else { c[1] + lay.ring_out + 23.0 };
        let val_dirty = sat.abs() >= 0.5 || master.abs() >= 0.5;
        ops.push(json!({
            "kind":"text","at":[c[0], val_y],"text":format!("S{:+.0} · Y{:+.0}", sat, master),
            "size":9.0,"color": if val_dirty { [0.94,0.96,1.0,0.98] } else { [0.56,0.60,0.70,0.84] },
            "align":"center","mono":true
        }));

        ops.push(json!({"kind":"circle","center":[c[0],c[1]],"radius":r+0.2,"stroke": if is_sel { [ACCENT[0],ACCENT[1],ACCENT[2],0.90] } else { [0.28,0.32,0.40,0.70] },"stroke_width": if is_sel { 1.4 } else { 1.0 }}));
        // Neutral ticks at 9 o'clock (Sat = 0) and 3 o'clock (Y = 0)
        ops.push(json!({"kind":"polyline","points":[[c[0]-lay.ring_in,c[1]],[c[0]-lay.ring_out,c[1]]],"stroke":[1,1,1,0.68],"stroke_width":1.2}));
        ops.push(json!({"kind":"polyline","points":[[c[0]+lay.ring_in,c[1]],[c[0]+lay.ring_out,c[1]]],"stroke":[1,1,1,0.68],"stroke_width":1.2}));

        let rmid = (lay.ring_in + lay.ring_out) * 0.5;
        // Left knob: Saturation
        let sang = sat_to_left_ang(sat);
        let sx = c[0] + sang.cos() * rmid; let sy = c[1] + sang.sin() * rmid;
        ops.push(json!({"kind":"circle","center":[sx,sy],"radius":5.6,"fill":[0.06,0.07,0.09,0.95]}));
        ops.push(json!({"kind":"circle","center":[sx,sy],"radius":4.4,"fill":[0.96,0.97,0.99,1.0],"stroke": if is_sel { [ACCENT_VIOLET[0],ACCENT_VIOLET[1],ACCENT_VIOLET[2],1.0] } else { [0.20,0.22,0.26,0.9] },"stroke_width":1.2}));
        // Right knob: Luma
        let rang = master_to_right_ang(master);
        let rx = c[0] + rang.cos() * rmid; let ry = c[1] + rang.sin() * rmid;
        ops.push(json!({"kind":"circle","center":[rx,ry],"radius":5.6,"fill":[0.06,0.07,0.09,0.95]}));
        ops.push(json!({"kind":"circle","center":[rx,ry],"radius":4.4,"fill":[0.96,0.97,0.99,1.0],"stroke": if is_sel { [ACCENT[0],ACCENT[1],ACCENT[2],1.0] } else { [0.20,0.22,0.26,0.9] },"stroke_width":1.2}));

        let arm = 10.0;
        ops.push(json!({"kind":"polyline","points":[[c[0]-arm,c[1]],[c[0]+arm,c[1]]],"stroke":[1,1,1,0.22],"stroke_width":0.9}));
        ops.push(json!({"kind":"polyline","points":[[c[0],c[1]-arm],[c[0],c[1]+arm]],"stroke":[1,1,1,0.22],"stroke_width":0.9}));
        let px = c[0] + dx * (r * 0.80); let py = c[1] + dy * (r * 0.80);
        if dx.hypot(dy) > 0.03 {
            ops.push(json!({"kind":"polyline","points":[[c[0],c[1]],[px,py]],"stroke":[1,1,1,0.36],"stroke_width":1.2}));
        }
        ops.push(json!({"kind":"circle","center":[px,py+1.2],"radius":7.4,"fill":[0,0,0,0.44]}));
        ops.push(json!({"kind":"circle","center":[px,py],"radius":6.2,"fill":[rgb[0],rgb[1],rgb[2],1.0],"stroke": if is_sel { [1.0,1.0,1.0,0.98] } else { [0.85,0.88,0.94,0.88] },"stroke_width":1.8}));
    }
    Value::Array(ops)
}

fn draw_hsl(w: f32, h: f32, state: &str) -> Value {
    let st = decode_hsl(state);
    let lay = hsl_layout(w, h);
    let mut ops = Vec::with_capacity(96);

    ops.push(json!({"kind":"text","at":[8.0,11.0],"text":"HSL 8 通道 · 色彩均衡","size":9.8,"color":[0.72,0.78,0.88,0.94],"align":"left"}));
    if let Some(drag) = st.drag {
        let (lbl, col) = match drag {
            HslDrag::Hue(bi) => { let b = HSL_BANDS[bi.min(7)]; (format!("{} 色相 {:+.0}", b.0, st.hsl[bi.min(7)][0]), b.2) }
            HslDrag::Sat(bi) => { let b = HSL_BANDS[bi.min(7)]; (format!("{} 饱和 {:+.0}", b.0, st.hsl[bi.min(7)][1]), b.2) }
            HslDrag::Lum(bi) => { let b = HSL_BANDS[bi.min(7)]; (format!("{} 亮度 {:+.0}", b.0, st.hsl[bi.min(7)][2]), b.2) }
        };
        ops.push(json!({"kind":"text","at":[140.0,11.0],"text":lbl,"size":9.4,"color":[col[0],col[1],col[2],0.98],"align":"left","mono":true}));
    }
    let dirty = hsl_dirty(&st);
    ops.push(json!({
        "kind":"rect","min":[lay.reset_btn[0],lay.reset_btn[1]],"max":[lay.reset_btn[2],lay.reset_btn[3]],
        "fill": if dirty { [0.18,0.21,0.27,0.96] } else { [0.12,0.135,0.175,0.80] },
        "stroke": if dirty { [ACCENT[0],ACCENT[1],ACCENT[2],0.58] } else { [0.24,0.27,0.34,0.60] },
        "stroke_width":0.8,"rounding":9.0
    }));
    ops.push(json!({"kind":"text","at":[(lay.reset_btn[0]+lay.reset_btn[2])*0.5,11.0],"text":"复位 HSL","size":8.8,"color": if dirty { [0.95,0.96,0.98,0.95] } else { [0.54,0.58,0.66,0.82] },"align":"center"}));

    ops.push(json!({"kind":"text","at":[lay.hsl_hue_c[0],lay.hsl_hue_c[1]-lay.hsl_r-10.0],"text":"色相偏移 Hue","size":9.2,"color":[0.70,0.76,0.86,0.92],"align":"center"}));
    ops.push(json!({"kind":"text","at":[lay.hsl_sat_c[0],lay.hsl_sat_c[1]-lay.hsl_r-10.0],"text":"饱和度 Sat","size":9.2,"color":[0.70,0.76,0.86,0.92],"align":"center"}));
    ops.push(json!({"kind":"circle","center":lay.hsl_hue_c,"radius":lay.hsl_r*HUE_RING_R,"stroke":[1,1,1,0.22],"stroke_width":1.0}));
    ops.push(json!({"kind":"circle","center":lay.hsl_sat_c,"radius":lay.hsl_r*0.56,"stroke":[1,1,1,0.20],"stroke_width":0.9}));

    // Subtle neutral angle markers on Hue wheel & faint radial spokes on Sat wheel
    for band in &HSL_BANDS {
        let ang = band.1.to_radians();
        let (ca, sa) = (ang.cos(), ang.sin());
        let r_in = lay.hsl_r * (HUE_RING_R - 0.08);
        let r_out = lay.hsl_r * (HUE_RING_R + 0.08);
        ops.push(json!({
            "kind":"polyline",
            "points":[[lay.hsl_hue_c[0]+ca*r_in, lay.hsl_hue_c[1]-sa*r_in],[lay.hsl_hue_c[0]+ca*r_out, lay.hsl_hue_c[1]-sa*r_out]],
            "stroke":[band.2[0],band.2[1],band.2[2],0.38],"stroke_width":1.0
        }));
        ops.push(json!({
            "kind":"polyline",
            "points":[lay.hsl_sat_c,[lay.hsl_sat_c[0]+ca*lay.hsl_r*0.94, lay.hsl_sat_c[1]-sa*lay.hsl_r*0.94]],
            "stroke":[1,1,1,0.10],"stroke_width":0.8
        }));
    }

    let mut hue_poly = Vec::with_capacity(8);
    let mut sat_poly = Vec::with_capacity(8);
    for bi in 0..8 {
        hue_poly.push(hsl_hue_pt(lay.hsl_hue_c, lay.hsl_r, bi, st.hsl[bi][0]));
        sat_poly.push(hsl_sat_pt(lay.hsl_sat_c, lay.hsl_r, bi, st.hsl[bi][1]));
    }
    ops.push(json!({"kind":"polyline","points":hue_poly,"closed":true,"fill":[ACCENT[0],ACCENT[1],ACCENT[2],0.09],"stroke":[1,1,1,0.38],"stroke_width":1.1}));
    ops.push(json!({"kind":"polyline","points":sat_poly,"closed":true,"fill":[ACCENT[0],ACCENT[1],ACCENT[2],0.13],"stroke":[ACCENT[0],ACCENT[1],ACCENT[2],0.66],"stroke_width":1.2}));
    for (bi, band) in HSL_BANDS.iter().enumerate() {
        let hue_active = st.drag == Some(HslDrag::Hue(bi));
        let sat_active = st.drag == Some(HslDrag::Sat(bi));
        if hue_active {
            ops.push(json!({"kind":"circle","center":hue_poly[bi],"radius":8.2,"fill":[band.2[0],band.2[1],band.2[2],0.26],"stroke":[1,1,1,0.75],"stroke_width":1.0}));
        }
        ops.push(json!({"kind":"circle","center":hue_poly[bi],"radius": if hue_active { 5.4 } else { 4.6 },"fill":[band.2[0],band.2[1],band.2[2],1.0],"stroke":[1,1,1,0.92],"stroke_width":1.0}));
        if sat_active {
            ops.push(json!({"kind":"circle","center":sat_poly[bi],"radius":8.2,"fill":[band.2[0],band.2[1],band.2[2],0.26],"stroke":[1,1,1,0.75],"stroke_width":1.0}));
        }
        ops.push(json!({"kind":"circle","center":sat_poly[bi],"radius": if sat_active { 5.4 } else { 4.6 },"fill":[band.2[0],band.2[1],band.2[2],1.0],"stroke":[1,1,1,0.92],"stroke_width":1.0}));
    }

    for (bi, band) in HSL_BANDS.iter().enumerate() {
        let fr = lay.lum_faders[bi];
        let cx = (fr[0] + fr[2]) * 0.5;
        let mid_y = (fr[1] + fr[3]) * 0.5;
        let ky = fr[3] - ((st.hsl[bi][2] + 100.0) / 200.0).clamp(0.0, 1.0) * (fr[3] - fr[1]);
        ops.push(json!({"kind":"polyline","points":[[cx-8.5,mid_y],[cx+8.5,mid_y]],"stroke":[1,1,1,0.26],"stroke_width":0.9}));
        ops.push(json!({"kind":"rect","min":[cx-8.0,ky-2.8],"max":[cx+8.0,ky+2.8],"fill":[0.96,0.97,0.99,1.0],"stroke":[0.12,0.14,0.18,0.95],"stroke_width":0.9,"rounding":2.4}));
        ops.push(json!({"kind":"text","at":[cx,fr[3]+10.5],"text":band.0,"size":9.2,"color":[band.2[0],band.2[1],band.2[2],0.96],"align":"center"}));
    }
    Value::Array(ops)
}

pub fn handle_event(param_id: &str, _flat: &[f64], state: &str, event: &Value) -> Value {
    let kind = event.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    // Intentionally ignore scroll events so scrolling Effect Controls never mutates grading values.
    if kind == "scroll" {
        return json!({"setParams":[],"cursor":"default","repaint":false});
    }
    if param_id == "hsl_eq_ui" {
        return handle_hsl_event(param_id, state, event, kind);
    }
    handle_wheels_event(param_id, state, event, kind)
}

fn handle_wheels_event(param_id: &str, state: &str, event: &Value, kind: &str) -> Value {
    let w = event.get("width").and_then(|v| v.as_f64()).unwrap_or(420.0) as f32;
    let h = event.get("height").and_then(|v| v.as_f64()).unwrap_or(410.0) as f32;
    let x = event.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let y = event.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let ev_dx = event.get("dx").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let ev_dy = event.get("dy").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let shift = event.get("shift").and_then(|v| v.as_bool()).unwrap_or(false);
    let lay = wheels_layout(w, h);
    let mut st = decode_wheels(state);
    let mut changed = false;
    let mut cursor = "default";

    match kind {
        "hover" => {
            if hit_rect(x, y, lay.reset_btn, 0.0) { cursor = "pointer"; }
            else {
                for i in 0..3 {
                    let d = (x - lay.centers[i][0]).hypot(y - lay.centers[i][1]);
                    if d <= lay.wheel_r { cursor = "grab"; break; }
                    if d <= lay.ring_out + 4.0 { cursor = "resizeVertical"; break; }
                }
            }
            return json!({"setParams":[],"cursor":cursor,"repaint":false});
        }
        "doubleClick" => {
            for i in 0..3 {
                let c = lay.centers[i];
                let d = (x - c[0]).hypot(y - c[1]);
                if d <= lay.wheel_r {
                    st.sel = i;
                    set_wheel_rgb(&mut st, i, [0.5, 0.5, 0.5]);
                    set_wheel_sat(&mut st, i, 0.0);
                    set_wheel_master(&mut st, i, 0.0);
                    changed = true; break;
                } else if d <= lay.ring_out + 4.0 {
                    st.sel = i;
                    if x < c[0] { set_wheel_sat(&mut st, i, 0.0); } else { set_wheel_master(&mut st, i, 0.0); }
                    changed = true; break;
                }
            }
        }
        "down" => {
            if hit_rect(x, y, lay.reset_btn, 1.0) {
                let sel = st.sel; st = WheelsState { sel, ..WheelsState::default() }; changed = true; cursor = "pointer";
            } else {
                for i in 0..3 {
                    let c = lay.centers[i];
                    let d = (x - c[0]).hypot(y - c[1]);
                    if d <= lay.wheel_r {
                        st.sel = i; st.drag = Some(WheelDrag::Wheel(i));
                        let eff_r = (lay.wheel_r * 0.80).max(1.0);
                        set_wheel_rgb(&mut st, i, wheel_xy_to_rgb((x - c[0]) / eff_r, (y - c[1]) / eff_r));
                        changed = true; cursor = "grabbing"; break;
                    } else if d <= lay.ring_out + 5.0 {
                        st.sel = i;
                        if x < c[0] {
                            st.drag = Some(WheelDrag::RingSat(i));
                            set_wheel_sat(&mut st, i, pos_to_sat(x, y, c[0], c[1]));
                        } else {
                            st.drag = Some(WheelDrag::RingLuma(i));
                            set_wheel_master(&mut st, i, pos_to_master(x, y, c[0], c[1]));
                        }
                        changed = true; cursor = "grabbing"; break;
                    }
                }
            }
        }
        "drag" => {
            if let Some(target) = st.drag {
                cursor = "grabbing";
                match target {
                    WheelDrag::Wheel(i) => {
                        let i = i.min(2); let c = lay.centers[i]; let eff_r = (lay.wheel_r * 0.80).max(1.0);
                        let (cdx, cdy) = rgb_to_wheel_xy(wheel_rgb(&st, i));
                        let (dx, dy) = if shift { (cdx + ev_dx * 0.25 / eff_r, cdy + ev_dy * 0.25 / eff_r) } else { ((x - c[0]) / eff_r, (y - c[1]) / eff_r) };
                        set_wheel_rgb(&mut st, i, wheel_xy_to_rgb(dx, dy));
                        changed = true;
                    }
                    WheelDrag::RingSat(i) => {
                        let i = i.min(2); let c = lay.centers[i];
                        let s = if shift { (wheel_sat(&st, i) - ev_dy * 0.4).clamp(-100.0, 100.0).round() } else { pos_to_sat(x, y, c[0], c[1]) };
                        set_wheel_sat(&mut st, i, s);
                        changed = true;
                    }
                    WheelDrag::RingLuma(i) => {
                        let i = i.min(2); let c = lay.centers[i];
                        let m = if shift { (wheel_master(&st, i) - ev_dy * 0.4).clamp(-100.0, 100.0).round() } else { pos_to_master(x, y, c[0], c[1]) };
                        set_wheel_master(&mut st, i, m);
                        changed = true;
                    }
                }
            }
        }
        "up" => if st.drag.is_some() { st.drag = None; changed = true; },
        _ => {}
    }

    if changed {
        json!({"setParams":[{"id": param_id, "value": serde_json::to_string(&st).unwrap_or_default()}], "cursor": cursor, "repaint": true})
    } else {
        json!({"setParams":[], "cursor": cursor, "repaint": false})
    }
}

fn handle_hsl_event(param_id: &str, state: &str, event: &Value, kind: &str) -> Value {
    let w = event.get("width").and_then(|v| v.as_f64()).unwrap_or(420.0) as f32;
    let h = event.get("height").and_then(|v| v.as_f64()).unwrap_or(248.0) as f32;
    let x = event.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let y = event.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let lay = hsl_layout(w, h);
    let mut st = decode_hsl(state);
    let mut changed = false;
    let mut cursor = "default";

    match kind {
        "hover" => {
            if hit_rect(x, y, lay.reset_btn, 0.0) { cursor = "pointer"; }
            else if lay.lum_faders.iter().any(|r| hit_rect(x, y, *r, 6.0)) { cursor = "resizeVertical"; }
            else if (x - lay.hsl_hue_c[0]).hypot(y - lay.hsl_hue_c[1]) <= lay.hsl_r + 8.0 || (x - lay.hsl_sat_c[0]).hypot(y - lay.hsl_sat_c[1]) <= lay.hsl_r + 8.0 { cursor = "grab"; }
            return json!({"setParams":[],"cursor":cursor,"repaint":false});
        }
        "doubleClick" => {
            if (x - lay.hsl_hue_c[0]).hypot(y - lay.hsl_hue_c[1]) <= lay.hsl_r + 12.0 {
                if let Some(bi) = find_nearest_hsl_band(lay.hsl_hue_c, lay.hsl_r, &st, true, x, y) {
                    st.hsl[bi][0] = 0.0; changed = true;
                }
            } else if (x - lay.hsl_sat_c[0]).hypot(y - lay.hsl_sat_c[1]) <= lay.hsl_r + 12.0 {
                if let Some(bi) = find_nearest_hsl_band(lay.hsl_sat_c, lay.hsl_r, &st, false, x, y) {
                    st.hsl[bi][1] = 0.0; changed = true;
                }
            } else {
                for bi in 0..8 {
                    if hit_rect(x, y, lay.lum_faders[bi], 6.0) { st.hsl[bi][2] = 0.0; changed = true; break; }
                }
            }
        }
        "down" => {
            if hit_rect(x, y, lay.reset_btn, 1.0) {
                st = HslState::default(); changed = true; cursor = "pointer";
            } else if (x - lay.hsl_hue_c[0]).hypot(y - lay.hsl_hue_c[1]) <= lay.hsl_r + 12.0 {
                if let Some(bi) = find_nearest_hsl_band(lay.hsl_hue_c, lay.hsl_r, &st, true, x, y) {
                    st.drag = Some(HslDrag::Hue(bi)); st.hsl[bi][0] = band_hue_from_pos(lay.hsl_hue_c, lay.hsl_r, bi, x, y); changed = true; cursor = "grabbing";
                }
            } else if (x - lay.hsl_sat_c[0]).hypot(y - lay.hsl_sat_c[1]) <= lay.hsl_r + 12.0 {
                if let Some(bi) = find_nearest_hsl_band(lay.hsl_sat_c, lay.hsl_r, &st, false, x, y) {
                    st.drag = Some(HslDrag::Sat(bi)); st.hsl[bi][1] = band_sat_from_pos(lay.hsl_sat_c, lay.hsl_r, bi, x, y); changed = true; cursor = "grabbing";
                }
            } else {
                for (bi, fr) in lay.lum_faders.iter().enumerate() {
                    if hit_rect(x, y, *fr, 7.0) {
                        st.drag = Some(HslDrag::Lum(bi));
                        st.hsl[bi][2] = (((fr[3] - y) / (fr[3] - fr[1]).max(1.0)).clamp(0.0, 1.0) * 200.0 - 100.0).round();
                        changed = true; cursor = "grabbing"; break;
                    }
                }
            }
        }
        "drag" => {
            if let Some(target) = st.drag {
                cursor = "grabbing";
                match target {
                    HslDrag::Hue(bi) => { let bi = bi.min(7); st.hsl[bi][0] = band_hue_from_pos(lay.hsl_hue_c, lay.hsl_r, bi, x, y); changed = true; }
                    HslDrag::Sat(bi) => { let bi = bi.min(7); st.hsl[bi][1] = band_sat_from_pos(lay.hsl_sat_c, lay.hsl_r, bi, x, y); changed = true; }
                    HslDrag::Lum(bi) => {
                        let fr = lay.lum_faders[bi.min(7)];
                        st.hsl[bi.min(7)][2] = (((fr[3] - y) / (fr[3] - fr[1]).max(1.0)).clamp(0.0, 1.0) * 200.0 - 100.0).round();
                        changed = true;
                    }
                }
            }
        }
        "up" => if st.drag.is_some() { st.drag = None; changed = true; },
        _ => {}
    }

    if changed {
        json!({"setParams":[{"id": param_id, "value": serde_json::to_string(&st).unwrap_or_default()}], "cursor": cursor, "repaint": true})
    } else {
        json!({"setParams":[], "cursor": cursor, "repaint": false})
    }
}

fn find_nearest_hsl_band(c: [f32; 2], r: f32, st: &HslState, is_hue: bool, x: f32, y: f32) -> Option<usize> {
    let mut best = None;
    let mut best_d = 24.0_f32;
    for bi in 0..8 {
        let pt = if is_hue { hsl_hue_pt(c, r, bi, st.hsl[bi][0]) } else { hsl_sat_pt(c, r, bi, st.hsl[bi][1]) };
        let d = (x - pt[0]).hypot(y - pt[1]);
        if d < best_d { best_d = d; best = Some(bi); }
    }
    best
}
fn band_hue_from_pos(c: [f32; 2], r: f32, band_idx: usize, x: f32, y: f32) -> f32 {
    let base_ang = HSL_BANDS[band_idx].1.to_radians();
    let dx = x - c[0];
    let dy = -(y - c[1]);
    let raw = if dx.hypot(dy) >= 8.0 {
        let d = wrap_pi(dy.atan2(dx) - base_ang);
        d / HUE_SPAN_RAD
    } else {
        (-dx * base_ang.sin() + dy * base_ang.cos()) / (r.max(1.0) * HUE_RING_R * HUE_SPAN_RAD)
    };
    (raw.clamp(-1.0, 1.0) * 100.0).round()
}
fn band_sat_from_pos(c: [f32; 2], r: f32, band_idx: usize, x: f32, y: f32) -> f32 {
    let base_ang = HSL_BANDS[band_idx].1.to_radians();
    let proj = (x - c[0]) * base_ang.cos() + (-(y - c[1])) * base_ang.sin();
    ((((proj / r.max(1.0)) - 0.56) / 0.34).clamp(-1.0, 1.0) * 100.0).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_wheels_and_hsl_shoulder_to_shoulder_smoke() {
        let w_json = default_wheels_json();
        let h_json = default_hsl_json();
        let px_w = render_pixels("color_wheels_ui", 420, 410, &[], &w_json).unwrap();
        assert_eq!(px_w.len(), 420 * 410 * 4);
        assert_eq!(px_w[3], 0);
        let px_h = render_pixels("hsl_eq_ui", 420, 248, &[], &h_json).unwrap();
        assert_eq!(px_h.len(), 420 * 248 * 4);
        assert_eq!(px_h[3], 0);

        let lay = wheels_layout(420.0, 410.0);
        assert!(lay.ring_out >= 80.0, "expected large full-width wheels, got {}", lay.ring_out);
        let gap = (lay.centers[2][0] - lay.ring_out) - (lay.centers[0][0] + lay.ring_out);
        assert!(gap <= 24.0, "bottom wheels should sit shoulder-to-shoulder, got gap {gap}");

        // Scroll must be ignored on both panels
        assert_eq!(handle_event("color_wheels_ui", &[], &w_json, &json!({"kind":"scroll","x":210,"y":120,"width":420,"height":410,"scrollY":12}))["setParams"].as_array().unwrap().len(), 0);
        assert_eq!(handle_event("hsl_eq_ui", &[], &h_json, &json!({"kind":"scroll","x":130,"y":96,"width":420,"height":248,"scrollY":12}))["setParams"].as_array().unwrap().len(), 0);

        // Dragging midtone wheel updates color_wheels_ui
        let c1 = lay.centers[1];
        let down = handle_event("color_wheels_ui", &[], &w_json, &json!({"kind":"down","x":c1[0]+22.0,"y":c1[1],"width":420,"height":410}));
        assert_eq!(down["setParams"][0]["id"], "color_wheels_ui");
        assert!(decode_wheels(down["setParams"][0]["value"].as_str().unwrap()).midtone_color[0] > 0.52);
    }

    #[test]
    fn split_outer_ring_sat_and_luma_behavior() {
        let lay = wheels_layout(420.0, 410.0);
        let c = lay.centers[1];
        let rmid = (lay.ring_in + lay.ring_out) * 0.5;
        let w_json = default_wheels_json();
        let def_st = decode_wheels(&w_json);
        assert_eq!(def_st.midtone_sat, 0.0);
        assert_eq!(def_st.midtone_gamma, 0.0);
        // Knobs default at 9 o'clock (-1, 0) and 3 o'clock (+1, 0)
        assert!((sat_to_left_ang(0.0).cos() + 1.0).abs() < 1e-5);
        assert!(sat_to_left_ang(0.0).sin().abs() < 1e-5);
        assert!((master_to_right_ang(0.0).cos() - 1.0).abs() < 1e-5);
        assert!(master_to_right_ang(0.0).sin().abs() < 1e-5);

        // Left ring: drag up increases sat, drag down decreases sat
        let down_sat = handle_event("color_wheels_ui", &[], &w_json, &json!({
            "kind":"down","x":c[0] - rmid,"y":c[1] - 25.0,"width":420,"height":410
        }));
        let st_sat_up = decode_wheels(down_sat["setParams"][0]["value"].as_str().unwrap());
        assert!(st_sat_up.midtone_sat > 15.0, "expected sat > 15, got {}", st_sat_up.midtone_sat);
        assert_eq!(st_sat_up.midtone_gamma, 0.0);

        let drag_sat_dn = handle_event("color_wheels_ui", &[], down_sat["setParams"][0]["value"].as_str().unwrap(), &json!({
            "kind":"drag","x":c[0] - rmid,"y":c[1] + 25.0,"width":420,"height":410
        }));
        let st_sat_dn = decode_wheels(drag_sat_dn["setParams"][0]["value"].as_str().unwrap());
        assert!(st_sat_dn.midtone_sat < -15.0, "expected sat < -15, got {}", st_sat_dn.midtone_sat);

        // Double-click left arc resets sat only
        let dbl_sat = handle_event("color_wheels_ui", &[], drag_sat_dn["setParams"][0]["value"].as_str().unwrap(), &json!({
            "kind":"doubleClick","x":c[0] - rmid,"y":c[1],"width":420,"height":410
        }));
        assert_eq!(decode_wheels(dbl_sat["setParams"][0]["value"].as_str().unwrap()).midtone_sat, 0.0);

        // Right ring: drag up brightens, drag down darkens
        let down_lum = handle_event("color_wheels_ui", &[], &w_json, &json!({
            "kind":"down","x":c[0] + rmid,"y":c[1] - 25.0,"width":420,"height":410
        }));
        let st_lum_up = decode_wheels(down_lum["setParams"][0]["value"].as_str().unwrap());
        assert!(st_lum_up.midtone_gamma > 15.0, "expected luma > 15, got {}", st_lum_up.midtone_gamma);
        assert_eq!(st_lum_up.midtone_sat, 0.0);
    }

    #[test]
    fn hsl_hue_tangential_drag_and_sat_past_center_clamp() {
        let lay = hsl_layout(420.0, 248.0);
        let h_json = default_hsl_json();

        // Hue dot for Green (index 3, 120 deg) dragged tangentially +15 deg (~+50)
        let green_idx = 3usize;
        let pt0 = hsl_hue_pt(lay.hsl_hue_c, lay.hsl_r, green_idx, 0.0);
        let down_h = handle_event("hsl_eq_ui", &[], &h_json, &json!({
            "kind":"down","x":pt0[0],"y":pt0[1],"width":420,"height":248
        }));
        let st_down_h = down_h["setParams"][0]["value"].as_str().unwrap();
        assert_eq!(decode_hsl(st_down_h).drag, Some(HslDrag::Hue(green_idx)));
        let target_ang = (HSL_BANDS[green_idx].1 + 15.0).to_radians();
        let rad = lay.hsl_r * HUE_RING_R;
        let drag_h = handle_event("hsl_eq_ui", &[], st_down_h, &json!({
            "kind":"drag",
            "x": lay.hsl_hue_c[0] + target_ang.cos() * rad,
            "y": lay.hsl_hue_c[1] - target_ang.sin() * rad,
            "width":420,"height":248
        }));
        let hv = decode_hsl(drag_h["setParams"][0]["value"].as_str().unwrap()).hsl[green_idx][0];
        assert!(hv > 40.0 && hv < 60.0, "expected tangential hue ~50, got {hv}");

        // Near-center fallback must not flip wildly
        let near_c = band_hue_from_pos(lay.hsl_hue_c, lay.hsl_r, green_idx, lay.hsl_hue_c[0] + 1.0, lay.hsl_hue_c[1]);
        assert!(near_c.abs() <= 100.0 && near_c.is_finite());

        // Green Sat dot dragged inward PAST center must clamp cleanly to -100 (never bounce to +100)
        let spt0 = hsl_sat_pt(lay.hsl_sat_c, lay.hsl_r, green_idx, 0.0);
        let down_s = handle_event("hsl_eq_ui", &[], &h_json, &json!({
            "kind":"down","x":spt0[0],"y":spt0[1],"width":420,"height":248
        }));
        let st_down_s = down_s["setParams"][0]["value"].as_str().unwrap();
        let g_ang = HSL_BANDS[green_idx].1.to_radians();
        let drag_past = handle_event("hsl_eq_ui", &[], st_down_s, &json!({
            "kind":"drag",
            "x": lay.hsl_sat_c[0] - g_ang.cos() * lay.hsl_r * 0.8,
            "y": lay.hsl_sat_c[1] + g_ang.sin() * lay.hsl_r * 0.8,
            "width":420,"height":248
        }));
        let sv = decode_hsl(drag_past["setParams"][0]["value"].as_str().unwrap()).hsl[green_idx][1];
        assert_eq!(sv, -100.0, "dragging past center must clamp cleanly to -100, got {sv}");
    }
}
