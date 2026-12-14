# M22–M25 回溯方向与代码质量审阅（2026-12-14）

> 触发：owner 指令「继续推进M22-M25，每完成一步需要回头审阅前几步前进方向和代码质量」。
> 审阅对象：STEP-0705 → STEP-0711 七片 + [`m22-route-b-rebaseline-register-2026-12-09.md`](./m22-route-b-rebaseline-register-2026-12-09.md)（Route-B 重基线登记）。
> 性质：**独立证据链回溯审阅**（非重复既有登记）。审阅者与被审步骤非同一会话，结论基于对当前 HEAD 的可执行证据的**重新核对**，不采信任何「已闭合」自称。
> 证据等级：本审阅为 `internal-fixture` 级盘点；引用的每条可执行证据要么在本仓库文件里逐字核对（源码/测试/账本/工具），要么明确标注为「未重跑、仅核对登记」。

## 0. 结论速览

**方向判断（本审阅核心结论）**：STEP-0705→0711 的技术方向在 2026-12-03（owner O1 宣布 M22 stop-loss + Route-B 重基线）**之后**继续推进了 W5 逐函数加宽（STEP-0709/0710），这与 owner 已裁决的方向**相反**。其中 STEP-0711（局部单元上限回落）与 STEP-0708（formatter 缩进）属 M25 门 6 修复面、**方向正确**；但 STEP-0709/0710 的 W5 前沿推进按 Route-B 登记 §2.3 自身已判为「必要不充分……不再追门」，且**结构性无法闭合 W5**（G1 跨模块缺口未做，4/9 文件卡在 `use X.f` + `X.f(...)`）。建议把剩余努力从逐函数加宽转向 Route-B §4（M23 batch-3 立即启）与 G1 跨模块拍平（W5 重启的前置）。

**代码质量判断**：发现 1 项可复现的**账本失效**（MAJOR-1）与 1 项**结构重复**（MINOR-1），均为本次独立重跑才暴露、既有 STEP 未登记：

- **MAJOR-1（未登记）**：STEP-0711 修改 `selfhost/parser.sico` 后**未重冻结 match-site 账本**。独立复跑 `tools/census-m22-match-sites.py --check` 得 **`LEDGER_STALE sites=546 reasons=281`，exit 1** —— 账本对当前 `parser.sico` 已失效（共 281 项站点级偏差：closure-digest / line / function_line 等，含 `general_while_function_ir` 全部站点）。STEP-0711 §7 的「变更文件」清单**不含账本**，即未按 STEP-0687/0690 判据（「改动增删函数必须以固件重测为唯一判据」）重冻结。

**门状态核对**：STATUS/ROADMAP 的 M22 永久 NO-GO、M24 NO-GO、M25 NO-GO（门 3 干净主机 + 门 6 残余 + 门 7 BLOCKED）**与可执行证据一致，未发现「把 typed refusal 误述为进度」**——各 STEP 均诚实写明「整文件尚未 byte-exact / M22 overall 仍 NO-GO」。无 BLOCKER 级发现。

**严重度分布**：BLOCKER 0 / MAJOR 3 / MINOR 9。

---

## 1. 审阅范围与方法

审阅对象与证据基线：

| 对象 | 文件 | 关键登记 |
|---|---|---|
| STEP-0705 | `docs/steps/STEP-0705-*.md` | W5-13 `u64.from_i64` + U64/I64 实参委托；前沿 CALL-TARGET→EXPRESSION |
| STEP-0706 | `docs/steps/STEP-0706-*.md` | owner O1–O6 六项裁决落地 |
| STEP-0707 | `docs/steps/STEP-0707-*.md` | M25 门 3 / 门 6 实测（可复现构建 GO、干净主机 NO-GO、clippy 受缺 `gcc.exe` 阻塞） |
| STEP-0708 | `docs/steps/STEP-0708-*.md` | formatter `while`/`for` 块缩进修（门 6 回归发现） |
| STEP-0709 | `docs/steps/STEP-0709-*.md` | W5-14 infix `<` 分词；前沿 EXPRESSION→CALL-TYPE |
| STEP-0710 | `docs/steps/STEP-0710-*.md` | W5-15 `char_at` 返回 Result 的 match 主体；前沿 CALL-TYPE→RANGE |
| STEP-0711 | `docs/steps/STEP-0711-*.md` | `scalar_ir`/`general_while_function_ir` 252→245 locals |
| Route-B 登记 | `docs/reports/m22-route-b-rebaseline-register-2026-12-09.md` | W5 前沿状态、两硬顶、收敛动作 |

