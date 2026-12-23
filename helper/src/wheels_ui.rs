// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Pure-Rust 3-Way Color Wheels + Palette Swatches `custom_ui` widget for `mos_colorista`.
//! Drives the real `shadow_color`/`midtone_color`/`highlight_color` and
//! `shadow_lift`/`midtone_gamma`/`highlight_gain` parameters directly.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::f32::consts::TAU;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WheelsState {
    #[serde(default)]
    pub sel: usize,
    #[serde(default)]
    pub drag: Option<usize>,
    #[serde(default)]
    pub drag_bar: Option<usize>,
}

pub fn default_state_json() -> String {
    r#"{"sel":0}"#.to_string()
}

fn parse_state(state: &str) -> WheelsState {
    serde_json::from_str(state).unwrap_or_default()
}

// Flat offsets in `mos_colorista`
const WHEEL_COLOR_BASES: [usize; 3] = [8, 13, 18];
const WHEEL_MASTER_SLOTS: [usize; 3] = [12, 17, 22];
const WHEEL_COLOR_IDS: [&str; 3] = ["shadow_color", "midtone_color", "highlight_color"];
const WHEEL_MASTER_IDS: [&str; 3] = ["shadow_lift", "midtone_gamma", "highlight_gain"];
const WHEEL_LABELS: [&str; 3] = ["阴影 Lift", "中间调 Gamma", "高光 Gain"];

const SWATCHES: [(&str, [f32; 3]); 8] = [
    ("中性", [0.50, 0.50, 0.50]),
    ("青影", [0.24, 0.58, 0.66]),
    ("冰蓝", [0.30, 0.46, 0.78]),
    ("暖橙", [0.80, 0.52, 0.28]),
    ("琥珀", [0.76, 0.62, 0.26]),
    ("翡翠", [0.28, 0.64, 0.46]),
    ("品红", [0.72, 0.34, 0.62]),
    ("暖白", [0.68, 0.62, 0.56]),
];

fn f_at(flat: &[f64], idx: usize, def: f32) -> f32 {
    flat.get(idx)
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
        .unwrap_or(def)
}

fn wheel_rgb(flat: &[f64], idx: usize) -> [f32; 3] {
    let base = WHEEL_COLOR_BASES[idx];
    [
        f_at(flat, base, 0.5).clamp(0.0, 1.0),
        f_at(flat, base + 1, 0.5).clamp(0.0, 1.0),
        f_at(flat, base + 2, 0.5).clamp(0.0, 1.0),
    ]
}

