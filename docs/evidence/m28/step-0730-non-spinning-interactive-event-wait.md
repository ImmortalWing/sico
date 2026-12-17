# STEP-0730 — M28 U1a：非忙等交互事件循环（host 侧有界等待 + 真实窗口 CPU 证据）

日期：2026-12-16。任务：M29（分支 `feat/m28-u1a-non-spinning-interactive-event-l`，worktree `wt-29`，base dev tip `5005791`）。本轮为 **M28 Phase U1a 证据步**（RFC-0064 S1 / ADR-0022 决策 1–2 的 host 侧切片）：给交互 shell 加一个**有界、非忙等**的等待原语（`MsgWaitForMultipleObjects`），证明交互进程在等待输入时进程级 CPU 近零，并证明离线语料逐字节不变。**这是 host 侧机制步**：guest 可见的 `wait-event`（WIT `ui@1.1` 追加）与 `--show-window` CLI 接线（`main.rs`）归 M27/M28 拥有的文件，不在本步 scope，见 §8。本步为记录步，前沿 STEP 不推进（M26 已取 STEP-0729 于 `docs/evidence/m22/`，M27 也取 STEP-0729 于 `docs/evidence/m27/`；本步按序取 **STEP-0730**，经 `grep -rl STEP-0730` 确认仓库与并行 worktree 均未占用）。

## 1. 合同原文引用（RFC-0064 S1 / ADR-0022）

**待机等待语义**（RFC-0064 S1 `wait-event`，逐字）：

> `wait-event: func(timeout-ms: u64) -> option<ui-event>;`
> - **Bounded, non-spinning.** The host waits on the interactive window's message queue via `MsgWaitForMultipleObjects` (or an equivalent single bounded `WaitMessage`-style block) so the thread sleeps until real input, a posted message, or the timeout. It never busy-polls and never wakes at a fixed timer interval.
> - **`timeout-ms = 0`** is exactly one non-blocking pump, so a guest can switch from a `poll-event` loop to `wait-event` with no behavior change at the first iteration.
> - **Default-deny.** Ungranted UI capability returns `none` immediately, exactly like `poll-event`.
> - **Interleaving.** A wait is bounded and drains `WM_PAINT`/`WM_SIZE` that arrive during it; a wait never defers a resize/paint indefinitely.

**可见性语义**（ADR-0022 决策 4，逐字）：

> Window creation stays hidden by default, exactly as today (`CreateWindowExW` without `WS_VISIBLE`, no `ShowWindow`), preserving headless corpus isolation. A new explicit, typed `PresentationMode { headless, interactive }` decides visibility at the runner/host boundary and defaults to `headless`: only `interactive` calls `ShowWindow(SW_SHOW)` after the window is created. Interactive presentation is requested by `sico-runner --grant-ui --show-window`... The mode is never inferred from a TTY, an environment variable, a handle or a label.

**本步如何兑现可见性约束**：本步**不新增任何 `ShowWindow` 调用**，shell 创建窗口保持 `WS_OVERLAPPEDWINDOW` 无 `WS_VISIBLE` 且从不调用 `ShowWindow`（`shell/win.rs` `create_window`，未改）。因此 headless 路径逐字节不变，任何路径都不会在未显式请求时显示窗口；`--show-window` 的 CLI 接线本身归 `main.rs`（§8 明确为后续）。

## 2. 基线：当前空 poll-event 路径 + 忙等 CPU

**当前空 poll-event 路径**（改动前）：
- runner 侧：`runner/sico-runner/src/ui.rs` `D2dUiRenderer::poll_event` — `loop { backend.poll_event() → 匹配 Clicked/Closed/Resized/Paint }`，`backend.poll_event()` 即 `WindowedUiBackend::poll_event` → `ShellClient::pump` → `ShellCommand::Pump` → `WinShell::pump_once`。
- shell 侧：`crates/sico-ui-renderer-d2d/src/shell/win.rs` `pump_once` — 先弹内部队列，再 `PeekMessageW` 单次泵，无队列时立即 `return None`（**严格非阻塞**，RFC-0064 P1：无 `MsgWaitForMultipleObjects`/`WaitMessage` 块，crate 内此前无任何等待原语）。

