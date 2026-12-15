# STEP-0719 — M22：定位 codegen.sico 整文件 pin 的 `ERR:E-SH-IR-EXPRESSION`（`cg_b_string` 的 `cg_b_not(host_call)` if 条件）

## 更正（2026-12-15，STEP-0720 复测）

> 本文件 §5 的「主机无 C 编译器（`gcc.exe`/`as.exe` 均缺，`BLOCKED-EXTERNAL`）」结论**已作废（void）**。原文按纪律保留、不改写历史；以下为复测后的权威结论。

- **前提修正**：主机**有**可用的 C 工具链——Visual Studio 18 Community（`E:/Program Files/Microsoft Visual Studio/18/Community`），MSVC 14.52.37025（`link.exe` 在 `bin/Hostx64/x64/link.exe`），`rustc 1.100.0-x86_64-pc-windows-msvc` 可用。`gcc`/`cc`/`clang` 不在 PATH 属实，但该结论不能推为「无 C 编译器」。
- **GNU 工具链机制**：`1.100.0-x86_64-pc-windows-gnu` 在本机**无法**构建 runner 测试套件（exit 101），失败机制是**裸名解析失败**而非文件缺失——首错为 `ring`/cc-rs 的 `failed to find tool "gcc.exe": program not found`，次错为 `windows-sys` 的 `error calling dlltool 'dlltool.exe': program not found`；而 `dlltool.exe` 与 `x86_64-w64-mingw32-gcc.exe` **均存在于** `~/.rustup/toolchains/1.100.0-x86_64-pc-windows-gnu/lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained/`，只是**不在 PATH 上**，故「binutils 不完整 / 缺 dlltool.exe」的说法不成立。
- **本轮复测实际测量**：以 **MSVC** 重建 oracle 后，
  `cargo test --offline -p sico-runner --test selfhost_compiler sico_compiler_lowers_full_codegen_sico_byte_exactly -- --exact --nocapture`
  → **`1 passed; 0 failed; 0 ignored; 0 measured; 333 filtered out`**（`finished in 31.44s`）。整文件 pin 仍为 `ERR:E-SH-IR-EXPRESSION`（`sico-runner` CLI 复现 exit 122）。
- **逐条判读见** [STEP-0720](./step-0720-m22-w5-18a-msvc-recheck-step-0719.md)：整文件 pin、探针 (c)/(d)、以及 §1/§2 的 `cg_b_string`(10612-10635) 定位结论 **CONFIRMED**；探针 (a)/(b) 的终端为 exit 125（`sico-runner` CLI 的 hostcall 传输预算 128 MiB 伪影）而非本文件记录的 exit 0，定位实质仍成立；「无 C 编译器 / `BLOCKED-EXTERNAL`」前提 **OVERTURNED**。
- M22 仍为 NO-GO，pin 未变，账本 `LEDGER_CURRENT sites=546 groups=136` 未变。状态侧（STATUS.md / M22 plan / handoff / m22-plan-log）的工具链修正由 **M17**（`docs/evidence/m22/step-0723-*.md`）记录。

日期：2026-12-15。承接 [STEP-0712]（`gw_find_code_text` 反斜杠奇偶修法后，整文件 `codegen.sico` pin 前移到 `ERR:E-SH-IR-EXPRESSION`；记录存档于 git 历史 `docs/steps/STEP-0712-m22-w5-gw-find-code-text-backslash-parity.md`）。本轮**定位**该 EXPRESSION 前沿的具体函数与构造，并记录诚实判读：前沿形状已收敛到单一构造，但**最小修法在本步时间盒内不可证**（cell 提升命中另一拒绝 `GWPACK-OTHER`；解析器条件分派为上下文相关，最小模块探针无法复现；且无 C 工具链无法重建 Rust 测试套件做 byte-exact 回归）。**未改任何产品源**，pin 保持 `ERR:E-SH-IR-EXPRESSION`，M22 仍为 NO-GO。

## 1. 定位（打点/站点探针，非推断）

整文件 `codegen.sico` pin（`sico_compiler_lowers_full_codegen_sico_byte_exactly`）为 `ERR:E-SH-IR-EXPRESSION`。前端行走顺序：函数按文件序降级，STEP-0712 后已越过 `cg_b_json_quote`（codegen.sico:10581-10609），其**下一函数** `cg_b_string`（codegen.sico:10612-10635）即首个不可降级函数。

模块体 483660 字节（与 STEP-0712 的 `bnd=483660` 一致）。用 `sico build`（`target/release/sico.exe`）+ `sico-runner`（`runner/sico-runner/target/debug/sico-runner.exe`，fuel 1e12）逐段探针：

| 探针 | 内容（`cg_b_string` 变体） | 结果 |
|---|---|---|
| `cut=10619` | 仅 match 前 5 个语句 + 合成返回 | **exit 0**（这些形状可降级） |
| `subject_only` | match 主体 `sico.bytes.slice(ir,data_start,blen)` + 空 ok/err 体 | **exit 0**（match 主体可降级） |
| `t2` | 在 ok 体加 `if cg_b_not(sico.bytes.is_utf8(cgbs_slice)): return cg_b_pair("","") end if` | **exit 122 `ERR:E-SH-IR-EXPRESSION`** |
| `t1` | ok 体改 cell 提升 `let u=sico.bytes.is_utf8(cgbs_slice)` + `if cg_b_not(u):` | **exit 122 `ERR:E-SH-IR-GWPACK-OTHER`** |

**结论：** 前沿形状 = **用户调用 `cg_b_not` 置于 if 条件位、其实参为宿主调用**（`cg_b_not(sico.bytes.is_utf8(cgbs_slice))`，codegen.sico:10622）。t2 单点复现 EXPRESSION；`subject_only` 证明 match 主体不是阻点；`cut=10619` 证明 match 前 5 个语句（含 `cg_b_pair(len_text, cg_list_at(...))` 这种「用户调用实参为用户调用」的 return）不是阻点。

