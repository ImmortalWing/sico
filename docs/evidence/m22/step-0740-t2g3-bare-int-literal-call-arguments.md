# STEP-0740（M39 / T2-g3）— 裸整数字面量 call-operand 缺口：修好并归因，但 parity 重测证明本次改动不移动任何一行

日期：2026-12-16。分支：`feat/t2g3-bare-int-literal-call-arguments-clo`（基 `dev`，工作树 `wt-39`）。
范围：`selfhost/parser.sico`（单写者）、`runner/sico-runner/tests/selfhost_parser.rs`、本文档。未触碰 `selfhost/codegen.sico`、冻结语料 `selfhost/script-build-corpus-v0.json`、冻结 parity 报告 `selfhost/w3b-semantic-parity-v1.json`、任何门数值。

## 0. 结论摘要

- **缺口真实存在且已修**：裸整型/裸布尔单 token user-call 实参此前落穿分类器到 `ERR:E-SH-IR-CALL-ARGUMENT`，与 Rust oracle 不一致。现 guest 输出与 oracle 逐字节一致。
- **缺口在两个函数，不是 mission 点名的那一个**：pinned source 实际路径走 `straight_environment_operand_pack`（本 STEP 加 Arm B）；mission 点名的 `stc_call_operand_packed`（Arm A）是同型缺口但 pinned source 走不到它。**per-arm revert-red 判定（§4）：Arm B 对 pinned 输入必要且充分；Arm A 覆盖 concat-嵌套形式，现由它自己的回归测试钉住。**
- **权威 parity 重测证明本次改动移动 0 行**：`w3b_measure_accepted_corpus_semantic_parity` 全量 42 行，HEAD 与 ARMED 在 `component_parity` / `guest_validator_status` / `semantic_status` / `guest_error` 四轴上**逐行完全相同**（diff 0/42）。因此 **`w3b-semantic-parity-v1.json` 无任何证据支持的行可 re-freeze**，本片不改动该文件。
- **冻结 JSON 相对 HEAD 已陈旧 12 行**（预存，与本次改动无关）：6 行 verdict 已从 `guest-unavailable` 变为 `equal`，6 行仅 `guest_error` 文本漂移。这是独立的维护缺口，本片不改，记为 finding（§7）。
- **代理判据不可信**：`parser_driver.sico` 的 `--emit-ir` 与权威管线（`compiler.sico`）判定相左（§5.1）。本片所有 parity 结论只用后者。

## 1. 复现（任务 1）

工具链：`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu`。`runner/sico-runner` 为独立 Cargo workspace。

缺口输入（pinned 测试两个 source）：

```
function choose(value: Int, ready: Bool, label: Text) returns Text: ... let third = choose(7, ready, second)
function add(left: Int, right: Int) returns Int: ... let base = 7
                                                      let total = add(base, 35)
```

HEAD 行为：guest 返回 `Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-ARGUMENT" }`，而 Rust oracle（`lower_core` + `canonical_json`）接受并 lower。即 oracle 把单个 `Integer` / `True` / `False` token 降到 `const_int` / `const_bool`，guest 分类器只认 param / local / string / `U64.literal(n)`，裸量数落穿为空串后整条 call 被拒。

## 2. 根因定位（两个缺口，方法）

方法：给 `parser.sico` 全部 106 个 `return "ERR:E-SH-IR-CALL-ARGUMENT"` 站点加行号 marker（`#M<行号>`），跑探针记录命中站点，再定位该站点的 enclosing function。marker 只改返回值文本，不改控制流，故为纯定位手段。

结果（HEAD，`parser_driver` 探针）：pinned source 的拒绝站点落在 `straight_environment_operand_pack`（`fixed_literal_argument` 返回空串之后），**不是** `stc_call_operand_packed`。`stc_call_operand_packed` 只被 `straight_text_concat_packed` 与自身递归调用，pinned source 到不了那里。两处是同型缺口（分类器不接受裸量数），故两臂都加；各自的必要性经 §4 per-arm revert-red 分别钉住。

## 3. 修复（任务 2/3）

`selfhost/parser.sico`，两臂，共 +139/−107 行（含注释与既有分支的等价重排）：

- **Arm A — `stc_call_operand_packed`（武装版 13144–13253）**：`constant_argument_kind(scco_atom)` 为 `int`/`bool` 且实参段恰为该单 token（`next_index(scco_arg, scco_words_len) == scco_end`）时，按 `scalar_const_instruction_json` 发 `const_int` / `const_bool` 指令。段更长的输入（如 `7 + 1`）不进入此臂，保留既有拒绝。
- **Arm B — `straight_environment_operand_pack`（武装版 25994–26016）**：`is_canonical_magnitude(seop_atom)` 为真时，用词元真实 span（`word_span_offset` + `sico.bytes.length(sico.text.encode(...))`，U64 溢出走既有 `ERR:E-SH-IR-RANGE`）发 `const_int`，并返回 `"<base>\n1\n<instr>"` 打包串。

