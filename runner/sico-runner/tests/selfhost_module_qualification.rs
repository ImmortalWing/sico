//! M22 M21: pin module-qualified sibling-module call-target resolution in the
//! selfhost frontend (C1 frontend work).
//!
//! STEP-0722 (M19) measured that a qualified sibling-module call
//! `callee.fn(...)` is typed-refused as `ERR:E-SH-IR-CALL-TARGET` even when
//! `fn` is declared in the compile set and the `use callee.fn` import line is
//! present. The C1 fix (Phase 1 of this mission) makes the declaration index
//! module-qualified (bare name AND `module.member` key) and makes call-target
//! resolution resolve `callee.fn(...)` to the qualified key, with a stable
//! typed refusal for anything unresolved.
//!
//! These tests pin the three Phase-3 contracts:
//!   (a) a qualified sibling-module call now lowers (exit 0, non-empty IR);
//!   (b) an unqualified declared call still lowers (regression guard);
//!   (c) an unresolvable qualifier still yields the stable typed refusal
//!       `ERR:E-SH-IR-CALL-TARGET`.
//!
//! The locals-reporting test pins the hard frontend constraint that the
//! busiest selfhost function (`parser.control_while_function_ir`) stays at
//! 248/256 locals — the C1 fix must add no local to it.

use sico_runner::{CancelToken, RunOutcome, RunnerLimits, ScriptInput};

#[path = "support/selfhost_common.rs"]
mod selfhost_common;

use selfhost_common::{PreparedPool, cached_component, default_pool_slots, prepare_slot};

const COMPILER_SOURCE: &str = include_str!("../../../selfhost/compiler.sico");
const COMPILER_LEXER_SOURCE: &str = include_str!("../../../selfhost/compiler_lexer.sico");
const COMPILER_PARSER_SOURCE: &str = include_str!("../../../selfhost/compiler_parser.sico");
const PARSER_SOURCE: &str = include_str!("../../../selfhost/parser.sico");
const CODEGEN_SOURCE: &str = include_str!("../../../selfhost/codegen.sico");

/// The exact closure the whole-file pins and the Rust oracle both use: the
/// Sico-written compiler root plus its four sibling modules. The guest wasm
/// built from this set is what `run_guest` executes.
fn compiler_sources() -> [(&'static str, &'static str); 5] {
    [
        ("compiler.sico", COMPILER_SOURCE),
        ("compiler_lexer.sico", COMPILER_LEXER_SOURCE),
        ("compiler_parser.sico", COMPILER_PARSER_SOURCE),
        ("parser.sico", PARSER_SOURCE),
        ("codegen.sico", CODEGEN_SOURCE),
    ]
}

fn compile_guest() -> &'static [u8] {
    static COMPONENT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    COMPONENT.get_or_init(|| cached_component("compiler.sico", &compiler_sources()))
}

fn run_guest_with_args(input: &str, arguments: Vec<String>) -> RunOutcome {
    static POOL: std::sync::OnceLock<PreparedPool> = std::sync::OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let component: Vec<u8> = compile_guest().to_vec();
        PreparedPool::new(default_pool_slots(), move || prepare_slot(&component))
    });
    let prepared = pool.acquire();
    let input = ScriptInput {
        arguments,
        stdin: input.as_bytes().to_vec(),
    };
    let limits = RunnerLimits {
        // Same budget as the whole-file pins: the transformed parser.sico
        // walks deep before the typed frontier, so the fuel is 1T.
        fuel: 1_000_000_000_000,
        timeout: std::time::Duration::from_secs(120),
        memory_bytes: 2560 * 1024 * 1024,
        hostcall_fuel: 8 << 30,
    };
    let outcome = prepared
        .run(&input, &limits, &CancelToken::new())
        .expect("input bounds hold");
    pool.release(prepared);
    outcome
}

fn run_guest(input: &str) -> RunOutcome {
    run_guest_with_args(input, Vec::new())
}

/// The `ScriptInput`/`ScriptOutput`/`ScriptError` boilerplate every probe
/// program needs, spelled exactly as the whole-file pins spell it.
const BOILERPLATE: &str = r#"record ScriptInput:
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

"#;

