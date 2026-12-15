# M24 Vision closure and GUI application pilot

> Status: planned (owner session directive 「继续完成sico，M22-M25」, 2026-09-17); no STEP numbers reserved; amended 2026-09-22 twice — (1) owner directives 「方块游戏pilot改为GUI和原生界面库（风格类似winui3）」 and 「原生界面库是sico语言原生界面库」 registered the Sico-language native UI library prerequisite and a first-party GUI pilot target (STEP-0257); (2) owner directive 「方块游戏pilot目标删除，改为带GUI界面的格式转换器，第一步可以先实现图片格式互相转换，例如jpg互转png」 deleted the block-game pilot target and re-designated the pilot as a GUI format converter (STEP-0258)

## 1. Objective

Close the two mutually blocking NO-GOs recorded in the roadmap, in
dependency order:

1. **M17 → GO**: land the remaining M17 exit gates on top of the GO
   gate 1 (image-vision@1, STEP-0166): gate 2 (optional native
   acceleration provider ADR with reference-vs-accelerated tolerance
   evidence) and gate 4 (model/package provenance RFC: digest-bound
   weights, CPU/GPU/memory/time budgets, fail-isolated provider), plus
   the RFC-0043 roster packages (template match, grid, contour) as
   versioned packages with deterministic reference corpora.
2. **M18 application pilot (portfolio item 4)**: a GUI format converter
   authored in Sico over the Sico-language native UI library (§8.6.1),
   closing the recorded pilot NO-GO; the first increment converts images
   between JPEG and PNG in both directions. Re-designated by owner
   directive (2026-09-22), which deleted the former block-game
   automation pilot; the former capture → vision → solver → input loop
   is deleted from this milestone (§8.6.2).

This milestone carries the M17 vision closure and the re-designated
application pilot.

## 2. Entry gate

- M16 GO ✓（STEP-0159）；M17 gate 1 GO ✓（STEP-0166）；M18 combined
  portfolio 4/5 ✓（STEP-0165）— the pilot item's recorded NO-GO is what
  this milestone closes, now against the re-designated format-converter
  target (2026-09-22).
- M7 package/trust/update boundary measured to carry versioned
  binaries ✓（M17 gate-1 evidence）; model assets extend the same
  digest discipline via the gate-4 RFC, accepted before implementation.
- Per-package/per-gate RFCs (RFC-0043 continuation, accelerator ADR,
  model RFC, format-converter codec contract) accepted before their
  implementation.
- Pilot authority: the converter runs as a local application under the
  user's authority on the evidence host; file access composes existing
  file capabilities with user-selected paths (dialogs, least-privilege);
  the pilot consumes no capture or input grants and the M16 capability
  contract is untouched.

## 3. Exit gates

1. **Scope-out (owner 2026-11-19)**: M17 gate 2, the accelerator
   provider path, is OUT OF SCOPE for this milestone. The owner
   adjudicated (2026-11-19) that this M17/M24 cycle does NOT commit to a
   hardware-accelerated model-inference capability; the accelerator is
   deferred to the native-UI add-on external project (`案例项目/` +
   `PRJ`, outside the repo) and is NOT an M24 exit gate. Measured fact:
   the host does have an NVIDIA RTX 2060, but Sico ships no accelerator
   provider (no ADR, no tolerance table, no crash injection); building
   one is a separate multi-STEP feature owned by the add-on project.
   No accelerated-parity or M17-gate-2 GO is claimed. M17's
   deterministic-vision core (gate 3 roster) does not require an
   accelerator and is unaffected.
2. M17 gate 4: model RFC accepted; a model-consuming path (may be a
   fixture model) demonstrates digest-verified load, budget enforcement
   (limit+1 typed), cancellation mid-inference, malicious-asset
   refusal, and provider-crash isolation without host restart.
3. Roster packages (template match/grid/contour) deterministic corpora
   byte-exact vs reference; consumers install them through the M7
   registry path without compiler/Runtime changes.
4. Explicit M17 audit: GO only if all required gates have executed evidence;
   otherwise retain overall NO-GO with a named residual register.
