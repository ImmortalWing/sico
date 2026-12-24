# M22 自举路线审计与实施建议

**结论为 NO-GO。保留 Rust 对照、独立 IR 验证器、资源上限和自举固定点。调整开发优先级，先确认编译器能收到有边界的完整编译单元，再投入整机优化。** 现有语料、错误分类和局部差分值得保留。继续增加单个语法形状的覆盖率，无法单独证明编译器能生成下一代编译器。M22 维持独立实验，不阻塞 v1.0。

## 成功到底如何判定

以 [ADR-0015 的两次修订](../adr/ADR-0015-compiler-bootstrap-closure-v0.md) 为准。固定同一份有序源码 S、工具链、限额和无环境权限的执行方式。

| 产物 | 证明义务 | 目前能证明什么 |
|---|---|---|
| A = Rust(S) | 种子能构建，身份可复核 | 本机已构建，组件 1,845,315 字节 |
| B = run(A, S) | A 自行编译全部 S，产出可验证、可运行的编译器 | 尚未产出 B，能生成部分应用组件 |
| C = run(B, S) | 同条件再编译，B 与 C 逐字节相同 | 缺 B，无法执行 |
| 独立对照 | A 与 B 经 Wasm 验证，在目标 v1 与自举子集比较类型化结果 | 仅有当前 Rust 与 A 在 v0 的部分对照 |
| 交付 | 真实 B(S) 冷热耗时、燃料、峰值内存、宿主调用和字节数，规范 .sapp、回退、完整回归和独立 CI | 没有合格的整链证据 |

沿用已有门状态。门 1、5 保留原结论，2 部分通过，3、6、7 未通过，4 待实测。外部实现 A 与 B 无须逐字节相同。W4 要求无非法输入被静默接受、拒绝判定一致且结构差异逐项解释，精确复刻 Rust 的全部 span 不在闭合条件内。局部验证不改变任何门值。

## 哪些证据容易被读错

本机为 Windows x64，Rust 1.100.0 GNU，基于 b75edea。以下为本地运行和源码审查。种子摘要为 `7aea13c0ed1cfae3fcc17a0f8939fb0b8c8d725b31ef2d7fbff004639f289420`。

1. **清单和结果是两个维度。** v0、v1 的 235 个路径、源码摘要和接受分类一致，42 个组件摘要均不同，58 项诊断 ID 列表不同。本机逐条用 Rust CLI 构建，235 个退出码均与 v1 对应项相同，42 个成功产物的摘要与两版各自对应项均不同。编译器和工具链身份有差异，不能据此断定语义变坏。没有改写基准，也没有把测试切到 v1。切换须经 owner 授权、版本化重冻结和完整重测。
2. **42 个被测样本中有 20 个没有可比较的组件。** 现有 v0 差分实测 22 个组件与当前 Rust 字节相同且通过验证。空、文本、二进制输入共 66 对结果相同，其中 57 对为普通输出，3 对领域错误、3 对栈限制、3 对 trap。另 60 对未运行。测量测试退出 0 仅表示报告生成完成。193 个拒绝样本本次只核对 Rust 退出码，未证明来宾 W4。
3. **站点、整文件 IR、编译器组件要分别记录。** 549 个匹配站点、136 组仅通过账本新鲜度检查。9 个独立文件中 formatter、parser、compiler_lexer 的 IR 对齐，另外 6 项断言预期拒绝。parser 比较前在两侧剥离模块头，再将两个输出通道拼回 IR，因为单通道上限为 8 MiB。这种测试没有覆盖原样输入的模块装配。[种子测试](../../runner/sico-runner/tests/selfhost_compiler.rs) 的五个源码文件中只有后两项在该单文件口径下对齐。compiler、compiler_parser、codegen 分别拒绝 CALL-TARGET、EXPRESSION、CALL-ARGUMENT。缺导入上下文会影响判断，不能据此要求每个库文件独立编译，更不能把 3/9 当作完成百分比。

### 当前拒绝的 20 个接受样本

| 首个拒绝类型 | 数量 | 复现入口与处理建议 |
|---|---:|---|
| CALL-TYPE | 8 | record-list-of-records、map-set-frequency、script-word-count 等。按目标解析、参数类型、结果布局分别缩减。 |
| EXPRESSION | 6 | modules-report/main、error-propagation、任务与流。先确认模块是否完整提供。 |
| CALL-ARGUMENT / CALL-SHAPE | 2 / 2 | block-solver、stdlib-batch2 以及 for-loop-collections、list-numeric。抽最短正反例，核对实参位置与 IR。 |
| CONSTRUCT-VALUE / GWPACK-OTHER | 1 / 1 | script-http2-request、capability-state-machine。保留明确拒绝，复核值构造与错误分类。 |

这些是首个可见错误，同类错误可能有不同根因。按真实 S 所需的能力排序，语料中与 S 无关的缺口仍须在验收前解决。

## 第一处断点在输入边界

