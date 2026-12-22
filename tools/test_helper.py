#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 MOSSLS
"""Verification suite for mos_调色台 / mos_colorista (mos.colorista) v1.0.0.

Covers:
  1. Protocol v1 hello + describe in MOS_LANG=zh and MOS_LANG=en
  2. Manifest API 2 schema validation (groups, names, ranges, flat/text counts)
  3. ping + padding (0)
  4. Pixel rendering tests: identity, mix=0, primary, 3-way wheels, 8-band HSL EQ,
     .cube 3D LUT (tetrahedral R<->B swap, strength 0/50/100, missing/malformed fallback),
     premultiplied alpha & NaN/Inf sanitization, 1080p throughput check
  5. Visual PNG samples written to tests/out/
  6. Real EffectCraft CLI end-to-end render verification (including text param lut_path)

Usage:
  python3 tools/test_helper.py [path/to/effectcraft-helper-mos-colorista]
"""

import array
import colorsys
import json
import math
import os
import queue
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

PROTO = 1
EFFECT = "mos.colorista"
EXPECTED_PARAM_COUNT = 41
EXPECTED_FLAT_LEN = 49
EXPECTED_TEXT_COUNT = 1

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(HERE, "tests", "out")
EC_CLI = "/run/media/koggua/43B58C294509EAD9/ruanjian/EffectCraft/effectcraft-cli"

# Flat indices matching helper/src/manifest.rs
I_EXPOSURE = 0
I_CONTRAST = 1
I_TEMPERATURE = 2
I_TINT = 3
I_SATURATION = 4
I_VIBRANCE = 5
I_HIGHLIGHTS = 6
I_SHADOWS = 7

I_SHADOW_COLOR = 8
I_SHADOW_LIFT = 12
I_MIDTONE_COLOR = 13
I_MIDTONE_GAMMA = 17
I_HIGHLIGHT_COLOR = 18
I_HIGHLIGHT_GAIN = 22

I_HSL_BASE = 23
BANDS = ["red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta"]

I_LUT_STRENGTH = 47
I_MIX = 48


class Helper:
    def __init__(self, exe, env_extra=None):
        env = dict(os.environ)
        env.pop("MOS_LANG", None)
        env.pop("MOS_NAMES_LANG", None)
        env.pop("MOS_PARAMS_LANG", None)
        if env_extra:
            env.update(env_extra)
        self.proc = subprocess.Popen(
            [exe, "--effectcraft-helper"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            env=env,
        )
        self.q = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for raw in self.proc.stdout:
            line = raw.decode("utf-8", "replace").strip()
            if not line:
                continue
            if line.startswith("@ec-helper "):
                line = line[len("@ec-helper "):]
            try:
                self.q.put(json.loads(line))
            except ValueError:
                self.q.put({"op": "@@raw", "line": line})

    def send(self, obj):
        self.proc.stdin.write((json.dumps(obj) + "\n").encode("utf-8"))
        self.proc.stdin.flush()

    def recv(self, timeout=15.0):
        return self.q.get(timeout=timeout)

    def close(self):
        try:
            self.send({"op": "shutdown"})
        except OSError:
            pass
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()


def make_flat(**overrides):
    p = [0.0] * EXPECTED_FLAT_LEN
    # Neutral wheel colors [0.5, 0.5, 0.5, 1.0]
    for base in (I_SHADOW_COLOR, I_MIDTONE_COLOR, I_HIGHLIGHT_COLOR):
        p[base : base + 4] = [0.5, 0.5, 0.5, 1.0]
    p[I_LUT_STRENGTH] = 100.0
    p[I_MIX] = 100.0

    scalar_map = {
        "exposure": I_EXPOSURE,
        "contrast": I_CONTRAST,
        "temperature": I_TEMPERATURE,
        "tint": I_TINT,
        "saturation": I_SATURATION,
        "vibrance": I_VIBRANCE,
        "highlights": I_HIGHLIGHTS,
        "shadows": I_SHADOWS,
        "shadow_lift": I_SHADOW_LIFT,
        "midtone_gamma": I_MIDTONE_GAMMA,
        "highlight_gain": I_HIGHLIGHT_GAIN,
        "lut_strength": I_LUT_STRENGTH,
        "mix": I_MIX,
    }
    color_map = {
        "shadow_color": I_SHADOW_COLOR,
        "midtone_color": I_MIDTONE_COLOR,
        "highlight_color": I_HIGHLIGHT_COLOR,
    }
    for k, v in overrides.items():
        if k in scalar_map:
            p[scalar_map[k]] = float(v)
        elif k in color_map:
            b = color_map[k]
            rgba = list(v) + ([1.0] if len(v) == 3 else [])
            p[b : b + 4] = [float(x) for x in rgba[:4]]
        elif k.startswith("hsl_"):
            _, band, ch = k.split("_", 2)
            bi = BANDS.index(band)
            ci = {"hue": 0, "sat": 1, "lum": 2}[ch]
            p[I_HSL_BASE + bi * 3 + ci] = float(v)
        else:
            raise KeyError(f"unknown override: {k}")
    return p


def write_frame(fh, offset, floats):
    arr = array.array("f", floats)
    if sys.byteorder != "little":
        arr.byteswap()
    fh.seek(offset)
    fh.write(arr.tobytes())
    fh.flush()


def read_frame(fh, offset, n_floats):
    fh.seek(offset)
    raw = fh.read(n_floats * 4)
    arr = array.array("f")
    arr.frombytes(raw)
    if sys.byteorder != "little":
        arr.byteswap()
    return arr


def save_png(path, w, h, premul_rgba, bg=(0.08, 0.09, 0.11)):
    rows = bytearray()
    for y in range(h):
        rows.append(0)
        row_off = y * w * 4
        for x in range(w):
            o = row_off + x * 4
            r = premul_rgba[o]
            g = premul_rgba[o + 1]
            b = premul_rgba[o + 2]
            a = max(0.0, min(1.0, premul_rgba[o + 3]))
            inv = 1.0 - a
            cr = max(0.0, min(1.0, r + bg[0] * inv))
            cg = max(0.0, min(1.0, g + bg[1] * inv))
            cb = max(0.0, min(1.0, b + bg[2] * inv))
            rows.append(int(round(cr * 255)))
            rows.append(int(round(cg * 255)))
            rows.append(int(round(cb * 255)))
            rows.append(255)

    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(rows), 6))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as f:
        f.write(png)


