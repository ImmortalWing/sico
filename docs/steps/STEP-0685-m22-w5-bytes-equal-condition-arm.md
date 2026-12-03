# STEP-0685 — M22 W5：`sico.bytes.equal` 条件臂

> status: implementation + local verification complete；不翻门（M22 overall 仍 NO-GO）
> phase: M22 · date: 2026-12-01 · evidence: `internal-fixture`

## 1. Objective

把 `sico.bytes.equal` 从「条件位置一律 `ERR:E-SH-IR-SCICOND`」推进到受约束的 typed 降低路径，让 `compiler.sico` 整文件自编译越过 `int_constant_core_hex` 的条件墙。

## 2. Context and evidence

- `STEP-0681` 把整文件 pin 从 `EXPRESSION` 推到 `SCICOND`；新前沿是 `compiler.sico:434` 的 `if sico.bytes.equal(source, sico.text.encode(...)):`。
- `SCICOND` 字符串的仓库首次引入是提交 `29d0feb`（2026-09-22 16:51:40 +0800，作者 `ImmortalWings <ImmortalWings@noreply.gitcode.com>`），当时在 `gw_condition_packed` 中新增 `if is_word(..., "sico"): return "ERR:E-SH-IR-SCICOND"`。该名字不是本会话发明的。
- 既有 `parser.sico:10264` 的 `direct_bytes_equal_encode_ir` 只覆盖 `return sico.bytes.equal(sico.text.encode(a), sico.text.encode(b))` 的**返回表达式**位置；条件位置没有对应臂。
- 隔离夹具显示 Rust oracle 对 `sico.bytes.equal` 的 `if` 条件仍报 `Frontend(Lower(Lexical { count: N }))`，因此本片无法给出 oracle 字节级差分证据；按 M22 既有做法以**整文件 typed 身份前进**作为 internal-fixture 证据，不冒称 oracle 对齐。

## 3. Scope

只改 `selfhost/parser.sico` 与 `runner/sico-runner/tests/selfhost_compiler.rs` 的 pin 断言。不改 `codegen.sico`、语言规范、Rust oracle、fuel/内存限额、冻结语料、七门或 ADR-0015；不 commit/push。

## 4. Options and decision

- 选项 A：在 `gw_condition_packed` 的 `sico` 块里直接放宽所有 `sico.*` 条件 —— 拒绝，会吞掉未知形状。
- 选项 B（采用）：在 `gw_condition_packed` 入口前加一个受约束前置分派：先调用原 `gw_stream_close_condition_packed`（保持既有优先级），仅当条件根是 `sico.bytes.equal` 时委托给新的 `gw_bytes_equal_condition_packed`；其他形状继续走原分派并在 `sico` 块尾保持 `SCICOND`。
- 条件臂只接受：`Bytes` 参数作为左操作数，右侧 `sico.text.encode(<已声明用户调用>)` 或 `sico.text.encode(<局部 Text 绑定>)`；错形状、错元数、错类型分别返回 `CALL-SHAPE` / `CALL-ARITY` / `CALL-TYPE` / `CALL-TARGET` / `CALL-ARGUMENT`，不静默回退。

## 5. Changes

- `selfhost/parser.sico:21295`：入口调用改为 `gw_condition_early_arm_packed`，行数不变（冻结账本行号零漂移）。
- `selfhost/parser.sico:31405`：新增 `gw_condition_early_arm_packed`（原 stream-close 优先 + `bytes.equal` 委托）。
- `selfhost/parser.sico:31416`：新增 `gw_bytes_equal_condition_packed`（形状校验、参数/局部绑定解析、复用 `nested_text_call_packed` 与 `read_local_instruction_json`、发出 `sico.text.encode` + `sico.bytes.equal` 两条指令并打包为条件结果）。
- `runner/sico-runner/tests/selfhost_compiler.rs:16743`：`compiler.sico` 整文件 pin 由 `ERR:E-SH-IR-SCICOND` 更正为 `ERR:E-SH-IR-CALL-ARGUMENT`；临时诊断标签与探针已全部删除。

## 6. Validation

- `cargo test --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1`（`D:\SorftWare\sico\runner\sico-runner`，`$USERPROFILE/.cargo/bin/cargo.exe`）→ **8 passed / 0 failed / 302 filtered**。
- `python tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=503`，exit 0。
  - **更正（[STEP-0687](./STEP-0687-m22-match-site-ledger-refreeze-closure-digest.md)）**：本步当时据此判定「无需重冻结」是**错的**。`--check` 只用上一次测量报告拼文本，看不见 closure digest；两个新增辅助函数进入 45 个既有组的闭包，`source_sha256` 已失效，全量套件在 `MS-025` 实测失败。账本已由 STEP-0687 重冻结。
- `git diff --check` → 净。
- 全量 `selfhost_compiler` 套件在另一个后台命令中单实例运行；本步不把未完成的运行结果记作通过。

## 7. Metrics

`parser.sico` 新增两个尾置辅助函数（文件 31,403 → 31,575 行）；整文件 pin 身份前进一步（`SCICOND` → `CALL-ARGUMENT`）；冻结账本站点数不变（503）。无性能数据。

## 8. Risks and follow-ups

- 新前沿 `ERR:E-SH-IR-CALL-ARGUMENT` 用临时唯一标签定位到 `gw_call_chain_packed` 尾部拒绝（`parser.sico:18576`），但**尚未隔离出触发它的精确源码形状**；候选是后续 `return constant_core_hex(ic_name, decimal_u64(ic_literal))` 一类的嵌套用户调用实参。诊断标签已全部还原。
- 条件臂对 Rust oracle 当前拒绝的 `if sico.bytes.equal(...)` 形状扩大了 guest 接受面；这是 M22 自编译所需的受控扩展，不是语言 v1 公开特性，也不能据此宣称 M22 门通过。
- 下一步：隔离 `gw_call_chain_packed` 的 `CALL-ARGUMENT` 最小形状，再决定是否给嵌套用户调用实参增加受约束委托臂；任何新增 `match U64.checked_add` 都要重新跑 503 站账本重冻结。