## 2. 已排除的假设（探针证据）

| 探针 | 内容（最小模块） | 结果 |
|---|---|---|
| `probe_user_call_host_arg` | `return cg_b_pair(cg_b_err("UTF8"), sico.u64.to_text(d))` | **exit 0** —— 「宿主调用作为用户调用实参」在 **return 位**可降级，**不是**阻点 |
| `probe_cgbnot_cell` | `let u=sico.bytes.is_utf8(b)` + `if cg_b_not(u):` | **exit 122 `ERR:E-SH-IR-EXPRESSION`** |
| `probe_cond_cell_arg` | 同上前、合成 `neg` | **exit 122 `ERR:E-SH-IR-EXPRESSION`** |
| `probe_cgbnot_host` | `if cg_b_not(sico.bytes.is_utf8(b)):` | **exit 122 `ERR:E-SH-IR-CALL-ARGUMENT`** |

**诚实判读：** ①「宿主调用作为用户调用实参」假设**被证伪**——同一形状在 return 位 exit 0（`probe_user_call_host_arg`），阻点不在实参形态而在**条件位 + 具体函数**；②**cell 提升不是平凡修法**——t1（真实 `cg_b_string` 上下文）把 EXPRESSION 换成 `GWPACK-OTHER`，并未使函数可降级；③最小模块探针**无法复现**整文件上下文的 EXPRESSION：`if cg_b_not(cell)` 在最小模块即 EXPRESSION（`probe_cgbnot_cell`），而真实 `cg_b_string` 里 `if cg_b_is_err(len_text)`（同为「用户调用 + cell 实参」的 if 条件）经 `cut=10618` 证明**可降级**——说明解析器的 if 条件分派是**上下文相关**的（按函数/形状分派到不同的 `gw_*_packed` 门），最小模块与真实模块走入不同门。

## 3. 下一步（后续 STEP 应取的方向）

在真实 `cg_b_string` 上下文（t2 探针，`if cg_b_not(sico.bytes.is_utf8(cgbs_slice)):`）上打点 `gw_compare_packed`（parser.sico:3274）与 if 条件分派链（`fixed_guard_condition_json`、`gw_infix_equality_packed`、`gw_compare_packed` 及 `GWPACK-OTHER` 包裹点 parser.sico:23793-23797），**编号**该 EXPRESSION 出口，判定哪个门对「`cg_b_not` 条件 + 宿主调用实参」失配——而非继续用最小模块探针（已证上下文相关）。修法目标是让该门在条件位把宿主调用先降为值 cell 再喂给 `cg_b_not`（与 return 位 `probe_user_call_host_arg` 的既有能力对齐），且不放松任何 guards。修法后需同时确认 `cg_b_enums`（codegen.sico:10889 `cg_b_not(U64.equal(...))`）等**同形状后续站点**一并转绿，否则整文件 pin 消息不变。

## 4. 验证（本轮，全部经重建免编译器 oracle）

- 整文件 pin 复现（修前基准）：`sico build --profile script-v0 --output .tmp/m8-frontier/guest.wasm <compiler.sico 依赖集>`，再 `sico-runner.exe --fuel 1000000000000 guest.wasm < codegen_body.sico` → **exit 122 `ERR:E-SH-IR-EXPRESSION`**（与 pin 断言一致）。
- 上述探针表逐项 exit code（见 §1/§2）。
- `py tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（基线当前，未因本轮改动失效——本轮零产品 diff）。
- `git diff --check` = OK（仅新增本文档）。

## 5. 未做与诚实判读（关键）

- **零产品源改动**。未改 `selfhost/parser.sico`、`selfhost/codegen.sico`、`runner/sico-runner/tests/selfhost_compiler.rs`，未触碰冻结语料（`selfhost/corpus-v0.json`、`corpus-w1`），未上调 fuel/内存/local 守卫，未写 `docs/STATUS.md`/`docs/ROADMAP.md`。
- **整文件 pin 未变**：仍为 `ERR:E-SH-IR-EXPRESSION`（前沿位置由「`cg_b_json_quote` 之后某处」精确到「`cg_b_string` 的 `cg_b_not(host_call)` if 条件」）。**未**声称把 M22 推向 GO、未翻任何门。
- **未提交任何代码修法**：本步为定位步，避免把不可证的解析器改动混入。唯一提交物为本步记录文档（`docs/evidence/m22/step-0719-*.md`）。
- **残余阻塞**：主机无 C 编译器（`gcc.exe`/`as.exe` 均缺，`BLOCKED-EXTERNAL`，需 owner 授权），`ring`/`windows-sys` 无法构建 → `selfhost_compiler` byte-exact 夹具、`selfhost_local_bounds`、模块 IR 劈分 parity、账本脏组增量测量（`SICO_M22_MATCH_DIRTY_ONLY=1`，需 runner 固件测试）**均无法在 Rust 套件内复跑**。本轮全部判读基于 `sico build` + `sico-runner` 的免重建 oracle；该 oracle 对**类型化拒绝裁决**为有效判据，对 **byte-exact IR 输出夹具**不适用（需要 Rust 端 `rust_ir`，无法重建）。

## 6. 收口数据

- `git diff --check` = OK。
- 变更文件：`docs/evidence/m22/step-0719-m22-w5-cgb-not-hostcall-if-condition.md`（本轮新增，唯一提交物）。
- 探针/中间产物均在 `.tmp/m8-frontier/`（gitignore 覆盖，不入库）。
- 分支：`feat/m22-w5-17-codegen-frontier-expression-sl`（worktree `wt-8`），未 push。
