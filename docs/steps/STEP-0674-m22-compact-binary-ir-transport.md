# STEP-0674: M22 紧凑二进制 IR 传输接入 guest 编译器（解除 8 MiB 通道墙）

> - status: implementation + local verification complete；**未翻任何门，M22 overall 仍 NO-GO**
> - date: 2026-11-30
> - evidence: `internal-fixture`（Windows x64 / 真实 runner / 真实组件校验器 wasmparser 0.253.0）
> - gates: 未翻任何门；M22 门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO 不变

## 1. 背景

STEP-0639 实测：`parser.sico:scalar_ir` 的 canonical IR = 9,102,533 B（8.68 MiB）**> `MAX_CHANNEL_BYTES` 8 MiB**（超 8.5%），owner D-B 已裁不上调通道 ⇒ 组件轴在该模块上**物理不可测**，option-C 立项提案即「紧凑 IR 传输」。2026-11-28 owner 路径修剪后，主线第一项明确为「优先接入 `sico-ir::binary` 紧凑二进制 IR 传输（解除 8 MiB 通道墙）」（`docs/STATUS.md` §下一步）。

本步做该接入：guest 侧解码 binary IR v1 → 重建**结构等价**的 canonical JSON → 既有 `cgs_*` 发射路径零改动（Option A 设计，见 [`M22 计划`](../plans/M22-compiler-self-host.md)）。

## 2. 落地内容

| 面 | 改动 | 规模 |
|---|---|---|
| `selfhost/codegen.sico` | 新增 `cg_b_*` binary IR v1 转码器族（uleb/sleb/u16/u32/u64、byte、const_bytes、const_int、string、pattern、operation、terminator、record/enum/type、import 表、task-scope 表、module 顶层）+ 入口 `binary_to_canonical_json`（`:11055`） | **+2006 / -0**（纯新增，零删除，冻结段不动） |
| `runner/sico-runner/tests/selfhost_compiler.rs` | `guest_emission` 拆出字节注入面 `guest_emission_bytes(&[u8])`（同一生产注入组件，只改 stdin 字节源）；`GuestEmission` 加 `PartialEq`；新增 `sico_compiler_probes_binary_ir_transport_viability` | +212 / -4 |

**单写方纪律**：本步只写 `selfhost/codegen.sico`（未动 `selfhost/parser.sico`）；未动冻结语料、七门定义、ADR-0015、任何限额。

**宿主侧依赖（2026-11-30 补记）**：本步新增的转码器族在 `selfhost/codegen.sico` 的 **3 处**（`:9150`、`:9162`、`:10565`）调用 `sico.u64.from_i64`，把 `sico.bytes.at` 的 I64 结果当作 U64 参与 ULEB/SLEB 算术。该 intrinsic 的宿主侧接线**不在本步提交内**，而是紧随其后的独立提交（`sico-ir::intrinsic_signature`、`sico-semantics::infer_stdlib_call`、`sico-codegen-wasm` 的 `helper_signature` 与 `emit_intrinsic` 各一处）。`313a827`（本步）与那笔必须**同时在场**才能编译；缺后者时 guest 源以 `E2031 unresolved call target sico.u64.from_i64` 类型化拒绝。该 intrinsic 是 I64→U64 **位模式直通**（wasm 层同为 i64，`emit_intrinsic` 只做 `LocalGet`/`LocalSet`，无 helper、无重分配），不新增语义、不放宽任何授权，且**不复活已撤回的 RFC-0057**（`sico.bytes.le_u64` 仍不存在）。

## 3. 根因发现：`sico.json.quote` 发射非法 wasm（真缺陷，已登记 deferred）

转码器首次接入后，生产组件构建失败：

```
wasm[0]::function[318]: WebAssembly translation error: Invalid input WebAssembly code at
offset 371827: type mismatch: values remaining on stack at end of block
```

证据链（全部本轮实测）：

1. 自写校验器 `/tmp/wdump`（wasmparser 0.253.0）验生产组件的核心模块 → `VALIDATE FAIL funcs=329 (offset 371464 -> wasm fn[318])`；
2. 逐个 stub 44 个新增 `cg_b_*` 函数二分 → **只有 stub `cg_b_string` 时转 `VALIDATE OK funcs=328`**，函数数 329→328 证明触发者是**按调用点发射的 intrinsic helper**；
3. 两个隔离探针：`sico.bytes.is_utf8` → `VALIDATE OK funcs=5`；`sico.json.quote("hi")` → **`VALIDATE FAIL (offset 1026 -> wasm fn[4])`，错误文案与生产完全一致**；
4. `grep` 确认 `sico.json.quote` 是冻结 codegen 侧的**首次真实调用**（`crates/*` 内仅 1 处且是注释），而 `sico.bytes.slice`/`sico.bytes.utf8_decode`/`sico.bytes.is_utf8` 均为真实调用且校验通过。