独立核对方法（只读，未改动任何被审对象）：

1. **测试名可追溯**：逐个 grep 核对各 STEP 引用的测试函数名在 `runner/sico-runner/tests/` 存在（全部在位，见 §3）。
2. **代码路径/行号可追溯**：逐个核对 `selfhost/parser.sico` 行号（§3）。
3. **账本状态独立复跑**：`py tools/census-m22-match-sites.py --check`（离线新鲜度判据，STEP-0690 版）——**这是本审阅最重要的独立复跑**，结果见 MAJOR-1。
4. **账本结构与 verdict 分布**：`py` 直接解析 `selfhost/match-component-coverage-v1.json`（546 站 / 136 组 / epoch `sico-m22-match-harness-v1` / verdict 分布）。
5. **局部单元压力**：按函数统计 `parser.sico` 的 `let` 数（general-CFG 下每个非 `#` `let` = 1 个 cell，STEP-0711 模型事实）。
6. **文档间一致性**：STATUS / ROADMAP / 三份计划 / Route-B / dual-impl register 交叉核对。

---

## 2. 发现（按严重度）

### MAJOR-1 — match-site 账本在 STEP-0711 后失效，未按纪律重冻结（可复现，未登记）

- **独立复跑**：`py tools/census-m22-match-sites.py --check` ⇒ `LEDGER_STALE sites=546 reasons=281`（exit 1）。受影响站点至少含 `parser.sico:general_while_function_ir` 全部站点（closure-digest `f30dd6da7357` 偏差）与 `parser.sico:straight_environment_operand_check`（line/function_line 漂移）。
- **根因链**：STEP-0711 对 `parser.sico` 做了 3 类改动——① 新增顶层 `scalar_general_route_count`（`:30890`，被 `scalar_ir` 调用两次）；② `scalar_ir` 内联 6 处单次使用 `*_end_offset = gw_find_code_text(...)`；③ `general_while_function_ir` 内联 7 处 `*_after = next_index(...)`。①②使 `scalar_ir` 的闭包文本变化、③直接改 `general_while_function_ir` 文本 ⇒ 相关闭包 `source_sha256` 全部失效。**账本最后冻结点是 STEP-0710**（`--check` = `LEDGER_CURRENT sites=546 groups=136`），STEP-0711 的「变更文件」清单（§7）只有 `parser.sico` / `selfhost_local_bounds.rs` / STEP 文档，**不含账本**。
- **违反的纪律**：STEP-0687 判据（「`census --check` 只是站点枚举+行号自洽检查，**不能证明账本新鲜**；只要改动增删了函数，就必须以固件重测为唯一判据」）与 STEP-0689/0690（离线判脏 + 断点续测）。STEP-0711 改动**增删了函数**（新增 `scalar_general_route_count`）且改了闭包文本，按判据必须重冻结。
- **影响**：M22 的测量权威基线（546 站账本）目前对 HEAD `parser.sico` 不一致。虽然 M22 已 stop-loss（不翻门），但账本是 Route-B §4.3「重基线时先处置两硬顶」与任何 G1/W5 重启的**前置证据**；在重冻结前，任何引用「`LEDGER_CURRENT sites=546`」的陈述对当前 HEAD 不再成立。
- **为何未被既有步骤发现**：① `verify.ps1 -Scope docs` 不跑 census；② `-Scope match` 依赖 `python` 在 PATH，但 `python` **在** PATH 上、解析为 Microsoft Store App Execution Alias（`WindowsApps`），**运行时**报错「Python was not found…」，本机可用解释器仅 `py`（STEP-0710 §7 已登记 `-Scope match` 报错、以 `census --check` 直跑替代），故 STEP-0711 未跑通任何会暴露该失效的验证面。**这是验证路径的盲区，非单点失误**（见 MINOR-8）。
- **建议**：在 Route-B 重基线（或任何 M22 再入）前，按 STEP-0690 增量路径重冻结（脏组测量 + `census --update`）；或若决定账本退回纯定位工具（2026-11-28 修剪裁决 R1 的延伸），显式废弃而非保留「当前」标签。

### MAJOR-2 — 2026-12-09 的 W5 逐函数加宽与 owner O1 stop-loss 方向相反