5. Native UI library mechanism (re-designated 2026-11-19; was the GUI
   format-converter pilot): the Sico-language native UI library
   (`sico:script/ui@1`) mechanism itself — OS window shell + event pump +
   runner wiring — demonstrated at guest level: a guest creates a real OS
   window (G1), presents a frame it observes byte-identically (G2),
   receives the `closed` event (G3), receives a click routed to a node
   handle (G4), renders the same tree to N byte-identical frames across
   processes (G5), and a clean-room-consumer guest UI capability builds and
   runs against a real window (G6). No silent fallback, no native escape,
   no core compiler/Runtime patches. The GUI format converter is governed
   as an external project (`案例项目/gui-converter/`, PRJ-0001) per the
   2026-11-19 owner governance directive and is NOT an M24 exit gate; the
   former converter JPEG↔PNG requirement (and its #3 JPEG external door
   E2) is withdrawn from this milestone.

   **§3 门 5 分项状态（2026-11-29 实测登记，并行线；未翻本门）**：
   `runner/sico-runner` 五个 UI e2e（`ui_guest_visible` 3、`ui_frame_determinism` 4、
   `ui_click_routing` 4、`ui_authority` 7、`ui_source` 8）= **26 passed / 0 failed /
   0 ignored / 0 filtered**，打生产后端 `WindowedUiBackend`（真 OS 窗口 + Direct2D）；
   `--nocapture` 下无 `ENV_LIMIT` 降级标记 ⇒ 本机走真实窗口路径，非空验证。
   据此 **G1 ✓ / G2 ✓（收窄口径：guest 触发 + 宿主读回逐字节）/ G3 ✓（诚实降级：
   `ui@1` 无 guest 可见 `close`，`closed` 仅在宿主投递 `WM_CLOSE` 后可观测）/ G5 ✓**，
   **G4 部分**（`click(handle)` ✓ STEP-0597；`select` 为合同/模型缺口 STEP-0599，
   不可交付）；**G6 ✓ 已达成**——owner 2026-11-29 裁决「改写试点源解耦」后执行：
   `ui_source.rs` 新增 `real_backend` 模块，以**真实源码编译出的 Component × 真实
   OS 窗口**运行（断言 `window_title()` = 源码传入的确切标题、`close()` 后经
   `poll_event` 交付 `Closed`）⇒ 此前「真窗口只喂手编组件、真源码只喂 `ScriptedUi`」
   的缺口已闭合，此即本门的 `clean-room-consumer` 证据。**悬空消费者已解耦**：
   试点源 `案例项目/gui-converter/converter.sico` 原调用 `sico.bytes.le_u64`（该
   intrinsic 的 RFC-0057 已于 **2026-11-20 由 owner 裁 `withdrawn`（回退）**），
   已改写为 RFC-0057 之前的 **I64 视图手工组装**（`sico.bytes.at` +
   `I64.shl`/`I64.bit_or`），`sico build --profile script-v0` **exit 0**、
   `g6_converter_pilot` 回 **13/13 绿**（原 `16 failed / 0 passed` 已消除）；
   **代价 = 能力回退**：重编码写盘 3 条测试退回 STEP-0635 §4 登记的 **blocked**
   （re-encode 仍为 typed refusal，因 v0 无 bytes→U64 读取器 / 无 I64→U64 转换），
   相对 RFC-0057 状态为回退、如实登记不粉饰。**夹具潜伏违约（同日发现并修正）**：
   `tests/end-to-end/script-ui-window.sico` 原把 button 句柄传给 `set_progress`、
   把 text 句柄 + 2×2 尺寸传给 `draw_image` ⇒ 确定性 `ScriptedUi` 对一切调用返回
   `Ok(true)` 而掩盖，改由生产后端以 typed 拒绝（`wrong-parent-kind` / `limit`）
   暴露；已修正、transcript 不变。证据标签：上述 24 条原为 `internal-fixture`，与
   `clean-room-consumer` 不可互换；后者现由 `real_backend` 两测单独承担。
   **结论：G1–G6 达成、G4 部分、G3 诚实降级，门 3（M17 显式审计）与门 6/7 未满足
   ⇒ 本门仍 NO-GO（owner 2026-11-29 裁决：只登记、不翻转），未翻转。**

   **2026-12-03 owner 裁决（STEP-0706 O3，不改写上文历史登记）**：门 5 的 G4 以门文本原文
   「receives a click routed to a node handle」为准，click 已达成；`select` 作为 `ui@1` 的
   v1.1 合同扩展，RFC-0052 Amendment A3 草案保留但不进入 v1.0。M25 §3 门 3 所称
   「native UI library mechanism」指 G1–G6 机制面，不受 M24 整体（门 3 roster / 门 6/7）
   NO-GO 牵连。v1.0 release notes 必须显式写出 `select` 在 v1.0 不产生。

   **2026-12-15 方向闭合（不改写上文历史登记）**：门 5 的残余——组件主/次按钮显式角色、
   键盘焦点/禁用状态、下拉框文本渲染与 `select` 事件、真双击桌面证据——已按 2026-12-14
   里程碑重定交棒 **M28 U1/U2**；M24 仍 NO-GO，本门不翻转。
