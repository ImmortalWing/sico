//! Module and interface resolution plus model construction.

use std::collections::BTreeMap;

use sico_hir::{HirId, HirToken, Line, LineKind, Module, lower};
use sico_lexer::TokenKind;
use sico_parser::DeclarationKind;
use sico_source::{SourceFile, TextRange};

use super::checker::{
    analyze_function, matching_close, push_diagnostic, split_top_level, top_level_kind,
};
use super::diagnostics::{
    Analysis, AnalyzeError, FactId, SemanticDiagnostic, SemanticFact, SemanticFactKind,
};
use super::types::{
    CapabilityMethod, FieldDefinition, FunctionDefinition, ImportedFunction, Invariant, Model,
    ModelInterface, PackageInterface, Parameter, ResourceMethod, Type, TypeDefinition,
    VariantDefinition,
};

/// Performs the implemented M2 checks over a successful HIR module.
///
/// # Errors
///
/// Returns [`AnalyzeError`] when lexical/parser errors prevent HIR lowering.
pub fn analyze(source: &SourceFile) -> Result<Analysis, AnalyzeError> {
    analyze_with_modules(source, &BTreeMap::new())
}

/// RFC-0039 §2.2 (STEP-0144): analysis with the module-import surface
/// injected, so qualified `module.item` calls resolve and type-check at
/// check time. [`analyze`] is this with an empty surface.
///
/// # Errors
///
/// Same contract as [`analyze`].
pub fn analyze_with_modules(
    source: &SourceFile,
    modules: &BTreeMap<String, BTreeMap<String, ImportedFunction>>,
) -> Result<Analysis, AnalyzeError> {
    analyze_with_interfaces(source, modules, &BTreeMap::new())
}

/// RFC-0039 §2.3/§2.4 (STEP-0147): analysis with the module-import surface
/// and the resolved package surfaces injected. Package functions bind
/// qualified `<package>.<function>` calls exactly like module imports;
/// the interfaces the file declares are registered on the model and —
/// when versioned — value-set checked.
///
/// # Errors
///
/// Same contract as [`analyze`].
pub fn analyze_with_interfaces(
    source: &SourceFile,
    modules: &BTreeMap<String, BTreeMap<String, ImportedFunction>>,
    packages: &BTreeMap<String, PackageInterface>,
) -> Result<Analysis, AnalyzeError> {
    let module = lower(source).map_err(AnalyzeError::Lower)?;
    let mut diagnostics = Vec::new();
    let (mut model, mut facts) = build_model(&module, &mut diagnostics);
    for (module_name, functions) in modules {
        for (name, imported) in functions {
            model
                .imported_functions
                .insert(format!("{module_name}.{name}"), imported.clone());
        }
    }
    for (package_name, package) in packages {
        for (name, imported) in &package.functions {
            model
                .imported_functions
                .insert(format!("{package_name}.{name}"), imported.clone());
        }
    }
    for function in model.functions.values() {
        analyze_function(
            function,
            &model,
            &mut diagnostics,
            &mut facts,
            source.text(),
        );
    }
    diagnostics.sort_by_key(|diagnostic| (diagnostic.range.start(), diagnostic.code));
    facts.sort_by_key(|fact| fact.id);
    Ok(Analysis { diagnostics, facts })
}

/// RFC-0039 §2.2 (STEP-0144): the top-level functions one module file
/// exports, keyed by name, for qualified cross-module call resolution.
/// The source must parse (the CLI link pass guarantees it); a failed
/// lowering yields an empty surface.
/// RFC-0039 §2.4 (STEP-0147): the user WIT interfaces one file declares,
/// keyed by interface name, for package-expose validation. The source must
/// parse (the CLI link pass guarantees it); a failed lowering yields an
/// empty map.
#[must_use]
pub fn declared_interfaces(source: &SourceFile) -> BTreeMap<String, ModelInterface> {
    let Ok(module) = lower(source) else {
        return BTreeMap::new();
    };
    let (model, _facts) = build_model(&module, &mut Vec::new());
    model
        .interfaces
        .into_iter()
        .filter(|(_, interface)| interface.version.is_some())
        .collect()
}