- **事实**：owner O1（STEP-0706，**2026-12-03**）宣布「M22 按例外转 stop-loss，Route-B 重基线」，M22 永久 NO-GO。六天后（**2026-12-09**）STEP-0709/0710 仍推进 W5 逐函数加宽（前沿 `EXPRESSION`→`CALL-TYPE`→`RANGE`，仅改 `parser.sico`）。
- **对照**：Route-B 登记（同 2026-12-09）§2.3 自述「W5 逐函数加宽判定：**必要不充分**，与两个硬顶相悖（§2.4），且 owner 已判 M22 NO-GO ⇒ **不再追门**」；§4.1「M23 batch-3 按 route-replan §4 **立即启**（测量消费者已存在）」。即同一份登记在写「不再追门」的当天，被审步骤仍在追门。
- **判读**：STEP-0709 的 `<` 词法修复（`is_punct_byte` 补字节 60）是**独立于 M22 的真实正确性缺陷**（任何经 `is_punct_byte` 的词法都会静默丢弃 `<`），可辩护；但 STEP-0710 的 `char_at` 主体加宽只把前沿推到下一个**预存缺陷**（`general_while_function_ir` 的 `RANGE` 守卫），未闭合任何目标，且新增 **150 行**（:22048-22197）近重复 packer + 4 个账本站点 + 37 个 `let`。**其 ROI 相对 Route-B §4（M23 batch-3 立即启、G1 拍平）为负**。
- **建议**：剩余 M22 努力应停止逐函数加宽，转向 Route-B §4.1（M23 batch-3）与 §4.3（G1 跨模块拍平 + 两硬顶处置）。若确需在 stop-loss 后做收尾性 W5 清理，应显式登记「此为停止前的收尾、非追门」并限定单步。

### MAJOR-3 — W5 逐函数加宽结构性无法闭合 W5；「前沿位置」是误导性进度指标

- **结构事实**：Route-B 登记 §2.3——G1 跨模块**未做**；`compiler.sico`/`checker.sico`/`compiler_parser.sico`/`compiler_semantics.sico` 的自编译依赖 `use X.f` + `X.f(...)`，逐函数加宽**不能**闭合 W5（卡点 `construct_user_call_parts`，`parser.sico:14712`）。STEP-0709/0710 只推进了 `codegen.sico` 这一个文件——而该文件**不在** G1 阻塞集内（它卡在预存 RANGE 缺陷），故本轮加宽对 4 个 G1 阻塞文件**零贡献**。
- **指标缺陷**：「前沿 = 整文件首个 typed 拒绝的行号/函数位置」这一进度指标把「第一个拒绝越靠后」等同于「越接近完成」。实测反例：STEP-0705 §3 预测下一阻塞为 `let` 位置 `from_i64(...)`（parser.sico:26292），STEP-0709 §1 反证**该预测不成立**（整模块上下文中通过，真实前沿是 infix `<`）。更关键的是，前沿连续三次前移（`CALL-TARGET`→`EXPRESSION`→`CALL-TYPE`→`RANGE`）后**三次暴露中两次落在预存缺陷或词法 bug**——STEP-0705 暴露的 `EXPRESSION` 实为 `<` 词法 bug（`is_punct_byte` 缺字节 60）、STEP-0710 暴露的 `RANGE` 是被 `char_at` 掩盖的预存 bug（STEP-0710 §3 诚实判读）；**一次是真实未实现的语言面**——STEP-0709 暴露的 `sico.text.char_at`（返回 `Result[char]`）match 主体，由 STEP-0710 以真实新 lowering 关闭。故不能概称「前沿前移只暴露预存缺陷」——STEP-0710 确为语言面收窄；但「前沿前移」仍可被误读为进度，实际是「发现下一个隐藏缺口」。
- **建议**：若 M22 重启，改用「**函数级 byte-exact 计数**」或「**每个文件的前沿拒绝类别稳定性**」作为主指标，辅以「暴露的预存缺陷数」；并优先做 G1（一次拍平可解 4 个文件）而非继续逐函数加宽（一次只解一个文件的下一步拒绝）。

### MINOR-1 — subject packer 结构重复（6 个同签名近重复函数，150 行拷贝）

