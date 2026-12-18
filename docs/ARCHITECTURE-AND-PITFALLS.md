# Sico & Sico Prism 核心主线逻辑与踩坑总结

本文件面向维护者与后续智能体，只保留两件事：**当前真实有效的主干逻辑**，以及**历史上走过的歪路与硬教训**。完整历史流水账、早期原型与逐日步骤日志已归档于 Git 分支 `archive-v0.0.2-history`，本文不再复述已废弃的中间过程。

---

## 一、双仓库主干架构

`sico` 与同级仓库 `../Sico Prism` 为联动双仓库：

1. **语言与编译链（`sico` 根 workspace，30 个 crate）**
   - 分层硬边界（由 `tools/validate-module-boundaries.ps1` 机械强制）：
     - `sico-lexer` → `sico-parser` → `sico-semantics` → `sico-ir` → `sico-codegen-wasm` → `sico-cli`（纯编译器核，禁止依赖 runtime / host / 平台 crate）。
     - `sico-package` / `sico-runtime` / `sico-app-cli` / `sico-desktop-host`（打包 `.sapp`、签名校验、Wasmtime 宿主运行与默认拒绝能力授权）。
     - `sico-ui-renderer-d2d`（唯一承载 Win32 / Direct2D / DirectWrite 平台 `unsafe` 的隔离渲染 crate）。
   - 单一版本真源：`Cargo.toml` `[workspace.package].version`（由 `tools/validate-v1-version-single-source.ps1` 强制）。
2. **脚本运行器（独立 workspace：`runner/sico-runner/`）**
   - 负责 Wasmtime Store 生命周期、fuel 限额、取消令牌、`ui@1` / `picker` / `fs` / `http` 能力授权与类型化错误折叠。
   - **单向基座边界**：`sico` 语言与 runner 基座完全独立自包含，不反向依赖外部 `Sico Prism` 仓库；`Sico Prism` 应用直接构建并运行在 `sico` 基座之上。
3. **设计与参考应用（同级仓库 `../Sico Prism`）**
   - 持有视觉规范（`DESIGN.md`）、主干实施步（`STEPS.md`）、参考应用（`apps/converter/`、`apps/gallery/`）、窗口抓帧脚本（`tools/show-capture.ps1`、`close-window.ps1`）与真实渲染参考帧（`reference/`）。
4. **统一验证入口（`tools/verify.ps1`）**
   - `-Scope docs`：规划合同（`validate-step-0124`）+ 版本单一真源 + 语言切换器检查 + 状态真值守卫 + `git diff --check`
   - `-Scope ui`：M24 基座 runner UI 端到端 5 个测试套件（`ui_guest_visible`、`ui_frame_determinism`、`ui_click_routing`、`ui_authority`、`ui_source`）
   - `-Scope runner`：独立 `runner/sico-runner` 全量基座测试
   - `-Scope core`：根 workspace `fmt` + `clippy` + `test` + 模块边界
   - `-Scope match`：M22 匹配站点账本离线新鲜度校验

---

## 二、当前主干里程碑状态（收敛版）

| 轨道 | 定位 | 当前真实状态 | 关键卡点 |
|---|---|---|---|
| **M0–M16、M21、M23** | 语言基础、脚本/并发/HTTP 宿主、v1 表达式批 | **GO**（已闭环） | 无 |
| **M22（编译器自举）** | `selfhost/` 自编译 | **NO-GO（进行中；永久 stop-loss 已由 owner 2026-12-15 取消）**（STEP-0728） | 经普通七门 + R6 出口审计可达 GO（路线 A 已重新可用，M21 为其第一扇门）；`codegen.sico` 整文件仍停在类型化拒绝前沿；不再作为 v1.0 发布门 |
| **M24（原生 UI 机制）** | `sico:script/ui@1` + `sico-ui-renderer-d2d` + runner 接线 | **部分完成（门 5 NO-GO）** | `prism-v1` 令牌（STEP-0716）与图片预览（STEP-0717）已落地；缺组件显式主/次角色、焦点/禁用状态、下拉框文本/`select` 事件与真双击桌面证据 |
| **M25（v1.0 发布门）** | 语言核（M23）+ 原生 UI 机制（M24）+ 发布打包 | **NO-GO** | 依赖 M24 门 5、干净主机沙箱验证、以及 `ring` 构建依赖 `gcc.exe`（本地外部门） |
| **Sico Prism（外部应用）** | 设计系统 + `apps/converter` + `apps/gallery` | **进行中** | 转换器待升级完整 Prism 布局与 RFC-0057 重编码；八类参考帧待产出并目视审核 |

---

## 三、踩过的坑与走歪路的教训

