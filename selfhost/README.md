# Sico 自举编译器

当前状态为 **NO-GO**。正式入口仍为 Rust 编译器。自举实验可以生成部分脚本组件，尚未证明能生成并运行下一代编译器。

## 如何判定自举成功

按 [ADR-0015 及两项修订](../docs/adr/ADR-0015-compiler-bootstrap-closure-v0.md)，固定有序源码集 S 和资源限制。Rust 构建种子 A，A 编译 S 得 B，B 再编译同一 S 得 C。

- A 与 B 均须通过 Wasm 验证，在 v1 语料和自举源码子集上得到一致的类型化运行结果。**B 与 C 必须逐字节相同**。保留 Rust 对照实现和独立 IR 验证器。
- 对拒绝样本要求零静默误接收、判定一致，并逐项解释结构差异。还需真实 B(S) 预算、规范 .sapp、回归与独立验证。局部 IR 对齐不能代替这些证据。
- [v0](./script-build-corpus-v0.json) 是当前测试读取的构建清单，[v1](./script-build-corpus-v1.json) 是验收目标。两份清单各有 42 个接受项和 193 个拒绝项。切换和版本化重冻结须经 owner 授权。

## 代码与维护

[驱动](./compiler.sico) 的组件模式接收单段源码，调用 [parser](./parser.sico) 和 [codegen](./codegen.sico)。[测试的种子输入](../runner/sico-runner/tests/selfhost_compiler.rs) 还包括 compiler_lexer.sico 和 compiler_parser.sico。formatter、checker 等辅助程序有独立覆盖范围。[源码包编解码器](../runner/sico-runner/src/bootstrap.rs) 校验路径、顺序、大小和摘要。

- parser.sico 和 codegen.sico 同一时间只允许一个写入方。核对 HEAD、工作区和文件摘要，遇到并发修改须按最新快照重验。
- 保留七项验收要求和冻结语料，DIVERGENCE_WAIVER 保持 0。禁止静默降级、上调限额追认成功或用局部结果覆盖冻结工件。重型验证串行运行。
- 在仓库根运行 `./tools/verify.ps1 -Scope match` 可检查匹配站点账本是否过期。数据结构决策见 [ADR-0016](../docs/adr/ADR-0016-selfhost-soa-compilation-unit-v0.md) 和 [ADR-0017](../docs/adr/ADR-0017-selfhost-data-model-architecture-v0.md)。