def read_png_rgb_samples(path):
    """Minimal pure-stdlib PNG reader for 8-bit RGB/RGBA non-interlaced PNGs."""
    with open(path, "rb") as f:
        data = f.read()
    assert data.startswith(b"\x89PNG\r\n\x1a\n"), f"{path} is not a PNG"
    pos = 8
    w = h = color_type = bit_depth = 0
    idat = bytearray()
    while pos < len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        tag = data[pos + 4 : pos + 8]
        chunk = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if tag == b"IHDR":
            w, h, bit_depth, color_type, comp, filt, inter = struct.unpack(">IIBBBBB", chunk)
            assert bit_depth == 8 and comp == 0 and filt == 0 and inter == 0
        elif tag == b"IDAT":
            idat.extend(chunk)
        elif tag == b"IEND":
            break
    bpp = 4 if color_type == 6 else 3
    raw = zlib.decompress(bytes(idat))
    stride = w * bpp
    recon = bytearray(h * stride)
    for y in range(h):
        ftype = raw[y * (stride + 1)]
        row_in = raw[y * (stride + 1) + 1 : (y + 1) * (stride + 1)]
        row_out = y * stride
        prev_out = (y - 1) * stride
        for x in range(stride):
            a = recon[row_out + x - bpp] if x >= bpp else 0
            b = recon[prev_out + x] if y > 0 else 0
            c = recon[prev_out + x - bpp] if (y > 0 and x >= bpp) else 0
            v = row_in[x]
            if ftype == 0:
                recon[row_out + x] = v
            elif ftype == 1:
                recon[row_out + x] = (v + a) & 0xFF
            elif ftype == 2:
                recon[row_out + x] = (v + b) & 0xFF
            elif ftype == 3:
                recon[row_out + x] = (v + ((a + b) >> 1)) & 0xFF
            elif ftype == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                recon[row_out + x] = (v + pr) & 0xFF
    cy, cx = h // 2, w // 2
    o = cy * stride + cx * bpp
    return w, h, (recon[o], recon[o + 1], recon[o + 2])