#[must_use]
pub fn exported_functions(source: &SourceFile) -> BTreeMap<String, ImportedFunction> {
    let Ok(module) = lower(source) else {
        return BTreeMap::new();
    };
    module
        .declarations
        .iter()
        .filter(|declaration| declaration.kind == DeclarationKind::Function)
        .filter_map(|declaration| {
            parse_function(declaration).map(|function| {
                (
                    function.name.clone(),
                    ImportedFunction {
                        parameters: function.parameters.iter().map(|p| p.ty.clone()).collect(),
                        returns: function.returns.clone(),
                        is_async: function.is_async,
                    },
                )
            })
        })
        .collect()
}

#[allow(clippy::too_many_lines)] // the model construction is one coherent table
pub(crate) fn build_model(
    module: &Module,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> (Model, Vec<SemanticFact>) {
    let mut model = Model::default();
    let mut facts = Vec::new();
    let mut export_prefixed: Vec<(String, TextRange)> = Vec::new();
    for declaration in &module.declarations {
        match declaration.kind {
            DeclarationKind::Newtype => {
                let tokens = &declaration.lines[0].tokens;
                let base = tokens
                    .iter()
                    .position(|token| token.kind == TokenKind::From)
                    .map_or(Type::Unknown, |index| parse_type(&tokens[index + 1..]));
                model
                    .types
                    .insert(declaration.name.clone(), TypeDefinition::Newtype { base });
                push_type_fact(declaration, &mut facts);
            }
            DeclarationKind::Record => {
                let mut fields = BTreeMap::new();
                let mut invariant = None;
                for line in &declaration.lines {
                    // RFC-0047 D1 (STEP-0271): the script-profile surface
                    // uses bare `name: Type` field lines; the pre-existing
                    // component/WIT surface uses `field name: Type`. Both
                    // collect into the same nominal record; a bare line is
                    // an Expression-classified `Identifier : Type…` shape.
                    let bare_field = line.kind == LineKind::Expression
                        && line.tokens.len() >= 3
                        && line.tokens[0].kind == TokenKind::Identifier
                        && line.tokens[1].kind == TokenKind::Colon;
                    if line.kind == LineKind::Field && line.tokens.len() >= 4 {
                        let name = line.tokens[1].text.clone();
                        let ty = parse_type(&line.tokens[3..]);
                        fields.insert(
                            name.clone(),
                            FieldDefinition {
                                ty: ty.clone(),
                                range: line.range,
                            },
                        );
                        facts.push(SemanticFact {
                            id: FactId {
                                node: line.id,
                                slot: 0,
                            },
                            kind: SemanticFactKind::Field,
                            name: format!("{}.{}", declaration.name, name),
                            ty: Some(ty),
                            range: line.range,
                        });
                    } else if bare_field {
                        let name = line.tokens[0].text.clone();
                        let ty = parse_type(&line.tokens[2..]);
                        fields.insert(
                            name.clone(),
                            FieldDefinition {
                                ty: ty.clone(),
                                range: line.range,
                            },
                        );
                        facts.push(SemanticFact {
                            id: FactId {
                                node: line.id,
                                slot: 0,
                            },
                            kind: SemanticFactKind::Field,
                            name: format!("{}.{}", declaration.name, name),
                            ty: Some(ty),
                            range: line.range,
                        });
                    } else if line.kind == LineKind::Invariant {
                        invariant = parse_invariant(&line.tokens);
                    }
                }
                // RFC-0047 EC-1: an empty record declaration is a typed
                // refusal (E2022), never a vacuous type.
                if fields.is_empty() {
                    push_diagnostic(
                        diagnostics,
                        "E2022",
                        "EMPTY_RECORD",
                        format!("record {} declares no fields", declaration.name),
                        [("record", declaration.name.as_str())],
                        declaration.range,
                    );
                }
                model.types.insert(
                    declaration.name.clone(),
                    TypeDefinition::Record { fields, invariant },
                );
                push_type_fact(declaration, &mut facts);
            }
            DeclarationKind::Enum => {
                let variants = build_enum_variants(declaration, &mut facts);
                model
                    .types
                    .insert(declaration.name.clone(), TypeDefinition::Enum { variants });
                push_type_fact(declaration, &mut facts);
            }
            DeclarationKind::Resource => {
                let methods = build_resource_methods(declaration);
                model.types.insert(
                    declaration.name.clone(),
                    TypeDefinition::Resource { methods },
                );
                push_type_fact(declaration, &mut facts);
            }
            DeclarationKind::Capability => {
                model.capabilities.insert(
                    declaration.name.clone(),
                    build_capability_methods(declaration),
                );
            }
            DeclarationKind::Function => {
                // RFC-0039 §2.5 D1 (STEP-0147, implementation refinement):
                // `export function` has no v0 meaning — the Script `run`
                // export is the only export. The refusal fires only for
                // script-profile programs (those defining the `main`
                // entry); the M2-era boundary-style oracles use the same
                // prefix without a `main` and stay accepted per corpus.
                if declaration
                    .lines
                    .first()
                    .and_then(|line| line.tokens.first())
                    .is_some_and(|token| token.kind == TokenKind::Export)
                {
                    export_prefixed.push((declaration.name.clone(), declaration.range));
                }
                insert_function_definition(declaration, &mut model, &mut facts);
            }
            // RFC-0039 §2.4 (STEP-0147): interfaces are registered with
            // their shape. A versioned interface is the boundary surface —
            // its functions are value-set checked with typed refusals. The
            // version-less corpus form is registered without a boundary
            // meaning, replacing the former silent drop with a declared
            // classification. `module`/`use` carry no per-file semantics —
            // the CLI link pass verifies them across the assembled set.
            DeclarationKind::Interface => {
                let version = match &declaration.detail {
                    sico_parser::DeclarationDetail::InterfaceVersion(version) => Some(*version),
                    _ => None,
                };
                let mut functions = BTreeMap::new();
                for (name, imported, line_range) in build_interface_functions(declaration) {
                    if version.is_some()
                        && let Some(offender) = interface_value_offender(&imported)
                    {
                        push_diagnostic(
                            diagnostics,
                            "E8017",
                            "WIT_UNSUPPORTED_TYPE",
                            format!(
                                "interface {} function {name}: {offender} is outside the v0 user-WIT value set",
                                declaration.name
                            ),
                            [],
                            line_range,
                        );
                    }
                    functions.insert(name, imported);
                }
                model.interfaces.insert(
                    declaration.name.clone(),
                    ModelInterface { version, functions },
                );
            }
            DeclarationKind::Module | DeclarationKind::Use => {}
        }
    }
    // D1 refusal, scoped to script-profile programs (those with `main`).
    if model.functions.contains_key("main") {
        for (name, range) in &export_prefixed {
            push_diagnostic(
                diagnostics,
                "E8019",
                "EXPORT_USER_INTERFACE",
                format!(
                    "function {name} carries an export prefix; user-interface exports are refused in v0"
                ),
                [],
                *range,
            );
        }
    }
    model.uses_ui_1_1 = module_uses_ui_1_1(module);
    model.uses_ui_2_0 = module_uses_ui_2_0(module);
    (model, facts)
}

fn module_uses_ui_2_0(module: &sico_hir::Module) -> bool {
    module
        .declarations
        .iter()
        .filter(|declaration| declaration.kind == DeclarationKind::Function)
        .flat_map(|declaration| &declaration.lines)
        .any(|line| {
            line.tokens.windows(5).any(|w| {
                w[0].text == "sico"
                    && w[1].text == "."
                    && w[2].text == "ui"
                    && w[3].text == "."
                    && matches!(
                        w[4].text.as_str(),
                        "card"
                            | "divider"
                            | "checkbox"
                            | "toggle"
                            | "slider"
                            | "text_input"
                            | "scroll"
                            | "tabs"
                            | "set_checked"
                            | "set_value"
                            | "set_scroll_offset"
                            | "set_active_tab"
                    )
            })
        })
}

fn module_uses_ui_1_1(module: &sico_hir::Module) -> bool {
    module
        .declarations
        .iter()
        .filter(|declaration| declaration.kind == DeclarationKind::Function)
        .flat_map(|declaration| &declaration.lines)
        .any(|line| {
            line.tokens.windows(5).any(|w| {
                w[0].text == "sico"
                    && w[1].text == "."
                    && w[2].text == "ui"
                    && w[3].text == "."
                    && matches!(
                        w[4].text.as_str(),
                        "button_role"
                            | "set_enabled"
                            | "set_focus"
                            | "wait_event"
                            | "card"
                            | "divider"
                            | "checkbox"
                            | "toggle"
                            | "slider"
                            | "text_input"
                            | "scroll"
                            | "tabs"
                            | "set_checked"
                            | "set_value"
                            | "set_scroll_offset"
                            | "set_active_tab"
                    )
            })
        })
}

pub(crate) fn insert_function_definition(
    declaration: &sico_hir::Declaration,
    model: &mut Model,
    facts: &mut Vec<SemanticFact>,
) {
    let Some(function) = parse_function(declaration) else {
        return;
    };
    facts.push(SemanticFact {
        id: FactId {
            node: declaration.id,
            slot: 0,
        },
        kind: SemanticFactKind::Function,
        name: function.name.clone(),
        ty: Some(function.returns.clone()),
        range: function.range,
    });
    for (index, parameter) in function.parameters.iter().enumerate() {
        facts.push(SemanticFact {
            id: FactId {
                node: declaration.id,
                slot: u16::try_from(index + 1).expect("parameter count is bounded"),
            },
            kind: SemanticFactKind::Parameter,
            name: format!("{}.{}", function.name, parameter.name),
            ty: Some(parameter.ty.clone()),
            range: parameter.range,
        });
    }
    model.functions.insert(function.name.clone(), function);
}

pub(crate) fn push_type_fact(declaration: &sico_hir::Declaration, facts: &mut Vec<SemanticFact>) {
    facts.push(SemanticFact {
        id: FactId {
            node: declaration.id,
            slot: 0,
        },
        kind: SemanticFactKind::Type,
        name: declaration.name.clone(),
        ty: None,
        range: declaration.range,
    });
}

pub(crate) fn build_resource_methods(
    declaration: &sico_hir::Declaration,
) -> BTreeMap<String, ResourceMethod> {
    declaration
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::FunctionSignature)
        .filter_map(|line| {
            let name = line.tokens.get(1)?.text.clone();
            let left = line
                .tokens
                .iter()
                .position(|token| token.kind == TokenKind::LeftParen)?;
            let right = matching_close(&line.tokens, left)?;
            let borrowed = line.tokens[left + 1..right]
                .iter()
                .any(|token| token.kind == TokenKind::Borrow);
            // RFC-0039 section 2.2 (STEP-0144): methods carry parameters and
            // return types so resource calls resolve fully at check time.
            // The receiver (`self` / `borrow self`) is not a guest argument.
            let parameters = split_top_level(&line.tokens[left + 1..right], TokenKind::Comma)
                .into_iter()
                .filter(|tokens| !tokens.is_empty())
                .filter_map(parse_parameter)
                .collect();
            let returns = line
                .tokens
                .iter()
                .position(|token| token.kind == TokenKind::Returns)
                .map_or(Type::named("Unit"), |returns| {
                    parse_type(&line.tokens[returns + 1..])
                });
            Some((
                name,
                ResourceMethod {
                    parameters,
                    returns,
                    consumes_self: !borrowed,
                },
            ))
        })
        .collect()
}

