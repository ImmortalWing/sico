# M24 gate 5 — G6 evidence attribution & wording diagnosis (2026-11-20)

> 只读诊断。未修改任何门裁决文档、未翻门、未碰产品代码。
> 背景：`docs/reports/m0-m24-omission-audit-2026-11-20.md` §3 M24-1 提出 gate 5 的 G6 证据路径疑点；本文件逐条核实并给出精确结论与建议。

## 1. 结论摘要

审计 M24-1 的两条指控**部分成立、需精确化**：

| 指控 | 核实结果 |
|---|---|
| G6 用 ScriptedUi 模拟后端 + 隐藏窗口 + 注入坐标，却称"真实窗口 build/run" | **成立**：v4 :77 的"真实窗口 build/run"措辞与 pilot 实际证据不符（模拟后端）。 |
| 用已划为外部项目的 pilot 反作语言核心门证据，归属自相矛盾 | **成立**：v4 :74 划 PRJ-0001 出 M24 §3 门，v4 :77 又用其 pilot 跑绿作 gate 5 GO 的 G6 依据。 |
| gate 5 GO 整体无真实执行证据 | **不成立**：G1–G5 的支撑测试（`ui_guest_visible` 7/7、`ui_click_routing` 4/4、`ui_frame_determinism` 4/4）确实包装**生产 `WindowedUiBackend` + 真 OS 窗口**运行，是真实执行。GO 的核心证据在 G1–G5，不在 G6。 |

因此这是**证据措辞与归属的诚实性问题**，不是"gate 5 无证据的虚假 GO"。修复应在文档层订正 G6 的措辞与归属，不动 gate 5 裁决本身。

## 2. 逐条证据

### 2.1 G6 pilot 的真实执行形态（模拟，非真窗口）

`runner/sico-runner/tests/g6_converter_pilot.rs:1-23`（亲自复核）：

- 注释明写 "runs the emitted Component through the real [`Runner`] against a
  **deterministic [`ScriptedUi`] backend, a [`ScriptedPicker`] backend**"；
- "The **Direct2D frame + OS window shell and the native Win32 dialog remain
  named residuals** (ADR-0018 #4, RFC-0055 §7)";
- 编译链是真的（`sico_cli::run` → IR → codegen → Component → runner），guest
  逻辑真的跑，但**窗口/对话框/鼠标那一维是脚本模拟**。

`docs/evidence/m24/g6-converter-pilot.json:65`（亲自复核）自己写：

```
"not-claimed": "no M24 §3 gate flip from this project alone; gate 5 stays NO-GO pending E2 (…)"
```

这与 v4 :77 把 G6 列进 gate 5 GO 的执行证据、并称"真实窗口 build/run"直接冲突——
**证据 JSON 自己否认了门翻转效力**。

### 2.2 G1–G5 是真窗口执行（审计需澄清的一点）

亲自复核三个测试源码：

- `ui_guest_visible.rs:12,18,53,102-115,1007`：包装 `WindowedUiBackend`（生产 D2D
  后端）+ `ReadbackBackend` 回读，真 OS 窗口，注释明确的真实 runner 执行。
- `ui_click_routing.rs:9,23-24,50-53,101-119,1018`：生产 `WindowedUiBackend` +
  `route_click_event` 对真树 + 活客户端尺寸路由。
- `ui_frame_determinism.rs:10,22,55,113-117`：生产后端 + 真 OS 窗口 + 跨进程 digest。

所以 v4 :13-14 "窗口在 MSVC 与 GNU 下同为真实 OS 窗口"、gate 5 GO 的
G1–G5 主体证据是**诚实且成立的**。指控"整个 gate 5 无真窗口证据"不成立。

### 2.3 归属矛盾（成立）

- v4 :74：owner 2026-11-19 治理裁决把 GUI 格式转换器划为外部项目
  （`案例项目/gui-converter/`，PRJ-0001，仓库外），**"不再是 M24 §3 出口门"**。
- v4 :77：同一文档又把 PRJ-0001 的 `g6_converter_pilot` 16/16 列为 gate 5 GO
  的 G6 证据。
- 同一份门裁决文档内，一个项目既"不是出口门"又被用作"门的 GO 证据"——
  归属口径需统一。

## 3. 建议（文档层订正，不动门裁决）

1. **订正 v4 :77 的 G6 措辞**：把"clean-room-consumer guest UI 能力（真实窗口
   build/run）"改为"clean-room-consumer guest UI 逻辑（ScriptedUi/ScriptedPicker
   确定性模拟后端，hidden window，host-injected click；窗口壳/原生对话框/OEM
   鼠标为 named residual）"。即诚实标注为 **guest 逻辑执行证据 + 后端模拟**，
   不冒充真实窗口执行。
2. **统一归属**：二选一——
   (a) 明确"PRJ-0001 pilot 仅作语言核心 UI 库的 clean-room consumer 兼容性
   佐证，非 gate 5 的判定证据；gate 5 GO 由 G1–G5 真窗口执行证据独立支撑"；或
   (b) 若坚持把 pilot 列为 G6 判定证据，则需解释为何一个已划出 M24 §3 门的
   外部项目可反向决定语言核心门的 GO，并与 `g6-converter-pilot.json:65`
   的 not-claimed 对齐。推荐 (a)。
3. **同步 `docs/evidence/m24/g6-converter-pilot.json`**：若采用 (a)，其
   `not-claimed` 已正确，无需改；只需在 v4 引用处对齐该口径。
4. **不改 gate 5 裁决**：G1–G5 有真实生产后端执行证据，owner 已裁决 gate 5
   重定为 UI 库机制。本文档不建议撤销 GO，只建议订正 G6 一项的措辞与归属。

## 4. 边界

- 未修改 v4 门裁决文档（历史裁决 + 可能并发占用），订正由 owner 或后续有界
  STEP 执行。
- 本诊断与 M14/RFC-0059 独立，互不阻塞。
- M24 整体仍 NO-GO（唯一活动门 gate 7 E4 独立 CI dispatch，owner 手动）——
  本诊断不改变这一总裁决。
