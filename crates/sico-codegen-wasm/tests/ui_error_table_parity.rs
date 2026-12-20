//! Black-box acceptance tests for `sico:script/ui` error-text table parity
//! across `ui@1.0.0` (`V1_0` = 6), `ui@1.1.0` (`V1_1` = 8), and `ui@2.0.0`
//! (`V2_0` = 11), verifying both Component WIT declarations, Core Wasm data
//! segments, and Core Wasm discriminant bounds checks (`< table_len` instead of
//! trapping `unreachable` on `ui@2.0.0` `out-of-range` / `text-too-long` /
//! `wrong-role` / `closed-overlay`).

use sico_codegen_wasm::compile_script_program;
use sico_ir::lower_core;
use sico_source::{SourceFile, SourceId};
use wasmparser::{
    ComponentAlias, ComponentDefinedType, ComponentExternalKind, ComponentType, ComponentTypeRef,
    InstanceTypeDeclaration, Operator, Parser, Payload, Validator,
};

const V1_0_ERRORS: &[&str] = &[
    "unknown-handle",
    "wrong-parent-kind",
    "limit",
    "no-window",
    "event-overflow",
    "authority-denied",
];

const V1_1_ERRORS: &[&str] = &[
    "unknown-handle",
    "wrong-parent-kind",
    "limit",
    "no-window",
    "event-overflow",
    "authority-denied",
    "not-enabled",
    "wrong-role",
];

const V2_0_ERRORS: &[&str] = &[
    "unknown-handle",
    "wrong-parent-kind",
    "limit",
    "no-window",
    "event-overflow",
    "authority-denied",
    "not-enabled",
    "out-of-range",
    "text-too-long",
    "wrong-role",
    "closed-overlay",
];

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
function ok_out(msg: Text) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(msg), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))
end function
function err_out(msg: Text) returns Result[ScriptOutput, ScriptError]:
  return error(ScriptError(code: ScriptErrorCode.DomainError, message: msg))
end function
";