pub(crate) fn build_capability_methods(
    declaration: &sico_hir::Declaration,
) -> BTreeMap<String, CapabilityMethod> {
    declaration
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::FunctionSignature)
        .filter_map(|line| {
            let name = line.tokens.get(1)?.text.clone();
            let left = line
                .tokens
                .iter()
                .position(|token| token.kind == TokenKind::LeftParen)?;
            let right = matching_close(&line.tokens, left)?;
            let parameters = split_top_level(&line.tokens[left + 1..right], TokenKind::Comma)
                .into_iter()
                .filter(|tokens| !tokens.is_empty())
                .filter_map(parse_parameter)
                .collect();
            // RFC-0039 section 2.2 (STEP-0144): methods carry their return
            // type so capability calls resolve fully at check time.
            let returns = line
                .tokens
                .iter()
                .position(|token| token.kind == TokenKind::Returns)
                .map_or(Type::named("Unit"), |returns| {
                    parse_type(&line.tokens[returns + 1..])
                });
            Some((
                name,
                CapabilityMethod {
                    parameters,
                    returns,
                },
            ))
        })
        .collect()
}

/// RFC-0039 §2.4 (STEP-0147): parses one interface body's function
/// signatures with their line ranges. Mirrors the capability-method shape:
/// `function <name>(<params>) returns <type>`.
pub(crate) fn build_interface_functions(
    declaration: &sico_hir::Declaration,
) -> Vec<(String, ImportedFunction, TextRange)> {
    let mut result = Vec::new();
    for line in &declaration.lines {
        if line.kind != LineKind::FunctionSignature {
            continue;
        }
        let Some(function_index) = line
            .tokens
            .iter()
            .position(|token| token.kind == TokenKind::Function)
        else {
            continue;
        };
        let Some(name) = line
            .tokens
            .get(function_index + 1)
            .map(|token| token.text.clone())
        else {
            continue;
        };
        let Some(left) = line
            .tokens
            .iter()
            .position(|token| token.kind == TokenKind::LeftParen)
        else {
            continue;
        };
        let Some(right) = matching_close(&line.tokens, left) else {
            continue;
        };
        let parameters: Vec<Type> =
            split_top_level(&line.tokens[left + 1..right], TokenKind::Comma)
                .into_iter()
                .filter(|tokens| !tokens.is_empty())
                .filter_map(parse_parameter)
                .map(|parameter| parameter.ty)
                .collect();
        let returns = line
            .tokens
            .iter()
            .position(|token| token.kind == TokenKind::Returns)
            .map_or_else(
                || Type::named("Unit"),
                |returns| parse_type(&line.tokens[returns + 1..]),
            );
        let is_async = line.tokens[0].kind == TokenKind::Async;
        result.push((
            name,
            ImportedFunction {
                parameters,
                returns,
                is_async,
            },
            line.range,
        ));
    }
    result
}

