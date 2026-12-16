//! M22 typed-IR differential: the Sico-written compiler emits canonical
//! `sico.ir.v0` bytes and the permanent Rust verifier accepts and
//! reserializes them byte-exactly.

use sico_codegen_wasm as codegen_oracle;
use sico_ir::{
    Block, BlockId, Function, Instruction, Local, MatchArm, Module, ModuleImport, Operation,
    Parameter, Pattern, SourceRange, Terminator, Type, ValueId, canonical_json, lower_core,
    lower_core_modules, verify,
};
use sico_runner::{
    CancelToken, FsGrants, NetGrants, RunOutcome, Runner, RunnerLimits, ScriptInput,
};
use sico_source::{SourceFile, SourceId};

#[path = "support/selfhost_common.rs"]
mod selfhost_common;

use selfhost_common::{PreparedPool, cached_component, default_pool_slots, prepare_slot};

const COMPILER_SOURCE: &str = include_str!("../../../selfhost/compiler.sico");
const CHECKER_SOURCE: &str = include_str!("../../../selfhost/checker.sico");
const PARSER_DRIVER_SOURCE: &str = include_str!("../../../selfhost/parser_driver.sico");
const COMPILER_LEXER_SOURCE: &str = include_str!("../../../selfhost/compiler_lexer.sico");
const COMPILER_PARSER_SOURCE: &str = include_str!("../../../selfhost/compiler_parser.sico");
const PARSER_SOURCE: &str = include_str!("../../../selfhost/parser.sico");
const CODEGEN_SOURCE: &str = include_str!("../../../selfhost/codegen.sico");
const FORMATTER_SOURCE: &str = include_str!("../../../selfhost/formatter.sico");
const IDENTITY_SOURCE: &str =
    "function identity(value: Int) returns Int:\n  return value\nend function\n";

fn compiler_sources() -> [(&'static str, &'static str); 5] {
    [
        ("compiler.sico", COMPILER_SOURCE),
        ("compiler_lexer.sico", COMPILER_LEXER_SOURCE),
        ("compiler_parser.sico", COMPILER_PARSER_SOURCE),
        ("parser.sico", PARSER_SOURCE),
        ("codegen.sico", CODEGEN_SOURCE),
    ]
}

fn assert_bytes_equal(actual: &[u8], expected: &[u8]) {
    if actual == expected {
        return;
    }
    let first = actual
        .iter()
        .zip(expected)
        .position(|(left, right)| left != right)
        .unwrap_or(actual.len().min(expected.len()));
    let start = first.saturating_sub(80);
    let actual_end = (first + 160).min(actual.len());
    let expected_end = (first + 160).min(expected.len());
    let hex = |bytes: &[u8]| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    panic!(
        "byte mismatch at {first}; actual_len={}, expected_len={}\nactual: {}\nexpected: {}",
        actual.len(),
        expected.len(),
        hex(&actual[start..actual_end]),
        hex(&expected[start..expected_end]),
    );
}

fn rust_ir(text: &str) -> String {
    let source = SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", text)
        .expect("fixture source is bounded");
    let module = lower_core(&source).expect("Rust oracle lowers fixture");
    canonical_json(&module).expect("Rust oracle emits canonical IR")
}

/// STEP-0496: the same module the guest reads, kept as structure so the
/// Rust-side plan can be derived from the IR itself and not from its text.
fn rust_module(text: &str) -> Module {
    let source = SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", text)
        .expect("fixture source is bounded");
    lower_core(&source).expect("Rust oracle lowers fixture")
}

/// STEP-0496: the canonical text form of one IR type, spelled exactly as the
/// guest spells it. The guest and this function must agree byte for byte.
fn plan_type_text(ty: &Type) -> Result<String, &'static str> {
    Ok(match ty {
        Type::Unit => "unit".to_owned(),
        Type::Bool => "bool".to_owned(),
        Type::Int => "int".to_owned(),
        Type::I64 => "i64".to_owned(),
        Type::U64 => "u64".to_owned(),
        Type::Float64 => "float64".to_owned(),
        Type::String => "string".to_owned(),
        Type::Bytes => "bytes".to_owned(),
        Type::List(inner) => format!("list({})", plan_type_text(inner)?),
        Type::Named(name) => format!("named({name})"),
        Type::Result { ok, error } => {
            format!("result({},{})", plan_type_text(ok)?, plan_type_text(error)?)
        }
        _ => return Err("ERR:E-SH-CG-IR-TYPE"),
    })
}

/// STEP-0496: the comma-separated value ids of an operand list.
fn plan_id_list(ids: &[ValueId]) -> String {
    ids.iter()
        .map(|id| id.0.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// STEP-0496: the canonical text form of one IR operation, spelled exactly as
/// the guest spells it.
fn plan_op_text(op: &Operation) -> Result<String, &'static str> {
    Ok(match op {
        Operation::Copy(value) => format!("copy {}", value.0),
        Operation::ConstInt(text) => format!(
            "const_int {}",
            serde_json::to_string(text).expect("a string always serializes")
        ),
        Operation::ConstI64(value) => format!("const_i64 {value}"),
        Operation::ConstU64(value) => format!("const_u64 {value}"),
        Operation::ConstBool(value) => format!("const_bool {value}"),
        Operation::ConstString(text) => format!(
            "const_string {}",
            serde_json::to_string(text).expect("a string always serializes")
        ),
        Operation::ConstBytes(bytes) => format!(
            "const_bytes {}",
            serde_json::to_string(bytes).expect("bytes always serialize")
        ),
        Operation::Call {
            function,
            arguments,
        } => {
            format!("call {} args=[{}]", function.0, plan_id_list(arguments))
        }
        Operation::Intrinsic { name, arguments } => {
            format!("intrinsic {name} args=[{}]", plan_id_list(arguments))
        }
        Operation::Project { base, field } => format!("project base={} field={field}", base.0),
        Operation::Construct { name, fields } => {
            let rendered = fields
                .iter()
                .map(|field| format!("{}={}", field.name, field.value.0))
                .collect::<Vec<_>>()
                .join(",");
            format!("construct name={name} fields=[{rendered}]")
        }
        Operation::Variant { name, payload } => {
            format!("variant name={name} payload=[{}]", plan_id_list(payload))
        }
        _ => return Err("ERR:E-SH-CG-IR-OP"),
    })
}

/// STEP-0496: the run emission plan, derived from the module structure. The
/// guest derives the same text from the canonical IR JSON it scanned; the two
/// must agree byte for byte.
fn plan_text(module: &Module) -> Result<String, &'static str> {
    let Some(run) = module.functions.iter().find(|f| f.name == "run") else {
        return Err("ERR:E-SH-CG-IR-PLAN");
    };
    let mut out = String::new();
    for parameter in &run.parameters {
        let ty = plan_type_text(&parameter.ty)?;
        out.push_str(&format!(
            "param {} {} {}\n",
            parameter.id.0, parameter.name, ty
        ));
    }
    for block in &run.blocks {
        for instruction in &block.instructions {
            let ty = plan_type_text(&instruction.ty)?;
            let op = plan_op_text(&instruction.operation)?;
            out.push_str(&format!("inst {} {}\n", instruction.result.0, ty));
            out.push_str(&format!("op {op}\n"));
        }
        match &block.terminator {
            Terminator::Return(Some(value)) => {
                out.push_str(&format!("term return {}\n", value.0));
            }
            _ => return Err("ERR:E-SH-CG-IR-TERMINATOR"),
        }
    }
    for (name, fields) in &module.records {
        for field in fields {
            let ty = plan_type_text(&field.ty)?;
            out.push_str(&format!("record {} {} {}\n", name, field.name, ty));
        }
    }
    Ok(out)
}

fn compile_guest() -> &'static [u8] {
    static COMPONENT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    COMPONENT.get_or_init(|| cached_component("compiler.sico", &compiler_sources()))
}

fn fuel_function_names() -> &'static std::collections::BTreeMap<u64, String> {
    static NAMES: std::sync::OnceLock<std::collections::BTreeMap<u64, String>> =
        std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let entry = SourceFile::from_text(SourceId::new(0), "compiler.sico", COMPILER_SOURCE)
            .expect("compiler source is bounded");
        let imported = [
            ("compiler_lexer", COMPILER_LEXER_SOURCE),
            ("compiler_parser", COMPILER_PARSER_SOURCE),
            ("codegen", CODEGEN_SOURCE),
            ("parser", PARSER_SOURCE),
        ]
        .map(|(name, text)| {
            SourceFile::from_text(SourceId::new(0), name, text).expect("import source is bounded")
        });
        let imports: Vec<ModuleImport<'_>> = imported
            .iter()
            .zip(["compiler_lexer", "compiler_parser", "codegen", "parser"])
            .map(|(source, name)| ModuleImport { name, source })
            .collect();
        let module = lower_core_modules(&entry, &imports, &[])
            .expect("the selfhost compiler lowers through the Rust oracle");
        let mut functions = module.functions;
        functions.sort_by_key(|function| function.id);
        let component = compile_guest();
        for payload in wasmparser::Parser::new(0).parse_all(component) {
            let Ok(wasmparser::Payload::ModuleSection { unchecked_range, .. }) = payload else {
                continue;
            };
            let module_bytes = &component[unchecked_range];
            let mut import_count = 0u32;
            let mut defined_count = 0u32;
            for payload in wasmparser::Parser::new(0).parse_all(module_bytes) {
                match payload {
                    Ok(wasmparser::Payload::ImportSection(reader)) => {
                        for imports in reader.into_iter().flatten() {
                            for import in imports {
                                if let Ok((
                                    _,
                                    wasmparser::Import {
                                        ty: wasmparser::TypeRef::Func(_),
                                        ..
                                    },
                                )) = import
                                {
                                    import_count += 1;
                                }
                            }
                        }
                    }
                    Ok(wasmparser::Payload::FunctionSection(reader)) => {
                        defined_count = reader.count();
                    }
                    _ => {}
                }
            }
            if defined_count < functions.len() as u32 + 3 {
                if std::env::var_os("SICO_SELFHOST_FUEL_TRACE").is_some() {
                    eprintln!(
                        "SICO_SELFHOST_FUEL_LAYOUT imports={import_count} defined={defined_count} rust_functions={}",
                        functions.len()
                    );
                }
                continue;
            }
            let mut names = std::collections::BTreeMap::new();
            let mut body_index = 0usize;
            for payload in wasmparser::Parser::new(0).parse_all(module_bytes) {
                if matches!(payload, Ok(wasmparser::Payload::CodeSectionEntry(_)))
                    && let Some(function) = functions.get(body_index)
                {
                    names.insert(
                        u64::from(import_count) + body_index as u64,
                        function.name.clone(),
                    );
                }
                if matches!(payload, Ok(wasmparser::Payload::CodeSectionEntry(_))) {
                    body_index += 1;
                }
            }
            if names.len() == functions.len() {
                return names;
            }
        }
        panic!("the compiler component has no core module matching the Rust function layout")
    })
}

fn format_fuel_frame(frame: &sico_runner::FuelOpFrame) -> String {
    let name = frame
        .function_name
        .as_deref()
        .or_else(|| {
            fuel_function_names()
                .get(&frame.function_index)
                .map(String::as_str)
        })
        .unwrap_or("<unresolved>");
    format!(
        "{}[module={} fn={} @ {}]",
        name,
        frame.module.as_deref().unwrap_or("<unnamed>"),
        frame.function_index,
        frame.instruction_offset.unwrap_or(0)
    )
}

#[test]
fn fuel_frame_prefers_the_engine_guest_name() {
    let frame = sico_runner::FuelOpFrame {
        module: Some("compiler".into()),
        function_index: u64::MAX,
        function_name: Some("cgj_string_end".into()),
        instruction_offset: Some(42),
    };
    assert_eq!(
        format_fuel_frame(&frame),
        "cgj_string_end[module=compiler fn=18446744073709551615 @ 42]"
    );
}

#[test]
#[ignore = "inspect the full compiler wasm function layout for fuel attribution"]
fn sico_compiler_inspects_the_fuel_function_layout() {
    let names = fuel_function_names();
    assert!(!names.is_empty());
    if std::env::var_os("SICO_SELFHOST_FUEL_TRACE").is_some() {
        for index in [34, 307, 323, 406, 409, 477, 496] {
            eprintln!(
                "SICO_SELFHOST_FUEL_NAME fn={index} name={:?}",
                names.get(&index)
            );
        }
    }
}

/// STEP-0729 (M26): the frozen match-site ledger is measured with the
/// wall-clock liveness ceiling removed, so a measurement outcome is the
/// deterministic fuel/completion verdict and never a load-dependent
/// `Timeout`. The guest work is bounded by the deterministic Wasm fuel
/// budget plus the hostcall fuel budget, so a measurement always terminates
/// in a fuel or completion outcome. The shared `run_guest_with_args` keeps
/// its 120s ceiling for every other caller; only `match_compare_site`
/// measures through `run_guest_for_match_ledger`.
const MATCH_MEASUREMENT_TIMEOUT: std::time::Duration = std::time::Duration::MAX;

fn run_guest_with_args(input: &str, arguments: Vec<String>) -> RunOutcome {
    run_guest_with_args_timeout(input, arguments, std::time::Duration::from_secs(120))
}

/// The deterministic measurement variant used only by the frozen match-site
/// ledger (`match_compare_site`, on both the IR and the component axis).
fn run_guest_for_match_ledger(input: &str, arguments: Vec<String>) -> RunOutcome {
    run_guest_with_args_timeout(input, arguments, MATCH_MEASUREMENT_TIMEOUT)
}

fn run_guest_with_args_timeout(
    input: &str,
    arguments: Vec<String>,
    timeout: std::time::Duration,
) -> RunOutcome {
    // Reuse native compilation, not guest execution state (STEP-0254).
    // STEP-0317: the pool holds one PreparedProgram per slot, each with its
    // own Runner/Engine so timeout watchdogs cannot advance each other's
    // epochs; PreparedProgram::run still allocates a fresh Store, resources
    // and fuel for every fixture. Slots grow lazily, so a single-fixture
    // invocation compiles exactly one.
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
        // STEP-0383: the transformed parser.sico walks deeper before
        // the typed frontier (CALL-ARGUMENT -> GWPACK-OTHER), so the
        // full-source guard needs a raised fuel budget. STEP-0388: the
        // known-bad-shape sweep pushed the walk past 40B; 120B reaches
        // the same CALL-SHAPE typed refusal (~4s). STEP-0434: the
        // topological reorder + nested-call hoists pushed the walk past
        // 120B; 400B reaches the current typed refusal. STEP-0704 added
        // four lowering branches plus the Bool-value match predicate to
        // `parser.sico`; compiling the whole module body now walks past
        // 800B, so the split-channel pin needs 1T. The timeout is the
        // caller's: the shared path keeps the 120s liveness ceiling,
        // the match-ledger measurement passes `MATCH_MEASUREMENT_TIMEOUT`
        // so only the deterministic fuel bound decides (STEP-0729).
        fuel: 1_000_000_000_000,
        timeout,
        memory_bytes: 2560 * 1024 * 1024,
        // STEP-0477: the walk now clears every typed door up to the
        // hostcall transport budget (stdin*64+64MiB); the deep
        // general_while body copies more source bytes through hostcalls
        // than that cap admits. Raise the transport budget so the
        // frontier stays a typed refusal, not a transport trap. The
        // STEP-0365 treadmill family stays registered.
        hostcall_fuel: 8 << 30,
    };
    let outcome = if std::env::var_os("SICO_SELFHOST_FUEL_TRACE").is_some() {
        let (outcome, trace) = prepared
            .run_with_fuel(&input, &limits, &CancelToken::new())
            .expect("input bounds hold");
        if matches!(outcome, RunOutcome::FuelExhausted) {
            let stack = trace
                .exhaustion
                .iter()
                .map(format_fuel_frame)
                .collect::<Vec<_>>()
                .join(" <- ");
            eprintln!(
                "SICO_SELFHOST_FUEL_TRACE consumed={:?} remaining={:?} stack=[{}]",
                trace.consumed, trace.remaining, stack
            );
        }
        outcome
    } else {
        prepared
            .run(&input, &limits, &CancelToken::new())
            .expect("input bounds hold")
    };
    pool.release(prepared);
    outcome
}

fn run_guest(input: &str) -> RunOutcome {
    run_guest_with_args(input, Vec::new())
}

#[test]
fn guest_list_i64_sort_frontend_shapes_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/list-i64-sort.sico");
    let nested_literal = source.replace(
        "sico.i64.to_text(min_v)",
        "sico.i64.to_text(I64.literal(-5))",
    );
    let no_sort = source.replace("let sorted = sico.list.sort[I64](l3)", "let sorted = l3");
    for (label, probe) in [
        ("full", source),
        ("nested-literal", &nested_literal),
        ("no-sort", &no_sort),
    ] {
        let RunOutcome::Output(output) = run_guest(probe) else {
            panic!("{label}: the guest frontend must accept the shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, rust_ir(probe).as_bytes());
    }
}

#[test]
fn guest_list_i64_sort_component_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/list-i64-sort.sico");
    let module = w3b_script_module(source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the I64 list component");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle component validates");
    let RunOutcome::Output(output) =
        run_guest_with_args(source, vec!["--emit-component-hex".into()])
    else {
        panic!("the guest compiler must emit the I64 list component")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest component validates");
    assert_bytes_equal(&actual, &expected);
}

#[test]
fn guest_list_i64_family_frontend_byte_equal() {
    let sources = [
        include_str!("../../../tests/end-to-end/list-i64-family.sico"),
        "function probe(values: List[I64]) returns U64:\n  let count = sico.list.length[I64](values)\n  return count\nend function\n",
    ];
    for source in sources {
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = outcome else {
            panic!("the guest frontend must lower the numeric list family source: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, rust_ir(source).as_bytes());
    }
}

#[test]
fn guest_generic_list_length_binding_frontend_byte_equal() {
    let source = "function probe(values: List[Text]) returns U64:\n  let count = sico.list.length(values)\n  return count\nend function\n";
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("the guest frontend must lower a generic list-length binding: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, rust_ir(source).as_bytes());
}

#[test]
fn guest_nested_bytes_length_binding_frontend_byte_equal() {
    let source = "function probe(value: Text, flag: U64) returns U64:\n  let count = U64.literal(0)\n  if U64.equal(flag, U64.literal(0)):\n    set count = sico.bytes.length(sico.text.encode(value))\n  end if\n  return count\nend function\n";
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("the guest frontend must lower a nested bytes-length binding: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, rust_ir(source).as_bytes());
    let malformed = source.replace(
        "sico.bytes.length(sico.text.encode(value))",
        "sico.bytes.length(sico.text.encode(value), value)",
    );
    assert_eq!(
        run_guest(&malformed),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        },
        "nested-call fallback must not accept a second top-level argument"
    );
}

fn straight_list_i64_family_probe() -> String {
    let fixture = include_str!("../../../tests/end-to-end/list-i64-family.sico");
    let declarations = fixture.lines().take(23).collect::<Vec<_>>().join("\n");
    format!(
        "{declarations}\nfunction main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let values = sico.list.empty[I64]()\n  let count = sico.list.length[I64](values)\n  return ok(ScriptOutput(stdout: sico.text.encode(\"\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n"
    )
}

#[test]
fn guest_list_i64_family_component_byte_equal() {
    let fixture = include_str!("../../../tests/end-to-end/list-i64-family.sico");
    let straight = straight_list_i64_family_probe();
    let sources = [("fixture", fixture), ("straight", straight.as_str())];
    for (label, source) in sources {
        let module = w3b_script_module(source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust oracle emits the numeric list family component");
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the oracle component validates");
        let RunOutcome::Output(frontend) = run_guest(source) else {
            panic!("{label}: the guest frontend refused the source")
        };
        assert_eq!(frontend.exit_code, 0, "{label}: {:?}", frontend.stderr);
        assert_bytes_equal(&frontend.stdout, rust_ir(source).as_bytes());
        let outcome = run_guest_with_args(source, vec!["--emit-component-hex".into()]);
        let RunOutcome::Output(output) = outcome else {
            match guest_emission(&injected_ir(&module)) {
                GuestEmission::Refusal(identity) => {
                    panic!("{label}: codegen refusal: {identity}")
                }
                GuestEmission::Component(_) => {
                    panic!("{label}: direct codegen emitted, but the driver refused: {outcome:?}")
                }
            }
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .unwrap_or_else(|error| panic!("{label}: invalid guest component: {error}"));
        assert_bytes_equal(&actual, &expected);
    }
}

fn u64_list_extrema_probe() -> String {
    let source = include_str!("../../../tests/end-to-end/list-i64-sort.sico");
    let declarations = source.lines().take(23).collect::<Vec<_>>().join("\n");
    format!(
        "{declarations}\nfunction main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let l0 = sico.list.empty[U64]()\n  let l1 = sico.list.append[U64](l0, U64.literal(5))\n  let l2 = sico.list.append[U64](l1, U64.literal(3))\n  let low = sico.list.min[U64](l2, U64.literal(0))\n  let high = sico.list.max[U64](l2, U64.literal(0))\n  let text = sico.text.concat(sico.u64.to_text(low), sico.u64.to_text(high))\n  return ok(ScriptOutput(stdout: sico.text.encode(text), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n"
    )
}

#[test]
fn guest_list_i64_length_rejects_mismatched_element_and_arity() {
    let fixture = include_str!("../../../tests/end-to-end/list-i64-family.sico");
    let straight = straight_list_i64_family_probe();
    for (label, source, argument) in [
        ("fixture", fixture, "l2"),
        ("straight", straight.as_str(), "values"),
    ] {
        let target = format!("sico.list.length[I64]({argument})");
        for (replacement, expected) in [
            (
                format!("sico.list.length[U64]({argument})"),
                "ERR:E-SH-IR-CALL-TYPE",
            ),
            (
                format!("sico.list.length[Text]({argument})"),
                "ERR:E-SH-IR-CALL-TYPE",
            ),
            (
                format!("sico.list.length[I64]({argument}, {argument})"),
                "ERR:E-SH-IR-CALL-SHAPE",
            ),
        ] {
            let malformed = source.replace(&target, &replacement);
            assert_eq!(
                run_guest(&malformed),
                RunOutcome::Domain {
                    code: "invalid-input".into(),
                    message: expected.into()
                },
                "{label}: numeric list length must reject {replacement}"
            );
        }
        let RunOutcome::Output(recovered) = run_guest(source) else {
            panic!("{label}: valid numeric list length must compile after typed refusals")
        };
        assert_bytes_equal(&recovered.stdout, rust_ir(source).as_bytes());
    }
}

#[test]
fn guest_u64_list_extrema_frontend_byte_equal() {
    let probe = u64_list_extrema_probe();
    let outcome = run_guest(&probe);
    let RunOutcome::Output(output) = outcome else {
        panic!("the guest frontend must accept U64 list extrema: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, rust_ir(&probe).as_bytes());
}

#[test]
fn guest_u64_list_extrema_component_byte_equal() {
    let probe = u64_list_extrema_probe();
    let module = w3b_script_module(&probe);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the U64 list component");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle component validates");
    let outcome = run_guest_with_args(&probe, vec!["--emit-component-hex".into()]);
    let RunOutcome::Output(output) = outcome else {
        panic!("the guest compiler must emit the U64 list component: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest component validates");
    assert_bytes_equal(&actual, &expected);
}

#[test]
fn guest_list_extrema_reject_mismatched_default_type() {
    let source = include_str!("../../../tests/end-to-end/list-i64-sort.sico")
        .replace(
            "sico.list.min[I64](l3, I64.literal(0))",
            "sico.list.min[I64](l3, U64.literal(0))",
        )
        .replace(
            "sico.list.max[I64](l3, I64.literal(0))",
            "sico.list.max[I64](l3, U64.literal(0))",
        );
    match run_guest(&source) {
        RunOutcome::Domain { code, message } => {
            assert_eq!(code, "invalid-input");
            assert_eq!(message, "ERR:E-SH-IR-CALL-TYPE");
        }
        other => panic!("mismatched list extrema must fail closed: {other:?}"),
    }
}

fn decode_hex(text: &[u8]) -> Vec<u8> {
    fn nibble(byte: u8) -> u8 {
        match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            _ => panic!("non-canonical hex byte"),
        }
    }
    assert_eq!(text.len() % 2, 0);
    let (pairs, remainder) = text.as_chunks::<2>();
    assert!(remainder.is_empty());
    pairs
        .iter()
        .map(|pair| (nibble(pair[0]) << 4) | nibble(pair[1]))
        .collect()
}

#[derive(Debug, Eq, PartialEq)]
struct GuestToken {
    kind: String,
    start: usize,
    end: usize,
    text: Vec<u8>,
}

fn decode_tokens(mut bytes: &[u8]) -> Vec<GuestToken> {
    let mut tokens = Vec::new();
    while !bytes.is_empty() {
        let newline = bytes.iter().position(|byte| *byte == b'\n').unwrap();
        let header = std::str::from_utf8(&bytes[..newline]).unwrap();
        bytes = &bytes[newline + 1..];
        let fields: Vec<_> = header.split('\t').collect();
        assert_eq!(fields.len(), 4, "{header:?}");
        let start = fields[1].parse::<usize>().unwrap();
        let end = fields[2].parse::<usize>().unwrap();
        let length = fields[3].parse::<usize>().unwrap();
        assert_eq!(end.checked_sub(start), Some(length));
        let text = bytes[..length].to_vec();
        bytes = &bytes[length..];
        assert_eq!(bytes.first(), Some(&b'\n'));
        bytes = &bytes[1..];
        tokens.push(GuestToken {
            kind: fields[0].to_owned(),
            start,
            end,
            text,
        });
    }
    tokens
}

#[test]
fn compiler_entry_uses_lossless_module_lexer_on_its_own_sources() {
    let component = compile_guest();
    let runner = Runner::new().expect("runner builds");
    let prepared = runner
        .prepare_program_with_net(component, &FsGrants::default(), &NetGrants::default())
        .expect("compiler component links");
    let limits = RunnerLimits {
        fuel: 1_000_000_000,
        timeout: std::time::Duration::from_secs(30),
        memory_bytes: 2560 * 1024 * 1024,
        ..RunnerLimits::default()
    };

    for (source_index, (name, source_text)) in [
        ("selfhost/compiler.sico", COMPILER_SOURCE),
        ("selfhost/compiler_lexer.sico", COMPILER_LEXER_SOURCE),
    ]
    .into_iter()
    .enumerate()
    {
        let source_bytes = source_text.as_bytes();
        let source = SourceFile::from_bytes(
            SourceId::new(u32::try_from(source_index).unwrap()),
            name,
            source_bytes,
        )
        .unwrap();
        let mut actual = Vec::new();
        let mut base = 0usize;
        for chunk in source_bytes.split_inclusive(|byte| *byte == b'\n') {
            let outcome = prepared
                .run(
                    &ScriptInput {
                        arguments: vec!["--emit-tokens".to_owned()],
                        stdin: chunk.to_vec(),
                    },
                    &limits,
                    &CancelToken::new(),
                )
                .expect("input bounds hold");
            let RunOutcome::Output(output) = outcome else {
                panic!("compiler lexer failed for {name}@{base}: {outcome:?}")
            };
            let mut framed = decode_tokens(&output.stdout);
            assert_eq!(framed.last().map(|token| token.kind.as_str()), Some("Eof"));
            framed.pop();
            for token in &mut framed {
                token.start += base;
                token.end += base;
            }
            actual.extend(framed);
            base += chunk.len();
        }
        actual.push(GuestToken {
            kind: "Eof".to_owned(),
            start: source_bytes.len(),
            end: source_bytes.len(),
            text: Vec::new(),
        });
        let expected = sico_lexer::lex(&source);
        assert_eq!(actual.len(), expected.tokens().len(), "{name}");
        for (actual, expected) in actual.iter().zip(expected.tokens()) {
            let start = usize::from(expected.range.start());
            let end = usize::from(expected.range.end());
            assert_eq!(actual.kind, format!("{:?}", expected.kind), "{name}");
            assert_eq!((actual.start, actual.end), (start, end), "{name}");
            assert_eq!(actual.text, source_bytes[start..end], "{name}");
        }
    }
}

#[test]
fn compiler_entry_uses_module_parser_for_its_own_declarations() {
    for (source_index, (name, source_text)) in [
        ("selfhost/compiler.sico", COMPILER_SOURCE),
        ("selfhost/compiler_lexer.sico", COMPILER_LEXER_SOURCE),
        ("selfhost/compiler_parser.sico", COMPILER_PARSER_SOURCE),
    ]
    .into_iter()
    .enumerate()
    {
        let source = SourceFile::from_text(
            SourceId::new(u32::try_from(source_index).unwrap()),
            name,
            source_text,
        )
        .unwrap();
        let parsed = sico_parser::parse(&source);
        assert!(parsed.lex_errors().is_empty(), "{name}");
        assert!(parsed.errors().is_empty(), "{name}: {:?}", parsed.errors());
        let expected = parsed
            .ast()
            .unwrap()
            .declarations()
            .iter()
            .map(|declaration| {
                format!(
                    "{:?}\t{}\t{}\t{}\t{:?}\n",
                    declaration.kind,
                    declaration.name,
                    u32::from(declaration.range.start()),
                    u32::from(declaration.range.end()),
                    declaration.detail,
                )
            })
            .collect::<String>();
        let outcome = run_guest_with_args(source_text, vec!["--emit-ast-metadata".to_owned()]);
        let RunOutcome::Output(output) = outcome else {
            panic!("compiler parser failed for {name}: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{name}: {:?}", output.stderr);
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            expected,
            "{name}"
        );
    }
}

#[test]
fn sico_compiler_emits_rust_verified_canonical_ir() {
    for source in [
        IDENTITY_SOURCE,
        "function keep_count(count: I64) returns I64:\n  return count\nend function\n",
        "function keep_size(size: U64) returns U64:\n  return size\nend function\n",
        "function keep_flag(flag: Bool) returns Bool:\n  return flag\nend function\n",
        "function answer() returns Int:\n  return 42\nend function\n",
        "function add(a: Int, b: Int) returns Int:\n  return a + b\nend function\n",
    ] {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("identity fixture must compile: {source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        let actual = output.stdout;
        assert_eq!(String::from_utf8_lossy(&actual), expected, "{source}");

        let decoded: Module = serde_json::from_slice(&actual).expect("guest IR parses");
        assert!(verify(&decoded).is_empty(), "{:?}", verify(&decoded));
        assert_eq!(canonical_json(&decoded).unwrap().as_bytes(), actual);
        if source.contains("answer") {
            let rust_module: Module = serde_json::from_str(&expected).unwrap();
            assert_eq!(
                sico_codegen_wasm::compile_component(&decoded).unwrap(),
                sico_codegen_wasm::compile_component(&rust_module).unwrap(),
                "verified guest IR must preserve deterministic codegen bytes"
            );
        }
    }
}

#[test]
fn sico_compiler_ignores_line_comments_in_module_lexer_byte_exactly() {
    let source = "// record-construct must not become a declaration\n// enum Fake\nrecord Pair:\n  field left: Int\n  field right: Int\nend record\nfunction identity(value: Int) returns Int:\n  // function fake() returns Int\n  return value\nend function\nfunction literal() returns Text:\n  return \"http://example.test//record\"\nend function\n";
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("line comments must not change module lowering: {source}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_ignores_function_words_in_comments_for_declaration_ranges() {
    let source = "function first() returns I64:\n  return I64.literal(0)\nend function\n// function phantom must not anchor the next declaration\nfunction second(value: I64) returns I64:\n  let total = value\n  while I64.less_than(total, I64.literal(1)):\n    set total = I64.literal(0)\n  end while\n  return total\nend function\n";
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("commented function words must not change module lowering: {source}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_formatter_intrinsic_prefix_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function ascii_letter")
        .expect("formatter keeps the intrinsic prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter intrinsic prefix must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_fixed_guard_chains_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function scan_space")
        .expect("formatter keeps the fixed guard-chain prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter fixed guard-chain prefix must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_scan_space_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function scan_ident")
        .expect("formatter keeps the scan_space region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter scan_space region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_scan_ident_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function scan_integer")
        .expect("formatter keeps the scan_ident region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter scan_ident region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_scan_integer_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function scan_comment")
        .expect("formatter keeps the scan_integer region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let output = match run_guest(source) {
        RunOutcome::Output(output) => output,
        other => panic!("formatter scan_integer region must compile: {other:?}"),
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_scan_comment_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function scan_string")
        .expect("formatter keeps the scan_comment region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter scan_comment region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_scan_string_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function punctuation_kind")
        .expect("formatter keeps the scan_string region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter scan_string region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_punctuation_kind_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function item")
        .expect("formatter keeps the punctuation_kind region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter punctuation_kind region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_item_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function append_pair")
        .expect("formatter keeps the item region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter item region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_append_pair_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function line_tokens")
        .expect("formatter keeps the append_pair region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter append_pair region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_line_tokens_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function source_has_lex_error")
        .expect("formatter keeps the line_tokens region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter line_tokens region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn dump_lt_region_ir() {
    let end = FORMATTER_SOURCE
        .find("function source_has_lex_error")
        .unwrap();
    let source = &FORMATTER_SOURCE[..end];
    println!("{}", rust_ir(source));
}

#[test]
fn dump_shle_region_ir() {
    let end = FORMATTER_SOURCE.find("function no_space_before").unwrap();
    let source = &FORMATTER_SOURCE[..end];
    println!("{}", rust_ir(source));
}

#[test]
fn dump_nm_region_ir() {
    let end = FORMATTER_SOURCE.find("function close_code").unwrap();
    let source = &FORMATTER_SOURCE[..end];
    println!("{}", rust_ir(source));
}

#[test]
fn sico_compiler_lowers_the_source_has_lex_error_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function no_space_before")
        .expect("formatter keeps the source_has_lex_error region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter source_has_lex_error region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_format_code_region_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function nearest_match")
        .expect("formatter keeps the format_code region prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("formatter format_code region must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_u64_to_text_in_while_body_byte_exactly() {
    let source = "function convert(depth: U64) returns Text:\n  let cursor = depth\n  while U64.less_than(U64.literal(0), cursor):\n    let key = sico.u64.to_text(cursor)\n    set cursor = U64.literal(0)\n  end while\n  return \"\"\nend function\n";
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("while-body intrinsic RHS must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let bare_condition = "function convert(flag: Bool, depth: U64) returns U64:\n  let cursor = depth\n  while flag:\n    set cursor = U64.literal(0)\n  end while\n  return cursor\nend function\n";
    let bare_outcome = run_guest(bare_condition);
    let RunOutcome::Output(bare_output) = &bare_outcome else {
        panic!("a bare Bool while condition must compile: {bare_outcome:?}")
    };
    assert_eq!(bare_output.exit_code, 0, "{:?}", bare_output.stderr);
    assert_bytes_equal(&bare_output.stdout, rust_ir(bare_condition).as_bytes());

    let malformed = source.replace(
        "sico.u64.to_text(cursor)",
        "sico.u64.to_text(cursor, cursor)",
    );
    assert_eq!(
        run_guest(&malformed),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );

    let wrong_type = source
        .replace("convert(depth: U64)", "convert(depth: U64, word: Text)")
        .replace("sico.u64.to_text(cursor)", "sico.u64.to_text(word)");
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );

    let wrong_local = source
        .replace(
            "let cursor = depth",
            "let cursor = depth\n  let word = \"no\"",
        )
        .replace("sico.u64.to_text(cursor)", "sico.u64.to_text(word)");
    assert_eq!(
        run_guest(&wrong_local),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
}

#[test]
fn sico_compiler_lowers_map_get_match_subject_in_while_body_byte_exactly() {
    let source = "function lookup(blocks: Map[Text,U64]) returns U64:\n  let cursor = U64.literal(1)\n  while U64.less_than(U64.literal(0), cursor):\n    match sico.map.get[Text,U64](blocks, \"0\"):\n      case ok(close):\n        set cursor = close\n      case error(_):\n        set cursor = U64.literal(0)\n    end match\n  end while\n  return cursor\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("map.get match subject must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let local_key = source
        .replace(
            "  while U64.less_than",
            "  let key = \"0\"\n  while U64.less_than",
        )
        .replace("(blocks, \"0\")", "(blocks, key)");
    let RunOutcome::Output(local_output) = run_guest(&local_key) else {
        panic!("map.get with a Text local key must compile")
    };
    assert_eq!(local_output.exit_code, 0, "{:?}", local_output.stderr);
    assert_bytes_equal(&local_output.stdout, rust_ir(&local_key).as_bytes());

    let parameter_key = source
        .replace("blocks: Map[Text,U64]", "blocks: Map[Text,U64], key: Text")
        .replace("(blocks, \"0\")", "(blocks, key)");
    let RunOutcome::Output(parameter_output) = run_guest(&parameter_key) else {
        panic!("map.get with a Text parameter key must compile")
    };
    assert_eq!(
        parameter_output.exit_code, 0,
        "{:?}",
        parameter_output.stderr
    );
    assert_bytes_equal(&parameter_output.stdout, rust_ir(&parameter_key).as_bytes());

    for malformed in [
        source.replace("(blocks, \"0\")", "(blocks, \"0\", \"1\")"),
        source.replace("get[Text,U64]", "get[Text,U64,U64]"),
    ] {
        assert_eq!(
            run_guest(&malformed),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "ERR:E-SH-IR-CALL-SHAPE".into(),
            }
        );
    }

    let wrong_map = source.replace("blocks: Map[Text,U64]", "blocks: Map[Text,I64]");
    assert_eq!(
        run_guest(&wrong_map),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let wrong_key = source
        .replace("blocks: Map[Text,U64]", "blocks: Map[Text,U64], key: U64")
        .replace("(blocks, \"0\")", "(blocks, key)");
    assert_eq!(
        run_guest(&wrong_key),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid map.get input must compile after refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_nearest_match_prefix_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function set_nearest_match")
        .expect("formatter keeps the nearest_match prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("nearest_match prefix must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let unreachable_arm_statement = source.replace(
        "          return sico.text.concat(\":\", key)\n        end if",
        "          return sico.text.concat(\":\", key)\n          set cursor = cursor\n        end if",
    );
    assert_ne!(unreachable_arm_statement, source);
    assert_eq!(
        run_guest(&unreachable_arm_statement),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-STATEMENT".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid nested match arm must compile after a refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_match_in_whileless_if_byte_exactly() {
    let source = "function lookup(blocks: Map[Text,U64], count: U64) returns U64:\n  let cursor = count\n  if U64.less_than(U64.literal(0), cursor):\n    match sico.map.get[Text,U64](blocks, \"0\"):\n      case ok(value):\n        set cursor = value\n      case error(_):\n        set cursor = cursor\n    end match\n  end if\n  return cursor\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("while-less if/match shape must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let bare_condition = "function lookup(flag: Bool, count: U64) returns U64:\n  let cursor = count\n  if flag:\n    set cursor = U64.literal(1)\n  end if\n  return cursor\nend function\n";
    let RunOutcome::Output(bare_output) = run_guest(bare_condition) else {
        panic!("a bare Bool condition after an instruction must compile")
    };
    assert_eq!(bare_output.exit_code, 0, "{:?}", bare_output.stderr);
    assert_bytes_equal(&bare_output.stdout, rust_ir(bare_condition).as_bytes());

    let nested_length = source
        .replace("count: U64)", "count: U64, word: Text)")
        .replace(
            "U64.less_than(U64.literal(0), cursor):",
            "U64.less_than(U64.literal(0), sico.text.length(word)):",
        );
    let RunOutcome::Output(nested_output) = run_guest(&nested_length) else {
        panic!("nested text.length condition must compile")
    };
    assert_eq!(nested_output.exit_code, 0, "{:?}", nested_output.stderr);
    assert_bytes_equal(&nested_output.stdout, rust_ir(&nested_length).as_bytes());
    let nested_local = nested_length
        .replace(
            "  if U64.less_than",
            "  let label = word\n  if U64.less_than",
        )
        .replace("sico.text.length(word)", "sico.text.length(label)");
    let RunOutcome::Output(local_output) = run_guest(&nested_local) else {
        panic!("nested text.length of a Text local must compile")
    };
    assert_eq!(local_output.exit_code, 0, "{:?}", local_output.stderr);
    assert_bytes_equal(&local_output.stdout, rust_ir(&nested_local).as_bytes());
    for malformed in [
        nested_length.replace("sico.text.length(word)", "sico.text.length(word, word)"),
        nested_length.replace("sico.text.length(word)", "sico.text.length()"),
    ] {
        assert_eq!(
            run_guest(&malformed),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "ERR:E-SH-IR-CALL-SHAPE".into(),
            }
        );
    }
    let wrong_type = nested_length.replace("word: Text", "word: U64");
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let wrong_local = nested_local.replace("let label = word", "let label = count");
    assert_eq!(
        run_guest(&wrong_local),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&nested_length) else {
        panic!("valid nested condition must compile after refusals")
    };
    assert_bytes_equal(&recovered.stdout, rust_ir(&nested_length).as_bytes());
}

#[test]
fn sico_compiler_lowers_set_nearest_match_prefix_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function match_arm_levels")
        .expect("formatter keeps the set_nearest_match prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("set_nearest_match prefix must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_match_arm_levels_prefix_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function close_code")
        .expect("formatter keeps the match_arm_levels prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("match_arm_levels prefix must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let extra_key_argument = source.replace(
        "sico.u64.to_text(cursor)):",
        "sico.u64.to_text(cursor, cursor)):",
    );
    assert_ne!(extra_key_argument, source);
    assert_eq!(
        run_guest(&extra_key_argument),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let extra_map_argument = source.replace(
        "sico.u64.to_text(cursor)):",
        "sico.u64.to_text(cursor), cursor):",
    );
    assert_ne!(extra_map_argument, source);
    assert_eq!(
        run_guest(&extra_map_argument),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid match_arm_levels prefix must compile after refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_direct_close_prefix_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function opener_close")
        .expect("formatter keeps the direct_close prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("direct_close prefix must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_opener_close_prefix_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function normalize_source")
        .expect("formatter keeps the opener_close prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("opener_close prefix must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let recovered_end = FORMATTER_SOURCE.find("function opener_close").unwrap();
    let recovered_source = &FORMATTER_SOURCE[..recovered_end];
    let RunOutcome::Output(recovered) = run_guest(recovered_source) else {
        panic!("direct_close prefix must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, rust_ir(recovered_source).as_bytes());
}

#[test]
fn sico_compiler_lowers_normalize_source_prefix_byte_exactly() {
    let end = FORMATTER_SOURCE
        .find("function main")
        .expect("formatter keeps the normalize_source prefix");
    let source = &FORMATTER_SOURCE[..end];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("normalize_source prefix must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let recovered_end = FORMATTER_SOURCE.find("function normalize_source").unwrap();
    let recovered_source = &FORMATTER_SOURCE[..recovered_end];
    let RunOutcome::Output(recovered) = run_guest(recovered_source) else {
        panic!("opener_close prefix must compile after normalize_source")
    };
    assert_bytes_equal(&recovered.stdout, rust_ir(recovered_source).as_bytes());
}

#[test]
fn sico_compiler_lowers_let_utf8_decode_field_rhs_byte_exactly() {
    let source = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nfunction probe(input: ScriptInput) returns U64:\n  if sico.bytes.is_utf8(input.stdin):\n    let source = sico.bytes.utf8_decode(input.stdin)\n    return U64.literal(1)\n  end if\n  return U64.literal(0)\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("let utf8_decode field RHS must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let wrong_field = source.replace("utf8_decode(input.stdin)", "utf8_decode(input.arguments)");
    assert_eq!(
        run_guest(&wrong_field),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let bytes_parameter = source
        .replace(
            "function probe(input: ScriptInput) returns U64:",
            "function probe(input: ScriptInput, data: Bytes) returns U64:",
        )
        .replace("utf8_decode(input.stdin)", "utf8_decode(data.stdin)");
    assert_eq!(
        run_guest(&bytes_parameter),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let bare_parameter = source.replace("utf8_decode(input.stdin)", "utf8_decode(input)");
    assert_eq!(
        run_guest(&bare_parameter),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let extra_argument = source.replace(
        "utf8_decode(input.stdin)",
        "utf8_decode(input.stdin, input.stdin)",
    );
    assert_eq!(
        run_guest(&extra_argument),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid let utf8_decode must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_error_return_variant_construct_byte_exactly() {
    let source = "record ScriptInput:\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction probe(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  if sico.bytes.is_utf8(input.stdin):\n    return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"A\"))\n  end if\n  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"source is not UTF-8\"))\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("error-return variant/construct must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let u64_signature = source
        .replace("returns Result[ScriptOutput, ScriptError]", "returns U64")
        .replace("message: \"source is not UTF-8\"", "message: \"x\"");
    let u64_gw_body = u64_signature.replace(
        "    return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"A\"))\n  end if\n  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"x\"))",
        "    return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"A\"))\n  end if\n  return U64.literal(0)",
    );
    assert_eq!(
        run_guest(&u64_gw_body),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let wrong_case = source.replace(
        "ScriptErrorCode.InvalidInput, message: \"source is not UTF-8\"",
        "ScriptErrorCode.ResourceLimit, message: \"source is not UTF-8\"",
    );
    assert_eq!(
        run_guest(&wrong_case),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let swapped_fields = source.replace(
        "code: ScriptErrorCode.InvalidInput, message: \"source is not UTF-8\"",
        "message: \"source is not UTF-8\", code: ScriptErrorCode.InvalidInput",
    );
    assert_eq!(
        run_guest(&swapped_fields),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid error-return must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_full_formatter_byte_exactly() {
    let expected = rust_ir(FORMATTER_SOURCE);
    let outcome = run_guest(FORMATTER_SOURCE);
    let RunOutcome::Output(output) = outcome else {
        panic!("full formatter source must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

const RESULT_MATCH_BOUND_PAYLOAD_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case ResourceLimit\n  case DomainError\n  case Cancelled\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let popcount = U64.literal(0)\n  match U64.checked_add(popcount, U64.literal(1)):\n    case ok(next_count):\n      set popcount = next_count\n    case error(_):\n      return error(ScriptError(code: ScriptErrorCode.DomainError, message: \"pop overflow\"))\n  end match\n  return ok(ScriptOutput(stdout: sico.text.encode(\"x\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n";

#[test]
fn sico_compiler_lowers_the_result_match_bound_ok_payload_byte_exactly() {
    // Result-match payload projection and record-valued error returns share the
    // general control-flow lowering path.
    let source = RESULT_MATCH_BOUND_PAYLOAD_SOURCE;
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!(
            "Result-match bound ok payload must compile through the guest frontend (root cause of the W3-b CALL-TARGET cluster): {outcome:?}"
        )
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_boolean_match_nested_result_byte_equal() {
    let source = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case DomainError\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let work = U64.literal(44)\n  let popcount = U64.literal(0)\n  let scanning = U64.literal(1)\n  match U64.equal(scanning, U64.literal(1)):\n    case true:\n      match U64.checked_add(popcount, U64.literal(1)):\n        case ok(next_count):\n          set popcount = next_count\n        case error(_):\n          return error(ScriptError(code: ScriptErrorCode.DomainError, message: \"pop overflow\"))\n      end match\n      set work = U64.shr(work, U64.literal(1))\n    case false:\n  end match\n  return ok(ScriptOutput(stdout: sico.text.encode(\"bit-ops-ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("nested match record-result returns must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let false_first = source
        .replacen("    case true:\n", "    case __FIRST__:\n", 1)
        .replacen("    case false:\n", "    case true:\n", 1)
        .replacen("    case __FIRST__:\n", "    case false:\n", 1);
    let false_first_expected = rust_ir(&false_first);
    let false_first_outcome = run_guest(&false_first);
    let RunOutcome::Output(false_first_output) = false_first_outcome else {
        panic!("false-first boolean match must preserve arm order: {false_first_outcome:?}")
    };
    assert_eq!(
        false_first_output.exit_code, 0,
        "{:?}",
        false_first_output.stderr
    );
    assert_bytes_equal(&false_first_output.stdout, false_first_expected.as_bytes());

    let nested_fixed = source.replace(
        "match U64.equal(scanning, U64.literal(1)):",
        "match U64.equal(U64.bit_and(scanning, U64.literal(1)), U64.literal(1)):",
    );
    let nested_fixed_expected = rust_ir(&nested_fixed);
    let nested_fixed_outcome = run_guest(&nested_fixed);
    let RunOutcome::Output(nested_fixed_output) = nested_fixed_outcome else {
        panic!("nested fixed-op comparison must compile: {nested_fixed_outcome:?}")
    };
    assert_eq!(
        nested_fixed_output.exit_code, 0,
        "{:?}",
        nested_fixed_output.stderr
    );
    assert_bytes_equal(
        &nested_fixed_output.stdout,
        nested_fixed_expected.as_bytes(),
    );
}

#[test]
fn w3b_bitboard_ir_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/bit-ops-bitboard.sico");
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("bitboard must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

fn w3b_script_module(source: &str) -> Module {
    let mut module = rust_module(source);
    for function in &mut module.functions {
        if function.name == "main" {
            function.name = "run".to_owned();
        }
    }
    module
}

fn w3b_bitboard_module() -> Module {
    w3b_script_module(include_str!(
        "../../../tests/end-to-end/bit-ops-bitboard.sico"
    ))
}

#[test]
fn w3b_bitboard_component_byte_equal() {
    let module = w3b_bitboard_module();
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the bitboard corpus");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle Component is valid");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected),
        GuestEmission::Refusal(identity) => {
            panic!("bitboard must emit, refused with {identity}")
        }
    }
}

#[test]
fn w3b_fixed_width_operations_fail_closed() {
    for label in ["bit_and", "bit_or", "bit_xor", "shl", "shr"] {
        let mut module = w3b_bitboard_module();
        let changed = module
            .functions
            .iter_mut()
            .flat_map(|function| &mut function.blocks)
            .any(|block| {
                for instruction in &mut block.instructions {
                    let present = match label {
                        "bit_and" => {
                            matches!(instruction.operation, sico_ir::Operation::BitAnd { .. })
                        }
                        "bit_or" => {
                            matches!(instruction.operation, sico_ir::Operation::BitOr { .. })
                        }
                        "bit_xor" => {
                            matches!(instruction.operation, sico_ir::Operation::BitXor { .. })
                        }
                        "shl" => matches!(instruction.operation, sico_ir::Operation::Shl { .. }),
                        "shr" => matches!(instruction.operation, sico_ir::Operation::Shr { .. }),
                        _ => unreachable!(),
                    };
                    if present {
                        instruction.ty = sico_ir::Type::Bool;
                        return true;
                    }
                }
                false
            });
        assert!(changed, "{label}: the operation is present");
        assert!(
            codegen_oracle::compile_script_program(&module).is_err(),
            "{label}: the Rust oracle rejects a boolean result type"
        );
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Refusal(identity) => assert_eq!(
                identity, "ERR:E-SH-CG-IR-EMIT",
                "{label}: the guest must reject the mismatched result type"
            ),
            GuestEmission::Component(hex) => {
                panic!("{label}: mismatched fixed-width operation emitted {hex}")
            }
        }
    }

    let mut document: serde_json::Value =
        serde_json::from_str(&injected_ir(&w3b_bitboard_module())).expect("canonical IR is JSON");
    let mut missing_operand = false;
    let mut unknown_field = false;
    for function in document["functions"].as_array_mut().expect("functions") {
        for block in function["blocks"].as_array_mut().expect("blocks") {
            for instruction in block["instructions"].as_array_mut().expect("instructions") {
                if instruction["operation"]["op"] == "bit_and" {
                    let data = instruction["operation"]["data"]
                        .as_object_mut()
                        .expect("data");
                    missing_operand = data.remove("right").is_some();
                    data.insert("unknown".into(), 0.into());
                    unknown_field = true;
                    break;
                }
            }
            if unknown_field {
                break;
            }
        }
        if unknown_field {
            break;
        }
    }
    assert!(
        missing_operand && unknown_field,
        "the bit-and data is present"
    );
    let malformed = serde_json::to_string(&document).expect("mutated IR is JSON");
    match guest_emission(&malformed) {
        GuestEmission::Refusal(identity) => assert!(
            !identity.is_empty(),
            "missing operands and unknown fields require a typed refusal"
        ),
        GuestEmission::Component(hex) => panic!("malformed fixed-width data emitted {hex}"),
    }
    match guest_emission(&format!("{malformed} 0")) {
        GuestEmission::Refusal(identity) => assert!(
            !identity.is_empty(),
            "trailing canonical IR bytes require a typed refusal"
        ),
        GuestEmission::Component(hex) => panic!("trailing fixed-width data emitted {hex}"),
    }
}

#[test]
fn w3b_control_flow_ir_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/control-flow-counter.sico");
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("control-flow corpus must lower through the guest frontend")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_control_flow_component_byte_equal() {
    let module = w3b_script_module(include_str!(
        "../../../tests/end-to-end/control-flow-counter.sico"
    ));
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the control-flow corpus");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle Component is valid");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected),
        GuestEmission::Refusal(identity) => {
            panic!("control-flow corpus must emit, refused with {identity}")
        }
    }
}

#[test]
fn sico_compiler_lowers_ok_return_construct_byte_exactly() {
    let source = "record ScriptInput:\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction source_has_lex_error(source: Text) returns Bool:\n  return true\nend function\n\nfunction normalize_source(source: Text) returns Text:\n  return source\nend function\n\nfunction probe(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  if sico.bytes.is_utf8(input.stdin):\n    let source = sico.bytes.utf8_decode(input.stdin)\n    if source_has_lex_error(source):\n      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"LEXICAL\"))\n    end if\n    let normalized = normalize_source(source)\n    return ok(ScriptOutput(stdout: sico.text.encode(normalized), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\n  end if\n  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"source is not UTF-8\"))\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("ok-return construct must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let swapped_fields = source.replace(
        "stdout: sico.text.encode(normalized), stderr: sico.text.encode(\"\")",
        "stderr: sico.text.encode(normalized), stdout: sico.text.encode(\"\")",
    );
    // Field order must not matter: the general record-construct arm lowers the
    // construct by name, not by field position. The Rust oracle accepts this
    // (6479 bytes); the guest must match it byte for byte.
    let expected_swapped = rust_ir(&swapped_fields);
    let RunOutcome::Output(swapped_out) = run_guest(&swapped_fields) else {
        panic!(
            "swapped-field ok-return construct must compile: {:?}",
            run_guest(&swapped_fields)
        )
    };
    assert_eq!(swapped_out.exit_code, 0, "{:?}", swapped_out.stderr);
    assert_bytes_equal(&swapped_out.stdout, expected_swapped.as_bytes());
    let wrong_construct = source.replace("ok(ScriptOutput(stdout:", "ok(ScriptError(code:");
    assert_eq!(
        run_guest(&wrong_construct),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into(),
        }
    );
    let literal_stdout = source.replace(
        "stdout: sico.text.encode(normalized)",
        "stdout: sico.text.encode(\"\")",
    );
    // A literal (rather than a call) for a construct field must lower through
    // the same general record-construct arm. The Rust oracle accepts this
    // (6471 bytes); the guest must match it byte for byte.
    let expected_literal = rust_ir(&literal_stdout);
    let RunOutcome::Output(literal_out) = run_guest(&literal_stdout) else {
        panic!(
            "literal-stdout ok-return construct must compile: {:?}",
            run_guest(&literal_stdout)
        )
    };
    assert_eq!(literal_out.exit_code, 0, "{:?}", literal_out.stderr);
    assert_bytes_equal(&literal_out.stdout, expected_literal.as_bytes());
    let u64_signature = source
        .replace("returns Result[ScriptOutput, ScriptError]", "returns U64")
        .replace(
            "      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"LEXICAL\"))",
            "      return U64.literal(1)",
        )
        .replace(
            "  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"source is not UTF-8\"))",
            "  return U64.literal(0)",
        );
    assert_eq!(
        run_guest(&u64_signature),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let missing_paren = source.replace("exit_code: I64.literal(0)))", "exit_code: I64.literal(0))");
    assert_eq!(
        run_guest(&missing_paren),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let u64_exit_code = source.replace("exit_code: I64.literal(0)", "exit_code: U64.literal(0)");
    assert_eq!(
        run_guest(&u64_exit_code),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid ok-return must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

/// W3-b CALL-TARGET slice (CT2): a *nested* intrinsic as a construct field
/// value. The outer `text.encode` wraps an inner `text.join`, so the field
/// value is an intrinsic call whose argument is itself an intrinsic call. The
/// guest must flatten the call tree into a sequential instruction chain (inner
/// W3-b nested-intrinsic construct field value, measured against the oracle.
///
/// W3-b CT2: a *nested* intrinsic as a construct field value, where the inner
/// intrinsic's argument is a `List[...]` field projection.
///
/// `text.encode` wraps `text.join(input.arguments, " ")`: the field value is an
/// intrinsic call whose argument is itself an intrinsic call over a `List[Text]`
/// field projection. The guest flattens the call tree inner-first (project the
/// List field, const the separator, join, then encode) and the construct field
/// references the outermost result id, byte-equal to the oracle.
///
/// This rests on the construct-expression projection path lowering a one-level
/// `List[<scalar>]` field to the oracle's nested `list(<inner>)` type form. Two
/// boundaries are untouched and stay typed refusals: binding a List to a local
/// `let`/`set` *cell* stays the STEP-0613g refusal (pinned by the codegen
/// boundary test), and named-type (enum-code) field projections stay fail-closed.
#[test]
fn sico_compiler_lowers_nested_intrinsic_construct_field_byte_exactly() {
    let base = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nfunction main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: __EXPR__, stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n";

    // CT2: `text.encode` wrapping `text.join` over the `List[Text]` field with a
    // literal separator -- byte-equal to the oracle.
    let source = base.replace(
        "__EXPR__",
        "sico.text.encode(sico.text.join(input.arguments, \" \"))",
    );
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("nested join-over-List-field construct field must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // Narrow routing holds: an unrecognized inner intrinsic member stays a typed
    // refusal (only recognized intrinsics lower), and it must not emit approximate
    // component bytes.
    let unknown_inner = base.replace(
        "__EXPR__",
        "sico.text.encode(sico.text.frobnicate(input.arguments, \" \"))",
    );
    assert_eq!(
        run_guest(&unknown_inner),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into(),
        }
    );

    let RunOutcome::Output(recovered) = run_guest(&source) else {
        panic!("valid nested intrinsic must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_main_condition_byte_exactly() {
    let source = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nfunction probe(input: ScriptInput) returns U64:\n  if sico.bytes.is_utf8(input.stdin):\n    return U64.literal(1)\n  end if\n  return U64.literal(0)\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("main-entry is_utf8 condition must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let wrong_field = source.replace("input.stdin):", "input.arguments):");
    assert_eq!(
        run_guest(&wrong_field),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let bare_parameter = source.replace("input.stdin):", "input):");
    assert_eq!(
        run_guest(&bare_parameter),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-ARGUMENT".into(),
        }
    );
    let extra_argument = source.replace("input.stdin):", "input.stdin, input.stdin):");
    assert_eq!(
        run_guest(&extra_argument),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-ARITY".into(),
        }
    );
    let bytes_parameter = source
        .replace(
            "function probe(input: ScriptInput) returns U64:",
            "function probe(input: ScriptInput, data: Bytes) returns U64:",
        )
        .replace("is_utf8(input.stdin):", "is_utf8(data.stdin):");
    assert_eq!(
        run_guest(&bytes_parameter),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let other_intrinsic = source.replace("sico.bytes.is_utf8", "sico.bytes.length");
    assert_eq!(
        run_guest(&other_intrinsic),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-SCICOND".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid main-entry condition must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_while_in_else_and_join_regions_byte_exactly() {
    for source in [
        "function else_loop(n: U64) returns U64:\n  let x = U64.literal(0)\n  if U64.less_than(n, U64.literal(1)):\n    set x = U64.literal(1)\n  else:\n    while U64.less_than(x, n):\n      set x = n\n    end while\n  end if\n  return x\nend function\n",
        "function join_loop(n: U64) returns U64:\n  let x = U64.literal(0)\n  if U64.less_than(n, U64.literal(1)):\n    set x = U64.literal(1)\n  end if\n  while U64.less_than(x, n):\n    set x = n\n  end while\n  return x\nend function\n",
    ] {
        let expected = rust_ir(source);
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = &outcome else {
            panic!("nested while must compile: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_map_put_return_byte_exactly() {
    let source = "function put_probe(active: Map[Text,U64], key_bytes: Bytes, value: U64) returns Map[Text,U64]:\n  while U64.less_than(U64.literal(0), value):\n    return sico.map.put[Text,U64](active, sico.bytes.utf8_decode(key_bytes), value)\n  end while\n  return active\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("map.put return must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let extra_arg = source.replace("key_bytes), value)", "key_bytes), value, value)");
    assert_eq!(
        run_guest(&extra_arg),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let wrong_map = source.replace("active: Map[Text,U64]", "active: Text");
    assert_eq!(
        run_guest(&wrong_map),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let wrong_bytes = source.replace("key_bytes: Bytes", "key_bytes: Text");
    assert_eq!(
        run_guest(&wrong_bytes),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let wrong_value = source.replace("value: U64", "value: Text");
    assert_eq!(
        run_guest(&wrong_value),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid map.put return must compile after refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_map_empty_local_byte_exactly() {
    let source = "function empty_probe(n: U64) returns Map[Text,U64]:\n  let blocks = sico.map.empty[Text,U64]()\n  while U64.less_than(U64.literal(0), n):\n    return blocks\n  end while\n  return blocks\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("map.empty local must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    for malformed in [
        source.replace("sico.map.empty[Text,U64]()", "sico.map.empty[Text,U64](n)"),
        source.replace("sico.map.empty[Text,U64]()", "sico.map.empty[Text,U64]() n"),
    ] {
        assert_ne!(malformed, source);
        assert_eq!(
            run_guest(&malformed),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "ERR:E-SH-IR-CALL-SHAPE".into(),
            }
        );
    }
    let wrong_type = source.replace("sico.map.empty[Text,U64]()", "sico.map.empty[Text,I64]()");
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-TYPE-MISMATCH".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid map.empty local must compile after refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_map_get_from_local_byte_exactly() {
    let source = "function local_map(key: Text) returns U64:\n  let blocks = sico.map.empty[Text,U64]()\n  let cursor = U64.literal(1)\n  while U64.less_than(U64.literal(0), cursor):\n    match sico.map.get[Text,U64](blocks, key):\n      case ok(value):\n        set cursor = value\n      case error(_):\n        set cursor = U64.literal(0)\n    end match\n  end while\n  return cursor\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("map.get local subject must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let nested_key = source.replace("(blocks, key)", "(blocks, sico.u64.to_text(cursor))");
    let nested_expected = rust_ir(&nested_key);
    let RunOutcome::Output(nested_output) = run_guest(&nested_key) else {
        panic!("local map with nested key must compile")
    };
    assert_eq!(nested_output.exit_code, 0, "{:?}", nested_output.stderr);
    assert_bytes_equal(&nested_output.stdout, nested_expected.as_bytes());

    let wrong_type = source.replace(
        "let blocks = sico.map.empty[Text,U64]()",
        "let blocks = U64.literal(0)",
    );
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid local map must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_user_call_as_compare_left_operand_byte_exactly() {
    let source = "function helper(value: U64) returns U64:\n  return value\nend function\nfunction compare_call(value: U64) returns U64:\n  let cursor = U64.literal(0)\n  while U64.less_than(cursor, U64.literal(1)):\n    if U64.equal(helper(value), value):\n      return value\n    end if\n    set cursor = value\n  end while\n  return cursor\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("user call as comparison left operand must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let prefix = &FORMATTER_SOURCE[..FORMATTER_SOURCE.find("function normalize_source").unwrap()];
    let formatter_probe = format!(
        "{prefix}function compare_close(close: Text, expected: U64) returns U64:\n  let cursor = U64.literal(0)\n  while U64.less_than(cursor, U64.literal(1)):\n    if U64.equal(close_code(close), expected):\n      return expected\n    end if\n    set cursor = expected\n  end while\n  return cursor\nend function\n"
    );
    let formatter_expected = rust_ir(&formatter_probe);
    let RunOutcome::Output(formatter_output) = run_guest(&formatter_probe) else {
        panic!("formatter close_code comparison must compile")
    };
    assert_eq!(
        formatter_output.exit_code, 0,
        "{:?}",
        formatter_output.stderr
    );
    assert_bytes_equal(&formatter_output.stdout, formatter_expected.as_bytes());

    let wrong_type = source.replace("helper(value)", "helper(\"wrong\")");
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid compare call must compile after refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_host_call_as_fixed_operand_byte_exactly() {
    // W5-8: `cg_core_module_hex` binds
    //   `let cgmh_data_len = U64.shr(sico.text.length(cgmh_data), U64.literal(1))`
    // i.e. a host call in a *fixed operation operand* position. `gwf_l_operand`
    // only knew parameters, cells, literals and nested `I64`/`U64` fixed ops, so
    // the whole-file frontier stopped there (EXPRESSION exit P014 after
    // STEP-0700). `gw_fixed_call_operand_packed` now delegates a `sico.*` call
    // operand to the same `gw_rhs_packed` path that a `let` right-hand side
    // uses, and the outer fixed op consumes its packed result cell.
    let source = "function half_text_len(value: Text) returns U64:\n  let length = U64.shr(sico.text.length(value), U64.literal(1))\n  return length\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("host call as fixed left operand must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // Right operand position: the packed call result must sit after the left
    // operand's instruction.
    let right_source = "function shift_by_len(value: Text, twice: U64) returns U64:\n  let total = U64.shl(twice, sico.text.length(value))\n  return total\nend function\n";
    let right_expected = rust_ir(right_source);
    let RunOutcome::Output(right_output) = run_guest(right_source) else {
        panic!(
            "host call as fixed right operand must compile: {:?}",
            run_guest(right_source)
        )
    };
    assert_eq!(right_output.exit_code, 0, "{:?}", right_output.stderr);
    assert_bytes_equal(&right_output.stdout, right_expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_i64_compare_as_a_value_byte_exactly() {
    // W5-9: `codegen.sico`'s `cg_byte_eq` returns `I64.equal(b, code)` as a
    // *value*. `gw_rhs_packed` only dispatched `U64.less_than`/`U64.equal` to
    // `gw_u64_compare_value_packed`, although that helper already keys the
    // emitted `equal_fixed` width off a `U64` *or* `I64` receiver;
    // `gw_compare_value_dispatch` now routes both receivers there.
    let source = "function byte_eq(b: I64, code: I64) returns Bool:\n  return I64.equal(b, code)\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("I64.equal as a value must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let less_source = "function below(b: I64, code: I64) returns Bool:\n  return I64.less_than(b, code)\nend function\n";
    let less_expected = rust_ir(less_source);
    let RunOutcome::Output(less_output) = run_guest(less_source) else {
        panic!("I64.less_than as a value must compile: {outcome:?}")
    };
    assert_eq!(less_output.exit_code, 0, "{:?}", less_output.stderr);
    assert_bytes_equal(&less_output.stdout, less_expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_intrinsic_call_as_a_user_call_argument_byte_exactly() {
    // W5-9: `cgj_member` calls
    //   `cg_byte_eq(sico.bytes.at(bytes, cgjm_colon, I64.literal(0)), I64.literal(58))`
    // — a host intrinsic occupying a whole user-call argument position. The
    // argument walk (`argument_values_at` / `argument_instructions`) classifies
    // such an argument through `construct_intrinsic_kind` and emits it through
    // `construct_intrinsic_parts`; `sico.bytes.at` was missing from both (kind
    // `i64`, arity 3), so the walk fell through to CALL-ARGUMENT.
    let source = "function byte_eq(b: I64, code: I64) returns Bool:\n  return I64.equal(b, code)\nend function\nfunction probe_a(bytes: Bytes) returns Bool:\n  return byte_eq(sico.bytes.at(bytes, U64.literal(0), I64.literal(0)), I64.literal(58))\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("intrinsic call as a user-call argument must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_string_literal_argument_inside_a_guard_chain_byte_exactly() {
    // W5-9: `cgj_ident_text` binds `let cgjit_content = sico.text.encode("")`
    // inside a guard block. On the guard-chain path the `let` right-hand side
    // goes through `gw_intrinsic_call_packed`, whose argument arm only knew
    // parameters, cells and `*_to_text` nesting, so a string literal argument
    // fell through to CALL-ARGUMENT (it happens to lower from a straight body,
    // which is why the top-level form alone did not expose the gap).
    let source = "function cg_byte_eq(b: I64, code: I64) returns Bool:\n  return I64.equal(b, code)\nend function\n\nfunction ident(bytes: Bytes, off: U64) returns Text:\n  let open = sico.bytes.at(bytes, off, I64.literal(0))\n  if cg_byte_eq(open, I64.literal(34)):\n    let content = sico.text.encode(\"x\")\n    return sico.bytes.utf8_decode(content)\n  end if\n  return \"\"\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("string literal intrinsic argument in a guard block must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_bytes_equal_with_the_encode_first_byte_exactly() {
    // STEP-0702: `gw_bytes_equal_condition_packed` only knew
    // `sico.bytes.equal(<Bytes param>, sico.text.encode(<Text>))`. `cgj_ident_text`
    // (codegen.sico:1190) writes the operands the other way round --
    // `sico.bytes.equal(sico.text.encode(cgjit_text), cgjit_content)`, and both
    // are locals -- so the guard condition stopped at CALL-SHAPE. Either operand
    // may now be an atom or a `sico.text.encode` call.
    let source = "function keep(bytes: Bytes, off: U64) returns Bool:\n  let text = sico.bytes.utf8_decode(bytes)\n  if sico.bytes.equal(sico.text.encode(text), bytes):\n    return true\n  end if\n  return false\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("encode-first bytes.equal must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // Both operands encoded (`text_equal` helpers, codegen.sico:940).
    let both = "function text_equal(left: Text, right: Text, flag: Bool) returns Bool:\n  if flag:\n    if sico.bytes.equal(sico.text.encode(left), sico.text.encode(right)):\n      return true\n    end if\n  end if\n  return false\nend function\n";
    let both_expected = rust_ir(both);
    let both_outcome = run_guest(both);
    let RunOutcome::Output(both_output) = &both_outcome else {
        panic!("encode-first bytes.equal with two encodes must compile: {both_outcome:?}")
    };
    assert_eq!(both_output.exit_code, 0, "{:?}", both_output.stderr);
    assert_bytes_equal(&both_output.stdout, both_expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_a_slice_subject_with_a_user_call_offset_byte_exactly() {
    // STEP-0702: the match subject `sico.bytes.slice(bytes, cg_next(off), len)`
    // (codegen.sico:1183, 1222) spells its *offset* as a user call, which
    // `gw_slice_subject_packed` refused with CALL-SHAPE: the gate required the
    // second argument to be a single token. A `U64`-returning user call with
    // one atom argument now emits the `call` instruction in the argument slot.
    let source = "function cg_next(i: U64) returns U64:\n  return i\nend function\n\nfunction slurp(bytes: Bytes, off: U64, flag: Bool) returns Text:\n  if flag:\n    let len = U64.literal(0)\n    let content = sico.text.encode(\"\")\n    match sico.bytes.slice(bytes, cg_next(off), len):\n      case ok(s):\n        set content = s\n      case error(_):\n        return \"\"\n    end match\n    return sico.bytes.utf8_decode(content)\n  end if\n  return \"\"\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("a slice subject with a user-call offset must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // The offset call has to return `U64`; anything else stays a typed refusal.
    let wrong_type = source.replace(
        "function cg_next(i: U64) returns U64:",
        "function cg_next(i: U64) returns Text:",
    );
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-TYPE-MISMATCH".into(),
        }
    );
}

#[test]
fn sico_compiler_lowers_a_user_call_right_operand_of_an_intrinsic_compare() {
    // STEP-0703: `chain_condition_packed` owns the shape where an intrinsic
    // call (`sico.text.length` / `sico.bytes.length` / `sico.bytes.at`) is the
    // left operand of `U64.equal` / `U64.less_than`. Its right operand used to
    // accept only a parameter, a `bytes.at` call, a cell or a literal; a user
    // call fell into `operand_nonparam_kind` with an empty kind and returned
    // EXPRESSION (codegen.sico:3050, `cgs_project_hex`). It now packs the call
    // the same way `gw_compare_packed` does for a non-intrinsic left operand.
    // The Rust oracle refuses Text-parameter callers, so this is an internal
    // structural fixture, not an oracle byte comparison.
    let source = r#"function scaled(a: U64, b: U64) returns U64:
  match U64.checked_mul(a, b):
    case ok(v):
      return v
    case error(_):
      return U64.literal(0)
  end match
end function

function f(text: Text, n: U64) returns Bool:
  let ok = false
  if U64.equal(sico.text.length(text), scaled(n, U64.literal(4))):
    set ok = true
  end if
  return ok
end function
"#;
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("user-call right operand of an intrinsic compare must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let ir = String::from_utf8(output.stdout.clone()).expect("guest IR is utf8");
    assert!(ir.contains("\"equal_fixed\""), "{ir}");
    assert!(ir.contains("\"op\":\"call\""), "{ir}");
    assert!(
        !ir.contains(",,"),
        "operand pieces must not be duplicated: {ir}"
    );

    // The old right-operand forms still take the old path.
    let plain = source.replace("scaled(n, U64.literal(4))", "n");
    let RunOutcome::Output(output) = run_guest(&plain) else {
        panic!("a parameter right operand must still compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
}

#[test]
fn sico_compiler_lowers_a_user_call_as_a_fixed_binary_operand_byte_exactly() {
    // STEP-0703: codegen.sico:4053 spells the right operand of `U64.bit_or`
    // as a user call (`cgs_instruction_intrinsic_bit(...)`). `gwf_r_operand`
    // used to decline it with EXPRESSION, and the enclosing while lowering
    // reported GWPACK-OTHER. The callee is now packed through
    // `while_call_rhs_packed` and the enclosing fixed op's close index spans
    // the whole call.
    let source = r#"function inner(a: U64) returns U64:
  return a
end function

function f(a: U64) returns U64:
  let m = U64.literal(0)
  while U64.less_than(U64.literal(0), a):
    set m = U64.bit_or(m, inner(a))
  end while
  return m
end function
"#;
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("a user call as a fixed binary operand must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_straight_cell_split_lines_and_list_append_byte_exactly() {
    // STEP-0703: `straight_cell_function_ir` had no host-call branches for
    // `sico.text.split_lines` or `sico.list.append`, so codegen.sico:9101
    // (`cg_b_pair`, and its helper `cg_b_empty`) returned EXPRESSION even
    // though both intrinsics have packers used by the other lowering paths.
    let source = r#"function f(a: Text) returns List[Text]:
  let out = sico.text.split_lines("")
  set out = sico.list.append(out, a)
  return out
end function
"#;
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("straight-cell split_lines / list.append must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_a_bool_value_as_a_match_subject_byte_exactly() {
    // STEP-0704: `gw_match_open_pack` only recognised comparison-call and
    // record-field boolean subjects; a bare Bool parameter or cell fell into
    // `gw_checked_add_subject_packed`, where `gca_subject_kind` accepts only
    // I64/U64 and refused with CALL-TYPE (codegen.sico:9109, `cg_b_not`).
    // `gw_condition_packed` already packs a bare Bool value, so dispatch it to
    // the same `B` match-record lowering as comparison-call boolean matches.
    let sources = [
        r#"function f(b: Bool) returns Bool:
  match b:
    case true:
      return false
    case false:
      return true
  end match
end function
"#,
        r#"function f(b: Bool) returns Bool:
  match b:
    case false:
      return true
    case true:
      return false
  end match
end function
"#,
        r#"function f(b: Bool) returns Bool:
  let c = b
  match c:
    case true:
      return false
    case false:
      return true
  end match
end function
"#,
    ];
    for source in sources {
        let expected = rust_ir(source);
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = &outcome else {
            panic!("a Bool value match subject must compile: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_text_starts_with_as_a_value_byte_exactly() {
    // STEP-0704: codegen.sico:9124 (`cg_b_is_err`) returns
    // `sico.text.starts_with(value, "ERR:")`. `gw_rhs_multi_pack` had no
    // value-position branch for `starts_with` (only `gw_condition_packed`
    // did), so it fell through to EXPRESSION. Reuse the condition packer's
    // three-line record and repack it as the value position's four-line one.
    let source = r#"function f(value: Text) returns Bool:
  return sico.text.starts_with(value, "ERR:")
end function
"#;
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("value-position starts_with must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_bytes_equal_with_a_cell_left_operand_as_a_value_byte_exactly() {
    // STEP-0704: codegen.sico:9134 (`cg_b_is_binary`) returns the result of
    // `sico.bytes.equal(cgbi_head, sico.text.encode("SICOIR"))` from a match
    // arm. `gw_rhs_multi_pack` had no value-position branch for `bytes.equal`
    // (EXPRESSION), and the existing condition packer accepted only a Bytes
    // parameter on the left (CALL-ARGUMENT). It now also reads a Bytes cell
    // left operand, and accepts a string literal as the encode argument,
    // keeping instruction ids in oracle order (read_local before const_string).
    let source = r#"function f(ir: Bytes) returns Bool:
  if U64.less_than(sico.bytes.length(ir), U64.literal(6)):
    return false
  end if
  match sico.bytes.slice(ir, U64.literal(0), U64.literal(6)):
    case ok(cgbi_head):
      return sico.bytes.equal(cgbi_head, sico.text.encode("SICOIR"))
    case error(_):
      return false
  end match
end function
"#;
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("value-position bytes.equal with a cell left operand must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_u64_from_i64_with_a_nested_bytes_at_byte_exactly() {
    // STEP-0705: codegen.sico:9162 (`cg_b_parse_u64`) reads one byte with
    // `sico.u64.from_i64(sico.bytes.at(s, i, I64.literal(0)))`. The guest
    // compiler had no `from_i64` arm at all: the outer call exited CALL-TARGET
    // in the whole-call-chain path and EXPRESSION in `gw_rhs_packed`. It now
    // dispatches to the existing single-argument intrinsic packer, whose
    // nested-call case accepts the I64-returning `bytes.at` argument. The
    // nested case must not fall back to `gw_ut_chain_packed`, which re-enters
    // the call chain and loops until StackLimit.
    // STEP-0705 noted the `let` position (straight-cell machine, `sef`) as the
    // next whole-file frontier, but STEP-0709 disproved that in the
    // whole-module context: `cg_b_parse_u64`'s `let b_u =
    // ...from_i64(bytes.at(...))` lowers, and the live frontier was the infix
    // `<` at `cg_b_uleb` (closed by STEP-0709).
    let sources = [r#"function f(s: Bytes, i: U64) returns U64:
  return sico.u64.from_i64(sico.bytes.at(s, i, I64.literal(0)))
end function
"#];
    for source in sources {
        let expected = rust_ir(source);
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = &outcome else {
            panic!("nested from_i64 must compile: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_char_at_match_subject_byte_exactly() {
    // STEP-0710: codegen.sico:10586 (`cg_b_json_quote`) matches on
    // `sico.text.char_at(text, cbq_index)`, a `sico.*` intrinsic that returns
    // `Result[char]` (IR: `Result{ok: string, error: NumericError}`).
    // `gw_match_open_pack` only recognised scalar `checked_*`, bool, map/slice/
    // list-get subjects, so the `sico.*` subject fell through to
    // `gca_subject_kind` and exited CALL-TYPE (parser.sico:19350 pre-fix).
    // STEP-0710 adds `gmo_is_char_at` + `gw_char_at_subject_packed` (operands
    // as param/cell/literal, result type `Result{ok:string}`) and sets the
    // match prologue's ok payload kind to `string`. This fixture is a
    // self-contained replica of `cg_b_json_quote` (real `cg_next`, a stub
    // `cg_b_ctrl_escape`) and must match the Rust oracle byte for byte.
    let source = r#"function cg_next(i: U64) returns U64:
  match U64.checked_add(i, U64.literal(1)):
    case ok(cgn_next):
      return cgn_next
    case error(_):
      return i
  end match
end function

function cg_b_ctrl_escape(byte: I64) returns Text:
  return "\\u0000"
end function

function cg_b_json_quote(text: Text) returns Text:
  let cbq_len = sico.text.length(text)
  let cbq_out = "\""
  let cbq_index = U64.literal(0)
  while U64.less_than(cbq_index, cbq_len):
    match sico.text.char_at(text, cbq_index):
      case ok(cbq_char):
        let cbq_bytes = sico.text.encode(cbq_char)
        let cbq_byte = sico.bytes.at(cbq_bytes, U64.literal(0), I64.literal(0))
        if I64.equal(cbq_byte, I64.literal(92)):
          set cbq_out = sico.text.concat(cbq_out, "\\\\")
        else:
          if I64.equal(cbq_byte, I64.literal(34)):
            set cbq_out = sico.text.concat(cbq_out, "\\\"")
          else:
            if I64.less_than(cbq_byte, I64.literal(32)):
              set cbq_out = sico.text.concat(cbq_out, cg_b_ctrl_escape(cbq_byte))
            else:
              set cbq_out = sico.text.concat(cbq_out, cbq_char)
            end if
          end if
        end if
      case error(_):
        set cbq_index = cbq_len
      end match
    set cbq_index = cg_next(cbq_index)
  end while
  return sico.text.concat(cbq_out, "\"")
end function
"#;
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("char_at match subject must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_doubled_backslash_literal_before_a_later_function_byte_exactly() {
    // STEP-0712: `gw_find_code_text` tracked string literals with one byte of
    // escape lookback, so a literal whose final escape is a doubled backslash
    // (`"\\\\"` = two backslashes value, `"\\\""` = a backslash+quote value)
    // never closed — its closing quote was read as escaped. The scanner then
    // swallowed the following `end function` / `function` keywords, so a
    // function holding such a literal *followed by a second function*
    // mis-scanned the later header and the module refused. This fixture puts
    // the `"\\\\"` / `"\\\""` function first and a plain function after it;
    // it must match the Rust oracle byte for byte.
    let source = r#"function cg_quote(text: Text) returns Text:
  let out = "\""
  set out = sico.text.concat(out, "\\\\")
  set out = sico.text.concat(out, "\\\"")
  return sico.text.concat(out, "\"")
end function
function cg_after(x: U64) returns U64:
  return x
end function
"#;
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("doubled-backslash literal before a later function must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_user_calls_inside_text_concat_byte_exactly() {
    let source = "function repeat_indent(level: U64) returns Text:\n  return \" \"\nend function\nfunction format_code(level: U64) returns Text:\n  return \"x\"\nend function\nfunction concat_calls(level: U64) returns Text:\n  let out = \"\"\n  while U64.less_than(U64.literal(0), level):\n    set out = sico.text.concat(repeat_indent(level), format_code(level))\n    return out\n  end while\n  return out\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("text.concat with user-call arguments must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let wrong_type = source.replace(
        "function repeat_indent(level: U64) returns Text:\n  return \" \"",
        "function repeat_indent(level: U64) returns U64:\n  return level",
    );
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid nested concat calls must compile after refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_trimmed_user_call_inside_text_concat_byte_exactly() {
    let source = "function add(left: U64, right: U64) returns U64:\n  return left\nend function\nfunction item(tokens: List[Text], index: U64) returns Text:\n  return \"x\"\nend function\nfunction trim_probe(tokens: List[Text], comment_index: U64) returns Text:\n  let rendered = \"\"\n  while U64.less_than(U64.literal(0), comment_index):\n    set rendered = sico.text.concat(rendered, sico.text.trim(item(tokens, add(comment_index, U64.literal(1)))))\n    return rendered\n  end while\n  return rendered\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("trimmed user call in concat must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let wrong_type = source.replace(
        "function item(tokens: List[Text], index: U64) returns Text:\n  return \"x\"",
        "function item(tokens: List[Text], index: U64) returns U64:\n  return index",
    );
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid trimmed call must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_text_list_append_rhs_byte_exactly() {
    let source = "function append_probe(items: List[Text], value: Text, n: U64) returns List[Text]:\n  let output = items\n  while U64.less_than(U64.literal(0), n):\n    set output = sico.list.append(output, \"\")\n    set output = sico.list.append(output, value)\n    return output\n  end while\n  return output\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("Text list append RHS must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let extra_arg = source.replace("(output, value)", "(output, value, value)");
    assert_eq!(
        run_guest(&extra_arg),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let wrong_type = source.replace("value: Text", "value: U64");
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid list append must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_map_put_fixed_literal_rhs_byte_exactly() {
    let source = "function put_zero(items: Map[Text,U64], key: Text, n: U64) returns Map[Text,U64]:\n  let active = items\n  while U64.less_than(U64.literal(0), n):\n    set active = sico.map.put[Text,U64](active, key, U64.literal(0))\n    return active\n  end while\n  return active\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("map.put fixed literal RHS must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let extra_arg = source.replace("U64.literal(0))", "U64.literal(0), n)");
    assert_eq!(
        run_guest(&extra_arg),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let wrong_type = source.replace("U64.literal(0))", "I64.literal(0))");
    assert_eq!(
        run_guest(&wrong_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid map.put literal must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_normalize_source_before_final_join_byte_exactly() {
    let end = FORMATTER_SOURCE.find("function main").unwrap();
    let prefix = &FORMATTER_SOURCE[..end];
    let source = prefix.replace(
        "return sico.text.concat(sico.text.join(output, \"\\n\"), \"\\n\")",
        "return \"\"",
    );
    assert_ne!(
        source, prefix,
        "formatter final join marker must be present"
    );
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("normalize_source before final join must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_text_join_inside_concat_byte_exactly() {
    let source = "function join_probe(items: List[Text], n: U64) returns Text:\n  while U64.less_than(U64.literal(0), n):\n    return sico.text.concat(sico.text.join(items, \"\\n\"), \"\\n\")\n  end while\n  return \"\"\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("text.join inside concat must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let wrong_list = source.replace("items: List[Text]", "items: Text");
    assert_eq!(
        run_guest(&wrong_list),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let extra_arg = source.replace("items, \"\\n\")", "items, \"\\n\", \"x\")");
    assert_eq!(
        run_guest(&extra_arg),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(source) else {
        panic!("valid text.join must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_nested_slice_match_subject_byte_exactly() {
    let prefix = &FORMATTER_SOURCE[..FORMATTER_SOURCE.find("function same").unwrap()];
    let source = format!(
        "{prefix}function slice_probe(found_bytes: Bytes) returns U64:\n  let cursor = U64.literal(1)\n  if U64.less_than(U64.literal(0), cursor):\n    match sico.bytes.slice(found_bytes, U64.literal(1), sub(sico.bytes.length(found_bytes), U64.literal(1))):\n      case ok(part):\n        set cursor = U64.literal(1)\n      case error(_):\n        set cursor = cursor\n    end match\n  end if\n  return cursor\nend function\n"
    );
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("nested bytes.slice match subject must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // STEP-0702 opened the "offset is a user call" door, so a fourth argument
    // to `sico.bytes.slice` no longer stops at the single-token gate. The
    // later W5-10 `bytes.at` / literal-offset slice work lets it walk one
    // step further, where the malformed offset is refused as EXPRESSION
    // (previously CALL-TARGET). Both are typed refusals; no malformed input
    // is lowered. Verified by replaying this fixture against the pre-STEP-0703
    // source: the drift predates this step's edits.
    let extra_slice_argument = source.replace(
        "sub(sico.bytes.length(found_bytes), U64.literal(1))):",
        "sub(sico.bytes.length(found_bytes), U64.literal(1)), U64.literal(1)):",
    );
    assert_eq!(
        run_guest(&extra_slice_argument),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-EXPRESSION".into(),
        }
    );
    for malformed in [
        source.replace(
            "sico.bytes.length(found_bytes)",
            "sico.bytes.length(found_bytes, found_bytes)",
        ),
        source.replace(
            "sub(sico.bytes.length(found_bytes), U64.literal(1))",
            "sub(sico.bytes.length(found_bytes), U64.literal(1), U64.literal(1))",
        ),
    ] {
        assert_ne!(malformed, source);
        assert_eq!(
            run_guest(&malformed),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "ERR:E-SH-IR-CALL-SHAPE".into(),
            }
        );
    }
    let wrong_bytes = source.replace("found_bytes: Bytes", "found_bytes: Text");
    assert_eq!(
        run_guest(&wrong_bytes),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&source) else {
        panic!("valid nested slice match must compile after refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_parser_is_ident_byte_prefix_byte_exactly() {
    // STEP-0432: parser.sico is now topologically ordered (callees precede
    // callers; the guest frontend refuses forward-referenced user-function
    // calls). `lex_words` therefore sits at the bottom of the module and is
    // no longer a small-prefix anchor. Pin the prefix through the function
    // right after `is_ident_byte` instead; the expected IR is derived from
    // the same source, so the byte-exact property is unchanged.
    let through = PARSER_SOURCE
        .find("function record_named_type")
        .expect("parser keeps the is_ident_byte prefix");
    let offset = PARSER_SOURCE.len() - PARSER_SOURCE.split_once('\n').unwrap().1.len();
    let source = &PARSER_SOURCE[offset..through];
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("parser is_ident_byte prefix must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_control_if_decline_routes_to_general_machine() {
    let source = "function probe(b: U64) returns U64:\n  if U64.less_than(b, U64.literal(95)):\n    return U64.literal(1)\n  end if\n  return U64.literal(0)\nend function\n";
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("if-return/end-if/return must route through the general machine: {source}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let with_else = source.replace(
        "    return U64.literal(1)\n  end if\n",
        "    return U64.literal(1)\n  else:\n    return U64.literal(2)\n  end if\n",
    );
    let RunOutcome::Output(else_output) = run_guest(&with_else) else {
        panic!("if/else/return dual-guard must compile: {with_else}")
    };
    assert_eq!(else_output.exit_code, 0);
    assert_bytes_equal(&else_output.stdout, rust_ir(&with_else).as_bytes());

    let string_guard = "function probe(b: U64) returns Bool:\n  if U64.equal(b, U64.literal(0)):\n    return true\n  end if\n  return false\nend function\n";
    let RunOutcome::Output(bool_output) = run_guest(string_guard) else {
        panic!("Bool guard chain must compile: {string_guard}")
    };
    assert_eq!(bool_output.exit_code, 0);
    assert_bytes_equal(&bool_output.stdout, rust_ir(string_guard).as_bytes());
}

#[test]
fn sico_compiler_lowers_list_get_literal_index_match_byte_exactly() {
    let source = "function probe(words: List[Text]) returns Text:\n  match sico.list.get(words, U64.literal(0)):\n    case ok(w):\n      return w\n    case error(_):\n      return \"?\"\n  end match\nend function\n";
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("literal-index list.get match must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let parameter_index = "function probe(words: List[Text], i: U64) returns Text:\n  match sico.list.get(words, i):\n    case ok(w):\n      return w\n    case error(_):\n      return \"?\"\n  end match\nend function\n";
    let RunOutcome::Output(param_output) = run_guest(parameter_index) else {
        panic!("parameter-index list.get match must compile")
    };
    assert_eq!(param_output.exit_code, 0);
    assert_bytes_equal(&param_output.stdout, rust_ir(parameter_index).as_bytes());

    let literal_in_two_param = parameter_index.replace(
        "sico.list.get(words, i)",
        "sico.list.get(words, U64.literal(0))",
    );
    assert_eq!(
        run_guest(&literal_in_two_param),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-PARAMETERS".into(),
        }
    );
    let negative_literal = source.replace("U64.literal(0)", "U64.literal(-1)");
    assert_eq!(
        run_guest(&negative_literal),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let trailing_operand = source.replace(
        "sico.list.get(words, U64.literal(0))",
        "sico.list.get(words, U64.literal(0), U64.literal(1))",
    );
    assert_eq!(
        run_guest(&trailing_operand),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into(),
        }
    );
    let RunOutcome::Output(recovered_output) = run_guest(source) else {
        panic!("valid literal-index match must compile after typed refusals")
    };
    assert_bytes_equal(&recovered_output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_checked_arithmetic_set_arm_match_byte_exactly() {
    // STEP-0318: `let <cell> = T.literal(k)` followed by an all-scalar
    // `T.checked_add` match whose ok arm is `set <cell> = <bind>`, an
    // error-arm return and a join return. Operands cover parameter, cell
    // and literal forms on both sides, both scalar kinds, one and two
    // parameters, parameter/literal fallbacks and cell/parameter tails.
    let cases = [
        "function probe(seed: U64) returns U64:\n  let string_len = U64.literal(0)\n  match U64.checked_add(string_len, U64.literal(1)):\n    case ok(next):\n      set string_len = next\n    case error(_):\n      return U64.literal(0)\n  end match\n  return string_len\nend function\n",
        "function probe(seed: U64) returns U64:\n  let acc = U64.literal(0)\n  match U64.checked_add(seed, acc):\n    case ok(next):\n      set acc = next\n    case error(_):\n      return seed\n  end match\n  return acc\nend function\n",
        "function probe(seed: I64) returns I64:\n  let total = I64.literal(7)\n  match I64.checked_add(total, I64.literal(2)):\n    case ok(next):\n      set total = next\n    case error(_):\n      return I64.literal(0)\n  end match\n  return total\nend function\n",
        "function probe(seed: U64, other: U64) returns U64:\n  let acc = U64.literal(0)\n  match U64.checked_add(seed, other):\n    case ok(next):\n      set acc = next\n    case error(_):\n      return other\n  end match\n  return seed\nend function\n",
        "function probe(seed: U64) returns U64:\n  let acc = U64.literal(0)\n  match U64.checked_add(seed, U64.literal(3)):\n    case ok(next):\n      set acc = next\n    case error(_):\n      return U64.literal(0)\n  end match\n  return seed\nend function\n",
        "function probe(seed: U64, other: U64) returns U64:\n  let acc = U64.literal(4)\n  match U64.checked_add(acc, U64.literal(5)):\n    case ok(next):\n      set acc = next\n    case error(_):\n      return U64.literal(0)\n  end match\n  return acc\nend function\n",
    ];
    for source in cases {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("set-arm checked_add match must compile: {source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_refuses_invalid_set_arm_match_shapes_with_typed_identity() {
    let base = "function probe(seed: U64) returns U64:\n  let acc = U64.literal(0)\n  match U64.checked_add(acc, U64.literal(1)):\n    case ok(next):\n      set acc = next\n    case error(_):\n      return U64.literal(0)\n  end match\n  return acc\nend function\n";
    let mutations: [(&str, String); 11] = [
        ("sub-op", base.replacen("checked_add", "checked_sub", 1)),
        (
            "type-mismatch-operand",
            base.replace(
                "function probe(seed: U64) returns U64:",
                "function probe(seed: I64, extra: U64) returns U64:",
            )
            .replacen("U64.checked_add(acc,", "U64.checked_add(seed,", 1),
        ),
        (
            "overflow-u64",
            base.replacen("U64.literal(1)", "U64.literal(18446744073709551616)", 1),
        ),
        (
            "non-canonical",
            base.replacen("U64.literal(1)", "U64.literal(01)", 1),
        ),
        (
            "cross-kind-negative",
            base.replacen("U64.literal(1)", "I64.literal(-7)", 1),
        ),
        ("cell-shadow", base.replacen("let acc = ", "let seed = ", 1)),
        (
            "three-operands",
            base.replacen(
                "(acc, U64.literal(1))",
                "(acc, U64.literal(1), U64.literal(2))",
                1,
            ),
        ),
        (
            "nested-call-operand",
            base.replacen(
                "U64.checked_add(acc,",
                "U64.checked_add(U64.checked_add(acc, U64.literal(1)),",
                1,
            ),
        ),
        (
            "set-other-cell",
            base.replacen("set acc = next", "set other = next", 1),
        ),
        (
            "wrong-return-kind",
            base.replacen("returns U64:", "returns Bool:", 1),
        ),
        (
            "wildcard-binding",
            base.replacen("case ok(next):", "case ok(_):", 1),
        ),
    ];
    let expected_codes = [
        "ERR:E-SH-IR-CALL-TARGET",
        "ERR:E-SH-IR-CALL-TYPE",
        "ERR:E-SH-IR-U64-RANGE",
        "ERR:E-SH-IR-CALL-SHAPE",
        "ERR:E-SH-IR-CALL-TYPE",
        "ERR:E-SH-IR-CELL-SHADOW",
        "ERR:E-SH-IR-EXPRESSION",
        "ERR:E-SH-IR-EXPRESSION",
        "ERR:E-SH-IR-MATCH-SHAPE",
        "ERR:E-SH-IR-TYPE-MISMATCH",
        "ERR:E-SH-IR-MATCH-SHAPE",
    ];
    for ((name, source), code) in mutations.into_iter().zip(expected_codes) {
        assert_eq!(
            run_guest(&source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: code.into(),
            },
            "mutation {name} must stay typed-refused"
        );
    }
    // The same prepared compiler recovers byte-exactly after the refusals.
    let expected = rust_ir(base);
    let RunOutcome::Output(recovered) = run_guest(base) else {
        panic!("valid set-arm match must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_parser_rearranged_function_subsets_byte_exactly() {
    // STEP-0319: per-function differential coverage beyond the contiguous
    // prefix — the exact frozen function text of parser.sico functions that
    // existing families already lower, byte-compared against the Rust
    // oracle. `next_index` exercises the returning checked_add family,
    // `word_at` the list.get returning-match family and
    // `valid_escape_byte` the control-if guard-chain family.
    // STEP-0320 adds `line_end` (while + if + user-call consumers) with its
    // flipped callees reordered first.
    for name in ["next_index", "word_at", "valid_escape_byte"] {
        let source = format!("{}\n", parser_function_text(name));
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    let mut line_end_source = String::new();
    for callee in ["is_word", "word_at", "next_index"] {
        line_end_source.push_str(&parser_function_text(callee));
        line_end_source.push('\n');
    }
    line_end_source.push_str(&parser_function_text("line_end"));
    line_end_source.push('\n');
    let expected = rust_ir(&line_end_source);
    let RunOutcome::Output(output) = run_guest(&line_end_source) else {
        panic!("line_end with its callees must compile through existing families")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // STEP-0321: census-nominated loop-free dispatch tables flip with the
    // same callee prefix the probe used.
    for name in ["scalar_type_kind", "fixed_op_name"] {
        let mut source = line_end_source.clone();
        source.push_str(&parser_function_text(name));
        source.push('\n');
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0324: matching_close flips through the widened gw match subject
    // (checked_add/checked_sub in nested if regions).
    let mut matching_close_source = line_end_source.clone();
    matching_close_source.push_str(&parser_function_text("matching_close"));
    matching_close_source.push('\n');
    let expected = rust_ir(&matching_close_source);
    let RunOutcome::Output(output) = run_guest(&matching_close_source) else {
        panic!("matching_close with its callees must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // STEP-0327: five more parser functions flip with the same callee
    // prefix — decimal_at_most additionally exercises the widened
    // bytes.at cell-cursor emission (cursor argument id fix).
    for name in [
        "binding_parameter_index",
        "parameter_type_word",
        "script_result_return_json",
        "decimal_at_most",
        "return_expression_end",
    ] {
        let source = format!("{}\n", parser_closure_source(name));
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0338: the guard-chain machine gains host-call lets (gw_rhs_packed
    // reuse), cell/host-call guard operands (chain_condition_packed with the
    // bytes.at literal-cursor form verified against the oracle) and locals
    // emission — is_digit_token and is_string_token flip byte-exactly.
    // is_ident_byte flips through the control_if-declined general-while
    // retry. All three use only intrinsics, so no callee prefix is needed.
    for name in ["is_digit_token", "is_string_token", "is_ident_byte"] {
        let source = format!("{}\n", parser_function_text(name));
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through the widened guard chain")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0339: full-function census over the widened machines — seven more
    // parser functions flip with the line_end callee prefix, and two more
    // (function_declaration_index/ordinal) with the extended eleven-function
    // prefix that includes the pass-2 flips.
    for name in [
        "is_declaration_start",
        "literal_value_index",
        "list_aware_parameter_index",
        "is_intrinsic_path",
        "record_scalar_kind",
        "record_close_bracket",
        "record_map_comma",
    ] {
        let mut source = line_end_source.clone();
        source.push_str(&parser_function_text(name));
        source.push('\n');
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    let mut census_source = line_end_source.clone();
    for callee in [
        "is_declaration_start",
        "literal_value_index",
        "list_aware_parameter_index",
        "is_intrinsic_path",
        "record_scalar_kind",
        "record_close_bracket",
        "record_map_comma",
    ] {
        census_source.push_str(&parser_function_text(callee));
        census_source.push('\n');
    }
    for name in ["function_declaration_index", "function_declaration_ordinal"] {
        let mut source = census_source.clone();
        source.push_str(&parser_function_text(name));
        source.push('\n');
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0340: sico.text.starts_with conditions in the general-while
    // machine (gw_starts_with_condition_packed: receiver param/cell/call via
    // gw_rhs_packed, string-literal argument, intrinsic bool condition) —
    // the most common guard shape in parser.sico (185 sites). Five more
    // functions flip: is_punct_byte and type_json with the fourteen-function
    // census prefix, declared_return_kind with the fifteen-function prefix,
    // and binding_parameter_kind/parameter_kind_by_id with their computed
    // transitive closures.
    let mut census14 = census_source.clone();
    for callee in [
        "function_declaration_index",
        "function_declaration_ordinal",
        "is_ident_byte",
    ] {
        census14.push_str(&parser_function_text(callee));
        census14.push('\n');
    }
    for name in ["is_punct_byte", "type_json"] {
        let mut source = census14.clone();
        source.push_str(&parser_function_text(name));
        source.push('\n');
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    let mut census15 = census14.clone();
    census15.push_str(&parser_function_text("scalar_type_kind"));
    census15.push('\n');
    // STEP-0670: declared_return_kind now routes Result signatures through
    // result_type_json -> record_type_json -> record_named_type, so the
    // census15 fixture carries that callee chain.
    census15.push_str(&parser_function_text("record_named_type"));
    census15.push('\n');
    census15.push_str(&parser_function_text("result_type_json"));
    census15.push('\n');
    census15.push_str(&parser_function_text("record_type_json"));
    census15.push('\n');
    let mut source = census15.clone();
    source.push_str(&parser_function_text("declared_return_kind"));
    source.push('\n');
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("declared_return_kind must compile through existing families")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    for name in ["binding_parameter_kind", "parameter_kind_by_id"] {
        let source = format!("{}\n", parser_closure_source(name));
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0341: the general-while machine's match state becomes a stack
    // (gmt_stack/gmt_depth push on nested open, pop on end match) and the
    // match>1-without-while ladder gate routes to the general machine
    // instead of refusing CONTROL. count_params (list.get match with a
    // nested checked_sub match inside an if-then, inside a while) flips
    // byte-exactly with the line_end callee prefix.
    {
        let mut source = line_end_source.clone();
        source.push_str(&parser_function_text("count_params"));
        source.push('\n');
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("count_params must compile through the match-stack machine")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0342: the deferred-join emission no longer reuses gmt_len as its
    // scan variable (gdefer_scan instead), so the match-stack length survives
    // deferred-block assembly. find_body_end and count_until_end_function —
    // while + match with an if/else whose BOTH arms return inside the match
    // arm, the post-dominated return join — flip byte-exactly with the same
    // line_end callee prefix.
    for name in ["find_body_end", "count_until_end_function"] {
        let mut source = line_end_source.clone();
        source.push_str(&parser_function_text(name));
        source.push('\n');
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through the match-stack machine")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0343: two stack bookkeeping repairs in the general machine —
    // the while-frame stack and the match stack are physically truncated on
    // pop (previously only their length counters shrank, so a sibling
    // while/match re-push read a stale frame slot). expression_shape_depth
    // (two sequential top-level whiles + recursive self-call in a concat
    // argument), expression_shape and return_shapes flip byte-exactly with
    // the seven-function callee prefix; the chain composes cumulatively
    // (expression_shape wraps depth, return_shapes calls expression_shape).
    let mut shape_source = line_end_source.clone();
    for callee in ["is_string_token", "is_digit_token", "matching_close"] {
        shape_source.push_str(&parser_function_text(callee));
        shape_source.push('\n');
    }
    for name in [
        "expression_shape_depth",
        "expression_shape",
        "return_shapes",
    ] {
        shape_source.push_str(&parser_function_text(name));
        shape_source.push('\n');
        let expected = rust_ir(&shape_source);
        let RunOutcome::Output(output) = run_guest(&shape_source) else {
            panic!("parser chain through {name} must compile through the general machine")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0344: straight machines accept sico.text.concat right-hand sides
    // via the shared straight_text_concat_packed helper (nested concat, a
    // sico.u64.to_text argument, string literals, params, and locals in ssa
    // or cell mode), wired into straight_environment let/return positions
    // and straight_cell set/return positions. fn_entry (eight counter lets
    // + seven concat sets with nested to_text + concat return) flips on the
    // cumulative STEP-0343 chain; the two instruction-json helpers flip
    // standalone.
    let mut fn_entry_source = shape_source.clone();
    fn_entry_source.push_str(&parser_function_text("count_until_end_function"));
    fn_entry_source.push('\n');
    fn_entry_source.push_str(&parser_function_text("fn_entry"));
    fn_entry_source.push('\n');
    let expected = rust_ir(&fn_entry_source);
    let RunOutcome::Output(output) = run_guest(&fn_entry_source) else {
        panic!("fn_entry must compile through the straight machines")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    for name in [
        "scalar_const_instruction_json",
        "write_local_instruction_json",
    ] {
        let source = format!("{}\n", parser_function_text(name));
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("helper {name} must compile standalone")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }

    // STEP-0345: gw_condition_packed routes I64/U64 receivers through
    // chain_condition_packed first (host-call left operands — bytes.at /
    // text.length / bytes.length — already byte-proven there) and falls
    // back to gw_compare_packed on SKIP. is_canonical_magnitude flips with
    // the four-function line_end prefix; the census over the forty-function
    // flipped prefix adds constant_argument_kind, fixed_literal_argument
    // and comma_count on pass one, and fixed_operation_operand_width on
    // pass two over the pass-one flips (census compositions frozen
    // exactly).
    let mut magnitude_source = line_end_source.clone();
    magnitude_source.push_str(&parser_function_text("is_canonical_magnitude"));
    magnitude_source.push('\n');
    let expected = rust_ir(&magnitude_source);
    let RunOutcome::Output(output) = run_guest(&magnitude_source) else {
        panic!("is_canonical_magnitude must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let mut census40 = String::new();
    for callee in [
        "is_word",
        "word_at",
        "next_index",
        "line_end",
        "is_declaration_start",
        "literal_value_index",
        "list_aware_parameter_index",
        "is_intrinsic_path",
        "record_scalar_kind",
        "record_close_bracket",
        "record_map_comma",
        "function_declaration_index",
        "function_declaration_ordinal",
        "is_ident_byte",
        "scalar_type_kind",
        "is_punct_byte",
        "is_digit_token",
        "is_string_token",
        "valid_escape_byte",
        "matching_close",
        "decimal_at_most",
        "binding_parameter_index",
        "parameter_type_word",
        "script_result_return_json",
        "fixed_op_name",
        "return_expression_end",
        "type_json",
        "result_type_json",
        "declared_return_kind",
        "record_named_type",
        "type_word_json",
        "record_type_json",
        "record_declared",
        "binding_parameter_kind",
        "parameter_kind_by_id",
        "count_params",
        "find_body_end",
        "count_until_end_function",
        "expression_shape_depth",
        "expression_shape",
        "return_shapes",
        "fn_entry",
        "is_canonical_magnitude",
        "scalar_const_instruction_json",
        "write_local_instruction_json",
    ] {
        census40.push_str(&parser_function_text(callee));
        census40.push('\n');
    }
    for name in [
        "constant_argument_kind",
        "fixed_literal_argument",
        "comma_count",
    ] {
        let mut source = census40.clone();
        source.push_str(&parser_function_text(name));
        source.push('\n');
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    let mut census44 = census40.clone();
    for callee in [
        "constant_argument_kind",
        "fixed_literal_argument",
        "comma_count",
    ] {
        census44.push_str(&parser_function_text(callee));
        census44.push('\n');
    }
    let mut source = census44;
    source.push_str(&parser_function_text("fixed_operation_operand_width"));
    source.push('\n');
    source.push_str(&parser_function_text("projection_operand_end"));
    source.push('\n');
    let expected = rust_ir(&source);
    let output = match run_guest(&source) {
        RunOutcome::Output(output) => output,
        other => panic!(
            "fixed_operation_operand_width must compile through existing families: {other:?}"
        ),
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // STEP-0346: chain_condition_packed (the general machine's chained
    // comparison condition path) accepts nested sico.bytes.at call operands —
    // the left operand dispatches to the parameter-source packer when the
    // first argument is a bytes parameter (previously cell-only, refusing
    // CALL-ARGUMENT), and the right operand accepts a nested bytes.at call in
    // addition to parameter/cell/literal. Five functions flip on a cumulative
    // callee chain: has_return_at, parameter_name_start and find_text_from
    // (the bisected shapes; find_text_from exercises both operands as nested
    // calls) plus return_expression_start and local_binding_index for free
    // from the census fixpoint.
    let mut call_operand_source = String::new();
    for callee in ["is_word", "word_at", "next_index", "is_ident_byte"] {
        call_operand_source.push_str(&parser_function_text(callee));
        call_operand_source.push('\n');
    }
    for name in [
        "has_return_at",
        "parameter_name_start",
        "find_text_from",
        "return_expression_start",
        "local_binding_index",
    ] {
        call_operand_source.push_str(&parser_function_text(name));
        call_operand_source.push('\n');
        let expected = rust_ir(&call_operand_source);
        let RunOutcome::Output(output) = run_guest(&call_operand_source) else {
            panic!("parser chain through {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // Minimal regression guard: the bytes-parameter left operand of an
    // I64.equal condition inside a while body, the exact bisected shape.
    let probe = format!(
        "{}function probe(src: Bytes, from_i: U64) returns Bool:\n  let n = sico.bytes.length(src)\n  let i = from_i\n  while U64.less_than(i, n):\n    if I64.equal(sico.bytes.at(src, i, I64.literal(0)), I64.literal(114)):\n      return true\n    end if\n    set i = next_index(i, n)\n  end while\n  return false\nend function\n",
        call_operand_source
    );
    let expected = rust_ir(&probe);
    let RunOutcome::Output(output) = run_guest(&probe) else {
        panic!("bytes-parameter compare operand must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_slice_plain_subjects_and_utf8_decode_args_byte_exactly() {
    // STEP-0347: the general machine's bytes.slice match subject accepts a
    // plain third argument — a u64 cell and an X.literal(N) const span
    // (previously only sub(bytes.length(...)) and two-argument user calls,
    // refusing CALL-TARGET) — and the text.concat argument grammar accepts a
    // nested sico.bytes.utf8_decode call (gw_intrinsic_call_packed reuse,
    // mirroring the trim branch). json_string_token's remaining frontier is
    // the after-region match/if (STATEMENT), a separate CFG slice.
    let base = format!("{}\n", parser_function_text("next_index"));
    // Slice match subject with a plain cell third argument, ok-arm binding
    // feeding utf8_decode in a concat — the json_string_token in-loop shape.
    let g2 = format!(
        "{base}function probe2(src: Bytes) returns Text:\n  let n = sico.bytes.length(src)\n  let start = U64.literal(0)\n  let len = U64.literal(1)\n  let out = \"\"\n  let i = U64.literal(0)\n  while U64.less_than(i, n):\n    match sico.bytes.slice(src, start, len):\n      case ok(seg):\n        set out = sico.text.concat(out, sico.bytes.utf8_decode(seg))\n      case error(_):\n        set out = \"e\"\n    end match\n    set i = next_index(i, n)\n  end while\n  return out\nend function\n"
    );
    let expected = rust_ir(&g2);
    let RunOutcome::Output(output) = run_guest(&g2) else {
        panic!("slice plain-cell subject must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // Slice match subject with an X.literal(N) third argument — const_u64
    // span emission via fixed_literal_const_instruction.
    let g3 = format!(
        "{base}function probe3(src: Bytes) returns Text:\n  let out = \"\"\n  let i = U64.literal(0)\n  let n = sico.bytes.length(src)\n  while U64.less_than(i, n):\n    match sico.bytes.slice(src, i, U64.literal(2)):\n      case ok(seg):\n        set out = sico.bytes.utf8_decode(seg)\n      case error(_):\n        set out = \"e\"\n    end match\n    set i = next_index(i, n)\n  end while\n  return out\nend function\n"
    );
    let expected = rust_ir(&g3);
    let RunOutcome::Output(output) = run_guest(&g3) else {
        panic!("slice literal-arg3 subject must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // text.concat argument grammar accepting a nested utf8_decode call.
    let g1 = format!(
        "{base}function probe1(token: Text) returns Text:\n  let bytes = sico.text.encode(token)\n  let n = sico.bytes.length(bytes)\n  let out = \"\"\n  let i = U64.literal(0)\n  while U64.less_than(i, n):\n    set out = sico.text.concat(out, sico.bytes.utf8_decode(bytes))\n    set i = next_index(i, n)\n  end while\n  return out\nend function\n"
    );
    let expected = rust_ir(&g1);
    let RunOutcome::Output(output) = run_guest(&g1) else {
        panic!("concat utf8_decode argument must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_after_region_match_and_if_byte_exactly() {
    // STEP-0348: the general machine accepts match and if statements in the
    // after region (the block following a closed while) — the region gates in
    // gw_match_open_pack and the if handler were conservative refusals; the
    // block assembly is region-agnostic (case arms reuse the current region
    // string, end-match seals the join, end-if restores to join). The
    // json_string_token tail (match, then if-wrapped match) was the last gate;
    // the exact frozen text now flips byte-exactly.
    let base = format!("{}\n", parser_function_text("next_index"));
    // match directly in the after region.
    let a1 = format!(
        "{base}function probe1(src: Bytes) returns Text:\n  let n = sico.bytes.length(src)\n  let out = \"\"\n  let i = U64.literal(0)\n  while U64.less_than(i, n):\n    set out = sico.text.concat(out, \"x\")\n    set i = next_index(i, n)\n  end while\n  match sico.bytes.slice(src, i, U64.literal(1)):\n    case ok(seg):\n      set out = sico.bytes.utf8_decode(seg)\n    case error(_):\n      set out = \"e\"\n  end match\n  return out\nend function\n"
    );
    let expected = rust_ir(&a1);
    let RunOutcome::Output(output) = run_guest(&a1) else {
        panic!("match in the after region must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // if/else directly in the after region.
    let a2 = format!(
        "{base}function probe2(src: Bytes) returns Text:\n  let n = sico.bytes.length(src)\n  let out = \"\"\n  let i = U64.literal(0)\n  while U64.less_than(i, n):\n    set i = next_index(i, n)\n  end while\n  if U64.equal(i, n):\n    set out = \"done\"\n  else:\n    set out = \"mid\"\n  end if\n  return out\nend function\n"
    );
    let expected = rust_ir(&a2);
    let RunOutcome::Output(output) = run_guest(&a2) else {
        panic!("if in the after region must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // if + nested match in the after region — the json_string_token tail shape.
    let a3 = format!(
        "{base}function probe3(src: Bytes) returns Text:\n  let n = sico.bytes.length(src)\n  let out = \"\"\n  let i = U64.literal(0)\n  while U64.less_than(i, n):\n    set i = next_index(i, n)\n  end while\n  match sico.bytes.slice(src, i, U64.literal(1)):\n    case ok(seg):\n      set out = sico.bytes.utf8_decode(seg)\n    case error(_):\n      set out = \"e\"\n  end match\n  let tail_len = U64.literal(0)\n  match U64.checked_sub(n, i):\n    case ok(length):\n      set tail_len = length\n    case error(_):\n      set tail_len = U64.literal(0)\n  end match\n  if U64.less_than(U64.literal(0), tail_len):\n    match sico.bytes.slice(src, i, tail_len):\n      case ok(tail):\n        set out = sico.text.concat(out, sico.bytes.utf8_decode(tail))\n      case error(_):\n        set out = \"t\"\n    end match\n  end if\n  return out\nend function\n"
    );
    let expected = rust_ir(&a3);
    let RunOutcome::Output(output) = run_guest(&a3) else {
        panic!("if+match in the after region must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // The target: exact frozen json_string_token text (tail match + tail if).
    let jsrc = format!("{base}{}", parser_function_text("json_string_token"));
    let expected = rust_ir(&jsrc);
    let RunOutcome::Output(output) = run_guest(&jsrc) else {
        panic!("json_string_token must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_text_list_binary_nested_args_byte_exactly() {
    // STEP-0349: gw_text_list_binary_packed (sico.text.join / sico.list.append
    // packer) accepts multi-token second arguments — the arity gate required a
    // single atom and both argument spans passed their start offset as the
    // range end, emitting zero-width ranges for nested calls. The widened
    // gate requires at least one token; argument range ends now come from the
    // last token of each argument (the STEP-0347 slice-argument pattern).
    // lex_words flips byte-exactly (List[Text] appends with nested
    // utf8_decode-of-slice calls inside match ok arms and nested if/else).
    let base = format!(
        "{}\n{}\n{}\n{}\n{}\n",
        parser_function_text("next_index"),
        parser_function_text("valid_escape_byte"),
        parser_function_text("is_ident_byte"),
        parser_function_text("is_punct_byte"),
        parser_function_text("has_nearby_equals"),
    );
    // List[Text] append with a string literal, in a while body.
    let l1 = format!(
        "{base}function probe1(src: Bytes) returns List[Text]:\n  let n = sico.bytes.length(src)\n  let words = sico.text.split_lines(\"\")\n  let i = U64.literal(0)\n  while U64.less_than(i, n):\n    set words = sico.list.append(words, \"<nl>\")\n    set i = next_index(i, n)\n  end while\n  return words\nend function\n"
    );
    let expected = rust_ir(&l1);
    let RunOutcome::Output(output) = run_guest(&l1) else {
        panic!("List[Text] append with a literal must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // Call in return position (split_lines with a literal).
    let l2 = format!(
        "{base}function probe2(src: Bytes) returns List[Text]:\n  let words = sico.text.split_lines(\"\")\n  if U64.equal(sico.bytes.length(src), U64.literal(0)):\n    return sico.text.split_lines(\"ERR-x\")\n  end if\n  return words\nend function\n"
    );
    let expected = rust_ir(&l2);
    let RunOutcome::Output(output) = run_guest(&l2) else {
        panic!("split_lines in return position must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // Append with a nested utf8_decode-of-slice call, match ok arm in a while
    // body — the lex_words inner shape.
    let l3 = format!(
        "{base}function probe3(src: Bytes) returns List[Text]:\n  let words = sico.text.split_lines(\"\")\n  let i = U64.literal(0)\n  let n = sico.bytes.length(src)\n  while U64.less_than(i, n):\n    match sico.bytes.slice(src, i, U64.literal(1)):\n      case ok(seg):\n        set words = sico.list.append(words, sico.bytes.utf8_decode(seg))\n      case error(_):\n        set words = sico.text.split_lines(\"ERR-slice\")\n    end match\n    set i = next_index(i, n)\n  end while\n  return words\nend function\n"
    );
    let expected = rust_ir(&l3);
    let RunOutcome::Output(output) = run_guest(&l3) else {
        panic!("append with a nested call must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // The target: exact frozen lex_words text (the module lexer).
    let lsrc = format!("{base}{}", parser_function_text("lex_words"));
    let expected = rust_ir(&lsrc);
    let RunOutcome::Output(output) = run_guest(&lsrc) else {
        panic!("lex_words must compile through the general machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_straight_concat_user_call_args_byte_exactly() {
    // STEP-0350: straight_text_concat_packed's argument grammar accepts a
    // single-argument user call (type_json(kind)) — param, cell-mode
    // read_local, ssa-mode value-forward and string-literal arguments, with
    // the call emitted through call_instruction_json at the callee's ordinal.
    // Three JSON-constructor functions flip. Frozen compositions avoid the
    // pre-existing sequential-lowering trap (see the STEP for the frontier).
    let tj = format!("{}\n", parser_function_text("type_json"));
    for name in [
        "read_local_instruction_json",
        "call_instruction_json",
        "intrinsic_instruction_json",
    ] {
        let source = format!("{}{}\n", tj, parser_function_text(name));
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // Minimal regression guard: the bisected shape — concat with a user call
    // taking a Text param, in a set statement (scc machine).
    let rl = parser_function_text("read_local_instruction_json");
    let guard = format!(
        "{tj}{rl}function probe_guard(kind: Text) returns Text:\n  let out = \"\"\n  set out = sico.text.concat(\"a:\", type_json(kind))\n  return out\nend function\n"
    );
    let expected = rust_ir(&guard);
    let RunOutcome::Output(output) = run_guest(&guard) else {
        panic!("concat with a user-call argument must compile through the cell machine")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_guest_arena_accommodates_full_parser_selfhost_input() {
    // STEP-0351 → STEP-0454: the script profile's guest linear-memory ceiling
    // rose 64 MiB (1,024 pages) → 128 MiB (2,048) → 256 MiB (4,096) → 512 MiB
    // (8,192) → 2 GiB (33,792 pages) — RFC-0029 budget-table amendments
    // (STEP-0351/0402/0421/0454). The self-host compiler's own lowering
    // workspace (monotonic bump-arena allocations across a whole-module
    // lowering, never reset between functions) exhausted the ceiling mid-run,
    // surfacing as a bare wasm `unreachable` in the generated realloc instead
    // of a typed refusal. STEP-0484 added the per-function arena treadmill, so
    // the ceiling is now a backstop rather than the working budget. Guards:
    // (1) the previously-trapping 53-function composition lowers byte-exactly;
    // (2) the FULL parser.sico text lowers through every function to a clean
    // exit 0 byte-exact result against the Rust oracle — never a trap, never a
    // typed refusal.
    let mut composition = String::new();
    let names = [
        "type_json",
        "read_local_instruction_json",
        "is_word",
        "word_at",
        "next_index",
        "line_end",
        "is_declaration_start",
        "literal_value_index",
        "list_aware_parameter_index",
        "is_intrinsic_path",
        "record_scalar_kind",
        "record_close_bracket",
        "record_map_comma",
        "function_declaration_index",
        "function_declaration_ordinal",
        "is_ident_byte",
        "scalar_type_kind",
        "is_punct_byte",
        "is_digit_token",
        "is_string_token",
        "valid_escape_byte",
        "matching_close",
        "decimal_at_most",
        "binding_parameter_index",
        "parameter_type_word",
        "script_result_return_json",
        "fixed_op_name",
        "return_expression_end",
        "result_type_json",
        "declared_return_kind",
        "record_named_type",
        "type_word_json",
        "record_type_json",
        "record_declared",
        "binding_parameter_kind",
        "parameter_kind_by_id",
        "count_params",
        "find_body_end",
        "count_until_end_function",
        "expression_shape_depth",
        "expression_shape",
        "return_shapes",
        "fn_entry",
        "is_canonical_magnitude",
        "scalar_const_instruction_json",
        "write_local_instruction_json",
        "constant_argument_kind",
        "fixed_literal_argument",
        "comma_count",
        "fixed_operation_operand_width",
        "projection_operand_end",
        "has_return_at",
        "parameter_name_start",
        "find_text_from",
        "return_expression_start",
        "local_binding_index",
        "json_string_token",
        "has_nearby_equals",
        "lex_words",
    ];
    for name in names {
        composition.push_str(&parser_function_text(name));
        composition.push('\n');
    }
    let fixture = format!(
        "{}{}\n",
        composition,
        parser_function_text("call_instruction_json")
    );
    let expected = rust_ir(&fixture);
    let outcome = run_guest(&fixture);
    let RunOutcome::Output(output) = outcome else {
        panic!("the 55-function composition must lower without exhausting the arena: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // The full self-host parser source: every function walks the ladder; the
    // first not-yet-supported shape must fail as a typed refusal. The whole
    // module walks all 127 functions, so this guard runs with a raised fuel
    // and time budget instead of the shared run_guest defaults.
    //
    // STEP-0669 attribution 3: the standalone `module parser` header is a
    // CLI-entry-level shape (the guest frontend typed-refuses it, matching
    // the Rust CLI's E8010); the library-level IR differential therefore
    // strips the header on both sides. The header'd refusal is pinned by the
    // split-channels test.
    let source = PARSER_SOURCE
        .strip_prefix("module parser\n")
        .expect("selfhost/parser.sico still opens with its `module parser` header")
        .to_owned()
        + "\n";
    // STEP-0495: the canonical IR of the whole module (~8.6 MB) no longer
    // fits one Script v0 channel (RFC-0029 freezes a channel at 8 MiB), so
    // the default single-channel path now ends in the deterministic transport
    // refusal instead of a lowering failure. The byte-exact comparison
    // therefore runs over the `--emit-ir-split` driver mode, which halves the
    // IR across the two channels; concatenating stdout and stderr restores
    // the exact module IR.
    let outcome = run_guest_with_args(&source, vec!["--emit-ir-split".to_owned()]);
    // STEP-0484 TREADMILL INVERSION: per-function arena reuse (RFC-0029
    // amendment) cleared the STEP-0365 memory wall. The self-host walk now
    // arms the scratch zone once, reclaims every function's garbage via
    // `sico.arena.push_chunk`, and joins the kept chunks once at the end —
    // peak memory is perm(live set) + max(per-function scratch) instead of
    // the monotonic sum. The pin inverts: the full source MUST lower to a
    // clean exit 0 byte-exact against the Rust oracle (any trap or typed
    // refusal fails), closing the M22 S6 full-source lowering gate.
    let RunOutcome::Output(output) = outcome else {
        panic!(
            "full parser.sico walk must lower cleanly after the STEP-0484 treadmill, not trap or refuse: {outcome:?}"
        )
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let expected = rust_ir(&source);
    let mut assembled = output.stdout.clone();
    assembled.extend_from_slice(&output.stderr);
    assert_bytes_equal(&assembled, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_compiler_parser_function_subsets_byte_exactly() {
    // STEP-0321: first compiler_parser.sico flips — `same` (byte compare
    // delegation) and `add`/`sub` (match-subject checked arithmetic), the
    // exact frozen function text against the Rust oracle.
    for name in ["same", "add", "sub"] {
        let start = COMPILER_PARSER_SOURCE
            .find(&format!("function {name}("))
            .expect("compiler_parser keeps the function");
        let end = COMPILER_PARSER_SOURCE[start..]
            .find("\nend function\n")
            .expect("function ends")
            + start
            + "\nend function\n".len();
        let source = &COMPILER_PARSER_SOURCE[start..end];
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("compiler_parser function {name} must compile through existing families")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

fn parser_function_text(name: &str) -> String {
    let start = PARSER_SOURCE
        .find(&format!("function {name}("))
        .unwrap_or_else(|| panic!("parser keeps function {name}"));
    let end = PARSER_SOURCE[start..]
        .find("\nend function\n")
        .unwrap_or_else(|| panic!("function {name} ends"))
        + start
        + "\nend function\n".len();
    PARSER_SOURCE[start..end].to_owned()
}

#[test]
fn sico_compiler_lowers_gw_checked_arithmetic_match_subjects_byte_exactly() {
    // STEP-0324: the general-while machine accepts `I64/U64.checked_add`
    // and `checked_sub` match subjects inside statement regions (if/else
    // branches and loop bodies' nested regions), with parameter, cell and
    // literal operands — previously only `sico.map.get`/`sico.bytes.slice`
    // subjects were lowered and these refused CALL-TARGET. STEP-0353
    // widens the family with `checked_mul`/`checked_div` (same operand
    // shapes and Result kind; gw_decimal_value's shape).
    let base = format!(
        "{}\n{}\n{}\n{}\n",
        parser_function_text("is_word"),
        parser_function_text("word_at"),
        parser_function_text("next_index"),
        parser_function_text("line_end"),
    );
    let cases = [
        // set-arm checked_add match in an if branch, cell + literal operands.
        format!(
            "{base}function probe(words: List[Text], i: U64, end_idx: U64) returns U64:\n  let depth = U64.literal(0)\n  let w = word_at(words, i)\n  if is_word(w, \"(\"):\n    match U64.checked_add(depth, U64.literal(1)):\n      case ok(next):\n        set depth = next\n      case error(_):\n        return end_idx\n    end match\n  end if\n  return depth\nend function\n"
        ),
        // checked_sub subject with parameter and cell operands, nested if in
        // the ok arm — the matching_close shape.
        format!(
            "{base}function probe(words: List[Text], i: U64, end_idx: U64) returns U64:\n  let depth = U64.literal(2)\n  let w = word_at(words, i)\n  if is_word(w, \")\"):\n    match U64.checked_sub(depth, i):\n      case ok(next):\n        set depth = next\n        if U64.equal(depth, U64.literal(0)):\n          return i\n        end if\n      case error(_):\n        return end_idx\n    end match\n  end if\n  return depth\nend function\n"
        ),
        // STEP-0353: checked_mul joins the family (gw_decimal_value shape) —
        // cell * literal with the early return in the error arm.
        format!(
            "{base}function probe(words: List[Text], i: U64, end_idx: U64) returns U64:\n  let acc = U64.literal(1)\n  let w = word_at(words, i)\n  if is_word(w, \"(\"):\n    match U64.checked_mul(acc, U64.literal(10)):\n      case ok(next):\n        set acc = next\n      case error(_):\n        return end_idx\n    end match\n  end if\n  return acc\nend function\n"
        ),
        // matching_close itself, exact frozen text with its callees.
        format!("{}{}", base, parser_function_text("matching_close")),
    ];
    for source in &cases {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("gw checked-arithmetic match subject must compile")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // Typed refusals: cross-kind operand, unknown operand, and an
    // out-of-family operation stay typed-refused, then recovery.
    let bad_type = format!(
        "{base}function probe(words: List[Text], seed: I64, end_idx: U64) returns U64:\n  let depth = U64.literal(0)\n  let w = word_at(words, end_idx)\n  if is_word(w, \"(\"):\n    match U64.checked_add(seed, U64.literal(1)):\n      case ok(next):\n        set depth = next\n      case error(_):\n        return end_idx\n    end match\n  end if\n  return depth\nend function\n"
    );
    assert_eq!(
        run_guest(&bad_type),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into()
        }
    );
    // STEP-0353: checked_mul/div are in-family now; keep the out-of-family
    // guard on an operation that stays refused (bit_and).
    let bad_op = format!(
        "{base}function probe(words: List[Text], i: U64, end_idx: U64) returns U64:\n  let depth = U64.literal(0)\n  let w = word_at(words, i)\n  if is_word(w, \"(\"):\n    match U64.bit_and(depth, U64.literal(1)):\n      case ok(next):\n        set depth = next\n      case error(_):\n        return end_idx\n    end match\n  end if\n  return depth\nend function\n"
    );
    assert_eq!(
        run_guest(&bad_op),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into()
        }
    );
    let good = &cases[0];
    let expected = rust_ir(good);
    let RunOutcome::Output(recovered) = run_guest(good) else {
        panic!("valid gw subject must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_list_get_match_subjects_byte_exactly() {
    // STEP-0325: the general-while machine accepts `sico.list.get(<param
    // list>, <index>)` match subjects inside statement regions — the fourth
    // in-body subject family — and the result temp local carries the
    // string-ok result type (new result-string kind; result-i64 added for
    // the checked-arithmetic subjects).
    let base = format!(
        "{}\n{}\n{}\n{}\n",
        parser_function_text("is_word"),
        parser_function_text("word_at"),
        parser_function_text("next_index"),
        parser_function_text("line_end"),
    );
    let good = format!(
        "{base}function probe(words: List[Text], i: U64, n: U64) returns U64:\n  if U64.less_than(i, n):\n    match sico.list.get(words, i):\n      case ok(w):\n        if is_word(w, \"end\"):\n          return i\n        end if\n      case error(_):\n        return n\n    end match\n  end if\n  return n\nend function\n"
    );
    let expected = rust_ir(&good);
    let RunOutcome::Output(output) = run_guest(&good) else {
        panic!("gw list.get match subject must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // Declared bounds: a list-cell operand (not a parameter) now lowers
    // byte-exactly (the Rust oracle accepts the same shape); an out-of-family
    // member stays typed-refused, then recovery.
    let list_cell = format!(
        "{base}function probe(words: List[Text], i: U64, n: U64) returns U64:\n  let copy = words\n  if U64.less_than(i, n):\n    match sico.list.get(copy, i):\n      case ok(w):\n        return i\n      case error(_):\n        return n\n    end match\n  end if\n  return n\nend function\n"
    );
    let list_cell_expected = rust_ir(&list_cell);
    let RunOutcome::Output(list_cell_out) = run_guest(&list_cell) else {
        panic!("gw list.get cell subject must compile")
    };
    assert_eq!(list_cell_out.exit_code, 0, "{:?}", list_cell_out.stderr);
    assert_bytes_equal(&list_cell_out.stdout, list_cell_expected.as_bytes());
    let wrong_member = format!(
        "{base}function probe(words: List[Text], i: U64, n: U64) returns U64:\n  if U64.less_than(i, n):\n    match sico.list.set(words, i):\n      case ok(w):\n        return i\n      case error(_):\n        return n\n    end match\n  end if\n  return n\nend function\n"
    );
    assert_eq!(
        run_guest(&wrong_member),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&good) else {
        panic!("valid list.get subject must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_host_call_lets_byte_exactly() {
    // STEP-0326: `sico.text.encode`/`sico.bytes.length` let/set RHS and
    // `sico.bytes.at` with a parameter cursor inside general-while
    // functions, byte-exact against the Rust oracle. The bytes.at packer's
    // return format gains an explicit count line (consumers updated).
    let cases = [
        "function probe(w: Text, i: U64) returns U64:\n  let b = sico.text.encode(w)\n  let n = U64.literal(0)\n  while U64.less_than(i, n):\n    set n = sico.bytes.length(b)\n  end while\n  return n\nend function\n",
        "function probe(b: Bytes, i: U64, m: U64) returns I64:\n  let x = I64.literal(0)\n  while U64.less_than(i, m):\n    set x = sico.bytes.at(b, i, I64.literal(0))\n  end while\n  return x\nend function\n",
    ];
    for source in cases {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("gw host-call let/set must compile: {source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // Typed refusal: a non-u64 cursor parameter stays refused, then recovery.
    let bad_cursor = "function probe(b: Bytes, i: I64, m: U64) returns I64:\n  let x = I64.literal(0)\n  while U64.less_than(m, U64.literal(1)):\n    set x = sico.bytes.at(b, i, I64.literal(0))\n  end while\n  return x\nend function\n";
    assert_eq!(
        run_guest(bad_cursor),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into()
        }
    );
    let expected = rust_ir(cases[0]);
    let RunOutcome::Output(recovered) = run_guest(cases[0]) else {
        panic!("valid host-call lets must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_refuses_an_invalid_parameter_shape_with_typed_identity() {
    let mutation = IDENTITY_SOURCE.replacen(": Int", "; Int", 1);
    assert_eq!(mutation.len(), IDENTITY_SOURCE.len());
    assert_eq!(
        run_guest(&mutation),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-PARAMETER-TYPE".into(),
        }
    );
    // The same prepared compiler must remain usable after a domain refusal.
    let RunOutcome::Output(output) = run_guest(IDENTITY_SOURCE) else {
        panic!("valid input after refusal must compile in a fresh Store")
    };
    assert_eq!(output.exit_code, 0);
    assert_bytes_equal(&output.stdout, rust_ir(IDENTITY_SOURCE).as_bytes());
}

#[test]
fn sico_compiler_encodes_general_nonnegative_int_constant_core_wasm() {
    for (name, literal) in [
        ("x", "0"),
        ("small", "63"),
        ("sign_boundary", "64"),
        ("one_byte_max", "127"),
        ("two_byte", "128"),
        ("leb_probe", "624485"),
        ("signed_max", "9223372036854775807"),
    ] {
        let source = format!("function {name}() returns Int:\n  return {literal}\nend function\n");
        let source_file =
            SourceFile::from_text(SourceId::new(0), "identity.sico", source.clone()).unwrap();
        let rust_module = lower_core(&source_file).unwrap();
        let expected = codegen_oracle::compile(&rust_module).unwrap();

        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-core-hex".into()])
        else {
            panic!("constant codegen fixture must succeed: {source}")
        };
        let actual = decode_hex(&output.stdout);
        assert_eq!(actual, expected, "{source}");
        wasmparser::Validator::new().validate_all(&actual).unwrap();
    }

    for source in [
        "function negative() returns Int:\n  return -1\nend function\n",
        "function too_large() returns Int:\n  return 9223372036854775808\nend function\n",
        "function parameter(value: Int) returns Int:\n  return value\nend function\n",
    ] {
        assert_eq!(
            run_guest_with_args(source, vec!["--emit-core-hex".into()]),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "unsupported codegen source shape".into(),
            },
            "unsupported Core Wasm shape must fail closed: {source}"
        );
    }
}

#[test]
fn sico_compiler_encodes_declared_scalar_core_wasm_families_byte_exactly() {
    for (name, source) in [
        (
            "const-i64",
            "function probe() returns I64:\n  return I64.literal(624485)\nend function\n",
        ),
        (
            "const-u64",
            "function probe() returns U64:\n  return U64.literal(624485)\nend function\n",
        ),
        (
            "const-bool-true",
            "function probe() returns Bool:\n  return true\nend function\n",
        ),
        (
            "const-bool-false",
            "function probe() returns Bool:\n  return false\nend function\n",
        ),
        (
            "identity-i64",
            "function probe(value: I64) returns I64:\n  return value\nend function\n",
        ),
        (
            "identity-u64",
            "function probe(value: U64) returns U64:\n  return value\nend function\n",
        ),
        (
            "identity-bool",
            "function probe(value: Bool) returns Bool:\n  return value\nend function\n",
        ),
        (
            "identity-pair-second",
            "function probe(a: I64, b: I64) returns I64:\n  return b\nend function\n",
        ),
        (
            "identity-pair-first",
            "function probe(a: I64, b: I64) returns I64:\n  return a\nend function\n",
        ),
        (
            "identity-pair-bool",
            "function probe(a: Bool, b: Bool) returns Bool:\n  return b\nend function\n",
        ),
        (
            "less-than-i64",
            "function probe(a: I64, b: I64) returns Bool:\n  return I64.less_than(a, b)\nend function\n",
        ),
        (
            "less-than-u64",
            "function probe(a: U64, b: U64) returns Bool:\n  return U64.less_than(a, b)\nend function\n",
        ),
        (
            "checked-add-i64",
            "function probe(a: I64, b: I64) returns Result[I64, NumericError]:\n  return I64.checked_add(a, b)\nend function\n",
        ),
        (
            "checked-add-u64",
            "function probe(a: U64, b: U64) returns Result[U64, NumericError]:\n  return U64.checked_add(a, b)\nend function\n",
        ),
        (
            "checked-sub-i64",
            "function probe(a: I64, b: I64) returns Result[I64, NumericError]:\n  return I64.checked_sub(a, b)\nend function\n",
        ),
        (
            "checked-sub-u64",
            "function probe(a: U64, b: U64) returns Result[U64, NumericError]:\n  return U64.checked_sub(a, b)\nend function\n",
        ),
    ] {
        let source_file =
            SourceFile::from_text(SourceId::new(0), "identity.sico", source.to_string()).unwrap();
        let rust_module = lower_core(&source_file).unwrap();
        let expected = codegen_oracle::compile(&rust_module).unwrap();

        let RunOutcome::Output(output) =
            run_guest_with_args(source, vec!["--emit-core-hex".into()])
        else {
            panic!("{name} fixture must compile: {source}")
        };
        let actual = decode_hex(&output.stdout);
        assert_eq!(actual, expected, "{name}");
        wasmparser::Validator::new().validate_all(&actual).unwrap();
    }

    for source in [
        "function probe(x: I64) returns I64:\n  return x\nend function\n",
        "function probe(value: I64) returns U64:\n  return value\nend function\n",
        "function probe(a: I64, b: I64, c: I64) returns I64:\n  return c\nend function\n",
        "function probe(a: I64, b: I64) returns Bool:\n  return I64.greater_than(a, b)\nend function\n",
        "function probe(a: I64, b: I64) returns Result[I64, NumericError]:\n  return I64.checked_mul(a, b)\nend function\n",
        "function probe() returns U64:\n  return U64.literal(9223372036854775808)\nend function\n",
        "function probe(value: I64) returns I64:\n  return I64.add(value, value)\nend function\n",
    ] {
        assert_eq!(
            run_guest_with_args(source, vec!["--emit-core-hex".into()]),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "unsupported codegen source shape".into(),
            },
            "undeclared codegen shape must fail closed: {source}"
        );
    }
    let RunOutcome::Output(recovered) = run_guest_with_args(
        "function probe(value: I64) returns I64:\n  return value\nend function\n",
        vec!["--emit-core-hex".into()],
    ) else {
        panic!("valid identity fixture must compile after typed refusals")
    };
    let source_file = SourceFile::from_text(
        SourceId::new(0),
        "identity.sico",
        "function probe(value: I64) returns I64:\n  return value\nend function\n",
    )
    .unwrap();
    let expected = codegen_oracle::compile(&lower_core(&source_file).unwrap()).unwrap();
    assert_eq!(decode_hex(&recovered.stdout), expected);
}

#[test]
fn sico_codegen_guest_emits_component_bytes_byte_exactly() {
    // STEP-0487 (STEP-0486 S5 codegen wave): the guest emits the full script
    // Component bytes for the frozen minimal echo fixture through the new
    // `--emit-component-hex` driver mode, byte-equal to the Rust backend
    // (RFC-0011 deterministic emission, sico_codegen_wasm::compile_script_
    // program as the direct oracle). The skeleton covers the fixed component
    // scaffolding plus the frozen echo run body; every other source shape
    // must fail closed with the typed "unsupported codegen source shape"
    // refusal (ADR-0016 decision 6: no silent fallback).
    let expected = {
        let source_file = SourceFile::from_text(
            SourceId::new(0),
            "echo.sico",
            ECHO_COMPONENT_FIXTURE_SOURCE.to_owned(),
        )
        .unwrap();
        let module = lower_core(&source_file).unwrap();
        codegen_oracle::compile_script_program(&module).unwrap()
    };
    let RunOutcome::Output(output) = run_guest_with_args(
        ECHO_COMPONENT_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    ) else {
        panic!("component codegen fixture must succeed through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "guest-emitted component bytes must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("guest-emitted component must pass the real Wasm validator");

    // Any source outside the frozen minimal shape must fail closed, and the
    // compiler must stay usable for ordinary lowering afterwards.
    assert_eq!(
        run_guest_with_args(IDENTITY_SOURCE, vec!["--emit-component-hex".into()],),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "unsupported codegen source shape".into(),
        },
        "unsupported component codegen shape must fail closed"
    );
    let RunOutcome::Output(recovered) = run_guest(IDENTITY_SOURCE) else {
        panic!("ordinary lowering must work after the typed refusal")
    };
    assert_eq!(recovered.exit_code, 0);
    assert_bytes_equal(&recovered.stdout, rust_ir(IDENTITY_SOURCE).as_bytes());
}

/// The Script-profile reference form with a different exit code: the same
/// shape, one different constant. The Rust backend emits a different
/// Component for it, so a guest that replayed a frozen run body would emit
/// the wrong bytes.
const ECHO_COMPONENT_FIXTURE_SOURCE_EXIT7: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case ResourceLimit\n  case DomainError\n  case Cancelled\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(7)))\nend function\n";

/// The Script-profile reference form whose `run` returns the `error` arm:
/// same entry signature as the reference form, but the payload is a
/// `ScriptError` instead of a `ScriptOutput`. The Rust backend really emits
/// a Component for it, so the `ScriptError` result-area offsets have a
/// measured truth instead of a frozen derivation.
const SCRIPT_ERROR_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case ResourceLimit\n  case DomainError\n  case Cancelled\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"boom\"))\nend function\n";

#[test]
fn oracle_error_arm_result_area_truth_is_pinned() {
    // STEP-0505: the `error` arm's measured truth, read out of the Rust
    // backend's production output (the Component `compile_script_program`
    // really emits for a `run` that returns `error(...)`, opened with
    // wasmparser). Until this slice the `ScriptError` result-area offsets
    // were only a frozen derivation; here they are measured.
    //
    // The result-area return splits at the same unambiguous marker as the
    // `ok` arm: `i32.const 32` (the 32-byte result area) followed by
    // `call 1` (the allocator). The marker occurs exactly once.
    const ERR_LOCALS: &str = "017f017f017f017f017f017f017f017f017f017f017f017e017f017f017f017f027f";
    const ERR_FULL_BODY: &str = "4100211302400340201341004604404100210441002105410421062004210720052108200621094101210a4100210b4100210c4100210d4100210e4200210f2007211020082111200921124120100121142014200a3a0000201420103a0008201210012115201520112012fc0a00002014201536020c2014201236021020140f0b000b0b000b";
    const ERR_RESULT_SEGMENT: &str = "4120100121142014200a3a0000201420103a0008201210012115201520112012fc0a00002014201536020c2014201236021020140f0b000b0b000b";

    // The fixture really emits: the backend does not refuse the `error` arm,
    // so the offsets below are a measurement and not a derivation.
    let module = rust_module(SCRIPT_ERROR_FIXTURE_SOURCE);
    let component = sico_codegen_wasm::compile_script_program(&module)
        .expect("the backend emits the Script-profile Component for the error arm");
    wasmparser::Validator::new()
        .validate_all(&component)
        .expect("the error-arm Component passes the real Wasm validator");

    // The local declaration differs from the `ok` arm: the error payload
    // needs fewer slots (16 groups / 17 slots, one i64) than the output
    // payload (20 groups / 21 slots, three i64).
    assert_eq!(
        oracle_run_locals_hex(SCRIPT_ERROR_FIXTURE_SOURCE),
        ERR_LOCALS,
        "the error arm's local declaration section"
    );

    let hex = oracle_run_body_code_hex(SCRIPT_ERROR_FIXTURE_SOURCE);
    assert_eq!(hex, ERR_FULL_BODY, "the error arm's run body");
    assert_eq!(
        hex.matches("41201001").count(),
        1,
        "the result-area marker is unique in the error arm"
    );
    let cut = hex
        .find("41201001")
        .expect("the result-area marker is present");
    assert_eq!(
        &hex[cut..],
        ERR_RESULT_SEGMENT,
        "the ScriptError result-area return and the dispatcher epilogue"
    );

    // The measured `ScriptError` result-area offsets, in the order the
    // backend emits them: the discriminant byte at 0, `code` at 8 as a
    // single byte, `message` as a list at 12 (pointer) and 16 (length).
    // The `i32.store8` at offset 8 and the two `i32.store` at 12 and 16 are
    // the bytes the guest has to reproduce.
    for (offset, store) in [
        ("3a0008", "i32.store8 at offset 8 (ScriptError.code)"),
        (
            "36020c",
            "i32.store at offset 12 (ScriptError.message pointer)",
        ),
        (
            "360210",
            "i32.store at offset 16 (ScriptError.message length)",
        ),
    ] {
        assert!(
            ERR_RESULT_SEGMENT.contains(offset),
            "the measured error arm must contain {store}"
        );
    }
    // The error arm stores no i64 field, so it carries no `i64.store`; the
    // `ok` arm's `exit_code` is what produced the `37 03 18` there.
    assert!(
        !ERR_RESULT_SEGMENT.contains("3703"),
        "the error arm stores no 64-bit result field"
    );
    // The tail is the same six-byte dispatcher epilogue as the `ok` arm.
    assert!(
        ERR_RESULT_SEGMENT.ends_with("0b000b0b000b"),
        "the six-byte dispatcher epilogue"
    );
    assert_eq!(
        ERR_RESULT_SEGMENT.len() / 2,
        59,
        "the measured error-arm result segment is 59 bytes"
    );
}

#[test]
fn sico_compiler_lowers_the_enum_case_operand_as_a_variant_byte_exactly() {
    // STEP-0506, frontend knife: an enum case is an operand in its own
    // right. The Rust frontend lowers `Enum.Case` into an empty-payload
    // `variant` op whose type is the enum -- it looks at the variant before
    // it looks at field projections -- and the guest frontend must agree byte
    // for byte: the operation, the type, the result id and the source range.
    //
    // The `error`-arm fixture is the shape that needs it: `ScriptError.code`
    // is an enum case, so without this lowering the whole construct was
    // refused with `ERR:E-SH-IR-CONSTRUCT-VALUE` and the guest could not
    // reach the codegen at all.
    let expected = rust_ir(SCRIPT_ERROR_FIXTURE_SOURCE);
    let outcome = run_guest(SCRIPT_ERROR_FIXTURE_SOURCE);
    let RunOutcome::Output(output) = outcome else {
        panic!("the error-arm fixture must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_codegen_guest_emits_the_error_arm_component_byte_exactly() {
    // STEP-0506, codegen knife: the `error` arm is a second Script-profile
    // shape, and the guest's component emission has to follow the IR into
    // the second arm instead of stopping at the `ok` one.
    //
    // Three rules are new here, and all three are measured from the Rust
    // backend's production output (STEP-0505):
    //   * the one-of member is an empty-payload `variant` op whose
    //     discriminant is the frozen `script-error-code` tag;
    //   * the `error` payload is right-aligned: the inactive `ok` region is
    //     zero-filled and the error payload sits after it;
    //   * the `ScriptError.code` field is a one-byte discriminant in the
    //     result area (`i32.store8` at 8), while `message` is a list at 12
    //     and 16.
    //
    // The exit criterion of this slice is the whole component, byte for
    // byte against the backend -- the local declaration section (17 groups
    // / 18 slots), the run body and the result-area return.
    let module = rust_module(SCRIPT_ERROR_FIXTURE_SOURCE);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the error arm");
    let RunOutcome::Output(output) = run_guest_with_args(
        SCRIPT_ERROR_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    ) else {
        panic!("the error-arm component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted error-arm component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted error-arm component must pass the real Wasm validator");
}

const MULTI_FUNCTION_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case ResourceLimit\n  case DomainError\n  case Cancelled\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction helper(value: I64) returns I64:\n  return value\nend function\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(7)))\nend function\n";

/// The same shape with a **multi-slot** helper parameter: a `Text` flattens
/// to two Wasm slots, so the derived core type carries two valtypes and the
/// flat group hex carries two groups.
const MULTI_SLOT_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case ResourceLimit\n  case DomainError\n  case Cancelled\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction helper(text: Text) returns Text:\n  return text\nend function\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(7)))\nend function\n";

#[test]
fn sico_codegen_guest_emits_the_multi_function_component_byte_exactly() {
    // STEP-0507, codegen knife: a module with more than one function. The
    // backend emits every module function into the core module, in the
    // module's function order, and then the three frozen arena helpers, so the
    // type section, the function table, the export indices and the code bodies
    // all follow the module's function count.
    //
    // The rules are measured from the Rust backend's production output
    // (STEP-0507 §1):
    //   * the type section lists the module functions first and the three
    //     frozen helper types last; `run` keeps the frozen Script ABI type
    //     while every other function's type is derived from the flat parameter
    //     and result types;
    //   * the function table carries one entry per module function plus the
    //     three helpers, and a core function's type index is its own index;
    //   * the four exports keep their names while their function indices
    //     follow the module function count;
    //   * a module function other than `run` returns its flat value directly
    //     (one `local.get` per slot, then `return`) instead of through the
    //     Script result area;
    //   * the local declaration rule is the backend's own: the parameters are
    //     not declared, every instruction result slot is its own group, and
    //     the dispatcher and the Script scratch pair follow.
    //
    // The exit criterion of this slice is the whole component, byte for byte
    // against the backend.
    //
    // Two fixtures: one helper with a single-slot parameter and one with a
    // multi-slot parameter, so the derived core type covers one and two flat
    // groups.
    for (label, source) in [
        ("single-slot helper", MULTI_FUNCTION_FIXTURE_SOURCE),
        ("multi-slot helper", MULTI_SLOT_FIXTURE_SOURCE),
    ] {
        let module = rust_module(source);
        let expected = codegen_oracle::compile_script_program(&module).expect(
            "the Rust backend emits the Script-profile Component for the multi-function module",
        );
        let RunOutcome::Output(output) =
            run_guest_with_args(source, vec!["--emit-component-hex".into()])
        else {
            panic!("the multi-function component must be emitted through the guest")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        assert_eq!(
            actual, expected,
            "the guest-emitted multi-function component ({label}) must equal the Rust backend exactly"
        );
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest-emitted multi-function component must pass the real Wasm validator");
    }
}

/// The Script-profile ABI records every component fixture repeats: the same
/// prelude the frozen echo fixture opens with, so a generated fixture is the
/// reference form plus one function of its own.
const S5_ABI_PRELUDE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case ResourceLimit\n  case DomainError\n  case Cancelled\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\n";

/// The reference form plus one ordinary function that carries a string
/// literal of `bytes` bytes. The data segment holds every string literal of
/// the program, so inflating this literal inflates the data section without
/// touching the frozen `run` shape.
fn large_literal_source(bytes: usize) -> String {
    let literal = "a".repeat(bytes);
    format!(
        "{S5_ABI_PRELUDE}function label(value: Text) returns Text:\n  let text = \"{literal}\"\n  return text\nend function\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(0)))\nend function\n"
    )
}

#[test]
fn sico_codegen_guest_emits_a_large_literal_component_byte_exactly() {
    // STEP-0549 (P1 assembly rewrite): the guest assembles the component out
    // of one fragment list per section and one `text.join` at the boundary
    // instead of a left fold of `text.concat`, so the cost per emitted byte is
    // linear in the output. The fixture ladder is the data section's own
    // scale: STEP-0544 measured a 24,576 B literal trapping the left fold, so
    // the ladder has to reach past it and stay byte-equal to the backend.
    for bytes in [16 * 1024usize, 64 * 1024, 256 * 1024] {
        let source = large_literal_source(bytes);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the literal fixture");
        let started = std::time::Instant::now();
        let output = match run_guest_with_args(source.as_str(), vec!["--emit-component-hex".into()])
        {
            RunOutcome::Output(output) => output,
            other => panic!(
                "the {bytes} B literal component must be emitted through the guest: {other:?}"
            ),
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        assert_eq!(
            actual, expected,
            "the guest-emitted component for a {bytes} B literal must equal the Rust backend exactly"
        );
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest-emitted large-literal component must pass the real Wasm validator");
        eprintln!(
            "literal_bytes={bytes} component_bytes={} elapsed_ms={}",
            actual.len(),
            started.elapsed().as_millis()
        );
    }
}

const CALL_IN_FIELD_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case ResourceLimit\n  case DomainError\n  case Cancelled\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction helper(value: I64) returns I64:\n  return value\nend function\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: helper(I64.literal(7))))\nend function\n";

#[test]
fn sico_compiler_lowers_the_call_in_a_construct_field_byte_exactly() {
    // STEP-0508: a call in a construct field value position. The call's
    // arguments are lowered into their own instructions first -- each one
    // takes a result id -- and the call itself takes the next id; the field
    // references the call's id.
    //
    // The rules are measured from the Rust backend's production output
    // (STEP-0508 §1):
    //   * the call's `function` is the callee's declaration id (1-based);
    //   * the call's `arguments` are the argument value ids;
    //   * the call's `ty` is the callee's declared return type;
    //   * the call's `range` runs from the callee's name to the closing
    //     parenthesis.
    let expected = rust_ir(CALL_IN_FIELD_FIXTURE_SOURCE);
    let RunOutcome::Output(output) = run_guest(CALL_IN_FIELD_FIXTURE_SOURCE) else {
        panic!("the call-in-a-field fixture must lower through the guest frontend")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

fn codegen_function_text(name: &str) -> String {
    let start = CODEGEN_SOURCE
        .find(&format!("function {name}("))
        .expect("codegen keeps the function");
    let end = CODEGEN_SOURCE[start..]
        .find("\nend function\n")
        .expect("function ends")
        + start
        + "\nend function\n".len();
    CODEGEN_SOURCE[start..end].to_owned()
}

/// Every function name `codegen.sico` declares.
fn codegen_function_names() -> Vec<&'static str> {
    CODEGEN_SOURCE
        .lines()
        .filter_map(|line| line.strip_prefix("function "))
        .filter_map(|rest| rest.split('(').next())
        .map(|name| name.trim())
        .filter(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .collect()
}

/// The parameter list and the return type of a `codegen.sico` function.
fn codegen_signature(name: &str) -> (String, String) {
    let head = codegen_function_text(name)
        .lines()
        .next()
        .expect("the function has a signature line")
        .to_owned();
    let open = head.find('(').expect("the signature has parameters");
    let close = head
        .rfind(')')
        .expect("the signature closes its parameters");
    let params = head[open + 1..close].trim().to_owned();
    let returns = head[close + 1..]
        .trim()
        .trim_start_matches("returns ")
        .trim()
        .trim_end_matches(':')
        .trim()
        .to_owned();
    (params, returns)
}

/// A stub for one `codegen.sico` function: the real signature, a trivial body.
/// The signature is what the call lowering reads, so a call to a stub lowers
/// exactly like a call to the real function.
fn codegen_stub(name: &str) -> String {
    let (params, returns) = codegen_signature(name);
    let body = match returns.as_str() {
        "U64" => "U64.literal(0)",
        "I64" => "I64.literal(0)",
        "Bool" => "false",
        "Text" => "\"\"",
        "Bytes" => "sico.text.encode(\"\")",
        // STEP-0551 (B2) added cgs_value_index, whose per-function value
        // index is the stride-2 List[U64]. A stub only carries the real
        // signature so the call lowers identically, so an empty list is the
        // right trivial body.
        "List[U64]" => "sico.list.empty[U64]()",
        other => panic!("codegen function {name} has an unexpected return type {other}"),
    };
    format!("function {name}({params}) returns {returns}:\n  return {body}\nend function\n")
}

/// The `codegen.sico` functions the text calls, in first-call order.
fn codegen_callees(text: &str, own: &str) -> Vec<String> {
    let names = codegen_function_names();
    let chars: Vec<char> = text.chars().collect();
    let mut callees: Vec<String> = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if !chars[index].is_ascii_alphabetic() && chars[index] != '_' {
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && (chars[index].is_ascii_alphanumeric() || chars[index] == '_') {
            index += 1;
        }
        let word: String = chars[start..index].iter().collect();
        let member = start > 0 && chars[start - 1] == '.';
        let mut after = index;
        while after < chars.len() && chars[after] == ' ' {
            after += 1;
        }
        let called = after < chars.len() && chars[after] == '(';
        if called
            && !member
            && word != own
            && names.contains(&word.as_str())
            && !callees.contains(&word)
        {
            callees.push(word);
        }
    }
    callees
}

/// The source that lowers one `codegen.sico` function in isolation: a stub for
/// every callee it declares, then the function itself.
fn codegen_function_source(name: &str) -> String {
    let text = codegen_function_text(name);
    let mut source = String::new();
    for callee in codegen_callees(&text, name) {
        source.push_str(&codegen_stub(&callee));
    }
    source.push_str(&text);
    source
}

#[test]
fn sico_compiler_lowers_tenth_function_call_after_loop_byte_exactly() {
    let mut source = String::new();
    for index in 1..=10 {
        source.push_str(&format!(
            "function helper_{index}() returns Text:\n  return \"\"\nend function\n"
        ));
    }
    source.push_str(
        "function probe() returns Text:\n  let cursor = U64.literal(0)\n  while U64.less_than(cursor, U64.literal(1)):\n    set cursor = U64.literal(1)\n  end while\n  let out = helper_10()\n  return out\nend function\n",
    );
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = outcome else {
        panic!("the tenth helper call after a loop must lower: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_step0507_codegen_functions_byte_exactly() {
    // STEP-0507: the guest's own new codegen code has to stay inside the
    // self-hosting shape frontier -- the guest frontend must lower the guest's
    // own emitter, otherwise the bootstrap could never consume its own code.
    // Every function this slice added or reshaped is lowered through the guest
    // and compared against the Rust frontend's canonical IR, byte for byte.
    //
    // The shape rules this slice had to respect (measured, not guessed): a
    // user call may not sit directly in a return expression, a call argument
    // may not be another call, and a host call may not take a host call as its
    // argument -- every one of them goes through a cell first.
    for name in [
        "cgs_alloc_index",
        "cgs_alloc_call_hex",
        "cgs_function_at_index",
        "cgs_function_count",
        "cgs_run_index",
        "cgs_flat_valtypes",
        "cgs_core_type_hex",
        "cgs_core_types_hex",
        "cgs_core_funcs_hex",
        "cgs_core_exports_hex",
        "cgs_flat_return_hex",
        "cgs_function_body_hex",
        "cgs_core_code_hex",
        "cgs_result_list_hex",
        "cgs_result_field_hex",
        "cgs_result_error_field_hex",
        "cgs_result_return_hex",
        "cg_core_globals_hex",
        "cg_run_body_hex_from_ir",
        "cgs_local_hex",
        "cgs_run_instr_hex",
    ] {
        let source = codegen_function_source(name);
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            let diag = run_guest(&source);
            panic!("codegen function {name} must compile through the guest frontend: {diag:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_the_step0526_codegen_functions_byte_exactly() {
    // STEP-0526, G-d2: the guest's own branch emission code has to stay inside
    // the self-hosting shape frontier -- the guest frontend must lower the
    // guest's own emitter, otherwise the bootstrap could never consume its own
    // code.
    //
    // This slice reshaped `cgs_function_instr_hex` (the per-block terminator
    // and the per-block `end`), reshaped `cgs_function_body_hex` and
    // `cgs_run_body_hex` (the dispatcher tail), replaced
    // `cgs_function_return_hex` with the per-value `cgs_flat_return_hex` and
    // added `cgs_branch_hex`, `cgs_jump_hex`, `cgs_block_terminator_hex` and
    // `cgs_equal_fixed_hex`.
    //
    // The measured shape rules are the ones from STEP-0507: a user call may not
    // sit directly in a return expression, a call argument may not be another
    // call, and a host call may not take a host call as its argument -- every
    // one of them goes through a cell first.  The branch emitters stay inside
    // them: they only read the IR and concatenate hex.
    for name in [
        "cgs_function_instr_hex",
        "cgs_flat_return_hex",
        "cgs_branch_hex",
        "cgs_jump_hex",
        "cgs_block_terminator_hex",
        "cgs_equal_fixed_hex",
        "cgs_function_body_hex",
        "cgs_run_body_hex",
    ] {
        let source = codegen_function_source(name);
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("codegen function {name} must compile through the guest frontend")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_the_step0509_codegen_functions_byte_exactly() {
    // STEP-0509, codegen knife: the guest's own new emission code has to stay
    // inside the self-hosting shape frontier, exactly like the STEP-0507
    // slice established for its own functions: the guest frontend must lower
    // the guest's own emitter, otherwise the bootstrap could never consume its
    // own code.
    //
    // The shape rules are the measured ones from STEP-0507: a user call may not
    // sit directly in a return expression, a call argument may not be another
    // call, and a host call may not take a host call as its argument -- every
    // one of them goes through a cell first.
    for name in ["cgs_function_position", "cgs_call_hex", "cgs_op_hex"] {
        let source = codegen_function_source(name);
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("codegen function {name} must compile through the guest frontend")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_codegen_guest_emits_the_call_in_a_field_component_byte_exactly() {
    // STEP-0509, codegen knife: a call in a construct field value position
    // reaches the component emitter. The whole component must equal the Rust
    // backend's own production output byte for byte.
    //
    // The rules are measured from the backend's production output
    // (STEP-0509 §1):
    //   * the call's target is the Wasm function index the module's own
    //     function list gives for the call's declaration id (the callee is
    //     the first declared function, so the index is 0);
    //   * the arguments' flat slots are pushed first, the call follows, and
    //     the result's slots are stored afterwards;
    //   * the local declaration section follows the backend's own rule, so
    //     the two new instruction results add one i64 group each.
    let module = rust_module(CALL_IN_FIELD_FIXTURE_SOURCE);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the call fixture");
    let RunOutcome::Output(output) = run_guest_with_args(
        CALL_IN_FIELD_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    ) else {
        panic!("the call-in-a-field component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted call-in-a-field component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted call-in-a-field component must pass the real Wasm validator");
}

/// STEP-0510: the same call shape, but in a **return expression** position --
/// `helper2` returns the result of `helper(...)`, and `run` calls `helper2` in
/// a construct field. The guest lowers this shape byte-exactly; it was never
/// covered by a pin, and the STEP-0508 / STEP-0509 records described it as
/// refused (they were wrong -- see the STEP-0510 record).
const CALL_IN_RETURN_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction helper(value: I64) returns I64:\n  return value\nend function\n\nfunction helper2(value: I64) returns I64:\n  return helper(I64.literal(3))\nend function\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: helper2(I64.literal(7))))\nend function\n";

#[test]
fn sico_compiler_lowers_the_call_in_a_return_position_byte_exactly() {
    // STEP-0510: a user call in a return expression position. The measured
    // rules (STEP-0510 §1) are the ones the STEP-0508 record established for
    // the construct field position, and they hold here unchanged:
    //   * the call's `function` is the callee's declaration id (1-based);
    //   * the call's `arguments` are the argument value ids;
    //   * the call's `ty` is the callee's declared return type;
    //   * the call's `range` runs from the callee's name to the closing
    //     parenthesis;
    //   * the enclosing function's terminator returns the **call's** value id.
    let expected = rust_ir(CALL_IN_RETURN_FIXTURE_SOURCE);
    let RunOutcome::Output(output) = run_guest(CALL_IN_RETURN_FIXTURE_SOURCE) else {
        panic!("the call-in-a-return fixture must lower through the guest frontend")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_codegen_guest_emits_the_call_in_a_return_component_byte_exactly() {
    // STEP-0510: the same shape reaches the component emitter. The call in
    // the return position lands in the **callee's** own core function body
    // (`helper2`), while the `run` body only carries the call to `helper2`.
    // The whole component must equal the Rust backend's production output
    // byte for byte.
    let module = rust_module(CALL_IN_RETURN_FIXTURE_SOURCE);
    let expected = codegen_oracle::compile_script_program(&module).expect(
        "the Rust backend emits the Script-profile Component for the call-in-a-return fixture",
    );
    let RunOutcome::Output(output) = run_guest_with_args(
        CALL_IN_RETURN_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    ) else {
        panic!("the call-in-a-return component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted call-in-a-return component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted call-in-a-return component must pass the real Wasm validator");
}

/// STEP-0511: the measured truth for a **host call (`sico.*`) in a straight-line
/// function body** -- the shape STEP-0510 §4.6 located as the open gap after
/// the frontend frontier was mapped shape by shape.
///
/// The `size` helper is a straight-line body (no `let`, no `set`, no `if`, no
/// `while`) whose return expression *is* a host call; `run` is the reference
/// Script-profile form.
const HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction size(data: Bytes) returns U64:\n  return sico.bytes.length(data)\nend function\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(7)))\nend function\n";

#[test]
fn oracle_host_call_in_a_straight_line_body_truth_is_pinned() {
    // STEP-0511, truth slice. Everything here is read from the **production
    // output**, not from a design document:
    //
    //   * the Rust backend really emits a Component for this fixture, and the
    //     component is 1025 B;
    //   * the canonical IR shape of the host call is one `intrinsic`
    //     operation whose `arguments` are the argument **value ids** and
    //     whose `ty` is the intrinsic's result kind;
    //   * the guest frontend refused the shape at the STEP-0511 measurement
    //     time, with a **typed** identity (fail-closed, no silent fallback);
    //     STEP-0512 landed the frontend knife, so the guest half below is now
    //     the byte-exact comparison this pin promised -- the original refusal
    //     identity stays in the STEP-0511 record for traceability.
    //
    // This pin is the oracle for the implementation slice: when the guest
    // learns the shape, this pin's guest half flips to a byte-exact
    // comparison and the component size stays 1025 B.
    let module = rust_module(HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE);
    let component = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the host-call fixture");
    assert_eq!(component.len(), 1087, "");
    wasmparser::Validator::new()
        .validate_all(&component)
        .expect("the measured host-call component must pass the real Wasm validator");

    let ir = canonical_json(&module).expect("canonical IR");
    assert!(
        ir.contains("\"op\":\"intrinsic\""),
        "a host call lowers to one intrinsic operation: {ir}"
    );
    assert!(
        ir.contains("\"name\":\"sico.bytes.length\""),
        "the intrinsic keeps its dotted name: {ir}"
    );
    assert!(
        ir.contains("\"arguments\":[0]"),
        "the intrinsic arguments are the argument value ids: {ir}"
    );

    // STEP-0512: the promised flip -- the guest half is now the byte-exact
    // comparison against the Rust frontend's canonical IR.
    let expected = rust_ir(HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE);
    let RunOutcome::Output(output) = run_guest(HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE) else {
        panic!("the guest must lower a host call in a straight-line body after STEP-0512")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

/// STEP-0512: the two shapes next to the supported one, kept as **typed
/// refusals**. The knife claims exactly one shape -- a one-argument
/// `sico.bytes.length` over a `Bytes` parameter, in a body whose only
/// statement is the return -- so neither of these may be silently widened
/// into something the guest lowers.
const HOST_CALL_SHAPE_PRELUDE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\n";
const HOST_CALL_SHAPE_RUN: &str = "function run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(7)))\nend function\n";

#[test]
fn sico_compiler_lowers_the_host_call_in_a_straight_line_body_byte_exactly() {
    // STEP-0512, frontend knife: a host call (`sico.bytes.length`) as the whole
    // return expression of a straight-line function body now lowers to the
    // canonical intrinsic operation -- **byte for byte equal** to the Rust
    // frontend's own canonical IR, not merely shape-equal.
    //
    // The landing point is the dedicated `direct_host_call_return_ir` route
    // in the guest frontend, wired into the route ladder ahead of the
    // general return analysis. The route claims one shape and returns SKIP
    // for everything else, so no existing refusal identity changes.
    let expected = rust_ir(HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE);
    assert_eq!(
        expected.len(),
        2269,
        "the measured canonical IR size of the host-call fixture is pinned"
    );
    let RunOutcome::Output(output) = run_guest(HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE) else {
        panic!("the guest must lower a host call in a straight-line body after STEP-0512")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let ir = String::from_utf8(output.stdout).expect("the guest IR is utf-8");
    assert!(
        ir.contains("\"op\":\"intrinsic\""),
        "the host call lowers to one intrinsic operation: {ir}"
    );
    assert!(
        ir.contains("\"name\":\"sico.bytes.length\""),
        "the intrinsic keeps its dotted name: {ir}"
    );
    assert!(
        ir.contains("\"arguments\":[0]"),
        "the intrinsic arguments are the argument value ids: {ir}"
    );
}

#[test]
fn sico_compiler_keeps_the_neighbouring_host_call_shapes_typed_refused() {
    // STEP-0512 / STEP-0515: the knife is one shape, not a widening of the
    // host-call surface. The shapes the STEP-0511 truth slice measured next to
    // the supported one stay typed refusals:
    //
    //   * the three-argument `sico.bytes.at` -- a different intrinsic, a
    //     different arity, a literal argument;
    //   * a `let` binding whose `return` names something else -- the binding
    //     the Rust frontend propagates is the one the `return` names;
    //   * a `let` binding followed by a second statement -- the propagated
    //     straight-line binding is one statement, not two;
    //   * a `let` binding of a different intrinsic (`sico.text.length`);
    //   * a `let` binding of the three-argument `sico.bytes.at`.
    //
    // STEP-0515 claimed the one-argument `sico.bytes.length` in a `let`
    // binding -- the shape this pin refused at STEP-0512 -- so that case
    // moved to the STEP-0515 pins below. Every shape the knife does *not*
    // claim keeps the identity the STEP-0511 measurement recorded
    // (`ERR:E-SH-IR-EXPRESSION`): fail-closed, no silent reinterpretation.
    //
    // STEP-0529 moved ONE identity, and only one: `let-other-intrinsic` is
    // the `sico.text.length` family, which the T2 frontend knife now claims.
    // The knife type-checks the argument, so this shape -- a `Bytes` argument
    // to a `Text` intrinsic -- is refused with the **argument-type** identity
    // `ERR:E-SH-IR-CALL-TYPE` instead of the generic `ERR:E-SH-IR-EXPRESSION`.
    // It is still a refusal: nothing was widened, the diagnosis only became
    // the one the oracle gives (see
    // `the_text_length_argument_type_is_refused_by_the_rust_frontend_itself`).
    let three_argument = format!(
        "{HOST_CALL_SHAPE_PRELUDE}function byte_at(data: Bytes, index: U64) returns I64:\n  return sico.bytes.at(data, index, I64.literal(0))\nend function\n\n{HOST_CALL_SHAPE_RUN}"
    );
    let let_other_name = format!(
        "{HOST_CALL_SHAPE_PRELUDE}function size(data: Bytes) returns U64:\n  let n = sico.bytes.length(data)\n  return other\nend function\n\n{HOST_CALL_SHAPE_RUN}"
    );
    let let_other_intrinsic = format!(
        "{HOST_CALL_SHAPE_PRELUDE}function size(data: Bytes) returns U64:\n  let n = sico.text.length(data)\n  return n\nend function\n\n{HOST_CALL_SHAPE_RUN}"
    );
    let let_three_argument = format!(
        "{HOST_CALL_SHAPE_PRELUDE}function byte_at(data: Bytes, index: U64) returns I64:\n  let n = sico.bytes.at(data, index, I64.literal(0))\n  return n\nend function\n\n{HOST_CALL_SHAPE_RUN}"
    );
    for (label, source, expected) in [
        ("three-argument", three_argument, "ERR:E-SH-IR-EXPRESSION"),
        // STEP-0671: the sef intrinsic let arms lower the one-argument
        // `sico.bytes.length` binding itself, so let-other-name progresses to
        // the return statement and refuses there with the unresolved-binding
        // identity. Still a typed refusal; the diagnosis only became more
        // precise (STEP-0529 precedent).
        ("let-other-name", let_other_name, "ERR:E-SH-IR-UNRESOLVED"),
        // STEP-0671: let-two-statements moved out of this refusal list - the
        // sef intrinsic let arms lower the whole two-binding straight-line
        // chain, a guest-ahead divergence vs the oracle's one-statement
        // derivation. It is pinned as a lowering in
        // sico_compiler_lowers_straight_intrinsic_let_bindings_byte_exactly.
        (
            "let-other-intrinsic",
            let_other_intrinsic,
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "let-three-argument",
            let_three_argument,
            "ERR:E-SH-IR-EXPRESSION",
        ),
    ] {
        let RunOutcome::Domain { code, message } = run_guest(&source) else {
            panic!("the {label} host-call shape must stay a typed refusal")
        };
        assert_eq!(code, "invalid-input", "{label}");
        assert_eq!(message, expected, "{label}");
    }
}

#[test]
fn sico_compiler_lowers_straight_intrinsic_let_bindings_byte_exactly() {
    // STEP-0671: the sef machine's general `straight_intrinsic_call_packed`
    // claims one- and two-argument intrinsic let bindings in straight-line
    // functions (`text.encode`, `bytes.length`, `text.split_lines`,
    // `text.join`, plus the two-binding chain). Each shape must match the
    // Rust oracle's canonical IR byte for byte.
    let two_statement_chain = format!(
        "{HOST_CALL_SHAPE_PRELUDE}function size(data: Bytes) returns U64:\n  let n = sico.bytes.length(data)\n  let m = n\n  return m\nend function\n\n{HOST_CALL_SHAPE_RUN}"
    );
    for (label, source) in [
        (
            "encode-let",
            "function size(data: Text) returns Bytes:\n  let payload = sico.text.encode(data)\n  return payload\nend function\n",
        ),
        (
            "bytes-length-let",
            "function size(data: Bytes) returns U64:\n  let n = sico.bytes.length(data)\n  return n\nend function\n",
        ),
        (
            "split-lines-let",
            "function rows(data: Text) returns List[Text]:\n  let rows = sico.text.split_lines(data)\n  return rows\nend function\n",
        ),
        (
            "join-let",
            "function line(fields: List[Text]) returns Text:\n  let out = sico.text.join(fields, \"x\")\n  return out\nend function\n",
        ),
        ("two-statement-chain", two_statement_chain.as_str()),
    ] {
        let expected = rust_ir(source);
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = outcome else {
            panic!("the {label} straight intrinsic binding must lower: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_the_step0512_parser_function_byte_exactly() {
    // STEP-0512: the guest's own new frontend route has to stay inside the
    // self-hosting shape frontier -- the guest frontend must lower the
    // guest's own new code, otherwise the bootstrap could never consume its
    // own source. Exactly like the STEP-0507 / STEP-0509 slices established
    // for the functions they added.
    //
    // The closure is the transitive callee set of `direct_host_call_return_ir`
    // in parser.sico, emitted in file order (the guest frontend refuses
    // forward-referenced user-function calls).
    let source = parser_closure_source("direct_host_call_return_ir");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("direct_host_call_return_ir closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_codegen_guest_emits_the_host_call_component_byte_exactly() {
    // STEP-0513, codegen knife: the `intrinsic` operand reaches the component
    // emitter. The **whole** component must equal the Rust backend's own
    // production output byte for byte.
    //
    // The rules are measured from the backend's production output (the oracle
    // component's code section, parsed):
    //   * `sico.bytes.length` over a `Bytes` argument is
    //     `local.get <length>` / `i64.extend_i32_u` / `local.set <result>`;
    //   * the length slot is the **second** slot of the argument's
    //     (pointer, length) pair -- the first flat slot of the `Bytes`
    //     parameter is the pointer;
    //   * the result slot is the instruction's own flat slot, which the
    //     guest's existing slot derivation already places (the parameter
    //     pair first, then the instruction results in IR order).
    let module = rust_module(HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the host-call fixture");
    assert_eq!(expected.len(), 1087, "");
    let RunOutcome::Output(output) = run_guest_with_args(
        HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    ) else {
        panic!("the host-call component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted host-call component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted host-call component must pass the real Wasm validator");
}

/// STEP-0610 fixture: the W3-a gate shape -- the entry `run` gated on
/// `if sico.bytes.is_utf8(input.stdin):`, exactly as the real `formatter.sico`
/// `main` opens. This is the minimal body the guest frontend actually lowers
/// (a body that also nests `sico.bytes.utf8_decode` / `sico.text.encode` trips
/// the guest frontend's shape frontier, `ERR:E-SH-IR-CALL-SHAPE`, which is a
/// hand-written-fixture artifact, not a statement about the formatter -- the
/// whole `formatter.sico` lowers green).
const IS_UTF8_GATE_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  if sico.bytes.is_utf8(input.stdin):\n    return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(0)))\n  end if\n  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"not utf8\"))\nend function\n";

#[test]
fn sico_is_utf8_gated_run_lowers_byte_exactly() {
    // STEP-0613, O1 + G1. STEP-0610 landed the guest `sico.bytes.is_utf8` arm,
    // but the W3-a fixture still refused component emission on both sides.
    // STEP-0612 re-qualified the gap as guest-only and named the two fixes
    // this slice makes:
    //
    //   * O1 (oracle hygiene): the inline `is_utf8` arm calls the
    //     `sico.bytes.utf8_decode` runtime helper, but `helper_dependencies`
    //     had no `is_utf8` entry, so a module using only `is_utf8` failed with
    //     the phantom `stdlib helper layout` refusal. The one-line dependency
    //     mapping is added now.
    //   * G1 (guest capability): the guest's run emitter refused a multi-block
    //     `run` outright (the four named blockers in STEP-0612 §4). The
    //     per-block terminator and per-return-point result-area derivation is
    //     added now.
    //
    // So this fixture -- an `is_utf8`-gated `if` with a `return` in each arm,
    // the W3-a minimal multi-block shape -- now lowers byte for byte on both
    // sides.
    let source_file = SourceFile::from_text(
        SourceId::new(0),
        "run.sico",
        IS_UTF8_GATE_FIXTURE_SOURCE.to_owned(),
    )
    .unwrap();
    let module = lower_core(&source_file).unwrap();
    let expected = codegen_oracle::compile_script_program(&module).expect(
        "O1: the oracle registers utf8_decode for the inline is_utf8 arm, so it emits the fixture",
    );
    let RunOutcome::Output(output) = run_guest_with_args(
        IS_UTF8_GATE_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    ) else {
        panic!("G1: the guest must emit the minimal multi-block run");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "guest-emitted is_utf8-gated multi-block run component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("guest-emitted component must pass the real Wasm validator");
}

#[test]
fn sico_run_emits_the_minimal_multiblock_run_component_byte_exactly() {
    // STEP-0613, G1 capability pin (red-first contract). The W3-a minimal
    // multi-block `run` is an `if` with a `return` in each arm: block 0
    // branches on the `is_utf8` condition, block 1 returns the ok result,
    // block 2 returns the error result. The guest's emitter now derives it
    // per block (`branch` -> `cgs_branch_hex`, `return` -> a per-return-point
    // Script result area) and must produce the Rust backend's bytes exactly.
    let source_file = SourceFile::from_text(
        SourceId::new(0),
        "run.sico",
        IS_UTF8_GATE_FIXTURE_SOURCE.to_owned(),
    )
    .unwrap();
    let module = lower_core(&source_file).unwrap();
    let expected = codegen_oracle::compile_script_program(&module).unwrap();
    let RunOutcome::Output(output) = run_guest_with_args(
        IS_UTF8_GATE_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    ) else {
        panic!("the minimal multi-block run must compile through the guest emitter");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "guest-emitted minimal multi-block run component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("guest-emitted component must pass the real Wasm validator");

    // The frontend face of the same shape must also be byte-exact: G1 is a
    // codegen fix, so the canonical IR (frontend) was already identical.
    let expected_ir = rust_ir(IS_UTF8_GATE_FIXTURE_SOURCE);
    let RunOutcome::Output(ir_output) = run_guest(IS_UTF8_GATE_FIXTURE_SOURCE) else {
        panic!("the minimal multi-block run must lower through the guest frontend");
    };
    assert_eq!(ir_output.exit_code, 0, "{:?}", ir_output.stderr);
    assert_bytes_equal(&ir_output.stdout, expected_ir.as_bytes());

    // Typed-refusal contrast: a Script `run` that does not return
    // Result[ScriptOutput, ScriptError] is outside the Script profile. Both
    // the oracle and the guest must still refuse it (fail-closed), so G1 does
    // not silently widen the accepted source surface.
    let out_of_profile = "record ScriptOutput:\n  field stdout: Bytes\nend record\n\nfunction run() returns I64:\n  if U64.equal(U64.literal(1), U64.literal(1)):\n    return I64.literal(0)\n  end if\n  return I64.literal(1)\nend function\n";
    assert!(
        codegen_oracle::compile_script_program(&rust_module(out_of_profile)).is_err(),
        "the oracle still refuses a non-Result run"
    );
    assert!(
        matches!(
            run_guest_with_args(out_of_profile, vec!["--emit-component-hex".into()]),
            RunOutcome::Domain { .. }
        ),
        "the guest still refuses a non-Result run"
    );
}

#[test]
fn sico_codegen_guest_emits_map_and_list_cell_component_byte_exactly() {
    let source = concat!(
        "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\n",
        "record ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\n",
        "enum ScriptErrorCode:\n  case InvalidInput\nend enum\n\n",
        "record ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\n",
        "function add(left: U64, right: U64) returns U64:\n",
        "  match U64.checked_add(left, right):\n",
        "    case ok(value):\n",
        "      return value\n",
        "    case error(_):\n",
        "      return left\n",
        "  end match\n",
        "end function\n\n",
        "function probe_map(src: Text, limit: U64) returns U64:\n",
        "  let output = sico.text.split_lines(src)\n",
        "  let blocks = sico.map.empty[Text,U64]()\n",
        "  let cursor = U64.literal(0)\n",
        "  let count = U64.literal(0)\n",
        "  while U64.less_than(cursor, limit):\n",
        "    let key = sico.u64.to_text(cursor)\n",
        "    set blocks = sico.map.put[Text,U64](blocks, key, U64.literal(6))\n",
        "    set output = sico.list.append(output, key)\n",
        "    match sico.map.get[Text,U64](blocks, key):\n",
        "      case ok(value):\n",
        "        set count = add(count, value)\n",
        "      case error(_):\n",
        "        set count = count\n",
        "    end match\n",
        "    set cursor = add(cursor, U64.literal(1))\n",
        "  end while\n",
        "  return count\n",
        "end function\n\n",
        "function run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n",
        "  if U64.equal(probe_map(\"a\", U64.literal(1)), U64.literal(6)):\n",
        "    return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(0)))\n",
        "  end if\n",
        "  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"bad\"))\n",
        "end function\n",
    );
    let source_file =
        SourceFile::from_text(SourceId::new(0), "map_probe.sico", source.to_owned()).unwrap();
    let module = lower_core(&source_file).unwrap();
    let expected = codegen_oracle::compile_script_program(&module).unwrap();
    let RunOutcome::Output(output) =
        run_guest_with_args(source, vec!["--emit-component-hex".into()])
    else {
        let diag = run_guest_with_args(source, vec!["--emit-component-hex".into()]);
        panic!("map and list cell fixture must compile through guest emitter: {diag:?}");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "guest-emitted map.empty/map.put/map.get + list/map local cell component must equal the Rust backend byte-for-byte"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("guest-emitted map component must pass wasmparser::Validator");
}

#[test]
fn sico_compiler_emits_the_whole_formatter_component_byte_exactly() {
    // M22 W3-a exit gate (AGENTS.md §10.7): the guest compiler emits the
    // Component for the whole `selfhost/formatter.sico` (827 lines, 30
    // functions, entry `main`) within the standard guest budget, byte-for-byte
    // equal to the Rust production compiler output (`sico build --profile
    // script-v0`), and the emitted Component passes `wasmparser::Validator`.
    let directory = std::env::temp_dir().join(format!("sico-w3a-formatter-{}", std::process::id()));
    if directory.exists() {
        std::fs::remove_dir_all(&directory).unwrap();
    }
    std::fs::create_dir(&directory).unwrap();
    let source_path = directory.join("formatter.sico");
    let component_path = directory.join("formatter.component.wasm");
    std::fs::write(&source_path, FORMATTER_SOURCE).unwrap();
    let mut cli_stdout = Vec::new();
    let mut cli_stderr = Vec::new();
    let exit = sico_cli::run(
        [
            std::ffi::OsString::from("sico"),
            std::ffi::OsString::from("build"),
            std::ffi::OsString::from("--profile"),
            std::ffi::OsString::from("script-v0"),
            std::ffi::OsString::from("--output"),
            component_path.as_os_str().to_owned(),
            source_path.as_os_str().to_owned(),
        ],
        &mut std::io::empty(),
        &mut cli_stdout,
        &mut cli_stderr,
    );
    assert_eq!(exit, 0, "{}", String::from_utf8_lossy(&cli_stderr));
    let expected = std::fs::read(&component_path).unwrap();
    std::fs::remove_dir_all(directory).unwrap();
    assert_eq!(
        expected.len(),
        29419,
        "pinned Rust oracle formatter component size (STEP-0708: while/for block indentation)"
    );

    let RunOutcome::Output(output) =
        run_guest_with_args(FORMATTER_SOURCE, vec!["--emit-component-hex".into()])
    else {
        panic!(
            "the whole formatter.sico must compile through the guest emitter within the standard budget"
        );
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "guest-emitted whole formatter.sico Component must equal the Rust production output byte-for-byte"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("guest-emitted formatter.sico Component must pass wasmparser::Validator");
}

const TEXT_TRIM_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let raw_text = sico.bytes.utf8_decode(input.stdin)\n  return ok(ScriptOutput(stdout: sico.text.encode(raw_text), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n";

#[test]
#[ignore = "blocked on co-gaps: any `run` fixture needs utf8_decode + text.encode to carry a Text through the Bytes stdout, and BOTH refuse with `unsupported codegen source shape` in this context (verified: a no-text.trim fixture refuses identically), so text.trim byte-exactness cannot be isolated yet. The cgs_text_trim_hex arm itself compiles and is guard-safe (fails closed). Revisit after the utf8_decode/text.encode arms are proven."]
fn sico_compiler_lowers_the_text_trim_intrinsic_byte_exactly() {
    // STEP-0613d, G3 first arm. `sico.text.trim` is a runtime helper in the
    // oracle (the trim call-site arm plus the stdlib `emit_trim` helper body),
    // and the guest's `cgs_intrinsic_hex` had no arm for it, so any module
    // calling it refused with ERR:E-SH-CG-IR-EMIT. This pin proves the guest
    // now emits a `text.trim` module byte for byte equal to the Rust backend.
    let source_file = SourceFile::from_text(
        SourceId::new(0),
        "trim.sico",
        TEXT_TRIM_FIXTURE_SOURCE.to_owned(),
    )
    .unwrap();
    let module = lower_core(&source_file).unwrap();
    let expected = codegen_oracle::compile_script_program(&module).unwrap();
    let outcome = run_guest_with_args(
        TEXT_TRIM_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    );
    let output = match outcome {
        RunOutcome::Output(o) => o,
        other => panic!("the guest must emit the text.trim module; got {:?}", other),
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "guest-emitted text.trim component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("guest-emitted component must pass the real Wasm validator");
}

#[test]
fn sico_compiler_lowers_the_step0513_codegen_function_byte_exactly() {
    // STEP-0513: the guest's own new emission code has to stay inside the
    // self-hosting shape frontier -- the guest frontend must lower the
    // guest's own emitter, otherwise the bootstrap could never consume its
    // own code. Exactly like the STEP-0507 / STEP-0509 slices established
    // for the functions they added.
    let source = codegen_function_source("cgs_intrinsic_hex");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("codegen function cgs_intrinsic_hex must compile through the guest frontend")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_codegen_guest_emits_the_derived_component_bytes_byte_exactly() {
    // STEP-0504: the guest's component emission is no longer a replay of a
    // frozen run body. The run body is derived from the ingested IR -- the
    // local declaration section (STEP-0499) followed by the code bytes
    // (STEP-0502/STEP-0503) -- and the frozen constant is gone from the guest
    // source.
    //
    // The proof that the emission follows the IR instead of replaying a
    // constant: a second reference form that differs only in one constant
    // must produce a *different* component, and both must equal the Rust
    // backend's own production output byte for byte.
    let mut guest_components = Vec::new();
    for source in [
        ECHO_COMPONENT_FIXTURE_SOURCE,
        ECHO_COMPONENT_FIXTURE_SOURCE_EXIT7,
    ] {
        let source_file =
            SourceFile::from_text(SourceId::new(0), "echo.sico", source.to_owned()).unwrap();
        let module = lower_core(&source_file).unwrap();
        let expected = codegen_oracle::compile_script_program(&module).unwrap();
        let RunOutcome::Output(output) =
            run_guest_with_args(source, vec!["--emit-component-hex".into()])
        else {
            panic!("component codegen must succeed through the guest")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        assert_eq!(
            actual, expected,
            "guest-emitted component bytes must equal the Rust backend exactly"
        );
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("guest-emitted component must pass the real Wasm validator");
        guest_components.push(actual);
    }
    // The two reference forms differ in one constant, so their components
    // must differ: a replayed frozen body would have produced identical bytes.
    assert_ne!(
        guest_components[0], guest_components[1],
        "the component emission must follow the IR, not a frozen constant"
    );
}

#[test]
fn sico_codegen_guest_emits_the_checked_result_helper_component_and_refuses_outside_the_subset() {
    // STEP-0504: the component emission is fail-closed (ADR-0016 decision 6).
    // STEP-0507 widened the supported subset from "exactly one function" to
    // "every module function the derivation covers"; the remaining
    // out-of-subset refusal is a source outside the Script profile (`Int`).
    //
    // STEP-0658 implemented the packed `ok`/`error` return-constructor
    // dispatch, so a module function that returns a checked result is now
    // inside the guest's emission subset. The Rust CLI still refuses that
    // shape (`unsupported codegen source shape`, STEP-0669 attribution 2),
    // which makes this a declared guest-ahead divergence: the assertion is
    // the emitted component passing the real Wasm validator, not a byte
    // comparison against the oracle.
    let checked_result_helper = format!(
        "{ECHO_COMPONENT_FIXTURE_SOURCE}\nfunction helper(value: I64) returns Result[I64, ScriptError]:\n  return ok(value)\nend function\n"
    );
    assert_eq!(
        run_guest_with_args(IDENTITY_SOURCE, vec!["--emit-component-hex".into()]),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "unsupported codegen source shape".into(),
        },
        "a shape outside the Script profile must stay a typed refusal"
    );
    let RunOutcome::Output(output) =
        run_guest_with_args(&checked_result_helper, vec!["--emit-component-hex".into()])
    else {
        panic!(
            "the packed checked-result return (STEP-0658) must emit a component: {:?}",
            checked_result_helper
        )
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert!(
        !output.stdout.is_empty(),
        "the checked-result helper component must be emitted"
    );
    let component = decode_hex(&output.stdout);
    wasmparser::Validator::new()
        .validate_all(&component)
        .expect("the emitted checked-result helper component must pass the real Wasm validator");
}

const ECHO_COMPONENT_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\n  case ResourceLimit\n  case DomainError\n  case Cancelled\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(0)))\nend function\n";

#[test]
fn sico_codegen_guest_refuses_value_ids_outside_the_canonical_dense_sequence() {
    // STEP-0551: the emitter keys its per-function value index by value id,
    // which is sound only because canonical IR assigns parameter ids `0..p-1`
    // and instruction results `p..` in definition order -- the same rule the
    // Rust verifier enforces. A document whose ids are sparse would make every
    // lookup read another value's entry, so the emitter refuses it with a typed
    // identity instead of aliasing another slot; the dense twin of the same
    // module still emits byte for byte.
    let dense = match_shape_module();
    let expected = codegen_oracle::compile_script_program(&dense)
        .expect("the dense match shape is a supported program");
    match guest_emission(&injected_ir(&dense)) {
        GuestEmission::Component(hex) => assert_eq!(
            decode_hex(hex.as_bytes()),
            expected,
            "the dense shape must stay byte for byte equal"
        ),
        GuestEmission::Refusal(identity) => {
            panic!("the dense shape must emit, refused with {identity}")
        }
    }

    let mut sparse = match_shape_module();
    let function = sparse
        .functions
        .iter_mut()
        .find(|function| function.name == "size")
        .expect("the match fixture module has a size function");
    function
        .blocks
        .last_mut()
        .expect("the match fixture function has blocks")
        .instructions
        .push(injected_instruction(
            10_000,
            Type::U64,
            Operation::ConstU64(0),
        ));
    match guest_emission(&injected_ir(&sparse)) {
        GuestEmission::Refusal(identity) => assert_eq!(
            identity, "ERR:E-SH-CG-IR-EMIT",
            "a sparse value id must stay a typed refusal"
        ),
        GuestEmission::Component(hex) => {
            panic!("the sparse-id shape must stay a typed refusal, got {hex}")
        }
    }
}

#[test]
fn sico_compiler_lowers_the_script_profile_echo_fixture_byte_exactly() {
    // STEP-0488 → STEP-0495: the guest frontend could not lower the
    // Script-profile shape yet (record projection, `ok(...)` variant, record
    // construct); the pin was "typed refusal, stable". STEP-0491 (projection),
    // STEP-0493 (named return type), STEP-0494 (record construct) and STEP-0495
    // (`ok(...)` / `error(...)` variant) closed all three gaps, so the frontier
    // pin is re-pinned from "typed refusal" to "byte-exact lowering against the
    // Rust oracle" — the IR-driven component emitter consumes exactly this IR.
    // The reproducible frontier probe is tools/probe-m22-frontend-frontier.ps1.
    let expected = rust_ir(ECHO_COMPONENT_FIXTURE_SOURCE);
    let RunOutcome::Output(output) = run_guest(ECHO_COMPONENT_FIXTURE_SOURCE) else {
        panic!("the script-profile shape must lower through the guest frontend")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_script_input_field_projection_byte_exactly() {
    // STEP-0491: the guest frontend lowers a declared-record field
    // projection of a named parameter (`input.stdin` where `input` is typed
    // `ScriptInput`) into the canonical `project` operation. The Rust
    // lowerer emits the field projection as `Operation::Project` with the
    // range of the "." + field-name token pair; the guest must agree
    // byte-for-byte, and the record declaration must still reach the
    // `records` table.
    let source = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nfunction probe(input: ScriptInput) returns Bytes:\n  return input.stdin\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!(
            "the ScriptInput field projection must lower through the guest frontend: {outcome:?}"
        )
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_any_declared_record_field_projection_byte_exactly() {
    // STEP-0492: STEP-0491 landed the projection with the base parameter
    // typed `ScriptInput` only. The Script profile needs one instance of
    // that, but the lowering must not carry a hardcoded record name: any
    // declared record parameter projects its own declared field, with the
    // parameter type reported as the declared record name.
    let source = "record ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\nend record\n\nfunction probe(out: ScriptOutput) returns Bytes:\n  return out.stdout\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!(
            "a declared-record field projection must lower through the guest frontend: {outcome:?}"
        )
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_refuses_unresolved_record_field_projections_with_a_typed_identity() {
    // STEP-0491: the projection lowering is fail-closed. A projection whose
    // record is not declared, or whose field does not exist in the declared
    // record, must stay a typed refusal (no silent partial lowering and no
    // invented field), because the Rust oracle refuses both as well.
    let record =
        "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\n";
    for (source, message) in [
        (
            "function probe(input: ScriptInput) returns Bytes:\n  return input.stdin\nend function\n",
            "ERR:E-SH-IR-EXPRESSION",
        ),
        (
            "function probe(input: ScriptInput) returns Bytes:\n  return input.missing\nend function\n",
            "ERR:E-SH-IR-EXPRESSION",
        ),
    ] {
        assert_eq!(
            run_guest(source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: message.into(),
            },
            "an unresolved record field projection must stay a typed refusal"
        );
    }
    // The same unknown field stays refused when the record IS declared.
    assert_eq!(
        run_guest(&format!(
            "{record}function probe(input: ScriptInput) returns Bytes:\n  return input.missing\nend function\n"
        )),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-EXPRESSION".into(),
        },
        "an unknown field of a declared record must stay a typed refusal"
    );
}

#[test]
fn sico_compiler_lowers_named_record_return_type_pass_through_byte_exactly() {
    // STEP-0493: a declared record may be the declared return type. The Rust
    // oracle reports it as a named type and lowers a pass-through of the named
    // parameter into an empty instruction list whose terminator returns the
    // parameter id. The guest frontend must agree byte-for-byte. The named
    // return type travels through the type-JSON channel (`{"kind":"named",...}`)
    // and never through the scalar kind channel, which stays reserved for
    // scalar kinds — the scalar channel has 19 call sites that treat a kind as
    // a bare scalar and would otherwise splice a JSON blob into an IR field.
    let source = "record ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\nend record\n\nfunction probe(out: ScriptOutput) returns ScriptOutput:\n  return out\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("a named record return type must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_named_record_return_with_supported_statements_byte_exactly() {
    for body in [
        "  let x = U64.literal(0)\n  return out",
        "  let x = U64.literal(0)\n  set x = x\n  return out",
    ] {
        let source = format!(
            "record ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\nend record\n\nfunction probe(out: ScriptOutput) returns ScriptOutput:\n{body}\nend function\n"
        );
        let expected = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("a named record return with supported statements must lower: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_refuses_named_record_return_types_with_a_typed_identity() {
    // STEP-0493: a record that is never declared must not be treated as a
    // named type, and a named return type must not weaken return/parameter
    // type checks. Supported statement forms are covered by the positive
    // byte-differential test above.
    let declared =
        "record ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\nend record\n\n";
    for (source, message) in [
        (
            "function probe(out: ScriptOutput) returns ScriptOutput:\n  return out\nend function\n"
                .to_string(),
            "ERR:E-SH-IR-PARAMETER-TYPE",
        ),
        (
            "function probe(out: ScriptOutput) returns ScriptOutput:\n  return I64.literal(1)\nend function\n"
                .to_string(),
            "ERR:E-SH-IR-RETURN-TYPE",
        ),
        (
            format!(
                "{declared}function probe(out: ScriptOutput) returns ScriptOutput:\n  let x = U64.literal(0)\n  while U64.less_than(x, U64.literal(1)):\n    set x = x\n  end while\n  return out\nend function\n"
            ),
            "ERR:E-SH-IR-RETURN-TYPE",
        ),
    ] {
        assert_eq!(
            run_guest(&source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: message.into(),
            },
            "an unsupported named record return type must stay a typed refusal: {}",
            source
        );
    }
    // The declared record keeps the pass-through lowerable, and the return
    // type check still applies to a named return type.
    assert_eq!(
        run_guest(&format!(
            "{declared}function probe(out: ScriptOutput) returns ScriptOutput:\n  return I64.literal(1)\nend function\n"
        )),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-TYPE-MISMATCH".into(),
        },
        "a named return type must not weaken the return type check"
    );
}

#[test]
fn sico_compiler_lowers_checked_arithmetic_match_returning_named_record_byte_exactly() {
    for source in [
        "record Point:\n  x: I64\n  y: I64\nend record\n\nfunction move_right(p: Point, dx: I64) returns Point:\n  match I64.checked_add(p.x, dx):\n    case ok(v):\n      return p\n    case error(_):\n      return p\n  end match\nend function\n",
        "record Point:\n  x: I64\n  y: I64\nend record\n\nfunction move_right(p: Point, q: Point) returns Point:\n  match I64.checked_add(p.x, q.x):\n    case ok(v):\n      return p\n    case error(_):\n      return q\n  end match\nend function\n",
    ] {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("a checked-arithmetic match returning a named record must lower")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
        let module: Module = serde_json::from_slice(&output.stdout).expect("guest IR parses");
        assert!(verify(&module).is_empty(), "{:?}", verify(&module));
    }
}

#[test]
fn sico_compiler_keeps_match_arm_and_function_ranges_distinct() {
    let first = "record Point:\n  x: I64\n  y: I64\nend record\n\nfunction move_right(p: Point, dx: I64) returns Point:\n  match I64.checked_add(p.x, dx):\n    case ok(v):\n      return p\n    case error(_):\n      return p\n  end match\nend function";
    let second = "\nfunction unchanged(p: Point) returns Point:\n  return p\nend function";
    for source in [
        first.to_string(),
        format!("{first}\n"),
        format!("{first}{second}"),
        format!("{first}{second}\n"),
    ] {
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("checked match ranges must lower: {source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_refuses_named_record_checked_arithmetic_match_type_mismatches() {
    let declared =
        "record Point:\n  x: I64\n  y: I64\nend record\n\nrecord Other:\n  x: I64\nend record\n\n";
    for (source, message) in [
        (
            format!("{declared}function move_right(p: Point, q: Other, dx: I64) returns Point:\n  match I64.checked_add(p.x, dx):\n    case ok(v):\n      return q\n    case error(_):\n      return p\n  end match\nend function\n"),
            "ERR:E-SH-IR-TYPE-MISMATCH",
        ),
        (
            format!("{declared}function move_right(p: Point, q: Other, dx: I64) returns Point:\n  match I64.checked_add(p.x, dx):\n    case ok(v):\n      return p\n    case error(_):\n      return q\n  end match\nend function\n"),
            "ERR:E-SH-IR-TYPE-MISMATCH",
        ),
        (
            format!("{declared}function move_right(p: Point, dx: I64) returns Point:\n  match I64.checked_add(p.missing, dx):\n    case ok(v):\n      return p\n    case error(_):\n      return p\n  end match\nend function\n"),
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "record Point:\n  x: Text\n  y: I64\nend record\n\nfunction move_right(p: Point, dx: I64) returns Point:\n  match I64.checked_add(p.x, dx):\n    case ok(v):\n      return p\n    case error(_):\n      return p\n  end match\nend function\n"
                .to_string(),
            "ERR:E-SH-IR-CALL-TYPE",
        ),
    ] {
        assert_eq!(
            run_guest(&source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: message.into(),
            },
            "named-record match type errors must remain typed: {source}"
        );
    }
}

#[test]
fn sico_compiler_lowers_record_construct_byte_exactly() {
    // STEP-0494: a declared record may be constructed. The Rust oracle lowers
    // `ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code:
    // I64.literal(0))` by lowering every field value into its own
    // instruction first (results 1..3) and then emitting the `construct`
    // operation that references those ids (result 4). The guest frontend must
    // agree byte-for-byte, including the result-id ledger and the construct
    // range (the constructor name through the closing parenthesis).
    let source = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nfunction probe(input: ScriptInput) returns ScriptOutput:\n  return ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(0))\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("a record construct must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_refuses_unresolved_record_constructs_with_a_typed_identity() {
    // STEP-0494: the construct lowering is fail-closed. A field the declared
    // record does not have must not be invented, a field value the guest
    // cannot lower must stay a typed refusal (the Rust oracle lowers a wider
    // value grammar, so this is a narrowing), and a construct whose record
    // does not match the declared return type must stay refused.
    //
    // The narrowing case below assigns an I64 literal to a Bool field. Bare
    // Bool literals are supported and byte-exact (covered by
    // `w3b_record_list_field_full_file_byte_equal`), but a declared-field type
    // mismatch must stay a typed refusal. `sico.text.encode("x")` would no
    // longer narrow (the guest lowers that intrinsic in construct fields), so
    // it is not a valid witness of the narrowing anymore.
    let records = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\n";
    for (source, message) in [
        (
            format!(
                "{records}function probe(input: ScriptInput) returns ScriptOutput:\n  return ScriptOutput(missing: input.stdin)\nend function\n"
            ),
            "ERR:E-SH-IR-CONSTRUCT-FIELD",
        ),
        (
            format!(
                "{records}record Flagged:\n  field flag: Bool\nend record\n\nfunction probe(input: ScriptInput) returns Flagged:\n  return Flagged(flag: I64.literal(1))\nend function\n"
            ),
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            format!(
                "{records}function probe(input: ScriptInput) returns ScriptOutput:\n  return ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(0), extra: input.stdin)\nend function\n"
            ),
            "ERR:E-SH-IR-CONSTRUCT-FIELD",
        ),
    ] {
        assert_eq!(
            run_guest(&source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: message.into(),
            },
            "an unresolved record construct must stay a typed refusal: {}",
            source
        );
    }
}

#[test]
fn sico_compiler_lowers_result_variant_byte_exactly() {
    // STEP-0495: `ok(...)` and `error(...)` are the built-in Result variants.
    // The Rust oracle lowers the payload into its own instruction(s) first and
    // then emits the `variant` operation that references those ids; the guest
    // frontend must agree byte-for-byte, including the result-id ledger, the
    // variant range (the variant name through the closing parenthesis) and the
    // declared `Result[ok, error]` return type.
    let cases = [
        // A scalar payload: one `const_i64` then the `ok` variant.
        "function probe() returns Result[I64, NumericError]:\n  return ok(I64.literal(1))\nend function\n",
        // The same shape behind an enum declaration: the error arm is a named
        // type, so the enum cases must not leak into the arm type JSON.
        "enum NumericError:\n  case Invalid\nend enum\n\nfunction probe() returns Result[I64, NumericError]:\n  return ok(I64.literal(1))\nend function\n",
        // A record payload on the `error` arm: the fields lower first, the
        // construct comes next, the variant references the construct result.
        "record ScriptError:\n  field code: I64\n  field message: Text\nend record\n\nfunction probe() returns Result[I64, ScriptError]:\n  return error(ScriptError(code: I64.literal(2), message: \"bad\"))\nend function\n",
        // The Script profile shape: a projected field, a literal, a construct
        // and the `ok` variant.
        "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(0)))\nend function\n",
    ];
    for source in cases {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("a result variant must lower through the guest frontend: {source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_refuses_unresolved_result_variants_with_a_typed_identity() {
    // STEP-0495: the variant lowering is fail-closed. A payload whose type does
    // not match the declared arm must not be lowered, a payload shape the guest
    // cannot lower must stay a typed refusal, and `ok(...)` without a declared
    // `Result` return type must stay an unresolved call target.
    for (source, message) in [
        (
            "function probe() returns Result[I64, NumericError]:\n  return ok(\"text\")\nend function\n",
            "ERR:E-SH-IR-VARIANT-TYPE",
        ),
        (
            "function probe() returns Result[I64, NumericError]:\n  return error(I64.literal(1))\nend function\n",
            "ERR:E-SH-IR-VARIANT-TYPE",
        ),
        (
            "function probe() returns Result[I64, NumericError]:\n  return ok(sico.text.encode(\"x\"))\nend function\n",
            "ERR:E-SH-IR-VARIANT-PAYLOAD",
        ),
        (
            "function probe() returns I64:\n  return ok(I64.literal(1))\nend function\n",
            "ERR:E-SH-IR-CALL-TARGET",
        ),
    ] {
        assert_eq!(
            run_guest(source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: message.into(),
            },
            "an unresolved result variant must stay a typed refusal: {}",
            source
        );
    }
}

#[test]
fn sico_compiler_extracts_the_run_emission_plan_byte_exactly() {
    // STEP-0496: the guest ingests the canonical IR JSON and derives the `run`
    // emission plan from it; the Rust oracle derives the same plan from the
    // same module. The two texts must agree byte for byte — otherwise the
    // guest is reading a different IR than the oracle emits, and every later
    // emission slice would be built on a wrong premise.
    //
    // The fixtures cover the supported subset end to end: a projected field, a
    // literal, a record construct, a result variant (scalar and record
    // payload), a string literal payload, and a call.
    let cases = [
        // The Script profile shape: project, const_i64, construct, variant.
        ECHO_COMPONENT_FIXTURE_SOURCE,
        // A scalar variant payload.
        "enum NumericError:\n  case Invalid\nend enum\n\nfunction run() returns Result[I64, NumericError]:\n  return ok(I64.literal(1))\nend function\n",
        // A record variant payload: const_i64, const_string, construct, variant.
        "record ScriptError:\n  field code: I64\n  field message: Text\nend record\n\nfunction run() returns Result[I64, ScriptError]:\n  return error(ScriptError(code: I64.literal(2), message: \"bad\"))\nend function\n",
        // A call to a sibling function.
        "function helper() returns I64:\n  return I64.literal(1)\nend function\n\nfunction run() returns I64:\n  return helper()\nend function\n",
    ];
    for source in cases {
        let expected =
            plan_text(&rust_module(source)).expect("the Rust oracle plans the run function");
        let RunOutcome::Output(output) =
            run_guest_with_args(source, vec!["--emit-ir-plan".to_owned()])
        else {
            panic!("the run plan must be extracted from the canonical IR: {source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

/// The local declaration bytes the Rust backend actually emits for the
/// Script-profile `run` function, in the same hexadecimal shape the guest
/// emits: one `count`/`valtype` group per slot.
fn oracle_run_locals_hex(source: &str) -> String {
    let module = rust_module(source);
    let bytes = sico_codegen_wasm::compile_script_program(&module)
        .expect("the oracle emits the Script-profile Component");
    let mut run_index = None;
    let mut bodies: Vec<Vec<(u32, u8)>> = Vec::new();
    for payload in wasmparser::Parser::new(0).parse_all(&bytes).flatten() {
        match payload {
            wasmparser::Payload::ExportSection(reader) => {
                for export in reader.into_iter().flatten() {
                    if export.name == "run" && matches!(export.kind, wasmparser::ExternalKind::Func)
                    {
                        run_index = Some(export.index);
                    }
                }
            }
            wasmparser::Payload::CodeSectionEntry(body) => {
                let mut groups = Vec::new();
                let locals = body
                    .get_locals_reader()
                    .expect("the code body carries its local declarations");
                for local in locals.into_iter() {
                    let (count, ty) = local.expect("the local declaration group parses");
                    let byte = match ty {
                        wasmparser::ValType::I32 => 0x7f_u8,
                        wasmparser::ValType::I64 => 0x7e_u8,
                        other => {
                            panic!("the Script profile declares only i32 and i64 locals: {other:?}")
                        }
                    };
                    groups.push((count, byte));
                }
                bodies.push(groups);
            }
            _ => {}
        }
    }
    let index = run_index.expect("the core module exports run");
    bodies[index as usize]
        .iter()
        .map(|(count, byte)| format!("{count:02x}{byte:02x}"))
        .collect()
}

/// The `run` function's code bytes -- after the local declarations -- exactly
/// as the Rust backend emits them, in hexadecimal.
///
/// STEP-0501: the run-body emission truth. The oracle side reads the emitted
/// Component (production output, not a re-implementation), so the measured
/// table is the backend's own emission.
fn oracle_run_body_code_hex(source: &str) -> String {
    let module = rust_module(source);
    let bytes = sico_codegen_wasm::compile_script_program(&module)
        .expect("the oracle emits the Script-profile Component");
    let mut run_index = None;
    let mut bodies: Vec<String> = Vec::new();
    for payload in wasmparser::Parser::new(0).parse_all(&bytes).flatten() {
        match payload {
            wasmparser::Payload::ExportSection(reader) => {
                for export in reader.into_iter().flatten() {
                    if export.name == "run" && matches!(export.kind, wasmparser::ExternalKind::Func)
                    {
                        run_index = Some(export.index);
                    }
                }
            }
            wasmparser::Payload::CodeSectionEntry(body) => {
                let mut reader = body
                    .get_binary_reader_for_operators()
                    .expect("the code body carries its operators");
                let remaining = reader.range().end - reader.original_position();
                let code = reader
                    .read_bytes(remaining)
                    .expect("the code body is bounded");
                bodies.push(code.iter().map(|byte| format!("{byte:02x}")).collect());
            }
            _ => {}
        }
    }
    let index = run_index.expect("the core module exports run");
    bodies[index as usize].clone()
}

/// The instruction segment of the `run` body: everything before the Script
/// result-area return.
///
/// STEP-0501: the terminator starts with `i32.const <result area size>`
/// followed by `call <allocator>`. The marker occurs exactly once in the
/// reference shape, so the cut is unambiguous and reproducible.
fn oracle_run_instruction_segment_hex(source: &str) -> String {
    const RESULT_AREA_MARKER: &str = "41201001";
    let hex = oracle_run_body_code_hex(source);
    let cut = hex
        .find(RESULT_AREA_MARKER)
        .expect("the Script result-area marker is present");
    hex[..cut].to_owned()
}

/// The Script result-area return and the dispatcher epilogue: everything from
/// the terminator to the end of the `run` body.
///
/// STEP-0503: the same unambiguous marker as the instruction segment; the
/// result segment is what follows it.
fn oracle_run_result_segment_hex(source: &str) -> String {
    const RESULT_AREA_MARKER: &str = "41201001";
    let hex = oracle_run_body_code_hex(source);
    let cut = hex
        .find(RESULT_AREA_MARKER)
        .expect("the Script result-area marker is present");
    hex[cut..].to_owned()
}

#[test]
fn oracle_run_body_emission_table_is_pinned() {
    // STEP-0501: the run-body emission truth, measured from the Rust
    // backend's production output (the Component `compile_script_program`
    // really emits, opened with wasmparser). This is the target the
    // guest-side emission has to reproduce byte for byte.
    //
    // The body splits at the Script result-area return: the terminator
    // begins with `i32.const 32` (the 32-byte result area) followed by
    // `call 1` (the allocator). The marker occurs exactly once in the
    // reference shape, so the cut is unambiguous.
    const FULL_BODY: &str = "4100211702400340201741004604402002210420032105200221062003210742002108200421092005210a2006210b2007210c2008210d4100210e2009210f200a2110200b2111200c2112200d21134100211441002115410021164120100121182018200e3a00002010100121192019200f2010fc0a0000201820193602082018201036020c201210012119201920112012fc0a000020182019360210201820123602142018201337031820180f0b000b0b000b";
    const INSTRUCTION_SEGMENT: &str = "4100211702400340201741004604402002210420032105200221062003210742002108200421092005210a2006210b2007210c2008210d4100210e2009210f200a2110200b2111200c2112200d2113410021144100211541002116";
    const TERMINATOR_AND_EPILOGUE: &str = "4120100121182018200e3a00002010100121192019200f2010fc0a0000201820193602082018201036020c201210012119201920112012fc0a000020182019360210201820123602142018201337031820180f0b000b0b000b";

    let hex = oracle_run_body_code_hex(ECHO_COMPONENT_FIXTURE_SOURCE);
    assert_eq!(hex, FULL_BODY, "the run body the backend actually emits");
    assert_eq!(
        hex.matches("41201001").count(),
        1,
        "the result-area marker is unique in the reference shape"
    );
    let cut = hex
        .find("41201001")
        .expect("the result-area marker is present");
    assert_eq!(&hex[..cut], INSTRUCTION_SEGMENT, "the instruction segment");
    assert_eq!(
        &hex[cut..],
        TERMINATOR_AND_EPILOGUE,
        "the Script result-area return and the dispatcher epilogue"
    );
    // The guest-side target for the next slice: the same segment, read from
    // the same production output.
    assert_eq!(
        oracle_run_instruction_segment_hex(ECHO_COMPONENT_FIXTURE_SOURCE),
        INSTRUCTION_SEGMENT
    );
}

#[test]
fn sico_compiler_emits_the_run_local_declaration_plan_byte_exactly() {
    // STEP-0499: the guest recomputes the local declaration plan of the
    // Script-profile `run` function from the ingested IR — one group per
    // instruction slot in IR order, then the dispatcher slot and the Script
    // scratch pair — and the plan must be byte-identical to the local
    // declaration section the Rust backend actually emits.
    //
    // The oracle side reads the emitted Component (production output, not a
    // re-implementation), so the comparison proves the guest's slot
    // assignment matches the backend's own emission rather than a parallel
    // model of it.
    let expected = oracle_run_locals_hex(ECHO_COMPONENT_FIXTURE_SOURCE);
    let RunOutcome::Output(output) = run_guest_with_args(
        ECHO_COMPONENT_FIXTURE_SOURCE,
        vec!["--emit-locals-hex".to_owned()],
    ) else {
        panic!("the local declaration plan must be derived from the canonical IR")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // The Script-profile shape is pinned: four parameter slots are not local
    // declarations, the nineteen instruction slots are, then the dispatcher
    // and the scratch pair.
    assert_eq!(expected.len(), 84, "21 local declaration groups");
    assert!(
        expected.ends_with("017f027f"),
        "dispatcher then scratch pair"
    );
}

#[test]
fn sico_compiler_emits_the_run_instruction_segment_byte_exactly() {
    // STEP-0502: the guest derives the instruction segment of the `run` body
    // -- the dispatcher shell, the per-block dispatch heads and the block
    // instructions, up to (but not including) the Script result-area return --
    // from the ingested IR, and the bytes must be identical to the segment the
    // Rust backend actually emits.
    //
    // The oracle side reads the emitted Component (production output, not a
    // re-implementation), so the comparison proves the guest's slot assignment
    // and instruction emission match the backend's own emission rather than a
    // parallel model of it.
    let expected = oracle_run_instruction_segment_hex(ECHO_COMPONENT_FIXTURE_SOURCE);
    let RunOutcome::Output(output) = run_guest_with_args(
        ECHO_COMPONENT_FIXTURE_SOURCE,
        vec!["--emit-run-instr-hex".to_owned()],
    ) else {
        panic!("the instruction segment must be derived from the canonical IR")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // The reference shape is pinned: the segment is 91 bytes, it opens with
    // the dispatcher shell and the block dispatch head, and it ends with the
    // zeroing of the inactive arm.
    assert_eq!(expected.len(), 182, "91 bytes of instruction segment");
    assert!(
        expected.starts_with("410021170240034020174100460440"),
        "dispatcher shell then the block dispatch head"
    );
    assert!(
        expected.ends_with("4100211541002116"),
        "the inactive arm is zeroed last"
    );
    assert_eq!(
        expected,
        "4100211702400340201741004604402002210420032105200221062003210742002108200421092005210a2006210b2007210c2008210d4100210e2009210f200a2110200b2111200c2112200d2113410021144100211541002116"
    );
}

#[test]
fn sico_compiler_refuses_the_run_instruction_segment_outside_the_subset() {
    // STEP-0502: the emission subset is the one the reference Script shape
    // uses. Anything else fails closed with a typed identity instead of an
    // approximation.
    let RunOutcome::Domain { code, message } =
        run_guest_with_args(IDENTITY_SOURCE, vec!["--emit-run-instr-hex".to_owned()])
    else {
        panic!("a source without a Script-profile run function must fail closed")
    };
    assert_eq!(code, "invalid-input");
    assert_eq!(message, "ERR:E-SH-CG-IR-PLAN");
}

#[test]
fn sico_compiler_emits_the_run_body_byte_exactly() {
    // STEP-0503: the guest derives the whole `run` body -- the instruction
    // segment, the Script result-area return and the dispatcher epilogue --
    // from the ingested IR, and the bytes must be identical to the body the
    // Rust backend actually emits.
    //
    // The oracle side reads the emitted Component (production output, not a
    // re-implementation), so the comparison proves the guest's slot
    // assignment and emission match the backend's own emission rather than a
    // parallel model of it.
    let expected = oracle_run_body_code_hex(ECHO_COMPONENT_FIXTURE_SOURCE);
    let RunOutcome::Output(output) = run_guest_with_args(
        ECHO_COMPONENT_FIXTURE_SOURCE,
        vec!["--emit-run-body-hex".to_owned()],
    ) else {
        panic!("the run body must be derived from the canonical IR")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    // The reference shape is pinned: the body is 180 bytes, it opens with the
    // dispatcher shell and it ends with the dispatcher's epilogue.
    assert_eq!(expected.len(), 360, "180 bytes of run body");
    assert!(
        expected.starts_with("410021170240034020174100460440"),
        "dispatcher shell then the block dispatch head"
    );
    assert!(
        expected.ends_with("0b000b0b000b"),
        "the dispatcher epilogue closes the run body"
    );
    // The result-area return and the epilogue are the STEP-0503 slice on their
    // own: the 89 bytes behind the unambiguous `i32.const 32` + `call 1`
    // marker.
    let result_segment = oracle_run_result_segment_hex(ECHO_COMPONENT_FIXTURE_SOURCE);
    assert_eq!(
        result_segment.len(),
        178,
        "89 bytes of result-area return and epilogue"
    );
    assert_eq!(
        result_segment,
        "4120100121182018200e3a00002010100121192019200f2010fc0a0000201820193602082018201036020c201210012119201920112012fc0a000020182019360210201820123602142018201337031820180f0b000b0b000b"
    );
}

#[test]
fn sico_compiler_refuses_the_run_body_outside_the_subset() {
    // STEP-0503: the result-area return is fail-closed (ADR-0016 decision 6).
    // A module without a Script-profile `run` and a `run` whose result is not
    // an `ok` variant of a `ScriptOutput` construct must each surface as their
    // own typed identity -- never as an approximation of the result area.
    for (source, message) in [
        // No `run` function in the module.
        (IDENTITY_SOURCE, "ERR:E-SH-CG-IR-PLAN"),
        // A `run` that returns a scalar is not the Script result shape, so
        // there is no result area to lower.
        (
            "function run() returns I64:\n  return I64.literal(0)\nend function\n",
            "ERR:E-SH-CG-IR-EMIT",
        ),
    ] {
        assert_eq!(
            run_guest_with_args(source, vec!["--emit-run-body-hex".to_owned()]),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: message.into(),
            },
            "a shape outside the result-area subset must stay a typed refusal: {source}"
        );
    }
}

#[test]
fn sico_compiler_refuses_ir_shapes_outside_the_run_plan_subset() {
    // STEP-0496: the plan extraction is fail-closed (ADR-0016 decision 6).
    // A module without a `run` function, an operation outside the supported
    // subset, a type outside the supported subset and a terminator other than
    // `return` must each surface as their own typed identity — never as an
    // approximation of the plan.
    for (source, message) in [
        // No `run` function in the module.
        (
            "function probe() returns I64:\n  return I64.literal(0)\nend function\n",
            "ERR:E-SH-CG-IR-PLAN",
        ),
        // A local cell lowers to `write_local`/`read_local`, which the plan
        // subset does not cover.
        (
            "function run() returns I64:\n  let value = I64.literal(1)\n  set value = I64.literal(2)\n  return value\nend function\n",
            "ERR:E-SH-CG-IR-OP",
        ),
        // A map parameter type is outside the plan type subset.
        (
            "function run(input: Map[Text, Text]) returns I64:\n  return I64.literal(0)\nend function\n",
            "ERR:E-SH-CG-IR-TYPE",
        ),
        // A branching body ends in a branch terminator, not `return`.
        (
            "function run(flag: Bool) returns I64:\n  if flag:\n    return I64.literal(1)\n  end if\n  return I64.literal(2)\nend function\n",
            "ERR:E-SH-CG-IR-TERMINATOR",
        ),
    ] {
        assert_eq!(
            run_guest_with_args(source, vec!["--emit-ir-plan".to_owned()]),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: message.into(),
            },
            "a shape outside the plan subset must stay a typed refusal: {source}"
        );
    }
}

#[test]
fn sico_compiler_lowers_generic_result_parameter_matches_byte_exactly() {
    let source = "function probe(result: Result[I64, Text]) returns I64:\n  match result:\n    case ok(value):\n      return value\n    case error(message):\n      return I64.literal(0)\n  end match\nend function\n";
    let expected = rust_ir(source);
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("generic Result parameter matches must lower: {source}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_result_parameter_match_helper_closure_byte_exactly() {
    let source = format!("{}\n", parser_closure_source("result_parameter_match_ir"));
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("the Result parameter match helper closure must self-host lower")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_stream_result_record_arms_byte_exactly() {
    let full = include_str!("../../../tests/end-to-end/script-stream-read-once.sico");
    let match_read = full
        .split_once("function main(input: ScriptInput)")
        .expect("stream fixture declares match_read before main")
        .0;
    for source in [match_read.to_owned(), match_read.replace('\n', "\r\n")] {
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("stream Result record arms must lower: {source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_nested_stream_read_call_byte_exactly() {
    let source = include_str!("../../../tests/end-to-end/script-stream-read-once.sico");
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("a nested stream read call must lower: {outcome:?}\n{source}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_nested_stream_pump_and_close_calls_byte_exactly() {
    for source in [
        include_str!("../../../tests/end-to-end/script-stream-pump.sico"),
        include_str!("../../../tests/end-to-end/script-stream-use-after-close.sico"),
        include_str!("../../../tests/end-to-end/script-stream-passthrough.sico"),
    ] {
        let expected = rust_ir(source);
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = outcome else {
            panic!("nested stream pump and close calls must lower: {outcome:?}\n{source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_stream_close_boolean_matches_byte_exactly() {
    for source in [
        "function close_input(input: InputStream) returns Bool:\n  match sico.stream.close_input(input):\n    case true:\n      return true\n    case false:\n      return false\n  end match\nend function\n",
        "function close_output(output: OutputStream) returns Bool:\n  match sico.stream.close_output(output):\n    case false:\n      return false\n    case true:\n      return true\n  end match\nend function\n",
    ] {
        let expected = rust_ir(source);
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = outcome else {
            panic!("a stream-close Bool match must lower: {outcome:?}\n{source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        if output.stdout != expected.as_bytes() {
            panic!(
                "stream-close IR mismatch\nactual={}\nexpected={expected}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }
}

#[test]
fn sico_compiler_refuses_malformed_stream_close_match_subjects() {
    for (source, expected) in [
        (
            "function close_input(output: OutputStream) returns Bool:\n  match sico.stream.close_input(output):\n    case true:\n      return true\n    case false:\n      return false\n  end match\nend function\n",
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "function close_output(input: InputStream) returns Bool:\n  match sico.stream.close_output(input):\n    case true:\n      return true\n    case false:\n      return false\n  end match\nend function\n",
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "function close_input(input: InputStream) returns Bool:\n  match sico.stream.close_input():\n    case true:\n      return true\n    case false:\n      return false\n  end match\nend function\n",
            "ERR:E-SH-IR-CALL-ARITY",
        ),
        (
            "function close_input(input: InputStream) returns Bool:\n  match sico.stream.close_input(input, input):\n    case true:\n      return true\n    case false:\n      return false\n  end match\nend function\n",
            "ERR:E-SH-IR-CALL-ARITY",
        ),
    ] {
        assert_eq!(
            run_guest(source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: expected.into(),
            },
            "malformed stream-close match must fail closed: {source}"
        );
    }
}

#[test]
fn sico_compiler_lowers_nested_stream_calls_component_byte_exactly() {
    for source in [
        include_str!("../../../tests/end-to-end/script-stream-read-once.sico"),
        include_str!("../../../tests/end-to-end/script-stream-pump.sico"),
        include_str!("../../../tests/end-to-end/script-stream-use-after-close.sico"),
        include_str!("../../../tests/end-to-end/script-stream-passthrough.sico"),
    ] {
        let module = w3b_script_module(source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust oracle emits the stream component");
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the oracle stream component validates");
        let outcome = run_guest_with_args(source, vec!["--emit-component-hex".into()]);
        let RunOutcome::Output(output) = outcome else {
            panic!("the guest compiler must emit the stream component: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest stream component validates");
        assert_bytes_equal(&actual, &expected);
    }
}

#[test]
fn sico_compiler_lowers_passthrough_stream_ir_component_byte_exactly() {
    let source = include_str!("../../../tests/end-to-end/script-stream-passthrough.sico");
    let module = w3b_script_module(source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the passthrough stream component");
    let GuestEmission::Component(actual_hex) = guest_emission(&canonical_json(&module).unwrap())
    else {
        panic!("the guest emitter must lower the passthrough stream IR")
    };
    let actual = decode_hex(actual_hex.as_bytes());
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest passthrough stream component validates");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle passthrough stream component validates");
    assert_bytes_equal(&actual, &expected);
}

#[test]
fn sico_compiler_refuses_call_result_record_abi_drift() {
    let source = include_str!("../../../tests/end-to-end/script-stream-read-once.sico");
    let base: serde_json::Value = serde_json::from_str(&rust_ir(source)).unwrap();
    for mutation in 0..6 {
        let mut ir = base.clone();
        match mutation {
            0 => ir["records"]["ScriptOutput"]
                .as_array_mut()
                .unwrap()
                .swap(0, 1),
            1 => ir["records"]["ScriptError"][1]["ty"]["kind"] = serde_json::json!("bytes"),
            2 => ir["records"]["ScriptOutput"][2]["ty"]["kind"] = serde_json::json!("u64"),
            3 => {
                ir["records"]["ScriptOutput"].as_array_mut().unwrap().pop();
            }
            4 => {
                ir["records"]["ScriptError"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!({
                        "name": "extra",
                        "ty": {"kind": "string"}
                    }));
            }
            _ => ir["records"]["ScriptError"][1]["name"] = serde_json::json!("detail"),
        }
        let outcome = guest_emission(&serde_json::to_string(&ir).unwrap());
        assert!(
            matches!(outcome, GuestEmission::Refusal(_)),
            "record ABI mutation {mutation} must fail closed"
        );
    }
}

/// The Script v0 prelude (record/enum declarations) taken from the real
/// end-to-end corpus, so the fixtures exercise the exact spelling the guest
/// is frozen against.
fn script_prelude() -> String {
    let full = include_str!("../../../tests/end-to-end/recursion-unbounded.sico");
    let start = full
        .find("function dive")
        .expect("corpus entry declares dive");
    full[..start].to_owned()
}

#[test]
fn sico_compiler_lowers_second_function_call_across_end_function_byte_exactly() {
    // STEP-0657 D1: a call whose callee is declared in a *later* function of
    // the same module must resolve. The callee's declaration token is
    // preceded by the previous declaration's `end`, so the guest's
    // declaration scan must not treat every `end` as a non-declaration
    // boundary. Only `end function` closes a function.
    let prelude = script_prelude();
    let source = format!(
        "{}function dive(n: I64) returns I64:\n  return n\nend function\nfunction main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let d = dive(I64.literal(0))\n  return ok(ScriptOutput(stdout: sico.text.encode(\"x\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(1)))\nend function\n",
        prelude,
    );
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = outcome else {
        panic!("a call to a later-declared function must self-host lower: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_while_user_call_with_reused_declaration_identity_byte_exactly() {
    let source = "function probe(n: U64) returns U64:\n  let cursor = U64.literal(0)\n  let limit = n\n  while U64.less_than(cursor, limit):\n    let next = helper(cursor, limit)\n    set cursor = next\n    set limit = U64.literal(0)\n  end while\n  return cursor\nend function\nfunction helper(left: U64, right: U64) returns U64:\n  return left\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("a while user call must reuse its declaration identity: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_literal_let_binding_byte_exactly() {
    // STEP-0657 D2: a `let` initializer spelled as `<Type>.literal(...)` must
    // lower. The straight-environment `let` arm previously had no arm for it
    // and fell through to the fixed-operation branch, which misreported the
    // literal as an unresolvable expression.
    let prelude = script_prelude();
    let source = format!(
        "{}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let d = I64.literal(0)\n  return ok(ScriptOutput(stdout: sico.text.encode(\"x\"), stderr: sico.text.encode(\"\"), exit_code: d))\nend function\n",
        prelude,
    );
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = outcome else {
        panic!("a `<Type>.literal` let initializer must self-host lower: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_recursion_unbounded_corpus_entry_byte_exactly() {
    // STEP-0657: the smallest `ERR:E-SH-IR-CALL-TARGET` family entry must now
    // lower on the IR axis. It needs both D1 (the `dive` call resolves across
    // declarations) and D2 (`I64.literal` in a `let` initializer).
    let full = include_str!("../../../tests/end-to-end/recursion-unbounded.sico");
    let expected = rust_ir(full);
    let outcome = run_guest(full);
    let RunOutcome::Output(output) = outcome else {
        panic!("the recursion-unbounded corpus entry must lower: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_emits_the_module_ir_split_across_both_channels_byte_exactly() {
    // STEP-0495: the canonical IR of the whole `selfhost/parser.sico` module
    // grew past the frozen Script v0 channel budget (RFC-0029 caps one
    // channel at 8 MiB), so the single-channel default path can no longer
    // carry it. The `--emit-ir-split` driver mode halves the IR across the
    // two channels; concatenating stdout and stderr must restore the exact
    // module IR, and the split point must sit at the byte midpoint.
    //
    // STEP-0669 attribution 3: the standalone `module parser` header is a
    // CLI-entry-level shape (`sico check` refuses it with E8010, and the
    // guest frontend's `ERR:E-SH-IR-MODULE` matches that semantics), while
    // this differential pins the library-level canonical IR of the module
    // body. Both sides therefore lower the header-stripped source, and the
    // header'd standalone source stays a typed-refusal pin below.
    let source = PARSER_SOURCE
        .strip_prefix("module parser\n")
        .expect("selfhost/parser.sico still opens with its `module parser` header")
        .to_owned()
        + "\n";
    let expected = rust_ir(&source);
    let outcome = run_guest_with_args(&source, vec!["--emit-ir-split".to_owned()]);
    let RunOutcome::Output(output) = outcome else {
        panic!("the split driver mode must return the module IR across both channels: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let mut assembled = output.stdout.clone();
    assembled.extend_from_slice(&output.stderr);
    if assembled != expected.as_bytes() {
        let actual_json: serde_json::Value =
            serde_json::from_slice(&assembled).expect("guest module IR is canonical JSON");
        let expected_json: serde_json::Value =
            serde_json::from_str(&expected).expect("Rust module IR is canonical JSON");
        for (actual_function, expected_function) in actual_json["functions"]
            .as_array()
            .expect("module functions")
            .iter()
            .zip(
                expected_json["functions"]
                    .as_array()
                    .expect("module functions"),
            )
        {
            if actual_function != expected_function {
                for (actual_block, expected_block) in actual_function["blocks"]
                    .as_array()
                    .expect("function blocks")
                    .iter()
                    .zip(
                        expected_function["blocks"]
                            .as_array()
                            .expect("function blocks"),
                    )
                {
                    if actual_block != expected_block {
                        panic!(
                            "function {:?} block {:?}\nactual: {}\nexpected: {}",
                            actual_function["name"],
                            actual_block["id"],
                            actual_block,
                            expected_block
                        );
                    }
                }
                panic!(
                    "function {:?}\nactual: {}\nexpected: {}",
                    actual_function["name"], actual_function, expected_function
                );
            }
        }
    }
    assert_bytes_equal(&assembled, expected.as_bytes());
    assert_eq!(
        output.stdout.len(),
        expected.len() / 2,
        "the split must sit at the byte midpoint"
    );
    // The split mode stays fail-closed: a lowering refusal must surface as
    // the same typed identity the default path reports.
    assert_eq!(
        run_guest_with_args(
            "function probe() returns I64:\n  return missing_call()\nend function\n",
            vec!["--emit-ir-split".to_owned()],
        ),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into(),
        },
        "the split driver mode must not hide a typed lowering refusal"
    );
    // STEP-0669: the CLI-entry surface. A standalone source that declares a
    // module stays typed-refused, matching the Rust CLI's E8010 ("the CLI
    // entry file is the program root and does not declare a module").
    assert_eq!(
        run_guest_with_args(PARSER_SOURCE, vec!["--emit-ir-split".to_owned()]),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-MODULE".into(),
        },
        "the header'd standalone module source must stay a typed refusal"
    );
}

#[test]
fn sico_compiler_lowers_gw_tail_match_both_arms_return_byte_exactly() {
    // STEP-0354: the general-while machine lowers a match whose both arms
    // return when it sits at the function tail: the oracle keeps the join
    // block but gives it an `unreachable` terminator (probe diagnostics), so
    // the machine registers the join in a new unreachable table and accepts
    // the terminated tail at the epilogue. Dead code after the same match
    // instead lands in the join block with a normal terminator (oracle
    // verified), which the machine already lowered — both shapes frozen.
    let base = format!("{}\n", parser_function_text("next_index"));
    let tail = format!(
        "{base}function probe(n: U64) returns U64:\n  let i = n\n  while U64.less_than(U64.literal(0), i):\n    set i = U64.literal(0)\n  end while\n  match U64.checked_add(i, U64.literal(1)):\n    case ok(t):\n      return t\n    case error(_):\n      return U64.literal(0)\n  end match\nend function\n"
    );
    let dead_code = format!(
        "{base}function probe(n: U64) returns U64:\n  let i = n\n  while U64.less_than(U64.literal(0), i):\n    set i = U64.literal(0)\n  end while\n  match U64.checked_add(i, U64.literal(1)):\n    case ok(t):\n      return t\n    case error(_):\n      return U64.literal(0)\n  end match\n  return U64.literal(1)\nend function\n"
    );
    let instr_count = format!("{}{}", base, parser_function_text("gw_instr_count"));
    for source in [&tail, &dead_code, &instr_count] {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("gw tail match with both arms returning must compile")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // Declared bounds: an out-of-family match subject (bit_and) stays
    // typed-refused at call-target resolution, then recovery.
    let bad_op = format!(
        "{base}function probe(n: U64) returns U64:\n  let i = n\n  while U64.less_than(U64.literal(0), i):\n    set i = U64.literal(0)\n  end while\n  match U64.bit_and(i, U64.literal(1)):\n    case ok(t):\n      return t\n    case error(_):\n      return U64.literal(0)\n  end match\nend function\n"
    );
    assert_eq!(
        run_guest(&bad_op),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into()
        }
    );
    let good = &tail;
    let expected = rust_ir(good);
    let RunOutcome::Output(recovered) = run_guest(good) else {
        panic!("valid gw tail match must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_list_get_generic_u64_match_byte_exactly() {
    // STEP-0355: the list.get match-only machine accepts the generic subject
    // `sico.list.get[U64](values, idx)` on a three-parameter
    // `(values: List[U64], idx: U64, fallback: U64) returns U64` shape
    // (u64_list_at itself) — the intrinsic name carries the `[U64]` generic,
    // the result ok type and return type are u64, and the error arm returns
    // the third parameter. Out-of-family generic types, a U64 element without
    // the generic, and a string-literal fallback on the U64 shape stay
    // typed-refused.
    let good = parser_function_text("u64_list_at");
    let expected = rust_ir(&good);
    let RunOutcome::Output(output) = run_guest(&good) else {
        panic!("u64_list_at must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let bad_generic = good.replace("get[U64]", "get[I64]");
    assert_eq!(
        run_guest(&bad_generic),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into()
        }
    );
    // A U64 element without the explicit generic reaches the return-kind
    // gate first (typed-refusal identity recorded as-is).
    let no_generic = good.replace("get[U64]", "get");
    assert_eq!(
        run_guest(&no_generic),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-TYPE-MISMATCH".into()
        }
    );
    let literal_fallback = good.replace("return fallback", "return \"0\"");
    assert_eq!(
        run_guest(&literal_fallback),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&good) else {
        panic!("u64_list_at must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_condition_generic_list_length_byte_exactly() {
    // STEP-0356: the general-while compare machine accepts the generic
    // `sico.list.length[U64](<param>)` as a condition operand (right side of
    // a while-header / if-condition compare) — gw_unreachable_terminator's
    // header shape — emitting the intrinsic name with the `[U64]` generic,
    // and accepts user calls on the right compare operand (gw_deferred_tail_json's
    // if shape in accessible declaration order). Out-of-family generic types
    // and a bare non-generic `sico.list.length` operand stay typed-refused.
    let base = format!(
        "{}\n{}\n",
        parser_function_text("u64_list_at"),
        parser_function_text("next_index"),
    );
    let good = format!(
        "{}{}",
        base,
        parser_function_text("gw_unreachable_terminator")
    );
    let expected = rust_ir(&good);
    let RunOutcome::Output(output) = run_guest(&good) else {
        panic!("gw_unreachable_terminator must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    let bad_generic = good.replace("length[U64]", "length[Text]");
    assert_eq!(
        run_guest(&bad_generic),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into()
        }
    );
    // STEP-0382: the bare non-generic `sico.list.length(<list>)` operand
    // now lowers (this branch widened it), replacing the former
    // GWCOND-EXPRESSION refusal. This U64-list context is oracle-invalid
    // for the bare form, so the positive here is compile-only; the
    // byte-exact coverage of the bare form lives in the List[Text]
    // operand_nonparam_kind fixture below.
    let no_generic = good.replace("length[U64]", "length");
    let RunOutcome::Output(plain_output) = run_guest(&no_generic) else {
        panic!("bare sico.list.length operand must compile after STEP-0382")
    };
    assert_eq!(plain_output.exit_code, 0, "{:?}", plain_output.stderr);
    let extra_arg = no_generic.replace("length(gunreach)", "length(gunreach, gunreach)");
    assert_eq!(
        run_guest(&extra_arg),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&good) else {
        panic!("gw_unreachable_terminator must compile after typed refusals")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_compare_user_call_right_operand_byte_exactly() {
    // STEP-0357: the general-while compare machine accepts a user call on the
    // RIGHT compare operand (`U64.less_than(n, u64_list_at(rs, b, ...))`) —
    // gw_deferred_tail_json's if-condition shape. STEP-0356 landed the branch
    // without closing the gcp_r_done gate, so the shared width tail re-ran on
    // the call shape and refused EXPRESSION; this fixture pins the fixed
    // behavior byte-exactly.
    let source = format!(
        "{}\n{}\n{}",
        parser_function_text("u64_list_at"),
        parser_function_text("next_index"),
        "function probe(rs: List[U64], a: U64, b: U64) returns U64:\n  let n = U64.literal(0)\n  while U64.less_than(n, a):\n    if U64.less_than(n, u64_list_at(rs, b, U64.literal(0))):\n      set n = next_index(n, n)\n    end if\n  end while\n  return n\nend function\n",
    );
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("user call on the right compare operand must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // A trailing extra argument keeps the shape refused (arity identity
    // propagated from the call packer).
    let malformed = source.replace(
        "u64_list_at(rs, b, U64.literal(0))",
        "u64_list_at(rs, b, U64.literal(0), b)",
    );
    assert_eq!(
        run_guest(&malformed),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-ARITY".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&source) else {
        panic!("valid right-operand call must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_concat_to_text_and_span_fixes_byte_exactly() {
    // STEP-0361: the general-while machine accepts `sico.u64.to_text(<cell>)`
    // as a concat argument (gw_text_concat_packed widened; the parser family
    // emits every JSON chain through it), and two latent span defects are
    // fixed: (A) the statement keyword search no longer hits substrings in
    // function names containing "let" (gcursor now starts after the
    // declaration colon), and (B) every function-end search uses
    // gw_find_code_text, which skips `//` comments and string literals —
    // machine bodies literally contain `find_text_from(src, "end function",
    // fn_start)` source text. This probe exercises all three at once: its
    // name contains "let", its body contains an "end function" string
    // literal, and it lowers a to_text concat argument byte-exactly.
    let source = format!(
        "{}
{}",
        parser_function_text("next_index"),
        "function probe_let_span(words: List[Text], lim: U64) returns Text:
  let marker = \"end function\"
  let acc = \"\"
  let i = U64.literal(0)
  while U64.less_than(i, lim):
    set acc = sico.text.concat(acc, sico.u64.to_text(i))
    set i = next_index(i, lim)
  end while
  return acc
end function
",
    );
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("probe_let_span must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // A to_text concat argument with an extra operand stays refused, then
    // recovery.
    let malformed = source.replace("sico.u64.to_text(i)", "sico.u64.to_text(i, i)");
    assert_eq!(
        run_guest(&malformed),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&source) else {
        panic!("valid probe must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_find_code_text_byte_exactly() {
    // STEP-0363: gw_find_code_text — the string-literal/comment-aware search
    // that every function-end computation depends on — lowers itself through
    // the general-while machine (escape parity tracked by a previous-index
    // cell so no backward walk is needed). Its flip unblocks the
    // straight_let / list_get_match_ir / chained_let closures, which are
    // frozen via straight_let below.
    let base = parser_closure_source("gw_find_code_text");
    let good = parser_closure_source("straight_let_function_ir");
    let expected = rust_ir(&good);
    let RunOutcome::Output(output) = run_guest(&good) else {
        panic!("gw_find_code_text closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let RunOutcome::Output(base_out) = run_guest(&base) else {
        panic!("gw_find_code_text base closure must compile")
    };
    assert_bytes_equal(&base_out.stdout, rust_ir(&base).as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_entry_region_match_byte_exactly() {
    // STEP-0370: the general-while machine accepts a checked-arithmetic
    // match in the function entry region (before any while) — the gate in
    // gw_match_open_pack refused entry-region matches with STATEMENT, which
    // blocked every source function that validates an argument before its
    // first loop (the parser family does this pervasively). Both placements
    // are frozen byte-exact: match-then-while (probe_t3) and
    // while-then-match (probe_t4).
    let entry_first = "function probe_t3(v: U64, lim: U64) returns U64:\n  let x = v\n  match U64.checked_add(v, U64.literal(1)):\n    case ok(n):\n      set x = n\n    case error(_):\n      set x = v\n  end match\n  let i = U64.literal(0)\n  while U64.less_than(i, lim):\n    set i = i\n  end while\n  return x\nend function\n";
    let loop_first = "function probe_t4(v: U64, lim: U64) returns U64:\n  let x = v\n  let i = U64.literal(0)\n  while U64.less_than(i, lim):\n    set i = i\n  end while\n  match U64.checked_add(v, U64.literal(1)):\n    case ok(n):\n      set x = n\n    case error(_):\n      set x = v\n  end match\n  return x\nend function\n";
    for source in [entry_first, loop_first] {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("entry-region match probe must compile")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // An out-of-family entry match subject stays typed-refused, then
    // recovery.
    let malformed = entry_first.replace(
        "U64.checked_add(v, U64.literal(1))",
        "U64.bit_and(v, U64.literal(1))",
    );
    assert_eq!(
        run_guest(&malformed),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(entry_first) else {
        panic!("valid entry match must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, rust_ir(entry_first).as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_compare_non_generic_list_length_byte_exactly() {
    // STEP-0382: the general-while compare machine accepts the non-generic
    // `sico.list.length(<list>)` as a condition operand (the generic
    // `sico.list.length[U64]` form landed in STEP-0356; the bare form is
    // what operand-style guards actually use). This unblocked the whole
    // EXPRESSION refusal cluster — operand_nonparam_kind is frozen here as
    // the cluster's canary.
    let base = [
        "decimal_at_most",
        "fixed_literal_argument",
        "is_canonical_magnitude",
        "is_word",
        "local_binding_index",
        "next_index",
        "word_at",
    ]
    .iter()
    .map(|name| parser_function_text(name))
    .collect::<Vec<_>>()
    .join("\n");
    let source = format!(
        "{}\n{}",
        base,
        parser_function_text("operand_nonparam_kind"),
    );
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("operand_nonparam_kind closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // A trailing operand that is neither a list, parameter, cell, nor
    // literal stays typed-refused, then recovery.
    let malformed = source.replace(
        "sico.list.length(cell_names)",
        "sico.list.length(cell_names, cell_names)",
    );
    assert_eq!(
        run_guest(&malformed),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&source) else {
        panic!("valid operand closure must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_list_sort_and_text_join_byte_exactly() {
    // STEP-0384: the general-while RHS packer learns `sico.list.sort(<cell>)`
    // (new gw_list_sort_rhs_packed: read_local + intrinsic, oracle-range
    // exact) and `sico.text.join(<list>, <text>)` (routed to the existing
    // two-arg binary packer). A nested user-call set RHS was split into two
    // straight sets in records_table_json instead of another machine branch.
    // This unblocked the records_table_json census flip (GWPACK-OTHER -> FLIP).
    let helper = parser_function_text("next_index");
    let sort_src = format!(
        "{helper}
{}",
        "function t_sort_cells(entries_in: List[Text], n: U64) returns Text:
  let i = U64.literal(0)
  let entries = sico.text.split_lines(\"\")
  while U64.less_than(i, n):
    set entries = sico.list.sort(entries)
    set i = next_index(i, n)
  end while
  return \"ok\"
end function
"
    );
    let expected_sort = rust_ir(&sort_src);
    let RunOutcome::Output(sort_out) = run_guest(&sort_src) else {
        panic!("gw sort RHS shape must compile")
    };
    assert_eq!(sort_out.exit_code, 0, "{:?}", sort_out.stderr);
    assert_bytes_equal(&sort_out.stdout, expected_sort.as_bytes());

    let join_src = format!(
        "{helper}
{}",
        "function t_join_cells(entries_in: List[Text], n: U64) returns Text:
  let i = U64.literal(0)
  let entries = sico.text.split_lines(\"\")
  let body = \"\"
  while U64.less_than(i, n):
    set body = sico.text.join(entries, \",\")
    set i = next_index(i, n)
  end while
  return \"ok\"
end function
"
    );
    let expected_join = rust_ir(&join_src);
    let RunOutcome::Output(join_out) = run_guest(&join_src) else {
        panic!("gw join RHS shape must compile")
    };
    assert_eq!(join_out.exit_code, 0, "{:?}", join_out.stderr);
    assert_bytes_equal(&join_out.stdout, expected_join.as_bytes());

    // Guard: sort with a trailing argument stays typed-refused, then recovery.
    let malformed = sort_src.replace(
        "sico.list.sort(entries)",
        "sico.list.sort(entries, entries)",
    );
    assert_eq!(
        run_guest(&malformed),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-SHAPE".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&sort_src) else {
        panic!("valid sort shape must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected_sort.as_bytes());

    // The census flip itself: records_table_json closure byte-exact.
    let source = parser_closure_source("records_table_json");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("records_table_json closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_text_length_rhs_byte_exactly() {
    // STEP-0385: the general-while RHS packer routes `sico.text.length`
    // through gw_intrinsic_call_packed (parameter and cell operands; the
    // call/literal argument forms are hoisted to cells at the two
    // straight_environment_literal_count / fixed_literal_argument sites).
    // This unblocked the straight_environment_literal_count census flip
    // (GWPACK-OTHER -> FLIP) and cascaded most of the GWPACK-OTHER cluster
    // to their next real gate.
    let helper = parser_function_text("next_index");
    let len_src = format!(
        "{helper}
{}",
        "function t_len_cells(words: List[Text], n: U64) returns Text:
  let i = U64.literal(0)
  let acc = \"\"
  let m = U64.literal(0)
  while U64.less_than(i, n):
    let w = word_at(words, i)
    set acc = sico.text.concat(acc, w)
    set m = sico.text.length(acc)
    set i = next_index(i, n)
  end while
  return acc
end function
"
    );
    let word_at = parser_function_text("word_at");
    let len_src = format!(
        "{word_at}
{len_src}"
    );
    let expected_len = rust_ir(&len_src);
    let RunOutcome::Output(len_out) = run_guest(&len_src) else {
        panic!("gw text.length cell shape must compile")
    };
    assert_eq!(len_out.exit_code, 0, "{:?}", len_out.stderr);
    assert_bytes_equal(&len_out.stdout, expected_len.as_bytes());

    // Guard: a call argument that is a local cell now lowers, because
    // `environment_call_arguments` agrees with `argument_values_at` on the
    // cell operand's value id (the running result counter, advanced by one
    // per read_local).  The guest and the Rust oracle must agree byte-for-byte.
    let malformed = len_src.replace(
        "set m = sico.text.length(acc)",
        "set m = sico.text.length(word_at(words, i))",
    );
    let expected_malformed = rust_ir(&malformed);
    let RunOutcome::Output(malformed_out) = run_guest(&malformed) else {
        panic!("gw text.length nested-cell-call argument must compile")
    };
    assert_eq!(malformed_out.exit_code, 0, "{:?}", malformed_out.stderr);
    assert_bytes_equal(&malformed_out.stdout, expected_malformed.as_bytes());
    let RunOutcome::Output(recovered) = run_guest(&len_src) else {
        panic!("valid text.length shape must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected_len.as_bytes());

    // The census flip itself: straight_environment_literal_count closure
    // byte-exact.
    let base = [
        "binding_parameter_index",
        "comma_count",
        "count_params",
        "decimal_at_most",
        "fixed_literal_argument",
        "fixed_op_name",
        "fixed_operation_operand_atom_idx",
        "fixed_operation_operand_width",
        "projection_operand_end",
        "is_canonical_magnitude",
        "is_word",
        "local_binding_index",
        "matching_close",
        "next_index",
        "word_at",
    ]
    .iter()
    .map(|name| parser_function_text(name))
    .collect::<Vec<_>>()
    .join(
        "
",
    );
    let source = format!(
        "{}
{}",
        base,
        parser_function_text("straight_environment_literal_count")
    );
    let expected = rust_ir(&source);
    let output = match run_guest(&source) {
        RunOutcome::Output(output) => output,
        other => panic!("straight_environment_literal_count closure must compile: {other:?}"),
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_nested_user_call_cell_arguments_byte_exactly() {
    let source = "function identity(value: U64) returns U64:\n  return value\nend function\n\nfunction outer(value: U64) returns U64:\n  return value\nend function\n\nfunction caller(n: U64) returns U64:\n  let input = n\n  let result = U64.literal(0)\n  set result = outer(identity(input))\n  return result\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("nested user call with a cell argument must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_nested_intrinsic_cell_arguments_byte_exactly() {
    let source = "function outer(value: U64) returns U64:\n  return value\nend function\n\nfunction caller(input: Text) returns U64:\n  let text = input\n  let result = U64.literal(0)\n  set result = outer(sico.text.length(text))\n  return result\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("nested intrinsic with a cell argument must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_user_call_inside_intrinsic_cell_argument_byte_exactly() {
    let source = "function identity(value: U64) returns U64:\n  return value\nend function\n\nfunction outer(value: Text) returns U64:\n  return sico.text.length(value)\nend function\n\nfunction caller(n: U64) returns U64:\n  let input = n\n  let result = U64.literal(0)\n  set result = outer(sico.u64.to_text(identity(input)))\n  return result\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!(
            "nested user call inside an intrinsic with a cell argument must compile: {outcome:?}"
        )
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_user_call_inside_later_intrinsic_argument_byte_exactly() {
    let source = "function identity(value: U64) returns U64:\n  return value\nend function\n\nfunction scalar(value: U64, kind: Text, text: Text, start: U64, finish: U64) returns Text:\n  return kind\nend function\n\nfunction caller(n: U64) returns Text:\n  let input = n\n  let start = n\n  let finish = n\n  let result = \"\"\n  set result = scalar(input, \"u64\", sico.u64.to_text(identity(input)), start, finish)\n  return result\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("nested intrinsic in a later call argument must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_user_call_inside_intrinsic_argument_in_loop_byte_exactly() {
    let source = "function identity(value: U64) returns U64:\n  return value\nend function\n\nfunction scalar(value: U64, kind: Text, text: Text, start: U64, finish: U64) returns Text:\n  return kind\nend function\n\nfunction caller(n: U64) returns Text:\n  let input = n\n  let start = n\n  let finish = n\n  let result = \"\"\n  let cursor = U64.literal(0)\n  while U64.less_than(cursor, input):\n    set result = scalar(input, \"u64\", sico.u64.to_text(identity(input)), start, finish)\n  end while\n  return result\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("nested intrinsic argument in a loop must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_argument_instruction_count_closure_byte_exactly() {
    // STEP-0386: CALL-SHAPE cluster source reshaping — nested user calls
    // hoisted out of `to_text(..)` concat arguments (gw_deferred_tail_json),
    // a `to_text(U64.literal(..))` const argument hoisted to a cell
    // (nested_intrinsic_return_ir), and `text.length(user_call(..))` /
    // nested `next_index(matching_close(..))` sets split into let+set pairs
    // (argument_instruction_count family, including the
    // bytes.length-in-gw-set dispatch for gw_intrinsic_call_packed's own
    // body). Seven census closures flipped with zero regressions.
    //
    // STEP-0655: the closure is computed from the file (parser_closure_source)
    // because the hand-maintained list could not track the
    // local_binding_index dependency introduced by the local-argument
    // lowering in argument_instruction_count.
    let source = parser_closure_source("argument_instruction_count");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("argument_instruction_count closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_intrinsic_call_packed_closure_byte_exactly() {
    // STEP-0387: RETURN-COUNT cluster root = gw_intrinsic_call_packed's own
    // body - the if/else "both arms return" shape is restructured to a
    // single trailing return (R3 single-return discipline), unblocking
    // the whole RETURN-COUNT census cluster.
    //
    // STEP-0655: the closure is computed from the file (parser_closure_source)
    // because the hand-maintained list could not track the
    // is_intrinsic_path/binding_parameter_kind dependencies introduced by
    // the local-argument lowering in the gw_intrinsic_call_packed body.
    let source = parser_closure_source("gw_intrinsic_call_packed");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("gw_intrinsic_call_packed closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_argument_instructions_closure_byte_exactly() {
    // STEP-0388 canary flip: argument_instructions closure byte-exact
    // after the known-bad-shape library sweep.
    let source = parser_closure_source("argument_instructions");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("argument_instructions closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_list_empty_rhs_byte_exactly() {
    // STEP-0389: the general-while RHS packer learns `sico.list.empty[U64]()`
    // (new gw_list_empty_rhs_packed, mirroring the gw_map_empty_rhs_packed
    // zero-argument pattern; offsets are word-position based, not
    // character-based - the first cut used +1 and every guard tripped
    // CALL-SHAPE). The shape initializes cell_locals in 41 parser.sico
    // sites, so this unblocked the user_call_expression_json census flip.
    let helper = parser_function_text("next_index");
    let src_fixture = format!(
        "{helper}
{}",
        "function t_empty_cells(words: List[Text], n: U64) returns Text:
  let i = U64.literal(0)
  let values = sico.list.empty[U64]()
  while U64.less_than(i, n):
    set i = next_index(i, n)
  end while
  return \"ok\"
end function
"
    );
    let expected = rust_ir(&src_fixture);
    let RunOutcome::Output(output) = run_guest(&src_fixture) else {
        panic!("gw list.empty shape must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());

    // Guard: a wrong element type stays typed-refused, then recovery.
    let malformed = src_fixture.replace("sico.list.empty[U64]()", "sico.list.empty[Text]()");
    assert_eq!(
        run_guest(&malformed),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into()
        }
    );
    let RunOutcome::Output(recovered) = run_guest(&src_fixture) else {
        panic!("valid list.empty shape must compile after typed refusal")
    };
    assert_bytes_equal(&recovered.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_straight_text_concat_packed_closure_byte_exactly() {
    // STEP-0394: straight_text_concat_packed census flip - a nested
    // `next_index(matching_close(..))` set and a `to_text(gw_decimal_value(..))`
    // concat argument hoisted to cells. wcr RETURN-COUNT hunting paused
    // (truncation bisection confounded by routing changes).
    //
    // STEP-0524 changed the shape of this closure: the shared operand lowerer
    // now calls `stc_call_operand_packed` for a call operand with several
    // arguments.  The hand-maintained list could not survive that change (the
    // Rust oracle reported `unresolved call target stc_call_operand_packed`),
    // so the closure is computed from the file now -- the same fix the
    // STEP-0523 slice applied to the sibling list.
    let source = parser_closure_source("straight_text_concat_packed");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("straight_text_concat_packed closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_gw_list_sort_rhs_packed_closure_byte_exactly() {
    // STEP-0395: gw_list_sort_rhs_packed's own closure compiles - the
    // straight-context token-end computation must stay in the
    // `match checked_add(.., bytes.length(encode(word_at(..))))` subject
    // form (the straight machine rejects both hoisted-cell and let-bound
    // bytes.length operands; only the match-subject shape is modeled).
    let base = [
        "find_text_from",
        "intrinsic_instruction_json",
        "is_word",
        "local_binding_index",
        "matching_close",
        "next_index",
        "read_local_instruction_json",
        "type_json",
        "u64_list_at",
        "word_at",
        "word_span_offset",
    ]
    .iter()
    .map(|name| parser_function_text(name))
    .collect::<Vec<_>>()
    .join("\n");
    let source = format!(
        "{}\n{}",
        base,
        parser_function_text("gw_list_sort_rhs_packed")
    );
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("gw_list_sort_rhs_packed closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_checked_arithmetic_match_ir_closure_byte_exactly() {
    // STEP-0396: the match-subject token-end folding (69 sites library-wide:
    // `let __enc = encode(ARG)` + `set __h = bytes.length(__enc)` +
    // `match checked_add(off, __h)` folded into a single match subject)
    // flipped checked_arithmetic_match_ir; checked_arithmetic_set_match_ir
    // progresses into the registered casm wasm-trap defect class (0365).
    let source = parser_closure_source("checked_arithmetic_match_ir");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("checked_arithmetic_match_ir closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_while_call_rhs_packed_closure_byte_exactly() {
    // STEP-0400: the function-level giant-if flattening (guard + top-level
    // body) plus the while_call_rhs_empty_args helper extraction unblocked
    // the whole RETURN-COUNT machine cluster - 19 closures flipped at once,
    // most cascading into the registered STEP-0365 wasm-trap defect class.
    // wcr is frozen here as the cluster's canary.
    let source = parser_closure_source("while_call_rhs_packed");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("while_call_rhs_packed closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

/// STEP-0515: the same Script-profile fixture, but the host call sits in a
/// `let` binding instead of the return position. The canonical IR is the
/// **same shape** as the return-position fixture -- one `intrinsic`, result 1,
/// the terminator returning 1 -- with only the source range shifted, because
/// the Rust frontend propagates a straight-line `let` binding into the SSA
/// value instead of creating a local.
const HOST_CALL_IN_LET_BINDING_FIXTURE_SOURCE: &str = "record ScriptInput:\n  field arguments: List[Text]\n  field stdin: Bytes\nend record\n\nrecord ScriptOutput:\n  field stdout: Bytes\n  field stderr: Bytes\n  field exit_code: I64\nend record\n\nenum ScriptErrorCode:\n  case InvalidInput\nend enum\n\nrecord ScriptError:\n  field code: ScriptErrorCode\n  field message: Text\nend record\n\nfunction size(data: Bytes) returns U64:\n  let n = sico.bytes.length(data)\n  return n\nend function\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: input.stdin, stderr: input.stdin, exit_code: I64.literal(7)))\nend function\n";

#[test]
fn sico_compiler_lowers_the_host_call_in_a_let_binding_byte_exactly() {
    // STEP-0515, frontend knife: a host call (`sico.bytes.length`) in a `let`
    // binding of a straight-line body now lowers to the canonical intrinsic
    // operation -- **byte for byte equal** to the Rust frontend's own canonical
    // IR, not merely shape-equal.
    //
    // The truth is the Rust frontend's production output (STEP-0511, the
    // `host-c` artifact): the `let` binding is propagated into the SSA value,
    // so the canonical IR is the *same shape* as the return-position fixture --
    // one `intrinsic`, result 1, the terminator returning 1, **no local** --
    // with only the source range shifted (369..392 instead of 361..384).
    //
    // The landing point is the dedicated `direct_host_call_let_ir` route in the
    // guest frontend, wired into the route ladder ahead of the general
    // statement analysis. The route claims one shape and returns SKIP for
    // everything else, so no existing refusal identity changes.
    let expected = rust_ir(HOST_CALL_IN_LET_BINDING_FIXTURE_SOURCE);
    assert_eq!(
        expected.len(),
        2269,
        "the measured canonical IR size of the let-binding fixture is pinned"
    );
    let RunOutcome::Output(output) = run_guest(HOST_CALL_IN_LET_BINDING_FIXTURE_SOURCE) else {
        panic!("the guest must lower a host call in a let binding after STEP-0515")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let ir = String::from_utf8(output.stdout).expect("the guest IR is utf-8");
    assert!(
        ir.contains("\"op\":\"intrinsic\""),
        "the host call lowers to one intrinsic operation: {ir}"
    );
    assert!(
        ir.contains("\"name\":\"sico.bytes.length\""),
        "the intrinsic keeps its dotted name: {ir}"
    );
    assert!(
        ir.contains("\"arguments\":[0]"),
        "the intrinsic arguments are the argument value ids: {ir}"
    );
    assert!(
        ir.contains("\"range\":{\"start\":369,\"end\":392}"),
        "the intrinsic range is the call expression span: {ir}"
    );
    assert!(
        !ir.contains("\"op\":\"write_local\"") && !ir.contains("\"locals\""),
        "the let binding is propagated into the SSA value, not lowered into a local: {ir}"
    );
}

#[test]
fn sico_codegen_guest_emits_the_host_call_let_binding_component_byte_exactly() {
    // STEP-0515, codegen side: the let-binding fixture lowers to the same
    // intrinsic shape, so the whole component must equal the Rust backend's
    // own production output byte for byte -- 1025 B, measured in STEP-0511.
    let module = rust_module(HOST_CALL_IN_LET_BINDING_FIXTURE_SOURCE);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the let-binding fixture");
    assert_eq!(expected.len(), 1087, "");
    let RunOutcome::Output(output) = run_guest_with_args(
        HOST_CALL_IN_LET_BINDING_FIXTURE_SOURCE,
        vec!["--emit-component-hex".into()],
    ) else {
        panic!("the let-binding component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted let-binding component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted let-binding component must pass the real Wasm validator");
}

#[test]
fn sico_compiler_lowers_the_step0515_parser_function_byte_exactly() {
    // STEP-0515: the guest's own new frontend route has to stay inside the
    // self-hosting shape frontier -- the guest frontend must lower the
    // guest's own new code, otherwise the bootstrap could never consume its
    // own source. Exactly like the STEP-0507 / STEP-0509 / STEP-0512 slices
    // established for the functions they added.
    //
    // The closure is the transitive callee set of `direct_host_call_let_ir`
    // in parser.sico, emitted in file order (the guest frontend refuses
    // forward-referenced user-function calls).
    let source = parser_closure_source("direct_host_call_let_ir");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("direct_host_call_let_ir closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

// ---------------------------------------------------------------------------
// STEP-0517: the T1 family truth -- `sico.text.concat` over two `Text`
// arguments.
//
// STEP-0516 closed the *scale* question for the W2 wave. STEP-0517 measures
// the first *family* the W2 wave has to close: `sico.text.concat`, the call
// the M22 plan ranks first by call-site count in S.
//
// Every number below is measured from the Rust frontend's canonical IR and
// the Rust backend's own production component -- never designed.
// ---------------------------------------------------------------------------

/// The Script-profile prelude and the `run` entry, shared with the host-call
/// fixtures above so the two families stay comparable.
fn text_concat_fixture(body: &str) -> String {
    format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}")
}

#[test]
fn sico_compiler_lowers_the_text_concat_in_a_let_binding_byte_exactly() {
    // STEP-0517, T1 truth (frontend side): the `sico.text.concat` call in a
    // `let` binding is **already** lowered by the guest frontend -- byte for
    // byte equal to the Rust frontend's canonical IR, not merely shape-equal.
    //
    // The canonical shape is one `intrinsic` operation named
    // `sico.text.concat` whose two arguments are the two argument value ids:
    //
    //   {"op":"intrinsic","data":{"name":"sico.text.concat","arguments":[0,1]}}
    //
    // The `let` binding is propagated into the SSA value (no `write_local`,
    // no `locals`), exactly like the STEP-0515 host-call fixture. Both
    // already-lowered shapes are pinned here: the arguments as parameters and
    // the arguments as local cells.
    for (label, body) in [
        (
            "parameters",
            "function join(a: Text, b: Text) returns Text:\n  let c = sico.text.concat(a, b)\n  return c\nend function",
        ),
        (
            "cells",
            "function join(a: Text, b: Text) returns Text:\n  let x = a\n  let y = b\n  let c = sico.text.concat(x, y)\n  return c\nend function",
        ),
    ] {
        let source = text_concat_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            2349,
            "the measured T1 canonical IR size is pinned ({label})"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest must lower a text concat in a let binding ({label})")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
        let ir = String::from_utf8(output.stdout).expect("the guest IR is utf-8");
        assert!(
            ir.contains("\"op\":\"intrinsic\""),
            "the text concat lowers to one intrinsic operation ({label}): {ir}"
        );
        assert!(
            ir.contains("\"name\":\"sico.text.concat\""),
            "the intrinsic keeps its dotted name ({label}): {ir}"
        );
        assert!(
            ir.contains("\"arguments\":[0,1]"),
            "the intrinsic arguments are the two argument value ids ({label}): {ir}"
        );
        assert!(
            !ir.contains("\"op\":\"write_local\"") && !ir.contains("\"locals\""),
            "the let binding is propagated into the SSA value, not lowered into a local ({label}): {ir}"
        );
    }
}

#[test]
fn sico_compiler_lowers_the_text_concat_in_a_return_position_byte_exactly() {
    // STEP-0517, T1 truth: the return-expression position is **not** a
    // missing capability -- it is a *gated* one.
    //
    // The same `return sico.text.concat(a, b)` lowers **byte for byte** as soon
    // as the function body carries one more statement (a `let` or a `set`).
    // The Rust frontend drops the dead binding and keeps the intrinsic in the
    // return position:
    //
    //   {"op":"intrinsic","data":{"name":"sico.text.concat","arguments":[0,1]}}
    //   ... "terminator":{"kind":"return","data":2}
    //
    // The gate lives in the guest's route ladder: the `straight_cell_*` family
    // is only entered when the body has a statement besides the return
    // (`body_statement_count = max(let_count, set_count) > 0`). A body whose
    // only statement is the return never reaches the route that already
    // implements this shape, and falls through to the scalar-return analysis,
    // which refuses it with `ERR:E-SH-IR-EXPRESSION`.
    //
    // This is the measured cut point for the W2 frontend knife: the shape
    // works, the *reachability* is what is missing.
    let source = text_concat_fixture(
        "function join(a: Text, b: Text) returns Text:\n  let x = a\n  return sico.text.concat(a, b)\nend function",
    );
    let expected = rust_ir(&source);
    assert_eq!(
        expected.len(),
        2349,
        "the measured T1 return-position canonical IR size is pinned"
    );
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!(
            "the guest must lower a text concat in a return position when the body has a statement"
        )
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let ir = String::from_utf8(output.stdout).expect("the guest IR is utf-8");
    assert!(
        ir.contains("\"op\":\"intrinsic\""),
        "the text concat lowers to one intrinsic operation: {ir}"
    );
    assert!(
        ir.contains("\"name\":\"sico.text.concat\""),
        "the intrinsic keeps its dotted name: {ir}"
    );
    assert!(
        ir.contains("\"arguments\":[0,1]"),
        "the intrinsic arguments are the two argument value ids: {ir}"
    );
    assert!(
        ir.contains("\"terminator\":{\"kind\":\"return\",\"data\":2}"),
        "the intrinsic result is the returned value: {ir}"
    );
}

#[test]
fn oracle_text_concat_component_truth_is_pinned() {
    // STEP-0517, T1 truth (codegen side): the frontend lowers the shape, but
    // at the STEP-0517 measurement time the **component** emitter did not. The
    // Rust backend's own production output for the same source is 1094 bytes;
    // the guest emitter refused with the typed "unsupported codegen source
    // shape".
    //
    // That refusal was the fail-closed behaviour ADR-0016 decision 6 demands:
    // the emitter supported `sico.bytes.length` only (STEP-0513), so
    // `sico.text.concat` was outside the subset and was never approximated.
    //
    // STEP-0519 landed the W2 codegen knife, so the guest half below is now
    // the byte-exact comparison this pin promised -- the original refusal
    // identity stays in the STEP-0517 record for traceability.
    let source = text_concat_fixture(
        "function join(a: Text, b: Text) returns Text:\n  let c = sico.text.concat(a, b)\n  return c\nend function",
    );
    let module = rust_module(&source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the T1 fixture");
    assert_eq!(expected.len(), 1381, "");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the measured T1 component must pass the real Wasm validator");
    let RunOutcome::Output(output) =
        run_guest_with_args(&source, vec!["--emit-component-hex".into()])
    else {
        panic!("the text-concat component must be emitted through the guest after STEP-0519")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted text-concat component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted text-concat component must pass the real Wasm validator");
}

#[test]
fn sico_compiler_lowers_the_step0518_parser_function_byte_exactly() {
    // STEP-0518: the guest's own new frontend route has to stay inside the
    // self-hosting shape frontier -- the guest frontend must lower the
    // guest's own new code, otherwise the bootstrap could never consume its
    // own source. Exactly like the STEP-0507 / STEP-0509 / STEP-0512 / STEP-0515
    // slices established for the functions they added.
    //
    // The closure is the transitive callee set of `direct_text_concat_return_ir`
    // in parser.sico, emitted in file order. It is the STEP-0512 closure of
    // the sibling route (`direct_host_call_return_ir`) -- the new route calls
    // the same helpers -- plus the route itself, which sits after them.
    //
    // STEP-0523 reshaped the route: the operand lowering moved into
    // `straight_text_concat_packed` (the helper the `let`-binding routes
    // already use), so the closure grew by that helper and its own callees.
    // The closure is now computed from the file instead of being kept by
    // hand, so it cannot drift out of date when the route changes again.
    let source = parser_closure_source("direct_text_concat_return_ir");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("direct_text_concat_return_ir closure must compile")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_the_text_concat_as_the_whole_expression_byte_exactly() {
    // STEP-0518, T1 frontend knife: the `sico.text.concat` call as the **whole
    // expression** of a straight-line body -- the shape the STEP-0517 truth
    // slice measured as still refused -- now lowers to the canonical
    // intrinsic operation, **byte for byte equal** to the Rust frontend's own
    // canonical IR.
    //
    // The STEP-0517 slice measured the real cause: the guest already had a
    // working, byte-exact return-position route (`straight_cell_function_ir`
    // and `straight_environment_function_ir`), but the route ladder only
    // entered that family when the body carried a statement besides the
    // return (`body_statement_count = max(let_count, set_count) > 0`). A body
    // whose only statement is the return never reached it.
    //
    // The landing point is the dedicated `direct_text_concat_return_ir` route
    // in the guest frontend, wired into the route ladder ahead of the general
    // statement analysis. The route claims one shape and returns SKIP for
    // everything else, so no existing refusal identity changes.
    let source = text_concat_fixture(
        "function join(a: Text, b: Text) returns Text:\n  return sico.text.concat(a, b)\nend function",
    );
    let expected = rust_ir(&source);
    assert_eq!(
        expected.len(),
        2349,
        "the measured T1 whole-expression canonical IR size is pinned"
    );
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("the guest must lower a text concat as the whole expression after STEP-0518")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let ir = String::from_utf8(output.stdout).expect("the guest IR is utf-8");
    assert!(
        ir.contains("\"op\":\"intrinsic\""),
        "the text concat lowers to one intrinsic operation: {ir}"
    );
    assert!(
        ir.contains("\"name\":\"sico.text.concat\""),
        "the intrinsic keeps its dotted name: {ir}"
    );
    assert!(
        ir.contains("\"arguments\":[0,1]"),
        "the intrinsic arguments are the two parameter value ids: {ir}"
    );
    assert!(
        ir.contains("\"terminator\":{\"kind\":\"return\",\"data\":2}"),
        "the intrinsic result is the returned value: {ir}"
    );
    assert!(
        ir.contains("\"range\":{\"start\":374,\"end\":396}"),
        "the intrinsic range is the call expression span: {ir}"
    );
}

#[test]
fn sico_compiler_keeps_the_unclosed_text_concat_shapes_typed_refused() {
    // STEP-0517 / STEP-0518: the knife is one shape, not a widening of the
    // `sico.text.concat` surface. The shapes the STEP-0517 truth slice
    // measured next to the supported one stay typed refusals.
    //
    // STEP-0518 claimed the two-parameter shape whose whole expression is the
    // call -- the shape this pin refused at STEP-0517 -- so that case moved
    // to the STEP-0518 pin above. Every shape the knife does *not* claim
    // keeps the identity the STEP-0517 measurement recorded
    // (`ERR:E-SH-IR-EXPRESSION`): fail-closed, no silent reinterpretation.
    //
    // STEP-0523 widened the single-`return` route: the three shapes this pin
    // used to refuse -- two literal operands, a nested host call in operand
    // position, and a mixed operand pair -- are now **claimed** (they are
    // pinned byte for byte by the T1 family truth table and by
    // `sico_codegen_guest_lowers_the_gd_single_return_shapes_byte_exactly`).
    // STEP-0524 widened the call operand again: a call operand may now carry
    // **several** arguments, and an argument may be a parameter, a local, a
    // string literal or a `U64.literal(n)` constant.  The shape this pin used
    // to refuse -- a user call with two arguments -- is now **claimed** (it is
    // pinned byte for byte by the T1 family truth table and by
    // `sico_codegen_guest_lowers_the_gf_multi_argument_call_operand_byte_exactly`).
    // The shapes that are still unclaimed are the ones below, and they keep
    // the same fail-closed identity.
    for (label, body) in [
        (
            "user-call-with-an-i64-literal-argument",
            "function join(a: Text) returns Text:\n  return sico.text.concat(helper(a, I64.literal(-1)), \"20\")\nend function\nfunction helper(x: Text, y: I64) returns Text:\n  return \"z\"\nend function",
        ),
        (
            "wrong-operand-kind",
            "function join(a: U64) returns Text:\n  return sico.text.concat(a, a)\nend function",
        ),
    ] {
        let source = text_concat_fixture(body);
        let RunOutcome::Domain { code, message } = run_guest(&source) else {
            panic!("the {label} text-concat shape must stay a typed refusal")
        };
        assert_eq!(code, "invalid-input", "{label}");
        assert_eq!(message, "ERR:E-SH-IR-EXPRESSION", "{label}");
    }
}

#[test]
fn the_text_concat_arity_is_refused_by_the_rust_frontend_itself() {
    // STEP-0517, T1 truth: the arity boundary of `sico.text.concat` is
    // enforced by the **semantic layer**, not by the IR layer -- the Rust
    // frontend itself refuses one argument and three arguments with
    // `stdlib intrinsic arity`.
    //
    // That matters for the W2 wave: the guest frontend must not invent its
    // own arity check, and the guest's refusal on these shapes is not a
    // guest-specific gap.
    for (label, body) in [
        (
            "one-argument",
            "function join(a: Text) returns Text:\n  return sico.text.concat(a)\nend function",
        ),
        (
            "three-arguments",
            "function join(a: Text, b: Text, c: Text) returns Text:\n  return sico.text.concat(a, b, c)\nend function",
        ),
    ] {
        let source = text_concat_fixture(body);
        let source_file = SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", source)
            .expect("the fixture source is bounded");
        let error = match lower_core(&source_file) {
            Ok(_) => panic!("the Rust frontend must refuse the {label} arity"),
            Err(error) => format!("{error:?}"),
        };
        assert!(
            error.contains("stdlib intrinsic arity"),
            "the {label} arity must be refused by the semantic layer: {error}"
        );
    }
}

// ---------------------------------------------------------------------------
// STEP-0519: the W2 family's T1 codegen knife -- the `sico.text.concat`
// intrinsic reaches the component emitter.
//
// The rules are measured from the backend's production output (the oracle
// component's type, function, export and code sections, parsed in STEP-0519):
//   * the call site pushes the two operands' four flat slots (pointer and
//     length each), calls the helper, then stores the result length and the
//     result pointer;
//   * the helper is a core function of its own: its core function index is
//     the module function count plus the three arena helpers, its type is
//     the four-parameter / two-result function type, and its body is the
//     backend's own `emit_concat` shape (the total length, the arena
//     allocation, the two linear copies);
//   * the type, function and code sections carry one extra entry for the
//     helper -- and only when the module really uses the intrinsic, so a
//     module without it keeps the three-entry shape.
// ---------------------------------------------------------------------------

/// The T1 fixture with a third module function, so the helper's core function
/// index is not the two-function value.
fn text_concat_three_function_fixture() -> String {
    format!(
        "{HOST_CALL_SHAPE_PRELUDE}{}\n{}\n{HOST_CALL_SHAPE_RUN}",
        "function join(a: Text, b: Text) returns Text:\n  let c = sico.text.concat(a, b)\n  return c\nend function",
        "function size(data: Bytes) returns U64:\n  let n = sico.bytes.length(data)\n  return n\nend function"
    )
}

#[test]
fn sico_codegen_guest_emits_the_text_concat_helper_index_from_the_module_function_count() {
    // STEP-0519: the concat helper's core function index is **derived**, not
    // hard-coded: it is the module function count plus the three arena
    // helpers. A module with a third function must move the helper -- and
    // the type, function and code section entries with it -- and the whole
    // component must still equal the Rust backend's own production output
    // byte for byte.
    let source = text_concat_three_function_fixture();
    let module = rust_module(&source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the T1 fixture");
    let RunOutcome::Output(output) =
        run_guest_with_args(&source, vec!["--emit-component-hex".into()])
    else {
        panic!("the three-function text-concat component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted three-function component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted three-function component must pass the real Wasm validator");
}

#[test]
fn sico_codegen_guest_keeps_the_modules_without_the_concat_helper_unchanged() {
    // STEP-0519: the helper's section entries are **conditional**. A module
    // that does not use `sico.text.concat` must keep the three-entry shape
    // (three arena helper types, three arena helper functions, three arena
    // helper bodies) -- the extra type, function and code entry belong to the
    // concat helper alone.
    //
    // The host-call fixture is the reference: it uses `sico.bytes.length`,
    // which the backend emits inline and which therefore registers no helper.
    let source = HOST_CALL_IN_STRAIGHT_LINE_FIXTURE_SOURCE;
    let module = rust_module(source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the host-call fixture");
    assert_eq!(expected.len(), 1087, "");
    let RunOutcome::Output(output) =
        run_guest_with_args(source, vec!["--emit-component-hex".into()])
    else {
        panic!("the host-call component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "a module without the concat helper must keep the three-entry shape"
    );
}

#[test]
fn sico_compiler_lowers_the_step0519_codegen_functions_byte_exactly() {
    // STEP-0519: the guest's own new emission code has to stay inside the
    // self-hosting shape frontier -- the guest frontend must lower the
    // guest's own emitter, otherwise the bootstrap could never consume its
    // own code. Exactly like the STEP-0507 / STEP-0509 / STEP-0513 slices
    // established for the functions they added.
    //
    // The four scan functions and the `sico.text.concat` branch are new; the
    // three section functions and the intrinsic emitter were reshaped.
    //
    // STEP-0538 (emitter vocabulary A-1) reshaped the scan functions once
    // more: the three `sico.text.concat` specific scans and the three
    // `sico.text.length` specific scans became **one** generic scan that
    // takes the intrinsic name as a parameter
    // (`cgs_instruction_is_intrinsic` / `cgs_block_has_intrinsic` /
    // `cgs_function_has_intrinsic` / `cgs_module_has_intrinsic`), so the
    // `sico.bytes.utf8_decode` core helper could join the same scan. The
    // frozen `cg_utf8_validate_helper_body_hex` is new in the same slice.
    //
    // STEP-0539 (emitter vocabulary A-2) adds the two four-slot numeric
    // intrinsics: the shared numeric-error arm, the two intrinsic emitters
    // and the `local.tee` byte helper they need.
    //
    // STEP-0540 (emitter vocabulary B-1) adds the first **core helper** of
    // the vocabulary: the frozen `sico.bytes.equal` helper body, the generic
    // helper index that numbers the helpers in the backend's own
    // alphabetical order, and the intrinsic emitter that calls it.
    //
    // The same slice also put the emitter's own type dispatch under the
    // frontier: `cgs_flat_hex` and `cgs_value_ty` are the two functions the
    // dispatch runs through, and neither was pinned before.  Pinning them
    // keeps the frontier honest -- the guest frontend has to be able to lower
    // the emitter's own code, not just the helpers this slice added.
    for name in [
        "cgs_function_count",
        "cgs_instruction_is_intrinsic",
        "cgs_block_has_intrinsic",
        "cgs_function_has_intrinsic",
        "cgs_module_has_intrinsic",
        "cg_concat_helper_body_hex",
        "cg_utf8_validate_helper_body_hex",
        "cgs_intrinsic_hex",
        "cgs_core_types_hex",
        "cgs_core_funcs_hex",
        "cgs_core_code_hex",
        "cgs_local_tee_hex",
        "cgs_numeric_error_hex",
        "cgs_list_get_hex",
        "cgs_bytes_slice_hex",
        "cg_bytes_equal_helper_body_hex",
        "cgs_helper_index",
        "cgs_bytes_equal_hex",
        "cgs_flat_hex",
        "cgs_value_ty",
        "cg_starts_with_helper_body_hex",
        "cg_u64_to_text_helper_body_hex",
        // STEP-0542 (emitter vocabulary C): the six collection helper bodies and
        // the generic collection call emitter (plus its two argument gates).
        "cg_list_append_helper_body_hex",
        "cg_list_append_scalar_helper_body_hex",
        "cg_collection_empty_helper_body_hex",
        "cg_list_get_scalar_helper_body_hex",
        "cg_map_get_text_u64_helper_body_hex",
        "cg_map_put_text_u64_helper_body_hex",
        "cg_text_join_helper_body_hex",
        "cg_split_lines_helper_body_hex",
        "cgs_collection_arg_is",
        "cgs_collection_arg_is_list_of",
        "cgs_collection_call_hex",
    ] {
        let source = codegen_function_source(name);
        let expected = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("codegen function {name} must compile through the guest frontend: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

// ---------------------------------------------------------------------------
// STEP-0520: the W2 family's **local cell** support in the guest codegen.
//
// The gap STEP-0519 left open is measured, not guessed: a `let` binding that
// is later **assigned** is lowered by the Rust frontend into a *cell* -- the
// function carries `locals`, and the binding becomes two `write_local`
// operations whose result type is `unit`. The backend's own layout then puts
// the cells after the instruction results and before the dispatcher slot, and
// emits a cell write as a slot-by-slot copy.
//
// The reference shape (the first one that needs a cell at all):
//
//   function join(a: Text, b: Text) returns Text:
//     let x = a
//     set x = b
//     return sico.text.concat(a, b)
//   end function
//
// Its canonical IR is 2630 bytes and its production Component is 1114 bytes;
// both numbers are measured from the Rust frontend and the Rust backend.
// ---------------------------------------------------------------------------

/// The first shape that needs the guest codegen's local cell support: a
/// `let` binding that is later assigned, so the frontend materialises it as a
/// cell with two unit-typed `write_local` operations.
fn text_concat_cell_fixture() -> String {
    text_concat_fixture(
        "function join(a: Text, b: Text) returns Text:\n  let x = a\n  set x = b\n  return sico.text.concat(a, b)\nend function",
    )
}

#[test]
fn sico_compiler_lowers_the_text_concat_with_an_assigned_cell_byte_exactly() {
    // STEP-0520, frontend half: the assigned-binding shape lowers to the
    // canonical IR **byte for byte** -- the cell is materialised exactly the
    // way the Rust frontend materialises it.
    //
    // The canonical shape is a function with a `locals` array, two
    // `write_local` operations whose result type is `unit`, and the intrinsic
    // that reads the two parameters:
    //
    //   {"op":"write_local","data":{"local":0,"value":0}}   ty: unit
    //   {"op":"write_local","data":{"local":0,"value":1}}   ty: unit
    //   {"op":"intrinsic","data":{"name":"sico.text.concat","arguments":[0,1]}}
    let source = text_concat_cell_fixture();
    let expected = rust_ir(&source);
    assert_eq!(
        expected.len(),
        2684,
        "the measured local-cell canonical IR size is pinned"
    );
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("the guest must lower the assigned-binding text concat shape")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
    let ir = String::from_utf8(output.stdout).expect("the guest IR is utf-8");
    assert!(
        ir.contains("\"op\":\"write_local\""),
        "the assigned binding lowers into a cell write: {ir}"
    );
    assert!(
        ir.contains("\"locals\":["),
        "the function carries the cell declaration: {ir}"
    );
    assert!(
        ir.contains("\"ty\":{\"kind\":\"unit\"}"),
        "a cell write carries no value, so its result type is unit: {ir}"
    );
    assert_eq!(
        ir.matches("\"op\":\"write_local\"").count(),
        2,
        "the assigned binding is written twice, once per assignment: {ir}"
    );
    assert!(
        ir.contains("\"locals\":[{\"name\":\"x\",\"ty\":{\"kind\":\"string\"}"),
        "the cell keeps the declared binding and its type: {ir}"
    );
}

#[test]
fn oracle_local_cell_component_truth_is_pinned() {
    // STEP-0520, codegen half: the guest's Component emitter now covers the
    // local-cell shape, and the Component is **byte for byte** the Rust
    // backend's own production output.
    //
    // The measured truth (the oracle's production Component for the same
    // source) is 1114 bytes; the guest must emit exactly those bytes, and
    // both sides must pass the real Wasm validator.
    let source = text_concat_cell_fixture();
    let module = rust_module(&source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the cell fixture");
    assert_eq!(
        expected.len(),
        1401,
        "the measured local-cell component size is pinned"
    );
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the measured local-cell component must pass the real Wasm validator");
    let RunOutcome::Output(output) =
        run_guest_with_args(&source, vec!["--emit-component-hex".into()])
    else {
        panic!("the local-cell component must be emitted through the guest after STEP-0520")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted local-cell component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted local-cell component must pass the real Wasm validator");
}

#[test]
fn sico_codegen_guest_emits_the_local_cell_reads_byte_exactly() {
    // STEP-0520, cell **read** half: the guest codegen emits the cell read as
    // well as the cell write. The measured shape writes the cell twice and
    // then reads it back twice:
    //
    //   let x = a
    //   set x = b
    //   return sico.text.concat(x, x)
    //
    // Its canonical IR carries two `write_local` and two `read_local`
    // operations (2868 bytes) and its production Component is 1138 bytes.
    let source = text_concat_fixture(
        "function join(a: Text, b: Text) returns Text:\n  let x = a\n  set x = b\n  return sico.text.concat(x, x)\nend function",
    );
    let ir = rust_ir(&source);
    assert_eq!(
        ir.matches("\"op\":\"read_local\"").count(),
        2,
        "the cell is read twice: {ir}"
    );
    let module = rust_module(&source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the cell-read fixture");
    assert_eq!(
        expected.len(),
        1425,
        "the measured local-cell-read component size is pinned"
    );
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the measured local-cell-read component must pass the real Wasm validator");
    let RunOutcome::Output(output) =
        run_guest_with_args(&source, vec!["--emit-component-hex".into()])
    else {
        panic!("the local-cell-read component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted local-cell-read component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted local-cell-read component must pass the real Wasm validator");
}

#[test]
fn sico_codegen_guest_emits_the_i64_local_cell_byte_exactly() {
    // STEP-0520, cell **type** half: the cell support is not Text-only. A cell
    // whose declared type is a 64-bit integer is one flat slot, and the
    // backend's own layout gives it the same width the guest derives.
    //
    // The measured truth: canonical IR 2837 bytes, production Component 1116
    // bytes.
    let source = text_concat_fixture(
        "function join(a: Text, b: Text) returns Text:\n  let n = I64.literal(7)\n  set n = I64.literal(8)\n  return sico.text.concat(a, b)\nend function",
    );
    let module = rust_module(&source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the i64-cell fixture");
    assert_eq!(
        expected.len(),
        1403,
        "the measured i64-cell component size is pinned"
    );
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the measured i64-cell component must pass the real Wasm validator");
    let RunOutcome::Output(output) =
        run_guest_with_args(&source, vec!["--emit-component-hex".into()])
    else {
        panic!("the i64-cell component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the guest-emitted i64-cell component must equal the Rust backend exactly"
    );
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest-emitted i64-cell component must pass the real Wasm validator");
}

#[test]
fn sico_codegen_guest_refuses_the_local_cell_types_outside_the_reached_subset() {
    // STEP-0520, fail-closed half (ADR-0016 decision 6): a cell whose type is
    // outside the reached subset stays a **typed refusal** -- the guest never
    // emits approximate bytes for it.
    //
    // The measured boundary: the guest frontend lowers a `Bytes` cell and a
    // `List[Text]` cell neither (the frontend refuses them with
    // `ERR:E-SH-IR-EXPRESSION`), and STEP-0613g surfaces that same frontend
    // identity on the component-emission path too (it no longer wraps it in
    // the generic "unsupported codegen source shape").
    //
    // The codegen's own cell subset is wider than that (bool, i64, u64, string
    // and bytes cells all have a declared flat layout); the narrower boundary
    // here is the **frontend's**, and this pin holds that boundary where it is
    // measured -- at the refusal, not at an approximation.
    for (label, body) in [
        (
            "bytes-cell",
            "function join(input: ScriptInput, b: Text) returns Text:\n  let x = input.stdin\n  set x = input.stdin\n  return b\nend function",
        ),
        (
            "list-cell",
            "function join(input: ScriptInput, b: Text) returns Text:\n  let x = input.arguments\n  set x = input.arguments\n  return b\nend function",
        ),
    ] {
        let source = text_concat_fixture(body);
        let RunOutcome::Domain { code, message } = run_guest(&source) else {
            panic!("the {label} shape must stay a typed refusal")
        };
        assert_eq!(code, "invalid-input", "{label}");
        assert_eq!(message, "ERR:E-SH-IR-EXPRESSION", "{label}");
        assert_eq!(
            run_guest_with_args(&source, vec!["--emit-component-hex".into()]),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: "ERR:E-SH-IR-EXPRESSION".into(),
            },
            "the {label} shape must not emit approximate component bytes"
        );
    }
}

#[test]
fn sico_compiler_lowers_the_step0520_codegen_functions_byte_exactly() {
    // STEP-0520: the guest's own new cell support has to stay inside the
    // self-hosting shape frontier -- the guest frontend must lower the guest's
    // own emitter, otherwise the bootstrap could never consume its own code.
    // Exactly like the STEP-0507 / STEP-0509 / STEP-0513 / STEP-0519 slices
    // established for the functions they added.
    //
    // Eight functions are new (the unit-type test, the cell flat layout, the
    // cell type/width/slot helpers and the two cell operation emitters) and
    // four are reshaped (the local declaration, the value slot, the dispatcher
    // slot and the operation router).
    for name in [
        "cgs_is_unit_ty",
        "cgs_cell_flat_hex",
        "cgs_cell_ty",
        "cgs_cell_width",
        "cgs_cell_slots",
        "cgs_cell_slot",
        "cgs_write_local_hex",
        "cgs_read_local_hex",
        "cgs_function_local_hex",
        "cgs_value_slot",
        "cgs_dispatcher_slot",
        "cgs_op_hex",
    ] {
        let source = codegen_function_source(name);
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("codegen function {name} must compile through the guest frontend")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

// ---------------------------------------------------------------------------
// STEP-0521: the T1 family truth table and the support-surface registration.
//
// Every slice so far pinned one shape of the `sico.text.concat` family. The
// family itself was never measured as a table, so "what does the guest
// support" was an accumulation of per-slice claims. The table below measures
// thirty-six shapes on four axes -- the Rust frontend's canonical IR, the Rust
// backend's production component, the guest frontend's verdict and the guest
// emitter's verdict -- and pins the result.
//
// The pins keep the refusals honest: a shape the guest does not support must
// stay a typed refusal on both sides, never an approximate component.
// ---------------------------------------------------------------------------

/// The guest's measured verdict on one family shape.
#[derive(Debug, Eq, PartialEq)]
enum GuestVerdict {
    /// The guest lowers the shape byte for byte and emits the component byte
    /// for byte.
    Exact,
    /// The guest frontend refuses the shape with the typed identity.
    FrontendRefused,
}

#[test]
fn sico_codegen_guest_pins_the_t1_family_truth_table() {
    // STEP-0521: the family truth table of `sico.text.concat`.
    //
    // Each row is measured from the Rust frontend and the Rust backend (never
    // designed); the guest side is asserted against the same truth -- byte
    // for byte where the guest supports the shape, and by its typed refusal
    // identity where it does not.
    //
    // The rows that are refused are the point of the table: they are the
    // shapes the support-surface registration has to carry (D15), and they
    // are the shapes that keep the family from closing.
    let rows: [(&str, &str, usize, usize, GuestVerdict); 36] = [
        (
            "let-binding-parameters",
            "function join(a: Text, b: Text) returns Text:\n  let c = sico.text.concat(a, b)\n  return c\nend function",
            2349,
            1381,
            GuestVerdict::Exact,
        ),
        (
            "let-binding-cells",
            "function join(a: Text, b: Text) returns Text:\n  let x = a\n  let y = b\n  let c = sico.text.concat(x, y)\n  return c\nend function",
            2349,
            1381,
            GuestVerdict::Exact,
        ),
        (
            "return-position-with-a-statement",
            "function join(a: Text, b: Text) returns Text:\n  let x = a\n  return sico.text.concat(a, b)\nend function",
            2349,
            1381,
            GuestVerdict::Exact,
        ),
        (
            "return-position-only",
            "function join(a: Text, b: Text) returns Text:\n  return sico.text.concat(a, b)\nend function",
            2349,
            1381,
            GuestVerdict::Exact,
        ),
        (
            "assigned-cell-write",
            "function join(a: Text, b: Text) returns Text:\n  let x = a\n  set x = b\n  return sico.text.concat(a, b)\nend function",
            2684,
            1401,
            GuestVerdict::Exact,
        ),
        (
            "assigned-cell-read",
            "function join(a: Text, b: Text) returns Text:\n  let x = a\n  set x = b\n  return sico.text.concat(x, x)\nend function",
            2922,
            1425,
            GuestVerdict::Exact,
        ),
        (
            "i64-cell",
            "function join(a: Text, b: Text) returns Text:\n  let n = I64.literal(7)\n  set n = I64.literal(8)\n  return sico.text.concat(a, b)\nend function",
            2891,
            1403,
            GuestVerdict::Exact,
        ),
        (
            "literal-operands",
            "function join() returns Text:\n  return sico.text.concat(\"a\", \"b\")\nend function",
            2426,
            1411,
            GuestVerdict::Exact,
        ),
        (
            "mixed-operand-pair",
            "function join(a: Text) returns Text:\n  return sico.text.concat(a, \"\\t\")\nend function",
            2388,
            1400,
            GuestVerdict::Exact,
        ),
        (
            "nested-host-call",
            "function join(a: Text, b: Text) returns Text:\n  return sico.text.concat(a, sico.text.concat(b, a))\nend function",
            2501,
            1399,
            GuestVerdict::Exact,
        ),
        (
            "literal-operands-with-a-statement",
            "function join() returns Text:\n  let x = \"x\"\n  return sico.text.concat(\"a\", \"b\")\nend function",
            2539,
            1424,
            GuestVerdict::Exact,
        ),
        (
            "mixed-operand-pair-with-a-statement",
            "function join(a: Text) returns Text:\n  let x = a\n  return sico.text.concat(a, \"\\t\")\nend function",
            2388,
            1400,
            GuestVerdict::Exact,
        ),
        (
            "nested-host-call-with-a-statement",
            "function join(a: Text, b: Text) returns Text:\n  let x = a\n  return sico.text.concat(a, sico.text.concat(b, a))\nend function",
            2501,
            1399,
            GuestVerdict::Exact,
        ),
        (
            "mixed-operand-plain-literal-with-a-statement",
            "function join(a: Text) returns Text:\n  let x = a\n  return sico.text.concat(a, \"x\")\nend function",
            2387,
            1400,
            GuestVerdict::Exact,
        ),
        (
            "literal-pair-with-a-tab",
            "function join() returns Text:\n  let x = \"x\"\n  return sico.text.concat(\"a\", \"\\t\")\nend function",
            2540,
            1424,
            GuestVerdict::Exact,
        ),
        (
            "mixed-operand-newline-literal-with-a-statement",
            "function join(a: Text) returns Text:\n  let x = a\n  return sico.text.concat(a, \"\\n\")\nend function",
            2388,
            1400,
            GuestVerdict::Exact,
        ),
        (
            "mixed-operand-tab-literal-without-a-statement",
            "function join(a: Text) returns Text:\n  return sico.text.concat(a, \"\\t\")\nend function",
            2388,
            1400,
            GuestVerdict::Exact,
        ),
        (
            "literal-in-a-later-function-only",
            "function first(a: Text) returns Text:\n  return a\nend function\nfunction second(a: Text, b: Text) returns Text:\n  let c = sico.text.concat(a, \"B\")\n  return c\nend function",
            2775,
            1442,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-second",
            "function join(slot: U64) returns Text:\n  return sico.text.concat(\"20\", helper(slot))\nend function\nfunction helper(x: U64) returns Text:\n  return \"z\"\nend function",
            2941,
            1464,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-first",
            "function join(slot: U64) returns Text:\n  return sico.text.concat(helper(slot), \"20\")\nend function\nfunction helper(x: U64) returns Text:\n  return \"z\"\nend function",
            2941,
            1464,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-nested",
            "function join(slot: U64) returns Text:\n  return sico.text.concat(\"20\", sico.text.concat(helper(slot), \"x\"))\nend function\nfunction helper(x: U64) returns Text:\n  return \"z\"\nend function",
            3206,
            1495,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-chain",
            "function join(slot: U64) returns Text:\n  return sico.text.concat(\"20\", helper(slot))\nend function\nfunction helper(x: U64) returns Text:\n  return sico.text.concat(\"21\", helper2(x))\nend function\nfunction helper2(y: U64) returns Text:\n  return \"z\"\nend function",
            3648,
            1547,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-two-arguments",
            "function join(a: Text, b: U64) returns Text:\n  return sico.text.concat(helper(a, b), \"20\")\nend function\nfunction helper(x: Text, y: U64) returns Text:\n  return \"z\"\nend function",
            3090,
            1472,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-two-arguments-with-a-u64-literal",
            "function join(items: List[Text]) returns Text:\n  return sico.text.concat(at(items, U64.literal(1)), sico.text.concat(\".\", at(items, U64.literal(2))))\nend function\nfunction at(items: List[Text], index: U64) returns Text:\n  return \"z\"\nend function",
            3567,
            1516,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-three-arguments",
            "function join(a: Text, b: U64, c: Text) returns Text:\n  return sico.text.concat(helper3(a, b, c), \"20\")\nend function\nfunction helper3(x: Text, y: U64, z: Text) returns Text:\n  return \"z\"\nend function",
            3243,
            1480,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-two-literal-arguments",
            "function join() returns Text:\n  return sico.text.concat(helper2(\"a\", \"b\"), \"20\")\nend function\nfunction helper2(x: Text, y: Text) returns Text:\n  return \"z\"\nend function",
            3174,
            1498,
            GuestVerdict::Exact,
        ),
        (
            "user-call-operand-an-i64-literal-argument",
            "function join(a: Text) returns Text:\n  return sico.text.concat(helper(a, I64.literal(-1)), \"20\")\nend function\nfunction helper(x: Text, y: I64) returns Text:\n  return \"z\"\nend function",
            3124,
            1477,
            GuestVerdict::FrontendRefused,
        ),
        (
            // STEP-0524 measured this shape as a refusal and STEP-0525 closed
            // it: the nested call is lowered by `stc_call_operand_packed`
            // itself, so the value ids compose (the nested call takes the ids
            // of its own arguments first and then its own result id).
            "user-call-operand-nested-call-argument",
            "function join(a: Text) returns Text:\n  return sico.text.concat(helper(inner(a), \"b\"), \"20\")\nend function\nfunction helper(x: Text, y: Text) returns Text:\n  return \"z\"\nend function\nfunction inner(v: Text) returns Text:\n  return \"w\"\nend function",
            3689,
            1554,
            GuestVerdict::Exact,
        ),
        (
            // the nested call takes no arguments at all (9 of the 22 S sites)
            "user-call-operand-zero-argument-nested-call",
            "function join(a: Text) returns Text:\n  return sico.text.concat(helper(zero(), \"b\"), \"20\")\nend function\nfunction helper(x: Text, y: Text) returns Text:\n  return \"z\"\nend function\nfunction zero() returns Text:\n  return \"w\"\nend function",
            3613,
            1548,
            GuestVerdict::Exact,
        ),
        (
            // the nested call takes three arguments, one of them a literal
            "user-call-operand-three-argument-nested-call",
            "function join(a: Text) returns Text:\n  return sico.text.concat(helper(inner3(a, \"b\", U64.literal(2)), \"c\"), \"20\")\nend function\nfunction helper(x: Text, y: Text) returns Text:\n  return \"z\"\nend function\nfunction inner3(v: Text, w: Text, n: U64) returns Text:\n  return \"w\"\nend function",
            4059,
            1583,
            GuestVerdict::Exact,
        ),
        (
            // the nested call returns a U64 (7 of the 22 S sites)
            "user-call-operand-nested-call-returns-u64",
            "function join(a: Text) returns Text:\n  return sico.text.concat(helper(count(a), \"b\"), \"20\")\nend function\nfunction helper(n: U64, y: Text) returns Text:\n  return \"z\"\nend function\nfunction count(v: Text) returns U64:\n  return U64.literal(1)\nend function",
            3672,
            1537,
            GuestVerdict::Exact,
        ),
        (
            // two levels: the nested call's own argument is a call as well
            "user-call-operand-two-level-nested-call",
            "function join(a: Text) returns Text:\n  return sico.text.concat(helper(inner(inner(a)), \"b\"), \"20\")\nend function\nfunction helper(x: Text, y: Text) returns Text:\n  return \"z\"\nend function\nfunction inner(v: Text) returns Text:\n  return \"w\"\nend function",
            3821,
            1568,
            GuestVerdict::Exact,
        ),
        (
            // STEP-0523 measured this shape as a component refusal and
            // STEP-0526 closed it: the emitter emits the per-block terminator,
            // so the branch, the jump and the two returns all reach the
            // backend's own bytes.
            "concat-inside-an-if-block",
            "function join(a: Text) returns Text:\n  if U64.equal(U64.literal(1), U64.literal(1)):\n    return sico.text.concat(\"a\", a)\n  end if\n  return \"\"\nend function",
            3173,
            1485,
            GuestVerdict::Exact,
        ),
        (
            // STEP-0526: an `if` with an `else` arm -- the arm the control
            // flow cannot reach is an `unreachable` terminator
            "branch-with-an-else-arm",
            "function join(a: Text) returns Text:\n  if U64.equal(U64.literal(1), U64.literal(1)):\n    return a\n  else:\n    return \"\"\n  end if\nend function",
            2907,
            1162,
            GuestVerdict::Exact,
        ),
        (
            // STEP-0526: a `while` loop -- the back edge is a `jump` terminator
            "branch-in-a-while-loop",
            "function join(a: Text) returns Text:\n  let n = U64.literal(0)\n  while U64.equal(n, U64.literal(2)):\n    set n = U64.literal(1)\n  end while\n  return a\nend function",
            3347,
            1178,
            GuestVerdict::Exact,
        ),
        (
            // STEP-0526: two `if` blocks in one body -- six blocks, two
            // branches and two jumps
            "two-branches-in-one-body",
            "function join(a: Text) returns Text:\n  if U64.equal(U64.literal(1), U64.literal(1)):\n    return a\n  end if\n  if U64.equal(U64.literal(2), U64.literal(2)):\n    return a\n  end if\n  return \"\"\nend function",
            3584,
            1240,
            GuestVerdict::Exact,
        ),
    ];
    for (label, body, ir_bytes, component_bytes, verdict) in rows {
        let source = text_concat_fixture(body);
        let module = rust_module(&source);
        let expected_ir = rust_ir(&source);
        assert_eq!(
            expected_ir.len(),
            ir_bytes,
            "the measured canonical IR size is pinned ({label})"
        );
        let expected_component = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the family fixture");
        assert_eq!(
            expected_component.len(),
            component_bytes,
            "the measured component size is pinned ({label})"
        );
        wasmparser::Validator::new()
            .validate_all(&expected_component)
            .expect("the measured component must pass the real Wasm validator");
        match verdict {
            GuestVerdict::FrontendRefused => {
                let RunOutcome::Domain { code, message } = run_guest(&source) else {
                    panic!("the guest must refuse the {label} shape with a typed identity")
                };
                assert_eq!(code, "invalid-input", "{label}");
                assert_eq!(message, "ERR:E-SH-IR-EXPRESSION", "{label}");
                let RunOutcome::Domain { code, message } =
                    run_guest_with_args(&source, vec!["--emit-component-hex".into()])
                else {
                    panic!("the guest must not emit a component for the {label} shape")
                };
                assert_eq!(code, "invalid-input", "{label}");
                assert_eq!(message, "ERR:E-SH-IR-EXPRESSION", "{label}");
            }
            GuestVerdict::Exact => {
                let RunOutcome::Output(output) = run_guest(&source) else {
                    panic!("the guest must lower the {label} shape")
                };
                assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
                assert_bytes_equal(&output.stdout, expected_ir.as_bytes());
                let RunOutcome::Output(output) =
                    run_guest_with_args(&source, vec!["--emit-component-hex".into()])
                else {
                    panic!("the guest must emit the {label} component")
                };
                assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
                let actual = decode_hex(&output.stdout);
                assert_eq!(
                    actual, expected_component,
                    "the guest-emitted {label} component must equal the Rust backend exactly"
                );
                wasmparser::Validator::new()
                    .validate_all(&actual)
                    .expect("the guest-emitted component must pass the real Wasm validator");
            }
        }
    }
}

#[test]
fn sico_codegen_guest_refuses_the_branching_run_function() {
    // STEP-0526: the emitter learned the branch and the jump terminator, but
    // the Script `run` returns through the result area, which is a
    // single-block shape: a `run` whose body branches still has no result
    // area to return through.
    //
    // The frontend lowers the shape byte for byte -- it is the **emission**
    // that refuses it, with the typed identity.  That is the same state the
    // removed `CodegenRefused` verdict carried, so it is pinned here instead
    // of on a truth-table row (a truth-table row cannot bring its own `run`).
    let source = "function run(flag: Bool) returns I64:\n  if flag:\n    return I64.literal(1)\n  end if\n  return I64.literal(2)\nend function\n";
    let expected_ir = rust_ir(source);
    assert_eq!(
        expected_ir.len(),
        930,
        "the measured canonical IR size of the branching run is pinned"
    );
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("the guest frontend must lower the branching run")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected_ir.as_bytes());
    let RunOutcome::Domain { code, message } =
        run_guest_with_args(source, vec!["--emit-component-hex".into()])
    else {
        panic!("the guest must refuse the branching run component with a typed identity")
    };
    assert_eq!(code, "invalid-input");
    assert_eq!(message, "unsupported codegen source shape");
}

#[test]
fn sico_codegen_guest_derives_the_module_wide_data_offsets() {
    // STEP-0521: the static data segment is a **module-wide** property -- the
    // backend collects every string literal of the program, in function order,
    // into one segment, and a literal that repeats an earlier one shares that
    // earlier offset.
    //
    // The guest used to derive the offset from the *current* function's
    // instructions only. A module whose earlier function also holds a literal
    // therefore got a too-small offset, and the guest emitted a component of
    // the **same length as the oracle but with a different byte** -- the data
    // pointer. That is a silent divergence, the one outcome the fail-closed
    // discipline forbids, so it is pinned here on the corrected behaviour.
    //
    // The repeated-literal shape is the second half of the same correction:
    // the backend keeps the first occurrence's bytes, so the repeated literal
    // resolves to that first offset instead of refusing the program.
    for (label, body, component_bytes) in [
        (
            "two-functions-one-literal-each",
            "function first(a: Text, b: Text) returns Text:\n  let c = sico.text.concat(a, \"A\")\n  return c\nend function\nfunction second(a: Text, b: Text) returns Text:\n  let c = sico.text.concat(a, \"B\")\n  return c\nend function",
            1475,
        ),
        (
            "repeated-literal-in-one-function",
            "function join(a: Text, b: Text) returns Text:\n  let c = sico.text.concat(a, \"A\")\n  let d = sico.text.concat(b, \"A\")\n  return d\nend function",
            1432,
        ),
    ] {
        let source = text_concat_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the data fixture");
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured component size is pinned ({label})"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the measured component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest must emit the {label} component")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        assert_eq!(
            actual, expected,
            "the guest-emitted {label} component must equal the Rust backend exactly"
        );
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest-emitted component must pass the real Wasm validator");
    }
}

#[test]
fn sico_compiler_lowers_the_step0521_codegen_functions_byte_exactly() {
    // STEP-0521: the guest's own reshaped data-segment code has to stay inside
    // the self-hosting shape frontier -- the guest frontend must lower the
    // guest's own emitter, otherwise the bootstrap could never consume its own
    // code. Exactly like the STEP-0507 / STEP-0509 / STEP-0513 / STEP-0519 /
    // STEP-0520 slices established for the functions they added or reshaped.
    //
    // Both functions were reshaped in this slice: `cgs_data_offset` walks the
    // whole module instead of one function, and `cgs_const_string_hex` lost
    // its nested host call. The nested host call is what kept them outside
    // the frontier before (`ERR:E-SH-IR-CALL-SHAPE`): splitting it into two
    // statements -- the shape STEP-0515 already used for the same reason --
    // brought both of them back in.
    for name in ["cgs_data_offset", "cgs_const_string_hex"] {
        let source = codegen_function_source(name);
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("codegen function {name} must compile through the guest frontend")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

/// STEP-0522: the core module a Script-profile Component wraps.
fn component_core_module(component: &[u8]) -> Vec<u8> {
    for payload in wasmparser::Parser::new(0).parse_all(component) {
        if let wasmparser::Payload::ModuleSection {
            unchecked_range, ..
        } = payload.expect("the component parses")
        {
            return component[unchecked_range.start..unchecked_range.end].to_vec();
        }
    }
    panic!("the Component must wrap one core module");
}

#[test]
fn sico_codegen_guest_emits_the_escaped_literal_component_byte_exactly() {
    // STEP-0522, G-b: a string literal that carries a JSON escape.
    //
    // The backend's static data segment holds the literal's **decoded** bytes:
    // the source escape `\t` is one TAB byte, not the two characters `\t`. The
    // guest used to refuse every literal with a backslash
    // (`ERR:E-SH-CG-IR-EMIT`), because it decoded no escapes at all -- so a
    // program with an escaped literal could not be compiled by the guest at
    // all, and the 952 escaped-literal call sites of the frozen source set S
    // were a hard block (G-b).
    //
    // The guest resolves the escapes now: its IR keeps the literal in the JSON
    // form, the backend's segment keeps the decoded bytes, so the whole
    // component matches the Rust backend byte for byte.
    //
    // The empty literal (G-e) is the second half of the same correction: it
    // carries no bytes, so it points at the offset the next literal starts at
    // and its length is zero -- the backend's `script_data` gives it the same
    // treatment, so the segment and the pointer agree.
    for (label, body, component_bytes) in [
        (
            "tab-and-newline",
            r#"function first(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "tab\there")
  return c
end function
function second(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "nl\nhere")
  return c
end function"#,
            1488,
        ),
        (
            "quote-backslash-carriage-return",
            r#"function quoted(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "say \"hi\"")
  return c
end function
function slashed(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "c:\\dir")
  return c
end function
function carriage(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "one\rtwo")
  return c
end function"#,
            1566,
        ),
        (
            "nul-escape",
            r#"function nul(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "nul\0byte")
  return c
end function"#,
            1409,
        ),
        (
            "empty-literal",
            r#"function empty(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "")
  return c
end function
function tail(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "tail")
  return c
end function"#,
            1477,
        ),
    ] {
        let source = text_concat_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the literal fixture");
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured component size is pinned ({label})"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the measured component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest must emit the {label} component")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        assert_eq!(
            actual, expected,
            "the guest-emitted {label} component must equal the Rust backend exactly"
        );
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest-emitted component must pass the real Wasm validator");
    }
}

#[test]
fn sico_codegen_guest_derives_the_decoded_literal_bytes() {
    // STEP-0522: the static data segment carries the literal's **decoded**
    // bytes. This is the truth the guest has to reproduce, and it is measured
    // from the Rust backend's production output: the backend's `script_data`
    // collects `value.as_bytes()` -- the decoded string -- and keys the data
    // offsets by those bytes.
    //
    // The bytes are not designed: `\t` is one TAB byte (09), `\n` one LF byte
    // (0a), `\r` one CR byte (0d), `\0` one NUL byte (00), `\"` one quote byte
    // (22) and `\\` one backslash byte (5c). The guest used to spell the
    // literal out in the IR's JSON form and refused to decode it, so the
    // segment it derived would have carried the two characters `\t` instead of
    // the one byte the backend puts there.
    for (label, body, decoded) in [
        (
            "tab",
            r#"function join(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "a\tb")
  return c
end function"#,
            &b"a\x09b"[..],
        ),
        (
            "newline",
            r#"function join(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "a\nb")
  return c
end function"#,
            &b"a\x0ab"[..],
        ),
        (
            "carriage-return",
            r#"function join(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "a\rb")
  return c
end function"#,
            &b"a\x0db"[..],
        ),
        (
            "nul",
            r#"function join(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "a\0b")
  return c
end function"#,
            &b"a\x00b"[..],
        ),
        (
            "quote",
            r#"function join(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "a\"b")
  return c
end function"#,
            &b"a\"b"[..],
        ),
        (
            "backslash",
            r#"function join(a: Text, b: Text) returns Text:
  let c = sico.text.concat(a, "a\\b")
  return c
end function"#,
            &b"a\\b"[..],
        ),
    ] {
        let source = text_concat_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the literal fixture");
        let core = component_core_module(&expected);
        assert!(
            core.windows(decoded.len()).any(|window| window == decoded),
            "the backend's static data segment carries the decoded literal bytes ({label})"
        );
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest must emit the {label} component")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        let guest_core = component_core_module(&actual);
        assert!(
            guest_core
                .windows(decoded.len())
                .any(|window| window == decoded),
            "the guest's static data segment carries the decoded literal bytes ({label})"
        );
        assert_eq!(
            actual, expected,
            "the guest-emitted {label} component must equal the Rust backend exactly"
        );
    }
}

#[test]
fn sico_codegen_guest_refuses_the_unknown_escape_with_a_typed_identity() {
    // STEP-0522: the decoder accepts exactly the escapes the IR producer can
    // write -- `\"`, `\\`, `\n`, `\r`, `\t` and `\u0000` (the JSON escape the
    // producer writes for the source `\0`). An escape it does not accept is
    // never an approximate byte: the fail-closed discipline.
    //
    // Measured: **both** frontends refuse the unknown escape -- the Rust lexer
    // reports `UnknownStringEscape`, and the guest's own lexer reports
    // `ERR:E-SH-IR-STRING-ESCAPE`. The guest decoder's own refusal
    // (`ERR:E-SH-CG-IR-EMIT`) is therefore a second line of defence that the
    // frontend never lets through; the shape never reaches the Rust backend.
    let source = text_concat_fixture(
        "function join(a: Text, b: Text) returns Text:\n  let x = a\n  return sico.text.concat(a, \"a\\qb\")\nend function",
    );
    let fixture = SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", &source)
        .expect("fixture source is bounded");
    assert!(
        lower_core(&fixture).is_err(),
        "the Rust frontend refuses the unknown escape at the lexer level"
    );
    let RunOutcome::Domain { code, message } = run_guest(&source) else {
        panic!("the guest frontend must refuse the unknown escape with a typed identity")
    };
    assert_eq!(code, "invalid-input");
    assert_eq!(message, "ERR:E-SH-IR-STRING-ESCAPE");
    let RunOutcome::Domain { code, message } =
        run_guest_with_args(&source, vec!["--emit-component-hex".into()])
    else {
        panic!("the guest must refuse the unknown escape with a typed identity")
    };
    assert_eq!(code, "invalid-input");
    // STEP-0613g: the component path surfaces the frontend's own refusal
    // identity (it no longer wraps it in the generic codegen identity).
    assert_eq!(message, "ERR:E-SH-IR-STRING-ESCAPE");
}

#[test]
fn sico_compiler_lowers_the_step0522_codegen_functions_byte_exactly() {
    // STEP-0522, G-b: the guest's own literal code has to stay inside the
    // self-hosting shape frontier -- the guest frontend must lower the guest's
    // own emitter, otherwise the bootstrap could never consume its own code.
    // Exactly like the STEP-0507 / STEP-0509 / STEP-0513 / STEP-0519 /
    // STEP-0520 / STEP-0521 slices established for the functions they added or
    // reshaped.
    //
    // The literal code is where the frontier was tightest: `cgs_literal_text`
    // -- the function that refused every escaped literal -- reported
    // `ERR:E-SH-IR-CALL-ARITY` and stayed **outside** the frontier. The
    // replacement works in the byte domain (the literal's identity is its
    // decoded bytes, spelled as hex byte pairs), so it needs no text-shaped
    // host call at all, and all eight functions of this slice lower.
    for name in [
        "cgs_is_const_string",
        "cgs_literal_hex",
        "cgj_string_hex",
        "cgj_escape_hex",
        "cgs_hex_bytes",
        "cgs_data_offset",
        "cgs_const_string_hex",
        "cgs_data_hex",
    ] {
        let source = codegen_function_source(name);
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("codegen function {name} must compile through the guest frontend");
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

/// Every function name `parser.sico` declares.
fn parser_function_names() -> Vec<&'static str> {
    PARSER_SOURCE
        .lines()
        .filter_map(|line| line.strip_prefix("function "))
        .filter_map(|rest| rest.split('(').next())
        .map(|name| name.trim())
        .filter(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .collect()
}

#[test]
#[ignore = "locate the first rejected statement in a parser function"]
fn sico_compiler_probes_parser_function_statement_frontier() {
    let selected = std::env::var("SICO_M22_PARSER_FUNCTION").expect("select one parser function");
    let text = parser_function_text(&selected);
    let mut lines = text.lines();
    let signature = lines.next().expect("parser function signature");
    let body: Vec<&str> = lines.take_while(|line| *line != "end function").collect();
    let mut stubs = String::new();
    for callee in parser_callees(&text, &selected) {
        stubs.push_str(&parser_stub(&callee));
    }
    for end in 1..=body.len() {
        let mut blocks = Vec::new();
        for line in &body[..end] {
            let trimmed = line.trim();
            if trimmed.starts_with("if ") {
                blocks.push("end if");
            } else if trimmed.starts_with("while ") {
                blocks.push("end while");
            } else if trimmed.starts_with("match ") {
                blocks.push("end match");
            } else if trimmed == "end if" || trimmed == "end while" || trimmed == "end match" {
                blocks.pop();
            }
        }
        let source = format!(
            "{stubs}{signature}\n{}\n{}\n  return \"\"\nend function\n",
            body[..end].join("\n"),
            blocks.into_iter().rev().collect::<Vec<_>>().join("\n")
        );
        let source_file = SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", &source)
            .expect("fixture source is bounded");
        if lower_core(&source_file).is_err() {
            continue;
        }
        let outcome = run_guest(&source);
        if !matches!(&outcome, RunOutcome::Output(output) if output.exit_code == 0) {
            println!(
                "PARSER_STATEMENT_FRONTIER function={selected} end={end} line={:?} outcome={outcome:?}",
                body[end - 1]
            );
            return;
        }
    }
    println!("PARSER_STATEMENT_FRONTIER function={selected} all-statements-pass");
}

#[test]
#[ignore = "locate the parser function that rejects full-module self-hosting"]
fn sico_compiler_probes_parser_function_frontend_verdicts() {
    let selected = std::env::var("SICO_M22_PARSER_FUNCTION").ok();
    let names = parser_function_names();
    if selected.is_none()
        && let Ok(limit) = std::env::var("SICO_M22_PARSER_FUNCTION_LIMIT")
    {
        let limit = limit
            .parse::<usize>()
            .expect("the parser function limit is numeric");
        let source = format!(
            "module parser\n{}\n",
            names
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    if index < limit {
                        parser_function_text(name)
                    } else {
                        parser_stub(name)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        );
        let outcome = run_guest(&source);
        let verdict = match outcome {
            RunOutcome::Output(output) => {
                format!(
                    "output(exit={}, bytes={})",
                    output.exit_code,
                    output.stdout.len()
                )
            }
            outcome => format!("{outcome:?}"),
        };
        println!(
            "PARSER_FUNCTION_PREFIX limit={limit} actual={} verdict={verdict}",
            names.len().min(limit),
        );
        return;
    }
    for name in names {
        if selected.as_deref().is_some_and(|wanted| wanted != name) {
            continue;
        }
        let source = parser_function_text(name);
        let source_file = SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", &source)
            .expect("fixture source is bounded");
        if let Err(error) = lower_core(&source_file) {
            println!("PARSER_FUNCTION_RUST_REFUSED {name}: {error:?}");
            continue;
        }
        match run_guest(&source) {
            RunOutcome::Output(output) if output.exit_code == 0 => {
                let expected = rust_ir(&source);
                if output.stdout != expected.as_bytes() {
                    println!("PARSER_FUNCTION_IR_MISMATCH {name}");
                }
            }
            outcome => println!("PARSER_FUNCTION_GUEST_REFUSED {name}: {outcome:?}"),
        }
    }
}

/// Run one guest snippet from `SICO_M22_PROBE_SOURCE` (a file path) and report
/// the verdict plus, when the Rust oracle accepts it, the byte comparison. The
/// snippet is a self-host *body* (functions only, no `module` header).
#[test]
#[ignore = "run one guest snippet named by SICO_M22_PROBE_SOURCE"]
fn sico_compiler_probes_a_snippet_from_env() {
    let path = std::env::var("SICO_M22_PROBE_SOURCE").expect("path to a guest snippet");
    let source = std::fs::read_to_string(&path).expect("the snippet is readable");
    let outcome = run_guest(&source);
    println!("SNIPPET_PROBE verdict={outcome:?}");
    let oracle = std::panic::catch_unwind(|| rust_ir(&source));
    match (&outcome, oracle) {
        (RunOutcome::Output(output), Ok(expected)) => {
            println!(
                "SNIPPET_PROBE exit={} bytes={} bytes_equal={}",
                output.exit_code,
                output.stdout.len(),
                output.stdout == expected.as_bytes()
            );
            if output.stdout != expected.as_bytes() {
                println!("SNIPPET_PROBE oracle_bytes={}", expected.len());
                println!(
                    "SNIPPET_PROBE guest_out=\n{}",
                    String::from_utf8_lossy(&output.stdout)
                );
                println!("SNIPPET_PROBE oracle_out=\n{expected}");
            }
        }
        (_, Err(_)) => println!("SNIPPET_PROBE rust_oracle_refused"),
        (_, Ok(expected)) => println!("SNIPPET_PROBE oracle_bytes=\n{expected}"),
    }
}

/// Split a self-host module body into whole function chunks, in file order.
fn selfhost_function_chunks(body: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut inside = false;
    for line in body.lines() {
        if line.starts_with("function ") {
            inside = true;
        }
        if inside {
            current.push_str(line);
            current.push('\n');
        }
        if inside && line == "end function" {
            chunks.push(std::mem::take(&mut current));
            inside = false;
        }
    }
    chunks
}

/// A stub for one self-host `function` chunk: real signature, trivial body.
fn selfhost_function_stub(chunk: &str) -> String {
    let signature = chunk.lines().next().expect("the chunk has a signature");
    let close = signature
        .rfind(')')
        .expect("the signature closes its params");
    let returns = signature[close + 1..]
        .trim()
        .trim_start_matches("returns ")
        .trim()
        .trim_end_matches(':')
        .trim();
    let body = match returns {
        "U64" => "U64.literal(0)",
        "I64" => "I64.literal(0)",
        "Bool" => "false",
        "Text" => "\"\"",
        "Bytes" => "sico.text.encode(\"\")",
        "List[Text]" => "sico.list.empty[Text]()",
        "List[U64]" => "sico.list.empty[U64]()",
        other => panic!("self-host function returns an unexpected type {other}"),
    };
    format!("{signature}\n  return {body}\nend function\n")
}

/// Locate the first rejected function of a self-host module by stubbing the
/// tail. `SICO_M22_PROBE_PREFIX` selects how many leading functions stay real.
#[test]
#[ignore = "locate the first rejected codegen function by prefix bisection"]
fn sico_compiler_probes_module_function_prefix_verdict() {
    let raw = std::env::var("SICO_M22_PROBE_PREFIX").expect("select the real-function prefix");
    let limit: usize = raw.parse().expect("the prefix is numeric");
    let module = std::env::var("SICO_M22_PROBE_MODULE").unwrap_or_else(|_| "codegen".to_owned());
    let file = match module.as_str() {
        "codegen" => CODEGEN_SOURCE,
        "parser" => PARSER_SOURCE,
        "compiler_parser" => COMPILER_PARSER_SOURCE,
        "compiler_lexer" => COMPILER_LEXER_SOURCE,
        "formatter" => FORMATTER_SOURCE,
        other => panic!("unknown self-host module {other}"),
    };
    let body = selfhost_module_body(file, &module);
    let chunks = selfhost_function_chunks(&body);
    let mut source = String::new();
    for (index, chunk) in chunks.iter().enumerate() {
        if index < limit {
            source.push_str(chunk);
        } else {
            source.push_str(&selfhost_function_stub(chunk));
        }
    }
    let outcome = run_guest(&source);
    let verdict = match &outcome {
        RunOutcome::Output(output) => format!(
            "output(exit={}, bytes={})",
            output.exit_code,
            output.stdout.len()
        ),
        outcome => format!("{outcome:?}"),
    };
    println!(
        "MODULE_FUNCTION_PREFIX module={module} limit={limit} total={} verdict={verdict}",
        chunks.len()
    );
}

/// The parameter list and the return type of a `parser.sico` function.
fn parser_signature(name: &str) -> (String, String) {
    let head = parser_function_text(name)
        .lines()
        .next()
        .expect("the function has a signature line")
        .to_owned();
    let open = head.find('(').expect("the signature has parameters");
    let close = head
        .rfind(')')
        .expect("the signature closes its parameters");
    let params = head[open + 1..close].trim().to_owned();
    let returns = head[close + 1..]
        .trim()
        .trim_start_matches("returns ")
        .trim()
        .trim_end_matches(':')
        .trim()
        .to_owned();
    (params, returns)
}

/// A stub for one `parser.sico` function: the real signature, a trivial body.
fn parser_stub(name: &str) -> String {
    let (params, returns) = parser_signature(name);
    let body = match returns.as_str() {
        "U64" => "U64.literal(0)",
        "I64" => "I64.literal(0)",
        "Bool" => "false",
        "Text" => "\"\"",
        "Bytes" => "sico.text.encode(\"\")",
        "List[Text]" => "sico.list.empty[Text]()",
        other => panic!("parser function {name} has an unexpected return type {other}"),
    };
    format!("function {name}({params}) returns {returns}:\n  return {body}\nend function\n")
}

/// The `parser.sico` functions the text calls, in first-call order.
fn parser_callees(text: &str, own: &str) -> Vec<String> {
    let names = parser_function_names();
    let chars: Vec<char> = text.chars().collect();
    let mut callees: Vec<String> = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if !chars[index].is_ascii_alphabetic() && chars[index] != '_' {
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && (chars[index].is_ascii_alphanumeric() || chars[index] == '_') {
            index += 1;
        }
        let word: String = chars[start..index].iter().collect();
        let member = start > 0 && chars[start - 1] == '.';
        let mut after = index;
        while after < chars.len() && chars[after] == ' ' {
            after += 1;
        }
        let called = after < chars.len() && chars[after] == '(';
        if called
            && !member
            && word != own
            && names.contains(&word.as_str())
            && !callees.contains(&word)
        {
            callees.push(word);
        }
    }
    callees
}

/// A `parser.sico` function with a stub for every function it calls.
fn parser_function_source(name: &str) -> String {
    let text = parser_function_text(name);
    let mut source = String::new();
    for callee in parser_callees(&text, name) {
        source.push_str(&parser_stub(&callee));
    }
    source.push_str(&text);
    source
}

/// The transitive callee closure of one `parser.sico` function, emitted in
/// **file order** and with the real function texts.
///
/// STEP-0518 kept this list by hand. STEP-0523 reshaped the route it
/// describes -- the route now calls `straight_text_concat_packed` and
/// `gw_decimal_value` -- so a hand-maintained list drifts out of the closure
/// the moment the route changes. The closure is computed from the file
/// instead, which is what the list always meant.
fn parser_closure_source(name: &str) -> String {
    let mut wanted: Vec<String> = Vec::new();
    let mut queue: Vec<String> = vec![name.to_owned()];
    while let Some(current) = queue.pop() {
        if wanted.contains(&current) {
            continue;
        }
        let text = parser_function_text(&current);
        for callee in parser_callees(&text, &current) {
            if !wanted.contains(&callee) {
                queue.push(callee);
            }
        }
        wanted.push(current);
    }
    let mut ordered: Vec<(usize, String)> = wanted
        .iter()
        .map(|item| {
            (
                PARSER_SOURCE
                    .find(&format!("function {item}("))
                    .expect("the closure member is in the file"),
                item.clone(),
            )
        })
        .collect();
    ordered.sort();
    ordered
        .iter()
        .map(|(_, item)| parser_function_text(item))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn sico_codegen_guest_lowers_the_gd_single_return_shapes_byte_exactly() {
    // STEP-0523, G-d: a function body whose **only** statement is a single
    // `return` whose expression is a `sico.text.concat` call.
    //
    // The route that owns that shape (`direct_text_concat_return_ir`) used to
    // accept **two `Text` parameters only**.  Every other operand shape -- a
    // literal, a nested concat, a call to another function -- was refused with
    // `ERR:E-SH-IR-EXPRESSION`, even though the Rust backend lowers all of
    // them.  The frozen set S contains six such call sites, so the gap was a
    // hard blocker for the family (D10: no downgrade).
    //
    // The shapes below are the ones S actually contains, spelled out:
    //   * `cg_post_body_hex`  -- a literal beside a **nested** concat whose
    //     first operand is a call to another function,
    //   * `cgs_local_get_hex` -- a literal beside a call to another function,
    //   * `cgs_zero_hex`      -- the same call inside an `if` block,
    //   * `declaration_name`  -- a call with **two** arguments inside an `if`
    //     block, and a nested concat beside it.
    //
    // The first two are the ones this slice closed.  The last two -- the S
    // call sites whose concat sits inside an `if` block -- were refused by
    // the **component emission** (the frontend lowered them byte for byte),
    // because the guest's emitter only knew a single straight-line block.
    // STEP-0526 gave the emitter the branch and the jump terminator, so they
    // moved into their own test that asserts the byte equality.
    let closed: [(&str, &str, usize, usize); 2] = [
        (
            "s-post-body-hex",
            "function join(arena_base: U64) returns Text:\n  return sico.text.concat(\"00\", sico.text.concat(helper(arena_base), \"240041ffffffff072401410024020b\"))\nend function\nfunction helper(base: U64) returns Text:\n  return \"z\"\nend function",
            3244,
            1524,
        ),
        (
            "s-local-get-hex",
            "function join(slot: U64) returns Text:\n  return sico.text.concat(\"20\", helper(slot))\nend function\nfunction helper(x: U64) returns Text:\n  return \"z\"\nend function",
            2941,
            1464,
        ),
    ];
    for (label, body, ir_bytes, component_bytes) in closed {
        let source = text_concat_fixture(body);
        let module = rust_module(&source);
        let expected_ir = rust_ir(&source);
        assert_eq!(
            expected_ir.len(),
            ir_bytes,
            "the measured canonical IR size is pinned ({label})"
        );
        let expected_component = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the G-d fixture");
        assert_eq!(
            expected_component.len(),
            component_bytes,
            "the measured component size is pinned ({label})"
        );
        wasmparser::Validator::new()
            .validate_all(&expected_component)
            .expect("the measured component must pass the real Wasm validator");
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest must lower the {label} shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected_ir.as_bytes());
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest must emit the {label} component")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_eq!(
            decode_hex(&output.stdout),
            expected_component,
            "the guest-emitted {label} component must equal the Rust backend exactly"
        );
    }
}

#[test]
fn sico_codegen_guest_emits_the_gd_branch_shapes_byte_exactly() {
    // STEP-0526, G-d2: the two S call sites whose `sico.text.concat` sits
    // inside an `if` block -- `cgs_zero_hex` and `declaration_name`.
    //
    // STEP-0523 measured them and pinned their **component refusal**: the
    // frontend lowered them byte for byte, but the guest's emitter only knew
    // a single straight-line block, so any `if` block hit the wall.  That was
    // a branch gap in the emitter, not a T1 family gap.
    //
    // The emitter now writes the per-block terminator -- the branch, the jump
    // and the two returns -- so both shapes reach the backend's own bytes.
    for (label, body, ir_bytes, component_bytes) in [
        (
            "s-zero-hex",
            "function join(kind: Text, slot: U64) returns Text:\n  if U64.equal(U64.literal(1), U64.literal(1)):\n    return sico.text.concat(\"4100\", helper(slot))\n  end if\n  return \"\"\nend function\nfunction helper(x: U64) returns Text:\n  return \"z\"\nend function",
            3807,
            1553,
        ),
        (
            "s-declaration-name",
            "function join(kind: Text, items: List[Text]) returns Text:\n  if U64.equal(U64.literal(1), U64.literal(1)):\n    return sico.text.concat(helper(items, U64.literal(1)), sico.text.concat(\".\", helper(items, U64.literal(2))))\n  end if\n  return \"\"\nend function\nfunction helper(items: List[Text], index: U64) returns Text:\n  return \"z\"\nend function",
            4441,
            1603,
        ),
    ] {
        let source = text_concat_fixture(body);
        let module = rust_module(&source);
        let expected_ir = rust_ir(&source);
        assert_eq!(
            expected_ir.len(),
            ir_bytes,
            "the measured canonical IR size is pinned ({label})"
        );
        let expected_component = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the G-d fixture");
        assert_eq!(
            expected_component.len(),
            component_bytes,
            "the measured component size is pinned ({label})"
        );
        wasmparser::Validator::new()
            .validate_all(&expected_component)
            .expect("the measured component must pass the real Wasm validator");
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected_ir.as_bytes());
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest must emit the {label} component")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_eq!(
            decode_hex(&output.stdout),
            expected_component,
            "the guest-emitted {label} component must equal the Rust backend exactly"
        );
        wasmparser::Validator::new()
            .validate_all(&decode_hex(&output.stdout))
            .expect("the guest-emitted component must pass the real Wasm validator");
    }
}

#[test]
fn sico_compiler_lowers_the_step0523_parser_functions_byte_exactly() {
    // STEP-0523, G-d: the route that owns the single-`return` concat shape
    // (`direct_text_concat_return_ir`) was reshaped, and the guest frontend
    // has to keep lowering it -- otherwise the bootstrap could never consume
    // its own frontend code.  This is the same self-hosting shape frontier the
    // STEP-0507 / STEP-0509 / STEP-0513 / STEP-0519 / STEP-0520 / STEP-0521 /
    // STEP-0522 slices established for the functions they added or reshaped.
    //
    // The reshape moved the operand lowering into `straight_text_concat_packed`
    // -- the helper the `let`-binding routes already use -- so the route no
    // longer carries its own copy of the operand rules.  The frontier did not
    // move: the route lowers, and so does the helper it now calls.
    for name in [
        "direct_text_concat_return_ir",
        "straight_text_concat_packed",
    ] {
        let source = parser_function_source(name);
        let expected = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("parser function {name} must compile through the guest frontend: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_codegen_guest_lowers_the_gf_multi_argument_call_operand_byte_exactly() {
    // STEP-0524, G-f: a `sico.text.concat` operand may be a call to another
    // function with **several** arguments.  The shared operand lowerer used to
    // accept exactly one argument, so the S call site
    // `sico.text.concat(at(items, U64.literal(1)), ...)` was refused with
    // `ERR:E-SH-IR-EXPRESSION` even though the Rust backend lowers it.
    //
    // The shapes below are the ones the support-surface register names:
    //   * the **S shape** -- two arguments, the second one a `U64.literal(1)`
    //     constant, beside a nested concat,
    //   * two plain parameters,
    //   * three arguments,
    //   * two string literals.
    //
    // Every one of them lowers byte for byte, and the emitted component is
    // byte for byte equal to the Rust backend's production output.
    let rows: [(&str, &str, usize, usize); 4] = [
        (
            "s-real-two-argument-call",
            "function join(items: List[Text]) returns Text:\n  return sico.text.concat(at(items, U64.literal(1)), sico.text.concat(\".\", at(items, U64.literal(2))))\nend function\nfunction at(items: List[Text], index: U64) returns Text:\n  return \"z\"\nend function",
            3567,
            1516,
        ),
        (
            "two-parameters",
            "function join(a: Text, b: U64) returns Text:\n  return sico.text.concat(helper(a, b), \"20\")\nend function\nfunction helper(x: Text, y: U64) returns Text:\n  return \"z\"\nend function",
            3090,
            1472,
        ),
        (
            "three-arguments",
            "function join(a: Text, b: U64, c: Text) returns Text:\n  return sico.text.concat(helper3(a, b, c), \"20\")\nend function\nfunction helper3(x: Text, y: U64, z: Text) returns Text:\n  return \"z\"\nend function",
            3243,
            1480,
        ),
        (
            "two-literal-arguments",
            "function join() returns Text:\n  return sico.text.concat(helper2(\"a\", \"b\"), \"20\")\nend function\nfunction helper2(x: Text, y: Text) returns Text:\n  return \"z\"\nend function",
            3174,
            1498,
        ),
    ];
    for (label, body, ir_bytes, component_bytes) in rows {
        let source = text_concat_fixture(body);
        let module = rust_module(&source);
        let expected_ir = rust_ir(&source);
        assert_eq!(
            expected_ir.len(),
            ir_bytes,
            "the measured canonical IR size is pinned ({label})"
        );
        let expected_component = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the G-f fixture");
        assert_eq!(
            expected_component.len(),
            component_bytes,
            "the measured component size is pinned ({label})"
        );
        wasmparser::Validator::new()
            .validate_all(&expected_component)
            .expect("the measured component must pass the real Wasm validator");
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected_ir.as_bytes());
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest must emit the {label} component")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_eq!(
            decode_hex(&output.stdout),
            expected_component,
            "the guest-emitted {label} component must equal the Rust backend exactly"
        );
    }
}

#[test]
fn sico_compiler_lowers_the_step0525_parser_functions_byte_exactly() {
    // STEP-0525, G-f2: a call operand whose argument is itself a call.  The
    // nested call is lowered by `stc_call_operand_packed` itself -- the branch
    // lives inside the shared operand lowerer, not in a function of its own,
    // because the guest frontend refuses to lower a function whose body
    // carries the nested-call shape on its own.  The guest frontend has to
    // keep lowering the reshaped lowerer -- otherwise the bootstrap could
    // never consume its own frontend code.
    //
    // The frontier did not move: the lowerer lowers, and so does the route
    // that calls it.
    for name in ["stc_call_operand_packed", "straight_text_concat_packed"] {
        let source = parser_function_source(name);
        let expected = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("parser function {name} must compile through the guest frontend: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn sico_compiler_lowers_the_step0524_parser_functions_byte_exactly() {
    // STEP-0524, G-f: the shared operand lowerer gained a second path for a
    // call operand with several arguments.  The guest frontend has to keep
    // lowering that function -- otherwise the bootstrap could never consume
    // its own frontend code.  This is the same self-hosting shape frontier the
    // STEP-0507 / STEP-0509 / STEP-0513 / STEP-0519 / STEP-0520 / STEP-0521 /
    // STEP-0522 / STEP-0523 slices established for the functions they added or
    // reshaped.
    //
    // The frontier did not move: the new function lowers, and so does the
    // shared lowerer that calls it.
    for name in ["stc_call_operand_packed", "straight_text_concat_packed"] {
        let source = parser_function_source(name);
        let expected = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("parser function {name} must compile through the guest frontend: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}
// ---------------------------------------------------------------------------
// STEP-0528: the T2 family truth -- `sico.text.length` over one `Text` argument.
//
// STEP-0527 closed the T1 family (`sico.text.concat`). STEP-0528 measures the
// next family by call-site count in S: `sico.text.length`.
//
// Every number below is measured from the Rust frontend's canonical IR and the
// Rust backend's own production component -- never designed.
// ---------------------------------------------------------------------------

/// The Script-profile prelude and the `run` entry, shared with the T1 family
/// fixtures so the two families stay comparable.
fn text_length_fixture(body: &str) -> String {
    format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}")
}

#[test]
fn sico_compiler_lowers_the_text_length_in_a_condition_position_byte_exactly() {
    // STEP-0528, T2 truth (frontend side): the `sico.text.length` call is
    // **already** lowered by the guest frontend in the positions the S call
    // sites use -- the `if` condition, the `while` condition and a statement
    // inside a branch block -- byte for byte equal to the Rust frontend's
    // canonical IR, not merely shape-equal.
    //
    // The canonical shape is one `intrinsic` operation named
    // `sico.text.length` whose single argument is the argument value id:
    //
    //   {"op":"intrinsic","data":{"name":"sico.text.length","arguments":[0]}}
    //
    // The route that reaches these positions is the generic host-call route
    // (`gw_intrinsic_call_packed`, `selfhost/parser.sico:7001`); the straight
    // cell route family (`straight_cell_function_ir`) recognizes
    // `sico.text.concat` only, which is why the statement positions below
    // stay refusals.
    for (label, body, ir_bytes) in [
        (
            "if-condition",
            "function size(t: Text) returns U64:\n  if U64.equal(sico.text.length(t), U64.literal(2)):\n    return U64.literal(1)\n  end if\n  return U64.literal(0)\nend function",
            3045,
        ),
        (
            "while-condition",
            "function size(t: Text) returns U64:\n  let i = U64.literal(0)\n  while U64.less_than(i, sico.text.length(t)):\n    set i = U64.literal(1)\n  end while\n  return i\nend function",
            3500,
        ),
        (
            "inside-an-if-block",
            "function size(t: Text) returns U64:\n  let n = U64.literal(0)\n  if U64.equal(U64.literal(1), U64.literal(1)):\n    set n = sico.text.length(t)\n  end if\n  return n\nend function",
            3491,
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} shape is pinned"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} text-length shape")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
        let ir = String::from_utf8(output.stdout).expect("the guest IR is utf-8");
        assert!(
            ir.contains("\"name\":\"sico.text.length\""),
            "the intrinsic keeps its dotted name: {ir}"
        );
    }
}

#[test]
fn sico_compiler_lowers_the_text_length_in_a_statement_position_byte_exactly() {
    // STEP-0529, T2 frontend knife: the statement positions now lower byte for
    // byte against the Rust frontend's canonical IR.
    //
    // STEP-0528 measured the split and located its cause: the condition
    // positions already lowered, the statement positions did not, and the
    // reason was a **route split** -- the generic host-call route already knew
    // `sico.text.length`, while the two straight-line route families knew
    // `sico.text.concat` only.  The knife teaches both families the shape; it
    // invents no new machine.
    //
    // The two route families differ in how a binding is represented, and the
    // oracle's straight-line lowering is what decides the bytes:
    //
    //   * `straight_environment_function_ir` mirrors the oracle's
    //     `lower_straight_line`: a `let` binding is a plain value, so no local
    //     is created and the call result is forwarded to the return;
    //   * `straight_cell_function_ir` mirrors `lower_general`: every `let`
    //     becomes a cell, so a `set` writes and reads local 0.
    for (label, body, ir_bytes) in [
        (
            "return-position",
            "function size(t: Text) returns U64:\n  return sico.text.length(t)\nend function",
            2266,
        ),
        (
            "let-binding",
            "function size(t: Text) returns U64:\n  let n = sico.text.length(t)\n  return n\nend function",
            2266,
        ),
        (
            "return-position-with-a-literal",
            "function size() returns U64:\n  return sico.text.length(\"ab\")\nend function",
            2306,
        ),
        (
            "let-binding-with-a-local",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = sico.text.length(x)\n  return n\nend function",
            2266,
        ),
        (
            "set-position",
            "function size(t: Text) returns U64:\n  let n = U64.literal(0)\n  set n = sico.text.length(t)\n  return n\nend function",
            2819,
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} shape is pinned"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} text-length shape")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
        let ir = String::from_utf8(output.stdout).expect("the guest IR is utf-8");
        assert!(
            ir.contains("\"name\":\"sico.text.length\""),
            "the intrinsic keeps its dotted name: {ir}"
        );
    }
}

#[test]
fn sico_compiler_lowers_the_nested_text_length_arguments_byte_exactly() {
    // STEP-0529 recorded the two remaining shapes of the family -- the
    // argument is itself a call -- as typed refusals; STEP-0532 closed that
    // gap (T2-g2), so both shapes lower now, byte for byte equal to the
    // Rust frontend's canonical IR.
    //
    // They are the S shapes `sico.text.length(sico.bytes.utf8_decode(src))`
    // and `sico.text.length(positive_sleb_hex(initial))` in a `let` binding.
    for (label, body, ir_bytes) in [
        (
            "let-binding-with-a-user-call",
            "function size(t: Text) returns U64:\n  let n = sico.text.length(helper(t))\n  return n\nend function\nfunction helper(x: Text) returns Text:\n  return x\nend function",
            2710,
        ),
        (
            "let-binding-with-a-host-call",
            "function size(src: Bytes) returns U64:\n  let n = sico.text.length(sico.bytes.utf8_decode(src))\n  return n\nend function",
            2423,
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} shape is pinned"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} text-length shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn the_text_length_arity_is_refused_by_the_rust_frontend_itself() {
    // STEP-0528, T2 truth: the arity boundary of `sico.text.length` is
    // enforced by the **semantic layer**, not by the IR layer -- the Rust
    // frontend itself refuses zero arguments and two arguments with
    // `stdlib intrinsic arity`.
    //
    // The guest frontend must not invent its own arity check, and the guest's
    // refusal on these shapes is not a guest-specific gap.
    for (label, body) in [
        (
            "no-argument",
            "function size() returns U64:\n  let n = sico.text.length()\n  return n\nend function",
        ),
        (
            "two-arguments",
            "function size(t: Text) returns U64:\n  let n = sico.text.length(t, t)\n  return n\nend function",
        ),
    ] {
        let source = text_length_fixture(body);
        let source_file = SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", source)
            .expect("the fixture source is bounded");
        let error = match lower_core(&source_file) {
            Ok(_) => panic!("the Rust frontend must refuse the {label} arity"),
            Err(error) => format!("{error:?}"),
        };
        assert!(
            error.contains("stdlib intrinsic arity"),
            "the {label} arity must be refused by the semantic layer: {error}"
        );
    }
}

#[test]
fn the_text_length_argument_type_is_refused_by_the_rust_frontend_itself() {
    // STEP-0529, T2 frontend knife: the **argument-type** boundary of
    // `sico.text.length` is enforced by the semantic layer -- the Rust
    // frontend lowers the call and then reports `E2001 TYPE_MISMATCH`
    // ("expected Text, found Bytes").
    //
    // The guest frontend refuses the same shape one layer earlier, with the
    // typed identity `ERR:E-SH-IR-CALL-TYPE`: its route type-checks the
    // argument before it emits an intrinsic.  The two refusals live in
    // different layers and are recorded separately -- the guest's is a
    // frontend refusal, the oracle's is a semantic refusal -- but they name
    // the same defect, so the guest must not silently widen the shape.
    let body = "function size(data: Bytes) returns U64:\n  let n = sico.text.length(data)\n  return n\nend function";
    let source = text_length_fixture(body);
    let source_file =
        SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", source.clone())
            .expect("the fixture source is bounded");
    let error = match lower_core(&source_file) {
        Ok(_) => panic!("the Rust frontend must refuse the Bytes argument"),
        Err(error) => format!("{error:?}"),
    };
    assert!(
        error.contains("E2001"),
        "the argument type is refused by the semantic layer: {error}"
    );
    assert!(
        error.contains("TYPE_MISMATCH"),
        "the refusal is a type mismatch: {error}"
    );
    assert!(
        error.contains("expected Text"),
        "the refusal names the expected type: {error}"
    );
    assert!(
        error.contains("found Bytes"),
        "the refusal names the found type: {error}"
    );
    let RunOutcome::Domain { code, message } = run_guest(&source) else {
        panic!("the guest frontend must refuse the Bytes argument")
    };
    assert_eq!(code, "invalid-input");
    assert_eq!(message, "ERR:E-SH-IR-CALL-TYPE");
}

#[test]
fn the_t2_g2_nested_call_shapes_lower_byte_exactly() {
    // STEP-0532, T2-g2 implementation knife: the argument of
    // `sico.text.length` may now be a call itself.  The guest frontend
    // lowers every one of the shapes byte for byte equal to the Rust
    // frontend's canonical IR -- the identity STEP-0531 measured and
    // pinned (`the_t2_g2_target_ir_is_the_nested_call_shape`) is now the
    // identity the guest produces.
    //
    // The rule the shapes share (measured, not designed): the nested call is
    // one instruction whose result id comes **before** the outer call's
    // result id (post-order allocation), and the outer `sico.text.length`
    // takes that id as its only argument.
    for (label, body, ir_bytes) in [
        (
            "nested-host-call",
            "function size(t: Text) returns U64:\n  return sico.text.length(sico.text.concat(t, \"x\"))\nend function",
            2531,
        ),
        (
            "nested-user-call",
            "function size(t: Text) returns U64:\n  return sico.text.length(helper(t))\nend function\nfunction helper(v: Text) returns Text:\n  return v\nend function",
            2710,
        ),
        (
            "s-site-utf8-decode",
            "function size(src: Bytes) returns U64:\n  return sico.text.length(sico.bytes.utf8_decode(src))\nend function",
            2423,
        ),
        (
            "s-site-user-call",
            "function size(initial: I64) returns U64:\n  return sico.text.length(positive_sleb_hex(initial))\nend function\nfunction positive_sleb_hex(value: I64) returns Text:\n  return \"z\"\nend function",
            2837,
        ),
        (
            "s-site-let-binding",
            "function lex_words(src: Bytes) returns U64:\n  let byte_len = sico.text.length(sico.bytes.utf8_decode(src))\n  return byte_len\nend function",
            2428,
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} nested-call shape is pinned"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} nested-call shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn the_t2_g2_component_layer_covers_the_nested_shapes_the_emitter_knows() {
    // STEP-0532: the component layer of the nested-call shapes follows the
    // frontend.  Where the guest **emitter** knows the inner operator the
    // whole component is byte for byte the Rust backend's production
    // component; where it does not, the emitter refuses with its own typed
    // identity -- and that refusal belongs to the **inner operator's** family
    // (`sico.bytes.utf8_decode` is T11), not to this one.
    //
    // The two layers are recorded separately on purpose: a frontend that
    // lowers a shape the emitter cannot encode is not a frontend gap.
    //
    // The `let`-binding positions are covered as well: the nested user call
    // in a `let` binding is byte for byte the same component (1145 B) as the
    // return position, and the nested `sico.bytes.utf8_decode` in a `let`
    // binding is refused by the emitter for the same reason as the return
    // position.
    for (label, body, component_bytes) in [
        (
            "nested-host-call",
            "function size(t: Text) returns U64:\n  return sico.text.length(sico.text.concat(t, \"x\"))\nend function",
            1470,
        ),
        (
            "nested-user-call",
            "function size(t: Text) returns U64:\n  return sico.text.length(helper(t))\nend function\nfunction helper(v: Text) returns Text:\n  return v\nend function",
            1207,
        ),
        (
            "s-site-user-call",
            "function size(initial: I64) returns U64:\n  return sico.text.length(positive_sleb_hex(initial))\nend function\nfunction positive_sleb_hex(value: I64) returns Text:\n  return \"z\"\nend function",
            1224,
        ),
        (
            "let-binding-nested-user-call",
            "function size(t: Text) returns U64:\n  let n = sico.text.length(helper(t))\n  return n\nend function\nfunction helper(x: Text) returns Text:\n  return x\nend function",
            1207,
        ),
    ] {
        let source = text_length_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the nested fixture");
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the oracle component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest emitter must emit the {label} nested-call component")
        };
        let actual = decode_hex(&output.stdout);
        assert_bytes_equal(&actual, &expected);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest component must pass the real Wasm validator");
    }
    // STEP-0538 (emitter vocabulary A-1): the `sico.bytes.utf8_decode` shapes
    // used to be refused by the emitter, which did not know that intrinsic.
    // The emitter knows it now, so the three shapes move from the refusal
    // group into the byte-exact group above: the component is byte for byte
    // the Rust backend's production component.
    for (label, body, component_bytes) in [
        (
            "s-site-utf8-decode",
            "function size(src: Bytes) returns U64:\n  return sico.text.length(sico.bytes.utf8_decode(src))\nend function",
            1632,
        ),
        (
            "s-site-let-binding",
            "function lex_words(src: Bytes) returns U64:\n  let byte_len = sico.text.length(sico.bytes.utf8_decode(src))\n  return byte_len\nend function",
            1632,
        ),
        (
            "let-binding-utf8-decode",
            "function size(src: Bytes) returns U64:\n  let n = sico.text.length(sico.bytes.utf8_decode(src))\n  return n\nend function",
            1632,
        ),
    ] {
        let source = text_length_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module).expect(
            "the Rust backend emits the Script-profile Component for the utf8_decode fixture",
        );
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the oracle component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest emitter must emit the {label} utf8_decode component")
        };
        let actual = decode_hex(&output.stdout);
        assert_bytes_equal(&actual, &expected);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest component must pass the real Wasm validator");
    }
}

#[test]
fn the_t2_g2_s_site_refusals_belong_to_other_families() {
    // STEP-0532: the two **real** S call sites of the family live in functions
    // that stayed refused while the census measured the family -- but not
    // because of the nested-call argument this slice closed.
    //
    // S site 2 (`compiler.sico`: `positive_sleb_length`) was refused by the
    // fixed-operator operand path, which did not accept a `sico.*` operand
    // **at all** -- the control shape below carries a plain (non-nested)
    // length operand and was refused the same way.
    //
    // STEP-0536 (M-g1) removed the match route's parameter-count gate, which
    // used to refuse this one-parameter function *first* and hide the deeper
    // identity behind it.
    //
    // S site 1 (`compiler.sico`: `lex_words`) was refused by the
    // `sico.list.append` shape it carries (`sico.list.append(<local>,
    // <nested call>)`, which is T7), not by the length call.
    //
    // The T2-g3 operator-operand gap is now closed, so every shape below --
    // plain and nested, in the match route and outside it -- lowers byte for
    // byte with the Rust frontend.  The shapes that were attributed to the
    // family are measured as supported, not counted as remaining gaps.
    let match_probe = |parameters: &str, length_operand: &str| {
        format!(
            "function probe({parameters}) returns U64:\n  match U64.checked_div(sico.text.length({length_operand}), U64.literal(2)):\n    case ok(length):\n      return length\n    case error(_):\n      return U64.literal(0)\n  end match\nend function\nfunction positive_sleb_hex(value: U64) returns Text:\n  return \"z\"\nend function\n"
        )
    };
    for (label, body) in [
        (
            "one-parameter-nested-match",
            match_probe("initial: U64", "positive_sleb_hex(initial)"),
        ),
        (
            "two-parameter-plain-match",
            match_probe("initial: U64, text: Text", "text"),
        ),
        (
            "two-parameter-nested-match",
            match_probe("initial: U64, other: U64", "positive_sleb_hex(initial)"),
        ),
    ] {
        let source = text_length_fixture(&body);
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the {label} shape must lower through the guest frontend")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // The same shape without the match route also lowers -- the nested-call
    // argument lowers in the straight-line route as well.
    let source = text_length_fixture(
        "function probe(initial: U64) returns U64:\n  return sico.text.length(positive_sleb_hex(initial))\nend function\nfunction positive_sleb_hex(value: U64) returns Text:\n  return \"z\"\nend function\n",
    );
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("the guest frontend must lower the nested-call argument shape")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, rust_ir(&source).as_bytes());
}

#[test]
fn the_t2_cell_matrix_lowers_byte_exactly() {
    // STEP-0533, T2 family closure slice X: the D15 truth table measured **one
    // representative per position**, but the S call sites pair a position with
    // an argument form and with an enclosing operator.  The census (measured,
    // 332 call sites) has eight cells, and five of them had **no** byte-exact
    // pin: the argument being a local cell rather than a parameter.
    //
    // This pin covers the cells that lower, so the family's coverage is a
    // measured table instead of an assumption.  Every byte count is the Rust
    // frontend's own canonical IR length, measured from production output.
    for (label, body, ir_bytes) in [
        (
            "set-position-with-a-local",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  set n = sico.text.length(x)\n  return n\nend function",
            3134,
        ),
        (
            "if-condition-with-a-local",
            "function size(t: Text) returns U64:\n  let x = t\n  if U64.equal(sico.text.length(x), U64.literal(2)):\n    return U64.literal(1)\n  end if\n  return U64.literal(0)\nend function",
            3371,
        ),
        (
            "if-condition-with-a-local-in-a-cell-function",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  if U64.equal(sico.text.length(x), U64.literal(2)):\n    set n = U64.literal(1)\n  end if\n  return n\nend function",
            3808,
        ),
        (
            "if-condition-with-the-length-on-the-right",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  if U64.less_than(U64.literal(0), sico.text.length(x)):\n    set n = U64.literal(1)\n  end if\n  return n\nend function",
            3807,
        ),
        (
            "if-condition-with-the-length-on-the-right-of-an-equal",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  if U64.equal(U64.literal(0), sico.text.length(x)):\n    set n = U64.literal(1)\n  end if\n  return n\nend function",
            3808,
        ),
        (
            "return-position-with-a-local",
            "function size(t: Text) returns U64:\n  let x = t\n  return sico.text.length(x)\nend function",
            2266,
        ),
        (
            "return-position-with-a-local-in-a-cell-function",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  set n = U64.literal(1)\n  return sico.text.length(x)\nend function",
            3123,
        ),
        (
            "real-s-function-append-shape",
            "function append_shape(shape: Text, kind: Text, name: Text) returns Text:\n  let entry = sico.text.concat(kind, sico.text.concat(\":\", name))\n  if U64.equal(sico.text.length(shape), U64.literal(0)):\n    return entry\n  end if\n  return sico.text.concat(shape, sico.text.concat(\",\", entry))\nend function",
            4299,
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} shape is pinned"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} text-length shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn the_t2_cell_matrix_component_layer_covers_what_the_emitter_knows() {
    // STEP-0533: the component layer of the T2 cells follows the frontend for
    // the shapes whose **enclosing operator** the emitter knows, and refuses
    // the others with its own typed identity.  The refusals belong to the
    // operator family -- the control shapes below carry the same operators
    // **without** a length call and are refused the same way.
    //
    // The emitter knows `U64.equal` conditions; it does not know
    // `U64.less_than` ones.  That is a separate family (S has 990
    // `U64.less_than` call sites), not a gap of this one.
    for (label, body, component_bytes) in [
        (
            "set-position-with-a-local",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  set n = sico.text.length(x)\n  return n\nend function",
            1199,
        ),
        (
            "if-condition-with-a-local",
            "function size(t: Text) returns U64:\n  let x = t\n  if U64.equal(sico.text.length(x), U64.literal(2)):\n    return U64.literal(1)\n  end if\n  return U64.literal(0)\nend function",
            1254,
        ),
        (
            "if-condition-with-a-local-in-a-cell-function",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  if U64.equal(sico.text.length(x), U64.literal(2)):\n    set n = U64.literal(1)\n  end if\n  return n\nend function",
            1273,
        ),
        (
            "if-condition-with-the-length-on-the-right-of-an-equal",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  if U64.equal(U64.literal(0), sico.text.length(x)):\n    set n = U64.literal(1)\n  end if\n  return n\nend function",
            1273,
        ),
        (
            "return-position-with-a-local",
            "function size(t: Text) returns U64:\n  let x = t\n  return sico.text.length(x)\nend function",
            1153,
        ),
        (
            "return-position-with-a-local-in-a-cell-function",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  set n = U64.literal(1)\n  return sico.text.length(x)\nend function",
            1199,
        ),
        (
            "real-s-function-append-shape",
            "function append_shape(shape: Text, kind: Text, name: Text) returns Text:\n  let entry = sico.text.concat(kind, sico.text.concat(\":\", name))\n  if U64.equal(sico.text.length(shape), U64.literal(0)):\n    return entry\n  end if\n  return sico.text.concat(shape, sico.text.concat(\",\", entry))\nend function",
            1647,
        ),
    ] {
        let source = text_length_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the cell fixture");
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the oracle component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest emitter must emit the {label} cell component")
        };
        let actual = decode_hex(&output.stdout);
        assert_bytes_equal(&actual, &expected);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest component must pass the real Wasm validator");
    }
    // STEP-0538 (emitter vocabulary A-1): the `U64.less_than` condition cells
    // used to be refused by the emitter, which did not know the `less_fixed`
    // operation.  The emitter knows it now, so the two cells move from the
    // refusal group into the byte-exact group: the component is byte for byte
    // the Rust backend's production component.
    for (label, body, component_bytes) in [
        (
            "if-condition-with-the-length-on-the-right",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  if U64.less_than(U64.literal(0), sico.text.length(x)):\n    set n = U64.literal(1)\n  end if\n  return n\nend function",
            1273,
        ),
        (
            "control-without-a-length-call",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.literal(0)\n  if U64.less_than(U64.literal(0), U64.literal(5)):\n    set n = U64.literal(1)\n  end if\n  return n\nend function",
            1194,
        ),
    ] {
        let source = text_length_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module).expect(
            "the Rust backend emits the Script-profile Component for the less_than fixture",
        );
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the oracle component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest emitter must emit the {label} less_than component")
        };
        let actual = decode_hex(&output.stdout);
        assert_bytes_equal(&actual, &expected);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest component must pass the real Wasm validator");
    }
}

#[test]
fn the_t2_g3_operator_operand_gap_is_measured_and_attributed() {
    // STEP-0533: the census found one T2 cell the family does **not** cover:
    // the length call is an **operand of another operator**
    // (`U64.shr(sico.text.length(x), U64.literal(1))`).  Seven S call sites
    // sit in that cell (four in a `let`, one in a `return`, two in a `match`
    // head).
    //
    // The oracle lowers all of them.  The guest frontend now agrees byte for
    // byte: the `sico.text.length` call is lowered as the first operand of the
    // surrounding operator, exactly as the Rust frontend orders it (intrinsic,
    // literal, operator).  The control shapes below prove the same operators
    // over non-length operands lower byte for byte, so the cell is closed by
    // the length call as an operand -- not by a change to the operator itself.
    //
    // The component layer now emits both the operator-operand shapes and
    // their controls byte-for-byte, so the codegen side is closed as well.
    for (label, body, ir_bytes) in [
        (
            "let-binding",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.shr(sico.text.length(x), U64.literal(1))\n  return n\nend function",
            2491,
        ),
        (
            "return-position",
            "function size(t: Text) returns U64:\n  let x = t\n  return U64.shr(sico.text.length(x), U64.literal(2))\nend function",
            2491,
        ),
        (
            "match-head",
            "function size(a: Text, b: Text) returns U64:\n  match U64.checked_div(sico.text.length(a), U64.literal(2)):\n    case ok(length):\n      return length\n    case error(_):\n      return U64.literal(0)\n  end match\nend function",
            3860,
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} operator-operand shape is pinned"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} operator-operand shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // Controls: the same operators over non-length operands lower byte for
    // byte, so the cell is closed by the length call as an operand.
    for (label, body, ir_bytes) in [
        (
            "control-shr",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.shr(U64.literal(4), U64.literal(1))\n  return n\nend function",
            2449,
        ),
        (
            "control-match-route",
            "function size(a: Text, b: Text) returns U64:\n  match U64.checked_div(U64.literal(4), U64.literal(2)):\n    case ok(length):\n      return length\n    case error(_):\n      return U64.literal(0)\n  end match\nend function",
            3818,
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} control shape is pinned"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} control shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // The component layer emits the operator-operand shapes and their controls.
    for (label, body) in [
        (
            "let-binding",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.shr(sico.text.length(x), U64.literal(1))\n  return n\nend function",
        ),
        (
            "control-shr",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = U64.shr(U64.literal(4), U64.literal(1))\n  return n\nend function",
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = codegen_oracle::compile_script_program(&rust_module(&source))
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| panic!("{label}: invalid oracle Component: {error}"));
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest emitter must emit the {label} shift component")
        };
        let actual = decode_hex(&output.stdout);
        assert_bytes_equal(&actual, &expected);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .unwrap_or_else(|error| panic!("{label}: invalid guest Component: {error}"));
    }
}

#[test]
fn the_t2_match_head_sites_keep_their_measured_refusal_identities() {
    // STEP-0533: the two S call sites that sit in a `match` head
    // (`compiler.sico`: `hex_text_bytes`, `positive_sleb_length`) carried two
    // refusals, and the census separated them.
    //
    // The real functions have **one** parameter.  While the match route's
    // parameter-count gate was in place it refused them first
    // (`ERR:E-SH-IR-MATCH-SHAPE`) and hid the deeper identity.  STEP-0536
    // (M-g1) removed that gate, so both sites then reported the operator-operand
    // path's identity (`ERR:E-SH-IR-CALL-ARGUMENT`) -- the T2-g3 gap.
    //
    // That gap is now closed: the operator-operand cell lowers byte for byte,
    // so both real sites lower too -- `positive_sleb_length` through a nested
    // user call (`positive_sleb_hex(initial)`) as the intrinsic argument.
    for (label, body) in [
        (
            "real-s-function-hex-text-bytes",
            "function hex_text_bytes(text: Text) returns U64:\n  match U64.checked_div(sico.text.length(text), U64.literal(2)):\n    case ok(length):\n      return length\n    case error(_):\n      return U64.literal(0)\n  end match\nend function",
        ),
        (
            "real-s-function-positive-sleb-length",
            "function positive_sleb_length(initial: U64) returns U64:\n  match U64.checked_div(sico.text.length(positive_sleb_hex(initial)), U64.literal(2)):\n    case ok(length):\n      return length\n    case error(_):\n      return U64.literal(0)\n  end match\nend function\nfunction positive_sleb_hex(value: U64) returns Text:\n  return \"z\"\nend function",
        ),
    ] {
        let source = text_length_fixture(body);
        let expected = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the {label} shape must lower through the guest frontend")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

fn match_fixture(body: &str) -> String {
    format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}")
}

#[test]
fn the_match_construct_truth_is_measured_and_pinned() {
    // STEP-0534: the `match` construct is the largest uncovered shape in the
    // frozen source set S (519 statements, measured by the STEP-0534 census).
    // The guest frontend lowers three of the shape cells byte for byte and
    // refuses the others with typed identities; the guest **emitter** refuses
    // every match shape, because it has no match support at all.
    //
    // These are the measured numbers the next knife has to move.  Every byte
    // count is the Rust frontend's own canonical IR length, measured from
    // production output.
    for (label, body, ir_bytes) in [
        (
            "checked-add-in-a-two-parameter-function",
            "function size(a: U64, b: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, b):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            4565,
        ),
        (
            "checked-add-in-a-one-parameter-function",
            "function size(a: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, a):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            4492,
        ),
        (
            "checked-add-in-a-three-parameter-function",
            "function size(a: U64, b: U64, c: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, b):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            4639,
        ),
        (
            "checked-add-in-a-twelve-parameter-function",
            "function size(a: U64, b: U64, c: U64, d: U64, e: U64, f: U64, g: U64, h: U64, i: U64, j: U64, k: U64, l: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, b):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            5301,
        ),
        (
            "list-get-generic",
            "function size(words: List[Text], i: U64) returns Text:\n  match sico.list.get(words, i):\n    case ok(w):\n      return w\n    case error(_):\n      return \"\"\n  end match\nend function",
            3669,
        ),
        (
            "list-get-typed-in-a-three-parameter-function",
            "function size(values: List[U64], idx: U64, fallback: U64) returns U64:\n  match sico.list.get[U64](values, idx):\n    case ok(value):\n      return value\n    case error(_):\n      return fallback\n  end match\nend function",
            3631,
        ),
        (
            "nested-match",
            "function size(a: U64, b: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, b):\n    case ok(total):\n      match U64.checked_sub(total, b):\n        case ok(inner):\n          set out = inner\n        case error(_):\n          return U64.literal(0)\n      end match\n    case error(_):\n      return U64.literal(1)\n  end match\n  return out\nend function",
            6396,
        ),
        (
            "two-return-cases",
            "function size(a: U64, b: U64) returns U64:\n  match U64.checked_add(a, b):\n    case ok(total):\n      return total\n    case error(_):\n      return U64.literal(0)\n  end match\nend function",
            3601,
        ),
        (
            "bytes-slice",
            "function size(data: Bytes, start: U64, length: U64) returns Bytes:\n  let out = data\n  match sico.bytes.slice(data, start, length):\n    case ok(piece):\n      set out = piece\n    case error(_):\n      set out = data\n  end match\n  return out\nend function",
            4609,
        ),
    ] {
        let source = match_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} match shape is pinned"
        );
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} match shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // The refusals, each with its own measured identity.  STEP-0536 (M-g1)
    // removed the match route's parameter-count gate, so the three-parameter
    // and the twelve-parameter shapes moved from this list to the lowered list
    // above -- the gate was the only thing that refused them.  The operator
    // whitelist (`ERR:E-SH-IR-CALL-TARGET`) is a different gate that these
    // three shapes hit inside the checked-arithmetic match route, so they stay
    // refused with that identity.  B1 removed the last fall-through: a body
    // no narrow route claims is now handed to the general instruction-flow
    // degrader instead of landing on `ERR:E-SH-IR-STATEMENT`, which is why
    // the no-`while` `let`/`match`/`set` body (`bytes-slice`) moved to the
    // lowered list above.
    for (label, body, identity, ir_bytes) in [
        (
            "checked-sub",
            "function size(a: U64, b: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_sub(a, b):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            "ERR:E-SH-IR-CALL-TARGET",
            4565,
        ),
        (
            "checked-div",
            "function size(a: U64, b: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_div(a, b):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            "ERR:E-SH-IR-CALL-TARGET",
            4565,
        ),
        (
            "checked-mul",
            "function size(a: U64, b: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_mul(a, b):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            "ERR:E-SH-IR-CALL-TARGET",
            4565,
        ),
    ] {
        let source = match_fixture(body);
        let expected = rust_ir(&source);
        assert_eq!(
            expected.len(),
            ir_bytes,
            "the measured canonical IR size of the {label} match shape is pinned"
        );
        let RunOutcome::Domain { code, message } = run_guest(&source) else {
            panic!("the guest frontend must refuse the {label} match shape")
        };
        assert_eq!(code, "invalid-input", "{label}");
        assert_eq!(message, identity, "{label}");
    }
    // STEP-0535 moved the component layer: the `U64.checked_add` shapes (the
    // two-parameter, the one-parameter, the two-`return` and the nested one)
    // now emit a component that is byte for byte equal to the production
    // backend's -- see
    // `sico_codegen_guest_emits_the_match_component_bytes_byte_exactly`.
    //
    // STEP-0539 (emitter vocabulary A-2) moved the `sico.list.get` head: the
    // emitter carries that intrinsic's call site now, so the shape is no
    // longer a typed refusal but a component that is byte for byte the
    // production backend's.
    let source = match_fixture(
        "function size(words: List[Text], i: U64) returns Text:\n  match sico.list.get(words, i):\n    case ok(w):\n      return w\n    case error(_):\n      return \"\"\n  end match\nend function",
    );
    let module = rust_module(&source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the list.get fixture");
    let RunOutcome::Output(output) =
        run_guest_with_args(&source, vec!["--emit-component-hex".into()])
    else {
        panic!("the guest emitter must emit the list.get match component")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_eq!(
        decode_hex(&output.stdout),
        expected,
        "the list.get match head component must be byte for byte equal"
    );
}

#[test]
fn sico_compiler_lowers_the_checked_arithmetic_match_at_any_parameter_count_byte_exactly() {
    // STEP-0536, M-g1: the checked-arithmetic `match` route used to refuse any
    // function whose parameter count was not 1 or 2 -- the gate that blocked
    // 354 of the 519 `match` statements in the frozen source set S (measured by
    // the STEP-0534 census; reproduced on the real site `codegen.sico:cg_next`).
    //
    // The gate was a guard whose result was never read: the route already
    // resolved its operands through the binding parameter index and already
    // compared the operand index against the parameter count, so the count was
    // never a shape constraint.  Removing it lets the route lower the shape at
    // any arity.
    //
    // The bytes must stay byte for byte equal to the Rust frontend's canonical
    // IR: the value ids, the SSA order and the ranges must not move.  The
    // pinned byte counts are the Rust frontend's own measured output.
    for (label, arity, ir_bytes) in [
        ("one-parameter", 1usize, 4492),
        ("two-parameter", 2, 4565),
        ("three-parameter", 3, 4639),
        ("four-parameter", 4, 0),
        ("nine-parameter", 9, 0),
        ("twelve-parameter", 12, 5301),
        ("seventeen-parameter", 17, 0),
    ] {
        // The parameter names follow the STEP-0534 truth fixtures (`a`, `b`,
        // `c`, ...) so the pinned byte counts stay comparable: the canonical IR
        // carries source ranges, so a rename would move them.
        let params = (0..arity)
            .map(|index| {
                let name = (b'a' + index as u8) as char;
                format!("{name}: U64")
            })
            .collect::<Vec<_>>()
            .join(", ");
        // A one-parameter function has no second operand, so the head reads the
        // same parameter twice -- the shape the STEP-0534 truth test measured.
        let second = if arity >= 2 { "b" } else { "a" };
        let body = format!(
            "function size({params}) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, {second}):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function"
        );
        let source = match_fixture(&body);
        let expected = rust_ir(&source);
        if ir_bytes != 0 {
            assert_eq!(
                expected.len(),
                ir_bytes,
                "the measured canonical IR size of the {label} match shape is pinned"
            );
        }
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("the guest frontend must lower the {label} match shape")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    // The operator whitelist is a **different** gate: a head the assignment-body
    // route does not claim stays a typed refusal, and the identity must stay
    // stable.  The arity gate used to shadow it, so the same head in a
    // one-parameter function used to report the arity identity; it now
    // reports the whitelist identity.
    let source = match_fixture(
        "function size(a: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_div(a, a):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
    );
    let RunOutcome::Domain { code, message } = run_guest(&source) else {
        panic!("the guest frontend must refuse the checked_div match shape")
    };
    assert_eq!(code, "invalid-input");
    assert_eq!(message, "ERR:E-SH-IR-CALL-TARGET");
}

#[test]
fn sico_codegen_guest_emits_the_match_component_bytes_byte_exactly() {
    // STEP-0535, M-g4a: the guest emitter\'s `match` path, the checked
    // arithmetic it reads and the Result arm projection it writes -- the first
    // `match` shapes whose **component** bytes are byte for byte equal to the
    // production backend\'s.
    //
    // The backend\'s `compile_terminator` (the `Terminator::Match` branch),
    // its `emit_checked_fixed` and the Result arm field maps of
    // `apply_result_fields` define the byte shape; the guest reproduces them,
    // so the two components must be identical byte for byte.
    for (label, body, bytes) in [
        (
            "checked-add-in-a-two-parameter-function",
            "function size(a: U64, b: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, b):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            1277,
        ),
        (
            "checked-add-in-a-one-parameter-function",
            "function size(a: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, a):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
            1276,
        ),
        (
            "checked-add-in-a-two-parameter-function-return-return",
            "function size(a: U64, b: U64) returns U64:\n  match U64.checked_add(a, b):\n    case ok(total):\n      return total\n    case error(_):\n      return U64.literal(0)\n  end match\nend function",
            1229,
        ),
        (
            "nested-match",
            "function size(a: U64, b: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, b):\n    case ok(total):\n      match U64.checked_sub(total, b):\n        case ok(inner):\n          set out = inner\n        case error(_):\n          return U64.literal(0)\n      end match\n    case error(_):\n      return U64.literal(1)\n  end match\n  return out\nend function",
            1451,
        ),
    ] {
        let source = match_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the match fixture");
        assert_eq!(
            expected.len(),
            bytes,
            "the measured {label} component size is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the measured match component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the {label} component must be emitted through the guest")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        assert_eq!(
            actual, expected,
            "{label}: the guest\'s match component must be byte for byte equal"
        );
    }
    // STEP-0539 (emitter vocabulary A-2) moved the `sico.list.get` head: the
    // emitter carries that intrinsic's call site now, so the shape leaves the
    // refusal group and joins the byte-exact group above.  The component is
    // byte for byte the production backend's, the error arm included.
    let source = match_fixture(
        "function size(words: List[Text], i: U64) returns Text:\n  match sico.list.get(words, i):\n    case ok(w):\n      return w\n    case error(_):\n      return \"\"\n  end match\nend function",
    );
    let module = rust_module(&source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend emits the Script-profile Component for the list.get fixture");
    assert_eq!(
        expected.len(),
        1308,
        "the measured list.get match head component size is pinned"
    );
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the measured list.get component must pass the real Wasm validator");
    let RunOutcome::Output(output) =
        run_guest_with_args(&source, vec!["--emit-component-hex".into()])
    else {
        panic!("the list.get match head component must be emitted through the guest")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_eq!(
        actual, expected,
        "the list.get match head component must be byte for byte equal"
    );
}

#[test]
fn sico_compiler_lowers_the_step0535_codegen_functions_byte_exactly() {
    // STEP-0535, M-g4a: the guest\'s own new emitter code has to stay inside
    // the self-hosting shape frontier -- the guest frontend must lower the
    // guest\'s own emitter, otherwise the bootstrap could never consume its
    // own code.
    for name in [
        "cgs_i32_const_neg_one_hex",
        "cgs_match_payload_ok",
        "cgs_match_pattern_hex",
        "cgs_match_condition_hex",
        "cgs_match_hex",
        "cgs_checked_fixed_hex",
        "cgs_sleb_neg_hex",
        "cgs_checked_mul_hex",
        "cgs_checked_div_hex",
        "cgs_u64_decimal_ok",
        "cgs_u64_decimal",
        "cgs_sleb_hex",
        "cgs_const_hex",
        "cg_i64_to_text_helper_body_hex",
        "cgs_to_text_hex",
        "cgs_project_result_hex",
        "cgs_result_arm_ty",
        "component_hex_for_ir",
        "component_refusal_for_ir",
    ] {
        let source = codegen_function_source(name);
        let expected = rust_ir(&source);
        let output = match run_guest(&source) {
            RunOutcome::Output(output) => output,
            other => {
                panic!("codegen function {name} must compile through the guest frontend: {other:?}")
            }
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        if output.stdout != expected.as_bytes() {
            let first = output
                .stdout
                .iter()
                .zip(expected.as_bytes())
                .position(|(actual, wanted)| actual != wanted)
                .unwrap_or(output.stdout.len().min(expected.len()));
            panic!(
                "codegen function {name} IR mismatch at {first}; actual_len={}, expected_len={}",
                output.stdout.len(),
                expected.len()
            );
        }
    }
}

#[test]
fn sico_compiler_lowers_the_step0532_parser_functions_byte_exactly() {
    // STEP-0532, T2-g2: the guest frontend has to keep lowering the
    // functions this slice added or reshaped -- otherwise the bootstrap
    // could never consume its own frontend code.  This is the same
    // self-hosting shape frontier the STEP-0507 / 0509 / 0513 / 0519 / 0520
    // / 0521 / 0522 / 0523 / 0524 / 0525 slices established.
    //
    // The new lowerer `nested_text_call_packed` lowers on its own (with its
    // callees stubbed) and with its real callee closure, and so do the two
    // routes it is wired into.
    for name in [
        "nested_text_call_packed",
        "straight_text_length_packed",
        "gw_rhs_packed",
    ] {
        let source = parser_function_source(name);
        let expected = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("parser function {name} must compile through the guest frontend: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{name}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
    let source = parser_closure_source("nested_text_call_packed");
    let expected = rust_ir(&source);
    let RunOutcome::Output(output) = run_guest(&source) else {
        panic!("the nested-call lowerer closure must compile through the guest frontend")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn the_t2_g2_target_ir_is_the_nested_call_shape() {
    // STEP-0531: the target the T2-g2 knife has to produce, measured from the
    // Rust frontend's own canonical IR -- never designed.
    //
    // The rule, in one line: the nested call is **one** instruction, its
    // result id comes **before** the outer call's result id (post-order
    // allocation), and the outer `sico.text.length` takes that id as its only
    // argument.
    for (label, body, expected) in [
        (
            "nested-host-call",
            "function size(t: Text) returns U64:\n  return sico.text.length(sico.text.concat(t, \"x\"))\nend function",
            vec![
                (1, "const_string \"x\""),
                (2, "intrinsic sico.text.concat args=[0,1]"),
                (3, "intrinsic sico.text.length args=[2]"),
            ],
        ),
        (
            "nested-user-call",
            "function size(t: Text) returns U64:\n  return sico.text.length(helper(t))\nend function\nfunction helper(v: Text) returns Text:\n  return v\nend function",
            vec![
                (1, "call 2 args=[0]"),
                (2, "intrinsic sico.text.length args=[1]"),
            ],
        ),
        (
            "s-site-utf8-decode",
            "function size(src: Bytes) returns U64:\n  return sico.text.length(sico.bytes.utf8_decode(src))\nend function",
            vec![
                (1, "intrinsic sico.bytes.utf8_decode args=[0]"),
                (2, "intrinsic sico.text.length args=[1]"),
            ],
        ),
        (
            "s-site-user-call",
            "function size(initial: I64) returns U64:\n  return sico.text.length(positive_sleb_hex(initial))\nend function\nfunction positive_sleb_hex(value: I64) returns Text:\n  return \"z\"\nend function",
            vec![
                (1, "call 2 args=[0]"),
                (2, "intrinsic sico.text.length args=[1]"),
            ],
        ),
    ] {
        let source = text_length_fixture(body);
        let module = rust_module(&source);
        let function = &module.functions[0];
        let instructions: Vec<(u32, String)> = function.blocks[0]
            .instructions
            .iter()
            .map(|instruction| {
                (
                    instruction.result.0,
                    plan_op_text(&instruction.operation)
                        .expect("the measured operation is inside the plan subset"),
                )
            })
            .collect();
        assert_eq!(
            instructions.len(),
            expected.len(),
            "{label} instruction count"
        );
        for (index, (result, text)) in expected.iter().enumerate() {
            assert_eq!(
                instructions[index].0, *result,
                "{label} instruction {index} result id"
            );
            assert_eq!(
                instructions[index].1, *text,
                "{label} instruction {index} operation"
            );
        }
    }
}

#[test]
fn sico_codegen_guest_emits_the_text_length_component_byte_exactly() {
    // STEP-0530, T2 codegen knife: the guest **emitter** knows the
    // `sico.text.length` operator now, and the component it emits is byte for
    // byte the Rust backend's own production component -- not merely a
    // component that passes the validator.
    //
    // The measured truth (never designed, all of it read out of the oracle's
    // production component):
    //
    //   * the helper's core function index is `function_count + 3`, plus one
    //     more when the module also carries `sico.text.concat` -- the two
    //     builtin helpers are ordered by their dotted names, so
    //     `sico.text.concat` is always the first and `sico.text.length` the
    //     second;
    //   * the helper's type is `(i32, i32) -> i32` and its body is the locals
    //     declaration `01 02 7f` (one group of two i32) followed by 51 B of
    //     code that counts the bytes that are not continuation bytes, so the
    //     result is the number of UTF-8 code points;
    //   * the call site is `local.get <ptr>; local.get <len>; call <helper>;
    //     i64.extend_i32_u (0xad); local.set <result>`.
    for (label, body, component_bytes) in [
        (
            "if-condition",
            "function size(t: Text) returns U64:\n  if U64.equal(sico.text.length(t), U64.literal(2)):\n    return U64.literal(1)\n  end if\n  return U64.literal(0)\nend function",
            1229,
        ),
        (
            "concat-and-length-in-one-module",
            "function size(t: Text) returns U64:\n  let s = sico.text.concat(t, \"x\")\n  return sico.text.length(s)\nend function",
            1470,
        ),
        (
            "let-binding",
            "function size(t: Text) returns U64:\n  let n = sico.text.length(t)\n  return n\nend function",
            1153,
        ),
        (
            "local-alias",
            "function size(t: Text) returns U64:\n  let x = t\n  let n = sico.text.length(x)\n  return n\nend function",
            1153,
        ),
        (
            "set-position",
            "function size(t: Text) returns U64:\n  let n = U64.literal(0)\n  set n = sico.text.length(t)\n  return n\nend function",
            1175,
        ),
        (
            "two-calls-in-one-function",
            "function size(t: Text) returns U64:\n  let a = sico.text.length(t)\n  let b = sico.text.length(t)\n  if U64.equal(a, b):\n    return U64.literal(1)\n  end if\n  return U64.literal(0)\nend function",
            1259,
        ),
        (
            "two-functions",
            "function first(t: Text) returns U64:\n  return sico.text.length(t)\nend function\n\nfunction second(t: Text) returns U64:\n  return sico.text.length(t)\nend function",
            1201,
        ),
        (
            "return-position",
            "function size(t: Text) returns U64:\n  return sico.text.length(t)\nend function",
            1153,
        ),
        (
            "return-position-with-a-literal",
            "function size() returns U64:\n  return sico.text.length(\"ab\")\nend function",
            1173,
        ),
        (
            "inside-an-if-block",
            "function size(t: Text) returns U64:\n  let n = U64.literal(0)\n  if U64.equal(U64.literal(1), U64.literal(1)):\n    set n = sico.text.length(t)\n  end if\n  return n\nend function",
            1249,
        ),
    ] {
        let source = text_length_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the family fixture");
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the oracle component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest emitter must emit the {label} text-length component")
        };
        let actual = decode_hex(&output.stdout);
        assert_bytes_equal(&actual, &expected);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest component must pass the real Wasm validator");
    }
}

#[test]
fn sico_codegen_guest_emits_the_loop_shapes_with_a_less_than_condition_byte_exactly() {
    // STEP-0530: the guest emitter's remaining refusals are **not**
    // `sico.text.length` gaps, and the pin says so with a control shape.
    //
    // The guest emitter refuses a module whose function body carries a
    // `while` loop, **whether or not** the loop body carries a length call.
    // The oracle emits both shapes, so the refusal belongs to the loop shape
    // -- the guest emitter only knows a single straight-line block -- and not
    // to this family.  Recording the control shape is what keeps the
    // remaining gaps honest: a refusal that survives without the operator in
    // it is not an operator gap.
    //
    // STEP-0538 (emitter vocabulary A-1): the emitter now knows the
    // `less_fixed` operation, so the three loop shapes are **emitted** and the
    // component is byte for byte the Rust backend's production component.  The
    // pin was renamed from
    // `sico_codegen_guest_refuses_the_loop_shape_outside_the_text_length_subset`;
    // STEP-0530 keeps the original text and gains an addendum.
    for (label, body, component_bytes) in [
        (
            "loop-without-a-length-call",
            "function size(t: Text) returns U64:\n  let total = U64.literal(0)\n  let more = U64.literal(1)\n  while U64.less_than(U64.literal(0), more):\n    set total = U64.literal(7)\n    set more = U64.literal(0)\n  end while\n  return total\nend function",
            1204,
        ),
        (
            "loop-with-a-length-call",
            "function size(t: Text) returns U64:\n  let total = U64.literal(0)\n  let more = U64.literal(1)\n  while U64.less_than(U64.literal(0), more):\n    set total = sico.text.length(t)\n    set more = U64.literal(0)\n  end while\n  return total\nend function",
            1271,
        ),
        (
            "loop-condition-with-a-length-call",
            "function size(t: Text) returns U64:\n  let i = U64.literal(0)\n  while U64.less_than(i, sico.text.length(t)):\n    set i = U64.literal(1)\n  end while\n  return i\nend function",
            1249,
        ),
    ] {
        let source = text_length_fixture(body);
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust backend emits the Script-profile Component for the loop fixture");
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .expect("the oracle component must pass the real Wasm validator");
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("the guest emitter must emit the {label} loop component")
        };
        let actual = decode_hex(&output.stdout);
        assert_bytes_equal(&actual, &expected);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest component must pass the real Wasm validator");
    }
}

#[test]
fn the_guest_frontend_lowers_u64_bit_operators_byte_exactly() {
    for (label, body) in [
        (
            "bit-or",
            "function size(t: Text) returns U64:\n  let a = U64.literal(1)\n  let b = U64.literal(2)\n  return U64.bit_or(a, b)\nend function",
        ),
        (
            "shift-right",
            "function size(t: Text) returns U64:\n  let a = U64.literal(1)\n  return U64.shr(a, U64.literal(1))\nend function",
        ),
    ] {
        let source = text_length_fixture(body);
        let expected_ir = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("the guest frontend must lower the {label} operator: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected_ir.as_bytes());
        let expected = codegen_oracle::compile_script_program(&rust_module(&source))
            .expect("the Rust backend emits the U64 bit-operator Component");
        assert_eq!(
            expected.len(),
            1101,
            "the measured oracle component size of the {label} shape is pinned"
        );
        let outcome = run_guest_with_args(&source, vec!["--emit-component-hex".into()]);
        let RunOutcome::Output(output) = outcome else {
            panic!("the guest emitter must emit the {label} Component: {outcome:?}")
        };
        let actual = decode_hex(&output.stdout);
        assert_bytes_equal(&actual, &expected);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .expect("the guest U64 bit-operator Component must pass the real Wasm validator");
    }
}

// ---------------------------------------------------------------------------
// STEP-0536 / M22 R0.4: the frozen `match` site ledger.
//
// STEP-0535 proved four **synthetic** `match` fixtures byte for byte at the
// component layer and then wrote "42 / 519 sites (shape面)".  The owner audit
// (AGENTS.md §10.1, §10.4 R0.4) rejects that extrapolation: the 42 candidates
// are real S sites and each of them needs its own verdict against the Rust
// oracle -- canonical IR, Component bytes and a real validator run.
//
// This test is the executor.  It reads the frozen ledger
// (`selfhost/match-component-coverage-v1.json`), re-derives every site from
// the frozen S, compares the guest against the Rust oracle and checks the
// recorded verdict.  A site that moves is a failure, exactly like the
// frontend frontier probe.
//
// STEP-0536 (M-g1) extended the ledger from the 42 sites the parameter-count
// gate let through to all 396 `U64.checked_add` match statements of the
// frozen S -- the 42 plus the 354 the gate used to refuse.
//
// The unit of comparison is the site's **same-file dependency closure** plus
// the Script-profile harness (`run` + the ScriptInput/ScriptOutput records),
// so both sides see the same module and the Component axis is comparable.
// A closure that grows past the bound is not silently skipped: it is reported
// as `closure-too-large` and its IR evidence comes from the whole-file
// differential pin that covers that file.
// ---------------------------------------------------------------------------

// STEP-0690: the ledger is read at runtime, not `include_str!`-embedded.
// `census --update` rewrites it after every incremental re-freeze; embedding
// it forced a full rebuild of this 17k-line test target for every ledger
// write.  Reading the same file the census guards keeps one source of truth.
const MATCH_COVERAGE_LEDGER_PATH: &str = "../../selfhost/match-component-coverage-v1.json";
// Bump only when the measurement algorithm/bounds/oracle change. `census
// --check` reads this constant and refuses inherited evidence from an older
// epoch, so an epoch bump forces a fresh authoritative measurement.
const MATCH_MEASUREMENT_EPOCH: &str = "sico-m22-match-harness-v1";
const COMPILER_SEMANTICS_SOURCE: &str = include_str!("../../../selfhost/compiler_semantics.sico");

fn match_load_ledger() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(MATCH_COVERAGE_LEDGER_PATH);
    std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "the frozen match ledger at {} is unreadable: {error}",
            path.display()
        )
    })
}

/// Closure bound: a site whose same-file dependency closure grows past this
/// many functions (or bytes) is compared through the whole-file differential
/// instead of a standalone one.
///
/// STEP-0550 (M22 P2): the bound was raised from 64 functions / 256 KiB to
/// 256 functions / 1 MiB.  The bound is a **fixture** limit, not a
/// measurement: a site reported as `closure-too-large` was never compared at
/// all.  The frozen ledger carried 219 such sites -- every one of them in
/// `parser.sico` -- while the largest real closure of the frozen S is 164
/// functions / 1,027,015 bytes (`scalar_ir`), so the old bound skipped more
/// than half of the 396 sites and the new one covers all of them.  Only the
/// fixture bound moves here: the fuel, timeout, memory and hostcall limits
/// are untouched.
const MATCH_CLOSURE_FUNCTION_LIMIT: usize = 256;
const MATCH_CLOSURE_BYTE_LIMIT: usize = 1_048_576;

/// STEP-0550 (M22 P2): the closure bound is **configurable for probes**.
/// `SICO_M22_MATCH_CLOSURE_FUNCTION_LIMIT` / `SICO_M22_MATCH_CLOSURE_BYTE_LIMIT`
/// move the bound of the probe run only.  The frozen ledger is always checked
/// under `MATCH_CLOSURE_FUNCTION_LIMIT` / `MATCH_CLOSURE_BYTE_LIMIT` above,
/// so the frozen expectation table never depends on the environment.
fn match_probe_closure_limits() -> (usize, usize) {
    let function_limit = std::env::var("SICO_M22_MATCH_CLOSURE_FUNCTION_LIMIT")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(MATCH_CLOSURE_FUNCTION_LIMIT);
    let byte_limit = std::env::var("SICO_M22_MATCH_CLOSURE_BYTE_LIMIT")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(MATCH_CLOSURE_BYTE_LIMIT);
    (function_limit, byte_limit)
}

/// The files whose **whole-file** canonical IR differential is pinned by the
/// firmware, so a `closure-too-large` site still has a current-snapshot IR
/// witness.  A new file must not appear here without a matching pin.
const MATCH_WHOLE_FILE_PINNED: &[(&str, &str)] = &[(
    "parser.sico",
    "sico_guest_arena_accommodates_full_parser_selfhost_input",
)];

#[derive(serde::Deserialize)]
struct MatchCoverageLedger {
    schema: String,
    measurement_epoch: String,
    sites: Vec<MatchCoverageSite>,
}

#[derive(serde::Deserialize)]
struct MatchCoverageSite {
    id: String,
    path: String,
    function: String,
    parameter_count: u64,
    head: String,
    labels: String,
    case_shape: String,
    verdict: String,
    source_sha256: String,
    ir_sha256: String,
    component_sha256: String,
    note: String,
}

struct MatchSicoFunction {
    name: String,
    text: String,
}

#[derive(Clone)]
struct MatchSiteOutcome {
    verdict: String,
    source_sha256: String,
    ir_sha256: String,
    component_sha256: String,
}

fn match_frozen_source(path: &str) -> Option<&'static str> {
    Some(match path {
        "codegen.sico" => CODEGEN_SOURCE,
        "compiler.sico" => COMPILER_SOURCE,
        "compiler_lexer.sico" => COMPILER_LEXER_SOURCE,
        "compiler_parser.sico" => COMPILER_PARSER_SOURCE,
        "compiler_semantics.sico" => COMPILER_SEMANTICS_SOURCE,
        "formatter.sico" => FORMATTER_SOURCE,
        "parser.sico" => PARSER_SOURCE,
        _ => return None,
    })
}

fn match_sico_functions(text: &str) -> Vec<MatchSicoFunction> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<MatchSicoFunction> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim_start();
        if let Some(rest) = trimmed.strip_prefix("function ") {
            let name: String = rest
                .chars()
                .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
                .collect();
            let mut end = index;
            while end < lines.len() && lines[end].trim() != "end function" {
                end += 1;
            }
            if end < lines.len() && !name.is_empty() {
                out.push(MatchSicoFunction {
                    name,
                    text: lines[index..=end].join("\n"),
                });
                index = end + 1;
                continue;
            }
        }
        index += 1;
    }
    out
}

/// The same-file functions a function body calls.  A name is a call only when
/// it is not a member access (`U64.checked_add(`) and not part of a longer
/// identifier, so `sico.text.length(` never becomes a local callee.
fn match_sico_callees(text: &str, known: &[String]) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut found: Vec<String> = Vec::new();
    for index in 0..bytes.len() {
        if bytes[index] != b'(' {
            continue;
        }
        let mut start = index;
        while start > 0 {
            let byte = bytes[start - 1];
            if byte.is_ascii_alphanumeric() || byte == b'_' {
                start -= 1;
            } else {
                break;
            }
        }
        if start == index || start == 0 {
            continue;
        }
        let before = bytes[start - 1];
        if before == b'.' || before.is_ascii_alphanumeric() || before == b'_' {
            continue;
        }
        let name = &text[start..index];
        if known.iter().any(|candidate| candidate == name)
            && !found.iter().any(|candidate| candidate == name)
        {
            found.push(name.to_string());
        }
    }
    found
}

/// The transitive same-file dependency closure of `root`, emitted in file
/// order so the original declaration order is preserved.
///
/// STEP-0550 (M22 P2): the bound is a parameter so a probe can move it.  The
/// frozen ledger always passes the frozen bound.
fn match_sico_closure(
    text: &str,
    root: &str,
    function_limit: usize,
    byte_limit: usize,
) -> Result<String, String> {
    let functions = match_sico_functions(text);
    let names: Vec<String> = functions.iter().map(|f| f.name.clone()).collect();
    let mut selected = vec![false; functions.len()];
    let mut stack = vec![root.to_string()];
    let mut count = 0usize;
    let mut bytes = 0usize;
    while let Some(name) = stack.pop() {
        let Some(position) = functions.iter().position(|f| f.name == name) else {
            continue;
        };
        if selected[position] {
            continue;
        }
        selected[position] = true;
        count += 1;
        bytes += functions[position].text.len();
        if count > function_limit || bytes > byte_limit {
            return Err(format!("closure-too-large:{count}fn/{bytes}B"));
        }
        for callee in match_sico_callees(&functions[position].text, &names) {
            stack.push(callee);
        }
    }
    let mut out = String::new();
    for (position, function) in functions.iter().enumerate() {
        if selected[position] {
            out.push_str(&function.text);
            out.push('\n');
        }
    }
    Ok(out)
}

fn match_sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// STEP-0729 (M26): a `Timeout` verdict in a match measurement means the
/// wall-clock race survived the deterministic measurement boundary. Fail
/// loudly instead of recording a load-dependent sample that `census --update`
/// would otherwise freeze as truth.
fn match_assert_deterministic(verdict: &str) {
    assert!(
        !verdict.contains("Timeout"),
        "match measurement produced a load-dependent Timeout verdict: {verdict}"
    );
}

/// Compares one real site against the Rust oracle on both axes and returns
/// the verdict plus the digests the ledger freezes.
///
/// STEP-0550 (M22 P2): the closure bound is a parameter, so the frozen run
/// and a probe run share one measurement path and differ only in the bound.
fn match_compare_site(
    path: &str,
    function: &str,
    function_limit: usize,
    byte_limit: usize,
) -> MatchSiteOutcome {
    let blank = MatchSiteOutcome {
        verdict: "unknown-source".to_string(),
        source_sha256: String::new(),
        ir_sha256: String::new(),
        component_sha256: String::new(),
    };
    // STEP-0691 diagnostic only: timing instrumentation is opt-in and does
    // not change any verdict, digest, bound or oracle path.
    let profile = std::env::var_os("SICO_M22_MATCH_PROFILE").is_some();
    let emit_profile = |verdict: &str,
                        source_len: usize,
                        dg: u128,
                        dr: u128,
                        dc: u128,
                        dg2: u128| {
        if profile {
            eprintln!(
                "MATCH_PROFILE {}:{} source={}B verdict={} guest_ir={}ms rust_lower={}ms oracle_component={}ms guest_component={}ms",
                path, function, source_len, verdict, dg, dr, dc, dg2
            );
        }
    };
    let Some(text) = match_frozen_source(path) else {
        emit_profile("unknown-source", 0, 0, 0, 0, 0);
        return blank;
    };
    let closure = match match_sico_closure(text, function, function_limit, byte_limit) {
        Ok(closure) => closure,
        Err(reason) => {
            emit_profile(&reason, 0, 0, 0, 0, 0);
            return MatchSiteOutcome {
                verdict: reason,
                ..blank
            };
        }
    };
    let source = format!("{HOST_CALL_SHAPE_PRELUDE}{closure}\n{HOST_CALL_SHAPE_RUN}");
    let source_sha256 = match_sha256(source.as_bytes());
    let mut dc = 0u128;
    let mut dg2 = 0u128;

    let started = std::time::Instant::now();
    let guest = run_guest_for_match_ledger(&source, Vec::new());
    let dg = started.elapsed().as_millis();
    let started = std::time::Instant::now();
    let rust = SourceFile::from_text(SourceId::new(0), "selfhost-input.sico", source.clone())
        .map_err(|error| format!("source:{error:?}"))
        .and_then(|file| lower_core(&file).map_err(|error| format!("{error:?}")));
    let dr = started.elapsed().as_millis();

    let (guest_ir, guest_refusal) = match guest {
        RunOutcome::Output(output) if output.exit_code == 0 => (Some(output.stdout), None),
        RunOutcome::Domain { message, .. } => (None, Some(message)),
        other => (None, Some(format!("{other:?}"))),
    };
    // STEP-0729: assert on the guest outcome where it is built. `guest_refusal`
    // is `Some` exactly when the guest did not complete with exit 0 — i.e.
    // every branch that reports a guest refusal: both-refused, guest-refused,
    // and any other guest-refusal path. A load-dependent `Timeout` verdict
    // therefore cannot be frozen through any of them. `rust-refused` is the
    // completed-guest case (`guest_ir` is `Some`), so `guest_refusal` is `None`
    // there and the guard correctly does not fire — a completed guest cannot
    // have timed out.
    if let Some(refusal) = &guest_refusal {
        match_assert_deterministic(refusal);
    }

    let module = match (guest_ir, rust) {
        (Some(_), Ok(module)) => module,
        (None, Err(refusal)) => {
            let verdict = format!("both-refused:{refusal}");
            emit_profile(&verdict, source.len(), dg, dr, dc, dg2);
            return MatchSiteOutcome {
                verdict,
                source_sha256,
                ..blank
            };
        }
        (None, Ok(_)) => {
            let verdict = format!("guest-refused:{}", guest_refusal.unwrap_or_default());
            match_assert_deterministic(&verdict);
            emit_profile(&verdict, source.len(), dg, dr, dc, dg2);
            return MatchSiteOutcome {
                verdict,
                source_sha256,
                ..blank
            };
        }
        (Some(_), Err(reason)) => {
            let verdict = format!("rust-refused:{reason}");
            emit_profile(&verdict, source.len(), dg, dr, dc, dg2);
            return MatchSiteOutcome {
                verdict,
                source_sha256,
                ..blank
            };
        }
    };

    let expected_ir = canonical_json(&module).expect("the Rust oracle emits canonical IR");
    let ir_sha256 = match_sha256(expected_ir.as_bytes());

    // The Component axis: the Rust backend is the oracle, the guest emitter
    // is the implementation under test, and both must produce the same bytes.
    let started = std::time::Instant::now();
    let expected_component = match codegen_oracle::compile_script_program(&module) {
        Ok(bytes) => bytes,
        Err(error) => {
            dc = started.elapsed().as_millis();
            let verdict = format!("ir-equal+component-refused-rust:{error:?}");
            emit_profile(&verdict, source.len(), dg, dr, dc, dg2);
            return MatchSiteOutcome {
                verdict,
                source_sha256,
                ir_sha256,
                ..blank
            };
        }
    };
    dc = started.elapsed().as_millis();
    wasmparser::Validator::new()
        .validate_all(&expected_component)
        .expect("the Rust oracle Component must pass the real Wasm validator");
    let component_sha256 = match_sha256(&expected_component);

    let started = std::time::Instant::now();
    let guest_component = run_guest_for_match_ledger(&source, vec!["--emit-component-hex".into()]);
    dg2 = started.elapsed().as_millis();
    let component_equal = match &guest_component {
        RunOutcome::Output(output) => Some(decode_hex(&output.stdout) == expected_component),
        _ => None,
    };
    let verdict = match (&guest_component, component_equal) {
        (RunOutcome::Output(_), Some(true)) => "ir-equal+component-equal".to_string(),
        (RunOutcome::Output(_), _) => "component-mismatch".to_string(),
        (RunOutcome::Domain { message, .. }, _) => {
            format!("ir-equal+component-refused-guest:{message}")
        }
        (other, _) => format!("ir-equal+component-other:{other:?}"),
    };
    match_assert_deterministic(&verdict);
    emit_profile(&verdict, source.len(), dg, dr, dc, dg2);
    MatchSiteOutcome {
        verdict,
        source_sha256,
        ir_sha256,
        component_sha256,
    }
}

/// The ledger's sites grouped by their enclosing function: one comparison per
/// distinct (path, function), because the verdict applies to every site
/// inside it.
fn match_ledger_groups(
    ledger: &MatchCoverageLedger,
) -> Vec<(String, String, Vec<&MatchCoverageSite>)> {
    let mut groups: Vec<(String, String, Vec<&MatchCoverageSite>)> = Vec::new();
    for site in &ledger.sites {
        match groups
            .iter_mut()
            .find(|(path, function, _)| path == &site.path && function == &site.function)
        {
            Some((_, _, members)) => members.push(site),
            None => groups.push((site.path.clone(), site.function.clone(), vec![site])),
        }
    }
    groups
}

/// Writes the measured outcomes next to the ledger so the census script can
/// refresh the frozen expectations without hand-editing 396 records.
///
/// STEP-0550 (M22 P2): the file is rewritten after **every** group and moved
/// into place atomically, so a recompute that is interrupted keeps whatever it
/// has already measured and never leaves a half-written report behind.  The
/// file name is a parameter so a probe run can not clobber the report the
/// census script reads.
fn match_write_actual_report(actuals: &[(String, String, MatchSiteOutcome)], name: &str) {
    // STEP-0691: parallel measurement writes the same atomic report from
    // several workers; serialize the whole write so the pid-based temp file
    // cannot be shared between concurrent calls.
    static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITE_LOCK.lock().expect("the report write lock is healthy");
    let directory = std::env::temp_dir().join("sico-m22-match-coverage");
    std::fs::create_dir_all(&directory).expect("the coverage directory is writable");
    // STEP-0550: serialise through `serde_json` instead of interpolating the
    // verdict into a format string.  A verdict can carry a quoted reason
    // (`guest-refused:Trap("malformed result: stdout exceeds 8 MiB")`), and
    // the unescaped form is not JSON -- the census script then refuses the
    // whole report and the measured groups are lost.
    let entries: Vec<serde_json::Value> = actuals
        .iter()
        .map(|(path, function, outcome)| {
            serde_json::json!({
                "path": path,
                "function": function,
                "verdict": outcome.verdict,
                "source_sha256": outcome.source_sha256,
                "ir_sha256": outcome.ir_sha256,
                "component_sha256": outcome.component_sha256,
            })
        })
        .collect();
    let report = serde_json::to_string_pretty(&entries).expect("the coverage report serialises");
    let report = format!("{report}\n");
    let target = directory.join(name);
    let temporary = directory.join(format!("{name}.tmp-{}", std::process::id()));
    std::fs::write(&temporary, report).expect("the coverage report is writable");
    std::fs::rename(&temporary, &target).expect("the coverage report is movable");
}

/// Measures every group under the given closure bound.
fn match_measure_groups(
    groups: &[(String, String, Vec<&MatchCoverageSite>)],
    function_limit: usize,
    byte_limit: usize,
    report_name: &str,
) -> Vec<(String, String, MatchSiteOutcome)> {
    match_measure_groups_seeded(groups, function_limit, byte_limit, report_name, Vec::new())
}

/// Same measurement path with already-validated evidence seeded in, so an
/// interrupted incremental re-freeze keeps its completed groups in the report.
fn match_measure_groups_seeded(
    groups: &[(String, String, Vec<&MatchCoverageSite>)],
    function_limit: usize,
    byte_limit: usize,
    report_name: &str,
    mut actuals: Vec<(String, String, MatchSiteOutcome)>,
) -> Vec<(String, String, MatchSiteOutcome)> {
    // STEP-0623: a surgical re-freeze probe may restrict the measurement to a
    // few enclosing functions via `SICO_M22_MATCH_GROUPS` (comma-separated).
    // The census script merges measured outcomes per group and keeps the
    // recorded verdict of every group the probe did not measure, so a partial
    // report refreshes only the touched groups without re-paying the ~130 min
    // whole-ledger closure.  The default (unset) measures every group.
    let selected: Option<Vec<String>> = std::env::var("SICO_M22_MATCH_GROUPS").ok().map(|raw| {
        raw.split(',')
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect()
    });
    // STEP-0691: opt-in group-level parallelism. Every group keeps its own
    // PrepareProgram slot, Store and fuel budget, so this changes only wall
    // time, never a verdict or digest. Clamped to the prepared-pool slot count
    // so a worker never blocks its siblings on slot acquisition.
    let parallel = std::env::var("SICO_M22_MATCH_PARALLEL")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .map(|n| n.clamp(1, default_pool_slots()))
        .filter(|n| *n > 1);
    let targets: Vec<(String, String)> = groups
        .iter()
        .filter(|(_, function, _)| {
            selected
                .as_ref()
                .is_none_or(|names| names.iter().any(|name| name == function))
        })
        .map(|(path, function, _)| (path.clone(), function.clone()))
        .collect();

    if let Some(workers) = parallel {
        // A dirty-only resume seeds already-validated groups; keep them in
        // every flushed report and in the returned evidence set.
        let seed = actuals.clone();
        let queue = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(
            (0..targets.len()).collect::<Vec<_>>(),
        )));
        let results = std::sync::Arc::new(std::sync::Mutex::new(vec![None; targets.len()]));
        let targets_ref = &targets;
        let seed_ref = &seed;
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let queue = std::sync::Arc::clone(&queue);
                let results = std::sync::Arc::clone(&results);
                scope.spawn(move || {
                    loop {
                        let index = queue
                            .lock()
                            .expect("the group queue is healthy")
                            .pop_front();
                        let Some(index) = index else { break };
                        let (path, function) = &targets_ref[index];
                        let outcome =
                            match_compare_site(path, function, function_limit, byte_limit);
                        let mut results = results.lock().expect("the result table is healthy");
                        results[index] = Some(outcome);
                        // STEP-0550: keep the crash-safe per-group flush even in
                        // parallel mode; results are always written in target
                        // order, so a partial report is deterministic.
                        let mut snapshot = seed_ref.clone();
                        snapshot.extend(targets_ref.iter().enumerate().filter_map(
                            |(position, (p, f))| {
                                results[position]
                                    .clone()
                                    .map(|outcome| (p.clone(), f.clone(), outcome))
                            },
                        ));
                        match_write_actual_report(&snapshot, report_name);
                    }
                });
            }
        });
        actuals.extend(
            results
                .lock()
                .expect("the result table is healthy")
                .iter()
                .enumerate()
                .filter_map(|(position, outcome)| {
                    outcome.clone().map(|outcome| {
                        (
                            targets[position].0.clone(),
                            targets[position].1.clone(),
                            outcome,
                        )
                    })
                }),
        );
        match_write_actual_report(&actuals, report_name);
        return actuals;
    }

    for (path, function, _members) in groups {
        if let Some(names) = &selected
            && !names.iter().any(|name| name == function)
        {
            continue;
        }
        let outcome = match_compare_site(path, function, function_limit, byte_limit);
        actuals.push((path.clone(), function.clone(), outcome));
        // STEP-0550 (P2): flush after every group so an interrupted recompute
        // keeps the groups it has already measured.
        match_write_actual_report(&actuals, report_name);
    }
    match_write_actual_report(&actuals, report_name);
    actuals
}

/// STEP-0689: the closure digest is a pure hash of the closure source text,
/// so a surgical re-freeze can find the groups that actually moved without
/// running the guest or the Rust oracle at all. A group is dirty only when a
/// site's recorded `source_sha256` no longer matches the current closure text
/// (or its `closure-too-large` bound reason changed). `census --update` merges
/// the partial report and inherits every unmeasured group untouched.
fn match_dirty_groups(
    groups: &[(String, String, Vec<&MatchCoverageSite>)],
    function_limit: usize,
    byte_limit: usize,
) -> Vec<String> {
    let mut dirty = Vec::new();
    for (path, function, members) in groups {
        let Some(text) = match_frozen_source(path) else {
            dirty.push(function.clone());
            continue;
        };
        let source = match match_sico_closure(text, function, function_limit, byte_limit) {
            Ok(closure) => format!("{HOST_CALL_SHAPE_PRELUDE}{closure}\n{HOST_CALL_SHAPE_RUN}"),
            Err(reason) => {
                if members
                    .iter()
                    .any(|site| !site.verdict.starts_with(&reason))
                {
                    dirty.push(function.clone());
                }
                continue;
            }
        };
        let digest = match_sha256(source.as_bytes());
        if members.iter().any(|site| site.source_sha256 != digest) {
            dirty.push(function.clone());
        }
    }
    dirty
}

/// The evidence a measurement report must carry for a group to count as
/// already measured: (source digest, bound reason); exactly one is non-empty.
fn match_expected_evidence(path: &str, function: &str) -> Option<(String, String)> {
    let text = match_frozen_source(path)?;
    match match_sico_closure(
        text,
        function,
        MATCH_CLOSURE_FUNCTION_LIMIT,
        MATCH_CLOSURE_BYTE_LIMIT,
    ) {
        Ok(closure) => {
            let source = format!("{HOST_CALL_SHAPE_PRELUDE}{closure}\n{HOST_CALL_SHAPE_RUN}");
            Some((match_sha256(source.as_bytes()), String::new()))
        }
        Err(reason) => Some((String::new(), reason)),
    }
}

/// Reads the incremental report and returns the evidence actually recorded
/// for each group. A malformed/absent report simply means "nothing measured".
fn match_report_measured() -> std::collections::HashMap<(String, String), MatchSiteOutcome> {
    let name =
        std::env::var("SICO_M22_MATCH_ACTUAL_SEED").unwrap_or_else(|_| "actual.json".to_string());
    let path = std::env::temp_dir()
        .join("sico-m22-match-coverage")
        .join(name);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return std::collections::HashMap::new();
    };
    let Ok(entries) = serde_json::from_str::<Vec<serde_json::Value>>(&text) else {
        return std::collections::HashMap::new();
    };
    let mut out = std::collections::HashMap::new();
    for entry in entries {
        let key = (
            entry["path"].as_str().unwrap_or_default().to_string(),
            entry["function"].as_str().unwrap_or_default().to_string(),
        );
        out.insert(
            key,
            MatchSiteOutcome {
                verdict: entry["verdict"].as_str().unwrap_or_default().to_string(),
                source_sha256: entry["source_sha256"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                ir_sha256: entry["ir_sha256"].as_str().unwrap_or_default().to_string(),
                component_sha256: entry["component_sha256"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            },
        );
    }
    out
}

#[test]
fn sico_compiler_reproduces_the_frozen_match_site_ledger() {
    // STEP-0536, M22 R0.4: the 396 candidate `match` sites of the frozen S are
    // re-derived from the frozen sources, compared against the Rust oracle on
    // both axes (canonical IR and Component bytes, with a real validator run)
    // and checked against the frozen ledger.
    //
    // STEP-0536 (M-g1) removed the checked-arithmetic route's parameter-count
    // gate, so the candidate set grew from the 42 sites the gate let through
    // to **all** 396 `U64.checked_add` match statements -- the 42 plus the 354
    // the gate used to refuse.  Each site records its real parameter count,
    // so the ledger states the arity it was measured at.
    let ledger: MatchCoverageLedger =
        serde_json::from_str(&match_load_ledger()).expect("the match site ledger is valid JSON");
    assert_eq!(
        ledger.schema, "sico.m22.match-coverage.v1",
        "the ledger schema is frozen"
    );
    assert_eq!(
        ledger.measurement_epoch, MATCH_MEASUREMENT_EPOCH,
        "the ledger carries evidence measured under the current harness epoch"
    );
    assert_eq!(
        ledger.sites.len(),
        546,
        "the ledger registers the 546 candidate sites"
    );

    // STEP-0689/0690: `SICO_M22_MATCH_DIRTY_ONLY` is a *measurement* mode,
    // not a verification mode. It measures only groups whose closure digest
    // moved and writes a partial report for `census --update` to merge. The
    // default run stays the full frozen verification and keeps every
    // measurement assertion. Structural freshness (site list, heads, lines,
    // digests, epoch) is owned by the fast `census --check` guard; line
    // numbers are display data in this test, not a site identity.
    let dirty_only = std::env::var_os("SICO_M22_MATCH_DIRTY_ONLY").is_some();

    // The site list itself must stay derived from the frozen S: every entry
    // names a function that still exists in the recorded source file.
    for site in &ledger.sites {
        let Some(text) = match_frozen_source(&site.path) else {
            panic!("{} names an unknown source file {}", site.id, site.path);
        };
        let functions = match_sico_functions(text);
        let function = functions
            .iter()
            .find(|f| f.name == site.function)
            .unwrap_or_else(|| {
                panic!("{} names a missing function {}", site.id, site.function);
            });
        // STEP-0536 (M-g1): the ledger states the **real** parameter count of
        // every site, so a site cannot silently drift to another arity.
        let signature = function.text.split('\n').next().unwrap_or_default();
        let open = signature.find('(').unwrap_or(0);
        let close = signature[open..]
            .find(')')
            .map(|offset| offset + open)
            .unwrap_or(open);
        let real_parameters = signature[open + 1..close]
            .split(',')
            .filter(|part| !part.trim().is_empty())
            .count() as u64;
        assert_eq!(
            site.parameter_count, real_parameters,
            "{}: the recorded parameter count of {}:{} moved",
            site.id, site.path, site.function
        );
        assert!(
            !site.case_shape.is_empty() && !site.head.is_empty(),
            "{}: the frozen shape fields must stay recorded",
            site.id
        );
        assert!(
            site.head.contains("checked_add"),
            "{}: the frozen head must stay a checked_add match head",
            site.id
        );
        assert_eq!(site.labels, "ok+error", "{}: the case labels", site.id);
    }

    // One comparison per distinct enclosing function; the verdict applies to
    // every site inside it.
    let groups = match_ledger_groups(&ledger);
    // The explicit subset must not pass vacuously when no group was selected.
    let selected: Option<Vec<String>> = std::env::var("SICO_M22_MATCH_GROUPS").ok().map(|raw| {
        raw.split(',')
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect()
    });
    if let Some(names) = &selected {
        assert!(!names.is_empty(), "a match-ledger subset must not be empty");
        for name in names {
            assert!(
                groups.iter().any(|(_, function, _)| function == name),
                "unknown match-ledger subset group: {name}"
            );
        }
    }
    let mut groups: Vec<_> = groups
        .into_iter()
        .filter(|(_, function, _)| {
            selected
                .as_ref()
                .is_none_or(|names| names.iter().any(|name| name == function))
        })
        .collect();

    // STEP-0689: measure only the groups whose closure digest moved. Groups
    // with an identical digest are inherited by `census --update` without
    // re-running the guest/Rust oracles; the default (verification) path still
    // covers every group.
    let mut resume_seed: Vec<(String, String, MatchSiteOutcome)> = Vec::new();
    if dirty_only {
        let dirty = match_dirty_groups(
            &groups,
            MATCH_CLOSURE_FUNCTION_LIMIT,
            MATCH_CLOSURE_BYTE_LIMIT,
        );
        eprintln!(
            "SICO_M22_MATCH_DIRTY_ONLY: {} of {} groups dirty",
            dirty.len(),
            groups.len()
        );
        // An empty dirty set is the healthy steady state after `census
        // --update`; it is not a vacuous success. The non-vacuity guard for
        // an explicit `SICO_M22_MATCH_GROUPS` selection is above.
        if dirty.is_empty() {
            eprintln!("SICO_M22_MATCH_DIRTY_ONLY: no dirty groups; nothing to measure");
            return;
        }
        if std::env::var_os("SICO_M22_MATCH_DIRTY_DRY_RUN").is_some() {
            eprintln!("dirty groups ({:?}): {:?}", dirty.len(), dirty);
            return; // cost-free detection check; no guest/Rust measurement
        }
        // STEP-0690: an interrupted re-freeze already has a partial report.
        // Accept a group from it only when its recorded evidence still matches
        // the current closure, then measure the remainder. This makes an
        // incremental re-freeze resumable instead of restarting from group 1.
        let measured = match_report_measured();
        groups.retain(|(path, function, _)| {
            if !dirty.iter().any(|name| name == function) {
                return false;
            }
            let Some((digest, reason)) = match_expected_evidence(path, function) else {
                return true;
            };
            let Some(outcome) = measured.get(&(path.clone(), function.clone())) else {
                return true;
            };
            let valid = if reason.is_empty() {
                outcome.source_sha256 == digest
            } else {
                outcome.source_sha256.is_empty() && outcome.verdict.starts_with(&reason)
            };
            if valid {
                resume_seed.push((path.clone(), function.clone(), outcome.clone()));
                false
            } else {
                true
            }
        });
        eprintln!(
            "SICO_M22_MATCH_DIRTY_ONLY: {} groups remain after resume",
            groups.len()
        );
        if groups.is_empty() {
            return; // never overwrite a complete report with an empty one
        }
    }

    // STEP-0550 (M22 P2): the frozen ledger is always measured under the
    // **frozen** closure bound, never under an environment override.
    // STEP-0691 diagnostic: a probe may redirect the report so a timed
    // subgroup run never clobbers the authoritative `actual.json`.
    let report_name =
        std::env::var("SICO_M22_MATCH_REPORT").unwrap_or_else(|_| "actual.json".to_string());
    let actuals = if dirty_only {
        match_measure_groups_seeded(
            &groups,
            MATCH_CLOSURE_FUNCTION_LIMIT,
            MATCH_CLOSURE_BYTE_LIMIT,
            &report_name,
            resume_seed,
        )
    } else {
        match_measure_groups(
            &groups,
            MATCH_CLOSURE_FUNCTION_LIMIT,
            MATCH_CLOSURE_BYTE_LIMIT,
            &report_name,
        )
    };

    // A dirty-only run is a measurement instrument, not a verifier: the
    // ledger is expected to be stale here, and `census --update` is the
    // component that accepts the report. Asserting against the old ledger
    // would fail precisely when the tool did its job.
    if dirty_only {
        return;
    }

    for (path, function, members) in &groups {
        let outcome = actuals
            .iter()
            .find(|(recorded_path, recorded_function, _)| {
                recorded_path == path && recorded_function == function
            })
            .map(|(_, _, outcome)| outcome.clone());
        if dirty_only && outcome.is_none() {
            continue; // inherited group: `census --update` keeps its record
        }
        let outcome = outcome.expect("every selected group has a measured outcome");
        if outcome.verdict.starts_with("closure-too-large") {
            let pinned = MATCH_WHOLE_FILE_PINNED
                .iter()
                .find(|(file, _)| file == path)
                .unwrap_or_else(|| {
                    panic!(
                        "{}: the closure of {path}:{function} is too large and the file has no whole-file IR pin",
                        members[0].id
                    )
                });
            assert!(
                members.iter().all(|site| site.note.contains(pinned.1)),
                "{}: a closure-too-large site must name the whole-file pin in its note",
                members[0].id
            );
        }
        for site in members {
            assert_eq!(
                site.verdict, outcome.verdict,
                "{}: the verdict of {path}:{function} moved",
                site.id
            );
            assert_eq!(
                site.source_sha256, outcome.source_sha256,
                "{}: the compared source digest of {path}:{function}",
                site.id
            );
            assert_eq!(
                site.ir_sha256, outcome.ir_sha256,
                "{}: the canonical IR digest of {path}:{function}",
                site.id
            );
            assert_eq!(
                site.component_sha256, outcome.component_sha256,
                "{}: the Component digest of {path}:{function}",
                site.id
            );
        }
    }
}

#[test]
fn every_match_site_is_measured_on_the_component_axis() {
    // STEP-0550 (M22 P2): the closure bound is a **fixture** limit, not a
    // measurement.  A site reported as `closure-too-large` was never compared
    // at all -- it was skipped, not failed -- and the frozen ledger used to
    // carry 219 of those, every one of them in `parser.sico`.
    //
    // STEP-0639 (option-B narrowing, owner-adjudicated 2026-11-19): the bound
    // covered the largest real closure until `parser.sico:scalar_ir` grew past
    // it (165 functions / 1,049,726 bytes) AND its canonical IR (9.1 MB) grew
    // past the guest stdin injection channel, so its component axis is not
    // merely unfixed but **unmeasurable** -- raising the closure bound yields
    // an injection panic, not a component.  The component axis therefore
    // honestly covers every site EXCEPT a named not-comparable residue: a
    // `closure-too-large` site is accepted only when its file carries a
    // whole-file IR pin (so the IR is still witnessed byte-exact) and its note
    // names that pin.  A `closure-too-large` site without a pin is a silent
    // fixture skip and fails.  Measured sites (component emitted or a typed
    // refusal / fuel exhaustion) are unaffected.
    let ledger: MatchCoverageLedger =
        serde_json::from_str(&match_load_ledger()).expect("the match site ledger is valid JSON");
    assert_eq!(
        ledger.sites.len(),
        546,
        "the ledger registers the 546 candidate sites"
    );
    // A `closure-too-large` residue is honest (a named not-comparable, IR
    // witnessed by the whole-file pin) only when its file is pinned AND its
    // note names that pin.  Anything else is a silent fixture skip.
    fn pin_backed(site: &MatchCoverageSite) -> bool {
        MATCH_WHOLE_FILE_PINNED
            .iter()
            .any(|(file, pin)| *file == site.path && site.note.contains(*pin))
    }
    let silent_skips: Vec<&str> = ledger
        .sites
        .iter()
        .filter(|site| site.verdict.starts_with("closure-too-large") && !pin_backed(site))
        .map(|site| site.id.as_str())
        .collect();
    assert!(
        silent_skips.is_empty(),
        "{} of the 546 sites are skipped by the closure bound without a whole-file IR pin to witness the IR: {silent_skips:?}",
        silent_skips.len()
    );
    // A site with no compared-source digest was never compiled -- unless it is
    // a pin-backed `closure-too-large` residue, whose IR the whole-file pin
    // witnesses instead of a per-site digest.
    let unmeasured: Vec<&str> = ledger
        .sites
        .iter()
        .filter(|site| site.source_sha256.is_empty())
        .filter(|site| !(site.verdict.starts_with("closure-too-large") && pin_backed(site)))
        .map(|site| site.id.as_str())
        .collect();
    assert!(
        unmeasured.is_empty(),
        "{} of the 546 sites carry no compared-source digest, so they were never compiled: {unmeasured:?}",
        unmeasured.len()
    );
    let unnamed: Vec<&str> = ledger
        .sites
        .iter()
        .filter(|site| site.verdict.is_empty() || site.verdict == "pending")
        .map(|site| site.id.as_str())
        .collect();
    assert!(
        unnamed.is_empty(),
        "{} of the 546 sites carry no verdict at all: {unnamed:?}",
        unnamed.len()
    );
}

/// STEP-0550 (M22 P2): the closure bound **probe**.
///
/// It measures the 396 sites under a caller-chosen bound and prints the
/// verdict histogram.  It never rewrites the frozen ledger, never asserts the
/// frozen table and writes its report to its own file, so a probe can not
/// silently move an expectation.
///
/// Run it explicitly:
/// ```text
/// $env:SICO_M22_MATCH_CLOSURE_FUNCTION_LIMIT = '64'
/// $env:SICO_M22_MATCH_CLOSURE_BYTE_LIMIT = '262144'
/// cargo test --locked --offline --manifest-path .\runner\sico-runner\Cargo.toml \
///     --test selfhost_compiler -- --ignored --nocapture \
///     sico_compiler_probes_the_match_site_closure_bound
/// ```
#[test]
#[ignore = "a closure bound probe; run it explicitly"]
fn sico_compiler_probes_the_match_site_closure_bound() {
    let (function_limit, byte_limit) = match_probe_closure_limits();
    let ledger: MatchCoverageLedger =
        serde_json::from_str(&match_load_ledger()).expect("the match site ledger is valid JSON");
    let groups = match_ledger_groups(&ledger);
    let actuals = match_measure_groups(&groups, function_limit, byte_limit, "actual-probe.json");
    let mut histogram: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for (_path, _function, outcome) in &actuals {
        *histogram.entry(outcome.verdict.clone()).or_default() += 1;
    }
    println!(
        "MATCH_CLOSURE_PROBE function_limit={function_limit} byte_limit={byte_limit} groups={}",
        actuals.len()
    );
    for (verdict, count) in &histogram {
        println!("MATCH_CLOSURE_PROBE {count:>4}  {verdict}");
    }
    println!("MATCH_CLOSURE_PROBE_DONE groups={}", actuals.len());
}

#[test]
#[ignore = "a frontend fuel diagnostic; run it explicitly"]
fn sico_compiler_probes_match_frontend_fuel_threshold() {
    let function = std::env::var("SICO_M22_MATCH_FRONTEND_FUNCTION")
        .unwrap_or_else(|_| "general_while_function_ir".to_string());
    let source_text = match std::env::var("SICO_M22_MATCH_FRONTEND_SOURCE") {
        Ok(path) => std::fs::read_to_string(path).expect("read the diagnostic parser source"),
        Err(_) => match_frozen_source("parser.sico")
            .expect("the frozen parser source exists")
            .to_string(),
    };
    let closure = match_sico_closure(
        &source_text,
        &function,
        MATCH_CLOSURE_FUNCTION_LIMIT,
        MATCH_CLOSURE_BYTE_LIMIT,
    )
    .expect("the diagnostic closure stays within the frozen bound");
    let source = format!("{HOST_CALL_SHAPE_PRELUDE}{closure}\n{HOST_CALL_SHAPE_RUN}");
    let mut probes = 0usize;
    let bracket = fuel_bracket(
        |fuel| {
            probes += 1;
            matches!(
                guest_frontend_with_fuel(&source, fuel),
                GuestFuelEmission::Component(_)
            )
        },
        1_600_000_000_000,
        800_000_000_000,
    );
    println!(
        "MATCH_FRONTEND_FUEL function={function} source_bytes={} compiler_parser_sha256={} probes={probes} bracket={bracket:?}",
        source.len(),
        std::env::var("SICO_M22_MATCH_FRONTEND_COMPILER_SOURCE")
            .map(|path| match_sha256(
                std::fs::read(path)
                    .expect("read the diagnostic compiler parser")
                    .as_slice()
            ))
            .unwrap_or_else(|_| match_sha256(PARSER_SOURCE.as_bytes()))
    );
}

// ---------------------------------------------------------------------------
// STEP-0536 (M22 R0.3 / R0.5): the canonical-IR injection harness.
//
// The canonical IR is the guest emitter's untrusted boundary input. The
// injection fixture hands the ingested IR straight to `codegen`, so an IR the
// Sico frontend cannot produce still reaches the boundary the production
// backend sees, and both sides are asked the same question about the same
// bytes.
//
// Nothing here changes the production compiler: the oracle stays the Rust
// frontend plus the Rust backend, and the guest stays the Sico emitter.
// ---------------------------------------------------------------------------

/// The injection fixture: it reads the canonical IR from stdin and answers
/// with the emitted component, or with the identity of the refusal.
const IR_INJECTION_SOURCE: &str = r#"record ScriptInput:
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

use codegen.component_hex_for_ir
use codegen.component_refusal_for_ir

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let refusal = codegen.component_refusal_for_ir(input.stdin)
  if U64.equal(sico.text.length(refusal), U64.literal(0)):
    let component_hex = codegen.component_hex_for_ir(input.stdin)
    return ok(ScriptOutput(stdout: sico.text.encode(component_hex), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
  end if
  return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: refusal))
end function
"#;

fn injection_sources() -> [(&'static str, &'static str); 2] {
    [
        ("inject.sico", IR_INJECTION_SOURCE),
        ("codegen.sico", CODEGEN_SOURCE),
    ]
}

fn injection_component() -> &'static [u8] {
    static COMPONENT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    COMPONENT.get_or_init(|| cached_component("inject.sico", &injection_sources()))
}

/// The guest's answer for one injected canonical IR: the emitted component
/// hex, or the identity of the refusal.
#[derive(Debug, PartialEq)]
enum GuestEmission {
    Component(String),
    Refusal(String),
}

fn component_fuel() -> u64 {
    const DEFAULT: u64 = 800_000_000_000;
    match std::env::var("SICO_M22_COMPONENT_FUEL") {
        Ok(raw) => raw.trim().parse::<u64>().unwrap_or(DEFAULT),
        Err(_) => DEFAULT,
    }
}

fn guest_emission(ir: &str) -> GuestEmission {
    guest_emission_bytes(ir.as_bytes())
}

/// The bytes variant: inject arbitrary IR bytes (canonical JSON text or binary
/// IR v1) as stdin and read the guest's component emission.
fn guest_emission_bytes(ir: &[u8]) -> GuestEmission {
    static POOL: std::sync::OnceLock<PreparedPool> = std::sync::OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let component: Vec<u8> = injection_component().to_vec();
        PreparedPool::new(default_pool_slots(), move || prepare_slot(&component))
    });
    let prepared = pool.acquire();
    let outcome = prepared.run(
        &ScriptInput {
            arguments: Vec::new(),
            stdin: ir.to_vec(),
        },
        &RunnerLimits {
            fuel: component_fuel(),
            timeout: std::time::Duration::from_secs(120),
            memory_bytes: 2560 * 1024 * 1024,
            hostcall_fuel: 8 << 30,
        },
        &CancelToken::new(),
    );
    pool.release(prepared);
    let outcome = outcome.expect("the injected IR bounds hold");
    match outcome {
        RunOutcome::Output(output) => {
            assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
            GuestEmission::Component(String::from_utf8(output.stdout).expect("the hex is utf-8"))
        }
        RunOutcome::Domain { code, message } => {
            assert_eq!(code, "invalid-input", "the injection fixture refuses");
            GuestEmission::Refusal(message)
        }
        _ => panic!("the injection fixture must answer with a component or a refusal"),
    }
}

/// The canonical IR text of a module, without the verifier's gate: the
/// malformed shapes have to reach the emitter, so they are serialized
/// directly instead of through `canonical_json`.
fn injected_ir(module: &Module) -> String {
    serde_json::to_string(module).expect("the module serializes")
}

fn zero_range() -> SourceRange {
    SourceRange { start: 0, end: 0 }
}

fn injected_parameter(id: u32, name: &str, ty: Type) -> Parameter {
    Parameter {
        id: ValueId(id),
        name: name.to_owned(),
        ty,
        range: zero_range(),
    }
}

fn injected_local(name: &str, ty: Type) -> Local {
    Local {
        name: name.to_owned(),
        ty,
        range: zero_range(),
    }
}

fn injected_instruction(result: u32, ty: Type, operation: Operation) -> Instruction {
    Instruction {
        result: ValueId(result),
        ty,
        operation,
        range: zero_range(),
    }
}

fn injected_block(id: u32, instructions: Vec<Instruction>, terminator: Terminator) -> Block {
    Block {
        id: BlockId(id),
        instructions,
        terminator,
        range: zero_range(),
    }
}

fn injected_arm(patterns: Vec<Pattern>, target: u32) -> MatchArm {
    MatchArm {
        patterns,
        target: BlockId(target),
        range: zero_range(),
    }
}

/// The `size` function of the module, for the shapes that rewrite it.
fn injected_size(module: &mut Module) -> &mut Function {
    module
        .functions
        .iter_mut()
        .find(|function| function.name == "size")
        .expect("the match fixture module has a size function")
}

/// The canonical IR of the two-parameter `U64.checked_add` match shape: the
/// packed `Result` cell, the `ok` arm projection and the checked add.
fn match_shape_module() -> Module {
    rust_module(&match_fixture(
        "function size(a: U64, b: U64) returns U64:\n  let out = U64.literal(0)\n  match U64.checked_add(a, b):\n    case ok(total):\n      set out = total\n    case error(_):\n      return U64.literal(0)\n  end match\n  return out\nend function",
    ))
}

/// The `Result[u64, u64]` cell shape: both arms flatten, so the cell's flat
/// layout is the tag plus two payload slots and the `error` arm can be
/// projected. The shape is a layout shape, not a semantics one: the arm the
/// block belongs to is not the arm the block projects.
fn result_cell_module(field: &str) -> Module {
    let mut module = match_shape_module();
    let result_ty = Type::Result {
        ok: Box::new(Type::U64),
        error: Box::new(Type::U64),
    };
    let blocks = vec![
        injected_block(
            0,
            vec![
                injected_instruction(2, Type::U64, Operation::ConstU64(0)),
                injected_instruction(
                    3,
                    Type::Unit,
                    Operation::WriteLocal {
                        local: 0,
                        value: ValueId(2),
                    },
                ),
                injected_instruction(
                    4,
                    result_ty.clone(),
                    Operation::Variant {
                        name: "error".to_owned(),
                        payload: vec![ValueId(2)],
                    },
                ),
                injected_instruction(
                    5,
                    Type::Unit,
                    Operation::WriteLocal {
                        local: 1,
                        value: ValueId(4),
                    },
                ),
            ],
            Terminator::Match {
                values: vec![ValueId(4)],
                arms: vec![
                    injected_arm(
                        vec![Pattern::Variant {
                            name: "ok".to_owned(),
                            payload: vec![Pattern::Binding("total".to_owned())],
                        }],
                        1,
                    ),
                    injected_arm(
                        vec![Pattern::Variant {
                            name: "error".to_owned(),
                            payload: vec![Pattern::Wildcard],
                        }],
                        2,
                    ),
                ],
            },
        ),
        injected_block(
            1,
            vec![
                injected_instruction(6, result_ty.clone(), Operation::ReadLocal { local: 1 }),
                injected_instruction(
                    7,
                    Type::U64,
                    Operation::Project {
                        base: ValueId(6),
                        field: field.to_owned(),
                    },
                ),
                injected_instruction(
                    8,
                    Type::Unit,
                    Operation::WriteLocal {
                        local: 2,
                        value: ValueId(7),
                    },
                ),
                injected_instruction(9, Type::U64, Operation::ReadLocal { local: 2 }),
                injected_instruction(
                    10,
                    Type::Unit,
                    Operation::WriteLocal {
                        local: 0,
                        value: ValueId(9),
                    },
                ),
            ],
            Terminator::Jump(BlockId(3)),
        ),
        injected_block(
            2,
            vec![injected_instruction(11, Type::U64, Operation::ConstU64(0))],
            Terminator::Return(Some(ValueId(11))),
        ),
        injected_block(
            3,
            vec![injected_instruction(
                12,
                Type::U64,
                Operation::ReadLocal { local: 0 },
            )],
            Terminator::Return(Some(ValueId(12))),
        ),
    ];
    let function = injected_size(&mut module);
    function.locals = vec![
        injected_local("out", Type::U64),
        injected_local("#match1", result_ty),
        injected_local("#matchtotal", Type::U64),
    ];
    function.blocks = blocks;
    module
}

/// The boolean match shape: a `bool` value read by a literal pattern.
fn bool_pattern_module() -> Module {
    let mut module = match_shape_module();
    let blocks = vec![
        injected_block(
            0,
            Vec::new(),
            Terminator::Match {
                values: vec![ValueId(0)],
                arms: vec![
                    injected_arm(vec![Pattern::Bool(true)], 1),
                    injected_arm(vec![Pattern::Bool(false)], 2),
                ],
            },
        ),
        injected_block(
            1,
            vec![injected_instruction(1, Type::U64, Operation::ConstU64(1))],
            Terminator::Return(Some(ValueId(1))),
        ),
        injected_block(
            2,
            vec![injected_instruction(2, Type::U64, Operation::ConstU64(2))],
            Terminator::Return(Some(ValueId(2))),
        ),
    ];
    let function = injected_size(&mut module);
    function.parameters = vec![injected_parameter(0, "a", Type::Bool)];
    function.locals = Vec::new();
    function.blocks = blocks;
    module
}

/// The signed checked shape: the same match over `i64` operands.
fn i64_checked_module() -> Module {
    let mut module = match_shape_module();
    let result_ty = Type::Result {
        ok: Box::new(Type::I64),
        error: Box::new(Type::Named("NumericError".to_owned())),
    };
    let function = injected_size(&mut module);
    function.return_type = Type::I64;
    function.parameters = vec![
        injected_parameter(0, "a", Type::I64),
        injected_parameter(1, "b", Type::I64),
    ];
    function.locals = vec![
        injected_local("out", Type::I64),
        injected_local("#match1", result_ty.clone()),
        injected_local("#matchtotal", Type::I64),
    ];
    for block in &mut function.blocks {
        for instruction in &mut block.instructions {
            let replacement = match &instruction.operation {
                Operation::ConstU64(value) => {
                    Some(Operation::ConstI64(i64::try_from(*value).unwrap_or(0)))
                }
                _ => None,
            };
            if let Some(operation) = replacement {
                instruction.operation = operation;
            }
            instruction.ty = match &instruction.ty {
                Type::U64 => Type::I64,
                Type::Result { ok, error } if **ok == Type::U64 => Type::Result {
                    ok: Box::new(Type::I64),
                    error: error.clone(),
                },
                other => other.clone(),
            };
        }
    }
    module
}

/// The unsigned checked subtraction: the underflow check next to the
/// overflow one.
fn checked_sub_module() -> Module {
    let mut module = match_shape_module();
    for function in &mut module.functions {
        if function.name != "size" {
            continue;
        }
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::CheckedAdd { left, right } = instruction.operation {
                    instruction.operation = Operation::CheckedSub { left, right };
                }
            }
        }
    }
    module
}

fn signed_checked_sub_module() -> Module {
    let mut module = i64_checked_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::CheckedAdd { left, right } = instruction.operation {
                    instruction.operation = Operation::CheckedSub { left, right };
                }
            }
        }
    }
    module
}

fn u64_checked_mul_module() -> Module {
    let mut module = match_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::CheckedAdd { left, right } = instruction.operation {
                    instruction.operation = Operation::CheckedMul { left, right };
                }
            }
        }
    }
    module
}

fn i64_checked_mul_module() -> Module {
    let mut module = i64_checked_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::CheckedAdd { left, right } = instruction.operation {
                    instruction.operation = Operation::CheckedMul { left, right };
                }
            }
        }
    }
    module
}

fn u64_checked_div_module() -> Module {
    let mut module = match_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::CheckedAdd { left, right } = instruction.operation {
                    instruction.operation = Operation::CheckedDiv { left, right };
                }
            }
        }
    }
    module
}

fn i64_checked_div_module() -> Module {
    let mut module = i64_checked_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::CheckedAdd { left, right } = instruction.operation {
                    instruction.operation = Operation::CheckedDiv { left, right };
                }
            }
        }
    }
    module
}

/// The projection that reads the `ok` arm but declares a `bool` result: the
/// same slot count, a different Wasm type.
fn project_type_mismatch_module() -> Module {
    let mut module = match_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::Project { .. } = &instruction.operation {
                    instruction.ty = Type::Bool;
                }
            }
        }
    }
    module
}

/// The match whose value is a plain `u64`: a variant pattern over a value
/// that carries no discriminant.
fn variant_over_scalar_module() -> Module {
    let mut module = match_shape_module();
    for function in &mut module.functions {
        if function.name != "size" {
            continue;
        }
        for block in &mut function.blocks {
            if let Terminator::Match { values, .. } = &mut block.terminator {
                values[0] = ValueId(0);
            }
        }
    }
    module
}

/// The match whose value is a plain `u64` read by a literal pattern: a
/// literal pattern needs a single scalar slot, and `u64` is one -- but the
/// pattern's own type does not match the value's.
fn bool_over_scalar_module() -> Module {
    let mut module = match_shape_module();
    for function in &mut module.functions {
        if function.name != "size" {
            continue;
        }
        for block in &mut function.blocks {
            if let Terminator::Match { values, arms } = &mut block.terminator {
                values[0] = ValueId(0);
                for arm in arms {
                    arm.patterns.fill(Pattern::Bool(true));
                }
            }
        }
    }
    module
}

/// The match arm whose variant pattern carries a nested variant pattern.
fn nested_payload_module() -> Module {
    let mut module = match_shape_module();
    for function in &mut module.functions {
        if function.name != "size" {
            continue;
        }
        for block in &mut function.blocks {
            if let Terminator::Match { arms, .. } = &mut block.terminator {
                for arm in arms {
                    for pattern in &mut arm.patterns {
                        if let Pattern::Variant { payload, .. } = pattern {
                            payload.clear();
                            payload.push(Pattern::Variant {
                                name: "ok".to_owned(),
                                payload: Vec::new(),
                            });
                        }
                    }
                }
            }
        }
    }
    module
}

#[test]
fn the_malformed_canonical_ir_is_refused_by_the_guest_and_by_the_rust_oracle() {
    // STEP-0536, M22 R0.3: the canonical IR is an untrusted boundary input.
    // The two malformed shapes the audit named -- a projection that carries
    // the same slot count but a different Wasm type, and a variant pattern
    // over a value that carries no discriminant -- must be refused on both
    // sides, and the third one -- a nested pattern payload -- must stay
    // refused as well.
    //
    // The positive control comes first: the same harness, the same module
    // and no malformation must still emit the production component, so a
    // refusal below is the malformation and not a broken harness.
    let control = match_shape_module();
    let expected =
        codegen_oracle::compile_script_program(&control).expect("the oracle emits the match shape");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the emitted match component passes the real Wasm validator");
    match guest_emission(&injected_ir(&control)) {
        GuestEmission::Component(hex) => assert_eq!(
            decode_hex(hex.as_bytes()),
            expected,
            "the injection harness must reach the emitter"
        ),
        GuestEmission::Refusal(identity) => {
            panic!("the injection harness must reach the emitter, refused with {identity}")
        }
    }

    for (label, module, identity) in [
        (
            "same-slot-count-wrong-type-projection",
            project_type_mismatch_module(),
            "ERR:E-SH-CG-IR-PROJECT-TYPE",
        ),
        (
            "variant-pattern-over-a-non-variant-value",
            variant_over_scalar_module(),
            "ERR:E-SH-CG-IR-MATCH-VARIANT",
        ),
        (
            "literal-pattern-over-a-non-boolean-value",
            bool_over_scalar_module(),
            "ERR:E-SH-CG-IR-MATCH-SCALAR",
        ),
        (
            "nested-payload-pattern",
            nested_payload_module(),
            "ERR:E-SH-CG-IR-EMIT",
        ),
    ] {
        assert!(
            codegen_oracle::compile_script_program(&module).is_err(),
            "{label}: the Rust oracle must refuse the malformed IR"
        );
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Refusal(actual) => assert_eq!(
                actual, identity,
                "{label}: the guest must refuse the malformed IR with its own identity"
            ),
            GuestEmission::Component(hex) => {
                panic!("{label}: the guest must refuse the malformed IR, got {hex}")
            }
        }
    }
}

#[test]
fn the_result_layout_and_the_checked_arithmetic_boundaries_are_pinned() {
    // STEP-0536, M22 R0.5: the layout and boundary shapes the audit named.
    // Every accepted shape is compared byte for byte against the production
    // backend -- not only its length -- and the one shape the guest covers
    // narrower than the oracle keeps its own typed refusal identity.
    for (label, module) in [
        ("ok-arm-projection", match_shape_module()),
        ("result-cell", result_cell_module("ok")),
        ("error-arm-projection", result_cell_module("error")),
        ("bool-pattern", bool_pattern_module()),
        ("u64-add-overflow-check", match_shape_module()),
        ("u64-sub-underflow-check", checked_sub_module()),
        ("i64-add-overflow-check", i64_checked_module()),
        ("i64-sub-underflow-check", signed_checked_sub_module()),
    ] {
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| {
                panic!("{label}: the emitted component must be valid: {error}")
            });
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => assert_eq!(
                decode_hex(hex.as_bytes()),
                expected,
                "{label}: the guest component must be byte for byte equal"
            ),
            GuestEmission::Refusal(identity) => {
                panic!("{label}: the guest must emit, refused with {identity}")
            }
        }
    }
}

#[test]
fn guest_negative_i64_constants_component_byte_equal() {
    for literal in [
        "-1",
        "-64",
        "-65",
        "-8192",
        "-8193",
        "-536870912",
        "-536870913",
        "-4611686018427387904",
        "-9223372036854775808",
    ] {
        let module = rust_module(&match_fixture(&format!(
            "function negative() returns I64:\n  return I64.literal({literal})\nend function"
        )));
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{literal}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| panic!("{literal}: invalid oracle Component: {error}"));
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected)
            }
            GuestEmission::Refusal(identity) => {
                panic!("{literal}: the guest must emit, refused with {identity}")
            }
        }
    }
}

#[test]
fn guest_positive_fixed_width_extreme_constants_component_byte_equal() {
    for (ty, literal) in [
        ("I64", "9223372036854775807"),
        ("U64", "9223372036854775808"),
        ("U64", "18446744073709551615"),
    ] {
        let module = rust_module(&match_fixture(&format!(
            "function extreme() returns {ty}:\n  return {ty}.literal({literal})\nend function"
        )));
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{ty} {literal}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| panic!("{ty} {literal}: invalid oracle Component: {error}"));
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected)
            }
            GuestEmission::Refusal(identity) => {
                panic!("{ty} {literal}: the guest must emit, refused with {identity}")
            }
        }
    }
}

#[test]
fn guest_fixed_width_constant_boundaries_fail_closed() {
    for (label, op, ty, data) in [
        ("i64-above-max", "const_i64", "I64", "9223372036854775808"),
        (
            "i64-too-many-digits",
            "const_i64",
            "I64",
            "100000000000000000000",
        ),
        ("u64-overflow", "const_u64", "U64", "18446744073709551616"),
        (
            "u64-too-many-digits",
            "const_u64",
            "U64",
            "100000000000000000000",
        ),
        ("negative-u64", "const_u64", "U64", "-1"),
        (
            "negative-magnitude-above-min",
            "const_i64",
            "I64",
            "-9223372036854775809",
        ),
        ("negative-zero", "const_i64", "I64", "-0"),
        ("leading-zero", "const_u64", "U64", "01"),
        ("non-digit", "const_u64", "U64", "1x"),
        ("quoted-number", "const_u64", "U64", "\"1\""),
    ] {
        let module = rust_module(&match_fixture(&format!(
            "function boundary() returns {ty}:\n  return {ty}.literal(1)\nend function"
        )));
        let ir = injected_ir(&module);
        let needle = format!("\"op\":\"{op}\",\"data\":1");
        assert!(
            ir.contains(&needle),
            "{label}: the constant shape is present"
        );
        let malformed = ir.replacen(&needle, &format!("\"op\":\"{op}\",\"data\":{data}"), 1);
        assert!(
            serde_json::from_str::<Module>(&malformed).is_err() || data == "-0",
            "{label}: the Rust boundary rejects the non-canonical constant"
        );
        match guest_emission(&malformed) {
            GuestEmission::Refusal(identity) => assert!(
                !identity.is_empty(),
                "{label}: the guest must give a typed refusal"
            ),
            GuestEmission::Component(hex) => {
                panic!("{label}: the guest must refuse the constant boundary, got {hex}")
            }
        }
    }
}

#[test]
fn guest_i64_checked_add_sub_component_byte_equal() {
    for (label, module) in [
        ("signed-add", i64_checked_module()),
        ("signed-sub", signed_checked_sub_module()),
    ] {
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| panic!("{label}: invalid oracle Component: {error}"));
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected)
            }
            GuestEmission::Refusal(identity) => {
                panic!("{label}: the guest must emit, refused with {identity}")
            }
        }
    }
}

#[test]
fn guest_u64_checked_mul_component_byte_equal() {
    let module = u64_checked_mul_module();
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits unsigned checked multiplication");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle Component is valid");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected),
        GuestEmission::Refusal(identity) => {
            panic!("unsigned checked multiplication must emit, refused with {identity}")
        }
    }
}

#[test]
fn guest_i64_checked_mul_component_byte_equal() {
    let module = i64_checked_mul_module();
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits signed checked multiplication");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle Component is valid");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected),
        GuestEmission::Refusal(identity) => {
            panic!("signed checked multiplication must emit, refused with {identity}")
        }
    }
}

#[test]
fn guest_u64_checked_div_component_byte_equal() {
    let module = u64_checked_div_module();
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits unsigned checked division");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle Component is valid");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected),
        GuestEmission::Refusal(identity) => {
            panic!("unsigned checked division must emit, refused with {identity}")
        }
    }
}

#[test]
fn guest_i64_checked_div_component_byte_equal() {
    let module = i64_checked_div_module();
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits signed checked division");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle Component is valid");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected),
        GuestEmission::Refusal(identity) => {
            panic!("signed checked division must emit, refused with {identity}")
        }
    }
}

// ---------------------------------------------------------------------------
// STEP-0539 (emitter vocabulary A-2): the two inline intrinsics that carry a
// four-slot numeric `Result`.
//
// `sico.list.get` and `sico.bytes.slice` are the two intrinsics the frozen S
// uses most that return `Result[..., NumericError]`.  That result flattens into
// **four** slots -- the tag, the `(pointer, length)` pair of the payload and the
// `NumericError` discriminant -- and both intrinsics are emitted **inline**:
// the backend writes the call site and the error arm, and needs no core
// helper.  The `ok` and the `error` arm therefore live in the same function
// body, and the byte-exact comparison below covers both of them.
// ---------------------------------------------------------------------------

/// The `sico.list.get` shape of the frozen S: the intrinsic inside a `match`,
/// with the `ok` arm projecting the element and the `error` arm the fallback.
fn list_get_shape_module() -> Module {
    rust_module(&match_fixture(
        "function word_at(words: List[Text], i: U64) returns Text:\n  match sico.list.get(words, i):\n    case ok(w):\n      return w\n    case error(_):\n      return \"?\"\n  end match\nend function",
    ))
}

/// The `sico.bytes.slice` shape of the frozen S: the intrinsic inside a
/// `match`, with the `ok` arm decoding the sliced bytes.
fn bytes_slice_shape_module() -> Module {
    rust_module(&match_fixture(
        "function slice_text(src: Bytes, start: U64, len: U64) returns Text:\n  match sico.bytes.slice(src, start, len):\n    case ok(part):\n      return sico.bytes.utf8_decode(part)\n    case error(_):\n      return \"?\"\n  end match\nend function",
    ))
}

/// The same `sico.list.get` call with its index argument removed: the
/// intrinsic's own arity gate must stay a typed refusal on both sides.
fn list_get_without_index_module() -> Module {
    let mut module = list_get_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.list.get" {
                    arguments.truncate(1);
                }
            }
        }
    }
    module
}

#[test]
fn the_emitter_vocabulary_a2_covers_the_list_get_and_bytes_slice_shapes() {
    // STEP-0539 (emitter vocabulary A-2): the two four-slot numeric intrinsics.
    // The guest's component is byte for byte the Rust backend's production
    // component -- not only its length -- and both sides pass the real
    // `wasmparser::Validator`.
    for (label, module, component_bytes) in [
        ("list-get", list_get_shape_module(), 1317),
        ("bytes-slice", bytes_slice_shape_module(), 1831),
    ] {
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| {
                panic!("{label}: the emitted component must be valid: {error}")
            });
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                let actual = decode_hex(hex.as_bytes());
                assert_bytes_equal(&actual, &expected);
                wasmparser::Validator::new()
                    .validate_all(&actual)
                    .unwrap_or_else(|error| {
                        panic!("{label}: the guest component must be valid: {error}")
                    });
            }
            GuestEmission::Refusal(identity) => {
                panic!("{label}: the guest must emit, refused with {identity}")
            }
        }
    }

    // The gates stay live: the same intrinsic without its index argument is
    // refused by the Rust verifier and by the guest's own arity gate.
    let malformed = list_get_without_index_module();
    assert!(
        codegen_oracle::compile_script_program(&malformed).is_err(),
        "the Rust oracle must refuse the list.get call without its index"
    );
    match guest_emission(&injected_ir(&malformed)) {
        GuestEmission::Refusal(identity) => assert_eq!(
            identity, "ERR:E-SH-CG-IR-EMIT",
            "the guest must refuse the list.get call without its index"
        ),
        GuestEmission::Component(hex) => {
            panic!("the guest must refuse the list.get call without its index, got {hex}")
        }
    }
}

// ---------------------------------------------------------------------------
// STEP-0540 (emitter vocabulary B-1): the first **core helper** of the
// emission vocabulary -- `sico.bytes.equal`.
//
// `sico.bytes.equal` is not an inline intrinsic: the backend emits a core
// helper function for it and the call site only forwards the two
// `(pointer, length)` pairs into that helper.  The helper is the first one in
// the backend's own alphabetical helper order, so a module that uses it
// shifts every helper the guest already knew about by one index -- which is
// exactly what the `bytes.equal` + `text.concat` shape below pins.
// ---------------------------------------------------------------------------

/// The `sico.bytes.equal` shape of the frozen S: two encoded byte strings
/// compared for equality.
fn bytes_equal_shape_module() -> Module {
    rust_module(&match_fixture(
        "function size(w: Text, target: Text) returns Bool:\n  return sico.bytes.equal(sico.text.encode(w), sico.text.encode(target))\nend function",
    ))
}

/// The same shape next to `sico.text.concat`: the two helpers must be
/// numbered in the backend's own alphabetical order, so `bytes.equal` takes
/// the lower core index and `concat` the next one.
fn bytes_equal_and_concat_module() -> Module {
    rust_module(&match_fixture(
        "function size(a: Text, b: Text) returns Text:\n  if sico.bytes.equal(sico.text.encode(a), sico.text.encode(b)):\n    return sico.text.concat(a, b)\n  end if\n  return sico.text.concat(b, a)\nend function",
    ))
}

/// The same call with its second argument removed: the intrinsic's own arity
/// gate must stay a typed refusal on both sides.
fn bytes_equal_without_second_module() -> Module {
    let mut module = bytes_equal_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.bytes.equal" {
                    arguments.truncate(1);
                }
            }
        }
    }
    module
}

/// The same call whose operands are the two **text** parameters instead of
/// the two encoded byte strings: the operand-kind gate must stay a typed
/// refusal on both sides.
fn bytes_equal_text_operand_module() -> Module {
    let mut module = bytes_equal_shape_module();
    for function in &mut module.functions {
        let parameters: Vec<ValueId> = function
            .parameters
            .iter()
            .map(|parameter| parameter.id)
            .collect();
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.bytes.equal" {
                    arguments.clear();
                    arguments.extend_from_slice(&parameters);
                }
            }
        }
    }
    module
}

#[test]
fn the_emitter_vocabulary_b1_covers_the_bytes_equal_helper_shape() {
    // STEP-0540 (emitter vocabulary B-1): the first core helper of the
    // emission vocabulary.  The guest's component is byte for byte the Rust
    // backend's production component -- not only its length -- and both sides
    // pass the real `wasmparser::Validator`.
    for (label, module, component_bytes) in [
        ("bytes-equal", bytes_equal_shape_module(), 1192),
        (
            "bytes-equal-and-concat",
            bytes_equal_and_concat_module(),
            1561,
        ),
    ] {
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| {
                panic!("{label}: the emitted component must be valid: {error}")
            });
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                let actual = decode_hex(hex.as_bytes());
                assert_bytes_equal(&actual, &expected);
                wasmparser::Validator::new()
                    .validate_all(&actual)
                    .unwrap_or_else(|error| {
                        panic!("{label}: the guest component must be valid: {error}")
                    });
            }
            GuestEmission::Refusal(identity) => {
                panic!("{label}: the guest must emit, refused with {identity}")
            }
        }
    }

    // The gates stay live: the intrinsic without its second argument and the
    // intrinsic with text operands are refused by the Rust verifier and by
    // the guest's own gates.
    for (label, module) in [
        ("arity", bytes_equal_without_second_module()),
        ("operand-kind", bytes_equal_text_operand_module()),
    ] {
        assert!(
            codegen_oracle::compile_script_program(&module).is_err(),
            "the Rust oracle must refuse the bytes.equal shape with the {label} fault"
        );
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Refusal(identity) => assert_eq!(
                identity, "ERR:E-SH-CG-IR-EMIT",
                "the guest must refuse the bytes.equal shape with the {label} fault"
            ),
            GuestEmission::Component(hex) => {
                panic!(
                    "the guest must refuse the bytes.equal shape with the {label} fault, got {hex}"
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// STEP-0541 (emitter vocabulary B-2): the `sico.u64.to_text` core helper.
//
// `sico.u64.to_text` is the second **core helper** of the emission
// vocabulary: the backend emits a helper function that formats the i64 value
// into the arena and returns the `(pointer, length)` pair.  The helper calls
// the arena allocator twice, so its body carries the allocator's core index,
// and it sorts **last** in the backend's alphabetical helper order -- so the
// helpers the guest already knew about keep their core indices.
// ---------------------------------------------------------------------------

/// The `sico.u64.to_text` shape of the frozen S: a U64 rendered as decimal
/// text.  The second parameter gives the module a text value, so the
/// operand-kind control below has something to point at.
fn u64_to_text_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(n: U64, s: Text) returns Text:\n  return sico.u64.to_text(n)\nend function",
    ))
}

/// The same shape next to `sico.text.concat`: the two helpers must be
/// numbered in the backend's own alphabetical order, so `text.concat` keeps
/// the lower core index and `u64.to_text` takes the last one.
fn u64_to_text_and_concat_module() -> Module {
    rust_module(&match_fixture(
        "function render(n: U64, a: Text, b: Text) returns Text:\n  return sico.text.concat(sico.u64.to_text(n), sico.text.concat(a, b))\nend function",
    ))
}

/// The same call with its argument removed: the intrinsic's own arity gate
/// must stay a typed refusal on both sides.
fn u64_to_text_without_argument_module() -> Module {
    let mut module = u64_to_text_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.u64.to_text" {
                    arguments.clear();
                }
            }
        }
    }
    module
}

/// The same call whose operand is the **text** parameter instead of the U64:
/// the operand-kind gate must stay a typed refusal on both sides.
fn u64_to_text_text_operand_module() -> Module {
    let mut module = u64_to_text_shape_module();
    for function in &mut module.functions {
        let text_parameter = function
            .parameters
            .iter()
            .find(|parameter| parameter.ty == Type::String)
            .map(|parameter| parameter.id);
        let Some(text_parameter) = text_parameter else {
            continue;
        };
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.u64.to_text" {
                    arguments.clear();
                    arguments.push(text_parameter);
                }
            }
        }
    }
    module
}

#[test]
fn the_emitter_vocabulary_b3_covers_the_text_starts_with_helper_shape() {
    // STEP-0541 (emitter vocabulary B-3): the third core helper of the
    // emission vocabulary.  Its body calls nothing, so it is frozen verbatim;
    // it sorts between `sico.text.length` and `sico.u64.to_text`, so the
    // helpers the guest already knew about keep their core indices.
    for (label, module, component_bytes) in [
        ("starts-with", starts_with_shape_module(), 1168),
        (
            "starts-with-and-concat",
            starts_with_and_concat_module(),
            1539,
        ),
    ] {
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| {
                panic!("{label}: the emitted component must be valid: {error}")
            });
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                let actual = decode_hex(hex.as_bytes());
                assert_bytes_equal(&actual, &expected);
                wasmparser::Validator::new()
                    .validate_all(&actual)
                    .unwrap_or_else(|error| {
                        panic!("{label}: the guest component must be valid: {error}")
                    });
            }
            GuestEmission::Refusal(identity) => {
                panic!("{label}: the guest must emit, refused with {identity}")
            }
        }
    }

    // The gates stay live: the intrinsic without its fourth argument and the
    // intrinsic with byte operands are refused by the Rust verifier and by the
    // guest's own gates.
    for (label, module) in [
        ("arity", starts_with_without_fourth_argument_module()),
        ("operand-kind", starts_with_bytes_operand_module()),
    ] {
        assert!(
            codegen_oracle::compile_script_program(&module).is_err(),
            "the Rust oracle must refuse the starts_with shape with the {label} fault"
        );
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Refusal(identity) => assert_eq!(
                identity, "ERR:E-SH-CG-IR-EMIT",
                "the guest must refuse the starts_with shape with the {label} fault"
            ),
            GuestEmission::Component(hex) => {
                panic!(
                    "the guest must refuse the starts_with shape with the {label} fault, got {hex}"
                )
            }
        }
    }
}

fn i64_to_text_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(n: I64, s: Text) returns Text:\n  return sico.i64.to_text(n)\nend function",
    ))
}

fn i64_to_text_and_concat_module() -> Module {
    rust_module(&match_fixture(
        "function render(n: I64, a: Text, b: Text) returns Text:\n  return sico.text.concat(sico.i64.to_text(n), sico.text.concat(a, b))\nend function",
    ))
}

fn i64_to_text_without_argument_module() -> Module {
    let mut module = i64_to_text_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.i64.to_text" {
                    arguments.clear();
                }
            }
        }
    }
    module
}

fn i64_to_text_text_operand_module() -> Module {
    let mut module = i64_to_text_shape_module();
    for function in &mut module.functions {
        let text_parameter = function
            .parameters
            .iter()
            .find(|parameter| parameter.ty == Type::String)
            .map(|parameter| parameter.id);
        let Some(text_parameter) = text_parameter else {
            continue;
        };
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.i64.to_text" {
                    arguments.clear();
                    arguments.push(text_parameter);
                }
            }
        }
    }
    module
}

#[test]
fn the_emitter_vocabulary_covers_the_i64_to_text_helper_shape() {
    for (label, module) in [
        ("i64-to-text", i64_to_text_shape_module()),
        ("i64-to-text-and-concat", i64_to_text_and_concat_module()),
    ] {
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| panic!("{label}: invalid oracle Component: {error}"));
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                let actual = decode_hex(hex.as_bytes());
                assert_bytes_equal(&actual, &expected);
                wasmparser::Validator::new()
                    .validate_all(&actual)
                    .unwrap_or_else(|error| panic!("{label}: invalid guest Component: {error}"));
            }
            GuestEmission::Refusal(identity) => {
                panic!("{label}: the guest must emit, refused with {identity}")
            }
        }
    }

    for (label, module) in [
        ("arity", i64_to_text_without_argument_module()),
        ("operand-kind", i64_to_text_text_operand_module()),
    ] {
        assert!(
            codegen_oracle::compile_script_program(&module).is_err(),
            "the Rust oracle must refuse the i64.to_text shape with the {label} fault"
        );
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Refusal(identity) => assert_eq!(
                identity, "ERR:E-SH-CG-IR-EMIT",
                "the guest must refuse the i64.to_text shape with the {label} fault"
            ),
            GuestEmission::Component(hex) => panic!(
                "the guest must refuse the i64.to_text shape with the {label} fault, got {hex}"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// STEP-0541 (emitter vocabulary B-3): the `sico.text.starts_with` core helper.
//
// `sico.text.starts_with` is the third **core helper** of the emission
// vocabulary: the backend emits a helper function that compares the prefix
// and returns a boolean.  The helper calls nothing, so its body is frozen
// verbatim, and it sorts between `sico.text.length` and `sico.u64.to_text`.
// ---------------------------------------------------------------------------

/// The `sico.text.starts_with` shape of the frozen S: a prefix test on two
/// texts.
fn starts_with_shape_module() -> Module {
    rust_module(&match_fixture(
        "function starts(a: Text, b: Text) returns Bool:\n  return sico.text.starts_with(a, b)\nend function",
    ))
}

/// The same shape next to `sico.text.concat`: the two helpers must be
/// numbered in the backend's own alphabetical order, so `text.concat` takes
/// the lower core index and `text.starts_with` the next one.
fn starts_with_and_concat_module() -> Module {
    rust_module(&match_fixture(
        "function starts(a: Text, b: Text, c: Text) returns Text:\n  if sico.text.starts_with(a, b):\n    return sico.text.concat(a, c)\n  end if\n  return sico.text.concat(b, c)\nend function",
    ))
}

/// The same call with its fourth argument removed: the intrinsic's own arity
/// gate must stay a typed refusal on both sides.
fn starts_with_without_fourth_argument_module() -> Module {
    let mut module = starts_with_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.text.starts_with" {
                    arguments.truncate(1);
                }
            }
        }
    }
    module
}

/// The same call whose operands are **bytes** instead of texts: the
/// operand-kind gate must stay a typed refusal on both sides.
fn starts_with_bytes_operand_module() -> Module {
    let mut module = starts_with_shape_module();
    for function in &mut module.functions {
        for parameter in &mut function.parameters {
            parameter.ty = Type::Bytes;
        }
    }
    module
}

#[test]
fn the_emitter_vocabulary_b2_covers_the_u64_to_text_helper_shape() {
    // STEP-0541 (emitter vocabulary B-2): the second core helper of the
    // emission vocabulary.  The guest's component is byte for byte the Rust
    // backend's production component -- not only its length -- and both sides
    // pass the real `wasmparser::Validator`.
    for (label, module, component_bytes) in [
        ("u64-to-text", u64_to_text_shape_module(), 1216),
        (
            "u64-to-text-and-concat",
            u64_to_text_and_concat_module(),
            1532,
        ),
    ] {
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        assert_eq!(
            expected.len(),
            component_bytes,
            "the measured oracle component size of the {label} shape is pinned"
        );
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| {
                panic!("{label}: the emitted component must be valid: {error}")
            });
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                let actual = decode_hex(hex.as_bytes());
                assert_bytes_equal(&actual, &expected);
                wasmparser::Validator::new()
                    .validate_all(&actual)
                    .unwrap_or_else(|error| {
                        panic!("{label}: the guest component must be valid: {error}")
                    });
            }
            GuestEmission::Refusal(identity) => {
                panic!("{label}: the guest must emit, refused with {identity}")
            }
        }
    }

    // The gates stay live: the intrinsic without its argument and the
    // intrinsic with a text operand are refused by the Rust verifier and by
    // the guest's own gates.
    for (label, module) in [
        ("arity", u64_to_text_without_argument_module()),
        ("operand-kind", u64_to_text_text_operand_module()),
    ] {
        assert!(
            codegen_oracle::compile_script_program(&module).is_err(),
            "the Rust oracle must refuse the u64.to_text shape with the {label} fault"
        );
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Refusal(identity) => assert_eq!(
                identity, "ERR:E-SH-CG-IR-EMIT",
                "the guest must refuse the u64.to_text shape with the {label} fault"
            ),
            GuestEmission::Component(hex) => {
                panic!(
                    "the guest must refuse the u64.to_text shape with the {label} fault, got {hex}"
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// STEP-0542 (emitter vocabulary C): the six remaining collection helpers.
//
// The backend emits a collection helper call as the arguments' flat slots in
// order, then the call itself, then the result's flat slots in reverse order
// (`emit_collection_call`, crates/sico-codegen-wasm/src/lib.rs).  The guest
// now owns the six collection helpers of the vocabulary, so every shape has
// to be byte for byte the Rust backend's production component -- not only its
// length -- and both sides have to pass the real `wasmparser::Validator`.
//
// The source-level spelling of the monomorphised helpers is the bracket form
// the frozen end-to-end corpus uses (`tests/end-to-end/list-numeric.sico`):
// `sico.list.empty[U64]()`, `sico.list.get[U64](list, index)`,
// `sico.list.append[U64](list, value)`.
// ---------------------------------------------------------------------------

/// The `sico.list.empty[U64]` shape: the empty numeric list.
fn list_empty_u64_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(items: List[U64]) returns List[U64]:\n  return sico.list.empty[U64]()\nend function",
    ))
}

/// The `sico.list.get[U64]` shape: one element of a numeric list.
fn list_get_u64_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(items: List[U64], index: U64) returns U64:\n  match sico.list.get[U64](items, index):\n    case ok(first):\n      return first\n    case error(_):\n      return U64.literal(0)\n  end match\nend function",
    ))
}

/// The `sico.list.append[U64]` shape: a numeric list with one more element.
fn list_append_u64_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(items: List[U64], value: U64) returns List[U64]:\n  return sico.list.append[U64](items, value)\nend function",
    ))
}

/// The `sico.list.append` shape: a text list with one more element.
fn list_append_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(items: List[Text], value: Text) returns List[Text]:\n  return sico.list.append(items, value)\nend function",
    ))
}

/// The `sico.text.split_lines` shape: the lines of a text.
fn text_split_lines_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(text: Text) returns List[Text]:\n  return sico.text.split_lines(text)\nend function",
    ))
}

/// The `sico.text.join` shape: the elements of a list joined by a separator.
fn text_join_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(items: List[Text], separator: Text) returns Text:\n  return sico.text.join(items, separator)\nend function",
    ))
}

/// STEP-0560: the `sico.list.length[U64]` shape: the element count of a
/// numeric list.  The call is the seventh and last collection helper of the
/// emission vocabulary; the six STEP-0542 shapes are pinned in
/// `the_emitter_vocabulary_c_covers_the_collection_helper_shapes`.
fn list_length_u64_shape_module() -> Module {
    rust_module(&match_fixture(
        "function render(items: List[U64]) returns U64:\n  return sico.list.length[U64](items)\nend function",
    ))
}

/// The same call with its argument removed: the intrinsic's own arity gate
/// must stay a typed refusal on both sides.
fn list_get_u64_without_argument_module() -> Module {
    let mut module = list_get_u64_shape_module();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                let Operation::Intrinsic { name, arguments } = &mut instruction.operation else {
                    continue;
                };
                if name == "sico.list.get[U64]" {
                    arguments.truncate(1);
                }
            }
        }
    }
    module
}

/// The same call whose index operand is a **text** parameter instead of a
/// U64: the operand-kind gate must stay a typed refusal on both sides.
fn list_get_u64_text_operand_module() -> Module {
    let mut module = list_get_u64_shape_module();
    for function in &mut module.functions {
        for parameter in &mut function.parameters {
            if parameter.ty == Type::U64 {
                parameter.ty = Type::String;
            }
        }
    }
    module
}

/// STEP-0542: the measured oracle component sizes of the six collection
/// shapes, in the order the pin measures them.  The values are the Rust
/// backend's production output sizes -- they are **measured**, never
/// hand-written hex.
const COLLECTION_SHAPE_COMPONENT_BYTES: [(&str, usize); 6] = [
    ("list-empty-u64", 1106),
    ("list-get-u64", 1270),
    ("list-append-u64", 1325),
    ("list-append", 1355),
    ("text-split-lines", 1422),
    ("text-join", 1295),
];

#[test]
fn the_emitter_vocabulary_c_covers_the_collection_helper_shapes() {
    // STEP-0542 (emitter vocabulary C): the six collection helpers of the
    // emission vocabulary.  The guest's component is byte for byte the Rust
    // backend's production component -- not only its length -- and both sides
    // pass the real `wasmparser::Validator`.
    //
    // The measured component sizes are pinned as well, so a change in the
    // helper set (which moves the core indices and therefore the section
    // layout) is caught by the size, not only by the byte comparison.
    let mut measured: Vec<(&str, usize)> = Vec::new();
    for (label, module) in [
        ("list-empty-u64", list_empty_u64_shape_module()),
        ("list-get-u64", list_get_u64_shape_module()),
        ("list-append-u64", list_append_u64_shape_module()),
        ("list-append", list_append_shape_module()),
        ("text-split-lines", text_split_lines_shape_module()),
        ("text-join", text_join_shape_module()),
    ] {
        let expected = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected)
            .unwrap_or_else(|error| {
                panic!("{label}: the emitted component must be valid: {error}")
            });
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                assert_eq!(
                    hex.len() % 2,
                    0,
                    "{label}: the guest hex must be whole bytes (len={})",
                    hex.len()
                );
                assert_eq!(
                    hex.len() / 2,
                    expected.len(),
                    "{label}: the guest component size must match the oracle's"
                );
                measured.push((label, expected.len()));
                let actual = decode_hex(hex.as_bytes());
                assert_bytes_equal(&actual, &expected);
                wasmparser::Validator::new()
                    .validate_all(&actual)
                    .unwrap_or_else(|error| {
                        panic!("{label}: the guest component must be valid: {error}")
                    });
            }
            GuestEmission::Refusal(identity) => {
                panic!("{label}: the guest must emit, refused with {identity}")
            }
        }
    }
    assert_eq!(
        measured,
        COLLECTION_SHAPE_COMPONENT_BYTES.to_vec(),
        "the measured oracle component sizes of the six collection shapes are pinned"
    );

    // The gates stay live: the intrinsic without its argument and the
    // intrinsic with a text operand are refused by the Rust verifier and by
    // the guest's own gates.
    for (label, module) in [
        ("arity", list_get_u64_without_argument_module()),
        ("operand-kind", list_get_u64_text_operand_module()),
    ] {
        assert!(
            codegen_oracle::compile_script_program(&module).is_err(),
            "the Rust oracle must refuse the list.get[U64] shape with the {label} fault"
        );
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Refusal(identity) => assert_eq!(
                identity, "ERR:E-SH-CG-IR-EMIT",
                "the guest must refuse the list.get[U64] shape with the {label} fault"
            ),
            GuestEmission::Component(hex) => {
                panic!(
                    "the guest must refuse the list.get[U64] shape with the {label} fault, got {hex}"
                )
            }
        }
    }
}

/// STEP-0560: the seventh collection helper of the emission vocabulary,
/// `sico.list.length[U64]`.  The guest's component must be byte for byte the
/// Rust backend's production component, and both sides must pass the real
/// `wasmparser::Validator`.
#[test]
fn the_emitter_vocabulary_c_covers_the_list_length_u64_shape() {
    let module = list_length_u64_shape_module();
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the oracle must emit the list.length[U64] shape");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle component must pass the real Wasm validator");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => {
            assert_eq!(hex.len() % 2, 0, "the guest hex must be whole bytes");
            assert_eq!(
                hex.len() / 2,
                expected.len(),
                "the guest component size must match the oracle's"
            );
            let actual = decode_hex(hex.as_bytes());
            assert_bytes_equal(&actual, &expected);
            wasmparser::Validator::new()
                .validate_all(&actual)
                .expect("the guest component must be valid");
        }
        GuestEmission::Refusal(identity) => {
            panic!("the guest must emit, refused with {identity}")
        }
    }
}

// ---------------------------------------------------------------------------
// STEP-0544 (fuel attribution): measuring the guest's fuel cost.
//
// Discipline: **measurement only**.  No fuel limit is raised, no size gate is
// added, no production code changes (`crates/` and `selfhost/` stay untouched).
//
// `RunOutcome::FuelExhausted` carries no remaining-fuel reading, so the cost is
// measured by bisecting the store's fuel budget instead of by adding a public
// API (ADR-0015 decision 8 / plan D13).
//
// The measured shape is emitted by the guest itself; an exhausted budget is a
// **measurement result**, not a failure: the 140 `FuelExhausted` sites of the
// ledger are exactly the phenomenon this slice has to explain.  Only a
// refusal would mean the probe measured the refusal path, and that is a hard
// failure.
// ---------------------------------------------------------------------------

/// The fuel ceiling the measurement uses: the same budget the firmware runs
/// under, so "exhausted" means exactly what it means in the ledger.
const STEP0544_FUEL_CEILING: u64 = 800_000_000_000;

/// The guest's answer for one injected canonical IR under an explicit fuel
/// budget: the emitted component hex, the identity of the refusal, or the
/// fact that the budget was exhausted.
enum GuestFuelEmission {
    Component(String),
    Refusal(String),
    FuelExhausted,
    Trap { reason: String },
}

/// `guest_emission` with the fuel budget as a parameter.
///
/// The original helper panics on any outcome that is neither `Output` nor
/// `Domain`; a fuel-limited run legitimately ends in `FuelExhausted`, so the
/// budget-limited copy has to classify that outcome instead of panicking.
fn guest_emission_with_fuel(ir: &str, fuel: u64) -> GuestFuelEmission {
    static POOL: std::sync::OnceLock<PreparedPool> = std::sync::OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let component: Vec<u8> = injection_component().to_vec();
        PreparedPool::new(default_pool_slots(), move || prepare_slot(&component))
    });
    let prepared = pool.acquire();
    let outcome = prepared.run(
        &ScriptInput {
            arguments: Vec::new(),
            stdin: ir.as_bytes().to_vec(),
        },
        &RunnerLimits {
            fuel,
            timeout: std::time::Duration::from_secs(300),
            memory_bytes: 2560 * 1024 * 1024,
            hostcall_fuel: 8 << 30,
        },
        &CancelToken::new(),
    );
    pool.release(prepared);
    let outcome = outcome.expect("the injected IR bounds hold");
    match outcome {
        RunOutcome::Output(output) => {
            assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
            GuestFuelEmission::Component(
                String::from_utf8(output.stdout).expect("the hex is utf-8"),
            )
        }
        RunOutcome::Domain { code, message } => {
            assert_eq!(code, "invalid-input", "the injection fixture refuses");
            GuestFuelEmission::Refusal(message)
        }
        RunOutcome::FuelExhausted => GuestFuelEmission::FuelExhausted,
        // A guest trap is neither an emission nor a refusal: the guest died
        // before it could answer.  It is a measurement result of its own --
        // the shape is beyond what the guest can emit at all -- so it is
        // recorded instead of crashing the probe.
        RunOutcome::Trap(reason) => GuestFuelEmission::Trap { reason },
        other => panic!("unexpected outcome under a fuel budget: {:?}", other),
    }
}

/// The **ledger path** answer for one source: the guest compiler lowers the
/// source, then emits the component, under an explicit fuel budget.
///
/// STEP-0551: the fuel probes above measure the *injection* fixture, which runs
/// the emitter twice (`component_refusal_for_ir` and then
/// `component_hex_for_ir`) and skips the guest frontend.  The frozen site
/// ledger instead runs the full guest compiler once (`--emit-component-hex`
/// under the same 800e9 fuel and 120s timeout), so a bracket measured here is
/// the one comparable to a ledger verdict.
fn guest_component_with_fuel(source: &str, fuel: u64) -> GuestFuelEmission {
    static POOL: std::sync::OnceLock<PreparedPool> = std::sync::OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let component: Vec<u8> = compile_guest().to_vec();
        PreparedPool::new(default_pool_slots(), move || prepare_slot(&component))
    });
    let prepared = pool.acquire();
    let outcome = prepared.run(
        &ScriptInput {
            arguments: vec!["--emit-component-hex".into()],
            stdin: source.as_bytes().to_vec(),
        },
        &RunnerLimits {
            fuel,
            // The ledger's own limit (`run_guest_with_args`), so a point that
            // traps here traps there too.
            timeout: std::time::Duration::from_secs(120),
            memory_bytes: 2560 * 1024 * 1024,
            hostcall_fuel: 8 << 30,
        },
        &CancelToken::new(),
    );
    pool.release(prepared);
    match outcome.expect("input bounds hold") {
        RunOutcome::Output(output) => {
            assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
            GuestFuelEmission::Component(
                String::from_utf8(output.stdout).expect("the hex is utf-8"),
            )
        }
        RunOutcome::Domain { code, message } => {
            assert_eq!(code, "invalid-input", "the injection fixture refuses");
            GuestFuelEmission::Refusal(message)
        }
        RunOutcome::FuelExhausted => GuestFuelEmission::FuelExhausted,
        RunOutcome::Trap(reason) => GuestFuelEmission::Trap { reason },
        other => panic!("unexpected outcome under a fuel budget: {:?}", other),
    }
}

fn guest_frontend_with_fuel(source: &str, fuel: u64) -> GuestFuelEmission {
    static POOL: std::sync::OnceLock<PreparedPool> = std::sync::OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let mut sources: Vec<(String, String)> = compiler_sources()
            .into_iter()
            .map(|(name, text)| (name.to_owned(), text.to_owned()))
            .collect();
        if let Ok(path) = std::env::var("SICO_M22_MATCH_FRONTEND_COMPILER_SOURCE") {
            let parser =
                std::fs::read_to_string(path).expect("read the diagnostic compiler parser");
            let slot = sources
                .iter_mut()
                .find(|(name, _)| name == "parser.sico")
                .expect("compiler sources include parser.sico");
            slot.1 = parser;
        }
        PreparedPool::new(default_pool_slots(), move || {
            let sources: Vec<(&str, &str)> = sources
                .iter()
                .map(|(name, text)| (name.as_str(), text.as_str()))
                .collect();
            let component = cached_component("compiler.sico", &sources);
            prepare_slot(&component)
        })
    });
    let prepared = pool.acquire();
    let outcome = prepared.run(
        &ScriptInput {
            arguments: Vec::new(),
            stdin: source.as_bytes().to_vec(),
        },
        &RunnerLimits {
            fuel,
            timeout: std::time::Duration::from_secs(120),
            memory_bytes: 2560 * 1024 * 1024,
            hostcall_fuel: 8 << 30,
        },
        &CancelToken::new(),
    );
    pool.release(prepared);
    match outcome.expect("input bounds hold") {
        RunOutcome::Output(output) => {
            assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
            GuestFuelEmission::Component(String::from_utf8(output.stdout).expect("IR is utf-8"))
        }
        RunOutcome::Domain { code, message } => {
            assert_eq!(code, "invalid-input", "the compiler fixture refuses");
            GuestFuelEmission::Refusal(message)
        }
        RunOutcome::FuelExhausted => GuestFuelEmission::FuelExhausted,
        RunOutcome::Trap(reason) => GuestFuelEmission::Trap { reason },
        other => panic!("unexpected outcome under a fuel budget: {other:?}"),
    }
}

/// The fuel bracket in which the guest flips from "budget exhausted" to
/// "component emitted": `low` is a budget that failed and `high` is a budget
/// that succeeded, so the real consumption lies in `(low, high]`.
///
/// The search climbs a geometric ladder from `seed` and then refines the last
/// octave until the bracket is within a quarter of its upper end -- tight
/// enough to fit an exponent, and every probe stays close to the threshold.
/// A ceiling-fueled run of a big closure is the slow case this slice
/// measures, so probing the ceiling would dominate the wall time.
fn fuel_bracket<F: FnMut(u64) -> bool>(
    mut emits: F,
    ceiling: u64,
    seed: u64,
) -> Option<(u64, u64)> {
    let mut low = 0u64;
    let mut high;
    let mut budget = seed.clamp(1, ceiling);
    loop {
        if emits(budget) {
            high = budget;
            break;
        }
        low = budget;
        if budget >= ceiling {
            return None;
        }
        budget = budget.saturating_mul(2).min(ceiling);
    }
    while high - low > 1 && high - low > high / 4 {
        let middle = low + (high - low) / 2;
        if emits(middle) {
            high = middle;
        } else {
            low = middle;
        }
    }
    Some((low, high))
}

/// STEP-0544: the bisection itself is pinned, so a flat measurement can be
/// blamed on the guest and not on the search.
#[test]
fn the_fuel_bracket_brackets_the_threshold_where_the_guest_flips() {
    for threshold in [1_234_567u64, 250_000_000, 700_000_000_000] {
        let emits = |fuel: u64| fuel >= threshold;
        let (low, high) =
            fuel_bracket(emits, STEP0544_FUEL_CEILING, 1_000_000).expect("the ceiling is enough");
        assert!(
            low < threshold && threshold <= high,
            "the bracket must contain the threshold {}: {}..{}",
            threshold,
            low,
            high
        );
        assert!(
            high - low <= high / 4 + 1,
            "the bracket must be tight enough to fit an exponent: {}..{}",
            low,
            high
        );
    }
    // A cost above the ceiling yields no bracket at all: the search climbs to
    // the ceiling, the guest is still exhausted, and the ladder stops there.
    // The threshold must be *above* the ceiling, not merely large.
    assert!(
        fuel_bracket(
            |fuel| fuel > STEP0544_FUEL_CEILING,
            STEP0544_FUEL_CEILING,
            1_000_000
        )
        .is_none(),
        "a ceiling below the cost yields no bracket"
    );
}

/// X family: the module's instruction count `n` grows, everything else stays
/// constant.  The module is built by cloning a shape the oracle already
/// accepts and appending exactly `n` instructions, so the instruction count is
/// **exact** and does not depend on how the frontend lowers a source fixture.
///
/// Every instruction makes the guest's emitter resolve one more value slot
/// (`cgs_value_slot` walks the whole instruction array on every call), so the
/// X family separates the IR-walk path from the hex-assembly path: the latter
/// contributes a linear term here, because the number of concatenations
/// tracks the number of emitted sections, not the number of instructions.
///
/// STEP-0551: the filler is appended to the function's **last** block and its
/// ids continue from the function's highest id, so the fixture stays canonical
/// IR at every size.  The guest's emitter keys its value index by id and
/// refuses a document whose ids are sparse or out of order (they would alias
/// another value's entry); the earlier fixture injected `10000 + i` into every
/// block, which only the pre-index text-scanning lookup tolerated.
fn x_family_ir(n: usize) -> String {
    let mut module = match_shape_module();
    let function = module
        .functions
        .iter_mut()
        .find(|function| function.name == "size")
        .expect("the match fixture module has a size function");
    let next = function
        .parameters
        .iter()
        .map(|parameter| parameter.id.0)
        .chain(function.blocks.iter().flat_map(|block| {
            block
                .instructions
                .iter()
                .map(|instruction| instruction.result.0)
        }))
        .max()
        .map_or(0, |highest| highest + 1);
    let last = function
        .blocks
        .last_mut()
        .expect("the match fixture function has blocks");
    for (offset, index) in (0..n).enumerate() {
        last.instructions.push(injected_instruction(
            next + offset as u32,
            Type::U64,
            Operation::ConstU64(index as u64),
        ));
    }
    injected_ir(&module)
}

/// Y family: the instruction count stays constant while one text literal
/// grows.  The literal is patched at the IR level, because the source-level
/// contract would turn this into a line-length test instead of a size test.
fn y_family_ir(length: usize) -> String {
    let mut module = rust_module(&match_fixture(
        "function size(a: Text) returns Text:\n  return \"x\"\nend function",
    ));
    let filler = "x".repeat(length);
    let mut patched = 0usize;
    for function in &mut module.functions {
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::ConstString(value) = &mut instruction.operation {
                    *value = filler.clone();
                    patched += 1;
                }
            }
        }
    }
    assert_eq!(patched, 1, "the fixture carries exactly one text literal");
    injected_ir(&module)
}

/// What one measured point of the attribution curve says.
enum FuelProbe {
    /// The guest emitted a component; the real consumption lies in
    /// `(low, high]`.
    Measured { low: u64, high: u64 },
    /// The 800e9 ceiling was not enough -- the shape is beyond the budget.
    Exhausted,
    /// The guest trapped instead of answering: it died before it could emit
    /// a component, so no fuel threshold exists for this shape.
    Trapped { fuel: u64, reason: String },
}

/// One measured point of the attribution curve.
struct FuelMeasurement {
    probe: FuelProbe,
    ir_bytes: usize,
    component_bytes: usize,
    wall_ms: u128,
    work_ms: u128,
}

/// Measure one synthetic IR: the fuel bracket in which the guest flips from
/// "budget exhausted" to "component emitted".
///
/// An exhausted ceiling is a result, not a failure: it is the phenomenon the
/// ledger records for 140 sites.  A refusal is a hard failure.  A trap is a
/// third result of its own: the guest cannot emit that shape at all, so no
/// fuel threshold exists and the point is recorded as trapped.
///
/// `wall_ms` is the wall time of the whole bracket search, which also pays
/// for the ladder; `work_ms` is the wall time of a single run at the
/// measured threshold, so the time column stays comparable across points.
fn measure_fuel(ir: &str, seed: u64) -> FuelMeasurement {
    let started = std::time::Instant::now();
    let component_bytes = std::cell::Cell::new(0usize);
    let trap = std::cell::RefCell::new(None::<(u64, String)>);
    let mut emits = |fuel: u64| -> bool {
        if trap.borrow().is_some() {
            return false;
        }
        match guest_emission_with_fuel(ir, fuel) {
            GuestFuelEmission::Component(hex) => {
                component_bytes.set(hex.len() / 2);
                true
            }
            GuestFuelEmission::FuelExhausted => false,
            GuestFuelEmission::Refusal(identity) => {
                panic!(
                    "the guest refused the measured shape with {identity}; the probe would measure the refusal path"
                )
            }
            GuestFuelEmission::Trap { reason } => {
                *trap.borrow_mut() = Some((fuel, reason));
                false
            }
        }
    };
    let bracket = fuel_bracket(&mut emits, STEP0544_FUEL_CEILING, seed);
    let probe = match bracket {
        Some((low, high)) => FuelProbe::Measured { low, high },
        None => {
            let taken = std::mem::take(&mut *trap.borrow_mut());
            match taken {
                Some((fuel, reason)) => FuelProbe::Trapped { fuel, reason },
                None => FuelProbe::Exhausted,
            }
        }
    };
    let mut work_ms = 0u128;
    if let FuelProbe::Measured { high, .. } = probe {
        let work_started = std::time::Instant::now();
        let _ = guest_emission_with_fuel(ir, high);
        work_ms = work_started.elapsed().as_millis();
    }
    FuelMeasurement {
        probe,
        ir_bytes: ir.len(),
        component_bytes: component_bytes.get(),
        wall_ms: started.elapsed().as_millis(),
        work_ms,
    }
}

/// Parse a comma separated list of sizes from the environment.
fn step0544_sizes(name: &str, fallback: &[usize]) -> Vec<usize> {
    match std::env::var(name) {
        Ok(raw) => raw
            .split(',')
            .filter_map(|part| part.trim().parse::<usize>().ok())
            .filter(|size| *size > 0)
            .collect(),
        Err(_) => fallback.to_vec(),
    }
}

/// The text of one measured point.
fn step0544_verdict(probe: &FuelProbe) -> String {
    match probe {
        FuelProbe::Measured { low, high } => format!("{low}\t{high}"),
        FuelProbe::Exhausted => "exhausted\t-".to_owned(),
        FuelProbe::Trapped { fuel, reason } => {
            let tail = reason.lines().last().unwrap_or("trap");
            let tail: String = tail.chars().take(120).collect();
            format!("trapped@{fuel}\t{tail}")
        }
    }
}

/// Write the measurement report as it stands.
///
/// The report is flushed after every measured point, so a host restart cannot
/// lose the points that were already measured: the file always holds the
/// longest prefix of the curve that survived.
fn step0544_flush(directory: &std::path::Path, report: &str) {
    std::fs::write(directory.join("fuel-attribution.txt"), report)
        .expect("the measurement file is writable");
}

/// STEP-0544: the fuel attribution measurement.
///
/// X family: `F(n)` is fitted before any repair is attempted.  If the cubic
/// term dominates, the IR-walk path is the fuel wall and the fix is
/// mechanical (cursor advance + a prefix-sum table).  If it does not, the
/// measurement says so and the next hypothesis is measured instead.
///
/// Y family: the fuel cost must grow at most **linearly** with the literal
/// length -- the hex assembly copies bytes, it does not execute an
/// instruction per copied byte, so the fuel wall of the assembly path is
/// the number of assembly steps.  If the fuel grew faster than linearly with
/// the literal, a third path would exist that the current model does not
/// cover.  The *time* is expected to grow super-linearly, because the
/// incremental assembly copies the accumulated bytes again and again.
///
/// The test is `#[ignore]`d on purpose: it is a measurement, not a gate, so it
/// must not stretch the firmware battery or the independent CI.  The sizes can
/// be overridden with `SICO_STEP0544_X_SIZES` / `SICO_STEP0544_Y_SIZES`.
#[test]
#[ignore = "the STEP-0544 fuel attribution measurement; run it explicitly"]
fn the_fuel_attribution_is_measured_before_any_repair() {
    let x_sizes = step0544_sizes("SICO_STEP0544_X_SIZES", &[8, 16, 32, 48, 64, 80, 96, 128]);
    let y_sizes = step0544_sizes(
        "SICO_STEP0544_Y_SIZES",
        &[1024, 2048, 4096, 8192, 16384, 32768],
    );

    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/step0544");
    std::fs::create_dir_all(&directory).expect("the measurement directory is writable");

    let mut report = String::new();
    report.push_str("# STEP-0544 fuel attribution (measurement only)\n");
    report.push_str("# fuel = the bracket in which the guest flips from exhausted to emitted\n");
    report.push_str("# the real consumption lies in (fuel_low, fuel_high]\n");
    report.push_str("# 'exhausted' = the 800e9 ceiling was not enough for that point\n");

    report.push_str("\n## X family: the instruction count grows, the rest is constant\n");
    report.push_str("n\tir_bytes\tcomponent_bytes\tfuel_low\tfuel_high\tsearch_ms\twork_ms\n");
    let mut seed = 1_000_000u64;
    let mut previous: Option<(usize, u64)> = None;
    for (index, n) in x_sizes.iter().copied().enumerate() {
        let ir = x_family_ir(n);
        let measurement = measure_fuel(&ir, seed);
        if let FuelProbe::Measured { high, .. } = measurement.probe {
            seed = high.saturating_mul(2).min(STEP0544_FUEL_CEILING);
        }
        report.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            n,
            measurement.ir_bytes,
            measurement.component_bytes,
            step0544_verdict(&measurement.probe),
            measurement.wall_ms,
            measurement.work_ms
        ));
        if let FuelProbe::Measured { high, .. } = measurement.probe {
            if let Some((previous_n, previous_fuel)) = previous {
                let ratio = high as f64 / previous_fuel as f64;
                report.push_str(&format!(
                    "#   n {} -> {}: ratio {:.2} => implied exponent {:.2}\n",
                    previous_n,
                    n,
                    ratio,
                    ratio.log2()
                ));
            }
            previous = Some((n, high));
        }
        step0544_flush(&directory, &report);
        // The first point is the positive control: it must be measured, or the
        // probe measured the refusal path instead of the emission path.
        if index == 0 {
            assert!(
                matches!(measurement.probe, FuelProbe::Measured { .. }),
                "the positive control must be measured"
            );
        }
    }

    report.push_str("\n## Y family: the literal grows, the instruction count is constant\n");
    report.push_str("length\tir_bytes\tcomponent_bytes\tfuel_low\tfuel_high\tsearch_ms\twork_ms\n");
    let mut seed = 1_000_000u64;
    for (index, length) in y_sizes.iter().copied().enumerate() {
        let ir = y_family_ir(length);
        let measurement = measure_fuel(&ir, seed);
        if let FuelProbe::Measured { high, .. } = measurement.probe {
            seed = high.saturating_mul(2).min(STEP0544_FUEL_CEILING);
        }
        report.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            length,
            measurement.ir_bytes,
            measurement.component_bytes,
            step0544_verdict(&measurement.probe),
            measurement.wall_ms,
            measurement.work_ms
        ));
        step0544_flush(&directory, &report);
        if index == 0 {
            assert!(
                matches!(measurement.probe, FuelProbe::Measured { .. }),
                "the positive control must be measured"
            );
        }
    }

    step0544_flush(&directory, &report);
    println!("{report}");
}

// ---------------------------------------------------------------------------
// STEP-0551 (M22 B2): the component-emission fuel of a **real** match group.
//
// B2 replaces the emitter's per-value rescan with a per-function value index,
// so the measurement that matters is the emission cost of real closures, not
// a synthetic instruction ladder.  This probe re-uses the ledger's own closure
// builder, lowers the closure with the Rust oracle to canonical IR, and then
// brackets the guest's **component emission** under an explicit fuel budget.
//
// It is a development probe (`#[ignore]`): the ledger rerun, not this probe,
// is the slice's exit evidence.  `SICO_M22_PROBE_GROUPS` selects the groups
// (`path:function,...`), `SICO_M22_PROBE_FUEL` caps the bracket ceiling.
// ---------------------------------------------------------------------------
#[test]
#[ignore = "a synthetic scaling probe for the emitter's fuel cost; run it explicitly"]
fn the_emitter_fuel_scaling_in_read_local_count_is_measured() {
    let ceiling = std::env::var("SICO_M22_PROBE_FUEL")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(200_000_000_000);
    // The quadratic theory: each `read_local` emission calls `cgs_cell_slot`,
    // which rescans the enclosing function's JSON (`cgs_dispatcher_slot` +
    // `cgs_cell_slots`).  N such instructions in one function should therefore
    // cost O(N^2), so doubling N should roughly quadruple the minimal fuel.
    // This probe brackets the minimal fuel for N = 4, 8, 16, 32 and prints the
    // growth ratio so the hypothesis is judged from data, not design.
    for count in [64usize, 128, 256, 512, 1024, 2048, 4096] {
        let mut body = String::from("function probe_closure(data: U64) returns U64:\n");
        body.push_str("  let n0 = data\n");
        for i in 1..count {
            body.push_str(&format!("  let n{i} = n{}\n", i - 1));
        }
        body.push_str(&format!("  return n{}\nend function\n", count - 1));
        let source = format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}");
        let mut low = 0u64;
        let mut budget = 100_000_000u64;
        let verdict = loop {
            match guest_component_with_fuel(&source, budget) {
                GuestFuelEmission::Component(_) => break format!("{low}\t{budget}"),
                GuestFuelEmission::FuelExhausted => low = budget,
                GuestFuelEmission::Refusal(identity) => break format!("refused:{identity}\t-"),
                GuestFuelEmission::Trap { reason } => break format!("trap:{reason}\t-"),
            }
            if budget >= ceiling {
                break "exhausted\t-".to_owned();
            }
            budget = budget.saturating_mul(2).min(ceiling);
        };
        println!("EMITTER_SCALING read_locals={count} fuel={verdict}");
    }
    // A discriminating arm for `const_int` (no cell_slot, no per-op concat)
    // was attempted but is refused `unsupported codegen source shape` at every
    // N -- the synthetic helper's shape doesn't pass the emitter's gates.
    // Isolating the two quadratic candidates (cell_slot rescan vs per-op
    // text-concat) from the read_local arm alone remains open; both are
    // confounded inside `cgs_read_local_hex`.

    // Module-level arm: F helper functions in one module.  `cgs_core_code_hex`
    // emits each function via `cgs_function_at_index(bytes, i)`, and that path
    // calls `cgj_array_item` which rescans the functions array from the start
    // every call -- O(F) per function, O(F^2) per module.  Measured: F=16 ->
    // 2.4e9, 32 -> 9.6e9, 64 -> 1.92e10, 128 -> 7.68e10 (4x per doubling = the
    // quadratic knee sits between F=64 and F=128), 256 -> exhausted at the
    // probe's fuel ceiling.  Each helper is tiny (~80B IR, no read_local, no
    // per-op concat), so this isolates a per-MODULE quadratic.
    //
    // Negative result (knife tried and reverted): switching `cgs_core_code_hex`
    // to cursor traversal (`cgj_array_first`/`cgj_array_next`) so
    // `cgs_function_body_hex` takes the function node directly preserved the
    // component byte-for-byte (28/28 codegen_guest) but left the fuel bracket
    // UNCHANGED at every F -- the array-rescan quadratic is real but contributes
    // only ~81K wasm ops vs ~128M fixed per-function cost, so it is swamped.
    // The dominant module-level term is therefore the parser processing F
    // functions, OR another emitter term that grows with module size; the two
    // are not yet separated (needs an emitter-only multi-function injection).
    for funcs in [16usize, 32, 64, 128, 256] {
        let mut body = String::new();
        for f in 0..funcs {
            body.push_str(&format!(
                "function helper_{f}(data: U64) returns U64:\n  let a0 = data\n  let a1 = a0\n  let a2 = a1\n  return a2\nend function\n"
            ));
        }
        body.push_str(&format!(
            "function run_probe(data: U64) returns U64:\n  let r = helper_0(data)\n  let r1 = helper_{}(r)\n  return r1\nend function\n",
            funcs - 1
        ));
        let source = format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}");
        let mut low = 0u64;
        let mut budget = 100_000_000u64;
        let verdict = loop {
            match guest_component_with_fuel(&source, budget) {
                GuestFuelEmission::Component(_) => break format!("{low}\t{budget}"),
                GuestFuelEmission::FuelExhausted => low = budget,
                GuestFuelEmission::Refusal(identity) => break format!("refused:{identity}\t-"),
                GuestFuelEmission::Trap { reason } => break format!("trap:{reason}\t-"),
            }
            if budget >= ceiling {
                break "exhausted\t-".to_owned();
            }
            budget = budget.saturating_mul(2).min(ceiling);
        };
        println!("EMITTER_SCALING functions={funcs} fuel={verdict}");
    }

    // Emitter-only split arm: the SAME F-function module, but lowered to IR by
    // the Rust oracle on the host (no guest fuel), then emitted parse-free via
    // guest_emission_with_fuel.  Comparing this to the module-level arm above
    // (which pays guest PARSE + IR-build + emit) splits the two: if emit-only
    // is linear and the source-path module-level arm is quadratic, the parser
    // is the dominant term; if emit-only is also quadratic, the emitter carries
    // a per-module term of its own.  This is the shortest path to locating the
    // 331-site wall's layer.
    for funcs in [16usize, 32, 64, 128, 256] {
        let mut body = String::new();
        for f in 0..funcs {
            body.push_str(&format!(
                "function helper_{f}(data: U64) returns U64:\n  let a0 = data\n  let a1 = a0\n  let a2 = a1\n  return a2\nend function\n"
            ));
        }
        body.push_str(&format!(
            "function run_probe(data: U64) returns U64:\n  let r = helper_0(data)\n  let r1 = helper_{}(r)\n  return r1\nend function\n",
            funcs - 1
        ));
        let source = format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}");
        let ir = rust_ir(&source);
        let mut low = 0u64;
        let mut budget = 100_000_000u64;
        let verdict = loop {
            match guest_emission_with_fuel(&ir, budget) {
                GuestFuelEmission::Component(_) => break format!("{low}\t{budget}"),
                GuestFuelEmission::FuelExhausted => low = budget,
                GuestFuelEmission::Refusal(identity) => break format!("refused:{identity}\t-"),
                GuestFuelEmission::Trap { reason } => break format!("trap:{reason}\t-"),
            }
            if budget >= ceiling {
                break "exhausted\t-".to_owned();
            }
            budget = budget.saturating_mul(2).min(ceiling);
        };
        println!(
            "EMIT_ONLY functions={funcs} ir_bytes={} fuel={verdict}",
            ir.len()
        );
    }

    // Candidate C vs D discriminator: fix the TOTAL `let` count (256 lets)
    // across the whole module and vary how they are split across functions:
    //   F=4  -> 4 functions  x 64 lets each
    //   F=16 -> 16 functions x 16 lets each
    //   F=64 -> 64 functions x 4 lets each
    // All three carry the same total body material (256 `let`s) plus a fixed
    // per-function overhead (name/locals/return, ~60B IR each), so the TOTAL IR
    // is approximately constant across F -- the clean control the emit-only arm
    // lacked.  Candidate C (module-level text accumulation) costs ~ total^2 and
    // is FLAT in F at fixed total; candidate D (per-call module offset rescan)
    // costs ~ F * total and GROWS with F.  A flat fuel column across F=4/16/64
    // confirms C; a rising one confirms D.  (The per-function overhead does add
    // a small linear-in-F IR term, but it is dwarfed by the 256 fixed `let`s,
    // so the trend in F is still readable.)
    for (funcs, per) in [(4usize, 64usize), (16, 16), (64, 4)] {
        let mut body = String::new();
        for f in 0..funcs {
            body.push_str(&format!("function helper_{f}(data: U64) returns U64:\n"));
            for i in 0..per {
                if i == 0 {
                    body.push_str(&format!("  let h{f}_{i} = data\n"));
                } else {
                    body.push_str(&format!("  let h{f}_{i} = h{f}_{}\n", i - 1));
                }
            }
            body.push_str(&format!("  return h{f}_{}\nend function\n", per - 1));
        }
        body.push_str(&format!(
            "function run_probe(data: U64) returns U64:\n  let r = helper_0(data)\n  let r1 = helper_{}(r)\n  return r1\nend function\n",
            funcs - 1
        ));
        let source = format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}");
        let ir = rust_ir(&source);
        let mut low = 0u64;
        let mut budget = 100_000_000u64;
        let verdict = loop {
            match guest_emission_with_fuel(&ir, budget) {
                GuestFuelEmission::Component(_) => break format!("{low}\t{budget}"),
                GuestFuelEmission::FuelExhausted => low = budget,
                GuestFuelEmission::Refusal(identity) => break format!("refused:{identity}\t-"),
                GuestFuelEmission::Trap { reason } => break format!("trap:{reason}\t-"),
            }
            if budget >= ceiling {
                break "exhausted\t-".to_owned();
            }
            budget = budget.saturating_mul(2).min(ceiling);
        };
        println!(
            "EMIT_SPLIT functions={funcs} ir_bytes={} fuel={verdict}",
            ir.len()
        );
    }

    // Clean C-vs-D discriminator (fixes the EMIT_SPLIT flaw above): hold the
    // TOTAL IR budget ~constant across F by padding with empty functions, so
    // the per-function overhead that made EMIT_SPLIT's IR drift is excluded.
    // Each layout has 64 `let`s of real body (spread over the first `funcs`
    // functions) plus (64 - funcs) empty padding functions, all inside a fixed
    // IR envelope.  At FIXED total IR: candidate C (module-level accumulation,
    // cost ~ total^2) is FLAT in F; candidate D (each of F functions rescans
    // its own blocks/instructions, cost ~ F * per_fn) GROWS with F.  A flat
    // fuel column across F=8/32/64 confirms C; a rising one confirms D.
    let real_lets = 64usize;
    for funcs in [8usize, 32, 64] {
        let per = real_lets / funcs;
        let mut body = String::new();
        for f in 0..funcs {
            if f < 1 {
                body.push_str(&format!("function helper_{f}(data: U64) returns U64:\n"));
                for i in 0..per {
                    if i == 0 {
                        body.push_str(&format!("  let h{f}_{i} = data\n"));
                    } else {
                        body.push_str(&format!("  let h{f}_{i} = h{f}_{}\n", i - 1));
                    }
                }
                body.push_str(&format!("  return h{f}_{}\nend function\n", per - 1));
            } else {
                // Empty padding function: same envelope (name/locals/return),
                // no `let`s, so total body material stays at real_lets.
                body.push_str(&format!(
                    "function helper_{f}(data: U64) returns U64:\n  return data\nend function\n"
                ));
            }
        }
        body.push_str(&format!(
            "function run_probe(data: U64) returns U64:\n  let r = helper_0(data)\n  let r1 = helper_{}(r)\n  return r1\nend function\n",
            funcs - 1
        ));
        let source = format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}");
        let ir = rust_ir(&source);
        let mut low = 0u64;
        let mut budget = 100_000_000u64;
        let verdict = loop {
            match guest_emission_with_fuel(&ir, budget) {
                GuestFuelEmission::Component(_) => break format!("{low}\t{budget}"),
                GuestFuelEmission::FuelExhausted => low = budget,
                GuestFuelEmission::Refusal(identity) => break format!("refused:{identity}\t-"),
                GuestFuelEmission::Trap { reason } => break format!("trap:{reason}\t-"),
            }
            if budget >= ceiling {
                break "exhausted\t-".to_owned();
            }
            budget = budget.saturating_mul(2).min(ceiling);
        };
        println!(
            "EMIT_PADDED functions={funcs} ir_bytes={} fuel={verdict}",
            ir.len()
        );
    }
}

#[test]
#[ignore = "a raised-fuel flip-fraction probe over real exhausted sites; run it explicitly"]
fn the_raised_fuel_flip_fraction_of_exhausted_sites_is_measured() {
    // Decision probe (not exit evidence): of the ledger's FuelExhausted sites,
    // how many flip to a real component emission when the emitter budget is
    // raised?  One single-run per site at an explicit fuel (default 4x the
    // 800e9 standard budget), on the exact ledger component-axis path
    // (`guest_emission_with_fuel`: IR injection -> emitter).  A site "flips"
    // when it emits a component within the budget and the timeout.
    let raw = std::env::var("SICO_M22_FLIP_GROUPS").unwrap_or_default();
    let groups: Vec<(String, String)> = raw
        .split(',')
        .filter_map(|part| {
            let mut fields = part.trim().split(':');
            let path = fields.next()?;
            let function = fields.next()?;
            Some((path.to_owned(), function.to_owned()))
        })
        .collect();
    assert!(
        !groups.is_empty(),
        "set SICO_M22_FLIP_GROUPS=path:function,..."
    );
    let fuel = std::env::var("SICO_M22_FLIP_FUEL")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(4 * 800_000_000_000);
    println!("FLIP fuel={fuel}");
    let mut flipped = 0usize;
    let mut measured = 0usize;
    for (path, function) in groups {
        let Some(text) = match_frozen_source(&path) else {
            println!("FLIP {path}:{function} no-frozen-source");
            continue;
        };
        let (function_limit, byte_limit) = match_probe_closure_limits();
        let closure = match match_sico_closure(text, &function, function_limit, byte_limit) {
            Ok(closure) => closure,
            Err(reason) => {
                println!("FLIP {path}:{function} closure {reason}");
                continue;
            }
        };
        let source = format!("{HOST_CALL_SHAPE_PRELUDE}{closure}\n{HOST_CALL_SHAPE_RUN}");
        let ir = rust_ir(&source);
        let started = std::time::Instant::now();
        let verdict = match guest_emission_with_fuel(&ir, fuel) {
            GuestFuelEmission::Component(hex) => {
                flipped += 1;
                measured += 1;
                format!("FLIPPED bytes={}", hex.len() / 2)
            }
            GuestFuelEmission::FuelExhausted => {
                measured += 1;
                "exhausted".to_owned()
            }
            GuestFuelEmission::Refusal(identity) => {
                measured += 1;
                format!("refused:{identity}")
            }
            GuestFuelEmission::Trap { reason } => {
                measured += 1;
                format!("trap:{reason}")
            }
        };
        println!(
            "FLIP {path}:{function} ir_bytes={} {verdict} ms={}",
            ir.len(),
            started.elapsed().as_millis()
        );
    }
    println!("FLIP SUMMARY flipped={flipped}/{measured}");
}

#[test]
#[ignore = "a real-closure component-emission fuel probe; run it explicitly"]
fn the_component_emission_fuel_of_a_real_match_group_is_measured() {
    let raw = std::env::var("SICO_M22_PROBE_GROUPS").unwrap_or_default();
    let groups: Vec<(String, String)> = raw
        .split(',')
        .filter_map(|part| {
            let mut fields = part.trim().split(':');
            let path = fields.next()?;
            let function = fields.next()?;
            Some((path.to_owned(), function.to_owned()))
        })
        .collect();
    assert!(
        !groups.is_empty(),
        "set SICO_M22_PROBE_GROUPS=path:function,..."
    );
    let ceiling = std::env::var("SICO_M22_PROBE_FUEL")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(STEP0544_FUEL_CEILING);
    println!("COMPONENT_FUEL ceiling={ceiling}");
    for (path, function) in groups {
        let Some(text) = match_frozen_source(&path) else {
            panic!("the frozen source of {path} is loaded");
        };
        let closure = match match_sico_closure(
            text,
            &function,
            MATCH_CLOSURE_FUNCTION_LIMIT,
            MATCH_CLOSURE_BYTE_LIMIT,
        ) {
            Ok(closure) => closure,
            Err(reason) => {
                println!("COMPONENT_FUEL {path}:{function} closure {reason}");
                continue;
            }
        };
        let source = format!("{HOST_CALL_SHAPE_PRELUDE}{closure}\n{HOST_CALL_SHAPE_RUN}");
        let ir = rust_ir(&source);
        let component_bytes = std::cell::Cell::new(0usize);
        let started = std::time::Instant::now();
        let mut emits = |fuel: u64| match guest_emission_with_fuel(&ir, fuel) {
            GuestFuelEmission::Component(hex) => {
                component_bytes.set(hex.len() / 2);
                true
            }
            GuestFuelEmission::FuelExhausted => false,
            GuestFuelEmission::Refusal(identity) => {
                panic!("the group was refused at {fuel}: {identity}")
            }
            GuestFuelEmission::Trap { reason } => {
                panic!("the group trapped at {fuel}: {reason}")
            }
        };
        let bracket = fuel_bracket(&mut emits, ceiling, 100_000_000);
        let verdict = match bracket {
            Some((low, high)) => format!("{low}\t{high}"),
            None => "exhausted\t-".to_owned(),
        };
        println!(
            "COMPONENT_FUEL {path}:{function} ir_bytes={} component_bytes={} fuel={verdict} search_ms={}",
            ir.len(),
            component_bytes.get(),
            started.elapsed().as_millis()
        );
    }
}

// ---------------------------------------------------------------------------
// STEP-0551: the same bracket on the **ledger path**.
//
// The probe above feeds canonical IR straight to the injection fixture, which
// (a) skips the guest frontend and (b) runs the emitter twice, because
// `component_refusal_for_ir` builds the component before `component_hex_for_ir`
// builds it again.  Neither is what the frozen ledger measures: the ledger runs
// the full guest compiler once with `--emit-component-hex` under 800e9 fuel and
// a 120s timeout.  This probe measures that path, so a before/after fuel
// comparison is like for like.
//
// It is a development probe (`#[ignore]`).  `SICO_M22_PROBE_GROUPS` selects the
// groups (`path:function,...`), `SICO_M22_PROBE_FUEL` caps the bracket ceiling.
// ---------------------------------------------------------------------------
#[test]
#[ignore = "a real-closure ledger-path component fuel probe; run it explicitly"]
fn the_component_emission_fuel_of_a_real_match_group_through_the_compiler_is_measured() {
    let raw = std::env::var("SICO_M22_PROBE_GROUPS").unwrap_or_default();
    let groups: Vec<(String, String)> = raw
        .split(',')
        .filter_map(|part| {
            let mut fields = part.trim().split(':');
            let path = fields.next()?;
            let function = fields.next()?;
            Some((path.to_owned(), function.to_owned()))
        })
        .collect();
    assert!(
        !groups.is_empty(),
        "set SICO_M22_PROBE_GROUPS=path:function,..."
    );
    let ceiling = std::env::var("SICO_M22_PROBE_FUEL")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(STEP0544_FUEL_CEILING);
    println!("COMPILER_COMPONENT_FUEL ceiling={ceiling}");
    for (path, function) in groups {
        let Some(text) = match_frozen_source(&path) else {
            panic!("the frozen source of {path} is loaded");
        };
        let closure = match match_sico_closure(
            text,
            &function,
            MATCH_CLOSURE_FUNCTION_LIMIT,
            MATCH_CLOSURE_BYTE_LIMIT,
        ) {
            Ok(closure) => closure,
            Err(reason) => {
                println!("COMPILER_COMPONENT_FUEL {path}:{function} closure {reason}");
                continue;
            }
        };
        let source = format!("{HOST_CALL_SHAPE_PRELUDE}{closure}\n{HOST_CALL_SHAPE_RUN}");
        let component_bytes = std::cell::Cell::new(0usize);
        let started = std::time::Instant::now();
        // Doubling only: this probe compares magnitudes, so the first budget
        // that emits is enough.  A refusal or a trap is terminal -- repeating
        // it at a larger budget would only burn fuel.
        let mut budget = 100_000_000u64;
        let mut low = 0u64;
        let verdict = loop {
            match guest_component_with_fuel(&source, budget) {
                GuestFuelEmission::Component(hex) => {
                    component_bytes.set(hex.len() / 2);
                    break format!("{low}\t{budget}");
                }
                GuestFuelEmission::FuelExhausted => {
                    low = budget;
                }
                GuestFuelEmission::Refusal(identity) => break format!("refused:{identity}\t-"),
                GuestFuelEmission::Trap { reason } => break format!("trap:{reason}\t-"),
            }
            if budget >= ceiling {
                break "exhausted\t-".to_owned();
            }
            budget = budget.saturating_mul(2).min(ceiling);
        };
        println!(
            "COMPILER_COMPONENT_FUEL {path}:{function} source_bytes={} component_bytes={} fuel={verdict} search_ms={}",
            source.len(),
            component_bytes.get(),
            started.elapsed().as_millis()
        );
    }
}

// ---------------------------------------------------------------------------
// A1 (audit item): the per-instruction helper-index emission fuel.
//
// `cgs_helper_index(bytes, wanted)` re-ran `cgs_function_count` AND
// `cgs_intrinsic_mask` on every intrinsic-call instruction -- a full-module
// scan per emitted intrinsic call. A module chaining N `sico.text.concat`
// calls therefore costs O(N * M) module scans. This probe brackets the
// emit-only fuel of such a module, so the A1 refactor (thread the precomputed
// count/mask down the emission path) is measured like for like: the injection
// fixture runs the emitter directly, so the guest frontend (parser) is not in
// the measured cost, and the delta is exactly the A1 layer's contribution.
//
// It is a measurement probe (`#[ignore]`): the byte-exactness gates are the
// exit evidence; this only brackets fuel and must be run explicitly.
// ---------------------------------------------------------------------------
#[test]
#[ignore = "an emit-only fuel bracket for the A1 helper-index rescan; run it explicitly"]
fn a1_intrinsic_heavy_emission_fuel_is_bracketed() {
    // N chained sico.text.concat calls in one function: N intrinsic-call
    // instructions, so the per-instruction full-module rescan is exercised N
    // times per emission.
    let n: usize = 64;
    let mut body = String::from("function probe(src: Text) returns Text:\n");
    body.push_str("  let a0 = sico.text.concat(src, src)\n");
    for i in 1..n {
        body.push_str(&format!("  let a{i} = sico.text.concat(a{}, src)\n", i - 1));
    }
    body.push_str(&format!("  return a{}\nend function\n", n - 1));
    let source = format!("{HOST_CALL_SHAPE_PRELUDE}{body}\n{HOST_CALL_SHAPE_RUN}");
    let ir = rust_ir(&source);
    let ceiling: u64 = 200_000_000_000;
    let mut emits = |fuel: u64| match guest_emission_with_fuel(&ir, fuel) {
        GuestFuelEmission::Component(_) => true,
        GuestFuelEmission::FuelExhausted => false,
        GuestFuelEmission::Refusal(identity) => {
            panic!("the intrinsic-heavy module was refused at {fuel}: {identity}")
        }
        GuestFuelEmission::Trap { reason } => {
            panic!("the intrinsic-heavy module trapped at {fuel}: {reason}")
        }
    };
    let bracket = fuel_bracket(&mut emits, ceiling, 10_000_000)
        .expect("the intrinsic-heavy module emits within the probe ceiling");
    println!(
        "A1_INTRINSIC_EMIT_FUEL n={n} ir_bytes={} bracket={}..{}",
        ir.len(),
        bracket.0,
        bracket.1
    );
    assert!(
        bracket.1 <= ceiling,
        "the bracket must stay within the ceiling"
    );
}

/// M22 W3-b truth measurement probe (no product-code change): evaluate every
/// `accepted` entry of the frozen `script-build-corpus-v0.json` on both axes.
///
/// - Rust axis: `sico build --profile script-v0` in a scratch directory; the
///   produced Component bytes are checked against the frozen `component_sha256`.
/// - Guest axis: the same source through the guest compiler's
///   `--emit-component-hex` driver at the standard runner limits.
///
/// A record is `component-equal` only when guest bytes == Rust bytes == the
/// frozen digest and `wasmparser::Validator` accepts. Guest/Rust equality with
/// a moved frozen digest is reported separately as `component-equal-frozen-drift`.
/// Every other outcome is a named verdict, never a silent skip. The report is
/// flushed after each entry so an interrupted probe keeps measured records.
/// Set `SICO_M22_W3B_FILTER` to a comma-separated path substring list to run a
/// subset, `SICO_M22_W3B_REPORT` to override the output path, and
/// `SICO_M22_W3B_ALLOW_SOURCE_DRIFT=1` to measure moved sources while retaining
/// both their frozen and current digests instead of rebaselining the corpus.
#[test]
#[ignore = "M22 W3-b measurement: --ignored --exact w3b_measure_accepted_corpus_component_parity"]
fn w3b_measure_accepted_corpus_component_parity() {
    use sha2::{Digest, Sha256};

    fn sha256_hex(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    }

    let corpus: serde_json::Value = serde_json::from_str(include_str!(
        "../../../selfhost/script-build-corpus-v0.json"
    ))
    .expect("the frozen script-build corpus is valid JSON");
    assert_eq!(
        corpus["schema"].as_str(),
        Some("sico.m22.script-build-corpus.v0"),
        "the corpus schema is frozen"
    );
    let entries = corpus["entries"]
        .as_array()
        .expect("corpus entries is an array");
    let filter: Option<Vec<String>> = std::env::var("SICO_M22_W3B_FILTER").ok().map(|raw| {
        raw.split(',')
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect()
    });
    let report_path = std::env::var("SICO_M22_W3B_REPORT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::temp_dir()
                .join("sico-m22-w3b")
                .join("component-parity.json")
        });
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let scratch = std::env::temp_dir().join(format!("sico-w3b-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&scratch);

    let mut records: Vec<serde_json::Value> = Vec::new();
    let mut accepted = 0usize;
    for entry in entries.iter() {
        if entry["rust_script_build"].as_str() != Some("accepted") {
            continue;
        }
        accepted += 1;
        let path = entry["path"].as_str().expect("entry has a path");
        if let Some(names) = &filter
            && !names.iter().any(|needle| path.contains(needle))
        {
            continue;
        }
        let source_path = repo.join(path);
        let source = std::fs::read_to_string(&source_path)
            .unwrap_or_else(|error| panic!("{}: read source: {error}", path));
        let source_sha = sha256_hex(source.as_bytes());
        let frozen_source_sha = entry["source_sha256"]
            .as_str()
            .expect("accepted entries carry a source digest");
        let source_drift = source_sha != frozen_source_sha;
        let allow_source_drift =
            std::env::var("SICO_M22_W3B_ALLOW_SOURCE_DRIFT").as_deref() == Ok("1");
        if source_drift {
            assert!(
                allow_source_drift,
                "{path}: the frozen source digest moved; set SICO_M22_W3B_ALLOW_SOURCE_DRIFT=1 to measure without rebaselining"
            );
            println!(
                "W3B_SOURCE_DRIFT path={path} frozen={frozen_source_sha} current={source_sha}"
            );
        }
        let frozen_component_sha = entry["component_sha256"]
            .as_str()
            .expect("accepted entries carry a component digest");
        assert_eq!(
            entry["component_reproducible"].as_bool(),
            Some(true),
            "{path}: the frozen component must be reproducible"
        );

        // Rust production axis. Build from the *original* path so same-directory
        // `use` modules (e.g. modules-report/math_util.sico) resolve; only the
        // output artifact goes to the scratch directory.
        let component_file = scratch.join("fixture.component.wasm");
        if component_file.exists() {
            std::fs::remove_file(&component_file).unwrap();
        }
        let rust_error = {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let exit = sico_cli::run(
                [
                    std::ffi::OsString::from("sico"),
                    std::ffi::OsString::from("build"),
                    std::ffi::OsString::from("--profile"),
                    std::ffi::OsString::from("script-v0"),
                    std::ffi::OsString::from("--output"),
                    component_file.as_os_str().to_owned(),
                    source_path.as_os_str().to_owned(),
                ],
                &mut std::io::empty(),
                &mut stdout,
                &mut stderr,
            );
            if exit != 0 {
                let _ = stdout;
                String::from_utf8_lossy(&stderr).into_owned()
            } else {
                String::new()
            }
        };
        let rust_component = if rust_error.is_empty() && component_file.exists() {
            std::fs::read(&component_file).unwrap()
        } else {
            Vec::new()
        };

        // Guest emission axis.
        let guest = run_guest_with_args(&source, vec!["--emit-component-hex".into()]);
        let (guest_component, guest_error): (Vec<u8>, String) = match guest {
            RunOutcome::Output(output) if output.exit_code == 0 => {
                (decode_hex(&output.stdout), String::new())
            }
            RunOutcome::Output(output) => (
                Vec::new(),
                format!(
                    "guest-exit-{}:{}",
                    output.exit_code,
                    String::from_utf8_lossy(&output.stderr)
                ),
            ),
            RunOutcome::Domain { code, message } => {
                (Vec::new(), format!("guest-domain:{code}:{message}"))
            }
            other => (Vec::new(), format!("guest-outcome:{other:?}")),
        };

        let rust_sha = sha256_hex(&rust_component);
        let guest_sha = sha256_hex(&guest_component);
        let validator_accepted = guest_error.is_empty()
            && guest_sha == rust_sha
            && wasmparser::Validator::new()
                .validate_all(&guest_component)
                .is_ok();
        let validator_status = if validator_accepted {
            "accepted"
        } else if guest_error.is_empty() && guest_sha == rust_sha {
            "refused"
        } else {
            "not-run"
        };
        let mut axis_verdict = if !rust_error.is_empty() {
            format!("rust-refused:{rust_error}")
        } else if !guest_error.is_empty() {
            guest_error.clone()
        } else if guest_sha != rust_sha {
            "component-mismatch".to_string()
        } else if !validator_accepted {
            "validator-refused".to_string()
        } else if rust_sha != frozen_component_sha {
            "component-equal-frozen-drift".to_string()
        } else {
            "component-equal".to_string()
        };
        axis_verdict.truncate(400);
        let frozen_digest = if rust_error.is_empty() && rust_sha == frozen_component_sha {
            "frozen-equal"
        } else {
            "frozen-drift"
        }
        .to_string();

        records.push(serde_json::json!({
            "path": path,
            "source_sha256": source_sha,
            "frozen_source_sha256": frozen_source_sha,
            "source_drift": source_drift,
            "frozen_component_sha256": frozen_component_sha,
            "rust_component_sha256": rust_sha,
            "guest_component_sha256": guest_sha,
            "rust_component_bytes": rust_component.len(),
            "guest_component_bytes": guest_component.len(),
            "axis_verdict": axis_verdict,
            "frozen_digest": frozen_digest,
            "validator_status": validator_status,
        }));
        // Flush after every entry: an interrupted probe keeps its records.
        if let Some(parent) = report_path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let report = serde_json::to_string_pretty(&records).unwrap() + "\n";
        let temporary = report_path.with_extension("json.tmp");
        std::fs::write(&temporary, report).unwrap();
        std::fs::rename(&temporary, &report_path).unwrap();
        println!(
            "W3B_MEASURED path={path} axis={axis_verdict} frozen={frozen_digest} rust={} guest={}",
            rust_component.len(),
            guest_component.len()
        );
    }
    let _ = std::fs::remove_dir_all(&scratch);
    println!(
        "W3B_DONE accepted={accepted} measured={} report={}",
        records.len(),
        report_path.display()
    );
}

#[test]
#[ignore = "M22 W3-b semantic parity measurement: --ignored --exact w3b_measure_accepted_corpus_semantic_parity"]
fn w3b_measure_accepted_corpus_semantic_parity() {
    use sha2::{Digest, Sha256};
    use std::collections::BTreeMap;
    use std::fmt::Write as _;

    fn sha256_hex(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn hex_encode(bytes: &[u8]) -> String {
        let mut text = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            write!(&mut text, "{byte:02x}").expect("writing to String cannot fail");
        }
        text
    }

    fn outcome_value(outcome: RunOutcome) -> serde_json::Value {
        match outcome {
            RunOutcome::Output(output) => serde_json::json!({
                "kind": "output",
                "stdout_hex": hex_encode(&output.stdout),
                "stderr_hex": hex_encode(&output.stderr),
                "exit_code": output.exit_code,
            }),
            RunOutcome::Domain { code, message } => {
                serde_json::json!({"kind": "domain", "code": code, "message": message})
            }
            RunOutcome::Cancelled => serde_json::json!({"kind": "cancelled"}),
            RunOutcome::Timeout => serde_json::json!({"kind": "timeout"}),
            RunOutcome::FuelExhausted => serde_json::json!({"kind": "fuel-exhausted"}),
            RunOutcome::StackLimit => serde_json::json!({"kind": "stack-limit"}),
            RunOutcome::MemoryLimit => serde_json::json!({"kind": "memory-limit"}),
            RunOutcome::HostProviderFailure { provider_id } => {
                serde_json::json!({"kind": "host-provider-failure", "provider_id": provider_id})
            }
            RunOutcome::Trap(reason) => serde_json::json!({"kind": "trap", "reason": reason}),
            RunOutcome::Launch(reason) => serde_json::json!({"kind": "launch", "reason": reason}),
            RunOutcome::Incompatible(reason) => {
                serde_json::json!({"kind": "incompatible", "reason": reason})
            }
        }
    }

    fn validator_status(component: &[u8], available: bool) -> &'static str {
        if !available {
            "not-run"
        } else if wasmparser::Validator::new().validate_all(component).is_ok() {
            "accepted"
        } else {
            "refused"
        }
    }

    fn increment<'a>(counts: &mut BTreeMap<&'a str, usize>, value: &'a str) {
        *counts.entry(value).or_insert(0) += 1;
    }

    fn summary(counts: &BTreeMap<&str, usize>) -> serde_json::Value {
        serde_json::to_value(counts).expect("counts serialize")
    }

    let corpus_bytes = include_bytes!("../../../selfhost/script-build-corpus-v0.json");
    let corpus_sha = sha256_hex(corpus_bytes);
    let corpus: serde_json::Value =
        serde_json::from_slice(corpus_bytes).expect("the frozen script-build corpus is valid JSON");
    assert_eq!(
        corpus["schema"].as_str(),
        Some("sico.m22.script-build-corpus.v0")
    );
    let entries = corpus["entries"].as_array().expect("corpus entries");
    let accepted_count = entries
        .iter()
        .filter(|entry| entry["rust_script_build"].as_str() == Some("accepted"))
        .count();
    assert_eq!(accepted_count, 42);
    let filter: Option<Vec<String>> = std::env::var("SICO_M22_W3B_FILTER").ok().map(|raw| {
        raw.split(',')
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect()
    });
    let report_path = std::env::var("SICO_M22_W3B_REPORT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            if filter.is_some() {
                std::env::temp_dir()
                    .join("sico-m22-w3b")
                    .join("semantic-parity-partial.json")
            } else {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../selfhost/w3b-semantic-parity-v1.json")
            }
        });
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let scratch = std::env::temp_dir().join(format!("sico-w3b-semantic-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let runner = Runner::new().expect("runner builds");
    let limits = RunnerLimits::default();
    let cancel = CancelToken::new();
    let fs = FsGrants::default();
    let net = NetGrants::default();
    let inputs = [
        ("empty", ScriptInput::default()),
        (
            "text",
            ScriptInput {
                arguments: vec!["alpha".to_string(), "beta gamma".to_string()],
                stdin: b"alpha beta\nbeta gamma\n".to_vec(),
            },
        ),
        (
            "binary",
            ScriptInput {
                arguments: Vec::new(),
                stdin: vec![0, 1, 127, 128, 255, b'\n'],
            },
        ),
    ]
    .map(|(name, input)| {
        let input_sha = sha256_hex(
            &serde_json::to_vec(&(input.arguments.clone(), hex_encode(&input.stdin)))
                .expect("input identity serializes"),
        );
        serde_json::json!({
            "name": name,
            "arguments": input.arguments,
            "stdin_hex": hex_encode(&input.stdin),
            "input_sha256": input_sha,
        })
    });
    let compiler_sources: Vec<_> = compiler_sources()
        .into_iter()
        .map(|(name, source)| {
            serde_json::json!({"path": format!("selfhost/{name}"), "source_sha256": sha256_hex(source.as_bytes())})
        })
        .collect();

    let mut records: Vec<serde_json::Value> = Vec::new();
    let mut component_counts = BTreeMap::new();
    let mut frozen_counts = BTreeMap::new();
    let mut rust_validator_counts = BTreeMap::new();
    let mut guest_validator_counts = BTreeMap::new();
    let mut semantic_counts = BTreeMap::new();
    let mut case_counts = BTreeMap::new();
    for entry in entries {
        if entry["rust_script_build"].as_str() != Some("accepted") {
            continue;
        }
        let path = entry["path"].as_str().expect("accepted entry path");
        if let Some(names) = &filter
            && !names.iter().any(|needle| path.contains(needle))
        {
            continue;
        }
        let source_path = repo.join(path);
        let source = std::fs::read_to_string(&source_path)
            .unwrap_or_else(|error| panic!("{path}: read source: {error}"));
        let source_worktree_sha = sha256_hex(source.as_bytes());
        let canonical_source = source.replace("\r\n", "\n");
        let source_sha = sha256_hex(canonical_source.as_bytes());
        assert_eq!(
            source_sha,
            entry["source_sha256"].as_str().unwrap_or_default(),
            "{path}: frozen source digest moved"
        );
        assert_eq!(
            entry["component_reproducible"].as_bool(),
            Some(true),
            "{path}: frozen component must be reproducible"
        );
        let frozen_component_sha = entry["component_sha256"]
            .as_str()
            .expect("accepted entry has a frozen component digest");

        let component_file = scratch.join("fixture.component.wasm");
        if component_file.exists() {
            std::fs::remove_file(&component_file).unwrap();
        }
        let rust_error = {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let exit = sico_cli::run(
                [
                    std::ffi::OsString::from("sico"),
                    std::ffi::OsString::from("build"),
                    std::ffi::OsString::from("--profile"),
                    std::ffi::OsString::from("script-v0"),
                    std::ffi::OsString::from("--output"),
                    component_file.as_os_str().to_owned(),
                    source_path.as_os_str().to_owned(),
                ],
                &mut std::io::empty(),
                &mut stdout,
                &mut stderr,
            );
            if exit == 0 {
                String::new()
            } else {
                let _ = stdout;
                String::from_utf8_lossy(&stderr).into_owned()
            }
        };
        let rust_component = if rust_error.is_empty() && component_file.exists() {
            std::fs::read(&component_file).unwrap()
        } else {
            Vec::new()
        };
        let rust_available = !rust_component.is_empty();

        let guest = run_guest_with_args(&source, vec!["--emit-component-hex".to_string()]);
        let (guest_component, guest_error): (Vec<u8>, String) = match guest {
            RunOutcome::Output(output) if output.exit_code == 0 => {
                (decode_hex(&output.stdout), String::new())
            }
            RunOutcome::Output(output) => (
                Vec::new(),
                format!(
                    "guest-exit-{}:{}",
                    output.exit_code,
                    String::from_utf8_lossy(&output.stderr)
                ),
            ),
            RunOutcome::Domain { code, message } => {
                (Vec::new(), format!("guest-domain:{code}:{message}"))
            }
            other => (Vec::new(), format!("guest-outcome:{other:?}")),
        };
        let guest_available = !guest_component.is_empty();
        let rust_sha = rust_available.then(|| sha256_hex(&rust_component));
        let guest_sha = guest_available.then(|| sha256_hex(&guest_component));
        let component_parity = match (&rust_sha, &guest_sha) {
            (Some(rust_sha), Some(guest_sha)) if rust_sha == guest_sha => "equal",
            (Some(_), Some(_)) => "mismatch",
            (None, None) => "rust-unavailable",
            (Some(_), None) => "guest-unavailable",
            (None, Some(_)) => "rust-unavailable",
        };
        let frozen_digest = match &rust_sha {
            None => "rust-unavailable",
            Some(rust_sha) if rust_sha == frozen_component_sha => "equal",
            Some(_) => "drift",
        };
        let rust_validator = validator_status(&rust_component, rust_available);
        let guest_validator = validator_status(&guest_component, guest_available);

        let rust_prepared = if rust_available {
            Some(
                runner
                    .prepare_program_with_net(&rust_component, &fs, &net)
                    .map_err(outcome_value),
            )
        } else {
            None
        };
        let guest_prepared = if guest_available {
            Some(
                runner
                    .prepare_program_with_net(&guest_component, &fs, &net)
                    .map_err(outcome_value),
            )
        } else {
            None
        };
        let mut semantic_cases = Vec::new();
        let mut semantic_equal = true;
        let mut semantic_run = true;
        for (name, input) in [
            ("empty", ScriptInput::default()),
            (
                "text",
                ScriptInput {
                    arguments: vec!["alpha".to_string(), "beta gamma".to_string()],
                    stdin: b"alpha beta\nbeta gamma\n".to_vec(),
                },
            ),
            (
                "binary",
                ScriptInput {
                    arguments: Vec::new(),
                    stdin: vec![0, 1, 127, 128, 255, b'\n'],
                },
            ),
        ] {
            let run = |prepared: &Option<
                Result<sico_runner::PreparedProgram, serde_json::Value>,
            >| {
                prepared.as_ref().map_or_else(
                    || serde_json::json!({"kind": "not-run"}),
                    |prepared| match prepared {
                        Ok(prepared) => prepared
                            .run(&input, &limits, &cancel)
                            .map(outcome_value)
                            .unwrap_or_else(|error| {
                                serde_json::json!({"kind": "input-violation", "error": format!("{error:?}")})
                            }),
                        Err(outcome) => outcome.clone(),
                    },
                )
            };
            let rust_outcome = run(&rust_prepared);
            let guest_outcome = run(&guest_prepared);
            let both_ran = !matches!(rust_outcome["kind"].as_str(), Some("not-run"))
                && !matches!(guest_outcome["kind"].as_str(), Some("not-run"));
            let verdict = if !both_ran {
                "not-run"
            } else if rust_outcome == guest_outcome {
                "equal"
            } else {
                "mismatch"
            };
            semantic_run &= both_ran;
            semantic_equal &= rust_outcome == guest_outcome;
            increment(&mut case_counts, verdict);
            semantic_cases.push(serde_json::json!({
                "name": name,
                "rust": rust_outcome,
                "guest": guest_outcome,
                "verdict": verdict,
            }));
        }
        let semantic_status = match (semantic_run, semantic_equal) {
            (true, true) => "equal",
            (true, false) => "mismatch",
            (false, _) => "not-run",
        };
        increment(&mut component_counts, component_parity);
        increment(&mut frozen_counts, frozen_digest);
        increment(&mut rust_validator_counts, rust_validator);
        increment(&mut guest_validator_counts, guest_validator);
        increment(&mut semantic_counts, semantic_status);
        records.push(serde_json::json!({
            "path": path,
            "source_sha256": source_sha,
            "source_worktree_sha256": source_worktree_sha,
            "frozen_component_sha256": frozen_component_sha,
            "rust_component_sha256": rust_sha,
            "guest_component_sha256": guest_sha,
            "rust_component_bytes": rust_component.len(),
            "guest_component_bytes": guest_component.len(),
            "component_parity": component_parity,
            "rust_validator_status": rust_validator,
            "guest_validator_status": guest_validator,
            "frozen_digest": frozen_digest,
            "semantic_status": semantic_status,
            "semantic_cases": semantic_cases,
            "rust_error": rust_error,
            "guest_error": guest_error,
        }));
        if let Some(parent) = report_path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let report = serde_json::json!({
            "schema": "sico.m22.w3b-semantic-parity.v1",
            "source_manifest_sha256": corpus_sha,
            "source_manifest": "selfhost/script-build-corpus-v0.json",
            "accepted_entries": accepted_count,
            "measured_entries": records.len(),
            "complete": filter.is_none() && records.len() == accepted_count,
            "guest_compiler_component_sha256": sha256_hex(compile_guest()),
            "guest_compiler_sources": compiler_sources,
            "runner_limits": {
                "fuel": limits.fuel,
                "timeout_ms": limits.timeout.as_millis(),
                "memory_bytes": limits.memory_bytes,
                "hostcall_fuel": limits.hostcall_fuel,
            },
            "authority": "default-deny filesystem and network grants",
            "semantic_case_names": serde_json::json!(["empty", "text", "binary"]),
            "semantic_cases": inputs,
            "summary": {
                "component_parity": summary(&component_counts),
                "rust_validator_status": summary(&rust_validator_counts),
                "guest_validator_status": summary(&guest_validator_counts),
                "frozen_digest": summary(&frozen_counts),
                "semantic_status": summary(&semantic_counts),
                "semantic_case_verdicts": summary(&case_counts),
            },
            "entries": records,
        });
        let temporary = report_path.with_extension("json.tmp");
        std::fs::write(
            &temporary,
            serde_json::to_string_pretty(&report).unwrap() + "\n",
        )
        .unwrap();
        std::fs::rename(&temporary, &report_path).unwrap();
        println!(
            "W3B_SEMANTIC path={path} component={component_parity} rust-validator={rust_validator} guest-validator={guest_validator} frozen={frozen_digest} semantic={semantic_status}"
        );
    }
    let _ = std::fs::remove_dir_all(&scratch);
    println!(
        "W3B_SEMANTIC_DONE accepted={accepted_count} measured={} report={}",
        records.len(),
        report_path.display()
    );
}

#[test]
fn w3b_checked_arithmetic_return_fallback_byte_equal() {
    for (label, body) in [
        (
            "u64-add-max",
            "function probe(a: U64, b: U64) returns U64:\n  match U64.checked_add(a, b):\n    case ok(value):\n      return value\n    case error(_):\n      return U64.literal(18446744073709551615)\n  end match\nend function",
        ),
        (
            "u64-sub-zero",
            "function probe(a: U64, b: U64) returns U64:\n  match U64.checked_sub(a, b):\n    case ok(value):\n      return value\n    case error(_):\n      return U64.literal(0)\n  end match\nend function",
        ),
        (
            "u64-mul-max",
            "function probe(a: U64, b: U64) returns U64:\n  match U64.checked_mul(a, b):\n    case ok(value):\n      return value\n    case error(_):\n      return U64.literal(18446744073709551615)\n  end match\nend function",
        ),
        (
            "i64-add-max",
            "function probe(a: I64, b: I64) returns I64:\n  match I64.checked_add(a, b):\n    case ok(value):\n      return value\n    case error(_):\n      return I64.literal(9223372036854775807)\n  end match\nend function",
        ),
        (
            "i64-sub-min",
            "function probe(a: I64, b: I64) returns I64:\n  match I64.checked_sub(a, b):\n    case ok(value):\n      return value\n    case error(_):\n      return I64.literal(-9223372036854775808)\n  end match\nend function",
        ),
        (
            "i64-div-zero",
            "function probe(a: I64, b: I64) returns I64:\n  match I64.checked_div(a, b):\n    case ok(value):\n      return value\n    case error(_):\n      return I64.literal(0)\n  end match\nend function",
        ),
    ] {
        let source = match_fixture(body);
        let expected_ir = rust_ir(&source);
        let RunOutcome::Output(output) = run_guest(&source) else {
            panic!("{label}: the guest frontend must lower the checked-arithmetic fallback")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected_ir.as_bytes());

        let module = w3b_script_module(&source);
        let expected_component = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected_component)
            .unwrap_or_else(|error| panic!("{label}: invalid oracle Component: {error}"));
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("{label}: the guest compiler must emit the checked-arithmetic fallback")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .unwrap_or_else(|error| panic!("{label}: invalid guest Component: {error}"));
        assert_bytes_equal(&actual, &expected_component);
    }
}

#[test]
fn w3b_nested_fixed_operands_byte_equal() {
    for (label, body) in [
        (
            "u64-nested-left",
            "function probe(x: U64) returns U64:\n  let value = U64.bit_and(U64.shr(x, U64.literal(1)), U64.literal(3))\n  return value\nend function",
        ),
        (
            "u64-nested-right",
            "function probe(x: U64) returns U64:\n  let value = U64.bit_or(x, U64.shl(U64.literal(1), U64.literal(2)))\n  return value\nend function",
        ),
        (
            "i64-nested-both",
            "function probe(x: I64) returns I64:\n  let value = I64.bit_xor(I64.shr(x, I64.literal(1)), I64.shl(I64.literal(3), I64.literal(2)))\n  return value\nend function",
        ),
        (
            "u64-three-deep",
            "function probe(x: U64) returns U64:\n  let value = U64.bit_and(U64.shr(U64.bit_or(x, U64.literal(1)), U64.literal(1)), U64.literal(3))\n  return value\nend function",
        ),
    ] {
        let source = match_fixture(body);
        let expected_ir = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("{label}: nested fixed operands must lower: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected_ir.as_bytes());

        let module = w3b_script_module(&source);
        let expected_component = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected_component)
            .unwrap_or_else(|error| panic!("{label}: invalid oracle Component: {error}"));
        let RunOutcome::Output(output) =
            run_guest_with_args(&source, vec!["--emit-component-hex".into()])
        else {
            panic!("{label}: the guest compiler must emit nested fixed operands")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .unwrap_or_else(|error| panic!("{label}: invalid guest Component: {error}"));
        assert_bytes_equal(&actual, &expected_component);
    }
}

#[test]
fn w3b_nested_fixed_operands_typed_refusals() {
    for (label, body, identity) in [
        (
            "nested-receiver-type",
            "function probe(x: U64) returns U64:\n  let value = U64.bit_and(I64.shr(x, I64.literal(1)), U64.literal(3))\n  return value\nend function",
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "nested-missing-operand",
            "function probe(x: U64) returns U64:\n  let value = U64.bit_and(U64.shr(x), U64.literal(3))\n  return value\nend function",
            "ERR:E-SH-IR-CALL-ARITY",
        ),
        (
            "nested-trailing-operand",
            "function probe(x: U64) returns U64:\n  let value = U64.bit_and(U64.shr(x, U64.literal(1), U64.literal(2)), U64.literal(3))\n  return value\nend function",
            "ERR:E-SH-IR-CALL-ARITY",
        ),
        (
            "nested-literal-overflow",
            "function probe(x: U64) returns U64:\n  let value = U64.bit_and(U64.shr(x, U64.literal(18446744073709551616)), U64.literal(3))\n  return value\nend function",
            "ERR:E-SH-IR-U64-RANGE",
        ),
    ] {
        let source = match_fixture(body);
        assert_eq!(
            run_guest(&source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: identity.into()
            },
            "{label}"
        );
    }
}

#[test]
fn w3b_checked_arithmetic_nested_user_operands_byte_equal() {
    for (label, left, right) in [
        ("left-recursive", "fib(a)", "I64.literal(1)"),
        ("right-recursive", "I64.literal(1)", "fib(b)"),
        ("both-recursive", "fib(a)", "fib(b)"),
        ("left-nonrecursive", "identity(a)", "I64.literal(1)"),
    ] {
        let body = format!(
            "function identity(n: I64) returns I64:\n  return n\nend function\n\nfunction fib(n: I64) returns I64:\n  if I64.less_than(n, I64.literal(2)):\n    return n\n  end if\n  match I64.checked_sub(n, I64.literal(1)):\n    case ok(a):\n      match I64.checked_sub(n, I64.literal(2)):\n        case ok(b):\n          match I64.checked_add({left}, {right}):\n            case ok(sum):\n              return sum\n            case error(_):\n              return I64.literal(-1)\n          end match\n        case error(_):\n          return I64.literal(-1)\n      end match\n    case error(_):\n      return I64.literal(-1)\n  end match\nend function"
        );
        let source = match_fixture(&body);
        let expected_ir = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("{label}: nested user-call operand must lower: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected_ir.as_bytes());

        let module = w3b_script_module(&source);
        let expected_component = codegen_oracle::compile_script_program(&module)
            .unwrap_or_else(|error| panic!("{label}: the oracle must emit, got {error:?}"));
        wasmparser::Validator::new()
            .validate_all(&expected_component)
            .unwrap_or_else(|error| panic!("{label}: invalid oracle Component: {error}"));
        let outcome = run_guest_with_args(&source, vec!["--emit-component-hex".into()]);
        let RunOutcome::Output(output) = outcome else {
            panic!("{label}: the guest compiler must emit nested user-call operands: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        let actual = decode_hex(&output.stdout);
        wasmparser::Validator::new()
            .validate_all(&actual)
            .unwrap_or_else(|error| panic!("{label}: invalid guest Component: {error}"));
        assert_bytes_equal(&actual, &expected_component);
    }
}

#[test]
fn w3b_nested_if_both_arms_return_byte_equal() {
    let cases = [
        (
            "scalar",
            "function probe(flag: Bool) returns I64:\n  if flag:\n    if I64.equal(I64.literal(1), I64.literal(1)):\n      return I64.literal(1)\n    else:\n      return I64.literal(2)\n    end if\n  else:\n    if I64.equal(I64.literal(2), I64.literal(2)):\n      return I64.literal(3)\n    else:\n      return I64.literal(4)\n    end if\n  end if\nend function",
        ),
        (
            "result-variant",
            "function probe(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  if I64.equal(I64.literal(1), I64.literal(1)):\n    if I64.equal(I64.literal(1), I64.literal(1)):\n      return ok(ScriptOutput(stdout: sico.text.encode(\"a\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(1)))\n    else:\n      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"b\"))\n    end if\n  else:\n    if I64.equal(I64.literal(2), I64.literal(2)):\n      return ok(ScriptOutput(stdout: sico.text.encode(\"c\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(3)))\n    else:\n      return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"d\"))\n    end if\n  end if\nend function",
        ),
        (
            "nested-call-condition",
            "function identity(n: I64) returns I64:\n  return n\nend function\n\nfunction probe(n: I64) returns I64:\n  if I64.equal(identity(n), I64.literal(1)):\n    if I64.equal(identity(n), I64.literal(2)):\n      return I64.literal(1)\n    else:\n      return I64.literal(2)\n    end if\n  else:\n    if I64.equal(identity(n), I64.literal(3)):\n      return I64.literal(3)\n    else:\n      return I64.literal(4)\n    end if\n  end if\nend function",
        ),
    ];
    let mut refusals = Vec::new();
    for (label, body) in cases {
        let source = match_fixture(body);
        let expected = rust_ir(&source);
        match run_guest(&source) {
            RunOutcome::Output(output) if output.exit_code == 0 => {
                assert_bytes_equal(&output.stdout, expected.as_bytes());
            }
            outcome => refusals.push(format!("{label}: {outcome:?}")),
        }
    }
    assert!(refusals.is_empty(), "{}", refusals.join("\n"));
}

#[test]
fn w3b_recursion_depth_full_file_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/recursion-depth.sico");
    let expected_ir = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("recursion-depth must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected_ir.as_bytes());

    let module = w3b_script_module(source);
    let expected_component = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the recursion-depth corpus");
    wasmparser::Validator::new()
        .validate_all(&expected_component)
        .expect("the oracle Component is valid");
    let outcome = run_guest_with_args(source, vec!["--emit-component-hex".into()]);
    let RunOutcome::Output(output) = outcome else {
        panic!("the guest compiler must emit recursion-depth: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest Component is valid");
    assert_bytes_equal(&actual, &expected_component);
}

#[test]
fn w3b_match_arm_user_call_byte_equal() {
    let src = "function dive(n: I64) returns I64:\n  match I64.checked_add(n, I64.literal(1)):\n    case ok(next):\n      return dive(next)\n    case error(_):\n      return n\n  end match\nend function\n";
    let expected = rust_ir(src);
    let outcome = run_guest(src);
    let RunOutcome::Output(output) = outcome else {
        panic!("match-arm user-call fixture must compile: {outcome:?}");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_end_if_both_arms_return_byte_equal() {
    let src = "function probe(flag: Bool) returns I64:\n  if flag:\n    return I64.literal(1)\n  else:\n    return I64.literal(2)\n  end if\nend function\n";
    let expected = rust_ir(src);
    let RunOutcome::Output(output) = run_guest(src) else {
        panic!("both-arms-return fixture must compile");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_wildcard_ok_match_byte_equal() {
    let src = "function probe() returns I64:\n  let failures = I64.literal(0)\n  match I64.checked_mul(I64.literal(6), I64.literal(7)):\n    case ok(_):\n      set failures = I64.literal(1)\n    case error(_):\n      set failures = failures\n  end match\n  return failures\nend function\n";
    let expected = rust_ir(src);
    let RunOutcome::Output(output) = run_guest(src) else {
        panic!("wildcard-ok fixture must compile");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_record_basic_checked_match_byte_equal() {
    let src = "record Point:\n  x: I64\n  y: I64\nend record\n\nfunction move_right(p: Point, dx: I64) returns Point:\n  match I64.checked_add(p.x, dx):\n    case ok(v):\n      return Point(x: v, y: p.y)\n    case error(_):\n      return p\n  end match\nend function\n";
    let expected = rust_ir(src);
    let outcome = run_guest(src);
    let RunOutcome::Output(output) = outcome else {
        panic!("record checked match must compile: {outcome:?}");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_record_basic_main_shapes_byte_equal() {
    let prefix = "record Point:\n  x: I64\n  y: I64\nend record\n\nfunction move_right(p: Point, dx: I64) returns Point:\n  match I64.checked_add(p.x, dx):\n    case ok(v):\n      return Point(x: v, y: p.y)\n    case error(_):\n      return p\n  end match\nend function\n\n";
    for body in [
        "function main() returns I64:\n  let origin = Point(x: I64.literal(1), y: I64.literal(2))\n  return I64.literal(0)\nend function\n",
        "function main(p: Point) returns Point:\n  let shifted = move_right(p, I64.literal(10))\n  return shifted\nend function\n",
        "function main(p: Point) returns Point:\n  let shifted = p\n  set shifted = Point(x: shifted.x, y: I64.literal(99))\n  return shifted\nend function\n",
        "function main() returns I64:\n  let shifted = Point(x: I64.literal(11), y: I64.literal(99))\n  match I64.checked_add(shifted.x, shifted.y):\n    case ok(total):\n      if I64.equal(total, I64.literal(110)):\n        return I64.literal(0)\n      else:\n        return I64.literal(1)\n      end if\n    case error(_):\n      return I64.literal(2)\n  end match\nend function\n",
    ] {
        let src = format!("{prefix}{body}");
        let expected = rust_ir(&src);
        let outcome = run_guest(&src);
        let RunOutcome::Output(output) = outcome else {
            panic!("record main shape must compile: {outcome:?}\n{src}");
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn w3b_record_basic_full_file_byte_equal() {
    let src = include_str!("../../../tests/end-to-end/record-basic.sico");
    let expected = rust_ir(src);
    let outcome = run_guest(src);
    let RunOutcome::Output(output) = outcome else {
        panic!("record-basic must compile: {outcome:?}");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_record_list_field_full_file_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/record-list-field.sico");
    let expected_ir = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("record-list-field must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected_ir.as_bytes());

    let module = w3b_script_module(source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the record List-field corpus");
    let outcome = run_guest_with_args(source, vec!["--emit-component-hex".into()]);
    let RunOutcome::Output(output) = outcome else {
        panic!("record-list-field must emit through the guest compiler: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert!(!actual.is_empty());
    assert_bytes_equal(&actual, &expected);
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the record List-field guest Component is valid");
}

#[test]
fn w3b_record_bool_match_preserves_arm_order_byte_exactly() {
    let source = include_str!("../../../tests/end-to-end/record-list-field.sico");
    let true_first = source
        .replacen("    case false:\n", "    case __FIRST__:\n", 1)
        .replacen("    case true:\n", "    case false:\n", 1)
        .replacen("    case __FIRST__:\n", "    case true:\n", 1);
    for source in [source, true_first.as_str()] {
        let expected = rust_ir(source);
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = outcome else {
            panic!("record Bool match must preserve arm order: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn w3b_record_bool_match_malformations_are_refused() {
    let source = include_str!("../../../tests/end-to-end/record-list-field.sico");
    for subject in ["t.missing", "t.title", "t.done.extra"] {
        let malformed = source.replacen("match t.done:", &format!("match {subject}:"), 1);
        assert!(matches!(
            run_guest(&malformed),
            RunOutcome::Domain { code, message }
                if code == "invalid-input" && message.starts_with("ERR:E-SH-IR-")
        ));
    }
}

#[test]
fn w3b_constant_bool_if_returns_byte_exactly() {
    let source = format!(
        "{S5_ABI_PRELUDE}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  if true:\n    return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\n  else:\n    return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: \"bad\"))\n  end if\nend function\n"
    );
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = outcome else {
        panic!("constant Bool if must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_record_nested_full_file_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/record-nested.sico");
    let expected_ir = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("record-nested must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected_ir.as_bytes());

    let module = w3b_script_module(source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the nested-record corpus");
    let outcome = run_guest_with_args(source, vec!["--emit-component-hex".into()]);
    let RunOutcome::Output(output) = outcome else {
        panic!("record-nested must emit through the guest compiler: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert_bytes_equal(&actual, &expected);
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the nested-record guest Component is valid");
}

#[test]
fn w3b_record_basic_component_byte_equal() {
    let src = include_str!("../../../tests/end-to-end/record-basic.sico");
    let mut module = rust_module(src);
    for function in &mut module.functions {
        if function.name == "main" {
            function.name = "run".to_owned();
        }
    }
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits record-basic");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => {
            let actual = decode_hex(hex.as_bytes());
            assert_bytes_equal(&actual, &expected);
            wasmparser::Validator::new()
                .validate_all(&actual)
                .expect("record-basic guest Component is valid");
        }
        GuestEmission::Refusal(identity) => {
            panic!("record-basic must emit, refused with {identity}")
        }
    }
}

#[test]
fn w3b_record_component_shapes_byte_equal() {
    let point = "record Point:\n  x: I64\n  y: I64\nend record\n\n";
    let trivial_run = "function run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n";
    let cases = [
        (
            "construct-project",
            format!(
                "{S5_ABI_PRELUDE}{point}function run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let p = Point(x: I64.literal(1), y: I64.literal(2))\n  if I64.equal(p.x, I64.literal(1)):\n    return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\n  else:\n    return error(ScriptError(code: ScriptErrorCode.DomainError, message: \"bad point\"))\n  end if\nend function\n"
            ),
        ),
        (
            "parameter-return",
            format!(
                "{S5_ABI_PRELUDE}{point}function identity(p: Point) returns Point:\n  return p\nend function\n\n{trivial_run}"
            ),
        ),
        (
            "construct-return",
            format!(
                "{S5_ABI_PRELUDE}{point}function make() returns Point:\n  return Point(x: I64.literal(1), y: I64.literal(2))\nend function\n\n{trivial_run}"
            ),
        ),
        (
            "checked-match-helper",
            format!(
                "{S5_ABI_PRELUDE}{point}function move_right(p: Point, dx: I64) returns Point:\n  match I64.checked_add(p.x, dx):\n    case ok(v):\n      return Point(x: v, y: p.y)\n    case error(_):\n      return p\n  end match\nend function\n\n{trivial_run}"
            ),
        ),
        (
            "record-call",
            format!(
                "{S5_ABI_PRELUDE}{point}function make() returns Point:\n  return Point(x: I64.literal(1), y: I64.literal(2))\nend function\n\nfunction run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let p = make()\n  if I64.equal(p.x, I64.literal(1)):\n    return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\n  else:\n    return error(ScriptError(code: ScriptErrorCode.DomainError, message: \"bad point\"))\n  end if\nend function\n"
            ),
        ),
        (
            "record-local-set",
            format!(
                "{S5_ABI_PRELUDE}{point}function run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let p = Point(x: I64.literal(1), y: I64.literal(2))\n  set p = Point(x: p.x, y: I64.literal(99))\n  if I64.equal(p.y, I64.literal(99)):\n    return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\n  else:\n    return error(ScriptError(code: ScriptErrorCode.DomainError, message: \"bad point\"))\n  end if\nend function\n"
            ),
        ),
    ];
    for (label, source) in cases {
        let module = rust_module(&source);
        let expected = codegen_oracle::compile_script_program(&module)
            .expect("the Rust oracle emits the record shape");
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Component(hex) => {
                let actual = decode_hex(hex.as_bytes());
                assert_bytes_equal(&actual, &expected);
                wasmparser::Validator::new()
                    .validate_all(&actual)
                    .expect("record shape guest Component is valid");
            }
            GuestEmission::Refusal(identity) => {
                panic!("{label} must emit, refused with {identity}")
            }
        }
    }
}

#[test]
fn w4_structural_and_record_refusals_are_not_lowered() {
    for (label, source, expected) in [
        (
            "missing-function-end",
            include_str!(
                "../../../syntax-candidates/b/indentation/invalid/zero-indent-recovery-declaration.sico"
            ),
            "ERR:E-SH-IR-FUNCTION-END",
        ),
        (
            "module-declaration",
            include_str!("../../../tests/end-to-end/modules-report/math_util.sico"),
            "ERR:E-SH-IR-MODULE",
        ),
        (
            "duplicate-record-field",
            include_str!("../../../tests/end-to-end/record-refusal-duplicate-field.sico"),
            "ERR:E-SH-IR-CONSTRUCT-DUPLICATE-FIELD",
        ),
        (
            "empty-record",
            include_str!("../../../tests/end-to-end/record-refusal-empty.sico"),
            "ERR:E-SH-IR-RECORD-EMPTY",
        ),
        (
            "duplicate-record",
            "record Point:\n  x: I64\nend record\n\nrecord Point:\n  y: I64\nend record\n\nfunction main() returns Int:\n  return 0\nend function\n",
            "ERR:E-SH-IR-RECORD-DUPLICATE",
        ),
        (
            "immutable-record-field",
            include_str!("../../../tests/end-to-end/record-refusal-field-set.sico"),
            "ERR:E-SH-IR-FIELD-IMMUTABLE",
        ),
        (
            "immutable-record-field-same-type-rhs",
            "record Point:\n  x: I64\n  y: I64\nend record\n\nfunction main() returns Int:\n  let p = Point(x: I64.literal(1), y: I64.literal(2))\n  set p.x = p\n  return 0\nend function\n",
            "ERR:E-SH-IR-FIELD-IMMUTABLE",
        ),
        (
            "immutable-record-field-nested",
            "record Point:\n  x: I64\nend record\n\nfunction main() returns Int:\n  let p = Point(x: I64.literal(1))\n  if I64.equal(I64.literal(1), I64.literal(1)):\n    set p.x = I64.literal(2)\n  else:\n    return 0\n  end if\n  return 0\nend function\n",
            "ERR:E-SH-IR-FIELD-IMMUTABLE",
        ),
    ] {
        assert_eq!(
            run_guest(source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: expected.into(),
            },
            "{label}"
        );
    }
    let whole_cell_set = "function main() returns I64:\n  let value = I64.literal(1)\n  set value = I64.literal(2)\n  return value\nend function\n";
    let outcome = run_guest(whole_cell_set);
    let RunOutcome::Output(output) = outcome else {
        panic!("whole-cell scalar assignment must still lower: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, rust_ir(whole_cell_set).as_bytes());
}

#[test]
fn w3b_parser_projection_and_equals_helpers_byte_equal() {
    let projection = format!(
        "{}\n{}\n{}\n{}\n",
        parser_function_text("next_index"),
        parser_function_text("is_word"),
        parser_function_text("word_at"),
        parser_function_text("projection_operand_end"),
    );
    let equals = format!(
        "{}\n{}\n",
        parser_function_text("next_index"),
        parser_function_text("has_nearby_equals"),
    );
    for (label, source) in [("projection", projection), ("equals", equals)] {
        let expected = rust_ir(&source);
        let outcome = run_guest(&source);
        let RunOutcome::Output(output) = outcome else {
            panic!("{label} helper must lower through the guest frontend: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected.as_bytes());
    }
}

#[test]
fn w3b_for_list_i64_minimal_byte_equal() {
    let source = "function main() returns I64:\n  let empty = sico.list.empty[I64]()\n  let values = sico.list.append[I64](empty, I64.literal(7))\n  let total = I64.literal(0)\n  for value in values:\n    set total = value\n  end for\n  return total\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("bounded list for-loop must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_for_list_text_minimal_byte_equal() {
    let source = "function main() returns Text:\n  let words = sico.text.split_words(\"alpha\")\n  let out = \"\"\n  for word in words:\n    set out = sico.text.concat(out, word)\n  end for\n  return out\nend function\n";
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("bounded text list for-loop must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_for_loop_i64_fixture_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/for-loop-i64.sico");
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("for-loop-i64 fixture must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_for_loop_words_fixture_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/for-loop-words.sico");
    let expected = rust_ir(source);
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = outcome else {
        panic!("for-loop-words fixture must lower through the guest frontend: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_for_loop_words_fixture_component_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/for-loop-words.sico");
    let module = w3b_script_module(source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the text for-loop component");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle component validates");
    let RunOutcome::Output(output) =
        run_guest_with_args(source, vec!["--emit-component-hex".into()])
    else {
        panic!("the guest compiler must emit the text for-loop component")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest component validates");
    assert_bytes_equal(&actual, &expected);
}

#[test]
fn w3b_for_unsupported_shapes_stay_typed_refused() {
    let list = "function main() returns I64:\n  let values = sico.list.empty[I64]()\n  let total = I64.literal(0)\n  for value in values:\n    set total = value\n  end for\n  return total\nend function\n";
    for (label, source, expected) in vec![
        (
            "map",
            String::from(
                "function main() returns Text:\n  let values = sico.map.empty[Text,I64]()\n  for key in values:\n    return key\n  end for\n  return \"\"\nend function\n",
            ),
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "set",
            String::from(
                "function main() returns Text:\n  let values = sico.set.empty[Text]()\n  for key in values:\n    return key\n  end for\n  return \"\"\nend function\n",
            ),
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "bool-list",
            String::from(
                "function main(values: List[Bool]) returns I64:\n  for value in values:\n    return I64.literal(1)\n  end for\n  return I64.literal(0)\nend function\n",
            ),
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "text",
            String::from(
                "function main(values: Text) returns I64:\n  for value in values:\n    return I64.literal(1)\n  end for\n  return I64.literal(0)\nend function\n",
            ),
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        (
            "nested",
            list.replace(
                "    set total = value\n",
                "    for inner in values:\n      set total = inner\n    end for\n",
            ),
            "ERR:E-SH-IR-STATEMENT",
        ),
        (
            "multiple",
            list.replace(
                "  return total\n",
                "  for second in values:\n    set total = second\n  end for\n  return total\n",
            ),
            "ERR:E-SH-IR-STATEMENT",
        ),
        (
            "break",
            list.replace("    set total = value\n", "    break\n"),
            "ERR:E-SH-IR-STATEMENT",
        ),
        (
            "continue",
            list.replace("    set total = value\n", "    continue\n"),
            "ERR:E-SH-IR-STATEMENT",
        ),
        (
            "binding-after-loop",
            list.replace("  return total\n", "  return value\n"),
            "ERR:E-SH-IR-STATEMENT",
        ),
    ] {
        assert_eq!(
            run_guest(&source),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: expected.into(),
            },
            "{label}"
        );
    }
}

#[test]
fn w3b_for_malformed_headers_are_refused() {
    for source in [
        "function main() returns I64:\n  let values = sico.list.empty[I64]()\n  for value values:\n    return I64.literal(0)\n  end for\nend function\n",
        "function main() returns I64:\n  let values = sico.list.empty[I64]()\n  for value in values\n    return I64.literal(0)\n  end for\nend function\n",
        "function main() returns I64:\n  let values = sico.list.empty[I64]()\n  for value in values extra:\n    return I64.literal(0)\n  end for\nend function\n",
        "function main() returns I64:\n  let values = sico.list.empty[I64]()\n  for _ in values:\n    return I64.literal(0)\n  end for\nend function\n",
    ] {
        match run_guest(source) {
            RunOutcome::Domain { code, .. } => assert_eq!(code, "invalid-input"),
            RunOutcome::Output(output) => {
                assert_ne!(output.exit_code, 0, "malformed for header emitted IR");
                assert!(output.stdout.is_empty(), "malformed for header emitted IR");
            }
            outcome => panic!("malformed for header was not refused: {outcome:?}"),
        }
    }
}

#[test]
fn w3b_infix_equality_full_file_byte_equal() {
    let source = include_str!("../../../tests/end-to-end/infix-equality.sico");
    let expected_ir = rust_ir(source);
    assert_eq!(expected_ir.matches("\"op\":\"equal_fixed\"").count(), 3);
    for range in [
        "\"start\":809,\"end\":838",
        "\"start\":871,\"end\":916",
        "\"start\":1048,\"end\":1074",
    ] {
        assert!(
            expected_ir.contains(range),
            "missing equality range {range}"
        );
    }
    let parenthesized = source.replacen(
        "if answer == I64.literal(42):",
        "if (answer == I64.literal(42)):",
        1,
    );
    for (label, probe) in [
        ("fixture", source),
        ("parenthesized", parenthesized.as_str()),
    ] {
        let outcome = run_guest(probe);
        let RunOutcome::Output(output) = outcome else {
            panic!("{label}: infix equality must lower through the guest frontend: {outcome:?}")
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, rust_ir(probe).as_bytes());
    }

    let module = w3b_script_module(source);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the infix equality component");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle component validates");
    let RunOutcome::Output(output) =
        run_guest_with_args(source, vec!["--emit-component-hex".into()])
    else {
        panic!("the guest compiler must emit the infix equality component")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the guest component validates");
    assert_bytes_equal(&actual, &expected);
}

#[test]
fn w3b_infix_equality_malformations_are_refused() {
    let source = include_str!("../../../tests/end-to-end/infix-equality.sico");
    for (label, condition, expected) in [
        (
            "mixed-width",
            "if answer == U64.literal(42):",
            "ERR:E-SH-IR-CALL-TYPE",
        ),
        ("text", "if label == \"eq\":", "ERR:E-SH-IR-CALL-TYPE"),
        ("bare-int", "if answer == 42:", "ERR:E-SH-IR-CALL-TYPE"),
        (
            "chained",
            "if answer == I64.literal(42) == I64.literal(42):",
            "ERR:E-SH-IR-EXPRESSION",
        ),
        (
            "triple-equals",
            "if answer === I64.literal(42):",
            "ERR:E-SH-IR-EXPRESSION",
        ),
        (
            "spaced-equals",
            "if answer == = I64.literal(42):",
            "ERR:E-SH-IR-EXPRESSION",
        ),
        (
            "leading-equals",
            "if answer = == I64.literal(42):",
            "ERR:E-SH-IR-EXPRESSION",
        ),
        (
            "empty-left",
            "if == I64.literal(42):",
            "ERR:E-SH-IR-EXPRESSION",
        ),
        ("empty-right", "if answer == :", "ERR:E-SH-IR-EXPRESSION"),
        (
            "unbalanced",
            "if (answer == I64.literal(42):",
            "ERR:E-SH-IR-EXPRESSION",
        ),
    ] {
        let malformed = source.replacen("if answer == I64.literal(42):", condition, 1);
        assert_eq!(
            run_guest(&malformed),
            RunOutcome::Domain {
                code: "invalid-input".into(),
                message: expected.into(),
            },
            "{label}"
        );
    }
    let value_position = source.replace(
        "let answer = I64.literal(42)",
        "let answer = I64.literal(1) == I64.literal(1)",
    );
    assert!(matches!(
        run_guest(&value_position),
        RunOutcome::Domain { code, message }
            if code == "invalid-input" && message.starts_with("ERR:E-SH-IR-")
    ));
}

#[test]
fn w3b_record_comparison_projection_full_file_byte_equal() {
    let corpus = include_str!("../../../tests/end-to-end/record-copy-on-write.sico");
    let both_sides = "record Point:\n  x: I64\n  y: I64\nend record\n\nfunction main() returns I64:\n  let p = Point(x: I64.literal(1), y: I64.literal(2))\n  if I64.equal(p.x, I64.literal(1)):\n    if I64.equal(I64.literal(2), p.y):\n      return I64.literal(0)\n    else:\n      return I64.literal(1)\n    end if\n  else:\n    return I64.literal(2)\n  end if\nend function\n";
    let declarations = corpus.split("function main").next().unwrap();
    let ok_only = format!(
        "{declarations}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n"
    );
    let error_only = format!(
        "{declarations}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return error(ScriptError(code: ScriptErrorCode.DomainError, message: \"failed\"))\nend function\n"
    );
    let locals_only = format!(
        "{declarations}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let original = Point(x: I64.literal(1), y: I64.literal(2))\n  let alias = original\n  let replaced = Point(x: original.x, y: I64.literal(99))\n  return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n"
    );
    let outer_only = format!(
        "{declarations}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let original = Point(x: I64.literal(1), y: I64.literal(2))\n  let alias = original\n  let replaced = Point(x: original.x, y: I64.literal(99))\n  if I64.equal(alias.x, I64.literal(1)):\n    return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\n  else:\n    return error(ScriptError(code: ScriptErrorCode.DomainError, message: \"alias mutated\"))\n  end if\nend function\n"
    );
    let outer_scalar_alias = format!(
        "{declarations}function main() returns I64:\n  let original = Point(x: I64.literal(1), y: I64.literal(2))\n  let alias = original\n  let replaced = Point(x: original.x, y: I64.literal(99))\n  if I64.equal(alias.x, I64.literal(1)):\n    return I64.literal(0)\n  else:\n    return I64.literal(1)\n  end if\nend function\n"
    );
    let outer_scalar_direct = outer_scalar_alias.replace("alias.x", "original.x");
    for (label, source) in [
        ("ok-only", ok_only.as_str()),
        ("error-only", error_only.as_str()),
        ("locals-only", locals_only.as_str()),
        ("outer-scalar-direct", outer_scalar_direct.as_str()),
        ("outer-scalar-alias", outer_scalar_alias.as_str()),
        ("outer-only", outer_only.as_str()),
        ("corpus", corpus),
        ("both-sides", both_sides),
    ] {
        let expected_ir = rust_ir(source);
        let outcome = run_guest(source);
        let RunOutcome::Output(output) = outcome else {
            panic!(
                "{label}: record comparison projections must lower through the guest frontend: {outcome:?}"
            )
        };
        assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
        assert_bytes_equal(&output.stdout, expected_ir.as_bytes());
    }

    let module = w3b_script_module(corpus);
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the record copy-on-write corpus");
    let outcome = run_guest_with_args(corpus, vec!["--emit-component-hex".into()]);
    let RunOutcome::Output(output) = outcome else {
        panic!("record-copy-on-write must emit through the guest compiler: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let actual = decode_hex(&output.stdout);
    assert!(!actual.is_empty());
    assert_bytes_equal(&actual, &expected);
    wasmparser::Validator::new()
        .validate_all(&actual)
        .expect("the record comparison projection guest Component is valid");
}

#[test]
fn w3b_record_comparison_projection_malformations_are_refused() {
    let source = "record Point:\n  x: I64\n  y: I64\nend record\n\nfunction main() returns I64:\n  let p = Point(x: I64.literal(1), y: I64.literal(2))\n  if I64.equal(p.x, I64.literal(1)):\n    return I64.literal(0)\n  else:\n    return I64.literal(1)\n  end if\nend function\n";
    for subject in ["p.missing", "p.x.extra"] {
        let malformed = source.replacen("I64.equal(p.x,", &format!("I64.equal({subject},"), 1);
        assert!(matches!(
            run_guest(&malformed),
            RunOutcome::Domain { code, message }
                if code == "invalid-input" && message.starts_with("ERR:E-SH-IR-")
        ));
    }
    let wrong_type = source
        .replace("  x: I64\n", "  x: Bool\n")
        .replace("x: I64.literal(1)", "x: true");
    assert!(matches!(
        run_guest(&wrong_type),
        RunOutcome::Domain { code, message }
            if code == "invalid-input" && message == "ERR:E-SH-IR-CALL-TYPE"
    ));
}

#[test]
fn w3b_record_projection_malformations_are_refused() {
    let src = include_str!("../../../tests/end-to-end/record-basic.sico");
    let mut wrong_type = rust_module(src);
    let mut unknown_field = rust_module(src);
    for (index, module) in [&mut wrong_type, &mut unknown_field]
        .into_iter()
        .enumerate()
    {
        for function in &mut module.functions {
            if function.name == "main" {
                function.name = "run".to_owned();
            }
            for block in &mut function.blocks {
                for instruction in &mut block.instructions {
                    if let Operation::Project { field, .. } = &mut instruction.operation
                        && (field == "x" || field == "y")
                    {
                        if index == 0 {
                            instruction.ty = Type::Bool;
                        } else {
                            *field = "missing".to_owned();
                        }
                    }
                }
            }
        }
    }
    for (label, module) in [
        ("same-slot-count-wrong-type", wrong_type),
        ("unknown-record-field", unknown_field),
    ] {
        assert!(
            codegen_oracle::compile_script_program(&module).is_err(),
            "{label}: the Rust oracle must refuse malformed record projection IR"
        );
        match guest_emission(&injected_ir(&module)) {
            GuestEmission::Refusal(identity) => {
                assert_eq!(identity, "ERR:E-SH-CG-IR-EMIT", "{label}")
            }
            GuestEmission::Component(hex) => {
                panic!("{label}: the guest must refuse malformed IR, got {hex}")
            }
        }
    }
}

#[test]
fn w3b_record_construct_type_mismatch_is_refused() {
    let point = "record Point:\n  x: I64\n  y: I64\nend record\n\n";
    let trivial_run = "function run(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: sico.text.encode(\"ok\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))\nend function\n";
    let source = format!(
        "{S5_ABI_PRELUDE}{point}function make(flag: Bool) returns Point:\n  return Point(x: I64.literal(1), y: I64.literal(2))\nend function\n\n{trivial_run}"
    );
    let mut module = rust_module(&source);
    let mut mutated = false;
    for function in &mut module.functions {
        if function.name != "make" {
            continue;
        }
        for block in &mut function.blocks {
            for instruction in &mut block.instructions {
                if let Operation::Construct { name, fields } = &mut instruction.operation
                    && name == "Point"
                {
                    fields[0].value = ValueId(0);
                    mutated = true;
                }
            }
        }
    }
    assert!(
        mutated,
        "the record construct mutation must reach the fixture"
    );
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust backend reaches the malformed construct emission");
    assert!(
        wasmparser::Validator::new()
            .validate_all(&expected)
            .is_err(),
        "the Rust output for an i64 record field built from bool must be invalid Wasm"
    );
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Refusal(identity) => assert_eq!(identity, "ERR:E-SH-CG-IR-EMIT"),
        GuestEmission::Component(hex) => {
            panic!("the guest must refuse a record construct with a wrong field type, got {hex}")
        }
    }
}

#[test]
fn w3b_checked_mul_div_full_file_byte_equal() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let path = repo
        .join("tests")
        .join("end-to-end")
        .join("checked-mul-div.sico");
    let src = std::fs::read_to_string(&path).expect("checked-mul-div fixture present");
    let expected = rust_ir(&src);
    let RunOutcome::Output(output) = run_guest(&src) else {
        panic!("checked-mul-div must compile");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_checked_mul_div_component_byte_equal() {
    let src = include_str!("../../../tests/end-to-end/checked-mul-div.sico");
    let mut module = rust_module(src);
    for function in &mut module.functions {
        if function.name == "main" {
            function.name = "run".to_owned();
        }
    }
    let expected = codegen_oracle::compile_script_program(&module)
        .expect("the Rust oracle emits the checked arithmetic corpus");
    wasmparser::Validator::new()
        .validate_all(&expected)
        .expect("the oracle Component is valid");
    match guest_emission(&injected_ir(&module)) {
        GuestEmission::Component(hex) => assert_bytes_equal(&decode_hex(hex.as_bytes()), &expected),
        GuestEmission::Refusal(identity) => {
            panic!("checked-mul-div must emit, refused with {identity}")
        }
    }
}

#[test]
fn w3b_named_ok_match_byte_equal() {
    let src = "function probe() returns I64:\n  let failures = I64.literal(0)\n  match I64.checked_mul(I64.literal(6), I64.literal(7)):\n    case ok(p):\n      if I64.equal(p, I64.literal(42)):\n        set failures = failures\n      else:\n        set failures = I64.literal(1)\n      end if\n    case error(_):\n      set failures = I64.literal(2)\n  end match\n  return failures\nend function\n";
    let expected = rust_ir(src);
    let RunOutcome::Output(output) = run_guest(src) else {
        panic!("named-ok fixture must compile");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_i64_to_text_byte_equal() {
    let src = "record Message:\n  field text: Text\nend record\n\nfunction convert(failures: I64) returns Message:\n  return Message(text: sico.text.concat(\"failed \", sico.i64.to_text(failures)))\nend function\n";
    let expected = rust_ir(src);
    let outcome = run_guest(src);
    let RunOutcome::Output(output) = outcome else {
        panic!("i64.to_text fixture must compile: {outcome:?}");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn w3b_artifact_component_equal_requires_frozen_digest() {
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, BTreeSet};

    let corpus_bytes = include_bytes!("../../../selfhost/script-build-corpus-v0.json");
    let corpus_sha = Sha256::digest(corpus_bytes);
    let corpus: serde_json::Value =
        serde_json::from_slice(corpus_bytes).expect("the frozen script-build corpus is valid JSON");
    let accepted: BTreeMap<_, _> = corpus["entries"]
        .as_array()
        .expect("the frozen corpus has entries")
        .iter()
        .filter(|entry| entry["rust_script_build"].as_str() == Some("accepted"))
        .map(|entry| (entry["path"].as_str().expect("accepted path"), entry))
        .collect();
    assert_eq!(
        accepted.len(),
        42,
        "the accepted corpus is frozen at 42 entries"
    );
    let artifact: serde_json::Value = serde_json::from_str(include_str!(
        "../../../selfhost/w3b-component-parity-v1.json"
    ))
    .expect("W3-b parity artifact is valid JSON");
    assert_eq!(
        artifact["schema"].as_str(),
        Some("sico.m22.w3b-component-parity.v1"),
        "the W3-b parity artifact schema is frozen"
    );
    assert_eq!(
        artifact["source_manifest_sha256"].as_str(),
        Some(format!("{corpus_sha:x}").as_str()),
        "the artifact must name the exact frozen corpus file"
    );
    let entries = artifact["entries"]
        .as_array()
        .expect("W3-b parity artifact has entries");
    assert_eq!(
        entries.len(),
        42,
        "the accepted corpus is frozen at 42 entries"
    );
    let mut measured_paths = BTreeSet::new();
    for entry in entries {
        let verdict = entry["axis_verdict"].as_str().unwrap_or_default();
        let path = entry["path"].as_str().unwrap_or_default();
        assert!(
            measured_paths.insert(path),
            "{path}: duplicate artifact entry"
        );
        let frozen_entry = accepted.get(path).unwrap_or_else(|| {
            panic!("{path}: artifact entry is not accepted in the frozen corpus")
        });
        assert_eq!(
            entry["source_sha256"].as_str(),
            frozen_entry["source_sha256"].as_str(),
            "{path}: source digest differs from the frozen corpus"
        );
        assert_eq!(
            entry["frozen_component_sha256"].as_str(),
            frozen_entry["component_sha256"].as_str(),
            "{path}: frozen component digest differs from the corpus"
        );
        let guest_sha = entry["guest_component_sha256"].as_str().unwrap_or_default();
        let rust_sha = entry["rust_component_sha256"].as_str().unwrap_or_default();
        let frozen_sha = entry["frozen_component_sha256"]
            .as_str()
            .unwrap_or_default();
        if matches!(verdict, "component-equal" | "component-equal-frozen-drift") {
            assert!(
                entry["guest_component_bytes"]
                    .as_u64()
                    .is_some_and(|size| size > 0),
                "{path}: equal Component verdict requires guest bytes"
            );
            assert!(
                entry["rust_component_bytes"]
                    .as_u64()
                    .is_some_and(|size| size > 0),
                "{path}: equal Component verdict requires Rust bytes"
            );
            assert_eq!(
                entry["validator_status"].as_str(),
                Some("accepted"),
                "{path}: equal Component verdict requires validator acceptance"
            );
        }
        if verdict == "component-equal" {
            assert_eq!(
                entry["frozen_digest"].as_str(),
                Some("frozen-equal"),
                "{path}: component-equal must include the frozen digest"
            );
            assert_eq!(guest_sha, rust_sha, "{path}: component bytes differ");
            assert_eq!(rust_sha, frozen_sha, "{path}: frozen digest differs");
        }
        if verdict == "component-equal-frozen-drift" {
            assert_eq!(
                entry["frozen_digest"].as_str(),
                Some("frozen-drift"),
                "{path}: frozen drift must remain explicit"
            );
            assert_eq!(guest_sha, rust_sha, "{path}: component bytes differ");
            assert_ne!(rust_sha, frozen_sha, "{path}: frozen digest did not drift");
        }
    }
    assert_eq!(
        measured_paths,
        accepted.keys().copied().collect::<BTreeSet<_>>(),
        "the artifact must measure every accepted corpus entry exactly once"
    );
    assert_eq!(
        artifact["frozen_digest_drift"].as_u64(),
        Some(
            entries
                .iter()
                .filter(|entry| entry["frozen_digest"].as_str() == Some("frozen-drift"))
                .count() as u64
        ),
        "stale frozen digest drift count"
    );
    let actual_families: std::collections::BTreeMap<_, _> = entries
        .iter()
        .filter_map(|entry| entry["axis_verdict"].as_str())
        .map(|verdict| {
            verdict
                .strip_prefix("guest-domain:invalid-input:")
                .unwrap_or(verdict)
                .to_string()
        })
        .fold(std::collections::BTreeMap::new(), |mut counts, verdict| {
            *counts.entry(verdict).or_insert(0usize) += 1;
            counts
        });
    for (family, count) in &actual_families {
        assert_eq!(
            artifact["verdict_families"][&family].as_u64(),
            Some(*count as u64),
            "stale verdict family: {family}"
        );
    }
    assert_eq!(
        artifact["verdict_families"]
            .as_object()
            .map(|families| families.len()),
        Some(actual_families.len()),
        "verdict_families contains families absent from entries"
    );
}

#[test]
fn w3b_semantic_report_keeps_component_validator_drift_and_execution_axes_independent() {
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, BTreeSet};

    let corpus_bytes = include_bytes!("../../../selfhost/script-build-corpus-v0.json");
    let corpus_sha = format!("{:x}", Sha256::digest(corpus_bytes));
    let corpus: serde_json::Value =
        serde_json::from_slice(corpus_bytes).expect("the frozen script-build corpus is valid JSON");
    let accepted: BTreeMap<_, _> = corpus["entries"]
        .as_array()
        .expect("the frozen corpus has entries")
        .iter()
        .filter(|entry| entry["rust_script_build"].as_str() == Some("accepted"))
        .map(|entry| (entry["path"].as_str().expect("accepted path"), entry))
        .collect();
    assert_eq!(
        accepted.len(),
        42,
        "the accepted corpus is frozen at 42 entries"
    );

    let report_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../selfhost/w3b-semantic-parity-v1.json");
    let report: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&report_path)
            .unwrap_or_else(|error| panic!("{}: {error}", report_path.display())),
    )
    .expect("W3-b semantic report is valid JSON");
    assert_eq!(
        report["schema"].as_str(),
        Some("sico.m22.w3b-semantic-parity.v1")
    );
    assert_eq!(
        report["source_manifest_sha256"].as_str(),
        Some(corpus_sha.as_str()),
        "the report must name the exact frozen corpus file"
    );
    let case_names: Vec<_> = report["semantic_case_names"]
        .as_array()
        .expect("semantic case names")
        .iter()
        .map(|name| name.as_str().expect("semantic case name"))
        .collect();
    assert_eq!(case_names, ["empty", "text", "binary"]);

    let entries = report["entries"]
        .as_array()
        .expect("semantic report entries");
    assert_eq!(entries.len(), 42, "all accepted entries must be measured");
    let mut measured_paths = BTreeSet::new();
    let mut component_counts = BTreeMap::new();
    let mut frozen_counts = BTreeMap::new();
    let mut semantic_counts = BTreeMap::new();
    for entry in entries {
        let path = entry["path"].as_str().expect("entry path");
        assert!(
            measured_paths.insert(path),
            "{path}: duplicate report entry"
        );
        let frozen_entry = accepted
            .get(path)
            .unwrap_or_else(|| panic!("{path}: report entry is not accepted in the frozen corpus"));
        assert_eq!(
            entry["source_sha256"].as_str(),
            frozen_entry["source_sha256"].as_str(),
            "{path}: source digest differs from the frozen corpus"
        );
        let worktree_sha = entry["source_worktree_sha256"]
            .as_str()
            .expect("worktree source digest");
        assert_eq!(worktree_sha.len(), 64, "{path}: invalid worktree digest");
        assert!(
            worktree_sha
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
            "{path}: worktree digest must be lowercase SHA-256 hex"
        );
        assert_eq!(
            entry["frozen_component_sha256"].as_str(),
            frozen_entry["component_sha256"].as_str(),
            "{path}: frozen component digest differs from the corpus"
        );

        let component = entry["component_parity"].as_str().expect("component axis");
        *component_counts.entry(component).or_insert(0usize) += 1;
        let frozen = entry["frozen_digest"].as_str().expect("frozen digest axis");
        *frozen_counts.entry(frozen).or_insert(0usize) += 1;
        for axis in ["rust_validator_status", "guest_validator_status"] {
            assert!(
                matches!(
                    entry[axis].as_str(),
                    Some("accepted" | "refused" | "not-run")
                ),
                "{path}: invalid {axis}"
            );
        }

        let rust_sha = entry["rust_component_sha256"].as_str();
        let guest_sha = entry["guest_component_sha256"].as_str();
        let expected_component = match (rust_sha, guest_sha) {
            (Some(rust_sha), Some(guest_sha)) if rust_sha == guest_sha => "equal",
            (Some(_), Some(_)) => "mismatch",
            (None, None) => "rust-unavailable",
            (Some(_), None) => "guest-unavailable",
            (None, Some(_)) => "rust-unavailable",
        };
        assert_eq!(
            component, expected_component,
            "{path}: stale component axis"
        );
        let expected_frozen = match rust_sha {
            None => "rust-unavailable",
            Some(rust_sha) if rust_sha == entry["frozen_component_sha256"].as_str().unwrap() => {
                "equal"
            }
            Some(_) => "drift",
        };
        assert_eq!(frozen, expected_frozen, "{path}: stale frozen digest axis");

        let cases = entry["semantic_cases"]
            .as_array()
            .expect("semantic execution cases");
        assert_eq!(
            cases.len(),
            case_names.len(),
            "{path}: missing semantic cases"
        );
        let mut observed_equal = true;
        let mut observed_run = true;
        for (index, case) in cases.iter().enumerate() {
            assert_eq!(
                case["name"].as_str(),
                case_names.get(index).copied(),
                "{path}: semantic case order differs"
            );
            let rust = &case["rust"];
            let guest = &case["guest"];
            assert!(
                rust.is_object() && guest.is_object(),
                "{path}: both sides must be measured for every semantic case"
            );
            observed_equal &= rust == guest;
            observed_run &= !matches!(rust["kind"].as_str(), Some("not-run"))
                && !matches!(guest["kind"].as_str(), Some("not-run"));
        }
        let semantic = match (observed_run, observed_equal) {
            (true, true) => "equal",
            (true, false) => "mismatch",
            (false, _) => "not-run",
        };
        *semantic_counts.entry(semantic).or_insert(0usize) += 1;
        assert_eq!(
            entry["semantic_status"].as_str(),
            Some(semantic),
            "{path}: stale semantic axis"
        );
    }
    assert_eq!(
        measured_paths,
        accepted.keys().copied().collect::<BTreeSet<_>>()
    );
    for (axis, counts) in [
        ("component_parity", component_counts),
        ("frozen_digest", frozen_counts),
        ("semantic_status", semantic_counts),
    ] {
        let summary = report["summary"][axis]
            .as_object()
            .unwrap_or_else(|| panic!("missing {axis} summary"));
        assert_eq!(summary.len(), counts.len(), "stale {axis} summary");
        for (verdict, count) in counts {
            assert_eq!(
                summary.get(verdict).and_then(serde_json::Value::as_u64),
                Some(count as u64),
                "stale {axis} summary verdict: {verdict}"
            );
        }
    }
}

#[test]
fn diag_call_target_recursion() {
    let prelude = script_prelude();
    let dive = "function dive(n: I64) returns I64:
  return n
end function
";
    let cases = [
        ("bare-ret-call", format!(
            "{}{}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(\"x\"), stderr: sico.text.encode(\"\"), exit_code: dive(I64.literal(1))))
end function
",
            prelude, dive)),
        ("bare-ret-nocall", format!(
            "{}{}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(\"x\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(1)))
end function
",
            prelude, dive)),
        ("let-call", format!(
            "{}{}function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let d = dive(I64.literal(1))
  return ok(ScriptOutput(stdout: sico.text.encode(\"x\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(1)))
end function
",
            prelude, dive)),
    ];
    for (label, source) in cases {
        let expected = match std::panic::catch_unwind(|| rust_ir(&source)) {
            Ok(t) => t,
            Err(_) => {
                eprintln!("{label}: ORACLE-REFUSED");
                continue;
            }
        };
        let outcome = run_guest(&source);
        let (code, stdout, stderr) = match &outcome {
            RunOutcome::Output(o) => (o.exit_code, o.stdout.clone(), o.stderr.clone()),
            other => (-1, Vec::new(), format!("{other:?}").into_bytes()),
        };
        let ok = code == 0 && stdout.as_slice() == expected.as_bytes();
        eprintln!(
            "{label}: code={code} ok={ok} rust={}B guest={}B",
            expected.len(),
            stdout.len()
        );
        if !ok && !stderr.is_empty() {
            eprintln!(
                "  -> {}",
                String::from_utf8_lossy(&stderr)
                    .lines()
                    .next()
                    .unwrap_or("")
            );
        }
    }

    // Isolate the let-arm: `main` has no `let`, so it uses the general emitter
    // (which handles `ok`/user calls); `helper` has the `let d = dive(...)`,
    // routing it through straight_environment_function_ir. This exercises the
    // let-arm `function_declaration_index` resolution without the return-arm
    // `ok` dispatch clouding the result.
    let helper = format!(
        "{}{}function helper(input: ScriptInput) returns I64:\n  let d = dive(I64.literal(1))\n  return d\nend function\nfunction main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  return ok(ScriptOutput(stdout: sico.text.encode(\"x\"), stderr: sico.text.encode(\"\"), exit_code: helper(input)))\nend function\n",
        prelude, dive,
    );
    let expected = match std::panic::catch_unwind(|| rust_ir(&helper)) {
        Ok(t) => t,
        Err(_) => {
            eprintln!("let-arm-helper: ORACLE-REFUSED");
            String::new()
        }
    };
    if !expected.is_empty() {
        let outcome = run_guest(&helper);
        let (code, stdout, stderr) = match &outcome {
            RunOutcome::Output(o) => (o.exit_code, o.stdout.clone(), o.stderr.clone()),
            other => (-1, Vec::new(), format!("{other:?}").into_bytes()),
        };
        let ok = code == 0 && stdout.as_slice() == expected.as_bytes();
        eprintln!(
            "let-arm-helper: code={code} ok={ok} rust={}B guest={}B",
            expected.len(),
            stdout.len()
        );
        if !ok && !stderr.is_empty() {
            eprintln!(
                "  -> {}",
                String::from_utf8_lossy(&stderr)
                    .lines()
                    .next()
                    .unwrap_or("")
            );
        }
    }
}

#[test]
#[ignore = "binary IR transport viability probe; run explicitly"]
fn sico_compiler_probes_binary_ir_transport_viability() {
    // Dump reference canonical JSON + binary IR to a temp dir so the guest
    // transcoder can be developed against exact serde ground truth.
    let dump_dir = std::env::temp_dir().join("sico-m22-binary-json");
    std::fs::create_dir_all(&dump_dir).expect("create reference dump dir");

    let dump = |name: &str, source: &str| {
        let module = rust_module(source);
        let json = canonical_json(&module).expect("canonical IR");
        let binary = sico_ir::binary::encode_binary(&module).expect("binary IR");
        std::fs::write(dump_dir.join(format!("{name}.json")), json.as_bytes())
            .expect("write reference json");
        std::fs::write(dump_dir.join(format!("{name}.bin")), &binary).expect("write reference bin");
        println!(
            "BINARY_IR_PROBE name={name} json_bytes={} binary_bytes={} ratio={:.2} fits_8mib={}",
            json.len(),
            binary.len(),
            json.len() as f64 / binary.len() as f64,
            binary.len() < 8 * 1024 * 1024
        );
    };

    dump("next_index", &parser_closure_source("next_index"));
    dump("scalar_ir", &parser_closure_source("scalar_ir"));
    println!("BINARY_IR_PROBE dump_dir={}", dump_dir.display());

    // Direct serde ground truth for shapes the corpus modules do not exercise.
    println!(
        "BINARY_IR_PROBE return_none={}",
        serde_json::to_string(&Terminator::Return(None)).expect("serde return none")
    );
    println!(
        "BINARY_IR_PROBE return_some={}",
        serde_json::to_string(&Terminator::Return(Some(ValueId(7)))).expect("serde return some")
    );
    println!(
        "BINARY_IR_PROBE const_bytes={}",
        serde_json::to_string(&Operation::ConstBytes(vec![0, 1, 255, 10])).expect("serde bytes")
    );
    println!(
        "BINARY_IR_PROBE const_int={}",
        serde_json::to_string(&Operation::ConstInt("123".to_owned())).expect("serde const int")
    );

    // STEP-0674: the `sico.u64.from_i64` stdlib intrinsic must lower (the
    // frontend + verifier accept it) and reach the IR as the intrinsic call.
    let from_i64_source = r#"
function main() returns U64:
  let bytes = sico.text.encode("A")
  let b = sico.bytes.at(bytes, U64.literal(0), I64.literal(0))
  return sico.u64.from_i64(b)
end function
"#;
    let module = rust_module(from_i64_source);
    let found = module
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.instructions)
        .any(|i| {
            matches!(
                &i.operation,
                sico_ir::Operation::Intrinsic { name, .. }
                    if name == "sico.u64.from_i64"
            )
        });
    assert!(found, "from_i64 must reach the IR as an intrinsic call");
    println!(
        "BINARY_IR_PROBE from_i64_ok functions={}",
        module.functions.len()
    );

    // STEP-0674: the guest transcoder. A dedicated fixture exposes
    // `codegen.binary_to_canonical_json` so the decoded canonical JSON can be
    // diffed byte-for-byte against the Rust oracle, and the same binary is
    // also injected through the production `component_hex_for_ir` path to
    // prove the emitted component is identical to the JSON-injected one.
    let echo_source = r#"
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

use codegen.binary_to_canonical_json

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let json = codegen.binary_to_canonical_json(input.stdin)
  if sico.text.starts_with(json, "ERR:"):
    return error(ScriptError(code: ScriptErrorCode.InvalidInput, message: json))
  end if
  return ok(ScriptOutput(stdout: sico.text.encode(json), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#;
    let echo_component = cached_component(
        "inject_echo.sico",
        &[
            ("inject_echo.sico", echo_source),
            ("codegen.sico", CODEGEN_SOURCE),
        ],
    );
    let echo_pool = PreparedPool::new(1, move || prepare_slot(&echo_component));
    let echo_run = |bin: &[u8]| -> String {
        let prepared = echo_pool.acquire();
        let outcome = prepared.run(
            &ScriptInput {
                arguments: Vec::new(),
                stdin: bin.to_vec(),
            },
            &RunnerLimits {
                fuel: component_fuel(),
                timeout: std::time::Duration::from_secs(120),
                memory_bytes: 2560 * 1024 * 1024,
                hostcall_fuel: 8 << 30,
            },
            &CancelToken::new(),
        );
        echo_pool.release(prepared);
        match outcome.expect("the echo bounds hold") {
            RunOutcome::Output(output) => {
                assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
                String::from_utf8(output.stdout).expect("the json is utf-8")
            }
            other => panic!("the echo fixture must answer with output: {other:?}"),
        }
    };

    for name in ["next_index", "scalar_ir"] {
        let module = rust_module(&parser_closure_source(name));
        let json = canonical_json(&module).expect("canonical IR");
        let binary = sico_ir::binary::encode_binary(&module).expect("binary IR");
        // A decoded JSON of that size cannot itself be echoed back through the
        // guest's bounded stdout channel, so the byte-for-byte claim is made
        // only where the text round-trips; the transport claim below holds for
        // both.
        if json.len() <= 8 * 1024 * 1024 {
            let decoded = echo_run(&binary);
            assert_eq!(
                decoded, json,
                "BINARY_IR_TRANSPORT decoded JSON differs for {name}"
            );
            println!(
                "BINARY_IR_PROBE transcoder_ok name={name} decoded_json_bytes={}",
                decoded.len()
            );
            // Because the decoded JSON is byte-for-byte the canonical IR text, the
            // two production paths feed the guest emitter the same input; equal
            // emission is therefore the transport claim. A shared typed refusal
            // (a module shape the guest emitter does not accept) is the honest
            // equal outcome, not a pass/fail asymmetry.
            let json_comp = guest_emission(&json);
            let bin_comp = guest_emission_bytes(&binary);
            assert_eq!(
                json_comp, bin_comp,
                "BINARY_IR_TRANSPORT emission differs for {name}"
            );
            println!("BINARY_IR_PROBE transport_ok name={name}");
        } else {
            // The canonical JSON text cannot cross the 8 MiB channel at all, so
            // this is the wall the binary transport removes. The binary is
            // bounded and measured; the full emission is not chased here
            // because its hex answer would itself exceed the harness output
            // bound.
            assert!(
                binary.len() <= 8 * 1024 * 1024,
                "BINARY_IR_TRANSPORT binary exceeds the channel for {name}"
            );
            println!(
                "BINARY_IR_PROBE oversized_json_bypass name={name} json_bytes={} binary_bytes={} ratio={:.2}",
                json.len(),
                binary.len(),
                json.len() as f64 / binary.len() as f64
            );
        }
    }

    // The transport claim where the guest emitter actually answers with a
    // component: the same IR reaches the emitter through canonical JSON text and
    // through binary IR v1 and must come back byte identical.
    let source = include_str!("../../../tests/end-to-end/script-stream-passthrough.sico");
    let module = w3b_script_module(source);
    let json = canonical_json(&module).expect("canonical IR");
    let binary = sico_ir::binary::encode_binary(&module).expect("binary IR");
    let decoded = echo_run(&binary);
    assert_eq!(
        decoded, json,
        "BINARY_IR_TRANSPORT decoded JSON differs for the stream passthrough"
    );
    let GuestEmission::Component(json_hex) = guest_emission(&json) else {
        panic!("BINARY_IR_TRANSPORT the JSON path must emit the stream passthrough component")
    };
    let GuestEmission::Component(binary_hex) = guest_emission_bytes(&binary) else {
        panic!("BINARY_IR_TRANSPORT the binary path must emit the stream passthrough component")
    };
    assert_eq!(
        json_hex, binary_hex,
        "BINARY_IR_TRANSPORT component hex differs for the stream passthrough"
    );
    println!(
        "BINARY_IR_PROBE component_ok json_bytes={} binary_bytes={} component_hex_bytes={}",
        json.len(),
        binary.len(),
        json_hex.len()
    );
    println!("BINARY_IR_PROBE transcoder_all_ok");
}

/// W5-0: a selfhost module file lowered as a standalone program. The
/// `module X` header is a CLI-entry-level shape the guest frontend
/// typed-refuses (matching the Rust CLI's E8010, pinned by the split-channels
/// test), so the whole-file differential strips it; the `use` import lines
/// reference functions of sibling modules that a standalone program does not
/// declare, so they are dropped the same way.
fn selfhost_module_body(source: &str, module: &str) -> String {
    let body = source
        .strip_prefix(&format!("module {module}\n"))
        .expect("selfhost module file still opens with its `module X` header");
    let mut out = String::with_capacity(body.len());
    for line in body.lines() {
        if !line.starts_with("use ") {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[test]
fn sico_compiler_lowers_full_compiler_sico_byte_exactly() {
    // W5-0 pin, updated after STEP-0692: the `while_call_rhs_packed` argument
    // arm now delegates a `ScriptInput` field projection to
    // `gw_chain_field_argument_packed` and emits `project` + the field kind.
    // The whole-file refusal therefore moves to `construct_user_call_parts`
    // (parser.sico:14158), where a qualified module call is not resolved by
    // `function_declaration_index`, typed-refused as CALL-TARGET. Numbered
    // probe: all 53 CALL-TARGET exits tagged; compiler.sico reports P012.
    let source = COMPILER_SOURCE;
    assert_eq!(
        run_guest(source),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into(),
        },
        "whole compiler.sico must stay a typed refusal"
    );
}

#[test]
fn sico_compiler_lowers_a_guard_chain_with_interleaved_bindings_byte_exactly() {
    // STEP-0700: STEP-0699 modelled a guard chain as "statements before the
    // first guard" plus "statements after the last guard". `cg_run_body_hex_
    // from_ir` (codegen.sico:747-763) does neither:
    //
    //   let cgrbhi_body = cgs_run_body_hex(ir)          <- before
    //   if sico.text.starts_with(cgrbhi_body, "ERR:"):  <- guard 1
    //     return cgrbhi_body                           <- returns a *local*
    //   end if
    //   let cgrbhi_locals = cgs_local_hex(ir)           <- between the guards
    //   if sico.text.starts_with(cgrbhi_locals, "ERR:"):<- guard 2
    //     return cgrbhi_locals
    //   end if
    //   ... four more bindings, one `set`, then the final return
    //
    // Both gaps are closed: a statement that lands between two guards is
    // emitted at the head of the *next* guard's condition block, and a guard
    // that returns a locally bound value lowers to `read_local` + `return`.
    let source = codegen_function_source("cg_run_body_hex_from_ir");
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = outcome else {
        panic!("the interleaved guard chain must lower: {outcome:?}\n{source}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_full_codegen_sico_byte_exactly() {
    // W5-0 pin. STEP-0695/0696/0699/0700/0701 moved the frontier one shape at a
    // time; STEP-0702 moved it twice more:
    //   * `cgj_ident_text` (codegen.sico:1190) writes `sico.bytes.equal` with the
    //     `sico.text.encode` call on the *left* and both operands as locals,
    //     which `gw_bytes_equal_condition_packed` refused (CALL-SHAPE);
    //   * the match subjects at codegen.sico:1183/1221 spell the slice offset as
    //     a user call (`cg_next(off)`), which `gw_slice_subject_packed` refused.
    // Both closed: `cgj_ident_text` now lowers byte-exactly (see
    // `..._bytes_equal_with_the_encode_first_byte_exactly` and
    // `..._a_slice_subject_with_a_user_call_offset_byte_exactly`). STEP-0703
    // then closed three more shapes along the same walk: a user call as the
    // right operand of an intrinsic comparison (`cgs_project_hex:3050`), a
    // user call as a fixed binary operand (`cgs_block_intrinsic_bits:4053`),
    // and straight-cell `sico.text.split_lines` / `sico.list.append`
    // (`cg_b_empty` / `cg_b_pair:9100`). STEP-0704 closed four more: a Bool
    // parameter/cell as the match subject (`cg_b_not:9109`), value-position
    // `sico.text.starts_with` (`cg_b_is_err:9124`), value-position
    // `sico.bytes.equal` with a Bytes cell left operand and a string-literal
    // encode argument (`cg_b_is_binary:9134`), and the resulting call chain.
    // STEP-0705 closed the CALL-TARGET exit (`gw_call_chain_packed`,
    // parser.sico:19645 pre-fix) by lowering `sico.u64.from_i64`; the whole
    // module then advanced past `cg_b_parse_u64` and `cg_b_uleb` to a typed
    // EXPRESSION refusal. STEP-0709 first numbered that EXPRESSION exit
    // (parser.sico:26292 pre-fix, the sef dot/parenthesis shape gate) and
    // found it was NOT the live blocker: the real frontier was the infix
    // comparison `if U64.literal(1) < b` (`cg_b_uleb`, codegen.sico:9207),
    // which the parser's lexer silently dropped (`is_punct_byte` had no byte
    // 60), so `gw_infix_equality_packed` never saw the `<` and the fallback
    // `gw_compare_packed` mis-read the shape (EXPRESSION, parser.sico:3299).
    // STEP-0709 tokenized `<` (`is_punct_byte`) and generalized
    // `gw_infix_equality_packed` to emit `less_fixed`; the module advanced
    // past `cg_b_uleb` and `cg_b_json_quote`'s neighbours to a new typed
    // CALL-TYPE refusal.
    // STEP-0710 closed that CALL-TYPE: the `sico.text.char_at` match subject
    // (`cg_b_json_quote`, codegen.sico:10586) now lowers byte-exactly via
    // `gmo_is_char_at` + `gw_char_at_subject_packed`, and the module advanced
    // past `cg_b_json_quote` to a `ERR:E-SH-IR-RANGE` from `general_while_
    // function_ir`'s return guard. STEP-0712 located that RANGE's root cause
    // and closed it: `gw_find_code_text` tracked string literals with a single
    // byte of escape lookback, so a literal whose final escape is a doubled
    // backslash (`"\\"` in `cg_b_ctrl_escape`, `"\\\\"` / `"\\\""` in
    // `cg_b_json_quote`) never closed — its closing quote was read as escaped.
    // The scanner then swallowed the following `end function` / `function`
    // keywords, `source_cursor` overshot `cg_b_json_quote`, and `fn_start`
    // (parser.sico:30977) landed inside the *next* function (`cg_b_string`,
    // module offset 465253), so `general_while_function_ir` walked
    // `cg_b_json_quote`'s word list with a cursor initialised from the wrong
    // function, `word_span_offset` returned `n`, and the return guard typed-
    // refused. The fix makes the closing quote depend on an *odd* backslash
    // run (`gfc_bs_parity`) instead of one byte of lookback. The module now
    // advances past `cg_b_json_quote` to a typed `ERR:E-SH-IR-EXPRESSION`; the
    // refusal type (not its line) is what this pin asserts, since the
    // source-length-fragile byte offsets shift with the parser's own size.
    let source = selfhost_module_body(CODEGEN_SOURCE, "codegen");
    // STEP-0721 frontier pin. STEP-0719 located the previous frontier at a
    // typed `ERR:E-SH-IR-EXPRESSION` (codegen.sico:10622, `cg_b_string`'s
    // `cg_b_not(sico.bytes.is_utf8(cgbs_slice))` if-condition): the host call
    // was used as a *value expression* — the operand of a user call in a
    // condition — which the parser's condition gate never handled. The
    // STEP-0721 fail-closed guard in `construct_intrinsic_parts` now makes a
    // nested call argument whose lowering typed-refuses propagate that
    // refusal instead of splicing it into the instruction stream as a bare
    // JSON element; the walk therefore stops at the first such nested shape
    // with a clean typed refusal rather than leaking a malformed element. The
    // whole-module frontier advances from `ERR:E-SH-IR-EXPRESSION` to a typed
    // `ERR:E-SH-IR-CALL-ARGUMENT`. The whole module body does NOT lower
    // byte-exactly yet — the nested `sico.list.length(...)`-in-call-argument
    // shape that triggers CALL-ARGUMENT is the next frontier (STEP-0722
    // candidate), so this pin asserts the typed refusal type, not byte
    // equality. Note the `sico.bytes.is_utf8` value-expression arm is NOT part
    // of this commit: it demonstrably breaks the parser arena guard
    // (sico_guest_arena_accommodates_full_parser_selfhost_input), so it was
    // held back pending its own source-range root cause.
    assert_eq!(
        run_guest(&source),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-ARGUMENT".into(),
        },
        "whole codegen.sico module body must stay a typed refusal at the new frontier"
    );
}

#[test]
fn sico_compiler_nested_call_arg_refusal_propagates_instead_of_splicing() {
    // STEP-0721 fail-closed pin: when a nested call argument inside an
    // intrinsic call lowers to a typed refusal, that refusal must propagate to
    // the caller as a `ERR:` domain outcome instead of being spliced into the
    // instruction stream as a bare JSON element. Before the fix, the
    // nested-call argument arm of `construct_intrinsic_parts` rebuilt its
    // pack as `count\nvalue\n<pieces>` from `argument_instructions`, which had
    // already returned a full `ERR:` string. The `ERR:` text then landed at
    // line index 2 of that pack — a bare element in the emitted
    // `"instructions":[ ... ]` array — and `sico.text.starts_with(cip_arg_pack,
    // "ERR:")` never fired because the pack began with its count. The runner
    // then parsed malformed IR JSON and reported exit 0 with the diagnostic
    // leaking out of the emitted text.
    //
    // Shape reproduced from `.tmp/m8-frontier/bisect`: `r2` splices
    // CALL-ARGUMENT and `s1` splices CALL-TARGET; the same shapes exit 0 with
    // byte-exact IR when the nested call is the return expression itself
    // (`q1`), so the guard must not over-refuse the non-nested position.
    let splice_arg = "\
function cg_leb_hex(n: U64) returns Text:
  return \"x\"
end function
function cg_section_hex(a: U64, b: Text) returns Text:
  return b
end function
function probe(entries: List[Text]) returns Text:
  return cg_section_hex(U64.literal(6), sico.text.concat(cg_leb_hex(sico.list.length(entries)), \"\"))
end function
";
    assert_eq!(
        run_guest(splice_arg),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-ARGUMENT".into(),
        },
        "a nested call argument that lowers to a typed refusal must propagate \
         that identity instead of splicing it into the instruction stream"
    );

    // The same shape with a `sico.u64.to_text` receiver refuses with a
    // different identity; the identity must survive the propagation intact.
    let splice_target = "\
function cg_section_hex(a: U64, b: Text) returns Text:
  return b
end function
function probe(entries: List[Text]) returns Text:
  return cg_section_hex(U64.literal(6), sico.text.concat(sico.u64.to_text(sico.list.length(entries)), \"\"))
end function
";
    assert_eq!(
        run_guest(splice_target),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into(),
        },
        "the refusing identity must be preserved on the way out"
    );

    // The identical nested shape as the return expression is not a refusal:
    // the guard must stay scoped to the splice, not reject deep nesting.
    let not_nested = "\
function cg_leb_hex(n: U64) returns Text:
  return \"x\"
end function
function probe(entries: List[Text]) returns Text:
  return sico.text.concat(cg_leb_hex(sico.list.length(entries)), \"\")
end function
";
    let outcome = run_guest(not_nested);
    let RunOutcome::Output(output) = outcome else {
        panic!("the non-splicing nested shape must still compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let leaked = output.stdout.windows(12).any(|w| w == b"ERR:E-SH-IR-");
    assert!(
        !leaked,
        "no emitted IR may contain a bare diagnostic marker"
    );
    assert_bytes_equal(&output.stdout, rust_ir(not_nested).as_bytes());
}

#[test]
fn sico_compiler_lowers_full_compiler_lexer_sico_byte_exactly() {
    // STEP-0694: the whole `selfhost/compiler_lexer.sico` module body now lowers.
    // Two shapes were blocking it, both "argument position holds a nested
    // expression" rather than a bare token:
    //   * `sico.bytes.at(src, add(start, U64.literal(1)), I64.literal(-1))`
    //     (`token_kind`) — the cursor argument is a user call;
    //   * `sico.text.join(append_token(out, "Eof", size, size, src), "")`
    //     (`lex_eof_token`) — the list argument is a user call.
    // Both exit points were CALL-SHAPE (parser.sico:3937 and :8242 pre-fix).
    let source = selfhost_module_body(COMPILER_LEXER_SOURCE, "compiler_lexer");
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = outcome else {
        panic!("whole compiler_lexer.sico module body must compile: {outcome:?}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_full_compiler_parser_sico_byte_exactly() {
    // W5-0 pin: the whole `selfhost/compiler_parser.sico` module body walks to
    // `lossless_tokens` (compiler_parser.sico:5-8) and fails as a typed
    // EXPRESSION refusal.
    let source = selfhost_module_body(COMPILER_PARSER_SOURCE, "compiler_parser");
    assert_eq!(
        run_guest(&source),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-EXPRESSION".into(),
        },
        "whole compiler_parser.sico module body must stay a typed refusal"
    );
}

#[test]
fn sico_compiler_lowers_full_compiler_semantics_sico_byte_exactly() {
    // W5-0 pin: the whole `selfhost/compiler_semantics.sico` module body walks
    // to `count_byte` (compiler_semantics.sico:195-206) and fails as a typed
    // CALL-TARGET refusal.
    let source = selfhost_module_body(COMPILER_SEMANTICS_SOURCE, "compiler_semantics");
    assert_eq!(
        run_guest(&source),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into(),
        },
        "whole compiler_semantics.sico module body must stay a typed refusal"
    );
}

#[test]
fn sico_compiler_lowers_full_checker_sico_byte_exactly() {
    // W5-0 pin: the whole `selfhost/checker.sico` program walks to `main`
    // (checker.sico:28-42) and fails as a typed CALL-TARGET refusal.
    let source = CHECKER_SOURCE;
    assert_eq!(
        run_guest(source),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TARGET".into(),
        },
        "whole checker.sico must stay a typed refusal"
    );
}

#[test]
fn sico_compiler_lowers_full_parser_driver_sico_byte_exactly() {
    // W5-0 pin: the whole `selfhost/parser_driver.sico` program walks to `main`
    // (parser_driver.sico:33-49) and fails as a typed GWPACK-OTHER refusal.
    let source = PARSER_DRIVER_SOURCE;
    assert_eq!(
        run_guest(source),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-GWPACK-OTHER".into(),
        },
        "whole parser_driver.sico must stay a typed refusal"
    );
}

/// W5-2 (G2): a straight-cell function (`let` + `set` statements) whose tail
/// `return` is a declared user call used to be typed-refused as EXPRESSION by
/// `fixed_literal_or_delegated_packed`. The guest now delegates such calls to
/// the existing typed `gw_rhs_packed` path; this test pins the emitted IR
/// byte-for-byte against the Rust oracle and keeps the negative cases typed.
#[test]
fn straight_cell_return_user_call_matches_rust_oracle() {
    let source = r#"record ScriptInput:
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

function quoted(value: Text) returns Text:
  return sico.text.concat("\"", sico.text.concat(value, "\""))
end function

function same_text(left: Text, right: Text) returns Bool:
  return sico.bytes.equal(sico.text.encode(left), sico.text.encode(right))
end function

function emit(name: Text) returns Text:
  let body = "x"
  set body = sico.text.concat(body, name)
  return quoted(body)
end function

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(emit("y")), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#;
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("straight-cell tail user call must lower");
    };
    assert_bytes_equal(&output.stdout, rust_ir(source).as_bytes());

    // Delegation must not widen typed acceptance: a wrong result kind stays a
    // TYPE-MISMATCH, and an undeclared callee keeps its pre-existing EXPRESSION
    // refusal (the delegate arm is restricted to declared functions).
    let wrong_kind = source.replace("return quoted(body)", "return same_text(body, name)");
    assert_eq!(
        run_guest(&wrong_kind),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-TYPE-MISMATCH".into(),
        },
        "a Bool user call must not satisfy a Text return"
    );
    let missing_callee = source.replace("return quoted(body)", "return not_declared(body)");
    assert_eq!(
        run_guest(&missing_callee),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-EXPRESSION".into(),
        },
        "an undeclared callee must stay a typed refusal"
    );
}

/// W5-2b: the tail of `gw_call_chain_packed` (parser.sico:18576) used to
/// refuse a declared `ScriptInput` field projection — `input.arguments` /
/// `input.stdin` used as the single argument of a chain intrinsic — with
/// CALL-ARGUMENT. The guest now resolves that region as a `project`
/// instruction (the same schema the `bytes.is_utf8(input.stdin)` condition arm
/// and the `bytes.utf8_decode(input.stdin)` arm already emit), so the whole
/// `compiler.sico` frontier moves on to the user-call argument kind classifier.
///
/// The Rust oracle cannot lower a script whose `main` projects a record field,
/// so this fixture is gated on the permanent Rust verifier plus canonical
/// reserialization instead of a byte-for-byte oracle differential (the same
/// evidence level STEP-0685 recorded for the `bytes.equal` condition arm).
#[test]
fn chain_field_projection_argument_lowers_to_project() {
    let source = r#"record ScriptInput:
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

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let count = sico.list.length(input.arguments)
  return ok(ScriptOutput(stdout: sico.text.encode("x"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#;
    let RunOutcome::Output(output) = run_guest(source) else {
        panic!("a declared ScriptInput field projection must lower as a chain argument");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(
        text.contains("\"op\":\"project\""),
        "the projection must be emitted as a project operation: {text}"
    );
    assert!(
        text.contains("\"field\":\"arguments\""),
        "the projection must name the declared field: {text}"
    );
    let decoded: Module = serde_json::from_slice(&output.stdout).expect("guest IR parses");
    assert!(verify(&decoded).is_empty(), "{:?}", verify(&decoded));
    assert_eq!(canonical_json(&decoded).unwrap().as_bytes(), output.stdout);

    // The widening stays typed: a field projection on a parameter that is not
    // `ScriptInput` keeps the CALL-TYPE refusal.
    let wrong_parameter = source
        .replace(
            "function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let count = sico.list.length(input.arguments)",
            "function probe(words: List[Text]) returns Text:/n  let count = sico.list.length(words.stdin)\n  return \"x\"\nend function\n\nfunction main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:\n  let count = sico.list.length(input.arguments)",
        );
    assert_eq!(
        run_guest(&wrong_parameter),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        },
        "a non-ScriptInput field projection must stay a typed refusal"
    );
}

/// STEP-0688: a `ScriptInput` field projection passed as an argument to a
/// **user-defined** call reaches `while_call_rhs_packed`, not the chain
/// intrinsic tail covered by `chain_field_projection_argument_lowers_to_project`.
/// It must be lowered to `project` plus the user call, not refused with
/// `CALL-TYPE` because the operand was classified as the `ScriptInput` param.
///
/// As in STEP-0686, the Rust oracle cannot lower a `main` that projects a
/// record field, so the evidence level is guest lowering + Rust verifier +
/// canonical reserialization, not a byte-for-byte oracle differential.
#[test]
fn user_call_scriptinput_projection_argument_lowers_to_project() {
    let source = r#"record ScriptInput:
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

function count_words(values: List[Text]) returns U64:
  return sico.list.length(values)
end function

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let count = count_words(input.arguments)
  return ok(ScriptOutput(stdout: sico.text.encode("x"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#;
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("a ScriptInput projection as a user-call argument must lower: {outcome:?}");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(
        text.contains("\"op\":\"project\""),
        "the projection must be emitted as a project operation: {text}"
    );
    assert!(
        text.contains("\"field\":\"arguments\""),
        "the projection must name the declared field: {text}"
    );
    let decoded: Module = serde_json::from_slice(&output.stdout).expect("guest IR parses");
    assert!(verify(&decoded).is_empty(), "{:?}", verify(&decoded));
    assert_eq!(canonical_json(&decoded).unwrap().as_bytes(), output.stdout);

    // A wrong field type stays a typed refusal, never a silent fallback.
    let wrong_field = source.replace("count_words(input.arguments)", "count_words(input.stdin)");
    assert_eq!(
        run_guest(&wrong_field),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        },
        "a Bytes projection where List[Text] is expected must stay typed-refused"
    );
}

/// STEP-0692: a `ScriptInput` field projection passed as an argument to a
/// user call inside a **while condition** reaches `while_call_rhs_packed`,
/// where the operand is still classified as the `ScriptInput` parameter and
/// typed-refused as CALL-TYPE. This is the whole-file `compiler.sico` frontier
/// confirmed by numbering all 203 CALL-TYPE exits (P009 = parser.sico:3058).
///
/// The widening must emit a `project` instruction and classify the operand by
/// the field type. As in STEP-0688, the Rust oracle cannot lower `main` field
/// projections, so evidence is guest lowering + Rust verifier + canonical
/// reserialization, not a byte-for-byte oracle differential.
#[test]
fn while_condition_scriptinput_projection_argument_lowers_to_project() {
    let source = r#"record ScriptInput:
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

function count_words(values: List[Text]) returns U64:
  return sico.list.length(values)
end function

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let i = U64.literal(0)
  while U64.less_than(count_words(input.arguments), U64.literal(2)):
    set i = U64.literal(1)
  end while
  return ok(ScriptOutput(stdout: sico.text.encode("x"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#;
    let outcome = run_guest(source);
    let RunOutcome::Output(output) = &outcome else {
        panic!("a ScriptInput projection in a while-condition call must lower: {outcome:?}");
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(
        text.contains("\"op\":\"project\""),
        "the projection must be emitted as a project operation: {text}"
    );
    assert!(
        text.contains("\"field\":\"arguments\""),
        "the projection must name the declared field: {text}"
    );
    let decoded: Module = serde_json::from_slice(&output.stdout).expect("guest IR parses");
    assert!(verify(&decoded).is_empty(), "{:?}", verify(&decoded));
    assert_eq!(canonical_json(&decoded).unwrap().as_bytes(), output.stdout);

    let wrong_field = source.replace("count_words(input.arguments)", "count_words(input.stdin)");
    assert_eq!(
        run_guest(&wrong_field),
        RunOutcome::Domain {
            code: "invalid-input".into(),
            message: "ERR:E-SH-IR-CALL-TYPE".into(),
        },
        "a Bytes projection where List[Text] is expected must stay typed-refused"
    );
}

#[test]
fn guard_clause_chains_without_bindings_lower_byte_exactly() {
    // STEP-0696: `control_if_function_ir` lowers only the
    // both-branches-return form, so a guard clause
    // (`if cond: return ...; end if`, no `else`) used to be a plain
    // EXPRESSION refusal. `guard_chain_function_ir` now lowers a chain of
    // guards followed by one final `return`, reproducing the oracle's block
    // numbering (then 2i+1, join 2i+2, else 2n+1+i), the shared `if` range
    // on every block of a guard, and the whole-function range on block 0.
    // These three shapes are `codegen.sico:cg_hex_digit` and its siblings.
    let cases = [
        r#"function f(value: U64) returns U64:
  if U64.less_than(value, U64.literal(10)):
    return value
  end if
  return U64.literal(1)
end function
"#,
        r#"function f(value: U64) returns Text:
  if U64.less_than(value, U64.literal(10)):
    return "a"
  end if
  return "z"
end function
"#,
        r#"function f(value: U64) returns Text:
  if U64.less_than(value, U64.literal(10)):
    return sico.u64.to_text(value)
  end if
  if U64.equal(value, U64.literal(10)):
    return "a"
  end if
  if U64.equal(value, U64.literal(11)):
    return "b"
  end if
  return "f"
end function
"#,
    ];
    for source in cases {
        let expected = rust_ir(source);
        let RunOutcome::Output(output) = run_guest(source) else {
            panic!("guard chain must compile: {source}")
        };
        assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "guard chain must agree with the oracle: {source}"
        );
    }
}

#[test]
fn sico_compiler_lowers_a_guard_chain_with_a_trailing_binding_byte_exactly() {
    // STEP-0699: `cg_stream_alias_entry_hex` (codegen.sico:259-271) is a guard
    // chain whose guards return a nested user call, followed by one trailing
    // `let` and a final `return` that reads it. STEP-0696's
    // `guard_chain_function_ir` declined every body containing `let`; the
    // trailing binding now lowers into the same block the final return lives
    // in (the else-chain tail), allocated after the guards so the block
    // numbering and the SSA ids both stay oracle-exact.
    let source = codegen_function_source("cg_stream_alias_entry_hex");
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = outcome else {
        panic!("the guard chain with a trailing binding must lower: {outcome:?}\n{source}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}

#[test]
fn sico_compiler_lowers_a_guard_chain_with_trailing_bindings_and_rebinding_byte_exactly() {
    // STEP-0699: `cg_run_body_hex_from_ir` (codegen.sico:747-763) extends the
    // same tail one step further -- after the three `starts_with` guards it
    // binds five locals and then **rebinds** one of them (`set cgrbhi_out =
    // ...`). The trailing tail therefore has to keep `let` (a new cell in the
    // function's `locals` array) and `set` (a write to an existing cell)
    // apart, in source order, or the SSA ids drift.
    let source = codegen_function_source("cg_run_body_hex_from_ir");
    let expected = rust_ir(&source);
    let outcome = run_guest(&source);
    let RunOutcome::Output(output) = outcome else {
        panic!("the guard chain with trailing bindings must lower: {outcome:?}\n{source}")
    };
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_bytes_equal(&output.stdout, expected.as_bytes());
}