def make_test_chart(w, h):
    """Generates a deterministic grading test chart:
    - Top band: smooth luminance ramp (0..1)
    - Middle band: 8 hue patches (saturated + muted) + neutral gray patches
    - Bottom band: synthetic sunset gradient + semi-transparent circle on right
    """
    buf = [0.0] * (w * h * 4)
    band1 = h // 3
    band2 = (2 * h) // 3
    hue_centers = [0, 30, 60, 120, 180, 240, 280, 320]
    for y in range(h):
        for x in range(w):
            u = x / max(1, w - 1)
            v = y / max(1, h - 1)
            a = 1.0
            if y < band1:
                # Luminance ramp + subtle warm/cool vertical shift
                t = u
                if y < band1 // 2:
                    r = g = b = t
                else:
                    r = max(0.0, min(1.0, t + 0.08 * (1.0 - t)))
                    g = t
                    b = max(0.0, min(1.0, t + 0.12 * t))
            elif y < band2:
                idx = min(7, int(u * 8))
                sat = 0.85 if y < (band1 + band2) // 2 else 0.35
                lum = 0.50
                r, g, b = colorsys.hls_to_rgb(hue_centers[idx] / 360.0, lum, sat)
            else:
                # Filmic gradient + soft alpha vignette on far right
                r = 0.12 + 0.78 * (1.0 - (v - 0.66) * 1.6) * (0.4 + 0.6 * u)
                g = 0.18 + 0.52 * (1.0 - abs(u - 0.45)) * (1.0 - (v - 0.66))
                b = 0.25 + 0.65 * (1.0 - u)
                dx = (u - 0.88) * 1.77
                dy = v - 0.83
                dist = math.sqrt(dx * dx + dy * dy)
                if dist < 0.14:
                    a = max(0.0, min(1.0, 1.0 - dist / 0.14))
                    r, g, b = 0.95, 0.55, 0.20
                r = max(0.0, min(1.0, r))
                g = max(0.0, min(1.0, g))
                b = max(0.0, min(1.0, b))
            o = (y * w + x) * 4
            buf[o] = r * a
            buf[o + 1] = g * a
            buf[o + 2] = b * a
            buf[o + 3] = a
    return buf


def write_swap_rb_cube(path, size=9):
    with open(path, "w", encoding="utf-8") as f:
        f.write('TITLE "R-B Swap Test"\n')
        f.write(f"LUT_3D_SIZE {size}\n")
        d = float(size - 1)
        for b in range(size):
            for g in range(size):
                for r in range(size):
                    f.write(f"{b/d:.6f} {g/d:.6f} {r/d:.6f}\n")


def write_teal_orange_cube(path, size=17):
    with open(path, "w", encoding="utf-8") as f:
        f.write('TITLE "Teal Orange Look"\n')
        f.write(f"LUT_3D_SIZE {size}\n")
        d = float(size - 1)
        for bi in range(size):
            for gi in range(size):
                for ri in range(size):
                    r, g, b = ri / d, gi / d, bi / d
                    y = 0.2126 * r + 0.7152 * g + 0.0722 * b
                    sh = (1.0 - y) ** 2
                    hi = y ** 2
                    # Shadows push teal, highlights push warm orange + mild S-curve
                    rr = r - 0.12 * sh + 0.14 * hi
                    gg = g + 0.02 * sh + 0.03 * hi
                    bb = b + 0.16 * sh - 0.16 * hi
                    def sc(x):
                        x = max(0.0, min(1.0, x))
                        return x * x * (3.0 - 2.0 * x)
                    rr = 0.7 * rr + 0.3 * sc(rr)
                    gg = 0.7 * gg + 0.3 * sc(gg)
                    bb = 0.7 * bb + 0.3 * sc(bb)
                    f.write(f"{rr:.6f} {gg:.6f} {bb:.6f}\n")