const SOURCE_V1_0: &str = "\
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.ui.window(\"v1\", I64.literal(320), I64.literal(160)):
    case ok(_):
      return ok_out(\"ok\")
    case error(name):
      return err_out(name)
  end match
end function
";

const SOURCE_V1_1: &str = "\
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.ui.window(\"v1.1\", I64.literal(320), I64.literal(160)):
    case ok(win):
      match sico.ui.set_focus(win):
        case ok(_):
          return ok_out(\"ok\")
        case error(name):
          return err_out(name)
      end match
    case error(name):
      return err_out(name)
  end match
end function
";

const SOURCE_V2_0: &str = "\
function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.ui.window(\"v2\", I64.literal(480), I64.literal(320)):
    case ok(win):
      match sico.ui.slider(win, I64.literal(0), I64.literal(10), I64.literal(5)):
        case ok(slider):
          match sico.ui.set_value(slider, I64.literal(99)):
            case ok(_):
              match sico.ui.text_input(win, \"placeholder\"):
                case ok(input_box):
                  match sico.ui.set_text(input_box, \"hello\"):
                    case ok(_):
                      return ok_out(\"ok\")
                    case error(name):
                      return err_out(name)
                  end match
                case error(name):
                  return err_out(name)
              end match
            case error(name):
              return err_out(name)
          end match
        case error(name):
          return err_out(name)
      end match
    case error(name):
      return err_out(name)
  end match
end function
";

struct VersionCase {
    label: &'static str,
    interface: &'static str,
    body: &'static str,
    expected_errors: &'static [&'static str],
    forbidden_errors: &'static [&'static str],
    expected_bound_checks: usize,
}

const CASES: &[VersionCase] = &[
    VersionCase {
        label: "v1_0",
        interface: "sico:script/ui@1.0.0",
        body: SOURCE_V1_0,
        expected_errors: V1_0_ERRORS,
        forbidden_errors: &[
            "not-enabled",
            "wrong-role",
            "out-of-range",
            "text-too-long",
            "closed-overlay",
        ],
        expected_bound_checks: 1,
    },
    VersionCase {
        label: "v1_1",
        interface: "sico:script/ui@1.1.0",
        body: SOURCE_V1_1,
        expected_errors: V1_1_ERRORS,
        forbidden_errors: &["out-of-range", "text-too-long", "closed-overlay"],
        expected_bound_checks: 2,
    },
    VersionCase {
        label: "v2_0",
        interface: "sico:script/ui@2.0.0",
        body: SOURCE_V2_0,
        expected_errors: V2_0_ERRORS,
        forbidden_errors: &[],
        expected_bound_checks: 5,
    },
];

fn compile_source_to_component(label: &str, body: &str) -> Vec<u8> {
    let full = format!("{SCRIPT_PRELUDE}{body}");
    let source = SourceFile::from_text(SourceId::new(0), format!("{label}.sico"), full)
        .expect("source builds");
    let mut module = lower_core(&source).expect("IR lowers");
    for function in &mut module.functions {
        if function.name == "main" {
            "run".clone_into(&mut function.name);
        }
    }
    let bytes = compile_script_program(&module).expect("script component compiles");
    Validator::new()
        .validate_all(&bytes)
        .expect("compiled component passes wasmparser validation");
    bytes
}

struct ParsedComponentInfo {
    imported_ui_interfaces: Vec<(String, Vec<String>)>,
    core_data_bytes: Vec<u8>,
    ui_error_bounds: Vec<i32>,
}

fn inspect_component(bytes: &[u8]) -> ParsedComponentInfo {
    let mut component_types: Vec<Option<ComponentType<'_>>> = Vec::new();
    let mut imported_ui_interfaces = Vec::new();
    let mut core_data_bytes = Vec::new();
    let mut ui_error_bounds = Vec::new();

    for payload in Parser::new(0).parse_all(bytes) {
        let payload = payload.expect("valid wasm payload");
        match payload {
            Payload::ComponentTypeSection(reader) => {
                for ty in reader {
                    component_types.push(Some(ty.expect("valid component type")));
                }
            }
            Payload::ComponentAliasSection(reader) => {
                for alias in reader {
                    let alias = alias.expect("valid component alias");
                    match alias {
                        ComponentAlias::InstanceExport {
                            kind: ComponentExternalKind::Type,
                            ..
                        }
                        | ComponentAlias::Outer {
                            kind: wasmparser::ComponentOuterAliasKind::Type,
                            ..
                        } => {
                            component_types.push(None);
                        }
                        _ => {}
                    }
                }
            }
            Payload::ComponentImportSection(reader) => {
                for import in reader {
                    let import = import.expect("valid component import");
                    let name = import.name.name;
                    match import.ty {
                        ComponentTypeRef::Type(_) => {
                            component_types.push(None);
                        }
                        ComponentTypeRef::Instance(type_idx)
                            if name.starts_with("sico:script/ui@") =>
                        {
                            let ty = component_types
                                .get(type_idx as usize)
                                .and_then(Option::as_ref)
                                .expect("instance type index in range");
                            let cases = extract_ui_error_enum(ty);
                            imported_ui_interfaces.push((name.to_owned(), cases));
                        }
                        _ => {}
                    }
                }
            }
            Payload::DataSection(reader) => {
                for data in reader {
                    let data = data.expect("valid data segment");
                    core_data_bytes.extend_from_slice(data.data);
                }
            }
            Payload::CodeSectionEntry(body) => {
                let ops = body
                    .get_operators_reader()
                    .expect("operators reader")
                    .into_iter()
                    .collect::<Result<Vec<_>, _>>()
                    .expect("valid core operators");
                for window in ops.windows(9) {
                    if let [
                        Operator::Select,
                        Operator::LocalSet {
                            local_index: set_idx,
                        },
                        Operator::LocalGet {
                            local_index: get_idx,
                        },
                        Operator::I32Const { value },
                        Operator::I32GeU,
                        Operator::If { .. },
                        Operator::Unreachable,
                        Operator::End,
                        _,
                    ] = window
                        && set_idx == get_idx
                    {
                        ui_error_bounds.push(*value);
                    }
                }
            }
            _ => {}
        }
    }

    ParsedComponentInfo {
        imported_ui_interfaces,
        core_data_bytes,
        ui_error_bounds,
    }
}

fn extract_ui_error_enum(ty: &ComponentType<'_>) -> Vec<String> {
    let ComponentType::Instance(decls) = ty else {
        panic!("expected instance type for ui import");
    };
    let mut local_types: Vec<Option<Vec<String>>> = Vec::new();
    for decl in decls {
        match decl {
            InstanceTypeDeclaration::Type(ComponentType::Defined(ComponentDefinedType::Enum(
                cases,
            ))) => {
                local_types.push(Some(cases.iter().map(|case| (*case).to_owned()).collect()));
            }
            InstanceTypeDeclaration::Type(_) => local_types.push(None),
            InstanceTypeDeclaration::Export {
                name,
                ty: ComponentTypeRef::Type(_),
            } => {
                if name.name == "ui-error"
                    && let Some(Some(cases)) = local_types.iter().rev().flatten().next().map(Some)
                {
                    return cases.clone();
                }
            }
            _ => {}
        }
    }
    local_types
        .into_iter()
        .flatten()
        .find(|cases| cases.first().map(String::as_str) == Some("unknown-handle"))
        .expect("ui-error enum cases present in instance type")
}

#[test]
fn ui_error_table_lengths_and_bounds_match_wit_version() {
    assert_eq!(V1_0_ERRORS.len(), 6);
    assert_eq!(V1_1_ERRORS.len(), 8);
    assert_eq!(V2_0_ERRORS.len(), 11);

    for case in CASES {
        let component = compile_source_to_component(case.label, case.body);
        let info = inspect_component(&component);

        // 1. Component WIT import parity.
        assert_eq!(
            info.imported_ui_interfaces.len(),
            1,
            "{}: expected exactly 1 ui import",
            case.label
        );
        let (iface, cases) = &info.imported_ui_interfaces[0];
        assert_eq!(iface, case.interface, "{}: interface mismatch", case.label);
        let expected_vec: Vec<String> = case
            .expected_errors
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(
            cases, &expected_vec,
            "{}: WIT ui-error enum table length/order mismatch",
            case.label
        );

        // 2. Core Wasm data-segment error-text table parity.
        let data_text = String::from_utf8_lossy(&info.core_data_bytes);
        for err_text in case.expected_errors {
            assert!(
                data_text.contains(err_text),
                "{}: missing expected error string `{err_text}` in core data segment",
                case.label
            );
        }
        for forbidden in case.forbidden_errors {
            assert!(
                !data_text.contains(forbidden),
                "{}: unexpected higher-version error string `{forbidden}` in core data segment",
                case.label
            );
        }

        // 3. Core Wasm discriminant bounds-check parity: every UI call must
        //    check `< expected_errors.len()`, never hardcoded `8`.
        assert_eq!(
            info.ui_error_bounds.len(),
            case.expected_bound_checks,
            "{}: expected {} UI call bounds checks, found {:?}",
            case.label,
            case.expected_bound_checks,
            info.ui_error_bounds
        );
        let expected_len = i32::try_from(case.expected_errors.len()).unwrap();
        assert!(
            info.ui_error_bounds
                .iter()
                .all(|&bound| bound == expected_len),
            "{}: UI error bounds check emitted {:?}, expected all == {expected_len}",
            case.label,
            info.ui_error_bounds
        );
    }
}

#[test]
fn ui_v2_out_of_range_and_text_too_long_discriminants_pass_bounds_check() {
    let component = compile_source_to_component("v2_0_errors", SOURCE_V2_0);
    let info = inspect_component(&component);
    let out_of_range_disc = i32::try_from(
        V2_0_ERRORS
            .iter()
            .position(|&e| e == "out-of-range")
            .expect("out-of-range index"),
    )
    .unwrap();
    let text_too_long_disc = i32::try_from(
        V2_0_ERRORS
            .iter()
            .position(|&e| e == "text-too-long")
            .expect("text-too-long index"),
    )
    .unwrap();
    assert_eq!(out_of_range_disc, 7);
    assert_eq!(text_too_long_disc, 8);

    assert_eq!(info.ui_error_bounds.len(), 5);
    for (call_idx, &bound) in info.ui_error_bounds.iter().enumerate() {
        assert!(
            out_of_range_disc < bound && text_too_long_disc < bound,
            "ui@2.0.0 call #{call_idx} bound={bound} would trap `unreachable` on out-of-range ({out_of_range_disc}) or text-too-long ({text_too_long_disc}) instead of returning typed Err text"
        );
    }
}