fn wheel_master(flat: &[f64], idx: usize) -> f32 {
    f_at(flat, WHEEL_MASTER_SLOTS[idx], 0.0).clamp(-100.0, 100.0)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let i = h6.floor() as i32;
    let f = h6 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i.rem_euclid(6) {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

fn rgb_to_wheel_xy(rgb: [f32; 3]) -> (f32, f32) {
    let luma = (rgb[0] + rgb[1] + rgb[2]) / 3.0;
    let dr = rgb[0] - luma;
    let dg = rgb[1] - luma;
    let db = rgb[2] - luma;
    let x = dr - 0.5 * dg - 0.5 * db;
    let y = -0.866_025_4 * dg + 0.866_025_4 * db;
    let dx = (x * 2.0).clamp(-1.0, 1.0);
    let dy = (y * 2.0).clamp(-1.0, 1.0);
    let mag = dx.hypot(dy);
    if mag > 1.0 { (dx / mag, dy / mag) } else { (dx, dy) }
}

fn wheel_xy_to_rgb(dx: f32, dy: f32) -> [f32; 3] {
    let mag = dx.hypot(dy);
    let (cx, cy) = if mag > 1.0 { (dx / mag, dy / mag) } else { (dx, dy) };
    let r = 0.5 + cx * 0.333_333_3;
    let g = 0.5 - cx * 0.166_666_7 - cy * 0.288_675_1;
    let b = 0.5 - cx * 0.166_666_7 + cy * 0.288_675_1;
    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
}

struct Layout {
    centers: [[f32; 2]; 3],
    radius: f32,
    bar_rects: [[f32; 4]; 3],
    swatch_rects: [[f32; 4]; 8],
}

fn layout(w: f32, h: f32) -> Layout {
    let pad_l = 10.0;
    let pad_r = 28.0;
    let top = 22.0;
    let swatch_h = 22.0;
    let bar_h = 10.0;
    let inner_w = (w - pad_l - pad_r).max(160.0);
    let col_w = inner_w / 3.0;
    let avail_h = (h - top - swatch_h - bar_h - 32.0).max(40.0);
    let radius = ((col_w * 0.44).min(avail_h * 0.5)).max(22.0);
    let cy = top + avail_h * 0.5;
    let mut centers = [[0.0; 2]; 3];
    let mut bar_rects = [[0.0; 4]; 3];
    for i in 0..3 {
        let cx = pad_l + col_w * (i as f32 + 0.5);
        centers[i] = [cx, cy];
        let bw = (radius * 1.9).min(col_w - 14.0).max(36.0);
        let by = cy + radius + 8.0;
        bar_rects[i] = [cx - bw * 0.5, by, cx + bw * 0.5, by + bar_h];
    }
    let sw_gap = 4.0;
    let sw_w = ((inner_w - sw_gap * 7.0) / 8.0).max(12.0);
    let sw_y = (h - swatch_h - 8.0).max(cy + radius + bar_h + 14.0);
    let mut swatch_rects = [[0.0; 4]; 8];
    for i in 0..8 {
        let x0 = pad_l + i as f32 * (sw_w + sw_gap);
        swatch_rects[i] = [x0, sw_y, x0 + sw_w, sw_y + swatch_h];
    }
    Layout { centers, radius, bar_rects, swatch_rects }
}

pub fn render_pixels(width: u32, height: u32, flat: &[f64]) -> Option<Vec<u8>> {
    let w = width.clamp(1, 1024) as usize;
    let h = height.clamp(1, 1024) as usize;
    let lay = layout(w as f32, h as f32);
    let mut rgba = vec![0u8; w * h * 4];
    for px in rgba.chunks_exact_mut(4) {
        px[0] = 22;
        px[1] = 24;
        px[2] = 30;
        px[3] = 255;
    }
    let r = lay.radius;
    for (idx, center) in lay.centers.iter().enumerate() {
        let m = wheel_master(flat, idx) / 100.0;
        let v_disp = (0.72 + 0.28 * m).clamp(0.32, 1.0);
        let x0 = (center[0] - r - 2.0).floor().max(0.0) as usize;
        let x1 = (center[0] + r + 2.0).ceil().min(w as f32) as usize;
        let y0 = (center[1] - r - 2.0).floor().max(0.0) as usize;
        let y1 = (center[1] + r + 2.0).ceil().min(h as f32) as usize;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - center[1];
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - center[0];
                let dist = dx.hypot(dy);
                if dist <= r + 1.2 {
                    let sat = (dist / r).clamp(0.0, 1.0);
                    let ang = (-dy).atan2(dx);
                    let hue = (ang / TAU).rem_euclid(1.0);
                    let mut rgb = hsv_to_rgb(hue, sat.powf(0.95), v_disp);
                    let rim_shade = 1.0 - 0.14 * sat.powi(4);
                    rgb[0] *= rim_shade;
                    rgb[1] *= rim_shade;
                    rgb[2] *= rim_shade;
                    let aa = (r + 0.8 - dist).clamp(0.0, 1.0);
                    let o = (y * w + x) * 4;
                    let inv = 1.0 - aa;
                    rgba[o] = (22.0 * inv + rgb[0] * 255.0 * aa).round().clamp(0.0, 255.0) as u8;
                    rgba[o + 1] = (24.0 * inv + rgb[1] * 255.0 * aa).round().clamp(0.0, 255.0) as u8;
                    rgba[o + 2] = (30.0 * inv + rgb[2] * 255.0 * aa).round().clamp(0.0, 255.0) as u8;
                    rgba[o + 3] = 255;
                }
            }
        }
    }
    Some(rgba)
}

