# STEP-0730 编号冲突登记

日期：2026-12-18。性质：追加式治理记录，不重编号、不回收、不改写历史证据。

| 提交 | 原标号 | 实际工作 | 消歧身份 |
|---|---|---|---|
| `fce4579` | M28 STEP-0730 | U1a bounded non-spinning interactive event wait | `STEP-0730@fce4579` |
| `4925564` | M28 STEP-0730 | RFC-0061 process@1.2.0 runner corpus + provider fixture path fix | `STEP-0730@4925564` |

现行 `docs/plans/strategy-review-replan-v1.md` §6 明确规定“历史 STEP 不重编号、不回收”。因此两项都保留历史标号；现行文档引用时必须附提交或完整标题，不得只写裸 `STEP-0730` 同时指代两者。

process/Unix 工作不列为 M28 UI 已落地能力；在 STATUS 中归 M27 或共享基础设施。后续 STEP 分配前必须扫描现有提交、证据文件名和共享 worktree，发现重复先停止取号。
