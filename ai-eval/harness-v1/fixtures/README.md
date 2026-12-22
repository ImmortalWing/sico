# Harness evaluation fixtures

The files in this directory are **synthetic** run documents used only by the grader
self-test (`tools/harness-eval/test-harness-eval.ps1`). They are never an official
comparison and never a model result.

- `pass-run.json` — every response is the exact expected artifact; the grader must accept it.
- `fail-run.json` — responses are deliberately wrong (wrong source, wrong JSON, wrong
  diagnostic); the grader must reject each with the matching failure class.
- `mutated-run.json` — one byte of one canonical source is mutated; the grader must reject it
  as a canonical-source-mismatch.
- `invalid-run.json` — structurally invalid run document (bad task set, duplicate attempt);
  the grader must reject the document before scoring.

Each fixture has `synthetic: true` and `kind: fixture`. The grader self-test asserts these
verdicts and additionally asserts that two `prepare-harness-eval.ps1` runs produce
byte-identical prompt packets (equal SHA-256).