- **证据**：`parser.sico` 有 6 个**完全相同 12 参数签名**的 `gw_*_subject_packed`：`gw_list_get_subject_packed`（:19031）、`gw_checked_add_subject_packed`（:19788）、`gw_map_get_subject_packed`（:20277）、`gw_slice_sub_length_subject_packed`（:20475）、`gw_slice_subject_packed`（:20807）、`gw_char_at_subject_packed`（:22048，STEP-0710 新增）。整体骨架一致：点分调用解析 → `(`/`)` 定位 → 实参 a0/a1（参数/cell/字面量）→ `read_local`/`const` 发射 → `checked_add(base,count)-1` 值槽 → `value\ncount\npieces` 返回。
- **具体拷贝痕迹（`gw_char_at_subject_packed` 内）**：① `:22168` 硬编码 200+ 字符 result 类型 JSON 串（`{"kind":"result",..."NumericError"}`）；② 临时变量 `__h_cap`（:22093）与 `__h_cap2`（:22118/:22128/:22147/:22174）被跨用途复用（list.length 结果、text.length 结果、pieces 长度检查），命名暗示手生成；③ 逗号拼接惯用法（`sico.text.length(pieces)` + `concat(",")`）在 :22128-22131、:22147-22150、:22174-22177 **重复 3 次**，未抽 helper。
- **风险**：每个新 match-subject kind 都需再拷贝一份；`a0`（:22089-22110）无字面量分支而 `a1`（:22137-22157）有，不对称性易引入新缺口（`char_at("...", idx)` 这类文本字面量主体当前不会被识别，属潜在未覆盖形状，虽未误判、但为隐式不对称）。
- **建议**：抽公共「subject 打包」骨架（operand 解析 + pieces 拼接 + 值槽），各 kind 只留「intrinsic 名 + result 类型 + operand 规则」差异表；至少把 `gcap_result_ty` 提到共享 helper、抽 `append_piece(pieces, piece)`。

### MINOR-2 — 局部单元上限零余量（`control_while_function_ir` 恰在 248 边界）

- **证据**：STEP-0711 后 `selfhost_local_bounds` busiest = `control_while_function_ir` **248** locals，`248 + 8 == 256` 恰成立，**headroom 0**。独立统计该函数 `let` 数 = 202（非 `#`）、函数体 1222 行（:17727-18948）。
- **风险**：后续**任何**新增 `let` 都会立即破坏守卫（`busiest+8 > 256`）。STEP-0711 已把 `scalar_ir`/`general_while` 压到 245，但 `control_while_function_ir` 一步未动（HEAD 即 248）。这是 Route-B §2.4 登记的「零余量」硬顶。
- **建议**：沿 Route-B §4.3「body-scan 大闭包整体提 helper」方向处理；且这是**下一步任何 `parser.sico` 改动的第一约束**——在重冻结账本的同时必须同步确认 `control_while_function_ir` 不增 `let`。

### MINOR-3 — `RANGE` 守卫行号脆弱（源码长度敏感）

- **证据**：`parser.sico:24889-24890` 的 `if U64.equal(gr_start, sico.bytes.length(src)):`（:24889）`return "ERR:E-SH-IR-RANGE"`（:24890）——守卫与**整份源码长度**比较，故触发行随 `parser.sico` 自身长度漂移。**注意**：本报告初稿与 STEP-0710 §3 都写 `:24893-24895`，实测守卫在 **:24889/:24890**（:24893 为 `let gr_pack = gw_rhs_packed(...)`、:24895 为 `return gr_pack`），两处引用同差 4 行（见 MINOR-9）。整文件 pin（`selfhost_compiler.rs:17652-17708`）因此只在**错误类型**上稳定，行号不可作为断言。
- **风险**：任何对 `parser.sico` 的增删都会移动该错误行；依赖「精确行号」的后续排障/断言会误判。已诚实登记于 STEP-0710，属已知限制而非隐藏缺陷。
- **建议**：把该守卫按「**函数名 `general_while_function_ir` + 错误码 `ERR:E-SH-IR-RANGE`**」断言（本报告即如此引用），避免对全局源码长度与行号敏感。

### MINOR-4 — `parser.sico` 持续增长（+2425 行 / +7.7%）

- **证据**：`parser.sico` 行数 64185b3（M24 解耦提交）**31379** → 18ad1ec（STEP-0676~0704）**33622** → 616f6fb（STEP-0705~0711）**33804**，两个提交区间 **+2425 行（+7.7%）**；`codegen.sico` 稳定 11057（零改动，STEP-0711 单写约束保持）。当前 `parser.sico` 共 276 个函数 / 33804 行（均 122 行/函数）。
- **风险**：增长直接推高闭包 `source_sha256` 失效面（每次改动触发账本重冻结）+ 推高 `control_while_function_ir` 等大函数的 `let` 数（MINOR-2）+ 使行号脆弱守卫更脆弱（MINOR-3）。
- **建议**：把「`parser.sico` 函数数 / 行长」纳入每次 M22 改动的硬性登记项；超过阈值（如 300 函数）时优先拆分而非继续加宽。