pub fn draw(size: [f32; 2], flat: &[f64], state: &str) -> Value {
    let w = size[0].max(180.0);
    let h = size[1].max(120.0);
    let lay = layout(w, h);
    let st = parse_state(state);
    let mut ops = Vec::with_capacity(56);

    for i in 0..3 {
        let c = lay.centers[i];
        let r = lay.radius;
        let rgb = wheel_rgb(flat, i);
        let (dx, dy) = rgb_to_wheel_xy(rgb);
        let master = wheel_master(flat, i);
        let is_sel = st.sel == i;

        ops.push(json!({
            "kind":"text","at":[c[0], 11.0],"text":WHEEL_LABELS[i],"size":10.5,
            "color": if is_sel { [0.36, 0.84, 1.0, 1.0] } else { [0.76, 0.80, 0.88, 1.0] },
            "align":"center"
        }));
        ops.push(json!({
            "kind":"circle","center":[c[0], c[1]],"radius": r + 1.0,
            "stroke": if is_sel { [0.34, 0.82, 1.0, 0.95] } else { [0.34, 0.38, 0.46, 0.85] },
            "stroke_width": if is_sel { 1.8 } else { 1.0 }
        }));
        ops.push(json!({"kind":"polyline","points":[[c[0]-6.0,c[1]],[c[0]+6.0,c[1]]],"stroke":[1,1,1,0.32],"stroke_width":0.8}));
        ops.push(json!({"kind":"polyline","points":[[c[0],c[1]-6.0],[c[0],c[1]+6.0]],"stroke":[1,1,1,0.32],"stroke_width":0.8}));

        let px = c[0] + dx * (r - 4.0);
        let py = c[1] + dy * (r - 4.0);
        if dx.hypot(dy) > 0.02 {
            ops.push(json!({"kind":"polyline","points":[[c[0],c[1]],[px,py]],"stroke":[1,1,1,0.42],"stroke_width":1.0}));
        }
        ops.push(json!({
            "kind":"circle","center":[px, py],"radius": 5.5,
            "fill":[rgb[0], rgb[1], rgb[2], 1.0],"stroke":[1.0,1.0,1.0,0.95],"stroke_width":1.6
        }));

        let br = lay.bar_rects[i];
        ops.push(json!({
            "kind":"linearGradient","min":[br[0],br[1]],"max":[br[2],br[3]],
            "from":[br[0],br[1]],"to":[br[2],br[1]],
            "stops":[{"t":0,"color":[0.08,0.09,0.11,1]},{"t":0.5,"color":[0.45,0.47,0.52,1]},{"t":1,"color":[0.96,0.96,0.98,1]}],
            "rounding":3.0
        }));
        let frac = ((master + 100.0) / 200.0).clamp(0.0, 1.0);
        let kx = br[0] + frac * (br[2] - br[0]);
        ops.push(json!({
            "kind":"rect","min":[kx-2.5,br[1]-1.5],"max":[kx+2.5,br[3]+1.5],
            "fill":[1,1,1,0.95],"stroke":[0.08,0.09,0.12,1],"stroke_width":1.0,"rounding":1.5
        }));
    }

    for (i, (label, col)) in SWATCHES.iter().enumerate() {
        let sr = lay.swatch_rects[i];
        ops.push(json!({
            "kind":"rect","min":[sr[0],sr[1]],"max":[sr[2],sr[3]],
            "fill":[col[0],col[1],col[2],1.0],"stroke":[0.28,0.32,0.40,0.9],"stroke_width":1.0,"rounding":3.0
        }));
        let lum = 0.2126 * col[0] + 0.7152 * col[1] + 0.0722 * col[2];
        ops.push(json!({
            "kind":"text","at":[(sr[0]+sr[2])*0.5, (sr[1]+sr[3])*0.5],"text":label,"size":9.0,
            "color": if lum > 0.52 { [0.06,0.07,0.09,0.9] } else { [0.95,0.96,0.98,0.92] },
            "align":"center"
        }));
    }
    Value::Array(ops)
}

