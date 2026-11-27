# STEP-0648 — M22 W3-b 并行 match-site 测量驱动器版本化入库（解除 STEP-0647 §5 记录的工具违规）

> - created: 2026-11-23
> - updated: 2026-11-23 (chunker + 并行驱动器入库 + 机制冒烟测试 + census 端到端消化验证完成)
> - status: delivered locally（support/tooling step，internal-fixture 证据；**未 commit/push；未翻任何门；M22 overall 仍 NO-GO**）
> - supersedes: none
> - owner: M22
> - parent-plan: [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) §10.7 R3/R4（W3-b 语料逐条）
> - depends: STEP-0647（账本重冻结被 STEP-0646 能力回归阻塞；§5 记录并行测量工具为 `target/tmp/` scratch、未版本化，违 AGENTS §10.2）
> - evidence-level: internal-fixture

## 1. 目的

STEP-0647 §5 诚实收窄记录：当时用于全量重冻结测量的 8 路并行驱动器是 `target/tmp/` 下的一次性 scratch，**未版本化入库**，违 AGENTS §10.2「可复现验证器必须版本化到 `tools/`」。而阻塞解除的下一步（在 guest 当前降级子集内重新推导 STEP-0646 的 ok 臂用户调用降级）**必须复跑并行测量**才能验证 closure 字节等同——没有版本化的驱动器，下一实现片就无法可复现地收口。

本片把并行测量能力版本化为两个 `tools/` 脚本，并做机制验证（不跑全量 101 组 ~15 min 测量，那属于下一实现片的收口证据）。

## 2. 变更面（仅新增 2 个工具脚本，零产品源改动）

| 文件 | 作用 |
|---|---|
| `tools/m22-match-ledger-chunks.py` | 从冻结账本 `selfhost/match-component-coverage-v1.json` 确定性分 chunk：组键 `(path, function)`、按 verdict 加权（component-equal=3 / closure-too-large·guest-refused=1 / 其余=2）、按账本序轮转发牌并朝最轻 chunk 破平；写 `<prefix>.chunk-<k>.txt`（每行一个函数名）+ `<prefix>.manifest.json`（含账本 SHA-256 供审计）。 |
| `tools/measure-m22-match-sites-parallel.ps1` | 并行驱动器：调 chunker 分片 → 每个 chunk 启一个 `sico_compiler_probes_the_match_site_closure_bound` 探针进程（各隔离 `TMP`/`TEMP` scratch，报告 `%TEMP%/sico-m22-match-coverage/actual-probe.json` 天然不冲突）→ 合并各 worker 报告为一份 `actual-refreeze.json`（键 `(path, function)`，冲突即 abort 而非静默择优）。支持 `-OnlyFunctions` 外科式子集（修复后只需重测单组）、`-Chunks`。 |

## 3. 关键设计点（踩坑即记录）

- **探针报告硬编码**：`match_write_actual_report` 写 `%TEMP%/sico-m22-match-coverage/actual-probe.json`（`std::env::temp_dir()`），无报告名 env 覆盖 ⇒ 并行隔离靠**每个 worker 独立 `TMP`/`TEMP`**，驱动器从各 worker scratch 目录收集后合并；不依赖任何未暴露的开关。
- **冻结 bound 不上调**：驱动器只调探针（默认即冻结 256fn/1MiB），不触碰限额，守 owner D-B。
- **宿主无关**：PowerShell 7（pwsh）本机未安装 ⇒ 驱动器用 `(Get-Process -Id $PID).Path` 解析当前宿主可执行文件，子 worker 用同一宿主，pwsh 7 / Windows PowerShell 5.1 均可跑。
- **合并输出格式**：census `load_actuals()` 用 `json.loads` 后按**数组**遍历 ⇒ 合并产物须顶层数组；Windows PowerShell 5.1 的 `ConvertTo-Json` 会把单元素数组解包成裸对象、且 `Set-Content -Encoding utf8` 写 BOM ⇒ 用 `@(...)` 强制数组 + 检测被解包则重新包裹 + `[System.IO.File]::WriteAllText` 写无 BOM UTF-8。
- **worker 脚本生成**：`Set-Content` 收字符串数组会逐元素成行，但拼接式构造会把多条语句挤一行（首次冒烟即因此失败、worker 日志为空）⇒ 显式 `-join "`n"`；且子 worker 无仓库 cwd ⇒ 测试二进制须 `(Resolve-Path)` 转绝对路径。
- **census `SICO_M22_MATCH_ACTUAL` 是文件名不是路径**（`ACTUAL.with_name(name)` 解析到 `%TEMP%/sico-m22-match-coverage/` 下）⇒ 用驱动器产物须先拷到该目录再传 basename。

## 4. 验证（本片实际跑过）

| 检查 | 结果 |
|---|---|
| chunker `--chunks 8` | `CHUNKS groups=101 chunks=8 weights=[34,30,31,33,33,30,31,31]`，8 个 chunk 文件 12–13 行、合计 101，均衡 |
| 驱动器外科式冒烟（`-OnlyFunctions scalar_ir`，closure-too-large ~20s，冻结 bound） | worker `MATCH_CLOSURE_PROBE_DONE groups=1 ... ok`；`MERGED groups=1`；合并产物顶层 list、无 BOM |
| census 端到端消化合并产物 | 拷到 `%TEMP%/sico-m22-match-coverage/actual-refreeze.json` + `SICO_M22_MATCH_ACTUAL=actual-refreeze.json census --check` ⇒ `LEDGER_STALE`（census 正确解析数组；STALE 是预存红钉 EXPECTED_SITES=418 vs 账本 417，与驱动器无关） |

## 5. 诚实收窄

- **未跑全量 101 组并行测量**：本片只验证机制（单组冒烟 ~20s），全量收口测量（~15 min）属于下一实现片（重推导降级后）的收口证据，不在本片。
- **未验证 8 路真并行扩展性**：冒烟是单 worker；多 worker 的报告隔离/合并冲突检测逻辑已实现但只在单组路径上跑过，全量并行时的墙钟收益待下一片实测。
- 零产品源改动（`selfhost/parser.sico` 未动）；账本红钉（`checked_arithmetic_match_ir` 能力回归）**未修**，本片只提供修复后重测所需的版本化工具。
- 未跑出口整轮/独立 CI；未 commit/push。

## 6. 门状态

未翻任何门。门 2 仍 PARTIAL、门 3/6/7 仍 NO-GO、**M22 overall 仍 NO-GO**。本片是支持片：解除 STEP-0647 §5 的工具版本化违规，为「重推导 ok 臂用户调用降级 → 复跑并行测量 → 真正重冻结」这条阻塞解除路径备好可复现验证器。