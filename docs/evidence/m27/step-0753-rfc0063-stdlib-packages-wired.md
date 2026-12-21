# STEP-0753 — 证据：M27 gate 4a — 把四个 RFC-0063 纯 Sico 包接线为可消费（published/consumed cleanly）

日期：2026-12-21。任务：M96（worktree `wt-96`，分支
`feat/stdlibpackages-wire-the-four-rfc-0063-pa`，base `dev`）。本步把
`packages/**` 里四个 RFC-0063 包（`sico:user/json@1`、`sico:user/path-glob@1`、
`sico:user/regex-lite@1`、`sico:user/digest-diff@1`，源码落于 commit `443dd98`）从
「只是存在」变成「可被真实消费」：加锁文件与清单条目、一个仓库外消费方脚本、
以及证明「发布/消费干净」的可执行证据。

背景：gate 4a 的判据是「published/consumed cleanly」。此前没有任何锁文件/清单条目
引用这四个包，也没有包测试之外的消费者；本步补上锁文件 + 提交的 `.sapp` 工件 +
一个导入并运行全部四包接口的端到端消费方脚本，并沿 M7 注册表安装路径
（锁校验 → `sico build` 解析 → runner 链接/实例化）证明其自洽可运行。

范围：`packages/**`（只读引用，不改）、`runner/sico-runner/tests/**`（新增消费方对等
测试）、`tests/end-to-end/**`（新增消费方脚本 + 锁文件 + 工件）、
`docs/evidence/m27/`（本证据）。

---

## 1. 交付文件

| 文件 | 类型 | 说明 |
|---|---|---|
| `tests/end-to-end/m27-stdlib-packages-consumer.sico` | 新增 | 单文件消费方脚本：声明四包接口 v1（`Json`/`PathGlob`/`RegexLite`/`DigestDiff`）+ `use pkg {json,path_glob,regex_lite,digest_diff} version 1 expose …`；op 分发于 `arguments[0]` |
| `tests/end-to-end/sico-lock.json` | 新增 | `sico:source-lock:v0`，四条 `{name,version,path,sha256}`（每条 sha256 = 对应 `pkgs/*.sapp` 的 SHA-256） |
| `tests/end-to-end/pkgs/{json,path_glob,regex_lite,digest_diff}.sapp` | 新增 | 四包确定性构建的开发签名工件（`build_unsigned` + `sign_development(&[7;32])`，无时间戳） |
| `runner/sico-runner/tests/harness_stdlib_packages_consumer.rs` | 新增 | 对等测试：工件新鲜度（确定性重编 == 提交字节）、锁完整性、消费方经提交锁+工件 `sico build` 成功、经 `prepare_program_with_packages` 链接运行、op 矩阵 + 拒绝面 + ReDoS 界 |
| `runner/sico-runner/tests/bootstrap_bundle.rs` | 修改 | 把 `m27-stdlib-packages-consumer.sico` 登记进 post-freeze 语料批次（该测试断言每个 `tests/end-to-end/**` 源都在冻结清单或显式批次；漏登记即红——见 §8） |
| `docs/evidence/m27/step-0753-*.md` | 新增 | 本证据 |

`packages/**` 四个源**未改**（`git diff packages` 为空）。

## 2. 设计要点

- **发布模式 = 提交 `.sapp` + `sico-lock.json`**（镜像 `pilots/log-analyzer/` 的
  `pkgs/*.sapp` + `sico-lock.json`）。锁 schema `sico:source-lock:v0`，由
  `crates/sico-cli/src/packages.rs` 解析（E8012/E8013/E8016 fail-closed 门）；
  生产者盖 `sico:user-interface` custom 段。
- **确定性**：`compile_package_component` 断言编译两次字节一致；
  `build_unsigned` + `sign_development` 无时间戳。因此测试可断言「新构建 == 提交工件
  字节精确」，工件永不过期。
- **消费方脚本（script-v0 单文件）**：op 分发避免为每 case 重新 prepare：
  - `json-roundtrip` stdin JSON → 规范化 JSON；`json-get` argv[1]=指针 →
    规范化子值；
  - `normalize` argv[1]=路径；`glob` argv[1]=pattern argv[2]=path → "true"/"false"；
  - `regex` argv[1]=pattern argv[2]=输入 → "true"/"false"；
  - `sha256` stdin 字节 → 小写 hex；`diff` stdin=A argv[1]=B → SDD1 文本。
  - 退出码：0 = ok、1 = 包拒绝（原因在 stderr）、2 = 用法错误。包拒绝一律
    stdout 空 + stderr 类型化类串（fail closed）。