def validate_manifest(m, lang):
    assert m["api"] == 2, f"expected api 2, got {m['api']}"
    assert m["id"] == EFFECT, f"expected {EFFECT}, got {m['id']}"
    if lang == "zh":
        assert m["category"] == "MOS 调色", m["category"]
        assert m["name"] == "mos_调色台", m["name"]
    else:
        assert m["category"] == "MOS Color", m["category"]
        assert m["name"] == "mos_colorista", m["name"]

    params = m["params"]
    assert len(params) == EXPECTED_PARAM_COUNT, len(params)
    flat_slots = 0
    text_slots = 0
    seen_ids = set()
    for p in params:
        pid = p["id"]
        assert pid not in seen_ids, f"duplicate param id {pid}"
        seen_ids.add(pid)
        assert p.get("name"), f"empty name for {pid}"
        assert p.get("group"), f"empty group for {pid}"
        ty = p["type"]
        if ty == "slider":
            assert p["min"] <= p["default"] <= p["max"], p
            if "sliderMin" in p and "sliderMax" in p:
                assert p["sliderMin"] <= p["sliderMax"], p
            flat_slots += 1
        elif ty == "color":
            assert len(p["default"]) == 4, p
            flat_slots += 4
        elif ty == "popup":
            assert isinstance(p["default"], int) and 0 <= p["default"] < len(p["options"]), p
            flat_slots += 1
        elif ty in ("text", "hidden"):
            text_slots += 1
        else:
            raise AssertionError(f"unexpected type {ty} on {pid}")
    assert flat_slots == EXPECTED_FLAT_LEN, f"flat_slots={flat_slots}"
    assert text_slots == EXPECTED_TEXT_COUNT, f"text_slots={text_slots}"
    return [p["id"] for p in params]


def check_i18n(exe, frames_path):
    manifests = {}
    for lang in ("zh", "en"):
        h = Helper(exe, {"MOS_LANG": lang})
        h.send({"op": "hello", "version": PROTO, "frames": frames_path})
        hello = h.recv()
        assert hello["op"] == "hello" and hello["version"] == PROTO
        assert hello["name"] == ("mos_调色台" if lang == "zh" else "mos_colorista")
        assert hello["loads"] == []

        h.send({"op": "describe"})
        desc = h.recv()
        assert desc["op"] == "effects" and not desc["errors"]
        assert len(desc["effects"]) == 1
        entry = desc["effects"][0]
        assert entry["padding"] is False, "mos.colorista should declare padding=false"
        m = entry["manifest"]
        validate_manifest(m, lang)
        manifests[lang] = m

        h.send({"op": "ping"})
        assert h.recv()["op"] == "pong"

        h.send({
            "op": "padding", "effect": EFFECT, "instance": 1, "time": 0.0,
            "scale": 1.0, "layer_size": [640, 360], "flat": make_flat(), "texts": [""]
        })
        pad = h.recv()
        assert pad["op"] == "padding" and pad["pixels"] == 0

        h.close()

    # Cross-check zh vs en alignment
    zh_p, en_p = manifests["zh"]["params"], manifests["en"]["params"]
    assert [p["id"] for p in zh_p] == [p["id"] for p in en_p]
    assert [p["type"] for p in zh_p] == [p["type"] for p in en_p]
    for zp, ep in zip(zh_p, en_p):
        assert zp["name"] != ep["name"], f"untranslated param {zp['id']}: {zp['name']}"
    print("[PASS] hello/describe/ping/padding i18n (zh & en) validated (41 params, 49 flat, 1 text)")


def render_case(h, fh, w, h_px, src_floats, flat, texts=None):
    write_frame(fh, 0, src_floats)
    h.send({
        "op": "render",
        "effect": EFFECT,
        "instance": 1,
        "time": 0.0,
        "frame": {"offset": 0, "width": w, "height": h_px, "origin": [0.0, 0.0], "scale": 1.0},
        "layer_size": [float(w), float(h_px)],
        "flat": flat,
        "texts": [""] if texts is None else texts,
        "frame_rate": 30.0,
        "frame_range": [0.0, 5.0],
    })
    resp = h.recv(timeout=30.0)
    assert resp["op"] == "done", f"render failed: {resp}"
    return read_frame(fh, 0, w * h_px * 4)


def assert_all_finite(buf, label):
    for v in buf:
        if not math.isfinite(v):
            raise AssertionError(f"non-finite value in {label}: {v}")


