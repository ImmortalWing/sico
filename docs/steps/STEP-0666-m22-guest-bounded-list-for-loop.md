# STEP-0666: M22 guest 有界 List for-loop 降低

> - status: implementation + local verification complete; W3-b remains open
> - date: 2026-11-28
> - evidence: `internal-fixture`（Windows x64 / Rust 1.100.0 MSVC / wasmparser 0.253.0）
> - scope: guest 前端单层 `List[I64]` / `List[Text]` for-loop、canonical IR 与 Component 差分、失败关闭回归
> - gates: 未翻任何门；M22 overall 仍 NO-GO

## 1. 目标与边界

为 W3-b 的 `for-loop-i64.sico` 与 `for-loop-words.sico` 补齐 guest 前端，不修改 Rust oracle、冻结语料、Runtime 限额或七门定义。

本片只接受函数顶层单次出现的 `for <binding> in <list>:` / `end for`，元素类型限 `I64` 与 `Text`。Map、Set、`List[Bool]`、非 List 主体、嵌套或多重 for、`break` / `continue`、循环变量逃逸继续 typed 拒绝；不把拒绝包装为支持。

## 2. 实施

[`selfhost/parser.sico`](../../selfhost/parser.sico#L21424) 的通用 CFG 路由新增有界 for 帧：

- `gw_for_element_kind` 只识别 canonical `List[I64]` / `List[Text]` 类型；
- 头部严格检查 `for`、绑定、`in`、主体、`:` 五段，拒绝 `_`、重名绑定与内部保留名冲突；
- 主体表达式先求值并写入隐藏 subject local，索引清零；
- 条件块发射 `sico.list.length` / `sico.list.length[I64]` 与 `less_fixed`；
- 循环体发射 `sico.list.get` / `sico.list.get[I64]`、`Result` 的 `ok` 投影和元素 local 写入；
- 尾块用 `checked_add` 递增索引并回边到条件块；
- `end for` 恢复外层帧、封闭 body/header 块，并拒绝循环后使用循环变量。

没有为嵌套 for、多重 for 或非 List 类型增加静默回退。

## 3. runner 差分回归

[`runner/sico-runner/tests/selfhost_compiler.rs`](../../runner/sico-runner/tests/selfhost_compiler.rs#L15422) 新增 `w3b_for_` 家族：

| 测试 | 覆盖 |
|---|---|
| `w3b_for_list_i64_minimal_byte_equal` | `List[I64]` 最小循环 canonical IR 全等 |
| `w3b_for_list_text_minimal_byte_equal` | `List[Text]` 最小循环 canonical IR 全等 |
| `w3b_for_loop_i64_fixture_byte_equal` | 真实 `for-loop-i64.sico` canonical IR 全等 |
| `w3b_for_loop_words_fixture_byte_equal` | 真实 `for-loop-words.sico` canonical IR 全等 |
| `w3b_for_loop_words_fixture_component_byte_equal` | guest / Rust Component 逐字节全等且两侧 validator 接受 |
| `w3b_for_unsupported_shapes_stay_typed_refused` | 8 类越界形状保持 typed 拒绝 |
| `w3b_for_malformed_headers_are_refused` | 4 类畸形头部不得发射 IR |

冷构建回归（`SICO_SELFHOST_COMPONENT_CACHE=0`）：**7 passed / 0 failed**。其中 Component 测试使用真实 runner 执行 guest `--emit-component-hex`，不是仅比较计划或字符串。

## 4. 复现

```powershell
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-msvc'
$env:SICO_SELFHOST_COMPONENT_CACHE = '0'
cargo test --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler w3b_for -- --nocapture
cargo clippy --locked --offline --manifest-path runner/sico-runner/Cargo.toml --test selfhost_compiler -- -D warnings
cargo fmt --all -- --check
git diff --check
```

本机额外通过：根 workspace `cargo fmt --all -- --check`、runner `selfhost_compiler` clippy、三个 Python M22 工具 `py_compile`。

## 5. 门状态与后续

- 门 1/5 GO；门 2 PARTIAL；门 3/6/7 NO-GO；门 4 不沿用 GO；
- 本片只闭合两个 W3-b fixture 的 guest 前端与一个真实 Component 差分，不宣称 W3-b 或严格 frozen-v0 全等；
- 未运行全 workspace、独立 CI 或完整授权 E2E；未 commit/push；
- **M22 overall 仍 NO-GO。**
