// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Pure-Rust Adobe/Resolve `.cube` 3D LUT parser, tetrahedral interpolator,
//! and bounded `(path, mtime, len)` cache. Zero external crates.

use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

const MAX_LUT_SIZE: usize = 129;
const MAX_LUT_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 8;

/// Parsed 3D `.cube` lookup table stored in standard `.cube` order
/// (R varies fastest, then G, then B): `index = (b * size + g) * size + r`.
#[derive(Clone, Debug)]
pub struct CubeLut {
    #[allow(dead_code)]
    pub title: String,
    pub size: usize,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    inv_span: [f32; 3],
    data: Vec<[f32; 3]>,
}

impl CubeLut {
    /// Parses standard Adobe / DaVinci Resolve `.cube` 3D LUT text.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut title = String::new();
        let mut size: Option<usize> = None;
        let mut domain_min = [0.0f32; 3];
        let mut domain_max = [1.0f32; 3];
        let mut data: Vec<[f32; 3]> = Vec::new();

        for (line_idx, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim_start_matches('\u{feff}').trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            // Strip inline comments if present (outside quotes for TITLE handled below).
            let mut parts = line.split_whitespace();
            let Some(first) = parts.next() else {
                continue;
            };

            if first.eq_ignore_ascii_case("TITLE") {
                let rest = line[first.len()..].trim();
                title = rest
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(rest)
                    .to_owned();
                continue;
            }
            if first.eq_ignore_ascii_case("LUT_1D_SIZE") {
                return Err("1D .cube LUTs are not supported; expected LUT_3D_SIZE".to_owned());
            }
            if first.eq_ignore_ascii_case("LUT_1D_INPUT_RANGE") {
                return Err("1D .cube LUTs are not supported".to_owned());
            }
            if first.eq_ignore_ascii_case("LUT_3D_SIZE") {
                if size.is_some() {
                    return Err(format!("duplicate LUT_3D_SIZE at line {}", line_idx + 1));
                }
                let n_str = parts
                    .next()
                    .ok_or_else(|| format!("missing LUT_3D_SIZE value at line {}", line_idx + 1))?;
                let n: usize = n_str
                    .parse()
                    .map_err(|_| format!("invalid LUT_3D_SIZE `{n_str}` at line {}", line_idx + 1))?;
                if !(2..=MAX_LUT_SIZE).contains(&n) {
                    return Err(format!(
                        "LUT_3D_SIZE {n} out of supported range 2..={MAX_LUT_SIZE}"
                    ));
                }
                if parts.next().is_some_and(|t| !t.starts_with('#')) {
                    return Err(format!(
                        "unexpected trailing token on LUT_3D_SIZE at line {}",
                        line_idx + 1
                    ));
                }
                size = Some(n);
                let expected = n
                    .checked_mul(n)
                    .and_then(|v| v.checked_mul(n))
                    .ok_or_else(|| "LUT_3D_SIZE overflow".to_owned())?;
                data.reserve(expected);
                continue;
            }
            if first.eq_ignore_ascii_case("DOMAIN_MIN") {
                domain_min = parse_vec3_after_keyword(parts, "DOMAIN_MIN", line_idx + 1)?;
                continue;
            }
            if first.eq_ignore_ascii_case("DOMAIN_MAX") {
                domain_max = parse_vec3_after_keyword(parts, "DOMAIN_MAX", line_idx + 1)?;
                continue;
            }
            if first.eq_ignore_ascii_case("LUT_3D_INPUT_RANGE") {
                // Rare legacy alias for uniform domain min/max.
                let min_s = parts
                    .next()
                    .ok_or_else(|| format!("missing LUT_3D_INPUT_RANGE min at line {}", line_idx + 1))?;
                let max_s = parts
                    .next()
                    .ok_or_else(|| format!("missing LUT_3D_INPUT_RANGE max at line {}", line_idx + 1))?;
                let lo = parse_finite_f32(min_s, line_idx + 1)?;
                let hi = parse_finite_f32(max_s, line_idx + 1)?;
                domain_min = [lo, lo, lo];
                domain_max = [hi, hi, hi];
                continue;
            }

            // Data row: three finite floats (R G B).
            let r = parse_finite_f32(first, line_idx + 1)?;
            let g_s = parts
                .next()
                .ok_or_else(|| format!("missing G component at line {}", line_idx + 1))?;
            let b_s = parts
                .next()
                .ok_or_else(|| format!("missing B component at line {}", line_idx + 1))?;
            let g = parse_finite_f32(g_s, line_idx + 1)?;
            let b = parse_finite_f32(b_s, line_idx + 1)?;
            if parts.next().is_some_and(|t| !t.starts_with('#')) {
                return Err(format!("unexpected extra token at line {}", line_idx + 1));
            }
            data.push([r, g, b]);
        }