**忙等基线 CPU**（per-process `GetProcessTimes`，user+kernel，固定墙钟窗口，进程内串行测量——见 §4）：

| 运行 | 循环形态 | 窗口 | cpu% | cpu 秒 | wall 秒 |
|---|---|---|---|---|---|
| #1 | `{ poll_event(); run(); }`（严格非阻塞，re-pump 尽 host 允许） | 5.000 s | **50.310%** | 2.516 | 5.000 |
| #2 | 同上 | 5.005 s | **52.139%** | 2.609 | 5.005 |

忙等基线 **≈ 50–52%** 单进程 CPU（交互进程自身；系统级空闲不可用——本机有 M27/M28 并行 cargo 构建，见 tower 约束）。

## 3. 实现：有界 `MsgWaitForMultipleObjects` 等待（host 侧）

- `crates/sico-ui-renderer-d2d/src/shell/win.rs`：`WinShell::wait_pump(&mut self, timeout_ms: u32) -> Result<Option<WindowEvent>, UiBackendError>` — 先弹内部队列（绝不阻塞于已有事件），再 `MsgWaitForMultipleObjects(None, false, timeout_ms, QS_ALLINPUT)`；`WAIT_TIMEOUT` → `Ok(None)`（超时**不是**错误，是有界非忙等完成）；`WAIT_FAILED` → 类型化 `RenderFailed`；否则 `pump_once()` 交付事件。`QS_ALLINPUT` 覆盖 shell 泵送的所有消息类（`WM_LBUTTONDOWN` 输入、`WM_CLOSE`/`WM_SIZE`/`WM_QUIT` 生命周期、`WM_PAINT` 重绘），因此阻塞期间**不丢失任何 posted 消息**（RFC-0064 S1「Interleaving」）。**没有** `MWMO_INPUTAVAILABLE`（那会漏掉 `WM_PAINT`/`WM_SIZE`/`WM_CLOSE` 等非输入消息）；线程在 OS 等待中睡眠，无忙轮询、无固定定时器（RFC-0064「Fixed-timer shell polling: rejected」）。
- `crates/sico-ui-renderer-d2d/src/shell/{mod.rs,unsupported.rs}`：`WindowShell::wait_pump`（Windows → `inner.wait_pump`；非 Windows → `UnsupportedPlatform`）。
- `crates/sico-ui-renderer-d2d/src/windowed.rs`：`ShellCommand::Wait { timeout_ms }` / `ShellReply::Wait(...)` + `ShellClient::wait`；`WindowedUiBackend::wait_event(timeout_ms: u64)` — 超时钳到 **单一常量 `MAX_EVENT_WAIT_MS: u32 = 1_000`**（宿主安全界：shell 线程始终有界唤醒以服务挂起命令如 `Shutdown`/`Close`；无界等待会让关闭路径无法到达被阻塞的 shell 线程）。`u64` 界由该 `u32` 常量派生（`timeout_ms.min(u64::from(MAX_EVENT_WAIT_MS))`），钳制后 `u32::try_from(...).expect(...)` 恒成立（无死回退分支、无重复常量；转换前先钳制，故 `# Panics` 注明实际不可达）。等待在 **shell 线程**上执行（创建窗口的线程才有消息队列；调用方线程经 channel 往返），这是 `MsgWaitForMultipleObjects` 合法的前提。
- `runner/sico-runner/src/ui.rs`：`UiRenderer::wait_event(&self, timeout_ms: u64) -> Option<UiEvent>` 默认实现 = 非阻塞 `poll_event`（无阻塞队列的后端退化为单次泵，保持 `option<ui-event>` 契约）；`D2dUiRenderer::wait_event` 覆写调用 `backend.wait_event`，并把一次交付事件经与 `poll_event` **完全相同**的 `deliver_event` 接缝路由（`Delivery::{Event,Skip,Stop}` 三态，`poll_event` 语义逐字保留——见 §6 行为保持）。`poll_event` 路径**未**被任何语义改动触碰。