/// RFC-0039 §2.4 amendment A7 (STEP-0147): the v0 user-WIT value set is the
/// flat subset — parameters and returns are scalars (`Bool`, `I64`, `U64`,
/// `Text`, `Bytes`) or one level of `List[T]`/`Option[T]` over a scalar;
/// returns may additionally be `Result[ok, error]` with `error` a scalar.
/// Nested compositions, records/enums, fixed-width crossing of `Int`,
/// floats, maps/sets, async, and resource-bearing shapes stay outside v0
/// and are refused. Returns the offending type rendered, if any.
pub(crate) fn interface_value_offender(imported: &ImportedFunction) -> Option<String> {
    fn scalar(ty: &Type) -> bool {
        matches!(
            ty,
            Type::Named(name)
                if matches!(name.as_str(), "Bool" | "I64" | "U64" | "Text" | "Bytes")
        )
    }
    fn level1(ty: &Type) -> bool {
        scalar(ty)
            || matches!(ty, Type::Generic { name, arguments }
                if name == "List"
                    && arguments.len() == 1
                    && matches!(&arguments[0], Type::Named(unit) if unit == "Text"))
    }
    if imported.is_async {
        return Some("async functions".to_owned());
    }
    for parameter in &imported.parameters {
        if !level1(parameter) {
            return Some(parameter.to_string());
        }
    }
    let returns = &imported.returns;
    if level1(returns) || matches!(returns, Type::Named(name) if name == "Unit") {
        return None;
    }
    if let Type::Generic { name, arguments } = returns
        && name == "Result"
        && arguments.len() == 2
    {
        let [ok, error] = arguments.as_slice() else {
            return Some(returns.to_string());
        };
        let ok_ok = level1(ok)
            || matches!(ok, Type::Named(unit) if unit == "Unit")
            || matches!(ok, Type::Named(unit) if unit == "Bool");
        if ok_ok && scalar(error) {
            return None;
        }
    }
    Some(returns.to_string())
}