### MINOR-5 — 账本 verdict 分类新增 `Timeout` 类（36 站 `FuelExhausted`→`Timeout`）

- **证据**：STEP-0709 §7 记录 verdict 分布相对 HEAD：`FuelExhausted` 436→**400**、`Timeout` **0→36**（其余 component-equal 76、guest-refused 5、closure-too-large 25 不变）。`Timeout` 是**墙钟上限判决**，非语义 verdict（STEP-0675 的分布为 **503 站**：402 `FuelExhausted` / 71 `component-equal` / 25 `closure-too-large` / 5 `guest-refused`，**无 Timeout**；473 为 STEP-0675 的步前计数、分布实测在 503 站）。
- **独立核对**：当前账本 546 站分布 = FuelExhausted 400 / Timeout 36 / component-equal 80 / guest-refused 5 / closure-too-large 25（80 = STEP-0709 的 76 + STEP-0710 新增 4 个 char_at 站，闭环一致）。**Timeout 36 站 = 账本 6.6% 的 verdict 属负载敏感判决**，非源码属性。
- **风险**：`Timeout` 站点的 verdict 在同一源码 + 不同负载下可能不同（本机负载 + `parser.sico` 增大所致，STEP-0709 如实登记）。账本「pending=0 / LEDGER_CURRENT」宣称因而对 36 站**弱化**——这些站未得到稳定的语义判决。
- **建议**：在 Route-B 重基线时对 36 个 Timeout 站显式处置（拆分闭包 / 提高上限 / 登记为「未测量」而非 `Timeout`）；不要把 `Timeout` 当作「已测量」计入闭合宣称。

### MINOR-6 — 双实现登记册与 Route-B 对 `parser.sico` 的整文件分类不一致（2/8 vs 3/9，且 §2 表两处陈旧）

- **证据**：`dual-implementation-register-v1.md:61` 写「`selfhost/` **2/8** 文件 byte-exact」；Route-B 登记 §5（:59）写「整文件 byte-exact 为 **3/9**（`formatter.sico`、`parser.sico`、`compiler_lexer.sico`）」。
- **根因（订正）**：分歧**不是**分子漏计 `compiler_lexer.sico`——dual-impl §2 表（:26 `formatter.sico`、:27 `compiler_lexer.sico`）恰好 **2** 行 byte-exact，分子「2」与表内自洽。真正缺口是**对 `parser.sico` 的分类分歧**：dual-impl:34 判「按函数覆盖（无整文件 pin）」，而 Route-B §2.1（:20）以 `sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`（STEP-0495 双通道 IR 拼接 == oracle，STEP-0711 复跑 ok，def `selfhost_compiler.rs:6660`）判其 **byte-exact**。另分母「8」陈旧（`dual-impl:22` 自述「`selfhost/` 共 8 个 `.sico` 文件」，§2 表 :24-34 实列 **9** 行）。
- **§2 表另两处陈旧（本报告 §1 method 6 交叉核对遗漏）**：`dual-impl:32` `codegen.sico` 记「`EXPRESSION`（`cg_stream_alias_entry_hex:259-271`）」——当前前沿为 `RANGE`（Route-B §2.2）；`dual-impl:34` `parser.sico` 记「匹配账本 **511 站 / 129 组**（STEP-0696）」——当前 **546 站 / 136 组**（STEP-0710）。
- **建议（自洽化）**：按 Route-B §2.1 口径把 dual-impl §2 :34 的 `parser.sico` **改判为 byte-exact**（引用模块 IR 分流 pin，STEP-0711 复跑 ok），§4 :61 同步为「**3/9**」、§2 :22 为「**9 个**」、:32 为「`RANGE`（`general_while_function_ir` 的 `return_expression_start` 守卫）」、:34 前沿注为「546 站 / 136 组（STEP-0710）」；与 Route-B §5/§2.1/§2.2 一致。

### MINOR-7 — 门 6 clippy 解除结论无独立 STEP 溯源（仅 STATUS 一行）