### 1. 路线与治理坑
- **里程碑边界漂移导致大量断头路**：早期把应用项目（GUI 格式转换器、PDF、视觉包）混进语言核心 M/STEP 序列，造成发布门被应用需求反复拖垮。**教训**：语言核心（M0–M25）与外部应用（`Sico Prism` / `PRJ-xxxx`）严格分离，M25 发布门只依赖语言核心与原生 UI 机制。
- **M22 自举无止损消耗**：自举前端/发射器陷入燃料墙（O(L²) 字符串拼接）与 `scalar_ir` 单函数 256 local 上限、8 MiB 通道超限。**教训**：必须设止损条件（Route-B，STEP-0706），核心发布不能被自举无限阻塞。
- **ADR 编号撞号（双 `ADR-0019`）**：早期接受的 `ADR-0019`（Rust 包核心）未登记进 `docs/adr/README.md`，导致 2026-12-14 新增 Prism 令牌 ADR 时再次占用 `ADR-0019`。**教训**：新增 ADR/RFC 前必须先扫描目录实际文件而非只看索引，现已更正为 `ADR-0020`。
- **文档与代码脱节（假声称）**：`apps/converter/README.md` 曾声称已接入 RFC-0057 PNG→PNG 重编码，但实际 `converter.sico` 仍是旧版解码切片。**教训**：一切能力以真实源码与测试断言为准，文档只能低于或等于实测能力。
- **把 `gallery` 误读成 `galaxy`**：前序执行流误将「控件集合演示（UI Gallery）」理解成「螺旋星系（Galaxy）」，生成了 1,800+ 行星系像素渲染脚本与产物。**教训**：需求词汇有歧义时必须核对已有代码（该控件集合演示脚本现已随跨仓库依赖从 `sico` 剔除，见下节单向依赖边界）。

### 2. 跨仓库与环境坑
- **单向依赖边界**：`sico` 作为语言与 UI 基座不得反向依赖 `Sico Prism` 仓库（原跨仓库 `g6_converter_pilot` / `resolve-prism-app-dir.ps1` / `examples/desktop/ui-gallery.*` 已从 `sico` 剔除）；所有 Prism 侧脚本使用相对兄弟路径 `../sico` 调用基座，禁止硬编码个人机器路径。
- **`sha2_backend="soft"` 与可复现构建**：Windows GNU 工具链构建 `sico-ecosystem` 需 `--cfg sha2_backend="soft"`；两次 clean 构建逐字节一致需固定 `SOURCE_DATE_EPOCH=1700000000`。两者现已固化在 `.cargo/config.toml`。
- **Windows 工具链与 Python 路径**：不要假设 `python` 在 `PATH` 中（部分主机只有 `py`），脚本统一走 `tools/ensure-python.ps1`；根 workspace 固定走 `1.100.0-x86_64-pc-windows-gnu`，而 `runner/sico-runner` 是独立 Cargo workspace，修改后必须单独做 `fmt`/`clippy`/`test`。
- **UTF-8 BOM 混入源码**：部分 Windows 编辑器写出的 Rust 源码带 UTF-8 BOM（`EF BB BF`），破坏跨平台一致性。所有源码统一 UTF-8 无 BOM + LF。

### 3. Win32 / Direct2D 原生 UI 坑
- **OS 窗口默认不可见且无标题**：`sico-ui-renderer-d2d` 只 `CreateWindowExW` 不调 `ShowWindow`，标题画在 client 区内。旧版 `CopyFromScreen` 按标题找可见窗口必然失效。**教训**：抓帧/关闭工具统一按 `-ProcessId` 定位最大非 `"Default IME"` 窗口，用 `PrintWindow(PW_CLIENTONLY | PW_RENDERFULLCONTENT)` 抓 client 区。
- **`windows` 0.52 句柄默认 `Send + Sync`**：`HWND`/`HDC`/`HBITMAP` 底层是 `isize`，编译器不会自动阻止跨线程发送。**教训**：持有平台句柄的类型必须显式加 `PhantomData<*mut ()>` / `!Send` / `!Sync` 与编译期负约束断言。
- **DIB 与像素格式不可妥协**：必须固定 `BITMAPV5HEADER` + `BI_BITFIELDS` + 显式 BGRA mask，像素格式固定 `B8G8R8A8_UNORM` + `PREMULTIPLIED`，否则颜色通道颠倒。
- **DirectWrite 帧哈希是主机局部的**：不同 Windows 版本的 DirectWrite 字体栅格化会导致同一 UI 树产生不同 SHA-256（如 `controls` 场景本机与 CI `windows-2025` 差异）。**教训**：帧哈希只在登记的证据主机上逐字节比较；布局/命中摘要才是跨主机绝对一致的。
- **Win32 错误不可静默吞掉**：`BeginPaint` 失败时不得调用 `EndPaint`；`DestroyWindow` 失败时不得释放仍被 `GWLP_USERDATA` 引用的状态。

### 4. `selfhost/` 编译器与测试坑
- **函数体内禁止写 `//` 注释**：guest 词法器不跳过函数体内的 `//`，会导致语句扫描器把注释当代码。已由 `tools/validate-selfhost-comment-discipline.py` 机械拦住（注意：当前仓库 `selfhost/parser.sico` 与 `selfhost/codegen.sico` 仍有预存违规注释；因修改 `selfhost/` 会触发 546 站账本重冻且 M22 仍 NO-GO，如非 M22 专项修复请勿顺手改动）。
- **256 局部变量上限**：general-CFG 降级下每个非 `#` `let` 都占一个可变 cell，抽成 helper 但调用点仍留 `let x = helper(...)` **不会减少** cell 数，必须直接内联到消费点。
- **单实例与计时敏感测试**：`runner` 二进制含进程级 RSS 与 20ms 热重跑预算断言，并发跑或重负载下会误报；CI 必须先串行（`--test-threads=1`）单独跑 `runner` 核心测试。
- **Windows GNU 进程退出期 Direct2D COM 析构崩溃（`exit 2170`）**：`thread_local!` 持有的 Direct2D COM 上下文若留到 CRT TLS teardown 阶段释放会触发 `exit 2170`。现已通过 `D2dUiBackend` 活跃实例计数归零时显式释放线程局部 D2D 上下文（`render::clear_thread_context`）彻底根治，`frame_digest` 与 `export-baseline.ps1` 均稳定返回 `exit 0`。