def run_ec_cli_e2e(exe, swap_cube_path):
    assert os.path.isfile(EC_CLI), f"effectcraft-cli not found at {EC_CLI}"
    out_base = os.path.join(OUT_DIR, "07_ec_cli_baseline.png")
    out_graded = os.path.join(OUT_DIR, "07_ec_cli_e2e.png")
    out_base_frame = os.path.join(OUT_DIR, "07_ec_cli_baseline_00000.png")
    out_graded_frame = os.path.join(OUT_DIR, "07_ec_cli_e2e_00000.png")
    for fname in os.listdir(OUT_DIR):
        if fname.startswith(("07_ec_cli_baseline", "07_ec_cli_e2e")) and fname.endswith(".png"):
            os.remove(os.path.join(OUT_DIR, fname))

    env = dict(os.environ)
    env["EFFECTCRAFT_HELPERS"] = "1"
    env["EFFECTCRAFT_HELPER_PATH"] = exe
    env["MOS_LANG"] = "en"

    # Baseline ungraded solid (#d04828 -> strong red, low blue), 1 frame @ 25 fps
    cmds_base = [
        {"command": "comp.new", "params": {"name": "ColoristaTest", "width": 320, "height": 180, "frameRate": 25, "duration": 0.04}},
        {"command": "layer.newSolid", "params": {"name": "Target", "color": "#d04828"}},
        {"command": "renderQueue.add", "params": {"comp": "ColoristaTest"}},
        {"command": "renderQueue.setOutputModule", "params": {"index": 1, "format": "png", "channels": "rgba"}},
        {"command": "renderQueue.setOutput", "params": {"index": 1, "path": out_base}},
        {"command": "renderQueue.render", "params": {"wait": True}},
    ]
    r0 = subprocess.run(
        [EC_CLI, "run", "--commands", "-"],
        input=json.dumps(cmds_base),
        text=True,
        capture_output=True,
        env=env,
        timeout=60,
    )
    assert r0.returncode == 0, f"CLI baseline failed:\nSTDOUT:{r0.stdout}\nSTDERR:{r0.stderr}"

    # Graded solid with mos.colorista + R<->B .cube LUT via text param lut_path
    cmds_graded = [
        {"command": "comp.new", "params": {"name": "ColoristaTest", "width": 320, "height": 180, "frameRate": 25, "duration": 0.04}},
        {"command": "layer.newSolid", "params": {"name": "Target", "color": "#d04828"}},
        {"command": "effect.apply", "params": {"effect": EFFECT}},
        {"command": "prop.set", "params": {"path": "effects/#1/3DLUT/lut_path", "value": swap_cube_path}},
        {"command": "prop.set", "params": {"path": "effects/#1/3DLUT/lut_strength", "value": 100.0}},
        {"command": "renderQueue.add", "params": {"comp": "ColoristaTest"}},
        {"command": "renderQueue.setOutputModule", "params": {"index": 1, "format": "png", "channels": "rgba"}},
        {"command": "renderQueue.setOutput", "params": {"index": 1, "path": out_graded}},
        {"command": "renderQueue.render", "params": {"wait": True}},
    ]
    r1 = subprocess.run(
        [EC_CLI, "run", "--commands", "-"],
        input=json.dumps(cmds_graded),
        text=True,
        capture_output=True,
        env=env,
        timeout=60,
    )
    if r1.returncode != 0:
        raise AssertionError(
            f"CLI graded failed rc={r1.returncode}\nSTDOUT:{r1.stdout}\nSTDERR:{r1.stderr}"
        )

    base_png = out_base_frame if os.path.isfile(out_base_frame) else out_base
    graded_png = out_graded_frame if os.path.isfile(out_graded_frame) else out_graded
    assert os.path.isfile(base_png) and os.path.getsize(base_png) > 100, f"missing baseline PNG: {base_png}"
    assert os.path.isfile(graded_png) and os.path.getsize(graded_png) > 100, f"missing graded PNG: {graded_png}"
    wb, hb, rgb_base = read_png_rgb_samples(base_png)
    wg, hg, rgb_graded = read_png_rgb_samples(graded_png)
    assert (wb, hb) == (320, 180) and (wg, hg) == (320, 180)
    # R<->B swap must turn reddish (#d04828) into bluish!
    assert rgb_base[0] > rgb_base[2] + 100, f"unexpected baseline color: {rgb_base}"
    assert rgb_graded[2] > rgb_graded[0] + 100, f"LUT did not swap R<->B via CLI: base={rgb_base} graded={rgb_graded}"
    print(f"[PASS] effectcraft-cli E2E render + lut_path text param verified: {rgb_base} -> {rgb_graded} ({os.path.getsize(graded_png)} bytes, {os.path.basename(graded_png)})")