6. Evidence labels stay distinct: `internal-fixture` for M17 corpora
   and refusal fixtures, `clean-room-consumer` for the pilot
   application; any external observation stays owner-gated and is not
   implied by this milestone.
7. Regression green over M0–M22 and every M23 change already landed at
   the M24 audit revision; explicit, separate verdicts for M17 gate 2,
   M17 gate 4/roster, the native UI library, the converter pilot and the
   later M18 portfolio addendum. M24 may close before M23; M25 reruns
   M0–M24 after both are complete.

The kickoff inventory, contracts, native UI library and converter pilot may
proceed in parallel with M22/M23. M17 overall GO is claimed only when all
its actual exit gates have evidence; a converter GO does not imply M17 GO.

## 4. Non-goals

- Model inference as a default dependency of deterministic vision.
- CAPTCHA, authentication, anti-cheat evasion or covert monitoring of
  any kind.
- Full-desktop capture, background keyboard, clipboard, credentials or
  arbitrary process control (M16 contract unchanged).
- macOS/Linux/Android capture/input claims without native evidence.
- External pilot recruitment or third-party adoption claims (owner-gated,
  remains outside this milestone).
- Retiring the Python oracle in 案例项目 before the corresponding Sico
  layer passes its own gate (AGENTS.md §6).
- Reviving the block-game automation pilot or the former
  capture→vision→solver→input chain inside this milestone (deleted by
  owner directive, 2026-09-22).

## 5. Risks

- Vision corpora stay fixture-pinned: generated fixtures pin
  resolution, theme and window state, and record drift behavior rather
  than hide it. No live application window is in the vision evidence
  path after the 2026-09-22 re-designation.
- Codec risk (pilot): JPEG decode/encode correctness and determinism
  are contract-pinned before implementation; untrusted-image bounds
  (dimension/pixel ceilings, memory/time budgets) must be typed, or the
  increment does not close.
- Accelerator availability on the evidence host: without an authorized
  accelerator, record a reference-only result and a named gate-2 deferral;
  do not record accelerated parity or M17 overall GO.

## 6. Evidence classes

`internal-fixture` and `clean-room-consumer` only. M17 corpora and
refusal fixtures are internal-fixture; the converter pilot is a
clean-room-consumer application on the evidence host; nothing in this
milestone constitutes external adoption or production deployment.

## 7. Kickoff requirement

First STEP is an inventory in the STEP-0129/0142 pattern: measure the
current image-vision@1 surface against roster needs, name the actual
accelerator/model evidence host or record the missing input, and probe
the Sico-native UI controls and JPEG↔PNG codec surface against the
converter. Freeze separate corpus plans for M17, the native renderer and
the converter before any new package or UI implementation lands. This
inventory may run while M22/M23 work continues.

## 8. Gate-by-gate work breakdown (refined 2026-09-22; no STEP numbers reserved)

Working labels for planning only; each gate keeps its §3 exit test as the
authoritative bar. Nothing here reserves a STEP identifier or widens a
capability contract.

### 8.1 M17 gate 2 — accelerator provider ADR

- ADR content: provider class and isolation home (smallest isolated
  adapter crate per the AGENTS.md §4 FFI rule; compiler and shared
  security cores stay free of platform-specific unsafe code);
  declare-only, least-privilege capability surface; versioned, default-deny
  activation.
- Tolerance contract: defined per output on the frozen image-vision@1
  corpus (grey8/threshold/occupancy/occupancy-mask) — per-pixel/absolute
  bounds plus an aggregate bound per fixture; the deterministic reference
  implementation remains the default path; acceleration is opt-in and
  declared, never a silent substitution.