/// Phase-3 (a): a qualified sibling-module call with both the `use callee.fn`
/// import line and the `fn` declaration in the compile set must lower.
fn qualified_source() -> String {
    format!(
        r#"{BOILERPLATE}use callee.fn

function fn(x: I64) returns Text:
  return "x"
end function

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(callee.fn(I64.literal(1))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#
    )
}

/// Phase-3 (b): the same declared call spelled unqualified must still lower
/// (the control from STEP-0722, kept as a regression guard).
fn unqualified_source() -> String {
    format!(
        r#"{BOILERPLATE}use callee.fn

function fn(x: I64) returns Text:
  return "x"
end function

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(fn(I64.literal(1))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#
    )
}

/// Phase-3 (c): a qualified call whose qualifier is not imported and whose
/// member is not declared must stay the stable typed refusal.
fn unresolved_unimported_source() -> String {
    format!(
        r#"{BOILERPLATE}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(nosuchmodule.fn(I64.literal(1))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#
    )
}

/// Phase-3 (c): the import line is present but the member is not declared, so
/// the qualified key `callee.fn` still resolves to nothing.
fn unresolved_undeclared_source() -> String {
    format!(
        r#"{BOILERPLATE}use callee.fn

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(callee.fn(I64.literal(1))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#
    )
}

/// Phase-3 (a): the qualified sibling-module call must now lower to a clean
/// exit 0 with a non-empty IR — not the STEP-0722 `ERR:E-SH-IR-CALL-TARGET`.
#[test]
fn c1_qualified_sibling_module_call_lowers() {
    let outcome = run_guest(&qualified_source());
    let RunOutcome::Output(output) = outcome else {
        panic!("the qualified sibling-module call must lower, not refuse: {outcome:?}");
    };
    assert_eq!(output.exit_code, 0, "stderr: {:?}", output.stderr);
    assert!(
        !output.stdout.is_empty(),
        "must emit the module IR, not an empty program"
    );
}

/// Phase-3 (b): the unqualified declared call stays lowerable (control).
#[test]
fn c1_unqualified_declared_call_still_lowers() {
    let outcome = run_guest(&unqualified_source());
    let RunOutcome::Output(output) = outcome else {
        panic!("the unqualified declared call must lower: {outcome:?}");
    };
    assert_eq!(output.exit_code, 0, "stderr: {:?}", output.stderr);
    assert!(
        !output.stdout.is_empty(),
        "must emit the module IR, not an empty program"
    );
}

/// Phase-3 (c): an unresolvable qualifier stays a stable typed refusal —
/// neither a silent bare-name fallback nor a different door. Both refusal
/// shapes (unimported qualifier, undeclared member) pin the same door.
#[test]
fn c1_unresolvable_qualifier_is_stable_typed_refusal() {
    for (label, source) in [
        ("unimported qualifier", unresolved_unimported_source()),
        ("undeclared member", unresolved_undeclared_source()),
    ] {
        let outcome = run_guest(&source);
        assert_eq!(
            outcome,
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "ERR:E-SH-IR-CALL-TARGET".into(),
            },
            "{label}: the unresolvable qualifier must hit the canonical C1 door (actual={outcome:?})"
        );
    }
}

/// Phase-0 hard-constraint arithmetic: the C1 fix must not add a local to
/// `parser.control_while_function_ir` (248/256 today) and must not raise the
/// 256 ceiling. Pins the busiest selfhost function so any future regression
/// that grows the walk is caught here rather than shipping a treadmill.
#[test]
fn c1_frontend_busiest_function_stays_under_local_ceiling() {
    use sico_ir::{ModuleImport, lower_core_modules};
    use sico_source::{SourceFile, SourceId};

    let entry = SourceFile::from_text(
        SourceId::new(0),
        "parser_driver.sico",
        include_str!("../../../selfhost/parser_driver.sico"),
    )
    .expect("driver source is bounded");
    let parser = SourceFile::from_text(SourceId::new(1), "parser.sico", PARSER_SOURCE)
        .expect("parser source is bounded");
    let imports = vec![ModuleImport {
        name: "parser",
        source: &parser,
    }];
    let module = lower_core_modules(&entry, &imports, &[]).expect("link unit lowers");

    let mut ranked: Vec<(usize, &str)> = module
        .functions
        .iter()
        .map(|function| (function.locals.len(), function.name.as_str()))
        .collect();
    ranked.sort_by_key(|&(locals, _)| std::cmp::Reverse(locals));

    let busiest = ranked.first().copied();
    let (busiest_locals, busiest_name) = busiest.expect("link unit has functions");
    println!(
        "busiest function: {busiest_name} at {busiest_locals} locals (limit {}), headroom {}",
        sico_ir::MAX_LOCALS_PER_FUNCTION,
        sico_ir::MAX_LOCALS_PER_FUNCTION - busiest_locals
    );
    for (locals, name) in ranked.iter().take(8) {
        println!("  {name}: {locals} locals");
    }

    assert!(
        busiest_locals <= sico_ir::MAX_LOCALS_PER_FUNCTION,
        "busiest {busiest_name} has {busiest_locals} locals over {}",
        sico_ir::MAX_LOCALS_PER_FUNCTION
    );
    // The arithmetic proof the evidence records: the busiest function must
    // still be control_while_function_ir at exactly 248, with the 8-local
    // headroom floor preserved (STEP-0343 established the 248 value and the
    // floor at 8; the C1 fix must not consume any of it).
    assert_eq!(
        busiest_name, "parser.control_while_function_ir",
        "the busiest selfhost function must stay control_while_function_ir"
    );
    assert_eq!(
        busiest_locals, 248,
        "control_while_function_ir must stay at 248/256; the C1 fix added a local"
    );
    // Report the locals of the functions the C1 fix touches so the
    // evidence can state their exact headroom too.
    for (locals, name) in &ranked {
        if matches!(
            *name,
            "parser.function_declaration_index"
                | "parser.module_qualified_declaration_index"
                | "parser.construct_user_call_parts"
                | "parser.construct_expression_kind"
        ) {
            println!("TOUCHED {name}: {locals} locals");
        }
    }
}
