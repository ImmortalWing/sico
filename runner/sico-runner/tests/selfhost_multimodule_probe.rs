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
//! 2. `c1_qualified_sibling_call_lowers_when_callee_is_declared` —
//!    the decisive discriminator, a three-variant controlled design isolating
//!    the two variables (`use callee.fn` import line and `callee.` call
//!    prefix): control (no use, unqualified) lowers to exit 0, use-only (use
//!    line, unqualified) lowers to exit 0, and qualified (use line, qualified)
//!    lowers to exit 0 with the `call` op bound to the declared member.
//!    STEP-0724 (M21) made the guest's declaration index module-qualified
//!    (bare name AND `module.member` key) and call-target resolution resolve
//!    `callee.fn(...)` to the qualified key, so the qualified variant is no
//!    longer a refusal; this test pins that fix.
//!
//! Verdict from both measurements: C1's module-set half is still a REAL GAP —
//! the guest frontend cannot compile a module set (no entry point, so a
//! two-module input is one source text whose `module` header is the
//! `ERR:E-SH-IR-MODULE` refusal) — while its qualified-call half is closed by
//! the STEP-0724 frontend work: a qualified sibling call lowers whenever the
//! member is declared and the `use Q . m` import line is present.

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

/// Use-only variant: the `use callee.fn` import line is present but the call
/// stays unqualified. Differs from the control only by the `use` line, so it
/// isolates the import variable from the `callee.` prefix.
fn use_only_source() -> String {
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
    for (label, outcome) in [
        ("default", &default_outcome),
        ("--emit-ir-split", &split_outcome),
    ] {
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

/// Decisive discriminator, run as a three-variant controlled design so the
/// two variables (`use callee.fn` import line, `callee.` call prefix) are
/// isolated from each other:
///   * control   (no use, unqualified) -> lowers (exit 0);
///   * use-only  (use line, unqualified) -> lowers (exit 0) — the import line
///     alone neither breaks nor enables the qualified form;
///   * qualified (use line, qualified) -> lowers (exit 0, `sico.ir.v0`) with
///     the `call` op bound to the declared member. STEP-0724 made the guest
///     declaration index module-qualified, so this variant pins the fix
///     instead of the old `ERR:E-SH-IR-CALL-TARGET`; the unresolvable
///     qualifier stays pinned as a refusal in
///     `selfhost_module_qualification.rs`.
#[test]
fn c1_qualified_sibling_call_lowers_when_callee_is_declared() {
    for (label, source) in [
        ("control (no use, unqualified)", control_source()),
        ("use-only (use line, unqualified)", use_only_source()),
    ] {
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("{label} must lower: {outcome:?}");
        };
        assert_eq!(output.exit_code, 0, "{label} stderr: {:?}", output.stderr);
        assert!(
            !output.stdout.is_empty(),
            "{label} must emit the module IR, not an empty program"
        );
    }

    // The qualified variant is the STEP-0724 fix under test. Assert the shape
    // that changed, not merely exit 0: the `call` op bound to the declared
    // member (function id 1, one argument), and the caller's own source span —
    // the `callee` word start 579 through just after `)` at 604 in
    // `qualified_source()` — matching the Rust oracle's `token_range`.
    let qualified = run_guest(&qualified_source());
    let RunOutcome::Output(output) = qualified else {
        panic!("the qualified sibling call must lower now: {qualified:?}");
    };
    assert_eq!(output.exit_code, 0, "stderr: {:?}", output.stderr);
    let ir = String::from_utf8_lossy(&output.stdout);
    assert!(
        !ir.is_empty(),
        "must emit the module IR, not an empty program"
    );
    assert!(
        ir.contains("sico.ir.v0"),
        "must emit the sico.ir.v0 module document: {ir}"
    );
    assert!(
        ir.contains(r#"{"op":"call","data":{"function":1,"arguments":[1]}}"#),
        "the callee.fn call must lower to the call op bound to the declared member: {ir}"
    );
    assert!(
        ir.contains(r#"{"start":579,"end":604}"#),
        "the call op must keep the caller's own source span (callee word start, then after ')'): {ir}"
    );
}