**燃料**：等待期间无 wasm 指令执行（guest 阻塞在 host 调用内），因此不烧燃料——这是结构性的（host 调用阻塞 ≠ wasm 执行），非测试断言。

## 4. 测量方法与数字

**方法**（tower 约束 1，逐字执行）：per-process `GetProcessTimes`（user + kernel，100-ns `FILETIME` ticks），在**交互进程自身**上采样，固定墙钟窗口：`cpu% = (cpu_after − cpu_before) / wall_elapsed × 100`。采样实现在 `shell/win.rs` `process_cpu_ticks`（crate 的 FFI 家，ADR-0018 §1），暴露为 `shell::process_cpu_ticks()`（安全，`#[doc(hidden)]`——runner 的 `unsafe_code = "forbid"` 适用 integration test，故测量代码不放 runner 侧）。

**测量串行化（进程内，非 harness flag）**：`GetProcessTimes` 是**进程级**计数，而默认 cargo harness 在本二进制内并行跑全部用例——`busy_poll_burns_cpu_baseline`（5 s ≈ 50% CPU）一旦与两个 10 s 空闲测量重叠，就会把自身 CPU 计入测量（复审在本机复现：默认并行下空闲测到 25.854%/25.633%，假红）。因此 `ui_idle_wait.rs` 内设 `static MEASURE: Mutex<()>`，**全部 7 个用例**在开头经 `measure_guard()` 取得该锁并持有到用例结束——快速用例也无法与测量重叠，数字在**任何** `--test-threads` 取值下都成立。串行化由代码强制、不依赖调用方传 flag，因此 `tools/verify.ps1 -Scope runner` 使用的**默认无 flag** `cargo test --manifest-path runner/sico-runner/Cargo.toml` 即为绿（§9）。**不用**系统级空闲 CPU（本机有 M27/M28 并行 cargo 构建，会污染）。

**数字**（三次运行：#1/#2 为初版 `--test-threads=1` 运行，#3 为加锁后的**默认无 flag** 运行，串行化生效）：

| 场景 | 循环形态 | 窗口 | 运行#1 | 运行#2 | 运行#3（默认无 flag） | 结论 |
|---|---|---|---|---|---|---|
| 忙等基线 | `{ poll_event(); run(); }` | 5 s | **50.310%** (2.516s/5.000s) | **52.139%** (2.609s/5.005s) | **44.977%** (2.250s/5.003s) | ≈ 45–52%，明显非空闲 |
| 等待（纯等待） | `{ wait_event(1000); }` | 10 s | **0.000%** (0.000s/10.067s) | **0.155%** (0.016s/10.090s) | **0.000%** (0.000s/10.063s) | **< 1%**，满足 RFC-0064 validation 3 严格阈值 |
| 等待 + 应用重绘 | `{ wait_event(1000); run(); }` | 10 s | **2.552%** (0.266s/10.407s) | **4.296%** (0.469s/10.912s) | **2.566%** (0.266s/10.352s) | 残差是**应用自身**每次唤醒的 Direct2D 重绘（每空闲秒一次），非等待 |

**诚实分解**：纯等待 0.000–0.155%（等待本身近零 CPU）；「等待+重绘」2.5–4.3% 的全部残差是应用每空闲秒一次 `run()` 的 Direct2D 重绘（≈ 26–47 ms/次），由「纯等待」测试分解证明**不属于等待原语**。RFC-0064 validation 3「a guest using `wait-event` idles near 0% CPU」在等待本体上达成；整循环含应用自身的重绘策略。忙等 → 纯等待的降幅 **≈ 320–500×**；忙等 → 等待+重绘的降幅 **≈ 12–20×**（数字为**本机点测**，随主机与并发构建负载浮动；`< 1%` 的空闲等待结论最稳健——三次运行 0.000/0.155/0.000）。

