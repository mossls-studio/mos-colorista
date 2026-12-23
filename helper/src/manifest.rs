// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! EffectCraft plug-in API 2 manifest and parameter flattening for `mos.colorista`.

use crate::engine::{self, HslBand, Params, HSL_BAND_COUNT};
use crate::lut;
use crate::wheels_ui;
use serde_json::{json, Value};

pub const EFFECT_ID: &str = "mos.colorista";

// Flat parameter indices (49 f64 slots total; `lut_path` is a `text` param at texts[0] taking 0 flat slots).
pub const I_EXPOSURE: usize = 0;
pub const I_CONTRAST: usize = 1;
pub const I_TEMPERATURE: usize = 2;
pub const I_TINT: usize = 3;
pub const I_SATURATION: usize = 4;
pub const I_VIBRANCE: usize = 5;
pub const I_HIGHLIGHTS: usize = 6;
pub const I_SHADOWS: usize = 7;

pub const I_SHADOW_COLOR_R: usize = 8;
pub const I_SHADOW_COLOR_G: usize = 9;
pub const I_SHADOW_COLOR_B: usize = 10;
#[allow(dead_code)]
pub const I_SHADOW_COLOR_A: usize = 11;
pub const I_SHADOW_LIFT: usize = 12;

pub const I_MIDTONE_COLOR_R: usize = 13;
pub const I_MIDTONE_COLOR_G: usize = 14;
pub const I_MIDTONE_COLOR_B: usize = 15;
#[allow(dead_code)]
pub const I_MIDTONE_COLOR_A: usize = 16;
pub const I_MIDTONE_GAMMA: usize = 17;

pub const I_HIGHLIGHT_COLOR_R: usize = 18;
pub const I_HIGHLIGHT_COLOR_G: usize = 19;
pub const I_HIGHLIGHT_COLOR_B: usize = 20;
#[allow(dead_code)]
pub const I_HIGHLIGHT_COLOR_A: usize = 21;
pub const I_HIGHLIGHT_GAIN: usize = 22;

// 8 HSL bands × 3 sliders (hue, sat, lum) = indices 23..47
pub const I_HSL_BASE: usize = 23;

pub const I_LUT_STRENGTH: usize = 47;
pub const I_MIX: usize = 48;
#[allow(dead_code)]
pub const FLAT_LEN: usize = 49;