        let size = size.ok_or_else(|| "missing LUT_3D_SIZE header".to_owned())?;
        let expected = size * size * size;
        if data.len() != expected {
            return Err(format!(
                "expected {expected} RGB entries for LUT_3D_SIZE {size}, got {}",
                data.len()
            ));
        }

        let mut inv_span = [1.0f32; 3];
        for c in 0..3 {
            let span = domain_max[c] - domain_min[c];
            if !span.is_finite() || span <= 1e-6 {
                return Err(format!(
                    "invalid domain for channel {c}: min={} max={}",
                    domain_min[c], domain_max[c]
                ));
            }
            inv_span[c] = 1.0 / span;
        }

        Ok(Self {
            title,
            size,
            domain_min,
            domain_max,
            inv_span,
            data,
        })
    }

    #[inline]
    fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        self.data[(b * self.size + g) * self.size + r]
    }

    /// Evaluates the 3D LUT using exact Sakamoto tetrahedral interpolation.
    /// Values outside `[domain_min, domain_max]` preserve linear overshoot so
    /// HDR highlights retain headroom and identity LUTs stay exact.
    #[inline]
    pub fn sample_tetrahedral(&self, rgb: [f32; 3]) -> [f32; 3] {
        let clamped = [
            rgb[0].clamp(self.domain_min[0], self.domain_max[0]),
            rgb[1].clamp(self.domain_min[1], self.domain_max[1]),
            rgb[2].clamp(self.domain_min[2], self.domain_max[2]),
        ];
        let excess = [
            rgb[0] - clamped[0],
            rgb[1] - clamped[1],
            rgb[2] - clamped[2],
        ];

        let max_idx = (self.size - 1) as f32;
        let x = ((clamped[0] - self.domain_min[0]) * self.inv_span[0]).clamp(0.0, 1.0) * max_idx;
        let y = ((clamped[1] - self.domain_min[1]) * self.inv_span[1]).clamp(0.0, 1.0) * max_idx;
        let z = ((clamped[2] - self.domain_min[2]) * self.inv_span[2]).clamp(0.0, 1.0) * max_idx;

        let last = self.size - 1;
        let x0 = (x.floor() as usize).min(last);
        let y0 = (y.floor() as usize).min(last);
        let z0 = (z.floor() as usize).min(last);
        let x1 = (x0 + 1).min(last);
        let y1 = (y0 + 1).min(last);
        let z1 = (z0 + 1).min(last);

        let fx = (x - x0 as f32).clamp(0.0, 1.0);
        let fy = (y - y0 as f32).clamp(0.0, 1.0);
        let fz = (z - z0 as f32).clamp(0.0, 1.0);

        let c000 = self.at(x0, y0, z0);
        let c111 = self.at(x1, y1, z1);

        let out = if fx >= fy {
            if fy >= fz {
                let c100 = self.at(x1, y0, z0);
                let c110 = self.at(x1, y1, z0);
                tetra_interp(c000, c100, c110, c111, fx, fy, fz)
            } else if fx >= fz {
                let c100 = self.at(x1, y0, z0);
                let c101 = self.at(x1, y0, z1);
                tetra_interp(c000, c100, c101, c111, fx, fz, fy)
            } else {
                let c001 = self.at(x0, y0, z1);
                let c101 = self.at(x1, y0, z1);
                tetra_interp(c000, c001, c101, c111, fz, fx, fy)
            }
        } else if fz > fy {
            let c001 = self.at(x0, y0, z1);
            let c011 = self.at(x0, y1, z1);
            tetra_interp(c000, c001, c011, c111, fz, fy, fx)
        } else if fz > fx {
            let c010 = self.at(x0, y1, z0);
            let c011 = self.at(x0, y1, z1);
            tetra_interp(c000, c010, c011, c111, fy, fz, fx)
        } else {
            let c010 = self.at(x0, y1, z0);
            let c110 = self.at(x1, y1, z0);
            tetra_interp(c000, c010, c110, c111, fy, fx, fz)
        };

        [out[0] + excess[0], out[1] + excess[1], out[2] + excess[2]]
    }
}

