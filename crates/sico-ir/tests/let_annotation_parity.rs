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
    // passes check and fails build (it used to reach the IR verifier). The
    // build diagnostic must carry the same real span, not just the message.
    match lower_core(src) {
        Err(CoreLowerError::Semantic(errors)) => {
            let diagnostic = errors
                .iter()
                .find(|e| e.code == "E2001" && e.message == expected_message)
                .unwrap_or_else(|| panic!("build has no E2001 {expected_message:?} in {errors:?}"));
            assert_eq!(diagnostic.key, "TYPE_MISMATCH");
            assert!(
                src.span(diagnostic.range).is_some(),
                "build diagnostic must carry a real span"
            );
        }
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
    // The corpus-shaped form from
    // crates/sico-ir/tests/fixtures/let-annotation-mismatch.sico (loaded from
    // the repository so the fixture stays the executable source of truth for
    // the refusal shape). The fixture lives under this crate's `tests/fixtures`
    // rather than `tests/end-to-end` because the latter is a root of the frozen
    // M22 corpus and every source under it must be declared in
    // `selfhost/corpus-v0.json` or the runner's post-freeze allow-list.
    let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(
        repository.join("crates/sico-ir/tests/fixtures/let-annotation-mismatch.sico"),
    )
    .unwrap();
    let src = source("let-annotation-mismatch.sico", &text);
    expect_refused_e2001(&src, "expected Text, found Int");
}

#[test]
fn annotated_let_non_identifier_annotation_is_refused() {
    // M101 rework (P2-1): a parenthesized/tuple annotation and a bare `[Int]`
    // are not v0 annotation syntax. Before the rework `resolver::parse_type`
    // returned `Unknown` for them and `types_compatible` accepts `Unknown` as
    // compatible with everything, so they were accepted and silently dropped
    // (check rc 0, build rc 0). They are now typed E2001 refusals naming the
    // annotation's exact source text. `(Int, Int)` is written with its
    // inter-token space so the message reproduces it verbatim — `IntInt` and
    // `(Int,Int)` would be a token join, not the user's text (P3-1).
    for annotation in ["(Int,Int)", "(Int, Int)", "[Int]"] {
        let src = source(
            "let-non-identifier-annotation.sico",
            &format!(
                "function main() returns Unit:\n  let x: {annotation} = 0\n  return Unit\nend function\n"
            ),
        );
        expect_refused_e2001(&src, &format!("expected {annotation}, found Int"));
    }
}

#[test]
fn annotated_let_qualified_annotation_is_refused_with_the_full_path() {
    // M101 rework (P2-2): a qualified annotation `sico.text.Text` is not v0
    // annotation syntax. Before the rework `resolver::parse_type` truncated it
    // at the first identifier, so the refusal read "expected sico, found Text"
    // — nonsense. It now reports the full annotation text.
    let src = source(
        "let-qualified-annotation.sico",
        "function main() returns Unit:\n  let x: sico.text.Text = \"ok\"\n  return Unit\nend function\n",
    );
    expect_refused_e2001(&src, "expected sico.text.Text, found Text");
}

#[test]
fn annotated_let_feeding_minus_is_refused_at_check_and_build_agrees() {
    // M101 rework (mission task 4, second half): the annotated-let fix must not
    // bypass the M92 typed refusal for the unchecked binary `-`. The RHS
    // `2 - 1` is refused with the M92 E2001 (both operands are `Int`, not the
    // `I64`/`U64` that keep the RFC-0003 wording) regardless of the annotation,
    // so the program refuses at check and the build channel agrees.
    let src = source(
        "let-minus.sico",
        "function main() returns Unit:\n  let x: Int = 2 - 1\n  return Unit\nend function\n",
    );
    let message = "expected I64.checked_sub or U64.checked_sub, found the - operator";
    expect_refused_e2001(&src, message);
    // P3-6: the M92 binary-minus refusal fires on any top-level `-` in the
    // expression slice, so the message alone does not prove the slice is the
    // one after `=` — the legacy `tokens[3..]` slice would start at the
    // annotation's `Int` and still reach the same refusal. The diagnostic span
    // must start at the `2` (line 2, column 16), which only the corrected
    // RHS-after-`=` slice does.
    let analysis = analyze(&src).unwrap();
    let diagnostic = analysis
        .diagnostics
        .iter()
        .find(|d| d.code == "E2001" && d.message == message)
        .expect("the minus refusal must be present");
    let start = src
        .line_index()
        .line_col(src.text(), diagnostic.range.start())
        .expect("the diagnostic range must be a valid source span");
    assert_eq!(
        (start.line, start.column),
        (2, 16),
        "the minus refusal must span the RHS `2 - 1`, not the legacy token-3 slice"
    );
}

#[test]
fn annotated_let_generic_annotation_is_not_shape_refused() {
    // M101 rework: `Ident[ … ]` is a v0 type expression, so the well-formedness
    // check must admit it (no shape refusal). A generic annotation with a scalar
    // initializer goes through `require_type` and refuses as a type mismatch,
    // which proves the admission without depending on a non-scalar local or
    // result (the scalar profile's codegen refuses those independently).
    let src = source(
        "let-generic-mismatch.sico",
        "function main() returns Unit:\n  let x: List[Int] = 0\n  return Unit\nend function\n",
    );
    expect_refused_e2001(&src, "expected List[Int], found Int");
}

#[test]
fn recursive_generic_annotation_rejects_inner_shapes() {
    // M101 rework (P3-2): a generic argument that is not itself a v0
    // annotation is a shape refusal, not a silent drop. Before the recursive
    // predicate, `List[(Int, Int)]` passed check with the inner `(Int, Int)`
    // silently ignored (`parse_type` yielded `Unknown` for it and
    // `types_compatible` accepts `Unknown`). The message names the annotation's
    // exact source text (with its inter-token spaces).
    for annotation in ["List[(Int, Int)]", "Result[(Int, Int), Text]"] {
        let src = source(
            "let-recursive-inner.sico",
            &format!(
                "function main() returns Unit:\n  let x: {annotation} = 0\n  return Unit\nend function\n"
            ),
        );
        expect_refused_e2001(&src, &format!("expected {annotation}, found Int"));
    }
}

#[test]
fn nested_generic_annotation_is_admitted_not_shape_refused() {
    // M101 rework (P3-2, no over-rejection): `Ident[Ident[…]]` is recursively
    // well-formed, so it takes the `require_type` path (a type-mismatch refusal
    // here because `0` is `Int`, not `List[Int[Int]]`) rather than the shape
    // refusal. This proves the recursive predicate admits nested generic
    // annotations exactly as the outer-only predicate did.
    let src = source(
        "let-nested-generic.sico",
        "function main() returns Unit:\n  let x: List[Int[Int]] = 0\n  return Unit\nend function\n",
    );
    expect_refused_e2001(&src, "expected List[Int[Int]], found Int");
}
