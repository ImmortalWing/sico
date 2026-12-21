//! M101 (STEP-0759): check/build parity for annotated `let` bindings.
//!
//! The checker's Let branch used to infer the RHS from `line.tokens[3..]`,
//! which for `let x: T = v` starts at the annotation token, so the binding
//! was inserted as `unknown` and the annotation silently dropped. That let an
//! annotated let pass `sico check` and then fail `sico build` (IR verifier
//! `TypeMismatch`), or bypass the `+` refusal (unknown operands skip the
//! `!is_unknown` guard). M101 makes the annotation a verified constraint:
//! the initializer is checked against it (typed E2001 refusal with a span on
//! mismatch) and the binding takes the initializer's type — the same type
//! `sico-ir` binds — so check and build stay in agreement and no annotated
//! let can pass check and fail build.

use sico_ir::{CoreLowerError, lower_core};
use sico_semantics::analyze;
use sico_source::{SourceFile, SourceId};

fn source(name: &str, text: &str) -> SourceFile {
    SourceFile::from_text(SourceId::new(0), name, text).unwrap()
}

/// Both channels must refuse with the same typed E2001 and a real span.
fn expect_refused_e2001(src: &SourceFile, expected_message: &str) {
    // Check channel: typed refusal E2001 with a span.
    let analysis = analyze(src).unwrap();
    assert!(
        !analysis.is_success(),
        "check must refuse: {0:?}",
        analysis.diagnostics
    );
    let diagnostic = analysis
        .diagnostics
        .iter()
        .find(|d| d.code == "E2001" && d.message == expected_message)
        .unwrap_or_else(|| {
            panic!(
                "no E2001 {expected_message:?} in {0:?}",
                analysis.diagnostics
            )
        });
    assert_eq!(diagnostic.key, "TYPE_MISMATCH");
    assert!(
        src.span(diagnostic.range).is_some(),
        "diagnostic must carry a real span"
    );
    // Build channel: `lower_core` runs the same semantic pass first and
    // refuses with the same typed diagnostic, so the construct no longer
    // passes check and fails build (it used to reach the IR verifier).
    match lower_core(src) {
        Err(CoreLowerError::Semantic(errors)) => assert!(
            errors
                .iter()
                .any(|e| e.code == "E2001" && e.message == expected_message),
            "build must refuse with the same E2001: {errors:?}"
        ),
        other => panic!("expected Semantic refusal, got {other:?}"),
    }
}

/// Both channels must accept.
fn expect_ok(src: &SourceFile) {
    let analysis = analyze(src).unwrap();
    assert!(
        analysis.is_success(),
        "check must accept: {0:?}",
        analysis.diagnostics
    );
    assert!(lower_core(src).is_ok(), "build must agree on acceptance");
}

#[test]
fn annotated_let_mismatch_is_refused_at_check_and_build_agrees() {
    // `let m: Text = 0`: the annotation says Text but the initializer is Int.
    // Before M101 this passed check (binding degraded to unknown) and, once
    // `m` was consumed, failed build with IR `TypeMismatch`.
    let src = source(
        "let-mismatch.sico",
        "function main() returns Unit:\n  let m: Text = 0\n  return Unit\nend function\n",
    );
    expect_refused_e2001(&src, "expected Text, found Int");
}

#[test]
fn annotated_let_consumed_no_longer_reaches_the_ir_verifier() {
    // The mission's exact shape C: the annotation is dropped, `m` binds
    // unknown at check, then `sico.text.concat(m, "x")` builds Int where
    // Text is expected and the IR verifier rejects it with `TypeMismatch`.
    // After M101 the mismatch is refused at check before the lowerer runs.
    let src = source(
        "let-consumed.sico",
        "function main() returns Unit:\n  let m: Text = 0\n  let t = sico.text.concat(m, \"x\")\n  return Unit\nend function\n",
    );
    expect_refused_e2001(&src, "expected Text, found Int");
}

#[test]
fn annotated_let_matching_initializer_checks_and_builds() {
    // The annotation matches the initializer, so the binding is well-typed
    // and both channels accept.
    let src = source(
        "let-matching.sico",
        "function main() returns Int:\n  let x: Int = 0\n  return x\nend function\n",
    );
    expect_ok(&src);
}

#[test]
fn annotated_let_naming_an_unresolved_type_is_refused() {
    // The annotation names a type the model does not declare; the initializer
    // cannot satisfy it, so both channels refuse consistently.
    let src = source(
        "let-unresolved.sico",
        "function main() returns Unit:\n  let x: Frobnitz = 0\n  return Unit\nend function\n",
    );
    expect_refused_e2001(&src, "expected Frobnitz, found Int");
}

#[test]
fn annotated_let_feeding_plus_is_refused_at_check_and_build_agrees() {
    // The mission's exact shape A: `n1 + n2` used to pass both channels
    // because the dropped annotations left both operands unknown and the `+`
    // refusal was skipped by the `!is_unknown` guard. The annotated lets are
    // now refused themselves, so the program no longer checks.
    let src = source(
        "let-plus.sico",
        "function main() returns Unit:\n  let n1: Number = 0\n  let n2: Number = 0\n  let s = n1 + n2\n  return Unit\nend function\n",
    );
    expect_refused_e2001(&src, "expected Number, found Int");
}

#[test]
fn annotated_let_returned_from_text_function_is_refused() {
    // The mission's exact shape B: `function f() returns Text` with
    // `let n1: Number = 0; return n1` passed check while the same without the
    // annotation refused with E2001 expected Text, found Int. Now both
    // channels refuse at the annotation.
    let src = source(
        "let-return.sico",
        "function main() returns Text:\n  let n1: Number = 0\n  return n1\nend function\n",
    );
    expect_refused_e2001(&src, "expected Number, found Int");
}

#[test]
fn plain_let_without_annotation_is_unchanged() {
    // Control: an unannotated `let` still checks and builds.
    let src = source(
        "let-plain.sico",
        "function main() returns Int:\n  let x = 0\n  return x\nend function\n",
    );
    expect_ok(&src);
}

#[test]
fn corpus_shaped_annotated_let_fixture_is_refused_and_build_agrees() {
    // The corpus-shaped form from tests/end-to-end/let-annotation-mismatch.sico
    // (loaded from the repository so the fixture stays the executable source of
    // truth for the refusal shape).
    let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text =
        std::fs::read_to_string(repository.join("tests/end-to-end/let-annotation-mismatch.sico"))
            .unwrap();
    let src = source("let-annotation-mismatch.sico", &text);
    expect_refused_e2001(&src, "expected Text, found Int");
}
