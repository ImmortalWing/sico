# STEP-0720 — M22：用 MSVC 重建 oracle 复检 STEP-0719（前提修正：主机**有** C 编译器）

日期：2026-12-15。承接 [STEP-0719]（将整文件 `codegen.sico` pin 的 `ERR:E-SH-IR-EXPRESSION` 定位到 `cg_b_string` 的 `cg_b_not(host_call)` if 条件，codegen.sico:10612-10635 / :10622）。STEP-0719 曾以「主机无 C 编译器、`BLOCKED-EXTERNAL`」为由，判明 Rust 测试套件（含 byte-exact 夹具与 `rust_ir` oracle）**无法在本机重建**，故其判读全部基于 `sico build` + `sico-runner` 的「免重建」oracle。本步**推翻该前提**：主机存在可用的 MSVC 工具链（Visual Studio 18 Community，MSVC 14.52.37025），`selfhost_compiler` 集成测试套件可在本机以 MSVC 重建并运行。本步用 **MSVC 重建后的 oracle** 复跑整文件 pin 与四个 STEP-0719 探针，逐条给出 CONFIRMED / OVERTURNED 判读。**零产品源改动**；M22 仍为 NO-GO，pin 仍为 `ERR:E-SH-IR-EXPRESSION`，账本未变。

## 0. 前提修正（STEP-0719 §5 的 BLOCKED-EXTERNAL 判读）

STEP-0719 §5 载明「主机无 C 编译器（`gcc.exe`/`as.exe` 均缺，`BLOCKED-EXTERNAL`）」。本步验证：

- `gcc`/`cc`/`clang` **均不在 PATH**（`which gcc cc clang` → 无输出）；`/usr/bin/link.exe` 为 Unix `link`，非 MSVC。→ PATH 上**没有**可裸名解析的 GNU C 编译器，**属实**。
- GNU 工具链 `1.100.0-x86_64-pc-windows-gnu` **无法**在本机构建 runner 测试套件。**失败机制（两个按序报错，均非「文件缺失」）**：`cargo build --offline` 首先在 **`ring v0.17.14` 的 build script（cc-rs）** 处失败——`Compiler family detection failed ... ToolNotFound: failed to find tool "gcc.exe": program not found`（首错，`error occurred in cc-rs`），随后在 **`windows-sys`** 处失败——`error calling dlltool 'dlltool.exe': program not found`（次错），exit 101，未产生任何测试二进制。**二进制并未缺失**：`dlltool.exe` 与 `x86_64-w64-mingw32-gcc.exe` 均存在于 `~/.rustup/toolchains/1.100.0-x86_64-pc-windows-gnu/lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained/`；它们只是**不在 PATH 上**，build script 的裸名 `gcc.exe` / `dlltool.exe` 查找在 CreateProcess 解析处失败。→ 机制是「**GNU 工具链自带的 gcc/dlltool 未上 PATH，裸名解析失败**」，而非「binutils 不完整 / 缺 dlltool.exe」；结论「GNU 无法构建本套件（exit 101）」成立且本步独立复现。
- **MSVC 工具链可用**：Visual Studio 18 Community 位于 `E:/Program Files/Microsoft Visual Studio/18/Community`；`link.exe` 位于 `.../VC/Tools/MSVC/14.52.37025/bin/Hostx64/x64/link.exe`（存在）；`cl.exe` 版本 `19.52.37029`。`rustc 1.100.0 (0ef1bc386 2026-11-09)` host `x86_64-pc-windows-msvc`（LLVM 23.1.5）。

**结论：STEP-0719 的「无 C 编译器 / BLOCKED-EXTERNAL」前提被推翻（OVERTURNED）。** 主机**有**可用的 MSVC C 工具链；rustc 的 `x86_64-pc-windows-msvc` 目标可用，`selfhost_compiler` 套件可完整重建。状态侧（STATUS.md / M22 plan / handoff / m22-plan-log）的工具链修正已由 **M17**（`docs/evidence/m22/step-0723-*.md`，branch `feat/m22-status-refresh-with-toolchain-correc`，completed）记录，本步不重复编辑这些文件（超出本步 scope），仅引证。