**归因（经 per-arm revert-red，见 §4）：Arm B 对 pinned 输入必要且充分，Arm A 覆盖 concat-嵌套形式。** 两个 pinned source（`choose(7, ready, second)`、`add(base, 35)`）都是语句级直接实参，走 `straight_environment_operand_pack`（Arm B）；它们**到不了** `stc_call_operand_packed`（Arm A）。Arm A 覆盖的是**嵌套** user call 作为 `sico.text.concat` 实参的形式（`let t = sico.text.concat("head", pick(7, "tail"))`）——该形式是 concat 表达式，不是裸量数操作数，Arm B 够不到它，须经 `straight_text_concat_packed` → `stc_call_operand_packed`（Arm A）。§4 的 per-arm 矩阵为证。

## 4. Revert-red 证据（任务 5）

### 4.1 整体：两臂同去 → pinned 红；两臂在位 → 绿

**红态**（`git checkout -- selfhost/parser.sico` 去掉两臂，武装版存 `/tmp/parser.armed2`）：

```bash
git checkout -- selfhost/parser.sico
cargo.exe test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_parser t2_g3
```

```
---- t2_g3_bare_int_literal_call_arguments_match_the_oracle stdout ----
thread '...' panicked at tests\selfhost_parser.rs:100:9:
expected canonical IR output for "function choose(value: Int, ready: Bool, label: Text) returns Text:\n ...", got Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-ARGUMENT" }
test result: FAILED. 0 passed; 1 failed
```

**绿态**（`cp /tmp/parser.armed2 selfhost/parser.sico`）：`test t2_g3_bare_int_literal_call_arguments_match_the_oracle ... ok`。

### 4.2 per-arm 矩阵（文本手术，md5 核对）

| 变体 | Arm A | Arm B | pinned 两输入 | 依据 |
|---|---|---|---|---|
| base（a98c284） | 无 | 无 | **RED** `ERR:E-SH-IR-CALL-ARGUMENT` | §4.1 红态 |
| base+ArmB | 无 | 有 | **GREEN** | md5 `2d4d34f4…`，实测 ok |
| base+ArmA | 有 | 无 | **RED** | 见注 |
| armed | 有 | 有 | **GREEN** | §4.1 绿态 / §8 全量 4/4 |

注：base+ArmA 的红态即 pinned 输入在无 Arm B 时被拒（`straight_environment_operand_pack` 裸量数路径缺失），与 base 同判；本片实测的"删单臂"红态是 Arm A 侧（§4.3）。

**结论：Arm B 单独对 pinned 输入必要且充分**；Arm A 不在 pinned 路径上。

### 4.3 Arm A 单独 revert-red（本片新增，任务 5 的精确化）

`stc_call_operand_packed` 的 arm 用 `git show a98c284:selfhost/parser.sico` 中该函数整段换回（仅删 Arm A，Arm B 保留），产物 md5 `2d4d34f4…`（与 §4.2 base+ArmB 一致）。

**红态**（Arm A 移除）：

```bash
cp .tmp-noA.sico selfhost/parser.sico   # Arm A removed, Arm B kept; md5 2d4d34f470d9f0831558a0eaa5a21212
cargo.exe test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_parser t2_g3
```

```
running 2 tests
test t2_g3_bare_int_literal_in_concat_nested_call_argument_matches_the_oracle ... FAILED
test t2_g3_bare_int_literal_call_arguments_match_the_oracle ... ok
---- t2_g3_bare_int_literal_in_concat_nested_call_argument_matches_the_oracle stdout ----
thread '...' panicked at tests\selfhost_parser.rs:100:9:
expected canonical IR output for "function pick(value: Int, label: Text) returns Text:\n  return label\nend function\n\nfunction pipeline() returns Text:\n  let t = sico.text.concat(\"head\", pick(7, \"tail\"))\n  return t\nend function\n", got Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-ARGUMENT" }
test result: FAILED. 1 passed; 1 failed
```

**绿态**（两臂在位）：

```bash
cp /tmp/parser.armed2 selfhost/parser.sico   # both arms; md5 2302d3aedc016ef27889f7f39187ddb8
cargo.exe test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_parser
```