pub(crate) fn build_enum_variants(
    declaration: &sico_hir::Declaration,
    facts: &mut Vec<SemanticFact>,
) -> Vec<VariantDefinition> {
    let mut variants = Vec::new();
    for line in &declaration.lines {
        if line.kind != LineKind::Variant || line.tokens.len() < 2 {
            continue;
        }
        let name = line.tokens[1].text.clone();
        let payload = line
            .tokens
            .iter()
            .position(|token| token.kind == TokenKind::LeftParen)
            .and_then(|left| matching_close(&line.tokens, left).map(|right| (left, right)))
            .map_or_else(Vec::new, |(left, right)| {
                split_top_level(&line.tokens[left + 1..right], TokenKind::Comma)
                    .into_iter()
                    .filter(|tokens| !tokens.is_empty())
                    .filter_map(parse_parameter)
                    .map(|parameter| parameter.ty)
                    .collect()
            });
        variants.push(VariantDefinition {
            name: name.clone(),
            payload,
        });
        facts.push(SemanticFact {
            id: FactId {
                node: line.id,
                slot: 0,
            },
            kind: SemanticFactKind::Variant,
            name: format!("{}.{}", declaration.name, name),
            ty: Some(Type::named(declaration.name.clone())),
            range: line.range,
        });
    }
    variants
}