## 5. 真实窗口测试（`runner/sico-runner/tests/ui_idle_wait.rs`，7 项全绿）

7 个用例全部在开头取 §4 的 `MEASURE` 进程内锁，因此**默认并行 harness 下也不互相污染**：

| 测试 | 断言 | 结果 |
|---|---|---|
| `idle_wait_cpu_is_near_zero` | 10 s 窗口纯等待 CPU < 1% | ok (0.000% / 0.155% / 0.000%) |
| `idle_wait_with_repaint_stays_far_below_the_busy_poll` | 等待+重绘 < 10%（远低于忙等基线） | ok (2.552% / 4.296% / 2.566%) |
| `busy_poll_burns_cpu_baseline` | 忙等 > 1%（基线对照） | ok (50.310% / 52.139% / 44.977%) |
| `wait_event_times_out_after_the_bounded_deadline` | 无消息时 `wait_event(300)` 返回 `none`，耗时 ∈ [200 ms, 2 s)（真阻塞、非忙转、非早返） | ok |
| `wait_event_delivers_a_posted_event_promptly` | 已入队 `WM_CLOSE` 唤醒等待并以 `closed` 交付，延迟 < 2 s | ok |
| `wait_event_zero_equals_one_poll_event` | **RFC-0064 validation 3**：空队列时 `poll_event` 与 `wait_event(0)` 同为 `none`；已入队事件被 `wait_event(0)` **立即**交付（< 1 s，非固定定时器唤醒） | ok |
| `clean_shutdown_on_window_close` | close → `closed` → destroy → drop，无 panic、进程干净退出 0 | ok |

窗口以**隐藏**真实 OS 窗口运行（shell 从不 `ShowWindow`，与全部 `ui_*` 语料一致；空闲 CPU 是等待属性，与可见性无关）。

## 6. 离线语料逐字节不变 + headless 行为保持

- **离线帧/布局/事件语料**（冻结 digest，`crates/sico-ui-renderer-d2d/tests/{frame,layout,event}_corpus.rs`）在我方改动编译进后全部通过：`frame_corpus_digests_are_frozen` ok、`layout_corpus_digests_are_frozen` ok、`event_corpus_digests_are_frozen` ok（7+6+5 通过）。冻结 digest 即改动前基线；通过即逐字节等于改动前语料。**离线路径无时间读取、无弹出层、无 overlay**——ADR-0022 决策 1/2 的不变式由结构（等待只存在于 shell 交互循环）而非纪律维持。
- **runner UI e2e 回归**（`verify.ps1 -Scope ui` 的 5 套 + `ui_host_entry`）：`ui_frame_determinism` 4 绿、`ui_click_routing` 4 绿、`ui_guest_visible` 3 绿、`ui_authority` 7 绿、`ui_source` 8 绿、`ui_host_entry` 6 绿（共 32 绿，0 红）——headless `poll_event` 行为、授权门、click 路由、帧确定性、guest 可见表面全部不变。
- **`poll_event` 行为保持**：`D2dUiRenderer::poll_event` 的 `loop { pump → Clicked? route / classify }` 语义在 `deliver_event` 三态重构后逐字保留（`Skip`=继续泵、`Stop`=返 `none`、`Event`=交付），与改动前等价；上述 UI 套件绿即证明。
- **单元测试**：`sico-ui-renderer-d2d` lib 30 绿（含 `!Send`/`!Sync` 负向断言 `windowshell_is_deliberately_not_send_sync`——`WinShell` 仍非 Send/Sync）；`sico-runner` lib 54 绿（含 `link_ui_registers_the_full_closed_surface`；`FixtureRenderer` 因 `wait_event` 为**默认方法**而不必改，未改）。

## 7. 未改变清单（explicit not-changed）