- Evidence set: reference-vs-accelerated agreement table on the frozen
  corpus; crash and resource-exhaustion injection against the provider
  (typed limit+1 refusals, fail-closed, host survives without restart).
- Recorded deferral clause: if no accelerator is authorized on the evidence
  host, M17 gate 2 remains NO-GO/deferred. The reference path may be
  evidenced with the missing named hardware/provider input recorded.
  An ADR or reference-only corpus does not replace the real comparison
  required by §3 gate 1; M17 overall cannot flip GO on that basis.

### 8.2 M17 gate 4 — model/package provenance RFC

> Status 2026-09-25 (post 24-A): drafted —
> [`RFC-0051`](../rfc/RFC-0051-model-provenance-manifest-v0.md)
> (draft, owner acceptance required): closed manifest schema over the M7
> SHA-256 discipline, typed budget enforcement, five-item fixture
> evidence set; no live-model claim arises.

- Asset manifest schema: pinned digest algorithm, provenance fields,
  CPU/GPU/memory/time budget fields, versioned-package integration that
  extends the existing M7 digest discipline (no parallel trust path).
- Evidence set (a fixture model satisfies the gate): digest-verified load;
  typed refusals for bad digest, truncated and oversized assets
  (limit+1); budget enforcement refusals; cancellation mid-inference with
  a typed outcome and no orphaned work; malicious-asset refusal;
  provider-crash isolation without host restart.
- Model inference stays an explicit, budgeted, provenance-bound path;
  it never becomes a default dependency of deterministic vision (§4).

### 8.3 Roster packages — template match, grid, contour

- Per package: WIT surface under the versioned image-vision line;
  deterministic reference implementation; content-asserting corpus
  (byte-exact outputs on frozen inputs, including degenerate and limit+1
  inputs); consumers install through the M7 registry path with zero
  compiler/Runtime changes.
- The former tetris recognition-chain extension is deleted with the
  block-game pilot (owner directive, 2026-09-22); the roster packages
  close §3 gate 3 on their own corpora.

### 8.4 Format-converter pilot — work package (re-designated 2026-09-22)

> **Governance note (owner 2026-11-19):** the GUI format converter is now an
> **external project** (`案例项目/gui-converter/`, PRJ-0001, outside the repo),
> per the 2026-11-19 owner governance directive. It is **no longer an M24 §3
> exit gate** and does not gate M25. §3 gate 5 was re-designated to the
> **native UI library mechanism** (see §3 gate 5). The converter JPEG↔PNG
> requirement and its #3 JPEG external door (E2) are **withdrawn from M24**.
> The `image-codec@1` PNG half (STEP-0331) remains valid language-core/package
> work; the JPEG half is an external-project concern, not an M24 residual.
> This §8.4 work package is retained below as historical contract record for
> the external project.

Supersedes the deleted block-game loop mapping (former §8.4, deleted by
owner directive). The pilot is a first-party GUI format converter; the
work package maps each concern to its contract home:

| Concern | Home | Constraint |
|---|---|---|
| source selection | file open dialog over the existing file capability | user-selected paths, least-privilege, no default-deny bypass |
| conversion engine | versioned package and/or host provider surface | frozen by RFC before implementation; `image-vision@1` is deterministic pixel processing only (no codec I/O). `image-codec@1` now provides PNG decode/encode I/O (STEP-0331); the JPEG half remains a named external deferral (#3, offline JPEG codec crate unavailable) |
| presentation | Sico-language native UI library (§8.6.1) | pinned WinUI 3-like Fluent style, deterministic frames |
| persistence | file save dialog over the existing file capability | user-selected paths; typed save failures |
| refusal | typed outcomes end to end | no trap, hang, partial output or silent fallback |

- Increments: step 1 (§3 gate 5) converts JPEG ↔ PNG in both
  directions; further formats, options or batch features take their own
  RFC + STEP.
- Conversion-engine contract accepted (post 24-A):
  [`RFC-0050`](../rfc/RFC-0050-image-codec-jpeg-png-v0.md) + A1 (owner
  re-adjudication 2026-09-30; ADR-0019 compiled-core route accepted) freeze
  `sico:user/image-codec@1` — pure functions over the RFC-0041 BGRA8
  contract, accepted profiles and encoder settings frozen by name, byte-stable
  outputs, the §8.5 refusal surface typed end to end.
  **Status correction**: PNG bidirectional landed (STEP-0331, digest-pinned
  Rust core, runner content tests 5/5 green); the JPEG direction is a **named
  external deferral** (#3, offline JPEG codec crate + independent oracle
  unavailable — see STEP-0330 §4/Honest residuals). ⇒ §3 gate 5's step-1
  "JPEG ↔ PNG both directions" cannot be met on this host; PNG→PNG is not a
  meaningful converter increment.
- The first increment's scope is frozen by the codec contract (RFC):
  accepted JPEG/PNG profiles, output parameters, and determinism
  guarantees (PNG outputs byte-stable for fixed input; JPEG encoder
  settings frozen by the corpus).

#### 8.4.1 Repository split (STEP-0718)

> **Superseded (2026-12-15):** the cross-repo acceptance harness described below
> was removed from `sico` in `b852f4b` (Prism decoupling). The `g6_converter_pilot`
> runner test, `crates/sico-cli/tests/generate_pilot_packages.rs`, `SICO_PRISM_APP_DIR`
> and `tools/lib/resolve-prism-app-dir.ps1` no longer exist here; `tools/verify.ps1
> -Scope ui` now runs exactly five tests (`ui_guest_visible`,
> `ui_frame_determinism`, `ui_click_routing`, `ui_authority`, `ui_source`). Converter
> acceptance is owned and executed inside the sibling `Sico Prism` repository
> (`tools/run-app.ps1` + capture), with no reverse dependency from `sico` back into
> it. Everything that follows is retained as historical contract text only.

> The GUI project proper — the converter reference app (source, staged
> packages, lock, README) — has **moved out of this repository** into the
> sibling `Sico_Prism` repository (`../Sico_Prism`, STEP-0718). The
> app now lives at `../Sico_Prism/apps/converter`; this repo keeps
> no copy of the converter source (the `案例项目/gui-converter` directory is
> reduced to a pointer README).

- **Ownership split**: sico owns the language, the runner and the basic UI
  runtime (`sico:script/ui@1`, the Direct2D renderer, the image engine).
  The GUI project (reference apps, Prism design system, reference PNGs,
  acceptance) lives in `../Sico_Prism`.
- **Cross-repo path contract**: the end-to-end pilot
  (`runner/sico-runner/tests/g6_converter_pilot.rs`) and the package
  regenerator (`crates/sico-cli/tests/generate_pilot_packages.rs`) resolve
  the app through `SICO_PRISM_APP_DIR`, falling back to the sibling
  `../Sico_Prism/apps/converter` (or legacy `../Sico Prism/apps/converter`)
  next to the repository root; a missing app
  directory is a **loud failure** that names the path and requires the
  sibling Prism checkout — no silent skip. `tools/verify.ps1` and
  `tools/run-ci.ps1` both export `SICO_PRISM_APP_DIR` via
  `tools/lib/resolve-prism-app-dir.ps1` (resolving from the **main checkout**
  via `git rev-parse --git-common-dir`, so it is correct from a git worktree).
- **Evidence ownership**: ownership of the GUI project and its acceptance
  (the app plus the §8.5 fail-closed corpora) is owned by the Prism project
  from now on. This repo keeps the execution harness
  (`runner/sico-runner/tests/g6_converter_pilot.rs`, which resolves the app
  from the Prism path) and the evidence record
  (`docs/evidence/m24/g6-converter-pilot.json`); it does not duplicate the
  app, and no M24 §3 gate numbering changes.

### 8.5 Format-converter evidence contract (fail-closed corpora, enumerated once)

> **Superseded (2026-12-15):** the `runner/sico-runner/tests/g6_converter_pilot.rs`
> harness named below no longer exists in `sico` (removed in `b852f4b`). The nine
> enumerated cases below are retained as the `Sico_Prism` project's evidence
> contract; its acceptance is executed inside `Sico_Prism` (`tools/run-app.ps1`
> + capture). Nothing in this section is a live `sico` wiring claim.

> **Governance note (owner 2026-11-19):** this corpora contract now belongs to
> the **external project** (`案例项目/gui-converter/`, PRJ-0001), not to an M24
> exit gate. It is retained as the external project's evidence contract; it is
> **not** an M24 §3 gate-5 criterion. The nine enumerated cases below were
> exercised by `runner/sico-runner/tests/g6_converter_pilot.rs` (16/16 green,
> PNG↔PNG) as `clean-room-consumer` evidence for the external project; the
> JPEG-profile half and JPEG↔PNG both-directions are external-project concerns
> (former E2), **withdrawn from M24**.

Supersedes the deleted block-game error-injection corpus (former §8.5).
Enumerated once so the exit audit can check it line by line, all typed:
bad magic / wrong signature; truncated file; trailing data; oversized
dimensions or pixel count (declared limit+1); unsupported color types or
JPEG profiles pinned by the corpus; cancellation mid-conversion (typed
outcome, no orphaned partial output); save-path failure (unwritable or
refused); repeat conversion of the same input (byte-stable output);
long-run batch sampling at declared intervals. Every case produces a
typed outcome; none may trap, hang, write a partial file or fall back
silently.

### 8.6 Owner-directed pilot re-designation (2026-09-22; STEP-0257/0258)

Two same-day owner directives re-shaped the pilot:

1. 「方块游戏pilot改为GUI和原生界面库（风格类似winui3）」 clarified by
   「原生界面库是sico语言原生界面库」: the pilot GUI is built with a
   Sico-language native UI library styled like WinUI 3 (Fluent) — not a
   third-party or web toolkit (STEP-0257).
2. 「方块游戏pilot目标删除，改为带GUI界面的格式转换器，第一步可以先实现
   图片格式互相转换，例如jpg互转png」: the block-game pilot target is
   deleted; the pilot is the GUI format converter (STEP-0258).

Beyond the re-designation itself, no §3 gate numbering, no evidence
class and no capability contract changes; no STEP number is reserved.

#### 8.6.1 Sico-language native UI library (prerequisite workstream)

> Status 2026-11-07 (post STEP-0338 / STEP-0577 / STEP-0581, audited by
> STEP-0589): contracts **accepted** (owner directive 2026-09-30「完整完成M22-M26」,
> STEP-0323 — source side
> [`RFC-0052`](../rfc/RFC-0052-native-ui-source-binding-v0.md)+A1 re-homed
> to the `sico:script/ui@1.0.0` host-provider face; renderer side
> [`ADR-0018`](../adr/ADR-0018-native-renderer-fluent-subset-v0.md)
> Direct2D+DirectWrite Fluent-token subset, isolated adapter crate, frame
> determinism, default-deny UI authority). **Four implementation slices have
> landed**:
> ① STEP-0338 —
> `crates/sico-ui-renderer-d2d`: frozen Fluent token table
> (`fluent-subset-v0`) + deterministic offscreen frame corpus (4 scenes,
> SHA-256 pinned, identical across two processes, 5/5 green);
> ② STEP-0577 — OS
> window shell + event pump (`shell/win.rs` platform unsafe isolated per
> ADR-0018 §1) + platform-neutral frozen **event** corpus, with a real-window
> smoke test opt-in via `#[ignore]` for headless sessions (17 passed / 0
> failed / 1 ignored; STEP-0338's four frozen frame digests unchanged);
> ③ STEP-0581 —
> runner-side `ui@1` wired to a **real** window backend
> (`WindowedUiBackend`: window shell kept on a dedicated worker thread
> because a Win32 window is thread-affine and `WindowShell` is `!Send`,
> while the runner's `UiRenderer` requires `Send + Sync` ⇒ request/reply
> channel, **zero `unsafe impl`**), default-deny semantics unchanged (no
> grant ⇒ typed `authority-denied`, renderer never touched; no backend ⇒
> `ui@1` not advertised); ④ `STEP-0585` — FFI invariant hardening from the
> STEP-0577 independent safety review (explicit `!Send`/`!Sync` marker plus
> compile-time negative constraint) and **explicit registration of the
> `click`/`select` event gap** (`ui.wit` does define `click(ui-handle)` /
> `select(ui-selection)`; the missing piece was point→handle hit testing,
> because the renderer had no layout yet — a coordinate click must not be
> silently dropped); ⑤ `STEP-0591` — guest-level evidence for **G2/G3**
> (`ui_guest_visible.rs`: guest `window()` observes its handle; guest `run()`
> then host read-back is byte-identical to an independent offscreen frame;
> guest `poll-event` delivers `closed` after a host `WM_CLOSE`); ⑥
> `STEP-0592` — renderer-side **layout + point→handle hit testing**
> (`layout.rs`, pure computation, metrics taken only from the frozen token
> table, frozen layout/hit corpus; the STEP-0338 frame digests and the
> STEP-0577 event digests stay **byte-identical**); ⑦ `STEP-0593` — the
> runner's wasm **table budget** for the M7 registry path (`tables()` was
> hard-coded to `0`, so every ADR-0019 class-b package core — which defines
> one funcref table — was refused before the guest ran; the ceiling now
> scales with the prepared package count, the same shape as
> `instances()`/`memories()`), which closes the **registry-consumption half
> of gate 3** (11/11 green, byte-exact against the frozen corpora) without
> flipping gate 3 as a whole.
> Evidence class = **internal-fixture / runtime-verified renderer-frame,
> window-shell, runner-wiring and guest-level UI**; **no §3 gate moved**.
> **Guest-visible UI is NOT yet achieved**: per the acceptance criteria
> fixed in
> STEP-0590
> (G1∧G2∧G3∧G4∧G5∧G6), **G1** (a guest `window()` call creates a real
> OS window and observes its handle) and **G2**/**G3** are met **in a
> narrowed sense** — G2 as *guest triggers + host read-back verifies*
> (`ui@1` has **no frame read-back channel**, a recorded contract gap) and
> G3 as *guest observes `closed` after a host-initiated close* (`ui@1` has
> **no guest-visible `close`**, another recorded contract gap); **G5**
> (guest-level frame determinism) is met in a narrowed sense (STEP-0595:
> N=6 independent generations, byte-identical, anchored to the frozen
> `text` scene digest, cross-process consistent — single platform / tree /
> token set). **Two layout systems currently coexist** (STEP-0592): the
> **hit grid** (token-derived extents, deterministic across machines, which
> `route_click_event` resolves against) and the **rendered visual grid**
> (DirectWrite text plus 0x0 container cells) may **diverge** — a click that
> resolves to a node on the hit grid may not visually sit on that node, and
> vice versa. **Unifying them requires switching the render path, which
> changes the frame bytes and therefore requires re-freezing the frame
> corpus** (the four frozen frame SHA-256 values from STEP-0338 plus a
> `TOKEN_SET_VERSION` bump) — an owner-authorized audit action, recorded as
> a known limitation, not a defect in any single gate. **G4 splits into two
> sub-items** (STEP-0599): **G4a
> `click(handle)` is met** (STEP-0597 — the production routing seam
> `route_click_event` resolves the deepest hit; `Node(root)` yields the
> root handle only when no child rectangle covers the point; `Miss` is
> skipped and counted; the coordinate is injected by the host, so the OS
> `WM_LBUTTONDOWN`→`translate` step — a pure deterministic mapping covered
> by the frozen event corpus — is the only bypass), while **G4b `select`
> is NOT deliverable and is a contract/model gap, not an implementation
> gap** (the dropdown carries `options`, so the index domain exists, but
> the model has no selected-state field, no op can set a selection, there
> is no per-option hit geometry and the shell produces no select event —
> so a guest polling `poll-event` can never see `select`); the three
> candidate resolutions (contract narrowing now / model extension later /
> host-side select event) were drafted as
> [`RFC-0052-A3`](../rfc/RFC-0052-amendment-A3-ui-selection-model.md)
> (owner decision pending); **the owner adjudicated
> RFC-0052-A3 = A1 (narrow the contract) on 2026-11-07** — `select` is
> narrowed as **declared-but-not-produced** in `ui@1` (a documentation-only
> honesty narrowing; no WIT/source/test change, the `select` discriminant
> stays in the WIT), with **A2 (model extension) / A3 (host-side select
> event) not taken and deferred**. **G4b `select` remains NOT delivered** —
> this is the honest record of the accepted narrowing, **not a gate flip**. **G6** (clean-room pilot application)
> is out of scope, so the capability may **not** yet be claimed. `run()`/`closed`
> are exercised through the production backend
> handle in e2e and **also** by guest-level fixtures (STEP-0591); file
> dialogs and the
> pilot application are **not** done. The recorded "#4 Direct2D is
> unavailable on this host" premise was **measured to be false** (see> STEP-0338 §3: `windows-sys` carries no Direct2D/DirectWrite at all; the
> usable binding is the full `windows` crate pinned at 0.52 so the prebuilt
> merged import library is used and no `dlltool`/`as` toolchain is needed).
> **M24 overall remains NO-GO on this host** (exit audit
> [`m24-exit-audit-2026-11-07`](../reports/m24-exit-audit-2026-11-07.md),
> STEP-0589: gates 1/4/5/7 NO-GO, gate 2 and gate 3's registry half
> "in-flight, to be refreshed", gate 6 GO as a discipline).

Today the M5 desktop host UI is a strict companion model with no
compiler-facing Sico binding (recorded in the 案例项目 README), and M15's
compiler-facing UI binding track is Web-scoped with M15 GO for that scope.
The directives therefore register a new surface, anchored on the
AGENT_GOAL desktop-host item 「最小 UI WIT/SDK」:

- Source side: a compiler-facing UI vocabulary authored in Sico source —
  window, layout panels, text, button, dropdown/selection, file open/save
  dialogs, image preview, progress indication, and pointer/click events —
  exposed through the versioned package/user-WIT surface of the RFC-0039
  modules/imports line, composed with the existing capability primitives
  (explicit, least-privilege, default-deny UI authority; no new trust
  path).
- Host side: the native desktop host renders the controls with a pinned
  WinUI 3-like Fluent style (typography, geometry, accent system, pinned
  color scheme). The renderer architecture is frozen by an ADR before
  implementation, honoring the AGENTS.md §4 boundaries: `sico` owns
  checking/compilation and never platform implementations; the desktop
  host owns the platform rendering; no web/webview path substitutes for
  the native library.
- Determinism contract (the corpus-facing property): fixed client size,
  pinned color scheme, no timers, animations or environment-dependent
  drawing in the conversion-relevant regions — every frame is a pure
  function of UI state.
- Contract-first discipline: an RFC freezes the source-level binding
  surface and typed refusals, and the ADR freezes the renderer
  architecture, before any implementation STEP (AGENTS.md §3). Scheduling
  is independent of the M17 gate order; the §7 kickoff inventory still
  precedes any new vision package.
- Honest scoping: this is new language/platform surface, not a claim that
  any UI binding exists today. Nothing in this workstream changes M15's
  GO state or Web scope, and no implementation claim is made until its
  own STEP lands with evidence.
- Dependent consumer (owner directive 2026-09-24): the M26 GUI PDF tool
  (M26 plan, STEP-0263) is authored over this library; the M26 kickoff
  inventory measures this surface against the PDF tool's control needs
  (file open/save dialogs, page list, metadata view, rotate/merge
  actions, progress), and any measured gap is closed in this workstream
  under its existing contract-first discipline before the M26 GUI gate
  starts. This cross-reference changes no M24 gate numbering, evidence
  class or capability contract, and reserves no STEP number.

#### 8.6.2 First-party GUI pilot target app

- The pilot application is the GUI format converter: pick image files,
  convert between JPEG and PNG (first increment), save the results.
  Authored in Sico over the UI library (§8.6.1); the conversion engine
  rides the §8.4 package/provider surface (RFC-first).
- Untrusted-input discipline (AGENTS.md §7): decoded sizes bounded,
  typed refusals per §8.5, budgets enforced, no partial outputs.
- Bounded exit test (its own STEP when scheduled): the app builds and
  runs on the Windows evidence host authored in Sico over the UI
  library; the Fluent-styled UI renders; the frozen conversion corpus
  produces byte-stable outputs; the §8.5 refusal corpus fails closed.
  Evidence class `clean-room-consumer` (§6).
- Deleted-content note: the former block-game target, its game-window
  binding design (exact title + owning-process identity), the former
  §8.4 loop mapping and the former §8.5 automation error-injection
  corpus are deleted (owner directive, 2026-09-22). M16 real-loop
  evidence stands at its M16 GO level (STEP-0159) and is not extended.
