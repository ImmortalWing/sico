//! M88 (STEP-0749): check/build parity for `+` on `Text` and
//! `sico.text.replace`.
//!
//! Both constructs previously passed `sico check` and failed `sico build` —
//! `Text + Text` was rejected by the IR verifier (`TypeMismatch`) and
//! `sico.text.replace` by the script-v0 codegen ("unsupported stdlib
//! intrinsic"). M88 closes the divergence on the check channel: each is now a
//! typed refusal at `sico check` (E2001 / E2031) with a span, so no construct
//! passes check and fails build. The positive controls prove the supported
//! path (`Int + Int`, `sico.text.concat`) still checks and builds.
//!
//! M92 (STEP-0752): the same class for binary and unary minus. The unchecked
//! `-` operator has no IR operation, so every binary `-` form and every unary
//! minus on a non-literal operand is a typed refusal at check; `-N` on an
//! integer literal stays the negative `Int` constant (M88's `literal(-N)`
//! corpus path is untouched).

use sico_codegen_wasm::{compile, compile_script_program};
use sico_ir::{CoreLowerError, lower_core};
use sico_semantics::analyze;
use sico_source::{SourceFile, SourceId};
use std::path::Path;

const SCRIPT_PRELUDE: &str = "\
record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record
record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record
enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum
record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record
";

fn source(name: &str, text: &str) -> SourceFile {
    SourceFile::from_text(SourceId::new(0), name, text).unwrap()
}

/// The source `main` is the Script entry `run` at the Component boundary
/// (same adaptation as `sico-cli` and the existing script-ABI tests).
fn to_script_run(module: sico_ir::Module) -> sico_ir::Module {
    let mut module = module;
    for function in &mut module.functions {
        if function.name == "main" {
            "run".clone_into(&mut function.name);
        }
    }
    module
}

#[test]
fn text_plus_is_refused_at_check_and_build_agrees() {
    let src = source(
        "text-plus.sico",
        "function main() returns Text:\n  return \"a\" + \"b\"\nend function\n",
    );
    // check: typed refusal E2001 with a span.
    let analysis = analyze(&src).unwrap();
    assert!(!analysis.is_success(), "{:?}", analysis.diagnostics);
    assert_eq!(analysis.diagnostics.len(), 1, "{:?}", analysis.diagnostics);
    let diagnostic = &analysis.diagnostics[0];
    assert_eq!(diagnostic.code, "E2001");
    assert_eq!(diagnostic.key, "TYPE_MISMATCH");
    assert_eq!(diagnostic.message, "expected Int, found Text");
    assert!(src.span(diagnostic.range).is_some());
    // build agrees: the build channel runs the same semantic pass first and
    // refuses with the same typed diagnostic, so the construct no longer
    // passes check and fails build (it used to reach the IR verifier and be
    // rejected with `TypeMismatch`).
    assert!(matches!(
        lower_core(&src),
        Err(CoreLowerError::Semantic(errors))
            if errors.iter().any(|error| error.code == "E2001" && error.key == "TYPE_MISMATCH")
    ));
}

#[test]
fn text_plus_on_other_non_int_types_is_refused_at_check() {
    // Bool, records and mixed operand pairs are the same class of divergence.
    for (name, body, expected_message) in [
        (
            "bool-plus.sico",
            "function main() returns Bool:\n  return true + true\nend function\n",
            "expected Int, found Bool",
        ),
        (
            "mixed-plus.sico",
            "function main() returns Text:\n  return \"a\" + 1\nend function\n",
            "expected Int, found Text",
        ),
        (
            "record-plus.sico",
            "record Point:\n  field x: Int\n  field y: Int\nend record\nfunction main() returns Point:\n  return Point(x: 1, y: 2) + Point(x: 3, y: 4)\nend function\n",
            "expected Int, found Point",
        ),
    ] {
        let src = source(name, body);
        let analysis = analyze(&src).unwrap();
        assert!(!analysis.is_success(), "{name}: {:?}", analysis.diagnostics);
        assert_eq!(
            analysis.diagnostics.len(),
            1,
            "{name}: {:?}",
            analysis.diagnostics
        );
        let diagnostic = &analysis.diagnostics[0];
        assert_eq!(diagnostic.code, "E2001", "{name}");
        assert_eq!(diagnostic.key, "TYPE_MISMATCH", "{name}");
        assert_eq!(diagnostic.message, expected_message, "{name}");
        assert!(src.span(diagnostic.range).is_some(), "{name}");
    }
}

#[test]
fn int_plus_still_checks_and_builds() {
    let src = source(
        "int-plus.sico",
        "function main() returns Int:\n  return 40 + 2\nend function\n",
    );
    let analysis = analyze(&src).unwrap();
    assert!(analysis.is_success(), "{:?}", analysis.diagnostics);
    let module = lower_core(&src).unwrap();
    let bytes = compile(&module).unwrap();
    assert_eq!(bytes, compile(&module).unwrap());
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .expect("backend output must pass the real Wasm validator");
}