pub fn handle_event(param_id: &str, state: &str, event: &Value) -> Value {
    let w = event.get("width").and_then(|v| v.as_f64()).unwrap_or(320.0) as f32;
    let h = event.get("height").and_then(|v| v.as_f64()).unwrap_or(210.0) as f32;
    let x = event.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let y = event.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let kind = event.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let lay = layout(w, h);
    let mut st = parse_state(state);
    let mut updates: Vec<Value> = Vec::new();
    let mut st_changed = false;

    match kind {
        "doubleClick" => {
            for i in 0..3 {
                let c = lay.centers[i];
                if (x - c[0]).hypot(y - c[1]) <= lay.radius + 4.0 {
                    st.sel = i;
                    st_changed = true;
                    updates.push(json!({"id": WHEEL_COLOR_IDS[i], "value": [0.5, 0.5, 0.5, 1.0]}));
                    updates.push(json!({"id": WHEEL_MASTER_IDS[i], "value": 0.0}));
                    break;
                }
            }
        }
        "down" => {
            let mut hit = false;
            for i in 0..3 {
                let c = lay.centers[i];
                if (x - c[0]).hypot(y - c[1]) <= lay.radius + 4.0 {
                    st.sel = i;
                    st.drag = Some(i);
                    st.drag_bar = None;
                    st_changed = true;
                    let dx = (x - c[0]) / (lay.radius - 4.0).max(1.0);
                    let dy = (y - c[1]) / (lay.radius - 4.0).max(1.0);
                    let rgb = wheel_xy_to_rgb(dx, dy);
                    updates.push(json!({"id": WHEEL_COLOR_IDS[i], "value": [rgb[0], rgb[1], rgb[2], 1.0]}));
                    hit = true;
                    break;
                }
                let br = lay.bar_rects[i];
                if x >= br[0] - 4.0 && x <= br[2] + 4.0 && y >= br[1] - 4.0 && y <= br[3] + 4.0 {
                    st.sel = i;
                    st.drag = None;
                    st.drag_bar = Some(i);
                    st_changed = true;
                    let frac = ((x - br[0]) / (br[2] - br[0]).max(1.0)).clamp(0.0, 1.0);
                    updates.push(json!({"id": WHEEL_MASTER_IDS[i], "value": (frac * 200.0 - 100.0).round()}));
                    hit = true;
                    break;
                }
            }
            if !hit {
                for (si, sr) in lay.swatch_rects.iter().enumerate() {
                    if x >= sr[0] && x <= sr[2] && y >= sr[1] && y <= sr[3] {
                        let col = SWATCHES[si].1;
                        updates.push(json!({"id": WHEEL_COLOR_IDS[st.sel.min(2)], "value": [col[0], col[1], col[2], 1.0]}));
                        break;
                    }
                }
            }
        }
        "drag" => {
            if let Some(i) = st.drag {
                let i = i.min(2);
                let c = lay.centers[i];
                let dx = (x - c[0]) / (lay.radius - 4.0).max(1.0);
                let dy = (y - c[1]) / (lay.radius - 4.0).max(1.0);
                let rgb = wheel_xy_to_rgb(dx, dy);
                updates.push(json!({"id": WHEEL_COLOR_IDS[i], "value": [rgb[0], rgb[1], rgb[2], 1.0]}));
            } else if let Some(i) = st.drag_bar {
                let i = i.min(2);
                let br = lay.bar_rects[i];
                let frac = ((x - br[0]) / (br[2] - br[0]).max(1.0)).clamp(0.0, 1.0);
                updates.push(json!({"id": WHEEL_MASTER_IDS[i], "value": (frac * 200.0 - 100.0).round()}));
            }
        }
        "up" => {
            if st.drag.is_some() || st.drag_bar.is_some() {
                st.drag = None;
                st.drag_bar = None;
                st_changed = true;
            }
        }
        _ => {}
    }

    if st_changed {
        let s = serde_json::to_string(&st).unwrap_or_else(|_| state.to_string());
        updates.push(json!({"id": param_id, "value": s}));
    }
    let repaint = !updates.is_empty();
    json!({"setParams": updates, "cursor": if repaint { "grabbing" } else { "default" }, "repaint": repaint})
}