**结论**：`emit_quote`（`crates/sico-codegen-wasm/src/json.rs:463`）会发射栈不平衡的 wasm 函数。修它必须改冻结 oracle `crates/*`，本步纪律禁止 ⇒ **登记为 deferred 缺口**（见 §5.3），本步改为**在 guest 侧避开该 intrinsic**。

**规避实现**（`:10546`–`:10610`，逐字对齐 `emit_quote` 的字节规则）：

- `cg_b_json_quote(text)`：按**字符**遍历（`sico.text.length` / `sico.text.char_at`），对每个标量取 `sico.text.encode` 的首字节做判定，`"` → `\"`、`\` → `\\`、0x08/0x09/0x0A/0x0C/0x0D → 短转义、其余 <0x20 → `\u00XX`（小写 hex，复用 `cg_hex_digit`）、其余原样透传。按字符遍历保证多字节 UTF-8 标量整体透传，与 `emit_quote` 的**按字节**透传逐字等价（多字节首字节 ≥ 0x80 ≥ 0x20 且非 0x22/0x5C，故逐字节原样）。
- `cg_b_ctrl_escape(byte)`：`\b`/`\t`/`\n`/`\f`/`\r` 与 `\u00XX` 两路。

**语言约束（实测得到，非推断）**：Sico 字符串字面量只接受转义 `"` `\` `n` `r` `t` `0`（`crates/sico-lexer/src/lib.rs:288`），故 `\b`/`\f`/`\u00` 等**不能写字面量**，一律用 `sico.text.concat("\\", "b")` 拼出；实测 `sico.text.replace` 只在类型表与语义检查器登记、**无 codegen 发射实现**（会像 `sico.bytes.le_u64` 一样 E2031），故不走 replace 路线。

## 4. 验证证据

| 证据 | 实测值 |
|---|---|
| 组件核心模块校验（wasmparser 0.253.0） | `VALIDATE OK funcs=331 (slice [363..390930))` |
| 转码器逐字节对拍 `next_index` | `transcoder_ok name=next_index decoded_json_bytes=1875`（与 `canonical_json` 全等） |
| 生产注入路径 JSON↔binary 一致性 | `transport_ok name=next_index` |
| 8 MiB 墙绕行 | `oversized_json_bypass name=scalar_ir json_bytes=12077903 binary_bytes=1225734 ratio=9.85`（JSON 11.5 MiB **超墙**，binary 1.17 MiB **入墙**） |
| **真 Component 级 parity** | `component_ok json_bytes=15296 binary_bytes=1532 component_hex_bytes=8848`：同一 IR 经 canonical JSON 与 binary IR v1 两条路径注入**生产**组件，guest 发射的组件 hex **逐字节相同**（stream passthrough 模块，`tests/end-to-end/script-stream-passthrough.sico`） |
| 本片探针测试结论 | `test result: ok. 1 passed; 0 failed; 301 filtered out` |

### 4.1 全量套件与 STEP-0673 七族状态（`--test-threads=1`，200 s）

```
test result: FAILED. 286 passed; 1 failed; 15 ignored   (296 filtered: 本步新增探针为 ignored)
thread 'sico_compiler_reproduces_the_frozen_match_site_ledger' panicked at tests\selfhost_compiler.rs:11254:9
```

**唯一失败 = MS-001 账本**（§5.1，计数断言 473 已过、败在站点枚举比对），无其他回归。

**STEP-0673 §2 登记的六族已单独复跑全绿（6 passed / 0 failed，110 s）**：

| 族 | 测试 | 状态 |
|---|---|---|
| C | `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly` | **ok** |
| C | `sico_guest_arena_accommodates_full_parser_selfhost_input` | **ok** |
| A | `sico_compiler_lowers_nested_stream_calls_component_byte_exactly` | **ok** |
| A | `sico_compiler_lowers_nested_stream_pump_and_close_calls_byte_exactly` | **ok** |
| B | `sico_compiler_lowers_stream_close_boolean_matches_byte_exactly` | **ok** |
| D | `the_t2_g3_operator_operand_gap_is_measured_and_attributed` | **ok** |