## 1. 工具链与重建命令（全部 MSVC，离线，干净 shell）

```bash
cd /d/SorftWare/sico/.tower/worktrees/wt-13            # 本步 worktree（分支 feat/m22-w5-18a-recheck-step-0719-with-msvc-o）
export RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc
export PATH="$HOME/.cargo/bin:$PATH"

# 1) sico 编译器二进制（release，MSVC）：2m18s
cargo build --release --offline -p sico-cli            # -> target/release/sico.exe

# 2) runner selfhost_compiler 集成测试套件（MSVC）：5m17s
cd runner/sico-runner
cargo test --no-run --offline -p sico-runner --test selfhost_compiler
```

- `rustc --version --verbose` → `rustc 1.100.0 (0ef1bc386 2026-11-09)`，host `x86_64-pc-windows-msvc`，LLVM 23.1.5。
- MSVC C/C++ 编译器：`cl.exe` `19.52.37029`；MSVC `link.exe` 14.52.37025（VS 18 Community）。
- 构建产物：`target/release/sico.exe`（6,363,136 字节）；`runner/sico-runner/target/debug/deps/selfhost_compiler-*.exe`。

> 说明：STEP-0719 的判读基于「免重建」oracle（主 checkout 里以 GNU 工具链预构建的 `target/release/sico.exe` 与 `runner/sico-runner/target/debug/sico-runner.exe`）。本步**未复用**这些预构建二进制——`sico.exe` 与整个 runner 套件均以 MSVC 在本 worktree 内重建。`sico-runner.exe`（CLI 探针用）亦以 MSVC `cargo build --offline` 重建。

## 2. 整文件 pin（MSVC oracle）

命令与结果：

```bash
# 2a) Rust 集成测试 pin（断言全模块体 = ERR:E-SH-IR-EXPRESSION；hostcall_fuel = 8<<30）
cd runner/sico-runner
cargo test --offline -p sico-runner --test selfhost_compiler \
  sico_compiler_lowers_full_codegen_sico_byte_exactly -- --exact --nocapture
# -> test sico_compiler_lowers_full_codegen_sico_byte_exactly ... ok
#    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 333 filtered out; finished in 31.44s

# 2b) sico build + sico-runner CLI 复现（模块体 483660 字节，与 STEP-0712 的 bnd=483660 一致）
cd /d/SorftWare/sico/.tower/worktrees/wt-13
./target/release/sico.exe build --profile script-v0 --output .tmp/m8-frontier/guest.wasm selfhost/compiler.sico
# -> built .tmp/m8-frontier/guest.wasm (1,841,489 字节)
./runner/sico-runner/target/debug/sico-runner.exe --fuel 1000000000000 .tmp/m8-frontier/guest.wasm \
  < .tmp/m8-frontier/codegen_body.sico
# -> EXIT=122
#    {"class":"domain-error","detail":"Domain { code: \"invalid-input\", message: \"ERR:E-SH-IR-EXPRESSION\" }","exit":122,"schema":"sico.runner.outcome.v0"}
```

**判读：CONFIRMED。** 整文件 `codegen.sico` 模块体在 MSVC 重建 oracle 下仍以 `ERR:E-SH-IR-EXPRESSION`（exit 122）拒绝；Rust 集成测试断言亦通过（`ok`）。pin 未变。

## 3. 四个 STEP-0719 探针（MSVC oracle）

探针构造：**完整模块体**（lines 2..11057，483,660 字节）内**原位替换** `cg_b_string`（codegen.sico:10612-10635）为各变体——与 STEP-0719 §1/§2 的「真实上下文」探针方法一致（§2 已证最小模块探针走入不同解析门，故必须以完整模块体复现）。所有探针经同一 `guest.wasm` + `sico-runner --fuel 1e12` 运行。

