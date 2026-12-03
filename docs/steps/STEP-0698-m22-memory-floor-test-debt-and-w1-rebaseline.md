# STEP-0698 — 内存模型修订后的测试债对账 + W1 规模探针重基线

> status: delivered locally（2026-12-03；测试面 + 证据面改动，**零产品源改动**；不翻门；未 commit/push）
> milestone: M22 支持片（W1 证据面 + 测试债；不推进 W5 自举前沿）
> 关联: `cd5ad33`（2026-11-28，RFC-0029 amendment：`INITIAL_MEMORY_PAGES = 64`）、`bf08614`（provenance fixture 重基到 4 MiB）、[STEP-0516](./STEP-0516-m22-w2-s5-w1-scale-feasibility.md)、[STEP-0548](./STEP-0548-m22-w2-p0-assembly-scale-precheck.md)、[STEP-0667](./STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md) §36 条既有失败、[STEP-0697](./STEP-0697-m25-release-gate-adjudication.md) §3 门 6 PARTIAL

## 1. 触发

`cd5ad33`（2026-11-28）把 guest 线性内存从「声明 `minimum == maximum` = 33,792 页 = 2,214,592,512 B，永不增长」改为「声明 `minimum` = 64 页 = 4 MiB、`maximum` = 33,792 页，按需 `memory.grow`，越界 fail-closed（`unreachable`）」。`bf08614` 随后把 provenance fixture 的预算重基到 4 MiB。

代码面已经一致，**测试面与证据面没有跟上**：runner workspace 全量（42 targets）中 **3 个 target 红**，另有 1 个时序 flake。前两项的失败形态都是「实测 4,194,304 ≠ 期望 2,214,592,512」，直接指向旧内存模型。

这条债不是本片新引入的：STEP-0667 已登记「`cd5ad33` 之后 36 条尺寸 pin 失效」，本片处理的是同一根因在**语义断言**上的残余（不是字节尺寸）。

## 2. 逐项事实与修法

| # | 位置 | 旧断言（失效） | 现测事实 | 修法 |
|---|---|---|---|---|
| 1 | `tests/provenance_runtime.rs::narrowed_by_maps_the_frozen_budget_and_never_widens` | `narrowed.memory_bytes == 2_214_592_512`（字面量） | fixture 预算 `max_memory_bytes = 4_194_304`（`bf08614` 重基），`min(default 2560 MiB, 4 MiB) = 4 MiB` | 断言改为 `== sico_codegen_wasm::SCRIPT_MEMORY_BYTES`（floor 常量），把「fixture 预算 == Script 内存下限」这层关系钉住，而不是钉一个会随 floor 漂移的字面量；模块文档同步说明 floor 从 2,214,592,512 B 移到 4,194,304 B |
| 2 | `tests/runner.rs::trap_fuel_memory_and_malformed_guests_fail_closed_and_host_survives` | 内存上限 8 MiB 时 `echo` guest 必须闭锁（`MemoryLimit`/`Launch`/`Incompatible`） | 8 MiB > 新 floor 4 MiB ⇒ 实例化成功并正常退出（`Output(exit 0)`），断言失败 | 上限改 2 MiB（仍低于 floor，保留「低于声明下限必须闭锁」的原意）；注释写明旧值 8 MiB 现在会通过 |
| 3 | `tests/m22_scale_probe.rs::the_one_megabyte_emission_scale_is_measured` | 实测内存下限 `== 33_792 * 65_536` | 实测下限 **4,194,304**（= 64 页 floor） | 拆成 `DECLARED_INITIAL_MEMORY_BYTES = 64 * 65_536` 与 `DECLARED_MAX_MEMORY_BYTES = 33_792 * 65_536`；断言下限 == initial，并加一条 `initial < max`（防止把 grow 上限当成 floor 回退） |
| 4 | `tests/runner.rs::runner_watch_accepts_generation_bound_client_cancellation` | 写取消请求前固定 sleep 100 ms | 满载并行下被测进程首次调度可超过 100 ms ⇒ 请求落进 pre-publish 的 generation-0 槽位被当陈旧丢弃 ⇒ spin guest 跑到 10 s 超时（exit 124 而非 123） | 宽限提到 750 ms 并注明成因（watch v0 没有 readiness 事件，无法做确定性握手，只能给有界宽限） |

修法原则与 AGENTS.md 一致：**断言跟着被证据支持的事实走**；不为了绿而放宽语义（第 2 项把上限压低而不是接受 exit 0，第 3 项保留 floor/max 两层而不是删断言）。

## 3. W1 规模探针重基线（证据面）

第 3 项修好后，探针越过内存下限断言，**下一个断言立刻红**：`S1-concat` 不再出现 `arena-exhausted`。重新测量后（本机 2026-12-03，`target/tmp/step0516/scale-measurement.txt`）：