- **证据**：STATUS（M25 行）「门 6 = `selfhost_local_bounds` 已闭合（STEP-0711）+ clippy 阻塞已消（2026-12-09 复测：`RUSTUP_TOOLCHAIN` 未设、活动工具链 MSVC、`ring` 用已装 `cl.exe` 编译，全量 `cargo clippy -D warnings` 零错误…）」；但 **STEP-0707 §3**（2026-12-03/04）记 clippy exit 101 因缺 `gcc.exe`（GNU 工具链下 `ring` build script），**Route-B §3** 写「门 6 剩余唯一阻塞 = 缺 `gcc.exe`」——**STEP-0711 §6 不含** gcc.exe/门 6 声明（只记 `codegen.sico` 未 byte-exact、M22 仍 NO-GO）。两者（GNU 需 `gcc.exe` vs MSVC 用 `cl.exe`）**不矛盾但未闭环**：clippy 解除的结论仅出现在 STATUS 一行，**无 STEP 文档、无命令输出**。
- **风险**：门 6 的「clippy 阻塞已消」是 v1.0 release 判断依据之一，却无独立证据件；若工具链在 CI 上回到 GNU，`gcc.exe` 阻塞将复现（`ring` build script 需要 C 编译器）。
- **建议**：补一份门 6 复测 STEP（含 MSVC 工具链下 `cargo clippy -D warnings` / `fmt --check` / `module-boundaries` 实际输出），或显式注明「clippy 解除仅在本地 MSVC 工具链下成立，非跨主机主张」。

### MINOR-8 — `verify.ps1 -Scope match` 在本机不可跑（`python` 为失效的 WindowsApps 别名桩），账本失效未被任何验证面捕获

- **证据**：STEP-0710 §7「`verify.ps1 -Scope match` 因 `python` 不在 PATH 报错，底层 `census --check` 直跑替代」；STEP-0709 §7「`verify.ps1 -Scope match` 的包装因 `python` 不在 PATH（仅 `py`）报 `Count` 属性错」。本审阅亦以 `py` 直跑 `census` 才暴露 MAJOR-1。**机制精确化**：`python` **在** PATH 上，但解析为 Microsoft Store App Execution Alias（`.../WindowsApps/python`）——它**运行时报错**「Python was not found; run without arguments to install from the Microsoft Store…」（本审阅首跑即遇此错），非「不存在」。`tools/verify.ps1:127` 以 `& python …` 调用，故 `-Scope match` 确实无法运行；本机可用解释器为 `py`。
- **风险**：`-Scope match` 是唯一会把「账本新鲜度」纳入验证器的面；它不可跑 ⇒ 账本失效**静默**（MAJOR-1 因此未被 STEP-0711 捕获）。
- **建议**：把 `tools/validate-step-0124.ps1` / `verify.ps1 -Scope match` 的 Python 解析改为 **`py` 优先 / `python` 回退**（或先探测别名桩并跳过），而非假设 `python` 缺失；至少在 STEP 模板里强制「账本改动必须附 `census --check` 直跑输出」。

### MINOR-9 — Route-B 登记与双实现登记册的 `parser.sico` 行号引用错误（3 处实例 / 2 个错误值）

- **证据**：`parser.sico` 的两处错误行号值在**两个文档**里重复：
  1. **Route-B 登记 §2.2**（`m22-route-b-rebaseline-register-2026-12-09.md`）：`compiler.sico` 卡点写「`construct_user_call_parts`（parser.sico:14158）」，实际定义于 **parser.sico:14712**（`:14158` 落在另一函数 `straight_cell_function_ir`（:13222 起）体内）；**同表** `codegen.sico` 卡点写「`return_expression_start` 守卫（parser.sico:24893）」，实际守卫在 **parser.sico:24889/24890**（:24893 为 `let gr_pack = gw_rhs_packed(...)`）。
  2. **双实现登记册**（`dual-implementation-register-v1.md:28`）：`compiler.sico` 行重复「`construct_user_call_parts:14158`」（同错，实际 :14712）。
  合计 **3 处引用实例 / 2 个错误值**（`:14158`、`:24893`），而非「仅一处」。**同一登记 §2.2 的其余 4 处**（`lossless_tokens` :5-8、`count_byte` :195-206、checker `main` :28-42、parser_driver `main` :33-49）**逐字命中**。
- **影响**：G1 卡点行号（G1 跨模块缺口定位的直接依据）与 RANGE 守卫行号（源码长度脆弱缺陷的定位）都引用错误，会误导排障入口。
- **建议**：更正 Route-B §2.2 为 `parser.sico:14712` 与 `parser.sico:24889`、双实现登记册 :28 为 `parser.sico:14712`（并复跑 `sed -n` 逐字核对其余引用）；同时把「引用行号必须对当前 HEAD 逐字复核」纳入 STEP 写作纪律（STEP-0668 §15 曾做过 21 处行号逐一验过、修正 4 处，本处即同类漂移；STEP-0710 §3 的 `:24893` 亦同漂移）。

### 核对为正面的结论（供参考，非发现）