```
running 4 tests
test sico_parser_emits_recursive_return_expression_trees ... ok
test t2_g3_bare_int_literal_call_arguments_match_the_oracle ... ok
test t2_g3_bare_int_literal_in_concat_nested_call_argument_matches_the_oracle ... ok
test sico_lowering_emits_verifier_accepted_scalar_ir_and_refuses_noncanonical_input ... ok
test result: ok. 4 passed; 0 failed
```

**即：新 concat-嵌套测试在 Arm A 移除时红（`ERR:E-SH-IR-CALL-ARGUMENT`）、pinned 测试保持绿；两臂在位时 4/4 绿。**

## 5. Parity 重测（任务 4）— 权威 harness，非 `--emit-ir` 代理

### 5.1 判据修正：`parser_driver.sico` 的 `--emit-ir` 不是 parity 的忠实代理

两个 driver 各自支持 `--emit-ir`，但对同一批语料判定相左（均 HEAD、均武装无关，实测对照）：

| 语料 | `parser_driver.sico --emit-ir`（探针） | `compiler.sico --emit-ir`（权威同阶段） | `compiler.sico --emit-component-hex`（parity harness） |
|---|---|---|---|
| script-stream-pump | Domain CALL-ARGUMENT | **OUTPUT exit=0** | **equal / accepted** |
| script-stream-read-once | Domain CALL-ARGUMENT | **OUTPUT exit=0** | **equal / accepted** |
| script-stream-use-after-close | Domain CALL-ARGUMENT | **OUTPUT exit=0** | **equal / accepted** |
| block-solver | Domain CALL-ARGUMENT | Domain CALL-ARGUMENT | guest-unavailable / CALL-ARGUMENT |
| stdlib-batch2 | Domain CALL-ARGUMENT | Domain CALL-ARGUMENT | guest-unavailable / CALL-ARGUMENT |

故本片**不以 `parser_driver` 探针作 parity 结论**。§2 的 marker 定位同样基于该代理，其给出的站点号只描述 `parser_driver` 路径；权威路径的拒绝站点另属（本片未再定位，见 §7）。

### 5.2 权威 harness 及其命令

权威测量器：`runner/sico-runner/tests/selfhost_compiler.rs:15547` `w3b_measure_accepted_corpus_semantic_parity`（`#[ignore]`）。它对 42 个 `rust_script_build = accepted` 语料各跑一遍：Rust 侧 `sico build --profile script-v0`，guest 侧全编译器（`compiler.sico` + `compiler_lexer` / `compiler_parser` / `codegen` / `parser`）以 `--emit-component-hex` 产出 component，逐字节比 sha256，再用 3 组语义输入（empty / text / binary）比执行结果。读回门：`:17204` `w3b_semantic_report_keeps_component_validator_drift_and_execution_axes_independent`。

```bash
# 全量（写回冻结报告；本片用 SICO_M22_W3B_REPORT 指向临时路径，不落盘冻结文件）
SICO_M22_W3B_REPORT=/tmp/w3b-full-head.json \
cargo.exe test --locked --offline --manifest-path runner/sico-runner/Cargo.toml \
  --test selfhost_compiler w3b_measure_accepted_corpus_semantic_parity -- --ignored --exact
```

### 5.3 结果：HEAD 与 ARMED 全 42 行逐行相同（本次改动移动 0 行）

两次全量测量（HEAD 用纯 `HEAD:selfhost/parser.sico`，ARMED 用 `/tmp/parser.armed`；cargo 均重建 `sico-runner`，15.16s / 8.63s，证 `include_str!` 确实吃到新源）：

| 轴 | HEAD 全量 | ARMED 全量 | diff |
|---|---|---|---|
| `component_parity` | equal 22 / guest-unavailable 20 | equal 22 / guest-unavailable 20 | 0 |
| `frozen_digest` | drift 42 | drift 42 | 0 |
| `rust_validator_status` | accepted 42 | accepted 42 | 0 |
| `guest_validator_status` | accepted 22 / not-run 20 | accepted 22 / not-run 20 | 0 |
| `semantic_status` | equal 22 / not-run 20 | equal 22 / not-run 20 | 0 |
| `semantic_case_verdicts` | equal 66 / not-run 60 | equal 66 / not-run 60 | 0 |

逐行按 `path` 对齐四轴（`component_parity` / `guest_validator_status` / `semantic_status` / `guest_error`）比较：**差异 0/42**。两次报告 `measured_entries` 均为 42、`complete` 均为 `true`。

### 5.4 对冻结 JSON 中 5 个 `CALL-ARGUMENT` 行的逐行裁决

