// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! EffectCraft plug-in API 2 manifest and parameter flattening for `mos.colorista`.

use crate::engine::{self, HslBand, Params, HSL_BAND_COUNT};
use crate::lut;
use crate::wheels_ui;
use serde_json::{json, Value};

pub const EFFECT_ID: &str = "mos.colorista";

// Flat parameter indices (10 scalar slots + 1024 RGB tone curve LUT samples = 1034 slots).
// Text slots:
//   texts[0] = `color_wheels_ui` (3-Way Lift/Gamma/Gain colors & outer rings)
//   texts[1] = `hsl_eq_ui`       (8-band HSL Hue/Sat/Lum EQ)
//   texts[2] = `tone_curve`      (native RGB curve string)
//   texts[3] = `lut_path`        (.cube file path)
pub const I_EXPOSURE: usize = 0;
pub const I_CONTRAST: usize = 1;
pub const I_TEMPERATURE: usize = 2;
pub const I_TINT: usize = 3;
pub const I_SATURATION: usize = 4;
pub const I_VIBRANCE: usize = 5;
pub const I_HIGHLIGHTS: usize = 6;
pub const I_SHADOWS: usize = 7;

pub const I_TONE_CURVE_START: usize = 8;
pub const CURVE_LUT_SAMPLES: usize = 256;
pub const I_LUT_STRENGTH: usize = 1032;
pub const I_MIX: usize = 1033;
#[allow(dead_code)]
pub const FLAT_LEN: usize = 10 + CURVE_LUT_SAMPLES * 4;