- **无「typed refusal 误述为进度」**：STEP-0705 §6、0709 §6、0710 §6、0711 §6 均写明「整文件尚未 byte-exact / M22 overall 仍 NO-GO / 未翻门」；Route-B §5「其余 6 文件为类型化拒绝 pin，无静默回退/降级（错误类型稳定）」。诚实性红线未被突破。
- **STEP-0711 的行为奇偶回归是真实证据**：`sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly`（`selfhost_compiler.rs:6660`）是对整份 `parser.sico` 模块 IR 的 guest↔Rust oracle 字节比对（`--emit-ir-split` 双通道拼接），STEP-0711 复跑 ok 且 `codegen.sico` 零 diff——**改动确实未改变行为**，局部上限回落是纯结构优化。这一点是 STEP-0711 的核心价值，方向正确。
- **账本数字闭环**：546 站 / 136 组 / epoch `sico-m22-match-harness-v1` 与 STEP-0710 §7 一致；`EXPECTED_SITES=546`（`census-m22-match-sites.py:256`）与固件两处断言（`selfhost_compiler.rs:12020/12273`）一致；verdict 分布 400/36/80/5/25 与 STEP-0709 §7 + STEP-0710 新 4 站闭环一致。

---

## 3. 各 STEP 证据核对表（claimed → independently verified）

| STEP | 声称（关键） | 独立核对 | 结论 |
|---|---|---|---|
| 0705 | 前沿 CALL-TARGET→EXPRESSION；`u64_from_i64_with_a_nested_bytes_at` 1/0；账本 542 站不变 | 测试名在位（`selfhost_compiler.rs:2514`）；前沿推进描述与 pin 注释（:17672-17685）一致；账本 546 站 ≠ 0705 的 542（后由 0710 增至 546，非矛盾） | ✓（可追溯） |
| 0706 | O1–O6 全部推荐项 A；M22 永久 NO-GO | dual-impl register §2.1、M25 计划 §2 注记、M24 计划 §3 注记均一致 | ✓ |
| 0707 | 门 3 可复现构建 GO（`SOURCE_DATE_EPOCH` 固化）；干净主机 NO-GO；clippy 受缺 `gcc.exe` | `.cargo/config.toml` 含 `[env] SOURCE_DATE_EPOCH`；门 3/门 6 状态与 STATUS 一致 | ✓（除 MINOR-7 clippy 溯源） |
| 0708 | formatter 补 `While→11`/`For→12`；尺寸 pin 29091→29419 | `formatter.sico` 含 `While→11`/`For→12` 两表；`selfhost_compiler.rs:5386`（`sico_compiler_emits_the_whole_formatter_component_byte_exactly`，def :5351）测试在位 | ✓ |
| 0709 | `<` 词法修复；前沿 EXPRESSION→CALL-TYPE；`parser.sico:3299` 谓词门 | `parser.sico:3299` = `return "ERR:E-SH-IR-EXPRESSION"`（`gw_compare_packed` 谓词门）✓；`is_punct_byte` 含字节 60 ✓ | ✓（含 MINOR-5 Timeout） |
| 0710 | 前沿 CALL-TYPE→RANGE；`gw_char_at_subject_packed`（:22048-22197）；账本 546 站/136 组 | `parser.sico:22048` 函数起始精确命中；`parser.sico:19350` = `gca_subject_kind` 的 `CALL-TYPE` 拒绝 ✓；pin 断言 `ERR:E-SH-IR-RANGE`（:17704）✓；账本 546/136 ✓ | ✓（含 MINOR-1/3） |
| 0711 | `scalar_ir`/`general_while` 252→245；`codegen.sico` 零 diff；`selfhost_local_bounds` 1/0 | `scalar_general_route_count` 在 `parser.sico:30890` ✓；`codegen.sico` 11057 行稳定（零 diff）✓；`selfhost_local_bounds.rs:14` 测试在位 ✓ | ✓（但 **MAJOR-1 账本未重冻结**） |
| Route-B | 3/9 byte-exact；`control_while_function_ir` 恰 248；546 站/136 组；门 6 剩 `gcc.exe` | 9 文件实存 ✓；独立统计 `control_while_function_ir` let=202（= 局部单元数下限；「恰 248」为 STEP-0711 测试输出判读，**非**独立佐证）✓；账本 546/136 ✓；门 6 `gcc.exe` 与 STATUS M25 行不一致（MINOR-7） | ✓（除 MINOR-6/7） |