- **对等测试三层**：
  1. **工件新鲜度**：对每个包，确定性重编 == 提交 `pkgs/*.sapp` 字节。
  2. **锁完整性**：每条锁条目 `sha256` == 其命名工件的 SHA-256。
  3. **可消费性**：把提交的消费方 + 锁 + 四工件拷入临时树，`sico_cli::run`
     `sico build --profile script-v0 -o consumer.component.wasm consumer.sico`
     退出 0；`verify()` 四提交工件（断言纯——`component_imports` 为空），
     `Runner::prepare_program_with_packages` 链接成功，再跑 op 矩阵。

## 3. 已测量与断言的值

| op | 输入 | 期望 |
|---|---|---|
| `json-roundtrip` | ` { "b" : null , "a" : [ 1 , 2 ] } ` | `{"a":[1,2],"b":null}` |
| `json-get /a/1` | `{"a":[10,20,30]}` | `20` |
| `normalize` | `src/a/./b/../c.sico` | `src/a/c.sico` |
| `glob` `src/**/*.sico` | `src/a/b/c.sico` | `true` |
| `glob` `src/*.sico` | `src/a/b.sico` | `false` |
| `regex` `^a+$` | `aaa` / `aab` | `true` / `false` |
| `sha256` | `abc` | `ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad` |
| `diff` A=`a\nb\nc\nd\n` B=`a\nB\nc\nd\n` | — | `SDD1\nadded=1\nremoved=1\ncommon=3\nhunks=1\n@@ -2,1 +2,1 @@\n-b\n+B\n` |

拒绝面（退出码 1、stdout 空）：

| op | 输入 | stderr |
|---|---|---|
| `json-roundtrip` | `1.5` | `json.invalid-input:` |
| `glob` | `src/[z-a]` | `path-glob.invalid-input` |
| `regex` `(a+)+b` | `aaaab` | `regex-lite.unsupported-construct:nested-quantifier` |

diff 期望交叉引用 `harness_digest_diff_package.rs` case 4（同 SDD1 渲染，LCS 路径）。

## 4. regex-lite ReDoS 纪律（已测量界）

`packages/regex-lite/regex_lite.sico` 是线性时间 Thompson NFA（ADR-0021 D7），
回溯构造在编译期拒绝；模拟以 `max_match_steps() = 500` 状态访问为预算
（`regex_lite.sico:52-54`）。本步以对抗语料证明该界：

- `regex (a+)+b` 对 `aaaab` → 编译期拒绝 `regex-lite.unsupported-construct:nested-quantifier`
  （`regex_lite.sico:603-604` 的 `cur_has_q` 检查）。
- `regex a*a*a*a*a*a*a*a*a*a*b` 对 3000 个 `a` → **有界**：`regex-lite.resource-limit`
  （`matches` 的 epsilon 闭包/状态推进循环在每次 `steps` 增量后查
  `max_match_steps()`，`regex_lite.sico:1173-1176, 1241-1244`），而非运行到完成。
  **实测界 = 500 状态访问**，与源码常量一致。

## 5. 验证命令与结果

运行环境：Windows 主机；runner workspace 独立工具链 **MSVC
`1.100.0-x86_64-pc-windows-msvc`**（GNU 工具链在 `ring` 上失败——缺
`gcc.exe`/`dlltool.exe`，故按 STEP-0745 既有裁决用 MSVC）；`CARGO_TARGET_DIR`
指向 C:（D: 空间受限）；`sico` 编译链 = GNU `1.100.0-x86_64-pc-windows-gnu`（根
workspace 配置）。

| # | 命令 | 结果 |
|---|---|---|
| A | `SICO_EMIT_STDLIB_SAPP=1 cargo test --test harness_stdlib_packages_consumer emit_stdlib_package_artifacts -- --ignored --nocapture`（runner workspace，MSVC） | **EXIT 0**：1 passed；写出四 `.sapp`（共 168 KiB）+ `sico-lock.json` 到 `tests/end-to-end/` |
| B | `cargo test --test harness_stdlib_packages_consumer four_rfc0063_packages_are_published_and_consumed_cleanly -- --nocapture` | **EXIT 0**：1 passed；3 层断言全绿（工件新鲜度、锁完整性、可消费性 + op 矩阵 + 拒绝面 + ReDoS 界） |
| C | `cargo test --test harness_json_package --test harness_path_glob_package --test harness_regex_lite_package --test harness_digest_diff_package -- --nocapture` | **EXIT 0**：4 targets 各 1 passed，0 failed（digest-diff / json / path-glob / regex-lite 矩阵） |
| D | `tools/verify.ps1 -Scope docs`（仓库根，Windows PowerShell 5.1） | **VERIFY_OK**（exit 0）：validate-step-0124、validate-v1-version-single-source、user-guide switcher（28 文件 / 14 对）、status-truth guard、`git diff --check`、validate-release-gate-contract 全部 PASS |
| E | `cargo test --test bootstrap_bundle frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle` | **EXIT 0**：1 passed（登记后全绿；未登记时该测试红，负控制成立） |

