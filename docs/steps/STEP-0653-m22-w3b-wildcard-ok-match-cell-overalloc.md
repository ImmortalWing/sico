# STEP-0653 — M22 W3-b 通配-ok match 结果 cell 过度分配：整文件字节分歧根因确诊

> - created: 2026-11-24
> - updated: 2026-11-24（本轮）
> - status: **根因确诊（诊断闭环，未修复）**——guest 对 `case ok(_)` 通配 match 也分配 `#matchN`+payload cell（oracle 用 transient 值 id）；`checked-mul-div.sico` 整文件字节分歧（STEP-0652 §3）由此而来。**未 commit/push；未翻任何门；M22 overall 仍 NO-GO**。
> - supersedes: STEP-0652 §3 的「本地类型推断 bug」初判（**订正**：非类型推断，是 cell 分配）
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.11 C W3-b
> - depends: STEP-0652（整文件首次编译、RETURN-COUNT 门突破）
> - evidence-level: internal-fixture

## 1. 结论（根因确诊）

`checked-mul-div.sico` 整文件编译（STEP-0652）但 IR 分歧（`byte mismatch at 1632; actual_len=59713, expected_len=53018`）。本片把分歧**从「本地类型推断 bug」订正为「通配-ok match 的结果 cell 过度分配」**。

**核心证据（oracle IR 对拍）**：
- fixture 有 **19 个 match**（1–8 `I64.checked_mul` / 9–12 `U64.checked_mul` / 13–16 `I64.checked_div` / 17–19 `U64.checked_div`）。
- **oracle 只为 11/19 个 match 分配 `#matchN` 结果 cell**（#match1,3,5,7,9,11,13,15,17,19,21，对应 match 1,2,3,4,5,9,10,13,14,17,19——全是 `case ok(p)`/`case ok(q)` 具名臂）；**8 个 `case ok(_)` 通配 match（6,7,8,11,12,15,16,18）零 cell**。
- **guest 为全部 19 个 match 都分配**：39 locals vs oracle 23（差 16 = 8 通配 match × 2 cell（result+payload））。
- **订正 STEP-0652 §3**：`#match11` 的 `i64` vs `u64` **不是**类型推断错误——guest 的 `#match11`（range 1919）= fixture match 6（`I64.checked_mul`、正确 i64），oracle 的 `#match11`（range 2489）= match 9（`U64.checked_mul`、正确 u64）；两者是**不同 match**，编号漂移源于 cell 计数差异。

**oracle 对通配-ok match 的降级（最小 fixture dump）**：
```
locals: [failures]                                    ← 零 #match cell
block 0: 5 ins; terminator match{values:[4], arms:[{ok,_→1},{error,_→2}]}   ← subject 用 transient value id 4
```
即 oracle **把 match 结果存进 transient 值 id、通配 payload 直接丢弃、不建持久 cell**。

**通用性确认**：最小通配-ok fixture 在隔离下同样分歧（guest 3 locals vs oracle 1）⇒ 非全函数编号交互，是**通用 guest 行为**。

## 2. 机制（读码定位）

`general_while_function_ir` 的 match 处理无条件注册 cell：
- `parser.sico:18654`：`set gcell_names = append(gcell_names, "#match"+gm_local)`（结果 cell）
- `parser.sico:18671`：`set gcell_names = append(gcell_names, "#match"+gm_binding)`（payload cell，通配时 name=`#match_`）

而 oracle 对通配-ok 用 transient。guest 的 cell 化降级（`read_local`/`write_local`/`project` 经 cell 索引）与 oracle 的 transient 值 id 降级是两种表示，字节不等。

## 3. 修复方向（未实施，不可预设）

`general_while_function_ir`/`gw_match_open_pack` 的 match 降级需**对 `case ok(_)` 通配 match 走 transient 路径**——不建 `#matchN`+payload cell，match subject 结果用值 id 直接作 `match` 终结符的 `values`，payload 丢弃。**关键风险**：named-ok match（`case ok(p)`）必须**保持**现有 cell 路径（oracle 对它们分配 cell），不得回归 417 站账本（全是 named-ok/selfhost 源站点）。

**验证预案**：① 最小通配-ok fixture 转 `assert_bytes_equal`；② 最小具名-ok fixture（现有 `NAMED_OK_BYTE_EQUAL` 类 pin）保持绿；③ `checked-mul-div.sico` 整文件转 `assert_bytes_equal`；④ `census --check` 零翻转（417 站）；⑤ 全量 `selfhost_compiler` 套件。

## 4. 诚实收窄

- 本片**只诊断、未修复**（侵入性改动需专用验证循环，不在本片预算内仓促进行）。
- accepted parity **仍 2/42**；`checked-mul-div` 能编译但非逐字节等同。
- 账本 `LEDGER_CURRENT sites=417`（本片未改 parser.sico；STEP-0651/0652 的两处修复已确认零翻转）。
- `i64.to_text` 独立逐字节 pin 仍缺（STEP-0651 §5.3 遗留）。
- 全量 `selfhost_compiler` 套件未完整跑（STEP-0652 被终止，需重启）。
- GNU 本机仍坏（os error 1006）⇒ MSVC 交叉、权威以 GNU CI 为准；未跑出口整轮/独立 CI。

## 5. 下一轮起点

实施 §3 的 transient 路径（通配-ok match 不建 cell），按 §3 验证预案跑五拍。
