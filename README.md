# mos_调色台 / mos_colorista

EffectCraft 外部效果辅助程序（`mos.colorista`，分类 `MOS 调色 / MOS Color`）。

- 对应 AE 原插件：Colorista V (`RG MB COLORISTA IV`)
- 状态：**v1.0.0 已实现**（单输入 Helper，无回调，`padding: false`）
- 协议 / 清单：Helper Protocol v1（`@ec-helper` JSONL），EffectCraft Plug-in API 2

## 已实现功能

共 **41 个参数**（49 个 `flat` `f64` 槽位 + 1 个 `text` 槽位 `lut_path`）：

1. **主调色（Primary，线性光）**
   - `exposure` 曝光 (EV, -8..8, 滑杆 -4..4)、`contrast` 对比度（18% 灰枢轴 S 曲线 + HDR C¹ 线性切线延续）
   - `temperature` 色温、`tint` 色调（亮度归一化白平衡）
   - `highlights` 高光 / `shadows` 阴影（保色相乘性恢复）
   - `saturation` 饱和度、`vibrance` 自然饱和度（肤色感知抑制）
2. **三路色轮（3-Way Color Wheels，线性光）**
   - 三次 Bernstein 亮度权重划分阴影 / 中间调 / 高光
   - `shadow_color` + `shadow_lift`、`midtone_color` + `midtone_gamma`、`highlight_color` + `highlight_gain`
3. **8 通道 HSL EQ（显示空间，HDR 峰值归一化）**
   - 红 (0°) / 橙 (30°) / 黄 (60°) / 绿 (120°) / 青 (180°) / 蓝 (240°) / 紫 (280°) / 品红 (320°)
   - 非对称升余弦 C¹ 单位分解权重与饱和度门控，每通道含 `hue` / `sat` / `lum`
4. **3D LUT 加载器（`.cube`）**
   - `lut_path`（`text` 参数，占 0 个 `flat` 槽位）、`lut_strength` 强度 %
   - 纯 Rust 解析 Adobe / Resolve `.cube` 3D LUT，Sakamoto 四面体插值，保留域外 HDR 余量，按 `(path, mtime, len)` 有界缓存（最多 8 项）
   - 缺失 / 损坏 / 1D `.cube` 优雅回退跳过
5. **输出与安全性**
   - `mix` 总体混合 %（`0%` 为位级无损恒等直通）
   - 预乘 RGBA `f32` 解预乘/重预乘并保留有效 Alpha，`NaN`/`Inf` 清洗，`std::thread::scope` 并行渲染

> 暂未实现曲线（Curves）与二级遮罩/键控（Keyer）模块，后续版本可扩展。

## 目录结构

```text
mos_调色台/
  helper/
    Cargo.toml        Rust crate 配置（Apache-2.0，固定离线依赖）
    src/
      engine.rs       纯 Rust 渲染核心（无 serde_json / std::io / lang 依赖）
      lut.rs          纯 Rust .cube 3D LUT 解析、四面体插值与缓存
      manifest.rs     API 2 manifest 与 flat/texts 参数解析
      lang.rs         mos-suite.json 与 MOS_* 语言覆盖逻辑
      i18n.json       zh/en 完整本地化字符串表
      main.rs         Helper Protocol v1 协议壳
  tools/
    test_helper.py    协议、i18n、像素数学、.cube LUT 与 effectcraft-cli 端到端验证
  tests/out/          验证样例 PNG 输出（已 gitignore）
  dist/               本地发布二进制（已 gitignore）
```

## 构建与验证

```bash
# 1. 单元测试
cargo test --manifest-path helper/Cargo.toml --offline

# 2. Release 构建并复制到 dist/
cargo build --release --manifest-path helper/Cargo.toml --offline
cp helper/target/release/effectcraft-helper-mos-colorista dist/effectcraft-helper-mos-colorista
chmod +x dist/effectcraft-helper-mos-colorista

# 3. 完整自测（含 .cube 3D LUT、1080p 吞吐与 effectcraft-cli E2E 渲染）
python3 tools/test_helper.py dist/effectcraft-helper-mos-colorista
```

## 许可

Apache-2.0，见 `LICENSE`。
