# assets/ —— 品牌与视觉资产

本目录存放品牌与桌面等视觉资产（非代码）。

| 子目录 / 文件 | 内容 |
|---|---|
| `brand/sico-logo.png` | **Sico 官方主 Logo**（由 `desktop/sico-file.ico` 的 256×256 PNG 帧提取），用于宣传物料、站点与界面品牌展示 |
| `desktop/sico-file.ico` | **Sico 官方文件与窗口默认图标**，用于 `.sico` 源文件、打包后的 `.sico` 产物、未自定义图标的 `.sapp` 包及桌面窗口图标 |
| `brand/woodpecker/` | **官方吉祥物（啄木鸟）**：吉祥物站姿/表情与 `woodpecker-*` 辅助主题插画，见 [woodpecker README](./brand/woodpecker/README.md) |

## 开发者须知

- 本目录不含可执行代码；打包发布时按需引用，不参与编译。