- 离线渲染路径（`render_frame`、layout、hit-test、frame/layout/event 语料）：**零**时间读取、零弹出层绘制、零 overlay、零 model 状态（ADR-0018 §3 / ADR-0020 / ADR-0022 决策 1/2 不变式）。
- `poll_event` 语义与行为：逐字不变（仍严格非阻塞）；`wait_event` 为 opt-in，用它的 guest 行为才变。
- `wit/script-ui-v1/ui.wit` 与 `wit/script-ui-v2/ui.wit`：未触碰（`wait-event` 的 WIT 声明归 U1b，见 §8）。
- `runner/sico-runner/src/{lib,main,grants,limits}.rs`、`crates/sico-codegen-wasm/**`、`crates/sico-package/**`：未触碰（M27/M28 范围）。
- 窗口可见性：无 `ShowWindow` 调用新增，创建窗口保持无 `WS_VISIBLE`；headless 语料保持隐藏。
- 门值、token 表、`Cargo.lock`：未改（`Win32_System_Threading` 只是启用 `windows` crate 既有 feature，不加依赖、不改 lock）。

## 8. 未跑通 / 明确边界（诚实）

- **`--show-window` CLI 接线**：未实现。`main.rs` 归 M27/M28 拥有的文件（`grants.rs`/`lib.rs`/`main.rs`/`limits.rs` 冲突即停，tower 约束 2）。本步提供 host 侧等待机制 + 隐藏窗口默认；`PresentationMode`/`ShowWindow` 接线与 `.sapp` 双击链路是**后续**（M28 U1b 或 M24 owner 追认轨）。证据 doc 不宣称可见性切换已交付。
- **guest 可见 `wait-event`**：未接线到 linker。WIT 声明（`ui@1.1` 追加）、`lib.rs` 版本接受（`ui@1.1`）、`sico-codegen-wasm` guest 编码均不在本步 scope。本步交付 host 侧 `UiRenderer::wait_event`（trait 默认方法 + `D2dUiRenderer` 覆写）与 shell 等待原语；U1b 将把它们接到 guest 表面。
- **系统级空闲 CPU 基线**：未采用（tower 约束 1 明示；本机 M27/M28 并行构建会污染）。全部 CPU 数字为 per-process `GetProcessTimes`。
- **`tools/verify.ps1 -Scope ui|runner|core|docs`**：未从 worktree 运行（`repoRoot` 写死在脚本目录，无法指向 worktree；tower 约束 6）。底层命令已直接运行（见 §9）。`tools/validate-module-boundaries.ps1` 亦未运行（它跑 `cargo metadata` 于根 workspace，与 M27/M28 构建争用；本步未加 crate 依赖，模块归属不变）。
- **M25/M22 全量**：未跑（tower 约束 8，2h 墙钟硬上限；本步不触及 selfhost/compiler）。

## 9. 已运行命令与退出码（MSVC，`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`）

从 `runner/sico-runner/` 与仓库根（worktree `D:\SorftWare\sico\.tower\worktrees\wt-29`）：

| 命令 | 结果 |
|---|---|
| `cargo build --tests --offline`（runner workspace，暖缓存） | exit 0 |
| `cargo build --offline`（runner lib，含 renderer 改动） | exit 0 |
| `cargo build -p sico-ui-renderer-d2d --offline` | exit 0 |
| `cargo clippy -p sico-ui-renderer-d2d --all-targets --offline` | exit 0，0 warning |
| `cargo clippy --all-targets --offline`（runner workspace） | exit 0，0 warning |
| `cargo fmt -p sico-ui-renderer-d2d -- --check` | exit 0（干净） |
| `rustfmt --edition 2024 --check` on `runner/sico-runner/src/ui.rs` 与 `tests/ui_idle_wait.rs` | 各自 exit 0（见下格式漂移警告） |
| `cargo test --test ui_idle_wait --offline`（**默认无 flag**，即 `verify.ps1 -Scope runner` 的调用形态） | **7/7 绿**（MEASURE 锁串行化；数字见 §4 运行#3） |
| `cargo test -p sico-ui-renderer-d2d --offline`（lib 30 + 语料 18） | exit 0，全绿 |
| `cargo test --test ui_frame_determinism ui_click_routing ui_guest_visible ui_authority ui_source ui_host_entry --offline` | 32/32 绿 |
| `cargo test --lib --offline`（runner lib） | 54/54 绿 |

