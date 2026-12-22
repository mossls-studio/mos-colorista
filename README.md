# mos_调色台 / mos_colorista

EffectCraft 外部效果辅助程序规划仓库（`mos.colorista`，分类 `MOS 调色 / MOS Color`）。

- 对应 AE 原插件：Colorista V (`RG MB COLORISTA IV`)
- 状态：**仅初始化仓库脚手架，尚未实现渲染与 Helper 二进制**
- 目标：三路色轮、HSL 局部调色、饱和度 EQ、曲线与 LUT 加载的综合调色工具。

## 目录结构

```text
mos_调色台/
  helper/src/   Rust 外部助手源码（渲染算法与 EffectCraft 协议层解耦）
  tools/        自测与验证脚本
  tests/        测试用例与样例输出（tests/out/ 不入库）
```

## 开发约定

- 遵循 `MOS Suite` 约定：运行时按 `mos-suite.json`（`schema: 2`）本地化中文/英文名称与参数；参考 `vfx/mos_打光/helper/src/lang.rs` 的 Linux/便携版路径查找顺序
- 将核心算法模块与 Helper 协议壳（`main.rs`）分离，便于未来适配 EffectCraft 新协议/ABI 版本
- 依赖与产物（`target/`、`dist/`、模型权重、密钥文件）不入库

## 许可

AGPL-3.0-or-later，见 `LICENSE`。
