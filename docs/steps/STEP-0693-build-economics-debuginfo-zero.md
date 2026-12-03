# STEP-0693 — 构建经济性：dev profile `debug = 0` 消除 PDB 体积

> status: delivered locally（2026-12-02；构建配置改动，零产品源改动；不翻门；未 commit/push）
> milestone: M22 支持片（构建/验证工具链经济性，非语言能力）
> 关联: [STEP-0317](#) 的 `[profile.dev.package."*"] opt-level = 1` 先例、[STEP-0690](./STEP-0690-m22-match-ledger-offline-freshness-and-resume.md) 增量测量路径、[STEP-0691](./STEP-0691-m22-match-ledger-parallel-measurement.md) 测量耗时归因

## 1. 问题

`sico` 仓库的构建产物一度占到约 48 GiB，其中 `runner/sico-runner/target` 单目录 **31 GiB**。所有者提出「sico 编译程序占空间太大，为什么 Rust 的编译临时文件那么大」。

先做归因，再改配置。归因结论：**体积不来自 sico 源码或账本**（两者均为 MB 级），而来自承载测量的 Rust 宿主工程。

## 2. 归因（实测，非推断）

清理前 `runner/sico-runner/target` = 31 GiB，结构如下：

| 位置 | 占用 | 性质 |
|---|---:|---|
| `target/debug/build/sico-runner/` | 17.0 GiB | **146 个 `<hash>/out` 目录**，每个是一份完整目标产物 |
| `target/debug/incremental/` | 7.8 GiB | 多版本 `.rcgu.o` 累积 |
| 根 `target/tmp/w3b-*` | 5.25 GiB | W3B 测量脚本的整份 target 快照（6 份） |
| 根 `target/ct2-msvc` / `target/parser-opt` | 4.19 / 3.34 GiB | 历史实验 target |
| `target/debug/deps/` | 1.45 GiB | 链接依赖 |

单个 `<hash>/out` 的典型组成（以 `selfhost_compiler` 为例）：

```
selfhost_compiler-<hash>.exe   38 MB
selfhost_compiler-<hash>.pdb  346 MB   ← 体积主项
libsico_runner-<hash>.rlib    179 MB   ← 含完整调试信息
```

四条成因叠加：

1. **完整调试信息**：`runner/sico-runner/Cargo.toml` 的 profile 只设了 `[profile.dev.package."*"] opt-level = 1`，**没有任何 `debug =` 设置**，默认 `debug = 2`（full）。Windows 下每个链接单元生成完整 PDB。
2. **每个目标都静态链接 wasmtime + cranelift**：这些依赖的调试信息在多份目标中各带一遍，所以 PDB 是 exe 的 9–11 倍。
3. **Cargo 新版布局 + 不回收旧 hash 目录**：本仓库 `target/debug/deps` 为空，产物全部落在 `build/sico-runner/<hash>/out/`；指纹每次变化就新建一个 hash 目录，旧目录**永不自动 GC**。实测分布 11/24、11/26、12/1、12/2，**12/1 单日生成 71 份**，对应反复全量测量的一周。
4. **附带项**：`incremental/` 跨版本累积；W3B 脚本把整份 target 当快照复制。

（一处更正：`target/debug/` 根下的 `sico_runner.pdb` 与 `build/.../out/` 中同名文件是**硬链接**（链接数 2），不重复占空间。此前口头称「存两遍」不准确。）

## 3. 改动

`runner/sico-runner/Cargo.toml`，追加/修改 profile（仅此一处，零产品源改动）：

```toml
[profile.dev]
debug = 0

[profile.dev.package."*"]
opt-level = 1
debug = 0
```

注释中写明取舍依据与临时恢复方式（`CARGO_PROFILE_DEV_DEBUG=2` 或 `line-tables-only`，不必改文件）。

## 4. 实测结果

同一台机器、同一命令 `cargo test --no-run --test selfhost_compiler`，改前改后各做一次 `cargo clean` 后的完整重建：

| 指标 | 改前（`debug = 2`） | 改后（`debug = 0`） | 变化 |
|---|---:|---:|---:|
| `target` 总体积 | 3.55 GiB | **1.28 GiB** | **−64%** |
| `selfhost_compiler` exe | 38 MB | 37 MB | 不变 |
| `selfhost_compiler` pdb | 346 MB | **21 MB** | **−94%** |
| `libsico_runner.rlib` | 179 MB | **19 MB** | **−89%** |
| PDB 文件总数 / 总量 | 少量文件 / ≈1.1 GB | 44 个 / **141 MB** | — |
| `incremental/` | 822 MB | 305 MB | −63% |
| 全量重建耗时 | 10m54s | **4m03s** | **−63%** |

构建时间同时下降，是附带收益：PDB 写入属于链接阶段的可观开销。

`debug = 0` 后仍有 21 MB PDB 残留，来自链接器写入的 public symbols（支撑 backtrace 函数名与符号解析），不含行号级调试信息。若要进一步压到最低可加 `strip = "symbols"`，但会连 backtrace 函数名一起丢弃，本次未做。

## 5. 语义影响（实测确认）

改后复跑：

- 投影测试族 `projection_argument_lowers_to_project`：**3 passed / 0 failed（7.48 s）**
- 整文件 pin `sico_compiler_lowers_full_`：**8 passed / 0 failed（8.35 s）**
- `census --check` = `LEDGER_CURRENT sites=503 groups=126 epoch=sico-m22-match-harness-v1`

**不受影响**（逐项说明，含实证）：

| 能力 | 结论 |
|---|---|
| `assert_eq!` 失败信息 | 运行时 `Debug` 格式化，与 debuginfo 无关 |
| panic 的源码位置 | **实测仍输出**：`rustc -C debuginfo=0` 编译的最小程序 panic 输出 `thread 'main' panicked at p.rs:1:20` —— 位置是编译期 `&'static str`（`#[track_caller]`），不走 DWARF |
| `cargo test` 通过/失败判定 | 同上，不受影响（本轮 3/3 + 8/8 实测） |
| wasm 侧 trap 与栈帧 | 走 wasmtime 的 `debug` feature 与 wasm 自身 name/debug section，与宿主 debuginfo 无关 |
| sico 的 `ERR:E-SH-IR-*` 域错误码 | 纯值传递，不依赖符号 |
| 优化级别 / 运行速度 | 由 `opt-level` 决定，`debug` 不改变优化档 |

**受影响**：

| 能力 | 影响 |
|---|---|
| `RUST_BACKTRACE=1` 栈帧 | 函数名保留，每帧缺 `at file:line` |
| 交互式断点调试 | VS Code / lldb 断点、单步、变量查看基本不可用 |
| 采样 profiler | 火焰图大量帧退化为 `??` 或仅函数名 |
| 崩溃 dump 分析 | minidump 无法对应源码 |

本项目当前定位 W5 前沿依赖「编号实证 + typed refusal 错误码 + 阶段计时」，不依赖 backtrace 行号；`unsafe_code = "forbid"` 且错误走 `Result` 传播，段错误/栈溢出风险低。因此该取舍成立。

## 6. 后续操作约定

- 旧 hash 目录不会因改配置自动回收，**必须 `cargo clean` 一次**才能拿到新体积（本步已执行）。
- 测量时保留 `CARGO_INCREMENTAL=0` 可选；本步未改该开关（增量编译对迭代速度更重要，incremental 已从 822 MB 降到 305 MB）。
- 需要符号排查崩溃时，用环境变量临时恢复，不改文件：

```powershell
$env:CARGO_PROFILE_DEV_DEBUG = "line-tables-only"   # 或 "2"
cargo test --no-run --test selfhost_compiler
```

## 7. 诚实收窄

- 未跑全量 296 用例（约 2 h）；只跑投影族 3/3 与整文件 pin 8/8，加 `census --check`。测量路径（`SICO_M22_MATCH_*`）与 verdict/摘要/oracle 逻辑未触碰，故未重跑全量账本测量。
- 体积对比基于本机 `x86_64-pc-windows-msvc`（本仓库 `target/debug` 无 triple 子目录即宿主 toolchain）；GNU 目标的 PDB/CDB 行为可能不同，未验证。
- 未删除根 `target/ct2-msvc`、`target/parser-opt`、`target/tmp/w3b-*` 等历史目录（被 STEP 文档引用，且属所有者裁决范围），本步只改配置并清 `runner` 工作区。
- 未翻任何门，M22 overall 仍 NO-GO；未 commit/push。