[宿主源码包](../../runner/sico-runner/src/bootstrap.rs) 已定义 SICOBND0、路径顺序、摘要和大小检查。[来宾驱动](../../selfhost/compiler.sico) 的组件模式直接把 stdin 交给 lex_words 和 scalar_ir。[双模块探针](../../runner/sico-runner/tests/selfhost_multimodule_probe.rs) 表明拼接两段模块会被拒绝，同一文本里已有声明时的限定调用能降到 IR。[parser](../../selfhost/parser.sico) 的 module_qualified_declaration_index 找到 use 后再按成员名搜索当前词流。两个不同模块导出同名函数是必须单测的歧义风险。

用同一种子和 80 亿燃料，直接向现有单文本组件入口送入以下三种数据。后两项用于诊断入口是否识别封包，没有模拟一个已经可用的包协议。

| 输入 | 字节 | 观察 |
|---|---:|---|
| script-echo.sico 源码 | 561 | 退出 0，解码产物并实际执行，两个输出流都回显 hello-sico |
| 同一源码的单文件包 | 650 | 退出 122，ERR:E-SH-IR-CONSTRUCT-VALUE |
| 五文件种子源码包 | 2,150,553 | 退出 125，FuelExhausted |

单文件包已能复现入口问题。五文件数据没有经过正确的编译单元处理，不能用它估算 B(S) 成本，也无法从退出 125 推导出发射器是唯一瓶颈。

## 推荐开发顺序

以下为诊断与实施顺序。正式验收沿用 [ADR-0016 A1](../adr/ADR-0016-selfhost-soa-compilation-unit-v0.md) 的标量、formatter、接受语料、完整源码包、闭合验证次序。A1 提到历史 37 项，报告应明确当前 42 项与历史集合的关系，不能删掉新增项来达标。早期探针不跳过前置验收。

1. **定义编译单元入口。** 在现有有界数据通道显式区分单文本与包模式，固定唯一入口标识和有序文件表。原生边界只做封包验证，模块解析、类型与发射仍在来宾。先跑单文件 echo，再跑入口加一个真实依赖。改变依赖返回常量应改变执行结果。错误路径、摘要篡改、重复、环、超限、尾随数据都须在相应边界拒绝。禁止宿主代编译、源码拼接和按文件名特判。涉及新协议先确认 RFC/ADR。
2. **建立模块级符号表。** 以模块标识和成员名联合查找，保存文件 ID 和局部 span。用两个同名导出、缺失导入、参数错型及声明顺序变化的正反例验证。先比 Rust IR 和错误类型，再验证组件并执行。若只在同一段文本可调用，继续修模块层，暂停增加外围语法。
3. **缩短从源到下一代编译器的反馈。** 在上述边界上用小型编译器子集生成可执行产物，让产物编译另一份未参与构建的样本，再检查该样本的输出。独立报告该实验。完整五文件 S 才能产生正式 B，任何子集都不能替代 S。
4. **先分段测量，再改数据结构。** 同一输入分别记录词法、声明索引、IR 构建、验证、发射与输出的燃料、内存及字节数。固定三个尺寸，分别改变调用数与 match 分支数。优先测 parser 的全词流搜索、codegen 的 cgj_member 重复查找和 cgs_match_hex 循环拼接。逐一试验预建索引、片段收集后一次拼装，保留错误与限额测试。只合入能改善端到端资源且差分无回退的改动。若调用分发仍失败，不用加燃料掩盖。
5. **最后证明固定点。** 逐项清零接受缺口和 W4 误接收，授权后对齐目标基准，跑完整 A→B→C。固定 runner 限额、工具身份、源码与包摘要，记录冷、热两组 B(S) 数据和超时取消结果。执行独立 CI 与签包回退验证。失败保留可复现样本，继续使用 Rust 默认入口。

[ADR-0017](../adr/ADR-0017-selfhost-data-model-architecture-v0.md) 已选择记录类型方案，执行时间在 M25 v1.0 完成审计后。当前 Rust 已能运行 List[record]，来宾对同一样例仍拒绝 CALL-TYPE。先让来宾通过该样例，再用一张声明表对比平行数组与记录列表的正确性、燃料、峰值和复杂度。暂不整体重写或更换 S。

## 复核

在有本地调试二进制的 Sico 根目录执行。输入脚本输出三条结果，语义报告查看 summary 和具体拒绝项。两项都是测量工具。

```powershell
python tools/probe-bootstrap-input.py
./tools/verify.ps1 -Scope match
$manifest = 'runner/sico-runner/Cargo.toml'
cargo test --offline --locked --manifest-path $manifest --test bootstrap_bundle --test selfhost_multimodule_probe --test selfhost_module_qualification --test selfhost_local_bounds --test record_types -- --test-threads=1
cargo test --offline --locked --manifest-path $manifest --test selfhost_compiler sico_compiler_lowers_full_ -- --test-threads=1
cargo test --offline --locked --manifest-path $manifest --test selfhost_compiler sico_guest_arena_accommodates_full_parser_selfhost_input -- --test-threads=1
$env:SICO_M22_W3B_REPORT = Join-Path $env:TEMP ("semantic-" + [guid]::NewGuid() + ".json")
cargo test --offline --locked --manifest-path $manifest --test selfhost_compiler w3b_measure_accepted_corpus_semantic_parity -- --ignored --exact --nocapture --test-threads=1
(Get-Content $env:SICO_M22_W3B_REPORT -Raw | ConvertFrom-Json).summary
```
