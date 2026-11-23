# android/ —— Android Host（Kotlin 适配层）

本目录是 Sico Desktop 的 **Android Host** 侧源码（Kotlin），通过 `crates/sico-mobile-host-core` 的类型化桥接复用共享安全核心（`sico-host-core`）。

## 源码（`host/src/main/kotlin/dev/sico/host/`）

| 文件 | 职责 |
|---|---|
| `NativeBridge.kt` | JNI/原生桥接（与 Rust 侧 `sico-mobile-host-core` 对接） |
| `IntentAdapter.kt` | Intent 适配 |
| `LifecycleAdapter.kt` | 生命周期适配 |
| `PermissionAdapter.kt` | 权限适配 |
| `UiAdapter.kt` | UI 适配 |
| `AndroidManifest.xml` | 应用清单 |

## 开发者须知

- **运行时验证状态**：Android、HarmonyOS/OpenHarmony 与 Linux Desktop Host **尚未完成运行时验证**（根 README：Linux runner 已验证不代表 Linux Desktop Host 存在）。本目录不得被用作「平台支持」声明的证据——只有真实执行过的原生/浏览器 runner 才可声称运行时/平台支持（AGENTS.md §3）。
- **平台能力边界**（AGENTS.md §4）：capture 与 input 是分离授权，均不隐含全桌面访问、剪贴板、凭据、进程控制或键盘访问；必需闭环保持 `observe → plan → preview → execute one action → verify or stop`。
- **M17 注意**：图像/CV/模型特性属于版本化包或 provider，不属于核心语言语法；确定性视觉为默认，模型推理必须显式、有预算且绑定出处。