**格式漂移警告**：runner workspace 的 `cargo fmt --check` 仍红——`runner/sico-runner/src/{fs_host,grants,lib}.rs` 与 `tests/fs_dir_corpus.rs` 是 M27/M28 在 base 上既有的未格式化漂移，属越界文件，本步**不触碰**、不进入提交。本步改动的两个 runner 文件（`src/ui.rs`、`tests/ui_idle_wait.rs`）经 `rustfmt --edition 2024 --check` 各自 exit 0，即本步改动本身格式干净。越界漂移留给 M27/M28 owner 处理；因对 runner workspace 的 `cargo fmt` 会再次弄脏它们，本步**未**跑全 workspace `cargo fmt`（renderer crate 的 `cargo fmt -- --check` exit 0）。

## 10. 交付物

- `crates/sico-ui-renderer-d2d/src/shell/win.rs` — `WinShell::wait_pump`（`MsgWaitForMultipleObjects` + `QS_ALLINPUT`）、`process_cpu_ticks`（`GetProcessTimes`）。
- `crates/sico-ui-renderer-d2d/src/shell/{mod.rs,unsupported.rs}` — `WindowShell::wait_pump` 平台分发、`shell::process_cpu_ticks` 安全暴露（`#[doc(hidden)]`，仅测试测量用）。
- `crates/sico-ui-renderer-d2d/src/windowed.rs` — `ShellCommand::Wait`/`ShellReply::Wait`、`WindowedUiBackend::wait_event`、单一 `MAX_EVENT_WAIT_MS: u32 = 1000`（u64 界派生）。
- `crates/sico-ui-renderer-d2d/Cargo.toml` — `windows` feature `Win32_System_Threading`（既有 crate 的 feature，无新依赖）。
- `runner/sico-runner/src/ui.rs` — `UiRenderer::wait_event`（默认方法）、`D2dUiRenderer::wait_event` 覆写、`Delivery`/`deliver_event` 三态重构（`poll_event` 行为逐字保留）。
- `runner/sico-runner/tests/ui_idle_wait.rs` — 7 项真实窗口证据测试（含 `MEASURE` 进程内串行化与 `wait_event(0)` 等价用例）。
- `docs/evidence/m28/step-0730-*.md` — 本证据文档。

## 11. 复审修订（r1：p1-1items / fix-then-merge）

| 编号 | 问题 | 修订 |
|---|---|---|
| **P1-1** | 测试用**进程级** CPU 计数，但默认 harness 并行跑用例；`busy_poll_burns_cpu_baseline`（5 s ≈ 50%）与两个 10 s 空闲测量重叠。复审本机复现：`--test-threads=1` 时 6/6 绿，**默认无 flag 时 4 passed / 2 failed**（空闲测到 25.854% / 25.633%）——正是 `verify.ps1 -Scope runner` 的调用形态，合并会让统一验证入口变红。 | `ui_idle_wait.rs` 内加 `static MEASURE: Mutex<()>` + `measure_guard()`，**全部 7 个用例**在开头取锁并持有到用例结束——串行化由代码强制，不依赖 harness flag。模块文档的「需要 `--test-threads=1`」表述改为「测量在进程内串行」。无 flag 实跑 **7/7 绿**（§9）。 |
| **P2-1** | `wait-event(0)` ≡ 一次 `poll-event`（RFC-0064 validation 3 的验收项）未被测试。 | 新增 `wait_event_zero_equals_one_poll_event`：空队列时 `poll_event` 与 `wait_event(0)` 同为 `none`；已入队事件被 `wait_event(0)` **立即**交付（< 1 s，证明非固定定时器唤醒）。 |
| **P2-2** | `u32::try_from(...).unwrap_or(MAX_EVENT_WAIT_MS_OS)` 的 `unwrap_or` 分支为死代码，且 `MAX_EVENT_WAIT_MS_OS` 与 `MAX_EVENT_WAIT_MS` 是两个须同步的字面量。 | 合并为**单一** `pub const MAX_EVENT_WAIT_MS: u32 = 1_000;`，`u64` 界由它派生；先钳制再 `u32::try_from(...).expect(...)`（恒成立，`# Panics` 注明实际不可达）。**未用** `.min(...) as u32` 直转——crate 启用 clippy pedantic，`cast_possible_truncation` 会告警。 |
| **P2-3** | `pub fn process_cpu_ticks()` 仅测试使用，却扩大 backend 公共面。 | 加 `#[doc(hidden)]` 并在文档注释写明用途（runner `unsafe_code = "forbid"`，测试无法自调 `GetProcessTimes`）；未引入 test-support feature，保持最小。 |