**归属诚实说明**：本步只写 `selfhost/codegen.sico`（未动 `parser.sico`），而 STEP-0673 定位的 A/B/C/D 族阻塞点（`gw_equality_operand_shape`、`construct_field_value_ir:14682` 等）全在 `parser.sico` ⇒ **本步的改动不足以解释这六族转绿**；转绿应来自本阶段更早轮次（`selfhost_compiler.rs` 与本阶段台账/转码器工作）的既有改动。此处只登记**当前实测状态**（286/1/15 + 六族复跑全绿），**不冒领归因**；若要精确到某一轮，需以二分逐轮复跑（本片未做）。

## 5. 诚实收窄

### 5.1 MS-001 match-site 账本重冻结（阻塞项，未在本步收口）

本步新增的 `cg_b_*` 转码器含 5 个 `match U64.checked_add` 候选站（`cg_b_uleb`/`cg_b_sleb`/`cg_b_u16`/`cg_b_const_bytes`×2），使 `tools/census-m22-match-sites.py` 的源站数由 HEAD 的 473 增至 **503**；`--check` ⇒ `CENSUS_MISMATCH expected=473 actual=503`（exit 1）。

**关键判读（实测）**：503 站中 **18 个新站在 `parser.sico` 且本步未改该文件** ⇒ **账本在 HEAD 即已漂移**（属 STEP-0669/0673 登记的 MS-001 待办，非本步引入）；本步只贡献 5 站（`codegen.sico`）。真重冻结需 STEP-0648 并行测量驱动器全量实测 + `census --update` + `EXPECTED_SITES` 同步，**未在本步静默执行**；`selfhost/match-component-coverage-v1.json` 已还原到 HEAD 的干净 473 站表（工作树先前那份是 `--update` 跑坏的**残缺表**：`rule` 声称 498 站、实际仅 122 条记录，自相矛盾），固件侧两处计数断言已同步回 473。

### 5.2 `scalar_ir` 超大档只做比值测量

其 11.5 MiB canonical JSON 无法经 guest 有界 stdout 回吐（`Trap("stdout exceeds 8 MiB")`），其**发射产物** hex 亦超 harness 输出上限 ⇒ 该档只断言 binary ≤ 8 MiB 并打印比值，不做 echo 对拍与 emission 对拍。**Component 级 parity 由 §4 的 stream passthrough 档承担**（15,296 B JSON / 1,532 B binary → 8,848 B 组件 hex 逐字节相同），非空验证。

### 5.3 `sico.json.quote` 缺陷登记（deferred）

发射非法 wasm（§3），**修它须动冻结 `crates/*` oracle**，本步纪律禁止 ⇒ 记为 deferred 缺口，不在本步粉饰为已修；guest 侧以 `cg_b_json_quote` 绕过，行为与 `emit_quote` 的字节规则**逐字对齐**（§3）。若后续裁决授权改 oracle，该 intrinsic 应补一个组件级校验回归。

### 5.4 其余边界

- **malformed IR 形状仍走 JSON 注入**：binary 编码器只对良构 `Module` 工作，注入测试的 malformed 形状必须保留 `serde_json` 直接序列化路径（`injected_ir` 注释语义不变）；
- **生产驱动尚未按尺寸自动改道**：本步证明了**能力 + 通道**（同一生产组件可吃 binary 字节），但 `sico-app`/`sico-cli` 侧「JSON 将超 8 MiB 时改用 binary」的自动选择**未接入**，属下一切片；
- **已跑** `selfhost_compiler` 全量（`--test-threads=1`，200 s）：286 passed / 1 failed（仅 MS-001）/ 15 ignored，见 §4.1；
- **未跑** 全 workspace（`cargo test --workspace`）、出口电池（`tools/validate-m22-s5.ps1`）、独立 CI、根 workspace fmt/clippy；`match-site-census` 电池步骤按 §5.1 预期红；
- 仅 `internal-fixture` 证据；**未翻任何门，M22 overall 仍 NO-GO**。

## 6. 复现

```powershell
# 1) guest 组件核心模块校验（build 不做校验，须配独立校验器）
sico.exe build --profile script-v0 --output component.wasm inject_echo.sico
wdump.exe component.wasm        # 期望 VALIDATE OK funcs=331

# 2) 转码器对拍 + 传输 parity + 8 MiB 墙绕行 + 组件级 parity
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml `
  --test selfhost_compiler -- --ignored --exact sico_compiler_probes_binary_ir_transport_viability --nocapture
# 期望: transcoder_ok / transport_ok / oversized_json_bypass / component_ok / transcoder_all_ok

# 3) match-site 账本漂移面（§5.1）
python tools/census-m22-match-sites.py --check
# 当前: CENSUS_MISMATCH expected=473 actual=503（MS-001 待办）
```