#[test]
fn i64_u64_plus_keep_the_checked_add_refusal() {
    // RFC-0003: fixed-width `+` is the unchecked form and keeps its typed
    // refusal; only the `Int` (arbitrary-precision, IR `AddInt`) `+` runs.
    for (name, body, expected) in [
        (
            "u64-plus.sico",
            "function main() returns U64:\n  return U64.literal(1) + U64.literal(2)\nend function\n",
            "expected U64.checked_add, found unchecked +",
        ),
        (
            "i64-plus.sico",
            "function main() returns I64:\n  return I64.literal(1) + I64.literal(2)\nend function\n",
            "expected I64.checked_add, found unchecked +",
        ),
    ] {
        let src = source(name, body);
        let analysis = analyze(&src).unwrap();
        assert!(!analysis.is_success(), "{name}: {:?}", analysis.diagnostics);
        assert_eq!(
            analysis.diagnostics.len(),
            1,
            "{name}: {:?}",
            analysis.diagnostics
        );
        let diagnostic = &analysis.diagnostics[0];
        assert_eq!(diagnostic.code, "E2001", "{name}");
        assert_eq!(diagnostic.key, "TYPE_MISMATCH", "{name}");
        assert_eq!(diagnostic.message, expected, "{name}");
        assert!(src.span(diagnostic.range).is_some(), "{name}");
    }
}

#[test]
fn text_replace_is_refused_at_check_and_build_agrees() {
    let src = source(
        "text-replace.sico",
        &format!(
            "{SCRIPT_PRELUDE}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let joined = sico.text.replace(\"a\", \"a\", \"b\")\n  return ok(ScriptOutput(stdout: sico.text.encode(joined), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n"
        ),
    );
    // check: typed refusal E2031 with a span.
    let analysis = analyze(&src).unwrap();
    assert!(!analysis.is_success(), "{:?}", analysis.diagnostics);
    assert_eq!(analysis.diagnostics.len(), 1, "{:?}", analysis.diagnostics);
    let diagnostic = &analysis.diagnostics[0];
    assert_eq!(diagnostic.code, "E2031");
    assert_eq!(diagnostic.key, "UNRESOLVED_CALL_TARGET");
    assert!(src.span(diagnostic.range).is_some());
    // build agrees: the build channel runs the same semantic pass first and
    // refuses with the same typed diagnostic, so the construct no longer
    // passes check and fails build. The script-v0 codegen still has no
    // `sico.text.replace` implementation, but it is now unreachable from source
    // (previously the check-pass/build-refuse divergence).
    assert!(matches!(
        lower_core(&src),
        Err(CoreLowerError::Semantic(errors))
            if errors
                .iter()
                .any(|error| error.code == "E2031" && error.key == "UNRESOLVED_CALL_TARGET")
    ));
}

#[test]
fn m27_port_sources_still_check_and_lower() {
    // The M27 (STEP-0748) ports document the script-v0 lowerer constraints and
    // avoid `+` on Text / `sico.text.replace`; this guard proves the M88
    // checker change does not regress them.
    for relative in [
        "tests/end-to-end/m27-step-0124-contract.sico",
        "tests/end-to-end/m27-v1-version-single-source.sico",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(relative);
        let text = std::fs::read_to_string(&path).unwrap();
        let src =
            SourceFile::from_text(SourceId::new(0), path.display().to_string(), &text).unwrap();
        let analysis = analyze(&src).unwrap();
        assert!(
            analysis.is_success(),
            "{relative}: {:?}",
            analysis.diagnostics
        );
        assert!(lower_core(&src).is_ok(), "{relative}");
    }
}

#[test]
fn text_concat_still_checks_and_builds() {
    let src = source(
        "text-concat.sico",
        &format!(
            "{SCRIPT_PRELUDE}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let joined = sico.text.concat(\"a\", \"b\")\n  return ok(ScriptOutput(stdout: sico.text.encode(joined), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n"
        ),
    );
    let analysis = analyze(&src).unwrap();
    assert!(analysis.is_success(), "{:?}", analysis.diagnostics);
    let module = lower_core(&src).unwrap();
    let module = to_script_run(module);
    let bytes = compile_script_program(&module).unwrap();
    assert_eq!(bytes, compile_script_program(&module).unwrap());
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .expect("backend output must pass the real Wasm validator");
}

// === M92 (STEP-0752): binary and unary minus check/build parity ===

const MINUS_OPERATOR_MESSAGE: &str =
    "expected I64.checked_sub or U64.checked_sub, found the - operator";

