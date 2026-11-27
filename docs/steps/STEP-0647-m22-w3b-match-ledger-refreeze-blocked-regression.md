# STEP-0647 — M22 W3-b match-site 账本重冻结尝试：**发现 STEP-0646 能力回归，重冻结阻塞**

> - created: 2026-11-23
> - updated: 2026-11-23 (全量并行测量 + 根因 bisect 完成；**重冻结未执行**——发现回归，按 change-detector 纪律保持红)
> - status: investigation complete locally（internal-fixture 证据；**未 commit/push；未翻任何门；M22 overall 仍 NO-GO**）
> - supersedes: none
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.7 R3/R4（W3-b 语料逐条）
> - depends: STEP-0646（W3-b MATCH-SHAPE 前沿：ok 臂用户调用，未提交实现片）
> - evidence-level: internal-fixture

## 1. 目的与结论（先说结果）

本片承接 STEP-0646 §4 显式推迟的「独立账本重冻结测量片」：把 418 站全量实测入账、重冻结、清掉实现片引入的红钉。

**结论：重冻结被阻塞。** 全量新鲜测量发现，`checked_arithmetic_match_ir` 组的 verdict 相对 HEAD **发生能力回归**：

- HEAD（STEP-0645 态）：`ir-equal+component-other:FuelExhausted` —— guest 能把该 closure 降级出 1,127,101 B canonical IR，与 Rust oracle 逐字节等同。
- STEP-0646 工作树（未提交实现片）：`guest-refused:ERR:E-SH-IR-EXPRESSION` —— guest 前端**拒绝降级它过去能降级的同一个 closure**。

这不是「行号漂移 + 新站入账」的良性重冻结，而是 STEP-0646 的 ok 臂用户调用实现**把 `checked_arithmetic_match_ir` 推到了 guest 当前降级子集之外**。按账本 change-detector 设计与 AGENTS §9（不得把阻塞转化为暗示成功）、§「禁止静默近似」，**回归必须保持红**：本片不冻结退化 verdict（那会把回归烤进基线、把门洗绿），而是把红钉保留为回归信号，并给出可执行的修复定义。

## 2. 测量方法（全量新鲜、并行）

与 STEP-0643/0644 的外科式单组补测不同，本片先做**全量 101 组新鲜测量**（理由：STEP-0646 的 span 改动会旋转所有传递包含该函数的 closure 组的 sha，与其手工枚举易漏，不如全量重测；确定性已由历次账本复跑背书）。

- 探针固件 `sico_compiler_probes_the_match_site_closure_bound`（`#[ignore]`，默认即冻结 bound `256fn/1MiB`，**未覆盖未上调**），支持 `SICO_M22_MATCH_GROUPS` 按函数名选组，STEP-0550 机制每测完一组原子 flush 报告到 `%TEMP%/sico-m22-match-coverage/`（进程级 `TMP`/`TEMP` 可隔离）。
- **8 路并行**（12 核主机）：101 组按权重（component-other=3 / component-equal=2 / closure-too-large=1）轮转分 8 chunk，8 个测试进程各自隔离 `TMP` scratch 目录并行跑；墙钟 ~18 min（串行口径 ~130 min）。跨文件同名函数（`lex_words`/`add`）按名选择会重复测量，合并键 `(path,function)` 幂等。
- 合并 → `census --update` ⇒ `LEDGER_WRITTEN sites=418 pending=0` → `--check` ⇒ `LEDGER_CURRENT sites=418`（**此为测量阶段产物，见 §5 已回退**）。

## 3. 发现：3 组 verdict 变化，其中 1 组是能力回归

全量测量 vs HEAD 账本逐组对比：

| 组 | HEAD verdict | 新测量 verdict | 判定 |
|---|---|---|---|
| `parser.sico:checked_arithmetic_match_ir` | `ir-equal+component-other:FuelExhausted` | `guest-refused:ERR:E-SH-IR-EXPRESSION` | **能力回归（本片主题）** |
| `parser.sico:scalar_ir` | `closure-too-large:160fn/1051994B` | `closure-too-large:165fn/1049034B` | 良性（parser 长大，closure-too-large 字节数旋转，仍受整文件 IR pin 背书） |
| `parser.sico:general_while_function_ir` | `ir-equal+component-other:FuelExhausted` | `guest-refused:FuelExhausted` | 边界（同一燃料墙结局的归类旋转：closure 长大后 IR 发射燃料也耗尽） |

**其余 97 组 verdict 与 sha 与 HEAD 逐字节相同**（确定性复跑再确认；这些组的 closure 源不含被改函数，源字节不变 ⇒ sha 必然不变）。