def main():
    exe = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "dist", "effectcraft-helper-mos-colorista")
    assert os.path.isfile(exe), f"helper binary not found: {exe}"
    os.makedirs(OUT_DIR, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="mos_colorista_test_") as td:
        frames_path = os.path.join(td, "frames.raw")
        swap_cube = os.path.join(td, "swap_rb.cube")
        creative_cube = os.path.join(td, "teal_orange.cube")
        bad_cube = os.path.join(td, "bad.cube")
        write_swap_rb_cube(swap_cube, size=9)
        write_teal_orange_cube(creative_cube, size=17)
        with open(bad_cube, "w", encoding="utf-8") as f:
            f.write("LUT_3D_SIZE 4\n0 0 0\n")

        # Pre-size frame exchange file for up to 1920x1080 RGBA f32
        with open(frames_path, "wb") as f:
            f.truncate(1920 * 1080 * 4 * 4)

        check_i18n(exe, frames_path)

        w, h_px = 640, 360
        chart = make_test_chart(w, h_px)
        save_png(os.path.join(OUT_DIR, "01_source.png"), w, h_px, chart)

        helper = Helper(exe, {"MOS_LANG": "en"})
        try:
            helper.send({"op": "hello", "version": PROTO, "frames": frames_path})
            assert helper.recv()["op"] == "hello"

            with open(frames_path, "r+b") as fh:
                # 1. Default identity (bit-exact)
                out_def = render_case(helper, fh, w, h_px, chart, make_flat())
                assert list(out_def) == list(array.array("f", chart)), "default params must be bit-exact identity"

                # 2. mix=0 identity even with extreme params + LUT
                out_mix0 = render_case(
                    helper, fh, w, h_px, chart,
                    make_flat(exposure=3.0, contrast=80.0, temperature=90.0, mix=0.0),
                    texts=[swap_cube],
                )
                assert list(out_mix0) == list(array.array("f", chart)), "mix=0 must be bit-exact identity"
                print("[PASS] default & mix=0 bit-exact identity")

                # 3. Primary grade
                out_primary = render_case(
                    helper, fh, w, h_px, chart,
                    make_flat(exposure=0.45, contrast=35.0, temperature=40.0, tint=-15.0,
                              saturation=20.0, vibrance=30.0, highlights=-45.0, shadows=45.0),
                )
                assert_all_finite(out_primary, "primary")
                save_png(os.path.join(OUT_DIR, "02_primary_grade.png"), w, h_px, out_primary)
                # Warm exposure check on mid-gray patch (y=band1*0.25, x=0.5)
                mo = ((h_px // 12) * w + w // 2) * 4
                assert out_primary[mo] > out_primary[mo + 2] + 0.05, "primary warm cast missing"
                assert out_primary[mo] > chart[mo], "primary exposure lift missing"
                print("[PASS] primary grade")

                # 4. 3-Way Color Wheels
                out_wheels = render_case(
                    helper, fh, w, h_px, chart,
                    make_flat(
                        shadow_color=[0.12, 0.48, 0.92, 1.0], shadow_lift=18.0,
                        midtone_color=[0.85, 0.72, 0.55, 1.0], midtone_gamma=10.0,
                        highlight_color=[1.0, 0.80, 0.48, 1.0], highlight_gain=25.0,
                    ),
                )
                assert_all_finite(out_wheels, "wheels")
                save_png(os.path.join(OUT_DIR, "03_color_wheels.png"), w, h_px, out_wheels)
                sh_o = ((h_px // 12) * w + int(w * 0.12)) * 4
                hi_o = ((h_px // 12) * w + int(w * 0.92)) * 4
                assert out_wheels[sh_o + 2] > out_wheels[sh_o], "shadow wheel should tint blue"
                assert out_wheels[hi_o] > out_wheels[hi_o + 2], "highlight wheel should tint warm"
                print("[PASS] 3-way color wheels")

                # 5. 8-Band HSL EQ
                out_hsl = render_case(
                    helper, fh, w, h_px, chart,
                    make_flat(hsl_red_sat=-100.0, hsl_green_hue=75.0, hsl_blue_lum=-60.0),
                )
                assert_all_finite(out_hsl, "hsl_eq")
                save_png(os.path.join(OUT_DIR, "04_hsl_eq.png"), w, h_px, out_hsl)
                red_o = (int(h_px * 0.42) * w + int(w * 0.06)) * 4
                blue_o = (int(h_px * 0.42) * w + int(w * 0.69)) * 4
                assert abs(out_hsl[red_o] - out_hsl[red_o + 1]) < 0.02, f"red not desaturated: {out_hsl[red_o:red_o+3]}"
                assert out_hsl[blue_o + 2] < chart[blue_o + 2] - 0.15, "blue luminance not darkened"
                print("[PASS] 8-band HSL EQ")

                # 6. .cube 3D LUT loader (swap, strength 50, strength 0, missing, malformed)
                out_swap = render_case(helper, fh, w, h_px, chart, make_flat(lut_strength=100.0), texts=[swap_cube])
                assert_all_finite(out_swap, "lut_swap")
                save_png(os.path.join(OUT_DIR, "05_cube_lut_swap.png"), w, h_px, out_swap)
                max_err = 0.0
                for i in range(0, w * h_px * 4, 4):
                    max_err = max(max_err, abs(out_swap[i] - chart[i + 2]), abs(out_swap[i + 1] - chart[i + 1]), abs(out_swap[i + 2] - chart[i]))
                    assert abs(out_swap[i + 3] - chart[i + 3]) < 1e-6
                assert max_err < 1e-4, f"R<->B LUT max error too high: {max_err}"

                out_swap50 = render_case(helper, fh, w, h_px, chart, make_flat(lut_strength=50.0), texts=[swap_cube])
                mid_err = abs(out_swap50[red_o] - 0.5 * (chart[red_o] + chart[red_o + 2]))
                assert mid_err < 1e-4, f"LUT strength 50% mismatch: {mid_err}"

                out_swap0 = render_case(helper, fh, w, h_px, chart, make_flat(lut_strength=0.0), texts=[swap_cube])
                assert list(out_swap0) == list(array.array("f", chart)), "LUT strength=0 must bypass"

                out_missing = render_case(helper, fh, w, h_px, chart, make_flat(lut_strength=100.0), texts=[os.path.join(td, "nope.cube")])
                assert list(out_missing) == list(array.array("f", chart)), "missing LUT must gracefully bypass"

                out_bad = render_case(helper, fh, w, h_px, chart, make_flat(lut_strength=100.0), texts=[bad_cube])
                assert list(out_bad) == list(array.array("f", chart)), "malformed LUT must gracefully bypass"

                out_creative = render_case(helper, fh, w, h_px, chart, make_flat(lut_strength=100.0), texts=[creative_cube])
                assert_all_finite(out_creative, "lut_creative")
                save_png(os.path.join(OUT_DIR, "06_cube_lut_creative.png"), w, h_px, out_creative)
                print(f"[PASS] .cube 3D LUT tetrahedral loader (R<->B max_err={max_err:.2e}, strength 0/50/100, fallback OK)")

                # 7. NaN/Inf sanitization + alpha=0 preservation
                bad_px = [float("nan"), float("inf"), float("-inf"), 1.0, 0.5, 0.3, 0.1, 0.0]
                out_san = render_case(helper, fh, 2, 1, bad_px, make_flat(exposure=0.5))
                assert_all_finite(out_san, "nan_sanitization")
                assert list(out_san[4:8]) == [0.0, 0.0, 0.0, 0.0]
                print("[PASS] NaN/Inf sanitization & transparent pixel safety")

                # 8. 1080p throughput sanity check (all stages active)
                fw, fh_px = 1920, 1080
                hd = [0.45, 0.35, 0.25, 1.0] * (fw * fh_px)
                write_frame(fh, 0, hd)
                full_flat = make_flat(
                    exposure=0.25, contrast=20.0, temperature=15.0, saturation=15.0, vibrance=20.0,
                    highlights=-20.0, shadows=20.0,
                    shadow_color=[0.4, 0.5, 0.6, 1.0], midtone_gamma=10.0, highlight_gain=10.0,
                    hsl_red_hue=15.0, hsl_orange_sat=15.0, hsl_blue_lum=-10.0,
                    lut_strength=85.0, mix=100.0,
                )
                t0 = time.perf_counter()
                helper.send({
                    "op": "render", "effect": EFFECT, "instance": 2, "time": 0.0,
                    "frame": {"offset": 0, "width": fw, "height": fh_px, "origin": [0.0, 0.0], "scale": 1.0},
                    "layer_size": [float(fw), float(fh_px)],
                    "flat": full_flat, "texts": [creative_cube],
                })
                assert helper.recv(timeout=30.0)["op"] == "done"
                ms = (time.perf_counter() - t0) * 1000.0
                print(f"[PASS] 1080p full-pipeline (Primary + 3-Way + HSL + 17^3 LUT) rendered in {ms:.1f} ms")
        finally:
            helper.close()

        # 9. Real EffectCraft CLI end-to-end test
        run_ec_cli_e2e(exe, swap_cube)

    print("ALL CHECKS PASSED")


if __name__ == "__main__":
    main()