**未重跑项（如实声明）**：STEP-0705/0709/0710/0711 声称的全量 `selfhost_compiler` 套件（312–313 passed）与 STEP-0711 的 ~106s 行为奇偶、`selfhost_local_bounds` 1/0 均**未由本审阅重跑**（单次全量 ≥ 2h，超出审阅预算）；本审阅以「测试函数在位 + 断言文本一致 + 账本独立复跑」为核对基线，未重跑处已逐条标注。

---

## 4. 方向建议与推荐下一步顺序

**推荐顺序（按对 v1.0 release / 收敛的价值降序）**：

1. **M25 门 3 干净主机（Sandbox D1–D3）**——O4 沙箱已启用、`RestartNeeded=True`，重启时点 owner 安排；这是门 3 唯一未闭合子项，也是 v1.0 release 判 GO 的前置。**owner 裁决 + 外部时点**，非本仓库自推进项。
2. **M25 门 6 全量 `cargo test` 复测**——门 6 残余 = 全量 cargo test（wasmtime 联网 + D2D 冻结摘要宿主一致性）。D2D 摘要漂移已被 2026-12-01 更正登记为「evidence-host-local 授权行为，非回归」，但门 6「一条命令 M0–M24 全绿」仍被其阻；需明确口径（在匹配冻结宿主的 CI evidence host 上判绿，或登记为已知宿主差异）。
3. **账本重冻结（或显式废弃）**——MAJOR-1 处置；Route-B §4.3「重基线时先处置两硬顶」的前置。**唯一 M22 侧必须立即做的事**（因它使 M22 证据基线失效）。
4. **M23 batch-3（Route-B §4.1）**——owner 已裁「立即启（测量消费者已存在）」，至今未启；这是 owner 指定方向的第一顺位，**优先级高于一切 M22 W5 工作**。
5. **G1 跨模块拍平（Route-B §4.3 前置）**——若 M22 重启，先做 G1（一次解 4/9 文件），而非继续逐函数加宽（MAJOR-3）。
6. **M24 门 3/6/7（M24 overall）**——M25 §3 门 3 的「native UI library mechanism」按 STEP-0706 O3 注记指 G1–G6 机制面，**不依赖 M24 overall**；故 M24 overall 的 roster/门 6/7 可后置，不阻塞 v1.0 release。

**不建议**：继续 W5 逐函数加宽（STEP-0709/0710 模式）。其与 O1 stop-loss 相反（MAJOR-2）、结构性无法闭合 W5（MAJOR-3）、每步都推高账本重冻结面与局部单元压力（MINOR-2/4/5）。

---

## 5. 什么会证伪本审阅

- **MAJOR-1 被证伪**：若在 STEP-0711 的 `parser.sico` 改动**之后**确有一次账本重冻结（`census --update` 收口 + `--check` = `LEDGER_CURRENT`），则本审阅的「未重冻结」结论不成立。**可复现**：`py tools/census-m22-match-sites.py --check` 当前返回 `LEDGER_STALE sites=546 reasons=281`；若返回 `LEDGER_CURRENT` 即证伪。
- **MAJOR-2/3 被证伪**：若 owner 在 2026-12-03 O1 之后另有裁决「M22 继续逐函数加宽」并登记，或 Route-B §2.3 的「不再追门」被撤销，则「方向相反」结论需撤回。
- **MINOR-5 被证伪**：若 `Timeout` 36 站在同一源码 + 不同负载下复测为稳定语义 verdict（非负载敏感），则「负载敏感」判读需撤回。
- **MINOR-6 被证伪**：若 dual-impl register 的「2/8」实指另一口径（如「8 个需自编译文件中的 2 个」，排除某文件），则需按该口径重新核对。
- **整体被证伪**：若本审阅所引的行号/测试名/账本数字与 HEAD 在审阅后发生位移（后续提交改动 `parser.sico` / `selfhost_compiler.rs` / 账本），则核对基线需以审阅时点（2026-12-14，基线 `dev` = `616f6fb`）为准重取。

---

## 6. 审阅者注

本审阅为只读回溯，**未修改任何被审对象**（`selfhost/`、`runner/`、账本、STATUS/ROADMAP/计划/既有 STEP/dual-impl register 均未动）。被审步骤的诚实性总体良好——所有「仍未完成」都写明了；本审阅的价值集中在 **MAJOR-1（账本失效，独立复跑才暴露）** 与 **MAJOR-2/3（方向与指标）** 三点，均非「重复既有登记」。审阅结论为 `internal-fixture` 级，引用测试直跑证据见各 STEP 文档，未重跑处已逐条声明。
