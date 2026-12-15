//! M22 W5-19: settle whether whole-file pin cluster C1 is a harness artifact
//! or a real module-set capability gap.
//!
//! The M15 census found cluster C1 = four failing whole-file pins
//! (compiler.sico, checker.sico, compiler_parser.sico, parser_driver.sico),
//! all failing on a *qualified sibling-module call* (e.g. `compiler_lexer.lex`,
//! `compiler_parser.lossless_tokens`, `parser.lex_words`). The whole-file pins
//! lower each module standalone, so the callee module body is never in the
//! compile set, while the Rust oracle resolves the same calls through
//! `sico_ir::lower_core_modules`. This file measures which of the two it is.
//!
//! Measurement strategy (both directions, so the verdict is empirical, not a
//! prose assertion):
//!
//! 1. `c1_two_module_input_is_a_typed_refusal_not_a_module_set` — the guest
//!    frontend has no module-set entry point (`main` dispatches only on
//!    single-source `--*` flags and otherwise lexes the one `stdin` text;
//!    `parser.scalar_ir(words, src)` takes one source). A two-module input is
//!    therefore one source text whose leading `module` header is the same
//!    CLI-entry-level typed refusal STEP-0669 pins for the standalone
//!    `module parser` header (`ERR:E-SH-IR-MODULE`). This pins the *absence*
//!    of a module-set path instead of asserting it in prose.
//!
//! 2. `c1_qualified_sibling_call_is_refused_even_when_callee_is_declared` —
//!    the decisive discriminator. The guest lowers a *declared* unqualified
//!    user call in the host-call-argument position (control, exit 0), but the
//!    same call spelled `callee.fn(...)` — with the `use callee.fn` import
//!    line AND the `fn` declaration both present in the compile set — is a
//!    typed refusal. The `callee.` prefix is the sole delta, and the guest's
//!    `function_declaration_index` never binds a module-qualified prefix, so
//!    adding the callee module body to the compile set cannot flip the pin.
//!
//! Verdict from both measurements: C1 is a REAL GAP. The guest frontend cannot
//! compile a module set (no entry point) and cannot resolve a qualified
//! sibling-module call even when the callee is declared and imported; closing
//! C1 is frontend work (a module-set driver plus module-qualified name
//! resolution), not a harness change.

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

/// Control: the callee is declared in the compile set and called unqualified
/// in the host-call-argument position (the canonical C1 shape minus the
/// `callee.` prefix).
fn control_source() -> String {
    format!(
        r#"{BOILERPLATE}function fn(x: I64) returns Text:
  return "x"
end function

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(fn(I64.literal(1))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#
    )
}

/// The C1 shape: the `use callee.fn` import line and the `fn` declaration are
/// both present in the compile set, and the caller body spells the call
/// `callee.fn(...)` exactly as the pinned selfhost sources spell their
/// sibling calls.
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

/// A genuine two-module set (callee module + caller module), concatenated the
/// only way the single-stdin guest frontend can receive more than one module.
fn two_module_source() -> String {
    format!(
        r#"module callee

function fn(x: I64) returns Text:
  return "x"
end function

module caller

use callee.fn

{BOILERPLATE}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(callee.fn(I64.literal(1))), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#
    )
}

/// Negative measurement (mandated): pin the exact typed refusal the guest
/// produces for a two-module input, so the absence of a module-set path is
/// pinned rather than asserted in prose.
#[test]
fn c1_two_module_input_is_a_typed_refusal_not_a_module_set() {
    let source = two_module_source();
    let default_outcome = run_guest(&source);
    let split_outcome = run_guest_with_args(&source, vec!["--emit-ir-split".to_owned()]);
    for (label, outcome) in [("default", &default_outcome), ("--emit-ir-split", &split_outcome)] {
        assert_eq!(
            outcome,
            &RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "ERR:E-SH-IR-MODULE".into(),
            },
            "{label}: a two-module input must stay the single-text module-header typed refusal (actual={outcome:?})"
        );
    }
}

/// Decisive discriminator: the guest resolves a declared unqualified call but
/// refuses the same call qualified, even with the import line and the callee
/// declaration both present. The `callee.` prefix is the sole delta, so C1 is
/// a guest capability gap, not a harness artifact.
#[test]
fn c1_qualified_sibling_call_is_refused_even_when_callee_is_declared() {
    let control = run_guest(&control_source());
    let RunOutcome::Output(output) = control else {
        panic!("control (declared unqualified call) must lower: {control:?}");
    };
    assert_eq!(output.exit_code, 0, "control stderr: {:?}", output.stderr);
    assert!(
        !output.stdout.is_empty(),
        "control must emit the module IR, not an empty program"
    );

    // The exact door is context-dependent (compiler.sico:859 -> CALL-TARGET,
    // compiler_parser.sico:6 -> EXPRESSION, parser_driver.sico:34 ->
    // GWPACK-OTHER), so this pin asserts the canonical C1 door for the
    // host-call-argument position (matches the compiler.sico:859 shape) and
    // surfaces any other door in the failure for the evidence record.
    let qualified = run_guest(&qualified_source());
    assert_eq!(
        qualified,
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into(),
        },
        "the qualified sibling call must hit the canonical C1 door (actual={qualified:?})"
    );
}