| 探针 | 变体 | exit | 精确诊断 | 判读 |
|---|---|---|---|---|
| (a) `cut=10619` | `cg_b_string` 截断到 :10619（保留 prologue 10613-10619）+ 合成 `return cg_b_pair("","")` | **125** | `Trap("too much data is being copied between the host and the guest: fuel allocated for hostcalls has been exhausted...")` | 探针**未**命中 `ERR:E-SH-IR-EXPRESSION`；EXPRESSION 拒绝对该截断**消失**。STEP-0719 记 exit 0；本步 CLI oracle 记 exit 125（见 §4）。定位**实质 CONFIRMED** |
| (b) `subject_only` | match 主体 `sico.bytes.slice(ir,data_start,blen)` + 空 ok/err 体 | **125** | 同上（hostcall transport trap） | 同 (a)：match 主体非阻点，guard 才是；STEP-0719 记 exit 0，本步记 exit 125（§4）。定位**实质 CONFIRMED** |
| (c) `guard=:10622` | 真实 `cg_b_string`（不变，与整文件 pin 字节一致） | **122** | `Domain { code: "invalid-input", message: "ERR:E-SH-IR-EXPRESSION" }` | **CONFIRMED**——真实 `cg_b_string` 上下文精确复现 EXPRESSION |
| (d) `cell-lift` | ok 体改 `let u=sico.bytes.is_utf8(cgbs_slice)` + `if cg_b_not(u):` | **122** | `Domain { code: "invalid-input", message: "ERR:E-SH-IR-GWPACK-OTHER" }` | **CONFIRMED**——cell 提升把 EXPRESSION 换成 `GWPACK-OTHER`，与 STEP-0719 §1 的 t1 完全一致 |

**定位判读（STEP-0719 的核心主张）：CONFIRMED。** 前沿构造 = `cg_b_not(宿主调用)` 置于 if 条件位、实参为宿主调用 `sico.bytes.is_utf8(cgbs_slice)`（codegen.sico:10622，在 `cg_b_string` 的 ok 分支内）；`cg_b_string`（10612-10635）为整文件首个不可降级函数。证据链：(c) 真实函数复现 EXPRESSION；(d) 同一站点 cell 提升精确复现 `GWPACK-OTHER`（形状触发点在该行）；(a)/(b) 移除 guard 后 EXPRESSION 拒绝对消失（走行继续进入后续函数，见 §4），证明阻点不在 prologue（10613-10619）亦不在 match 主体（:10620）。

## 4. (a)/(b) 的 exit 125 与 STEP-0719 的 exit 0 差异（诚实判读）

STEP-0719 §1 记录 (a) `cut=10619` 与 (b) `subject_only` 为 **exit 0**；本步 MSVC oracle 记录二者均为 **exit 125**（`fuel allocated for hostcalls has been exhausted`，hostcall 传输 trap）。二者不矛盾于定位结论，差异源于 oracle 的 hostcall 传输预算：

- `sico-runner` CLI 的 `RunnerLimits::default().hostcall_fuel = 128 << 20`（`runner/sico-runner/src/limits.rs`），且在 `lib.rs` 计算 `hostcall_fuel = max(stdin.len()*64 + 64MiB, limits.hostcall_fuel)`——对 ~483KB 输入即 **128 MiB**。
- Rust 集成测试 `run_guest_with_args` 用 `RunnerLimits { fuel: 1e12, hostcall_fuel: 8 << 30, ... }`——**64 倍** 的 hostcall 传输预算（STEP-0477 为走完整模块体而提升）。
- 对 (c)/(d)，走行在 `cg_b_string`（模块偏移约 465KB）即以类型化拒绝终止，**先于**耗尽 128 MiB 预算。
- 对 (a)/(b)，`cg_b_string` 被截断/掏空后**不再拒绝**，走行**继续进入 `cg_b_string` 之后的函数**（`cg_b_task_scopes` 及其后深 `general_while` 体，复制大量源码字节过 hostcall），在 128 MiB 预算内耗尽 → exit 125。因 (a)/(b) 与 (c) 的 head（lines 2..10611）逐字节一致且 (a)/(b) 的 `cg_b_string` 体 ≤ (c) 的 `cg_b_string` 体至 guard 处，故 (a)/(b) 的 trap 必然发生在**严格晚于** `cg_b_string` 的函数——即截断确已清除 `cg_b_string` 的 EXPRESSION 拒绝对。

