# web/ —— 浏览器运行 harness 与前端 demo

本目录是浏览器侧运行与可视化 harness（`harness.html`、`log-viewer.html`、`ui-corpus.html`）及预编译的 guest wasm 工件（`*.wasm`）。

| 文件 | 用途 |
|---|---|
| `harness.html` | 浏览器运行 harness |
| `log-viewer.html` | 日志查看器 |
| `ui-corpus.html` | UI 语料页 |
| `guest.wordcount.component.wasm` / `guest.wordcount.core.wasm` | wordcount 预编译组件/核心 |
| `log-viewer.component.wasm` | log-viewer 预编译组件 |

## 开发者须知

- 只有在**真实执行过的原生或浏览器 runner** 上才可声称运行时/平台支持；`*.wasm` 工件需与源码对应，注意区分 `component` 与 `core` 模块。