- A 是单次工件生成测试（`#[ignore]`，需 `SICO_EMIT_STDLIB_SAPP=1`）；正常
  `cargo test` 不写仓库。A 产出即 B 断言的提交字节。
- B 的 `sico build` 走进程内 `sico_cli::run`（无需 runner 二进制），runner 路径用
  `prepare_program_with_packages` 直接（同 `sico run` 的
  `prepare_package → link_packages → instantiate_packages` 序列）。
- C 的四个测试用 GNU/MSVC 无关的纯 Sico 包路径；本片在 MSVC runner workspace 跑
  （见 §5 前置），结果与工具链无关（包编译走 `compile_package_component`）。

## 6. 证据标签与诚实性核对

- **`internal-fixture`**：B/C 在测试内驱动语料与提交工件，可复现，非人工目测。
- **`contract-verified`**：B 的锁校验经 `sico_cli::run` 走真实 E8012/E8013/E8016
  fail-closed 门；四包接口与导出函数在消费方脚本里以 v1 冻结面声明并逐项运行。
- **运行时桥**：B 经 `prepare_program_with_packages` 真实链接/实例化四包组件并运行，
  非仅编译。
- **红线核对**：`packages/**` 未改；无 native 逃生门；无新宿主授权；锁/工件/界均有界
  且确定性（`compile_package_component` 两次字节一致）；消费方零主机权限（四包
  纯——`component_imports` 为空断言）。
- **gate 4a 不闭合**：本步只产出 gate-4a「published/consumed cleanly」的可执行证据；
  门由 tower 闭合（M27 现状：exit gate 4 PARTIAL，4b CLOSED / 4a、4c OPEN）。

## 7. 未运行项 / 如实陈述

- **`tools/verify.ps1 -Scope docs`**：已运行（表 D）——**VERIFY_OK**（exit 0），六项子守卫
  全部 PASS；`git diff --check` 覆盖新增文件空白，`.sapp` 为二进制工件（无 diff 文本）。
- **runner workspace 全量 `cargo test`**：本片只跑受影响目标（A/B/C）。未声称全量绿；
  M27 前序证据（STEP-0743 §4）记载 runner 套件需先构建 process-provider 夹具的前置
  条件与既有噪音；本片不触碰 process/selfhost 自举目标。`verify.ps1 -Scope runner`
  可经 `-Toolchain 1.100.0-x86_64-pc-windows-msvc` 走 MSVC（verify.ps1 有该参数），
  但全量 `-Scope runner` 在本片未跑——片内四包与消费方证据已由 A/B/C 直接覆盖。
- **根 workspace**：本片只新增 `tests/end-to-end/**`、`runner/sico-runner/tests/**`
  与证据，未改根 workspace 源码；根 workspace 的 `cargo fmt`/`clippy` 对新增 `.sico`
  不适用（非 Rust）。`.sapp` 为二进制工件（无 diff 文本）。

## 8. 已发现的 script-v0 下层约束（如实记录）

消费方脚本首跑报
`cannot lower … consumer.sico: unsupported cell redeclared at bytes 7590..7628`。根因：
`diff` op 的 `let text = sico.bytes.utf8_decode(out)` 与 `regex` op 的
`case ok(text)` 绑定**同名函数级 cell**——Sico 的 `match` 模式绑定与 `let` 声明都占用
函数级 cell，同函数内重名即被下层器拒绝（与 STEP-0748 §3 第 4 条「`let` 不能出现在
`else` 分支」同族）。改名为 `diff_text` 后全绿。四包源**未改**；该约束只影响本片新写的
消费方脚本命名。

另一处必需登记：`bootstrap_bundle.rs` 的
`frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle` 断言每个
`tests/end-to-end/**` 源都在 235 项冻结清单或显式 post-freeze 批次中（防无关源
静默加宽 M22 冻结边界）。新增 `m27-stdlib-packages-consumer.sico` 未登记时该测试红；
已按测试自身注释的约定登记（owning STEP-0753），登记后绿。本片未改 235 项冻结清单
（`selfhost/corpus-v0.json` 未动）。