## 4. 根因 bisect（本片核心证据）

对 `checked_arithmetic_match_ir` closure（56 函数集合，HEAD 与当前完全一致，唯一内容差 = 该函数体 +2 KB）做变体 bisect（临时 `zz_diag` 探针，事后已移除）：

1. **整函数体换回 HEAD** ⇒ guest 编译通过，产 1,127,101 B IR。⇒ 回归在 STEP-0646 新函数体内。
2. **H3（`ok_value_end` 守卫写成 `if/else` 且两臂各一个 `checked_add` match）** 是第一处缺陷：把它重构为「if 选输入、单个顶层 match」后，EXPRESSION 拒绝消失，且 dive pin 仍 BYTE-EXACT 绿——但暴露下一层。
3. 重构后 closure 改拒 `ERR:E-SH-IR-CALL-SHAPE`。**逐一回退其余任一 hunk（H6 `call_instruction_json` 发射 / H5 `function_declaration_ordinal`·`function_declaration_index` 块 / H4 `word_span_offset` fallback / H2 `find_text_from` 覆盖 / H1 三层嵌套门 / H3 嵌套 `next_index` 实参）都不能清除**；只有整函数体换回 HEAD 才清除。
4. 把 H1 嵌套门平铺（或最大程度 slim）后，失败从 CALL-SHAPE 变为 **`ERR:E-SH-IR-RANGE`** —— 降级期某个 `checked_add` span 守卫**溢出**。⇒ 新 span 算术在真实 closure 输入上算出越界偏移。

**结论**：STEP-0646 的新代码路径含**多处** guest 前端无法降级 / 会溢出的构造。STEP-0646 的红-first pin（`sico_compiler_lowers_user_call_in_match_arm_byte_exactly`，仍是绿）只走单条 dive 路径，覆盖不到这些缺陷——它测的是「编译器对用户程序的降级」，而回归发生在「编译器把**自己**的 closure 当输入降级」。

## 5. 处置（诚实收窄 + 可执行下一步）

- **不执行重冻结**：账本回退到 HEAD（`git checkout HEAD -- selfhost/match-component-coverage-v1.json`，417 站），`census --check` = `LEDGER_STALE expected=418`，固件 `sico_compiler_reproduces_the_frozen_match_site_ledger` 保持**红**（`:10279` 计数断言快速失败，实测确认）。这个红是**回归信号**，保持到 STEP-0646 实现被修正。
- **本片的实验性改动全部还原**：parser.sico 的 H3 重构、census 的 417、固件的 417、zz 探针、scratch（`target/tmp/` 下并行测量/合并/变体脚本与 8 个 worker 目录）均已移除/还原；工作树回到 STEP-0646 原状（parser 6 hunks + census 418 + 固件 418 + dive pin 绿 + 账本 HEAD）。
- **下一步（阻塞解除的定义）**：新开实现片，把 STEP-0646 的 ok 臂用户调用降级**在 guest 当前降级子集内重新推导**——避开 `if/else` 双 match、会溢出的 span 算术、以及触发 CALL-SHAPE 的构造；并以 **closure 输入**（不止 dive 单路径）对拍 oracle 验证字节等同。完成后重跑本片的并行测量 + `census --update` + 固件，届时才做真正的重冻结。

## 6. 验证（本片实际跑过的）

| 检查 | 结果 |
|---|---|
| 全量 101 组并行探针（冻结 bound） | 完成，~18 min；3 组 verdict 变化（§3） |
| dive pin `sico_compiler_lowers_user_call_in_match_arm_byte_exactly` | 绿（还原后复核，BYTE-EXACT） |
| 固件 `sico_compiler_reproduces_the_frozen_match_site_ledger` | **红**（`:10279`，账本 417 vs 418；保留为回归信号） |
| `census --check` | `LEDGER_STALE expected=418`（账本回退到 HEAD 后的预期态） |
| `git status` | 仅 STEP-0646 的 4 个改动文件 + STEP-0646/0647 两条未跟踪记录（`tests/end-to-end/script-fs-escape.component.wasm` 为他人遗留 untracked，未触碰） |

## 7. 门状态

未翻任何门。门 2 仍 PARTIAL、门 3/6/7 仍 NO-GO、**M22 overall 仍 NO-GO**。本片把 STEP-0646 的「推迟重冻结」从「良性收尾」**改判为「被能力回归阻塞」**，并给出根因与修复定义——这是相对 STEP-0646 的实质推进（避免了一次会把回归洗绿的错误重冻结）。
