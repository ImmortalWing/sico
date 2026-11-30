# Historical ledgers（历史台账）

本目录收纳从现行状态文档**迁出的历史流水账原文**，按仓库规则「被取消或替代的记录保留历史，不直接删除」，**逐字保留、未改写、未删除**。迁移只修正相对链接前缀以适配本目录位置。

> 现行状态只以 [`STATUS.md`](../STATUS.md) 与 [`ROADMAP.md`](../ROADMAP.md) 为准；M22 门状态与执行进度以二者及 [`docs/plans/M22-compiler-self-host.md`](../plans/M22-compiler-self-host.md) 为准。本目录**不是**现行状态来源，也不构成新的执行证据。

## 台账文件

| 文件 | 来源 | 迁入日期 | 体量 |
|---|---|---|---|
| [status-log.md](./status-log.md) | `docs/STATUS.md` 顶部内联历史块 + M22 现行步骤块与 §0–§8 历史内容 | 2026-11-21（2026-11-28 续迁） | ≈677 KiB |
| [status-decisions.md](./status-decisions.md) | `docs/STATUS.md` 现行块内的已作废 next step 与 roadmap decision | 2026-11-21 | ≈6 KiB |
| [roadmap-m22-log.md](./roadmap-m22-log.md) | `docs/ROADMAP.md` 第 339–439 行 | 2026-11-28 | ≈132 KiB |
| [m22-plan-log.md](./m22-plan-log.md) | `docs/plans/M22-compiler-self-host.md` 原 §3.1 / §3.2 / §3.3 / §8 与头部历史 addenda、旧状态行 | 2026-11-28 | ≈165 KiB |
| [handoff-m22-log.md](./handoff-m22-log.md) | `docs/handoff-m22.md` 原 STEP-0389 至 STEP-0672 全量流水账原文 | 2026-11-29 | ≈387 KiB |

## 追加规则

- 新增台账条目只允许**追加**到对应文件末尾的既有区段，不得重排既有顺序；
- 条目顺序一律沿用原文（新 → 旧），与 `STATUS.md` 现行块一致；
- 迁移操作不得改写正文措辞；发现错置（如把 STATUS 快照存成 STEP 文件）时另行登记，不在台账内静默修正。