**结论：** (a)/(b) 的终端（exit 125 而非 STEP-0719 的 exit 0）是 CLI oracle 的 hostcall 传输预算（128 MiB）低于 Rust 套件（8 GiB）所致，属**燃料预算伪影**，不改变「定位在 `cg_b_string` / guard at :10622」的结论。STEP-0719 的 exit 0 来自其可用（更高预算）的判读路径；本步 CLI 无法上调该预算（无 `--hostcall-fuel` 标志），故如实记录 125。

## 5. 账本与诚实性

- `py tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（与 STEP-0719 一致；本轮零产品 diff，账本未变）。
- `git diff --check` = OK（仅新增本文档与 STEP-0719 修正块）。
- **零产品源改动**：未改 `selfhost/`、`runner/`、`docs/STATUS.md`、`docs/ROADMAP.md`、`docs/plans/`、未触碰冻结语料（`selfhost/corpus-v0.json`、`corpus-w1`），未上调 fuel/内存/local 守卫。
- M22 仍为 NO-GO；pin 仍为 `ERR:E-SH-IR-EXPRESSION`；未翻任何门。
- 探针/中间产物在 `.tmp/m8-frontier/`（gitignore 覆盖，不入库）。

## 6. 判读汇总（每条 STEP-0719 主张）

| STEP-0719 主张 | 判读 | 依据 |
|---|---|---|
| 主机无 C 编译器 / `BLOCKED-EXTERNAL` | **OVERTURNED** | MSVC 工具链可用（VS18 Community，link.exe 14.52.37025，cl.exe 19.52.37029）；`x86_64-pc-windows-msvc` 构建/运行成功 |
| GNU 工具链不可用（无法重建 runner 套件） | **CONFIRMED** | 首错 cc-rs/ring `failed to find tool "gcc.exe"`，次错 `windows-sys` `error calling dlltool 'dlltool.exe'`，exit 101；二进制在 `self-contained/` 但未上 PATH |
| 整文件 pin = `ERR:E-SH-IR-EXPRESSION` | **CONFIRMED** | Rust 测试 `ok`（31.44s）+ CLI 复现 exit 122 |
| 定位到 `cg_b_string`(10612-10635) / guard `cg_b_not(host_call)` at :10622 | **CONFIRMED** | 探针 (c) EXPRESSION、(d) GWPACK-OTHER、(a)/(b) 清除拒绝对 |
| (a) `cut=10619` → exit 0 | **部分（终端不同）** | 本步 exit 125（hostcall 传输 trap），非 exit 0；定位实质成立 |
| (b) `subject_only` → exit 0 | **部分（终端不同）** | 本步 exit 125；match 主体非阻点成立 |
| (d) cell-lift → `ERR:E-SH-IR-GWPACK-OTHER` | **CONFIRMED** | 本步精确复现 exit 122 GWPACK-OTHER |

## 7. 复核命令（reviewer 可重跑）

```bash
cd /d/SorftWare/sico/.tower/worktrees/wt-13
export RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc
export PATH="$HOME/.cargo/bin:$PATH"
cd runner/sico-runner && cargo test --offline -p sico-runner --test selfhost_compiler \
  sico_compiler_lowers_full_codegen_sico_byte_exactly -- --exact --nocapture
cd /d/SorftWare/sico/.tower/worktrees/wt-13
py tools/census-m22-match-sites.py --check
# 探针（产物在 .tmp/m8-frontier/；先按 §1 重建 sico + sico-runner）
./target/release/sico.exe build --profile script-v0 --output .tmp/m8-frontier/guest.wasm selfhost/compiler.sico
for p in a_cut_10619 b_subject_only c_guard_10622 d_cell_lift; do
  ./runner/sico-runner/target/debug/sico-runner.exe --fuel 1000000000000 .tmp/m8-frontier/guest.wasm \
    < .tmp/m8-frontier/probe_${p}.sico; echo "EXIT=$?";
done
```