复审文件：`.tower/comms/reviews/review-feat-m28-u1a-non-spinning-interactive-event-l-m29-uiwait-review-r1-r1.md`（reviewer `m29-uiwait-review-r1`，`reviewed_commit` `efca4f4`）。复审对语义层（RFC-0064 S1 / ADR-0022 决策 4 逐字引用、`MsgWaitForMultipleObjects` + `QS_ALLINPUT` 无 `MWMO_INPUTAVAILABLE`、shell 线程承载等待、`poll_event` 严格非阻塞、无 `ShowWindow`、离线语料逐字节不变、无越界文件改动）均已独立复核为通过；本轮仅修上述 4 项。


## 12. 附录：STEP-0730 编号撞号记录（2026-12-16 追加）

> **追加记录**：本节为后续追加，不改写上文任何语句。§1 关于「本步按序取 STEP-0730，经 `grep -rl STEP-0730` 确认仓库与并行 worktree 均未占用」的陈述逐字保留——它是**取号时点**（2026-12-16，M29 worktree `wt-29`）的观察。

**撞号事实**（2026-12-16 复核）：`docs/evidence/m27/step-0730-process-1-allowlisted-subprocess-provider.md`（M27 H2b，RFC-0061 `process@1.2.0` allowlisted、无 shell 子进程 provider，worktree `wt-28`）占用同一 **STEP-0730** 编号。当前占用 STEP-0730 的证据文件恰为两份：

| 记录 | 轨道 / STEP 归属 | worktree |
|---|---|---|
| `docs/evidence/m27/step-0730-process-1-allowlisted-subprocess-provider.md` | M27 H2b（`process@1`） | `wt-28` |
| `docs/evidence/m28/step-0730-non-spinning-interactive-event-wait.md` | M28 U1a（非忙等事件等待） | `wt-29` |

两轨于同一天（2026-12-16）并行取号，各自 worktree 的落盘记录在对方取号时尚未合并入同一仓库，故各自 `grep -rl STEP-0730` 未见对方。**本记录不主张取号时点的 grep 结论为假**（当时并行 worktree 记录确未合并），只记录当前共享 M/STEP 序列已**双占用 STEP-0730** 这一事实。

**引用与后续**：M/STEP 共享序列不回收、不重排（证据为 append-only）。`docs/STATUS.md` M27 行对 STEP-0730 的引用（`process@1`（STEP-0730…））属 M27 H2b，与 M28 U1a 的 STEP-0730 属不同轨道——引用方应同时指明轨道。后续取号应在 `grep -rl STEP-07NN` 时覆盖全部并行 worktree（含 `.tower/worktrees/*`），并对同一编号已存在证据记录的情形显式登记撞号（本文件即为一例，与 §1 所述 STEP-0729 双占用同型：`docs/evidence/m22/step-0729-*.md` 与 `docs/evidence/m27/step-0729-env-1-allowlisted-environment-provider.md`）。