#[inline]
fn tetra_interp(
    c0: [f32; 3],
    c1: [f32; 3],
    c2: [f32; 3],
    c3: [f32; 3],
    w1: f32,
    w2: f32,
    w3: f32,
) -> [f32; 3] {
    [
        c0[0] + w1 * (c1[0] - c0[0]) + w2 * (c2[0] - c1[0]) + w3 * (c3[0] - c2[0]),
        c0[1] + w1 * (c1[1] - c0[1]) + w2 * (c2[1] - c1[1]) + w3 * (c3[1] - c2[1]),
        c0[2] + w1 * (c1[2] - c0[2]) + w2 * (c2[2] - c1[2]) + w3 * (c3[2] - c2[2]),
    ]
}

fn parse_finite_f32(tok: &str, line_no: usize) -> Result<f32, String> {
    let v: f32 = tok
        .parse()
        .map_err(|_| format!("invalid float `{tok}` at line {line_no}"))?;
    if !v.is_finite() {
        return Err(format!("non-finite float `{tok}` at line {line_no}"));
    }
    Ok(v)
}

fn parse_vec3_after_keyword<'a>(
    mut parts: impl Iterator<Item = &'a str>,
    keyword: &str,
    line_no: usize,
) -> Result<[f32; 3], String> {
    let r = parse_finite_f32(
        parts
            .next()
            .ok_or_else(|| format!("missing {keyword} R at line {line_no}"))?,
        line_no,
    )?;
    let g = parse_finite_f32(
        parts
            .next()
            .ok_or_else(|| format!("missing {keyword} G at line {line_no}"))?,
        line_no,
    )?;
    let b = parse_finite_f32(
        parts
            .next()
            .ok_or_else(|| format!("missing {keyword} B at line {line_no}"))?,
        line_no,
    )?;
    if parts.next().is_some_and(|t| !t.starts_with('#')) {
        return Err(format!("unexpected trailing token on {keyword} at line {line_no}"));
    }
    Ok([r, g, b])
}

struct CachedEntry {
    mtime: Option<SystemTime>,
    len: u64,
    last_used: u64,
    lut: Arc<CubeLut>,
}

struct LutCache {
    tick: u64,
    entries: HashMap<String, CachedEntry>,
}

fn cache() -> &'static Mutex<LutCache> {
    static CACHE: OnceLock<Mutex<LutCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(LutCache {
            tick: 0,
            entries: HashMap::new(),
        })
    })
}

/// Cleans surrounding whitespace and matching quotes from a user-provided path.
pub fn normalize_path(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return inner.trim();
    }
    if let Some(inner) = trimmed.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return inner.trim();
    }
    trimmed
}

