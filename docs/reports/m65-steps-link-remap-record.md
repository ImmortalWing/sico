# M65 steps-link-truth: dead ../steps/ citation remap record

Point-in-time record of the mechanical remap of dead `../steps/` (and two `docs/steps/`) markdown-link targets in the seven live doc trees to archive-branch pointers. Every target below was verified with `git ls-tree origin/archive-v0.0.2-history` to exist on the archive branch; **no target has a live `docs/evidence/mNN/step-XXXX-*.md` record** (all targeted STEP numbers are 0002-0712, while live evidence records begin at 0719).

Reconciliation (commands run against HEAD in the seven scope trees):
- lines containing `../steps/` (`grep -rc` summed): **177**
- raw occurrences (`grep -roF`): **207**; 9 files carry 2+ links on one line,
  so the tower's 177 was a line count, not an occurrence count
- markdown-link occurrences: **209** (207 `../steps/` + 2 `docs/steps/` links)
- files containing them: **121**
- unique link targets (pre-rewrite): **139** (137 `../steps/` + 2 `docs/steps/`)
- distinct STEP-XXXX numbers among targets: **135**
- M44 surveyed 89 links / 76 unique targets (it excluded docs/reports/** as append-only
  historical; the M44 live-doc view here is 87 occurrences / 68 unique targets, a small
  drift from the 2026-12-16 snapshot as dev advanced)
- live evidence overlap: **zero** — all targeted STEP numbers are 0002-0712 while the live
  `docs/evidence/mNN/step-XXXX-*.md` records begin at 0719, so every target
  maps to the archive branch
- post-rewrite: **208** links rewritten + 1 restored inline-code literal (209 occurrences recorded pre-rework)
  (2 pairs collapse as exact URLs, 3 pairs point at the same page ignoring anchors: `../../docs/steps/STEP-0498`/`../steps/STEP-0498`, `./../steps/STEP-0642`/`../steps/STEP-0642#7-...`, `./../steps/STEP-0706`/`../steps/STEP-0706`)

## Verification

Checker: `tools/check-doc-links.ps1` (repo-wide relative-link checker over `docs/`).
- delivered state: `docs links checked: 1606 in 347 files`, `FOUND 11 dead in-repo link(s)` — **zero** of them are `../steps/` or `docs/steps/` links
- the 11 remaining dead links are pre-existing and byte-identical on HEAD (confirmed via `git show HEAD:<file> | grep -qF <target>` for all 11): `../handoffs/README.md`, `../../prototypes/*/README.md`, `../../案例项目/gui-converter/converter.sico`, `../plans/M22-option-c-split-scalar-ir-proposal.md`. Out of M65 scope; they are the M44 finding-M6 dead paths.
- revert-red proof: the checker exits 1 on a deliberately re-broken link and 0 once restored; `verify -Scope docs` also passes.
- `docs/steps/` occurrences that are not part of a Markdown link destination and not part of a URL (prose or inline-code text, URLs excluded): **89** measured at `f53d134`; **91** at the delivered tip (this bullet itself accounts for 2 `docs/steps/` mentions); docs/-wide, **20** of the **24** docs inside the seven scope trees; **76** in `docs/reports/` at `f53d134`, **78** at the delivered tip. Left untouched — a non-link mention is not a link, so no remap applies.

| Old target | Occ | Replacement |
|---|---|---|
| `../../docs/steps/STEP-0490-m23-item3-bare-literal-preparation.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0490-m23-item3-bare-literal-preparation.md` |
| `../../docs/steps/STEP-0498-m23-item3-corpus-freeze-and-d3-record.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0498-m23-item3-corpus-freeze-and-d3-record.md` |
| `../steps/README.md` | 3 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/README.md` |
| `../steps/STEP-0002-sico-host-terminology.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0002-sico-host-terminology.md` |
| `../steps/STEP-0003-syntax-error-injection-v0.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0003-syntax-error-injection-v0.md` |
| `../steps/STEP-0004-ai-evaluation-protocol-v0.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0004-ai-evaluation-protocol-v0.md` |
| `../steps/STEP-0005-remaining-p0-semantic-cases.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0005-remaining-p0-semantic-cases.md` |
| `../steps/STEP-0006-diagnostics-protocol-v0.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0006-diagnostics-protocol-v0.md` |
| `../steps/STEP-0007-semantic-query-json-v0.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0007-semantic-query-json-v0.md` |
| `../steps/STEP-0008-numeric-representation-prototypes.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0008-numeric-representation-prototypes.md` |
| `../steps/STEP-0009-resource-async-wit-prototypes.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0009-resource-async-wit-prototypes.md` |
| `../steps/STEP-0010-component-runtime-host-call.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0010-component-runtime-host-call.md` |
| `../steps/STEP-0011-runtime-desktop-android-feasibility.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0011-runtime-desktop-android-feasibility.md` |
| `../steps/STEP-0012-syntax-evidence-completion.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0012-syntax-evidence-completion.md` |
| `../steps/STEP-0013-syntax-baseline-decision.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0013-syntax-baseline-decision.md` |
| `../steps/STEP-0015-compiler-workspace-lexical-source.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0015-compiler-workspace-lexical-source.md` |
| `../steps/STEP-0016-source-span-lossless-lexer.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0016-source-span-lossless-lexer.md` |
| `../steps/STEP-0017-b-grammar-lossless-parser.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0017-b-grammar-lossless-parser.md` |
| `../steps/STEP-0018-parser-recovery-syntax-diagnostics.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0018-parser-recovery-syntax-diagnostics.md` |
| `../steps/STEP-0019-canonical-formatter.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0019-canonical-formatter.md` |
| `../steps/STEP-0020-cli-check-format-outline.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0020-cli-check-format-outline.md` |
| `../steps/STEP-0022-full-hir-name-prelude-contract.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0022-full-hir-name-prelude-contract.md` |
| `../steps/STEP-0023-core-nominal-types.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0023-core-nominal-types.md` |
| `../steps/STEP-0024-match-result-control-flow.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0024-match-result-control-flow.md` |
| `../steps/STEP-0025-effects-capabilities-component.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0025-effects-capabilities-component.md` |
| `../steps/STEP-0026-resources-async-streams.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0026-resources-async-streams.md` |
| `../steps/STEP-0027-revision-contract-dataflow.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0027-revision-contract-dataflow.md` |
| `../steps/STEP-0028-compiler-semantic-index.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0028-compiler-semantic-index.md` |
| `../steps/STEP-0029-semantic-cli-fuzz-m2-exit.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0029-semantic-cli-fuzz-m2-exit.md` |
| `../steps/STEP-0030-typed-sico-ir-contract-verifier.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0030-typed-sico-ir-contract-verifier.md` |
| `../steps/STEP-0031-core-lowering-evaluation-order.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0031-core-lowering-evaluation-order.md` |
| `../steps/STEP-0032-effect-resource-revision-flow.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0032-effect-resource-revision-flow.md` |
| `../steps/STEP-0033-deterministic-core-wasm-backend.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0033-deterministic-core-wasm-backend.md` |
| `../steps/STEP-0034-component-wit-boundary.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0034-component-wit-boundary.md` |
| `../steps/STEP-0035-async-task-stream-backend.md` | 3 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0035-async-task-stream-backend.md` |
| `../steps/STEP-0036-minimal-end-to-end-cli.md` | 3 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0036-minimal-end-to-end-cli.md` |
| `../steps/STEP-0037-m3-quality-exit-audit.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0037-m3-quality-exit-audit.md` |
| `../steps/STEP-0038-sapp-threat-model-package-contract.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0038-sapp-threat-model-package-contract.md` |
| `../steps/STEP-0040-development-signing-trust-policy.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0040-development-signing-trust-policy.md` |
| `../steps/STEP-0041-capability-closure-permission-intersection.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0041-capability-closure-permission-intersection.md` |
| `../steps/STEP-0042-wasi-capability-host-isolated-storage.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0042-wasi-capability-host-isolated-storage.md` |
| `../steps/STEP-0043-runtime-limits-fault-taxonomy.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0043-runtime-limits-fault-taxonomy.md` |
| `../steps/STEP-0044-package-cli-source-cache.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0044-package-cli-source-cache.md` |
| `../steps/STEP-0046-desktop-host-threat-lifecycle-contract.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0046-desktop-host-threat-lifecycle-contract.md` |
| `../steps/STEP-0052-desktop-platform-adapters-parity.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0052-desktop-platform-adapters-parity.md` |
| `../steps/STEP-0060-desktop-android-parity-app.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0060-desktop-android-parity-app.md` |
| `../steps/STEP-0062-ecosystem-release-contract.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0062-ecosystem-release-contract.md` |
| `../steps/STEP-0063-production-publisher-identity-key-lifecycle.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0063-production-publisher-identity-key-lifecycle.md` |
| `../steps/STEP-0064-signed-local-registry.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0064-signed-local-registry.md` |
| `../steps/STEP-0065-secure-update-rollback.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0065-secure-update-rollback.md` |
| `../steps/STEP-0066-dependency-standard-library-stability.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0066-dependency-standard-library-stability.md` |
| `../steps/STEP-0067-language-server-editor-workflow.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0067-language-server-editor-workflow.md` |
| `../steps/STEP-0068-ai-tooling-measured-evaluation.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0068-ai-tooling-measured-evaluation.md` |
| `../steps/STEP-0074-production-deployment-origin-and-ux.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0074-production-deployment-origin-and-ux.md` |
| `../steps/STEP-0075-script-profile-contract.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0075-script-profile-contract.md` |
| `../steps/STEP-0076-script-profile-vertical-prototype.md` | 4 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0076-script-profile-vertical-prototype.md` |
| `../steps/STEP-0077-fixed-width-dynamic-scalars.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0077-fixed-width-dynamic-scalars.md` |
| `../steps/STEP-0078-general-executable-control-codegen.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0078-general-executable-control-codegen.md` |
| `../steps/STEP-0095-observability-debug-contract.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0095-observability-debug-contract.md` |
| `../steps/STEP-0096-deterministic-compiler-debug-map.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0096-deterministic-compiler-debug-map.md` |
| `../steps/STEP-0100-minimal-dap-implementation.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0100-minimal-dap-implementation.md` |
| `../steps/STEP-0101-editor-ai-execution-feedback.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0101-editor-ai-execution-feedback.md` |
| `../steps/STEP-0102-m10-exit-audit.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0102-m10-exit-audit.md` |
| `../steps/STEP-0104-semantic-ir-structured-concurrency.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0104-semantic-ir-structured-concurrency.md` |
| `../steps/STEP-0126-linux-provider-corpus.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0126-linux-provider-corpus.md` |
| `../steps/STEP-0198-m22-bootstrap-architecture.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0198-m22-bootstrap-architecture.md` |
| `../steps/STEP-0246-m22-soa-convergence-baseline.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0246-m22-soa-convergence-baseline.md` |
| `../steps/STEP-0278-w1-legacy-retirement-and-sha-gate.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0278-w1-legacy-retirement-and-sha-gate.md` |
| `../steps/STEP-0280-w1-e7002-and-zero-indent.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0280-w1-e7002-and-zero-indent.md` |
| `../steps/STEP-0486-m22-w2-s5-codegen-wave.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0486-m22-w2-s5-codegen-wave.md` |
| `../steps/STEP-0496-m22-w2-s5-ir-ingestion-plan.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0496-m22-w2-s5-ir-ingestion-plan.md` |
| `../steps/STEP-0497-m22-w2-ci-arena-ceiling-repair.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0497-m22-w2-ci-arena-ceiling-repair.md` |
| `../steps/STEP-0498-m23-item3-corpus-freeze-and-d3-record.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0498-m23-item3-corpus-freeze-and-d3-record.md` |
| `../steps/STEP-0514-m22-w2-s5-s6-closure-ladder.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0514-m22-w2-s5-s6-closure-ladder.md` |
| `../steps/STEP-0516-m22-w2-s5-w1-scale-feasibility.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0516-m22-w2-s5-w1-scale-feasibility.md` |
| `../steps/STEP-0517-m22-w2-s5-w2-t1-text-concat-truth.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0517-m22-w2-s5-w2-t1-text-concat-truth.md` |
| `../steps/STEP-0518-m22-w2-s5-w2-t1-frontend-knife.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0518-m22-w2-s5-w2-t1-frontend-knife.md` |
| `../steps/STEP-0519-m22-w2-s5-w2-t1-codegen-knife.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0519-m22-w2-s5-w2-t1-codegen-knife.md` |
| `../steps/STEP-0520-m22-w2-s5-w2-shared-local-cell-support.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0520-m22-w2-s5-w2-shared-local-cell-support.md` |
| `../steps/STEP-0521-m22-w2-s5-w2-t1-family-truth-table.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0521-m22-w2-s5-w2-t1-family-truth-table.md` |
| `../steps/STEP-0522-m22-w2-s5-w2-t1-escaped-literal-decoder.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0522-m22-w2-s5-w2-t1-escaped-literal-decoder.md` |
| `../steps/STEP-0523-m22-w2-s5-w2-t1-gd-single-return-route.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0523-m22-w2-s5-w2-t1-gd-single-return-route.md` |
| `../steps/STEP-0524-m22-w2-s5-w2-t1-gf-multi-argument-call-operand.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0524-m22-w2-s5-w2-t1-gf-multi-argument-call-operand.md` |
| `../steps/STEP-0525-m22-w2-s5-w2-t1-gf2-nested-call-argument.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0525-m22-w2-s5-w2-t1-gf2-nested-call-argument.md` |
| `../steps/STEP-0526-m22-w2-s5-gd2-emitter-branch-support.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0526-m22-w2-s5-gd2-emitter-branch-support.md` |
| `../steps/STEP-0527-m22-w2-s5-w2-t1-family-closure.md` | 3 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0527-m22-w2-s5-w2-t1-family-closure.md` |
| `../steps/STEP-0528-m22-w2-s5-w2-t2-text-length-truth.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0528-m22-w2-s5-w2-t2-text-length-truth.md` |
| `../steps/STEP-0529-m22-w2-s5-w2-t2-frontend-knife.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0529-m22-w2-s5-w2-t2-frontend-knife.md` |
| `../steps/STEP-0530-m22-w2-s5-w2-t2-codegen-knife.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0530-m22-w2-s5-w2-t2-codegen-knife.md` |
| `../steps/STEP-0531-m22-w2-s5-w2-t2-g2-truth.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0531-m22-w2-s5-w2-t2-g2-truth.md` |
| `../steps/STEP-0532-m22-w2-s5-w2-t2-g2-knife.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0532-m22-w2-s5-w2-t2-g2-knife.md` |
| `../steps/STEP-0533-m22-w2-s5-w2-t2-family-closure.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0533-m22-w2-s5-w2-t2-family-closure.md` |
| `../steps/STEP-0534-m22-w2-s5-w2-match-truth.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0534-m22-w2-s5-w2-match-truth.md` |
| `../steps/STEP-0548-m22-w2-p0-assembly-scale-precheck.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0548-m22-w2-p0-assembly-scale-precheck.md` |
| `../steps/STEP-0550-m22-w2-p2-bulk-remeasure.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0550-m22-w2-p2-bulk-remeasure.md` |
| `../steps/STEP-0551-m22-w2-b2-value-slot-index.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0551-m22-w2-b2-value-slot-index.md` |
| `../steps/STEP-0555-m22-w2-b3-cursor-and-module-index.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0555-m22-w2-b3-cursor-and-module-index.md` |
| `../steps/STEP-0556-m22-w2-b4-c-linear-assembly-negative.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0556-m22-w2-b4-c-linear-assembly-negative.md` |
| `../steps/STEP-0559-m22-w2-callshape-u64-list-get-frontend-gap.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0559-m22-w2-callshape-u64-list-get-frontend-gap.md` |
| `../steps/STEP-0561-m22-w2-w4-verdict-parity.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0561-m22-w2-w4-verdict-parity.md` |
| `../steps/STEP-0566-m22-ci-workflow-trigger.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0566-m22-ci-workflow-trigger.md` |
| `../steps/STEP-0568-m22-w2-r0-leftover-audit.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0568-m22-w2-r0-leftover-audit.md` |
| `../steps/STEP-0578-m24-gate4-provenance-runtime-enforcement.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0578-m24-gate4-provenance-runtime-enforcement.md` |
| `../steps/STEP-0590-m24-ui-contract-amendments-draft.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0590-m24-ui-contract-amendments-draft.md` |
| `../steps/STEP-0604-m22-exit-blocking-red-tests-diagnostic-reclosure.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0604-m22-exit-blocking-red-tests-diagnostic-reclosure.md` |
| `../steps/STEP-0605-m22-w2-step0571-recipe-landing.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0605-m22-w2-step0571-recipe-landing.md` |
| `../steps/STEP-0606-m22-fuel-attribution-diagnostic.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0606-m22-fuel-attribution-diagnostic.md` |
| `../steps/STEP-0610-m22-w3a-is-utf8-emitter-arm.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0610-m22-w3a-is-utf8-emitter-arm.md` |
| `../steps/STEP-0611-m22-op-level-fuel-profiling.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0611-m22-op-level-fuel-profiling.md` |
| `../steps/STEP-0612-m22-w3a-multiblock-run-scoping.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0612-m22-w3a-multiblock-run-scoping.md` |
| `../steps/STEP-0623-m22-w3a-variant-construct-leading-let-materialize.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0623-m22-w3a-variant-construct-leading-let-materialize.md` |
| `../steps/STEP-0625-m22-w3a-intrinsic-mask-lowers-fuel-reveals-map-arm-gap.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0625-m22-w3a-intrinsic-mask-lowers-fuel-reveals-map-arm-gap.md` |
| `../steps/STEP-0626-m22-w3a-formatter-component-closure-and-hidden-issues-audit.md` | 5 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0626-m22-w3a-formatter-component-closure-and-hidden-issues-audit.md` |
| `../steps/STEP-0629-language-v1-batch4-frontier-probe.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0629-language-v1-batch4-frontier-probe.md` |
| `../steps/STEP-0630-g1-enum-payload-match-generalization.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0630-g1-enum-payload-match-generalization.md` |
| `../steps/STEP-0631-g2-option-some-none.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0631-g2-option-some-none.md` |
| `../steps/STEP-0632-g3-r1-ui-event-host-enum-convention.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0632-g3-r1-ui-event-host-enum-convention.md` |
| `../steps/STEP-0633-language-v1-batch4-closure.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0633-language-v1-batch4-closure.md` |
| `../steps/STEP-0639-m22-gate7-component-axis-option-b-narrowing.md` | 3 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0639-m22-gate7-component-axis-option-b-narrowing.md` |
| `../steps/STEP-0641-m22-guest-enum-ir-emission.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0641-m22-guest-enum-ir-emission.md` |
| `../steps/STEP-0642-m22-w3b-component-parity-measurement.md#7-2026-11-27-冻结漂移取证补充` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0642-m22-w3b-component-parity-measurement.md#7-2026-11-27-冻结漂移取证补充` |
| `../steps/STEP-0660-m22-e2029-rebind-and-versioned-corpus-baseline.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0660-m22-e2029-rebind-and-versioned-corpus-baseline.md` |
| `../steps/STEP-0661-m22-w3b-independent-semantic-parity-report.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0661-m22-w3b-independent-semantic-parity-report.md` |
| `../steps/STEP-0662-m22-w3b-parser-convergence-and-w4-stable-reconciliation.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0662-m22-w3b-parser-convergence-and-w4-stable-reconciliation.md` |
| `../steps/STEP-0663-m22-record-projection-equality-and-w4-soundness.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0663-m22-record-projection-equality-and-w4-soundness.md` |
| `../steps/STEP-0664-m22-w4-legacy-enum-refusal-reconciliation.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0664-m22-w4-legacy-enum-refusal-reconciliation.md` |
| `../steps/STEP-0665-m22-w3b-component-remeasure-and-w4-mapping-registration.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0665-m22-w3b-component-remeasure-and-w4-mapping-registration.md` |
| `../steps/STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md` | 2 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0667-m22-w4-reconciliation-closure-and-corpus-baseline-193.md` |
| `../steps/STEP-0668-m25-section13-inventory-and-bundle-manifest.md` | 9 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0668-m25-section13-inventory-and-bundle-manifest.md` |
| `../steps/STEP-0669-m22-test-debt-tri-failure-attribution.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0669-m22-test-debt-tri-failure-attribution.md` |
| `../steps/STEP-0670-m22-test-debt-closure-slice-1.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0670-m22-test-debt-closure-slice-1.md` |
| `../steps/STEP-0697-m25-release-gate-adjudication.md` | 3 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0697-m25-release-gate-adjudication.md` |
| `../steps/STEP-0706-m25-owner-decisions-o1-o6.md` | 3 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0706-m25-owner-decisions-o1-o6.md` |
| `../steps/STEP-0707-m25-gate3-gate6-verification.md` | 3 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0707-m25-gate3-gate6-verification.md` |
| `../steps/STEP-0708-guest-formatter-block-indentation.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0708-guest-formatter-block-indentation.md` |
| `../steps/STEP-0711-m22-local-bounds-extract-helpers.md` | 4 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0711-m22-local-bounds-extract-helpers.md` |
| `./../steps/STEP-0642-m22-w3b-component-parity-measurement.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0642-m22-w3b-component-parity-measurement.md` |
| `./../steps/STEP-0706-m25-owner-decisions-o1-o6.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0706-m25-owner-decisions-o1-o6.md` |
| `./../steps/STEP-0712-m22-w5-gw-find-code-text-backslash-parity.md` | 1 | `https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0712-m22-w5-gw-find-code-text-backslash-parity.md` |
