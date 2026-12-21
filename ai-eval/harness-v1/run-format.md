# Harness evaluation run format v1

运行文件是 UTF-8 JSON（`protocol_id`: `sico-harness-eval-v1`）：

```json
{
  "schema_version": 1,
  "protocol_id": "sico-harness-eval-v1",
  "run": {
    "run_id": "provider-model-date-sequence",
    "kind": "model",
    "synthetic": false,
    "scope": "full",
    "task_ids": ["全部 16 个 task id"],
    "repetitions": 1,
    "model": {
      "provider": "provider",
      "name": "model family",
      "version": "exact immutable version or snapshot"
    },
    "date": "YYYY-MM-DD",
    "parameters": {
      "temperature": 0,
      "top_p": 1,
      "seed_supported": false,
      "seed": null
    },
    "token_accounting": "provider-reported",
    "cost_currency": "USD",
    "cost_total": 0,
    "rate_limits": "record the applied request/token limits",
    "prompt_packet_sha256": "lowercase SHA-256"
  },
  "responses": [
    {
      "attempt_id": "unique-id",
      "task_id": "HARNESS-FS-AUDIT-001",
      "repetition": 1,
      "artifact": "exact unmodified model text"
    }
  ]
}
```

## Rules

- 候选结论必须使用 `kind: model`、`synthetic: false`、`scope: full`；
- `version` 必须是可辨认的模型快照，不能只写 `latest`；
- 不支持 seed 时必须同时记录 `seed_supported: false` 与 `seed: null`；
- `artifact` 必须是供应商原始文本，不能先人工修正或去掉 Markdown；
- 每个 `task_id × repetition` 必须恰好出现一次，`attempt_id` 全局唯一；
- token、成本和延迟使用供应商值或外部适配器测量值，不允许估算后冒充供应商报告；
- 原始运行文件可能较大，默认保存在版本控制外的受控实验存储中；报告记录哈希、位置、
  保留策略和评分器提交；
- `synthetic: true` 仅允许 fixture 运行，评分结果会保持 synthetic 标记；
- 权威边界任务（`expected-diagnostic-code-v1`）在评分时用真实工具链编译/运行提交的
  artifact，并记录命令、退出码与诊断码。