/// Loads a `.cube` 3D LUT from disk, cached by `(path, mtime, len)`.
/// Returns `None` if the path is empty, missing, unreadable, oversized, or malformed.
pub fn load_cached(raw_path: &str) -> Option<Arc<CubeLut>> {
    let path = normalize_path(raw_path);
    if path.is_empty() {
        return None;
    }

    let meta = match fs::metadata(path) {
        Ok(m) if m.is_file() && m.len() <= MAX_LUT_FILE_BYTES => m,
        _ => {
            if let Ok(mut guard) = cache().lock() {
                guard.entries.remove(path);
            }
            return None;
        }
    };

    let mtime = meta.modified().ok();
    let len = meta.len();

    if let Ok(mut guard) = cache().lock() {
        if let Some(entry) = guard.entries.get_mut(path) {
            if entry.len == len && entry.mtime == mtime {
                let lut = Arc::clone(&entry.lut);
                guard.tick = guard.tick.wrapping_add(1);
                let tick = guard.tick;
                if let Some(e) = guard.entries.get_mut(path) {
                    e.last_used = tick;
                }
                return Some(lut);
            }
        }
    }

    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => {
            if let Ok(mut guard) = cache().lock() {
                guard.entries.remove(path);
            }
            return None;
        }
    };

    let parsed = match CubeLut::parse(&text) {
        Ok(lut) => Arc::new(lut),
        Err(_) => {
            if let Ok(mut guard) = cache().lock() {
                guard.entries.remove(path);
            }
            return None;
        }
    };

    if let Ok(mut guard) = cache().lock() {
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        if guard.entries.len() >= MAX_CACHE_ENTRIES && !guard.entries.contains_key(path) {
            if let Some(oldest_key) = guard
                .entries
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| k.clone())
            {
                guard.entries.remove(&oldest_key);
            }
        }
        guard.entries.insert(
            path.to_owned(),
            CachedEntry {
                mtime,
                len,
                last_used: tick,
                lut: Arc::clone(&parsed),
            },
        );
    }

    Some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity_cube(size: usize, dmin: [f32; 3], dmax: [f32; 3]) -> String {
        let mut s = format!(
            "\u{feff}# Identity test\nTITLE \"Test Identity\"\nDOMAIN_MIN {} {} {}\nDOMAIN_MAX {} {} {}\nLUT_3D_SIZE {}\n\n",
            dmin[0], dmin[1], dmin[2], dmax[0], dmax[1], dmax[2], size
        );
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    let denom = (size - 1) as f32;
                    let vr = dmin[0] + (dmax[0] - dmin[0]) * (r as f32 / denom);
                    let vg = dmin[1] + (dmax[1] - dmin[1]) * (g as f32 / denom);
                    let vb = dmin[2] + (dmax[2] - dmin[2]) * (b as f32 / denom);
                    s.push_str(&format!("{vr:.6} {vg:.6} {vb:.6}\n"));
                }
            }
        }
        s
    }

    fn swap_rb_cube(size: usize) -> String {
        let mut s = format!("TITLE R-B Swap\nLUT_3D_SIZE {size}\n");
        let denom = (size - 1) as f32;
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    s.push_str(&format!(
                        "{:.6} {:.6} {:.6}\n",
                        b as f32 / denom,
                        g as f32 / denom,
                        r as f32 / denom
                    ));
                }
            }
        }
        s
    }

    #[test]
    fn identity_lut_and_hdr_passthrough() {
        let lut = CubeLut::parse(&identity_cube(5, [0.0; 3], [1.0; 3])).unwrap();
        assert_eq!(lut.title, "Test Identity");
        for rgb in [
            [0.0, 0.0, 0.0],
            [0.13, 0.47, 0.89],
            [0.5, 0.5, 0.5],
            [1.0, 1.0, 1.0],
            [2.7, 0.4, -0.15],
        ] {
            let out = lut.sample_tetrahedral(rgb);
            for c in 0..3 {
                assert!(
                    (out[c] - rgb[c]).abs() < 1e-5,
                    "rgb={rgb:?} out={out:?} ch={c}"
                );
            }
        }
    }

    #[test]
    fn swap_rb_and_custom_domain() {
        let swap = CubeLut::parse(&swap_rb_cube(3)).unwrap();
        let out = swap.sample_tetrahedral([0.85, 0.25, 0.15]);
        assert!((out[0] - 0.15).abs() < 1e-5);
        assert!((out[1] - 0.25).abs() < 1e-5);
        assert!((out[2] - 0.85).abs() < 1e-5);

        let custom = CubeLut::parse(&identity_cube(3, [-0.5, 0.0, 0.2], [1.5, 2.0, 1.2])).unwrap();
        let sample = [0.3, 1.1, 0.7];
        let out_c = custom.sample_tetrahedral(sample);
        for c in 0..3 {
            assert!((out_c[c] - sample[c]).abs() < 1e-5);
        }
    }

    #[test]
    fn rejects_malformed_cube_files() {
        assert!(CubeLut::parse("LUT_1D_SIZE 32\n").is_err());
        assert!(CubeLut::parse("LUT_3D_SIZE 1\n0 0 0\n").is_err());
        assert!(CubeLut::parse("LUT_3D_SIZE 2\n0 0 0\n").is_err());
        assert!(CubeLut::parse("DOMAIN_MIN 1 0 0\nDOMAIN_MAX 0 1 1\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").is_err());
        assert!(CubeLut::parse("LUT_3D_SIZE 2\n0 0 NaN\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").is_err());
    }

    #[test]
    fn cache_reuses_and_invalidates() {
        let dir = std::env::temp_dir().join(format!("mos_colorista_lut_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("test.cube");
        let path_str = path.to_string_lossy().into_owned();

        fs::write(&path, identity_cube(2, [0.0; 3], [1.0; 3])).unwrap();
        let a = load_cached(&path_str).expect("load identity");
        let b = load_cached(&format!("\"{path_str}\"")).expect("cache hit");
        assert!(Arc::ptr_eq(&a, &b));

        // Rewrite with different content length to guarantee immediate cache invalidation.
        fs::write(&path, swap_rb_cube(3)).unwrap();
        let c = load_cached(&path_str).expect("reload swap");
        assert!(!Arc::ptr_eq(&a, &c));
        assert_eq!(c.size, 3);

        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
        assert!(load_cached(&path_str).is_none());
    }
}