pub(crate) fn parse_function(declaration: &sico_hir::Declaration) -> Option<FunctionDefinition> {
    let header = &declaration.lines.first()?.tokens;
    let function = header
        .iter()
        .position(|token| token.kind == TokenKind::Function)?;
    let name_token = header.get(function + 1)?;
    let left = header[function + 2..]
        .iter()
        .position(|token| token.kind == TokenKind::LeftParen)?
        + function
        + 2;
    let right = matching_close(header, left)?;
    let returns = header
        .iter()
        .position(|token| token.kind == TokenKind::Returns)?;
    let parameters = split_top_level(&header[left + 1..right], TokenKind::Comma)
        .into_iter()
        .filter(|tokens| !tokens.is_empty())
        .filter_map(parse_parameter)
        .collect();
    let end = header
        .iter()
        .rposition(|token| token.kind != TokenKind::Colon)
        .unwrap_or(header.len() - 1);
    let body: Vec<_> = declaration.lines.iter().skip(1).cloned().collect();
    Some(FunctionDefinition {
        name: name_token.text.clone(),
        parameters,
        returns: parse_type(&header[returns + 1..=end]),
        declared_effects: parse_boundary_items(&body, LineKind::Effects),
        declared_capabilities: parse_boundary_items(&body, LineKind::Capabilities),
        component_version_range: header
            .iter()
            .find(|token| token.kind == TokenKind::At)
            .map(|token| token.range),
        is_async: header.iter().any(|token| token.kind == TokenKind::Async),
        body,
        range: declaration.range,
    })
}

pub(crate) fn parse_boundary_items(
    lines: &[Line],
    section: LineKind,
) -> Vec<(String, HirId, TextRange)> {
    let Some(index) = lines.iter().position(|line| line.kind == section) else {
        return Vec::new();
    };
    if lines[index]
        .tokens
        .iter()
        .any(|token| token.kind == TokenKind::None)
    {
        return Vec::new();
    }
    lines[index + 1..]
        .iter()
        .take_while(|line| line.kind == LineKind::Expression)
        .map(|line| {
            (
                line.tokens
                    .iter()
                    .map(|token| token.text.as_str())
                    .collect(),
                line.id,
                line.range,
            )
        })
        .collect()
}

pub(crate) fn parse_parameter(tokens: &[HirToken]) -> Option<Parameter> {
    let colon = top_level_kind(tokens, TokenKind::Colon)?;
    let name = tokens[..colon]
        .iter()
        .find(|token| matches!(token.kind, TokenKind::Identifier | TokenKind::SelfKeyword))?;
    Some(Parameter {
        name: name.text.clone(),
        ty: parse_type(&tokens[colon + 1..]),
        range: TextRange::new(name.range.start(), tokens.last()?.range.end()),
    })
}

pub(crate) fn parse_type(tokens: &[HirToken]) -> Type {
    let Some(first) = tokens.first() else {
        return Type::Unknown;
    };
    if first.kind != TokenKind::Identifier {
        return Type::Unknown;
    }
    if tokens
        .get(1)
        .is_some_and(|token| token.kind == TokenKind::LeftBracket)
    {
        let Some(close) = matching_close(tokens, 1) else {
            return Type::Unknown;
        };
        let arguments = split_top_level(&tokens[2..close], TokenKind::Comma)
            .into_iter()
            .map(parse_type)
            .collect();
        Type::Generic {
            name: first.text.clone(),
            arguments,
        }
    } else {
        Type::named(first.text.clone())
    }
}

pub(crate) fn parse_invariant(tokens: &[HirToken]) -> Option<Invariant> {
    if tokens.len() == 4 && tokens[2].kind == TokenKind::LessEqual {
        Some(Invariant {
            left: tokens[1].text.clone(),
            right: tokens[3].text.clone(),
            expression: format!("{} <= {}", tokens[1].text, tokens[3].text),
        })
    } else {
        None
    }
}