pub fn manifest() -> Value {
    json!({
        "api": 2,
        "id": EFFECT_ID,
        "name": "mos_调色台",
        "category": "MOS 调色",
        "version": "2.1.0",
        "author": "MOSSLS",
        "description": "综合调色台：包含曝光/对比度/色温/色调/饱和度/自然饱和度/高光/阴影主调色、超大肩并肩无框线性光三路色轮（阴影 Lift / 中间调 Gamma / 高光 Gain）、独立放大 8 通道 HSL EQ 可视化面板、原生 RGB 色调曲线，以及支持四面体插值与自动缓存的 .cube 3D LUT 加载器。",
        "params": [
            // Primary
            {"id": "exposure", "name": "曝光 (EV)", "group": "主调色", "type": "slider", "default": 0.0, "min": -8.0, "max": 8.0, "sliderMin": -4.0, "sliderMax": 4.0, "decimals": 2},
            {"id": "contrast", "name": "对比度", "group": "主调色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "temperature", "name": "色温", "group": "主调色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "tint", "name": "色调", "group": "主调色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "saturation", "name": "饱和度", "group": "主调色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "vibrance", "name": "自然饱和度", "group": "主调色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "highlights", "name": "高光", "group": "主调色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "shadows", "name": "阴影", "group": "主调色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            // Split customui panels (both strictly under 512px inline texture cap for 1:1 sharpness)
            {"id": "color_wheels_ui", "name": "三路色轮", "group": "三路色轮", "type": "customui", "height": 410.0, "default": wheels_ui::default_wheels_json(), "expanded": true, "popout": false},
            {"id": "hsl_eq_ui", "name": "HSL 8 通道均衡", "group": "HSL 色彩均衡", "type": "customui", "height": 248.0, "default": wheels_ui::default_hsl_json(), "expanded": true, "popout": false},

            // Native RGB Tone Curve (flattens to 1024 f64 LUT samples at slots 8..1032; texts[2])
            {"id": "tone_curve", "name": "色调曲线", "group": "色调曲线", "type": "curve", "rgb": true, "default": "{\"rgb\":\"0,0 1,1\",\"red\":\"0,0 1,1\",\"green\":\"0,0 1,1\",\"blue\":\"0,0 1,1\"}"},

            // .cube 3D LUT (`lut_path` takes 0 slots in flat; lives in texts[3])
            {"id": "lut_path", "name": "LUT 文件路径 (.cube)", "group": "3D LUT", "type": "text", "default": ""},
            {"id": "lut_strength", "name": "LUT 强度 %", "group": "3D LUT", "type": "slider", "default": 100.0, "min": 0.0, "max": 100.0, "decimals": 1},

            // Output
            {"id": "mix", "name": "总体混合 %", "group": "输出", "type": "slider", "default": 100.0, "min": 0.0, "max": 100.0, "decimals": 1}
        ]
    })
}

#[inline]
fn get_f(flat: &[f64], idx: usize, default: f32) -> f32 {
    flat.get(idx)
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
        .unwrap_or(default)
}

pub fn parse_params(
    flat: &[f64],
    texts: &[String],
    _origin: [f64; 2],
    _layer_size: [f64; 2],
    _scale: f64,
) -> Params {
    let w_state = wheels_ui::decode_wheels(texts.first().map(String::as_str).unwrap_or(""));
    let h_raw = texts.get(1).map(String::as_str).unwrap_or("");
    let h_state = if h_raw.trim().is_empty() {
        wheels_ui::HslState { hsl: w_state.hsl, drag: None }
    } else {
        wheels_ui::decode_hsl(h_raw)
    };
    let mut hsl_bands = [HslBand::default(); HSL_BAND_COUNT];
    for (i, band) in hsl_bands.iter_mut().enumerate() {
        let vals = h_state.hsl[i];
        band.hue = vals[0].clamp(-100.0, 100.0);
        band.sat = vals[1].clamp(-100.0, 100.0);
        band.lum = vals[2].clamp(-100.0, 100.0);
    }

    let lut_strength = (get_f(flat, I_LUT_STRENGTH, 100.0) / 100.0).clamp(0.0, 1.0);
    let lut = if lut_strength > 0.0 {
        texts
            .get(3)
            .map(String::as_str)
            .and_then(lut::load_cached)
    } else {
        None
    };

    Params {
        exposure: get_f(flat, I_EXPOSURE, 0.0).clamp(-8.0, 8.0),
        contrast: get_f(flat, I_CONTRAST, 0.0).clamp(-100.0, 100.0),
        temperature: get_f(flat, I_TEMPERATURE, 0.0).clamp(-100.0, 100.0),
        tint: get_f(flat, I_TINT, 0.0).clamp(-100.0, 100.0),
        saturation: get_f(flat, I_SATURATION, 0.0).clamp(-100.0, 100.0),
        vibrance: get_f(flat, I_VIBRANCE, 0.0).clamp(-100.0, 100.0),
        highlights: get_f(flat, I_HIGHLIGHTS, 0.0).clamp(-100.0, 100.0),
        shadows: get_f(flat, I_SHADOWS, 0.0).clamp(-100.0, 100.0),

        shadow_color: [
            w_state.shadow_color[0].clamp(0.0, 1.0),
            w_state.shadow_color[1].clamp(0.0, 1.0),
            w_state.shadow_color[2].clamp(0.0, 1.0),
        ],
        shadow_lift: w_state.shadow_lift.clamp(-100.0, 100.0),
        shadow_sat: w_state.shadow_sat.clamp(-100.0, 100.0),

        midtone_color: [
            w_state.midtone_color[0].clamp(0.0, 1.0),
            w_state.midtone_color[1].clamp(0.0, 1.0),
            w_state.midtone_color[2].clamp(0.0, 1.0),
        ],
        midtone_gamma: w_state.midtone_gamma.clamp(-100.0, 100.0),
        midtone_sat: w_state.midtone_sat.clamp(-100.0, 100.0),

        highlight_color: [
            w_state.highlight_color[0].clamp(0.0, 1.0),
            w_state.highlight_color[1].clamp(0.0, 1.0),
            w_state.highlight_color[2].clamp(0.0, 1.0),
        ],
        highlight_gain: w_state.highlight_gain.clamp(-100.0, 100.0),
        highlight_sat: w_state.highlight_sat.clamp(-100.0, 100.0),

        hsl_bands,
        tone_curve: decode_tone_curve(flat),
        lut,
        lut_strength,
        mix: (get_f(flat, I_MIX, 100.0) / 100.0).clamp(0.0, 1.0),
    }
}

fn decode_tone_curve(flat: &[f64]) -> Option<[[f32; CURVE_LUT_SAMPLES]; 4]> {
    if flat.len() < I_TONE_CURVE_START + CURVE_LUT_SAMPLES * 4 {
        return None;
    }
    let mut luts = [[0.0_f32; CURVE_LUT_SAMPLES]; 4];
    let mut any_non_identity = false;
    let denom = (CURVE_LUT_SAMPLES - 1) as f32;
    for ch in 0..4 {
        let base = I_TONE_CURVE_START + ch * CURVE_LUT_SAMPLES;
        for i in 0..CURVE_LUT_SAMPLES {
            let id_v = i as f32 / denom;
            let raw = flat.get(base + i).copied().unwrap_or(id_v as f64);
            let v = if raw.is_finite() { (raw as f32).clamp(0.0, 1.0) } else { id_v };
            if (v - id_v).abs() > 1e-4 {
                any_non_identity = true;
            }
            luts[ch][i] = v;
        }
    }
    if any_non_identity { Some(luts) } else { None }
}

pub fn padding_from_flat(_flat: &[f64], scale: f64) -> u32 {
    engine::padding(&Params::default(), scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_flat_slots_and_constraints_are_valid() {
        let m = manifest();
        assert_eq!(m["api"], 2);
        assert_eq!(m["id"], EFFECT_ID);
        let params = m["params"].as_array().expect("params array");
        assert_eq!(params.len(), 14);

        let mut flat_count = 0usize;
        let mut text_count = 0usize;
        let mut seen_groups = Vec::<String>::new();
        let mut pos = std::collections::HashMap::<String, usize>::new();
        let mut text_order = Vec::<String>::new();
        for p in params {
            let id = p["id"].as_str().unwrap().to_string();
            let grp = p["group"].as_str().expect("every param has group").to_string();
            if seen_groups.last().map(String::as_str) != Some(grp.as_str()) {
                assert!(!seen_groups.contains(&grp), "split group: {grp}");
                seen_groups.push(grp);
            }
            pos.insert(id.clone(), flat_count);
            let ty = p["type"].as_str().unwrap();
            match ty {
                "slider" => {
                    let min = p["min"].as_f64().unwrap();
                    let def = p["default"].as_f64().unwrap();
                    let max = p["max"].as_f64().unwrap();
                    assert!(min <= def && def <= max, "bad slider range in {p}");
                    if let (Some(smin), Some(smax)) = (p.get("sliderMin"), p.get("sliderMax")) {
                        assert!(smin.as_f64().unwrap() <= smax.as_f64().unwrap());
                    }
                    flat_count += 1;
                }
                "color" => flat_count += 4,
                "curve" => {
                    let rgb = p.get("rgb").and_then(|v| v.as_bool()).unwrap_or(false);
                    flat_count += if rgb { CURVE_LUT_SAMPLES * 4 } else { CURVE_LUT_SAMPLES };
                    text_order.push(id);
                    text_count += 1;
                }
                "text" | "hidden" | "customui" => {
                    text_order.push(id);
                    text_count += 1;
                }
                other => panic!("unexpected param type {other}"),
            }
        }
        assert_eq!(flat_count, FLAT_LEN);
        assert_eq!(text_count, 4);
        assert_eq!(
            seen_groups,
            vec!["主调色", "三路色轮", "HSL 色彩均衡", "色调曲线", "3D LUT", "输出"]
        );
        assert_eq!(
            text_order,
            vec!["color_wheels_ui", "hsl_eq_ui", "tone_curve", "lut_path"]
        );
        assert_eq!(params.last().unwrap()["id"], "mix");
        assert_eq!(pos["exposure"], I_EXPOSURE);
        assert_eq!(pos["contrast"], I_CONTRAST);
        assert_eq!(pos["temperature"], I_TEMPERATURE);
        assert_eq!(pos["tint"], I_TINT);
        assert_eq!(pos["saturation"], I_SATURATION);
        assert_eq!(pos["vibrance"], I_VIBRANCE);
        assert_eq!(pos["highlights"], I_HIGHLIGHTS);
        assert_eq!(pos["shadows"], I_SHADOWS);
        assert_eq!(pos["tone_curve"], I_TONE_CURVE_START);
        assert_eq!(pos["lut_strength"], I_LUT_STRENGTH);
        assert_eq!(pos["mix"], I_MIX);
    }

    #[test]
    fn parse_params_reads_split_wheels_and_hsl_states() {
        let w_state = json!({
            "sel": 0,
            "shadow_color": [0.4, 0.5, 0.6],
            "shadow_lift": -15.0,
            "midtone_color": [0.5, 0.55, 0.45],
            "midtone_gamma": 22.0,
            "highlight_color": [0.65, 0.52, 0.4],
            "highlight_gain": 12.0
        })
        .to_string();
        let h_state = json!({
            "hsl": [[25.0, 40.0, -10.0], [0,0,0], [0,0,0], [0,0,0], [0,0,0], [0,0,0], [0,0,0], [-20.0, 15.0, 5.0]]
        })
        .to_string();
        let flat = vec![0.0; FLAT_LEN];
        let p = parse_params(&flat, &[w_state, h_state, String::new(), String::new()], [0.0, 0.0], [1920.0, 1080.0], 1.0);
        assert!((p.shadow_color[0] - 0.4).abs() < 1e-5);
        assert!((p.shadow_lift - (-15.0)).abs() < 1e-5);
        assert!((p.midtone_gamma - 22.0).abs() < 1e-5);
        assert!((p.highlight_gain - 12.0).abs() < 1e-5);
        assert!((p.hsl_bands[0].hue - 25.0).abs() < 1e-5);
        assert!((p.hsl_bands[0].sat - 40.0).abs() < 1e-5);
        assert!((p.hsl_bands[0].lum - (-10.0)).abs() < 1e-5);
        assert!((p.hsl_bands[7].hue - (-20.0)).abs() < 1e-5);
    }
}