冻结 JSON 记录的 5 行 `guest_error = guest-domain:invalid-input:ERR:E-SH-IR-CALL-ARGUMENT`，权威重测后：

| 行（`tests/end-to-end/`） | 冻结 JSON | HEAD 重测 | ARMED 重测 | 本次是否移动 |
|---|---|---|---|---|
| block-solver.sico | guest-unavailable / CALL-ARGUMENT | guest-unavailable / **CALL-ARGUMENT** | 同 HEAD | **否**（根因不同） |
| stdlib-batch2.sico | guest-unavailable / CALL-ARGUMENT | guest-unavailable / **CALL-ARGUMENT** | 同 HEAD | **否**（根因不同） |
| script-stream-pump.sico | guest-unavailable / CALL-ARGUMENT | **equal / 无 error** | 同 HEAD | **否**（HEAD 即已 equal，JSON 预存陈旧） |
| script-stream-read-once.sico | guest-unavailable / CALL-ARGUMENT | **equal / 无 error** | 同 HEAD | **否**（同上） |
| script-stream-use-after-close.sico | guest-unavailable / CALL-ARGUMENT | **equal / 无 error** | 同 HEAD | **否**（同上） |

即：**5 行中没有任何一行是"因本次改动而移动"**。3 行 script-stream 在 HEAD 上就已 `equal`（guest 已接受），冻结 JSON 里的 `CALL-ARGUMENT` 是更早 STEP 修好 parser 后未重跑测量的陈旧记录；2 行（block-solver、stdlib-batch2）确实仍以 `CALL-ARGUMENT` 拒绝，但 ARMED 下不变，说明其拒绝点**不是**裸量数单 token 这一分支，加本臂改不动它。

**故本次改动没有任何证据支持的行可 re-freeze，`selfhost/w3b-semantic-parity-v1.json` 保持不动。** 明确裁决：**本次"刻意 re-freeze"是一个 0 行的 no-op** —— changed-row 清单为空，每行的理由都是"HEAD 与 ARMED 在该行的四轴判定完全相同"（§5.3）。反过来，若按全量 harness 输出直接写回冻结文件，会连带搬走 §6 的 12 行预存陈旧（6 行 verdict 已前进、6 行 error 文本漂移）；那些移动**与本次改动无关**，按"任何无关行移动即为失败"的约束，全量写回是不被允许的，故本片未跑全量 harness 到冻结路径。读回门在该未改动文件上通过：

```
test w3b_semantic_report_keeps_component_validator_drift_and_execution_axes_independent ... ok
```

## 6. 冻结 JSON 的预存陈旧（任务 4 附带发现，非本片改动）

HEAD 全量重测 vs 冻结 JSON 逐行比较，**12/42 行不一致**（本次改动前即存在）：

- **6 行 verdict 已前进**（`guest-unavailable` → `equal`，即更早的 parser 改动已修好但未重跑测量）：`for-loop-i64.sico`、`for-loop-words.sico`、`script-stream-passthrough.sico`、`script-stream-pump.sico`、`script-stream-read-once.sico`、`script-stream-use-after-close.sico`。
- **6 行仅 `guest_error` 文本漂移**（verdict 轴未变）：`modules-report/main.sico`、`script-file-transform.sico`、`script-fs-escape.sico`、`script-http-request.sico`、`script-json-filter.sico`、`script-word-count.sico`。

HEAD 上仍 `guest_error` 的 20 行按错误码分布：`CALL-ARGUMENT` **2**（block-solver、stdlib-batch2）、`CALL-TYPE` 6、`EXPRESSION` 6、`CALL-SHAPE` 2、`GWPACK-OTHER` 1、`CONSTRUCT-VAL` 1。除那 2 行外，剩余 18 行属其它缺口族，与本 STEP 范围无关。

**结论**：冻结 JSON 需要一次独立的"陈旧重测 re-freeze"来跟上更早的 parser 改动，但那是维护任务，不属于本 STEP 的证据范围；且按"每行 moved row 都要有 oracle 输出背书、不按样子相似一起搬"的约束，本片只交付 HEAD/ARMED 测量证据，不写回冻结文件。

## 7. 测试侧改动（任务 6）：pin 翻转为 oracle 比对

`runner/sico-runner/tests/selfhost_parser.rs` 的 `t2_g3_bare_int_literal_call_arguments_match_the_oracle`（第 1287 行）由"钉住错误代码"（断言 guest 必须返回 `ERR:E-SH-IR-CALL-ARGUMENT`）翻转为**与 Rust oracle 逐字节比对**：两个 source 走既有 `assert_ir_matches_rust`（第 84–132 行，会 `verify` + 断言 guest 输出等于 `canonical_json(lower_core(source))`）。原 DELETE-ME 说明已删除，替换为本 STEP 的闭合叙述。

