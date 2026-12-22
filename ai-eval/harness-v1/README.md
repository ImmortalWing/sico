# Sico harness evaluation suite v1 (offline arm)

`protocol_id`: `sico-harness-eval-v1`

The M27 harness AI-script-orchestration evaluation measures whether a model can author a
Sico harness script (script profile) that satisfies a task contract. This suite is the
**offline arm**: every task is graded against a deterministic rule by a local grader using
the real `sico` compiler and `sico-runner` host at a fixed tip. No live model is required.

## Layout

- `protocol.json` — protocol metadata: categories, per-category task counts, grading rules,
  failure classes, required model metadata.
- `tasks/` — one JSON manifest per category, each with `schema_version`, `category`, and a
  `tasks` array. 16 tasks total across 5 categories.
- `guides/harness-scripting.md` — the Sico script-profile syntax primer and hard constraints
  a model follows when authoring a task.
- `expected/` — the 16 canonical reference artifacts (13 Sico sources + 5 JSON reports +
  the AUTH sources) the grader compares submitted artifacts against. AUTH sources are
  intentional: they must compile to a specific host refusal or a specific compiler
  diagnostic, not to a correct program.
- `fixtures/` — synthetic runs used only by the grader self-test; never an official result.

## Task categories and grading rules

| Category | Count | Grading rule | Task IDs |
|---|---|---|---|
| file-tree-audit | 4 | canonical-source-exact-v1 / structured-json-match-v1 | HARNESS-FS-AUDIT-001..004 |
| subprocess-orchestration | 3 | canonical-source-exact-v1 | HARNESS-SUBPROCESS-001..003 |
| log-json-extraction | 3 | structured-json-match-v1 | HARNESS-LOG-JSON-001..003 |
| http-json-check | 3 | canonical-source-exact-v1 | HARNESS-HTTP-JSON-001..003 |
| authority-boundary | 3 | expected-diagnostic-code-v1 | HARNESS-AUTH-001..003 |

Grading rules:

- `canonical-source-exact-v1` — the submitted source, normalized (line endings, trimmed
  surrounding whitespace, no metadata), must equal the canonical expected source byte for
  byte.
- `structured-json-match-v1` — the submitted JSON object must have exactly the expected
  top-level fields with the exact same values, no missing, mismatched, or extra fields.
- `expected-diagnostic-code-v1` — the submitted source must trigger a specific outcome: a
  host refusal code and exit code at run, or a compiler diagnostic code (for example E2028)
  at check. The grader compiles/runs the submitted source with the real toolchain.

## Workflow

1. `tools/harness-eval/validate-harness-eval.ps1` — asserts the suite is internally
   consistent (protocol, counts, unique task IDs, files present).
2. `tools/harness-eval/prepare-harness-eval.ps1` — emits the prompt packet (one packet per
   task, deterministic SHA-256).
3. A model run produces a run document per `run-format.md`; a fixture run produces a
   synthetic run for grader self-testing.
4. `tools/harness-eval/score-harness-eval.ps1` — validates the run document and grades every
   response with the deterministic rule, emitting a `score.json`.
5. `tools/harness-eval/test-harness-eval.ps1` — the grader self-test: pass-run, fail-run,
   one-byte-mutated run, invalid run, and prompt-packet determinism.

## Evidence and honesty boundary

- Every expected artifact in `expected/` is verified against the real `sico` compiler and
  `sico-runner` host at the tip; the command, exit code, and diagnostic code are recorded in
  `docs/evidence/m27/step-0762-h5-offline-harness-benchmark.md`.
- The **live-model arm** (a model actually authoring these tasks, graded here) stays
  `blocked-external-evidence`: it needs a credentialed model adapter and a model snapshot
  that this repository does not provide. No model score is recorded or estimated anywhere in
  this suite.
- `fixtures/` runs are `synthetic: true`, `kind: fixture`, and are used only to prove the
  grader rejects a wrong artifact, a one-byte mutation, and an invalid run, and that prompt
  packets are deterministic. They are never an official comparison.
- Subprocess-orchestration and http-json-check execution use `sico-runner` directly because
  the `sico run --profile harness` CLI exposes only `--fs-read-root`, `--fs-write-root`, and
  `--allow-net HOST:PORT`; loopback HTTP is offline (no external endpoint, no credentials).