pub fn manifest() -> Value {
    json!({
        "api": 2,
        "id": EFFECT_ID,
        "name": "mos_调色台",
        "category": "MOS 调色",
        "version": "1.0.0",
        "author": "MOSSLS",
        "description": "综合调色台：包含曝光/对比度/色温/色调/饱和度/自然饱和度/高光/阴影主调色、线性光三路色轮（阴影 Lift / 中间调 Gamma / 高光 Gain）、8 通道升余弦 HSL 局部调色（红/橙/黄/绿/青/蓝/紫/品红），以及支持四面体插值与自动缓存的 .cube 3D LUT 加载器。",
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

            // 3-Way Color Wheels
            {"id": "shadow_color", "name": "阴影色彩", "group": "三路色轮", "type": "color", "default": [0.5, 0.5, 0.5, 1.0]},
            {"id": "shadow_lift", "name": "阴影提升 (Lift)", "group": "三路色轮", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "midtone_color", "name": "中间调色彩", "group": "三路色轮", "type": "color", "default": [0.5, 0.5, 0.5, 1.0]},
            {"id": "midtone_gamma", "name": "中间调伽马 (Gamma)", "group": "三路色轮", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "highlight_color", "name": "高光色彩", "group": "三路色轮", "type": "color", "default": [0.5, 0.5, 0.5, 1.0]},
            {"id": "highlight_gain", "name": "高光增益 (Gain)", "group": "三路色轮", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "color_wheels_ui", "name": "三路色轮与调色板", "group": "三路色轮", "type": "custom_ui", "height": 220.0, "default": wheels_ui::default_state_json(), "expanded": true},

            // 8-Band HSL EQ
            {"id": "hsl_red_hue", "name": "色相", "group": "HSL EQ/红色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_red_sat", "name": "饱和度", "group": "HSL EQ/红色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_red_lum", "name": "亮度", "group": "HSL EQ/红色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            {"id": "hsl_orange_hue", "name": "色相", "group": "HSL EQ/橙色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_orange_sat", "name": "饱和度", "group": "HSL EQ/橙色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_orange_lum", "name": "亮度", "group": "HSL EQ/橙色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            {"id": "hsl_yellow_hue", "name": "色相", "group": "HSL EQ/黄色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_yellow_sat", "name": "饱和度", "group": "HSL EQ/黄色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_yellow_lum", "name": "亮度", "group": "HSL EQ/黄色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            {"id": "hsl_green_hue", "name": "色相", "group": "HSL EQ/绿色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_green_sat", "name": "饱和度", "group": "HSL EQ/绿色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_green_lum", "name": "亮度", "group": "HSL EQ/绿色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            {"id": "hsl_aqua_hue", "name": "色相", "group": "HSL EQ/青色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_aqua_sat", "name": "饱和度", "group": "HSL EQ/青色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_aqua_lum", "name": "亮度", "group": "HSL EQ/青色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            {"id": "hsl_blue_hue", "name": "色相", "group": "HSL EQ/蓝色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_blue_sat", "name": "饱和度", "group": "HSL EQ/蓝色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_blue_lum", "name": "亮度", "group": "HSL EQ/蓝色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            {"id": "hsl_purple_hue", "name": "色相", "group": "HSL EQ/紫色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_purple_sat", "name": "饱和度", "group": "HSL EQ/紫色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_purple_lum", "name": "亮度", "group": "HSL EQ/紫色", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            {"id": "hsl_magenta_hue", "name": "色相", "group": "HSL EQ/品红", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_magenta_sat", "name": "饱和度", "group": "HSL EQ/品红", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},
            {"id": "hsl_magenta_lum", "name": "亮度", "group": "HSL EQ/品红", "type": "slider", "default": 0.0, "min": -100.0, "max": 100.0, "decimals": 1},

            // .cube 3D LUT (lut_path takes 0 slots in flat; lives in texts[0])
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
    let mut hsl_bands = [HslBand::default(); HSL_BAND_COUNT];
    for (i, band) in hsl_bands.iter_mut().enumerate() {
        let base = I_HSL_BASE + i * 3;
        band.hue = get_f(flat, base, 0.0).clamp(-100.0, 100.0);
        band.sat = get_f(flat, base + 1, 0.0).clamp(-100.0, 100.0);
        band.lum = get_f(flat, base + 2, 0.0).clamp(-100.0, 100.0);
    }

    let lut_strength = (get_f(flat, I_LUT_STRENGTH, 100.0) / 100.0).clamp(0.0, 1.0);
    let lut = if lut_strength > 0.0 {
        texts
            .first()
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
            get_f(flat, I_SHADOW_COLOR_R, 0.5).clamp(0.0, 1.0),
            get_f(flat, I_SHADOW_COLOR_G, 0.5).clamp(0.0, 1.0),
            get_f(flat, I_SHADOW_COLOR_B, 0.5).clamp(0.0, 1.0),
        ],
        shadow_lift: get_f(flat, I_SHADOW_LIFT, 0.0).clamp(-100.0, 100.0),

        midtone_color: [
            get_f(flat, I_MIDTONE_COLOR_R, 0.5).clamp(0.0, 1.0),
            get_f(flat, I_MIDTONE_COLOR_G, 0.5).clamp(0.0, 1.0),
            get_f(flat, I_MIDTONE_COLOR_B, 0.5).clamp(0.0, 1.0),
        ],
        midtone_gamma: get_f(flat, I_MIDTONE_GAMMA, 0.0).clamp(-100.0, 100.0),

        highlight_color: [
            get_f(flat, I_HIGHLIGHT_COLOR_R, 0.5).clamp(0.0, 1.0),
            get_f(flat, I_HIGHLIGHT_COLOR_G, 0.5).clamp(0.0, 1.0),
            get_f(flat, I_HIGHLIGHT_COLOR_B, 0.5).clamp(0.0, 1.0),
        ],
        highlight_gain: get_f(flat, I_HIGHLIGHT_GAIN, 0.0).clamp(-100.0, 100.0),

        hsl_bands,
        lut,
        lut_strength,
        mix: (get_f(flat, I_MIX, 100.0) / 100.0).clamp(0.0, 1.0),
    }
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
        assert_eq!(params.len(), 42);

        let mut flat_count = 0usize;
        let mut text_count = 0usize;
        for p in params {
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
                "text" | "hidden" | "custom_ui" => text_count += 1,
                other => panic!("unexpected param type {other}"),
            }
        }
        assert_eq!(flat_count, FLAT_LEN);
        assert_eq!(text_count, 2);
    }
}