另：新增 `t2_g3_bare_int_literal_in_concat_nested_call_argument_matches_the_oracle`（第 1303 行），钉住 **Arm A** 的必要性——源 `let t = sico.text.concat("head", pick(7, "tail"))`，同样走 `assert_ir_matches_rust`（guest 输出与 `canonical_json(lower_core(source))` 逐字节相等且过 Rust verifier）。它是 concat-嵌套形式的直接回归测试，见 §4.3 的 per-arm revert-red。

临时探针测试 `temp_probe_parity_rows`（5 行 `--emit-ir` 语料）与 `temp_probe_armA_candidates`（12 形式位置矩阵）均已**删除**，`selfhost_parser.rs` 最终为 4 个测试。

## 8. 验证清单

**已跑（本机，Windows，工具链 1.100.0-x86_64-pc-windows-gnu）**

| 命令 | 结果 |
|---|---|
| `cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_parser`（武装，全量） | ok. 4 passed; 0 failed |
| 同上 `t2_g3`（HEAD parser，两臂全无） | FAILED：`got Domain { code: "invalid-input", message: "ERR:E-SH-IR-CALL-ARGUMENT" }`（整体 revert-red） |
| 同上 `t2_g3`（Arm A 移除、Arm B 保留） | 新 concat-嵌套测试 **FAILED**（`ERR:E-SH-IR-CALL-ARGUMENT`），pinned 测试 **ok**（Arm A per-arm revert-red） |
| 同上（两臂在位） | 4 测试全 ok |
| `--test selfhost_compiler w3b_semantic_report_keeps_component_validator_drift_and_execution_axes_independent --exact` | ok |
| `--test selfhost_compiler w3b_measure_accepted_corpus_semantic_parity -- --ignored --exact`（HEAD，全量 42） | ok，report→`/tmp/w3b-full-head.json` |
| 同上（ARMED，全量 42） | ok，report→`/tmp/w3b-full-armed.json` |
| `git diff --check` | 干净（exit 0） |

**未跑（本片主动不跑，理由）**

- 根 workspace 全量：`-Scope core`（`cargo fmt --check` / clippy / 全 workspace test / module boundaries）。本片只改 1 个 guest 源 + 1 个测试文件，未触碰任何 Rust crate 或边界；`parser.sico` 是 guest 语法，不参与 Rust fmt/clippy。
- `-Scope runner` 全量（runner workspace 全部测试）与 `-Scope ui` / `-Scope docs`。
- M22 7 门出口与 S5 dev 门。
- 权威 parity harness 的 `S5` 相关测量（本片未改动 S5 夹具或燃料档位）。

## 9. 开放 follow-up（不在本 STEP 内）

1. **`block-solver.sico` 与 `stdlib-batch2.sico` 仍是 `ERR:E-SH-IR-CALL-ARGUMENT`**，且 Arm A/B 都不动它们 → 其拒绝点是另一分支（非裸量数单 token）。需独立 STEP 在权威路径（`compiler.sico`）上重新定位站点，再决定是否扩臂。
2. **`w3b-semantic-parity-v1.json` 的 12 行陈旧**（§6）需要一次独立的重测 re-freeze；本片只交付证据。
3. **`parser_driver.sico` 与 `compiler.sico` 对同名语料判定相左**（§5.1）。`parser_driver` 走 `straight_environment_operand_pack` 等直路特化，而 `compiler.sico` 不走 → 两者并非同一管线的两个名字。值得单独归因：究竟是 mode 参数差异还是特化分支差异，以及 `--emit-ir` 探针今后应统一走哪个 driver。
4. **`let` 位置的 concat-嵌套 + 单实参 user call 仍被拒**（`let t = sico.text.concat("h", pick7(7))`）：两臂在位时仍是 `ERR:E-SH-IR-CALL-ARGUMENT`，`return` 位置的同型形式（`return sico.text.concat("h", pick7(7))`）则接受。即该形式在两臂之外另有一分支缺口，且 Rust oracle 侧是否接受未在本片测量。不在本 STEP 范围。
5. Arm A 现由 `t2_g3_bare_int_literal_in_concat_nested_call_argument_matches_the_oracle` 直接钉住（§4.3），原"无专门 oracle 用例"的缺口已闭合。
5. 本 STEP 的 marker 定位基于 `parser_driver` 代理；权威路径（`compiler.sico`）的拒绝站点尚未定位。