/// Asserts one `E2001` `TYPE_MISMATCH` refusal with `message` and a span, and that
/// the build channel (`lower_core`, which runs the semantic pass first)
/// refuses with the same typed diagnostic — so the construct no longer passes
/// check and fails build.
fn assert_minus_refusal(name: &str, body: &str, message: &str) {
    let src = source(name, body);
    let analysis = analyze(&src).unwrap();
    assert!(!analysis.is_success(), "{name}: {:?}", analysis.diagnostics);
    assert_eq!(
        analysis.diagnostics.len(),
        1,
        "{name}: {:?}",
        analysis.diagnostics
    );
    let diagnostic = &analysis.diagnostics[0];
    assert_eq!(diagnostic.code, "E2001", "{name}");
    assert_eq!(diagnostic.key, "TYPE_MISMATCH", "{name}");
    assert_eq!(diagnostic.message, message, "{name}");
    assert!(src.span(diagnostic.range).is_some(), "{name}");
    // build agrees: the build channel runs the same semantic pass first and
    // refuses with the same typed diagnostic.
    assert!(
        matches!(
            lower_core(&src),
            Err(CoreLowerError::Semantic(errors))
                if errors
                    .iter()
                    .any(|error| error.code == "E2001" && error.key == "TYPE_MISMATCH")
        ),
        "{name}: lower_core must refuse with E2001"
    );
}

#[test]
fn binary_minus_is_refused_at_check_and_build_agrees() {
    // The four probes the M88 reviewer recorded, plus the mixed and record
    // operand pairs of the same divergence class.
    for (name, body) in [
        (
            "text-minus.sico",
            "function main() returns Text:\n  return \"a\" - \"b\"\nend function\n",
        ),
        (
            "int-minus.sico",
            "function main() returns Int:\n  return 5 - 3\nend function\n",
        ),
        (
            "bool-minus.sico",
            "function main() returns Bool:\n  return true - false\nend function\n",
        ),
        (
            "mixed-minus.sico",
            "function main() returns Int:\n  return 5 - \"a\"\nend function\n",
        ),
        (
            "record-minus.sico",
            "record Point:\n  field x: Int\n  field y: Int\nend record\nfunction main() returns Point:\n  return Point(x: 1, y: 2) - Point(x: 3, y: 4)\nend function\n",
        ),
    ] {
        assert_minus_refusal(name, body, MINUS_OPERATOR_MESSAGE);
    }
}

#[test]
fn fixed_width_minus_keeps_the_checked_sub_refusal() {
    // RFC-0003: fixed-width `-` is the unchecked form and keeps its typed
    // refusal; only the checked `checked_sub` method runs (STEP-0134).
    for (name, body, expected) in [
        (
            "u64-minus.sico",
            "function main() returns U64:\n  return U64.literal(1) - U64.literal(2)\nend function\n",
            "expected U64.checked_sub, found unchecked -",
        ),
        (
            "i64-minus.sico",
            "function main() returns I64:\n  return I64.literal(1) - I64.literal(2)\nend function\n",
            "expected I64.checked_sub, found unchecked -",
        ),
    ] {
        assert_minus_refusal(name, body, expected);
    }
}

#[test]
fn unary_minus_on_a_non_literal_operand_is_refused_at_check_and_build_agrees() {
    // `-N` on an integer literal stays the negative `Int` constant (tested
    // below); every other unary operand is the same divergence class.
    for (name, body) in [
        (
            "unary-text-minus.sico",
            "function main() returns Text:\n  return -\"a\"\nend function\n",
        ),
        (
            "unary-bool-minus.sico",
            "function main() returns Bool:\n  return -true\nend function\n",
        ),
        (
            "unary-int-var-minus.sico",
            "function main() returns Int:\n  let a = 1\n  return -a\nend function\n",
        ),
        (
            "unary-fixed-literal-minus.sico",
            "function main() returns I64:\n  return -I64.literal(3)\nend function\n",
        ),
    ] {
        assert_minus_refusal(name, body, MINUS_OPERATOR_MESSAGE);
    }
}

#[test]
fn negative_int_literal_still_checks_and_builds() {
    // `-5` folds to a negative `Int` constant and lowers through `ConstInt`
    // (M92); the check/build divergence on the bare literal is closed on the
    // build channel, so it stays a supported construct.
    let src = source(
        "negative-int-literal.sico",
        "function main() returns Int:\n  return -5\nend function\n",
    );
    let analysis = analyze(&src).unwrap();
    assert!(analysis.is_success(), "{:?}", analysis.diagnostics);
    let module = lower_core(&src).unwrap();
    let bytes = compile(&module).unwrap();
    assert_eq!(bytes, compile(&module).unwrap());
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .expect("backend output must pass the real Wasm validator");
}

#[test]
fn fixed_literal_negation_argument_still_checks_and_builds() {
    // The M88 `literal(-N)` corpus path (I64.literal(-8) as an argument) is
    // untouched: the checker folds `-N` to an `Int` constant and the fixed
    // literal lowering handles it, so the frozen corpus use stays executable.
    let src = source(
        "fixed-literal-negation.sico",
        "function main() returns Int:\n  let d = I64.checked_sub(I64.literal(5), I64.literal(-8))\n  return 0\nend function\n",
    );
    let analysis = analyze(&src).unwrap();
    assert!(analysis.is_success(), "{:?}", analysis.diagnostics);
    let module = lower_core(&src).unwrap();
    let bytes = compile(&module).unwrap();
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .expect("backend output must pass the real Wasm validator");
}
