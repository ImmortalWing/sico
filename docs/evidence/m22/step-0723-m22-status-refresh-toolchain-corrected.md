# STEP-0723 — M22：状态/证据刷新与工具链事实更正（非翻门）

日期：2026-12-15。owner 指令 2026-12-15：刷新 M22 状态记录。本轮为**状态/证据修正**，**不是门翻转**；前沿描述、工具链事实与继续路线被刷新，**任何门值、STEP 编号与账本计数均未改变**（无测量证明其变化）。

## 1. 状态行 before / after（`docs/STATUS.md` M22 行）

**before**（2026-12-14 快照）：

```
| **M22（编译器自举）** | **NO-GO（已止损，Route-B）** | 依 owner 裁决 O1–O6（STEP-0706）转 stop-loss + Route-B，不再阻塞 v1.0 发布；`selfhost/` 账本当前为 546 站 / 136 组，`selfhost_local_bounds` 已修至 busiest=248（STEP-0711），`codegen.sico` 整文件仍停在类型化拒绝前沿（STEP-0712）。 |
```

**after**（2026-12-15）：

```
| **M22（编译器自举）** | **NO-GO（已止损，Route-B）** | 依 owner 裁决 O1–O6（STEP-0706）转 stop-loss + Route-B，不再阻塞 v1.0 发布；`selfhost/` 账本当前为 546 站 / 136 组（`epoch=sico-m22-match-harness-v1`），前沿为 STEP-0719（合并 `5087654`）定位的 `codegen.sico` 整文件类型化拒绝 `ERR:E-SH-IR-EXPRESSION`（`cg_b_string`，`selfhost/codegen.sico:10612-10635`，`cg_b_not(host_call)` if 条件），W5-18a 已合并（STEP-0720 复检确认 STEP-0719 定位并修正 GNU 失败机制）、W5-18b 在飞；**工具链修正（2026-12-15）**：本机 MSVC 可用（VS 18 Community / MSVC 14.52.37025 / `rustc 1.100.0-x86_64-pc-windows-msvc`），GNU `1.100.0-x86_64-pc-windows-gnu` 不可构建 runner 套件，STEP-0719「无 C 编译器 / BLOCKED-EXTERNAL」声明已作废；主线在永久 stop-loss 下**恢复主动推进**（(2) 紧凑 IR 传输 → (3) W5 最小自编译 → (4) R5 自举闭环 → (5) R6 出口审计），**门值未变**（门 1/5 GO、门 2 PARTIAL、门 3/6/7 NO-GO、门 4 不沿用 GO），overall 仍 NO-GO。 |
```

## 2. 工具链测量（2026-12-15，本机）

**主机事实**（`git-bash` 复测）：

```
$ for c in gcc cc clang; do command -v $c || echo "$c NOT FOUND"; done
gcc: NOT FOUND
cc:  NOT FOUND
clang: NOT FOUND
$ ls -la /usr/bin/link.exe
-rwxr-xr-x ... /usr/bin/link.exe      # MSYS Unix link，非 MSVC link.exe
```

**GNU 工具链不可用于 runner 套件**：`1.100.0-x86_64-pc-windows-gnu` 在本机无法构建 runner 测试套件（`ring`/`windows-sys` 在到达差分测试前失败）。**失败机制**（依 [STEP-0720 §0](./step-0720-m22-w5-18a-msvc-recheck-step-0719.md)）：GNU 工具链自带的 `gcc.exe`/`dlltool.exe` 存在于 `…/bin/self-contained/` 但**不在 PATH 上**，build script 的裸名解析在 CreateProcess 处失败——即**裸名解析失败 / 不在 PATH**，而非「二进制缺失」或「缺 C 编译器」。

**MSVC 工具链可用，M22 oracle 可重建**（本会话已验证，命令可复跑）：

```powershell
# 在 runner/sico-runner/ 下：
$env:RUSTUP_TOOLCHAIN='1.100.0-x86_64-pc-windows-msvc'
$env:Path="$env:USERPROFILE\.cargo\bin;$env:Path"
cargo test --offline -p sico-runner --test selfhost_compiler sico_compiler_lowers_full_codegen_sico_byte_exactly -- --exact --nocapture
# 观察输出：1 passed; 0 failed; 333 filtered out
```

工具链身份：Visual Studio 18 Community、MSVC 14.52.37025、`rustc 1.100.0-x86_64-pc-windows-msvc`。

**结论**：STEP-0719 记录中「主机无 C 编译器（`gcc.exe`/`as.exe` 均缺，`BLOCKED-EXTERNAL`，需 owner 授权）」**作废**——本机存在可用 MSVC 工具链，M22 oracle 可重建；GNU 工具链不可用是**环境/工具链选择**问题，不是外部硬阻塞。

## 3. 未改变（诚实边界）

- **门值**：门 1 GO、门 2 PARTIAL、门 3 NO-GO、门 4 不沿用 GO、门 5 GO、门 6 NO-GO、门 7 NO-GO；M22 overall 仍 **NO-GO**（stop-loss / Route-B 判定不变）。
- **账本计数**：`py tools/census-m22-match-sites.py --check` → `LEDGER_CURRENT sites=546 groups=136 epoch=sico-m22-match-harness-v1`（复测未变）。
- **冻结语料**：`selfhost/corpus-v0.json`、`selfhost/corpus-w1/` 未触碰；DIVERGENCE_WAIVER = 0 未变。
- **STEP 编号**：前沿 STEP 编号未推进（仍为 STEP-0719，合并 `5087654`）；本文件为记录号 STEP-0723，不推进前沿。
- **产品源**：`selfhost/`、`runner/`、`crates/` 零改动（`git diff --stat` 仅文档）。

## 4. 继续路线（activity 变化，非门变化）

主线在永久 stop-loss 下恢复主动推进：(2) 紧凑二进制 IR 传输 → (3) W5 最小自编译子集 → (4) R5 自举闭环 `B == C` → (5) R6 出口审计。在飞：M14（攻击 `cg_b_not(host_call)` 形状）；M13/W5-18a 已合并（STEP-0720 复检确认 STEP-0719 定位并修正 GNU 失败机制）。

## 5. 验证

- `git diff --check` = OK（仅文档改动）。
- 变更文件：`docs/STATUS.md`、`docs/plans/M22-compiler-self-host.md`、`docs/ledger/m22-plan-log.md`（新建）、`docs/handoff-m22.md`、`docs/evidence/m22/step-0723-m22-status-refresh-toolchain-corrected.md`（本轮新增）。
- 分支：`feat/m22-status-refresh-with-toolchain-correc`（worktree `wt-17`），未 push。