| 策略 | STEP-0516（固定 2112 MiB 声明） | 本片（growable，4 MiB floor） |
|---|---|---|
| S1 增量 concat | 最大 128 KiB；256 KiB ⇒ `arena-exhausted` | **1 MiB `ok`**，fuel 38,935,638，growth(256K→1M) **1.11×** |
| S2 分块 `push_chunk` | 最大 256 KiB；384 KiB ⇒ `arena-exhausted` | **32 KiB（reps=2048）起 `trap`**，`bytes=0` |
| S3 一次性 concat | 1 MiB `ok`，fuel 24.1 M | 1 MiB `ok`，fuel 24,118,095，growth 1.87× |
| S4 `list.append` + `join` | 1 MiB `ok`，fuel 42.5 M | 1 MiB `ok`，fuel 42,474,509，growth 1.19× |

判决分布：`ok` 30 / `trap` 9 / `arena-exhausted` **0**。

重基线后的钉（结构事实，不钉墙钟）：

1. 任何策略都不得再报 `arena-exhausted`（growable 之后该判决在本阶梯内不可达）；
2. S1-concat 必须到达 1 MiB 且 growth ≤ D6 阈值；
3. **S2-chunked 仍会早 trap**——把回归钉住，避免它被静默忘记（见 §5）；
4. STEP-0548 的「比 chunk 表便宜 10×」只在 chunk 表仍有 256 KiB 测量点时成立，否则跳过，不用 0 假装成立。

## 4. 对既有裁决的影响（需 owner 复核，不在本片裁决）

- **STEP-0548 D1 仍绿**：shipped 的 `list.append` + `join` 照样 1 MiB `ok`、42.5 M fuel（与当时一致）。
- **但 P1 的前提被削弱**：当时写的是「三条策略里只有 S3 线性，发射端只能做 S1/S2 形状 ⇒ 必须把 461 处自左折叠 `concat` 改成分片 + join」。现在 S1 在 1 MiB 上 `ok`，且 fuel **比 S4 更低**（38.9 M vs 42.5 M）⇒ 「concat 到不了 1 MiB」这个**必要性**论据不再成立。P1 若要继续，论据必须换成成本/上限（大输出下的二次方增长）而不是可达性。
- **STEP-0516 的 W1 结论整段过时**：S1/S2「撞 arena 上限」是固定 2112 MiB 声明的产物。该片文档不回溯改写，本片作为覆盖记录。

## 5. 未闭合债务（明确不装作已解决）

1. **S2-chunked 32 KiB trap 根因未定**。STEP-0516 时它在 256 KiB 还是 `ok`（1,085,117,073 fuel），现在是 32 KiB 即 `trap`、`bytes=0`。当前只是把回归钉住，**没有**定位是 `sico.arena.push_chunk` 在新内存模型下的越界，还是 `emit_ensure_memory_end` 前言与 chunk 表布局的交互。
2. **`docs/development/script-canonical-abi-layout-v0.md:62,70` 仍写「声明的线性内存同时作为下限和上限发射，永不增长，33,792 页 = 2,214,592,512 B」**。这是与现源相反的事实陈述。本片**不改**该文档：它描述的是 ABI 规范面，改法要与 amendment 的正式文案一致（属 M25 门 6「文档审计」与 O2 冻结口径一起裁决），不是测试片的顺手改动。
3. 探针的 `min_memory()` 仍按 2560 MiB 上界二分，S3 在 4 MiB 输出点观察到 `min_mem=6,356,992`（> floor），说明 floor 之上还有 `memory.grow` 的爬升——本片只记录，不解释。

## 6. 验证

| 项 | 结果 |
|---|---|
| `--test provenance_runtime` | 绿（6 tests） |
| `--test runner` | 绿（37 tests，含修好的 watch 取消与 2 MiB 闭锁） |
| `--test m22_scale_probe` | 绿（1 test，77.32 s，实测表见 §3） |
| 解析器/账本 | **未动**：`selfhost/parser.sico`、`match-component-coverage-v1.json` 零改动 ⇒ 站点数仍 511、组数 129，无需 re-freeze |

## 7. 未做

- 未定位 S2-chunked trap 根因（§5.1）。
- 未改 ABI 文档（§5.2）。
- 未跑 `-Scope core` 全量、未重跑 runner 全量 42 targets（本片只跑受影响的 3 个 target）。
- 未推进 W5 自举前沿（`codegen.sico` 仍停在 `ERR:E-SH-IR-EXPRESSION`，下一个形状仍是 `cg_stream_alias_entry_hex` 的「用户调用条件守卫 + 尾部 `let` + 最终 return」）。
- 证据等级 `internal-fixture`；本片任何判读都不构成 `clean-room-consumer` 或 `production` 证据。
