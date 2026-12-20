// Generated: lower.rs hub (split into lower/ submodules).

use crate::{
    BlockId, Function, FunctionId, Instruction, Local, Module, Parameter, SourceRange, TaskScope,
    Terminator, Type, ValueId, VerifyError, verify,
};
use sico_hir::{Declaration, LineKind, lower};
use sico_lexer::TokenKind;
use sico_parser::DeclarationKind;
use sico_semantics::{
    AnalyzeError, ImportedFunction, PackageInterface, SemanticDiagnostic, Type as SemanticType,
    analyze_with_interfaces, exported_functions,
};
use sico_source::{SourceFile, TextRange};
use std::collections::{BTreeMap, BTreeSet};

mod expr;
mod match_ir;
mod stmt;

use expr::{
    lower_general, method_name, parse_effects, parse_method_parameters, parse_return_type,
    parse_signature, parse_type,
};
use match_ir::{
    lower_match, lower_revision_if, matching_close, source_range, split_top_level, unsupported,
    unsupported_error,
};
use stmt::{
    body_needs_general_cfg, is_revision_if_shape, is_strict_match_shape, lower_straight_line,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CoreLowerError {
    Frontend(AnalyzeError),
    Semantic(Vec<SemanticDiagnostic>),
    Unsupported { feature: String, range: SourceRange },
    InvalidIr(Vec<VerifyError>),
}

#[derive(Clone)]
pub(crate) struct Signature {
    id: FunctionId,
    parameters: Vec<(String, Type, SourceRange)>,
    return_type: Type,
    async_function: bool,
}

#[derive(Clone)]
pub(crate) struct MethodSignature {
    parameters: Vec<Type>,
    return_type: Type,
}

#[derive(Default)]
pub(crate) struct Definitions {
    functions: BTreeMap<String, Signature>,
    constructors: BTreeMap<String, Type>,
    variants: BTreeMap<String, Type>,
    /// RFC-0056 D1: declared per-variant payload types, keyed by
    /// `(enum name, case name)`. Mirrors the `variants` registry's
    /// unqualified-name scope (import-file variant constructors are not
    /// qualified-callable today either). Filled mid-walk with raw
    /// `parse_type` results; the semantic layer owns the authoritative
    /// shape check (RFC-0056 D5).
    variant_payloads: BTreeMap<(String, String), Vec<Type>>,
    fields: BTreeMap<(String, String), Type>,
    capabilities: BTreeSet<String>,
    resources: BTreeSet<String>,
    methods: BTreeMap<(String, String), MethodSignature>,
    /// User-declared newtype/record/enum names that shadow profile types
    /// such as `Bytes`/`List` (STEP-0080).
    declared_types: BTreeSet<String>,
    /// RFC-0039 §2.4 (STEP-0147): package-import signatures keyed by the
    /// qualified source callee `<package>.<function>`, carrying the full
    /// import name the IR intrinsic records.
    package_functions: BTreeMap<String, PackageSignature>,
}

/// One package import's lowering signature (RFC-0039 §2.4, STEP-0147).
#[derive(Clone)]
pub(crate) struct PackageSignature {
    import_name: String,
    parameters: Vec<Type>,
    result: Type,
}

/// RFC-0039 §2.3/§2.4 (STEP-0147): one resolved package dependency, as
/// supplied by the CLI link pass. `functions` are the exposed interface's
/// signatures in the semantic surface; lowering converts them to IR types
/// (fail-closed on anything outside the frozen v0 conversion).
#[derive(Clone, Copy, Debug)]
pub struct PackageImport<'a> {
    pub name: &'a str,
    pub version: u64,
    pub interface: &'a str,
    pub functions: &'a BTreeMap<String, ImportedFunction>,
}

/// Converts a semantic surface type into the IR import type. The check
/// gate (E8017) already confines versioned interfaces to the v0 value
/// set; this conversion refuses anything else instead of guessing.
fn unsupported_package_type(
    package: &PackageImport<'_>,
    function_name: &str,
    offender: &str,
) -> CoreLowerError {
    unsupported_error(
        format!(
            "package {}@{} function {}: type {offender} is outside the v0 user-WIT value set",
            package.name, package.version, function_name
        ),
        TextRange::up_to(0.into()),
    )
}

fn import_type(ty: &SemanticType) -> Result<Type, String> {
    match ty {
        SemanticType::Named(name) => match name.as_str() {
            "Bool" => Ok(Type::Bool),
            "I64" => Ok(Type::I64),
            "U64" => Ok(Type::U64),
            "Text" => Ok(Type::String),
            "Bytes" => Ok(Type::Bytes),
            "Unit" => Ok(Type::Unit),
            other => Err(other.to_owned()),
        },
        SemanticType::Generic { name, arguments } => match (name.as_str(), arguments.as_slice()) {
            ("List", [inner]) => Ok(Type::List(Box::new(import_type(inner)?))),
            ("Option", [inner]) => Ok(Type::Option(Box::new(import_type(inner)?))),
            ("Result", [ok, error]) => Ok(Type::Result {
                ok: Box::new(import_type(ok)?),
                error: Box::new(import_type(error)?),
            }),
            _ => Err(name.clone()),
        },
        SemanticType::Unknown => Err("<unknown>".to_owned()),
    }
}

pub(crate) struct FunctionBuilder<'a> {
    definitions: &'a Definitions,
    next_value: u32,
    parameter_count: u32,
    bindings: BTreeMap<String, (ValueId, Type)>,
    declared_effects: Vec<String>,
    /// Open task-scope ids, innermost last (RFC-0036 §5.1).
    scope_stack: Vec<u32>,
    /// Owning scope of each spawned `Task` value, so `collect_tasks` can
    /// name the scope its list belongs to.
    spawn_scopes: BTreeMap<ValueId, u32>,
    /// Mutable local cells (M14 STEP-0130): name -> (local id, type).
    cells: BTreeMap<String, (u32, Type)>,
    /// Cell declarations in allocation order (becomes `Function.locals`).
    locals: Vec<Local>,
}

/// Canonical task-scope declaration plan for one function (RFC-0036 §5.1):
/// the table itself plus the lines that open and close each scope region.
#[derive(Default)]
pub(crate) struct TaskScopePlan {
    scopes: Vec<TaskScope>,
    opens: BTreeMap<usize, u32>,
    closes: BTreeMap<usize, u32>,
}

impl TaskScopePlan {
    /// Pairs every `task group` line with its `end task` line; the HIR
    /// annotates each `End` line with the construct it closes.
    fn of(declaration: &Declaration) -> Self {
        let mut plan = Self::default();
        let mut open = Vec::<u32>::new();
        for (index, line) in declaration.lines.iter().enumerate() {
            match line.kind {
                LineKind::TaskGroup => {
                    let scope =
                        u32::try_from(plan.scopes.len()).expect("source limits bound scopes");
                    let parent = open.last().copied();
                    plan.scopes.push(TaskScope { scope, parent });
                    plan.opens.insert(index, scope);
                    open.push(scope);
                }
                LineKind::End
                    if line
                        .tokens
                        .get(1)
                        .is_some_and(|token| token.kind == TokenKind::Task) =>
                {
                    if let Some(scope) = open.pop() {
                        plan.closes.insert(index, scope);
                    }
                }
                _ => {}
            }
        }
        plan
    }
}

/// Lowers the STEP-0031 core subset after the full M2 gate succeeds.
///
/// Evaluation follows RFC-0009 source order. Unsupported constructs return a
/// typed refusal and never produce partial IR.
///
/// # Errors
///
/// Returns frontend/semantic diagnostics, a typed unsupported feature, or
/// independent verifier errors.
pub fn lower_core(source: &SourceFile) -> Result<Module, CoreLowerError> {
    lower_core_modules(source, &[], &[])
}

/// One RFC-0039 module import: its prefix and already-discovered source
/// (STEP-0143). Order must be the CLI link pass's deterministic discovery
/// order; cycle freedom and `use`-site verification happen there.
#[derive(Clone, Copy, Debug)]
pub struct ModuleImport<'a> {
    pub name: &'a str,
    pub source: &'a SourceFile,
}

/// Lowers the entry source plus RFC-0039 module imports into one verified
/// IR `Module` (STEP-0143).
///
/// Every file keeps its single-file lowering path; functions receive
/// globally unique ids from per-file bases (entry first, imports in the
/// given order), so cross-module qualified calls — resolved through the
/// `module.item` aliases in the caller's definition table — need no
/// post-pass rewriting. Imported function display names become
/// `module.name`; entry names stay bare, so single-module programs lower
/// byte-identically to [`lower_core`].
///
/// # Errors
///
/// Same contract as [`lower_core`], applied to every file, plus the
/// independent verifier over the merged module.
///
/// # Panics
///
/// Panics only if import discovery produced more than `u32::MAX` source
/// files or functions, which the CLI link limits make unreachable.
#[allow(clippy::too_many_lines)] // the merged lowering drives the whole set
pub fn lower_core_modules(
    entry: &SourceFile,
    imports: &[ModuleImport<'_>],
    packages: &[PackageImport<'_>],
) -> Result<Module, CoreLowerError> {
    let mut declarations: Vec<(Option<&str>, Vec<Declaration>)> = Vec::new();
    // RFC-0039 §2.3/§2.4 (STEP-0147): the package surface is identical for
    // every file in the set — modules may call package functions too.
    let package_surfaces: Vec<(String, PackageInterface)> = packages
        .iter()
        .map(|package| {
            (
                package.name.to_owned(),
                PackageInterface {
                    package: package.name.to_owned(),
                    version: package.version,
                    interface: package.interface.to_owned(),
                    functions: package.functions.clone(),
                },
            )
        })
        .collect();
    let package_map: BTreeMap<String, PackageInterface> =
        package_surfaces.iter().cloned().collect();
    // RFC-0039 §2.2 (STEP-0144): each file's semantic gate sees the
    // module-import surface (every import's exported functions), so
    // qualified cross-module calls resolve exactly as they did at check
    // time instead of failing the gate as unresolved callees.
    let import_surfaces: Vec<BTreeMap<String, ImportedFunction>> = imports
        .iter()
        .map(|import| exported_functions(import.source))
        .collect();
    for (file_index, (prefix, source)) in std::iter::once((None, entry))
        .chain(
            imports
                .iter()
                .map(|import| (Some(import.name), import.source)),
        )
        .enumerate()
    {
        let mut modules: BTreeMap<String, BTreeMap<String, ImportedFunction>> = BTreeMap::new();
        for (other, import) in imports.iter().enumerate() {
            let surface_index = other + 1;
            if surface_index == file_index {
                continue;
            }
            if let Some(surface) = import_surfaces.get(other) {
                modules.insert(import.name.to_owned(), surface.clone());
            }
        }
        let analysis = analyze_with_interfaces(source, &modules, &package_map)
            .map_err(CoreLowerError::Frontend)?;
        if !analysis.is_success() {
            return Err(CoreLowerError::Semantic(analysis.diagnostics));
        }
        let hir =
            lower(source).map_err(|error| CoreLowerError::Frontend(AnalyzeError::Lower(error)))?;
        declarations.push((prefix, hir.declarations));
    }

    let mut bases = Vec::new();
    let mut next_function = 1_u32;
    for (_, decls) in &declarations {
        bases.push(next_function);
        next_function += u32::try_from(
            decls
                .iter()
                .filter(|declaration| declaration.kind == DeclarationKind::Function)
                .count(),
        )
        .expect("source limits bound functions per module");
    }

    let mut functions = Vec::new();
    let mut task_scopes = BTreeMap::new();
    let mut module_import_signatures = BTreeMap::new();
    let mut module_records: BTreeMap<String, Vec<crate::RecordField>> = BTreeMap::new();
    let mut module_enums: BTreeMap<String, Vec<crate::EnumVariant>> = BTreeMap::new();
    for (index, ((prefix, decls), base)) in declarations.iter().zip(&bases).enumerate() {
        let mut definitions = Definitions::from_declarations(decls, *prefix, *base);
        for package in packages {
            for (function_name, imported) in package.functions {
                let parameters = imported
                    .parameters
                    .iter()
                    .map(import_type)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|name| unsupported_package_type(package, function_name, &name))?;
                let result = import_type(&imported.returns)
                    .map_err(|name| unsupported_package_type(package, function_name, &name))?;
                // RFC-0039 §2.4 (STEP-0147): source identifiers map to
                // boundary kebab-case (`parse_line` -> `parse-line`);
                // WIT names are kebab and the mapping is injective.
                let boundary_name = crate::boundary_kebab(function_name);
                definitions.package_functions.insert(
                    format!("{}.{}", package.name, function_name),
                    PackageSignature {
                        import_name: format!(
                            "sico:user/{}@{}.0.0.{}",
                            crate::boundary_kebab(package.interface),
                            package.version,
                            boundary_name
                        ),
                        parameters: parameters.clone(),
                        result: result.clone(),
                    },
                );
                let full = format!(
                    "sico:user/{}@{}.0.0.{}",
                    crate::boundary_kebab(package.interface),
                    package.version,
                    boundary_name
                );
                module_import_signatures
                    .entry(full)
                    .or_insert((parameters.clone(), result.clone()));
            }
        }
        for (other_index, (other_prefix, other_decls)) in declarations.iter().enumerate() {
            if other_index == index {
                continue;
            }
            if let Some(other_prefix) = other_prefix {
                definitions.add_qualified_aliases(other_decls, other_prefix, bases[other_index]);
            }
        }
        for declaration in decls {
            if declaration.kind != DeclarationKind::Function {
                continue;
            }
            let (mut function, scopes) = lower_function(declaration, &definitions)?;
            if index > 0 {
                function.name = format!(
                    "{}.{}",
                    prefix.expect("import files carry a module prefix"),
                    function.name
                );
            }
            if !scopes.is_empty() {
                task_scopes.insert(function.id, scopes);
            }
            functions.push(function);
        }
        // RFC-0047 D4 (STEP-0272): declared record types enter the module
        // contract in canonical declaration order, so codegen can flatten
        // record values to their field sequence. Both the bare `name: Type`
        // surface and the pre-existing `field name: Type` surface collect;
        // import-file records take the qualified `module.Name` key.
        for declaration in decls {
            if declaration.kind != DeclarationKind::Record {
                continue;
            }
            let mut fields: Vec<crate::RecordField> = Vec::new();
            for line in &declaration.lines {
                let bare_field = line.kind == LineKind::Expression
                    && line.tokens.len() >= 3
                    && line.tokens[0].kind == TokenKind::Identifier
                    && line.tokens[1].kind == TokenKind::Colon;
                let (name, ty) = if line.kind == LineKind::Field && line.tokens.len() >= 4 {
                    (
                        line.tokens[1].text.clone(),
                        definitions.resolve_type(parse_type(&line.tokens[3..])),
                    )
                } else if bare_field {
                    (
                        line.tokens[0].text.clone(),
                        definitions.resolve_type(parse_type(&line.tokens[2..])),
                    )
                } else {
                    continue;
                };
                match fields.iter_mut().find(|field| field.name == name) {
                    Some(existing) => existing.ty = ty,
                    None => fields.push(crate::RecordField { name, ty }),
                }
            }
            let key = if index > 0 {
                format!(
                    "{}.{}",
                    prefix.expect("import files carry a module prefix"),
                    declaration.name
                )
            } else {
                declaration.name.clone()
            };
            module_records.insert(key, fields);
        }
        // RFC-0056 D2: declared enum types enter the module contract with
        // per-variant payload types in canonical declaration order, so the
        // verifier can check payload projections without re-reading source.
        // Both payload-carrying (`case Pair(left: U64, right: U64)`) and
        // plain (`case Stop`) variants collect; import-file enums take the
        // qualified `module.Name` key (the records pattern above).
        for declaration in decls {
            if declaration.kind != DeclarationKind::Enum {
                continue;
            }
            let mut variants: Vec<crate::EnumVariant> = Vec::new();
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
                            .filter_map(|tokens| {
                                tokens.iter().position(|t| t.kind == TokenKind::Colon).map(
                                    |colon| {
                                        definitions.resolve_type(parse_type(&tokens[colon + 1..]))
                                    },
                                )
                            })
                            .collect()
                    });
                variants.push(crate::EnumVariant { name, payload });
            }
            let key = if index > 0 {
                format!(
                    "{}.{}",
                    prefix.expect("import files carry a module prefix"),
                    declaration.name
                )
            } else {
                declaration.name.clone()
            };
            module_enums.insert(key, variants);
        }
    }

    let mut module = Module::new(entry.name(), entry.len().into());
    // The merged module's "source" is the file set: verifier range bounds
    // widen to the combined length (identical to the entry length for
    // single-file programs, whose lowering path is unchanged).
    let mut combined_len = u64::from(u32::from(entry.len()));
    for import in imports {
        combined_len += u64::from(u32::from(import.source.len()));
    }
    module.source_len = u32::try_from(combined_len)
        .expect("combined source length stays inside the u32 source bound");
    module.functions = functions;
    module.import_signatures = module_import_signatures;
    if !module_records.is_empty() {
        module.records = module_records;
    }
    if !module_enums.is_empty() {
        module.enums = module_enums;
    }
    if !task_scopes.is_empty() {
        module.task_scopes = Some(task_scopes);
    }
    if module.functions.is_empty() {
        return unsupported(
            "module without core function",
            TextRange::up_to(entry.len()),
        );
    }
    let errors = verify(&module);
    if errors.is_empty() {
        Ok(module)
    } else {
        Err(CoreLowerError::InvalidIr(errors))
    }
}

impl Definitions {
    // The declaration walk is one linear registry pass; splitting it would
    // scatter the per-kind registration rules without buying testability.
    #[allow(clippy::too_many_lines)]
    fn from_declarations(
        declarations: &[Declaration],
        module_prefix: Option<&str>,
        first_function_id: u32,
    ) -> Self {
        let mut definitions = Self::default();
        for declaration in declarations {
            match declaration.kind {
                DeclarationKind::Newtype | DeclarationKind::Record => {
                    definitions.constructors.insert(
                        declaration.name.clone(),
                        Type::Named(declaration.name.clone()),
                    );
                    definitions.declared_types.insert(declaration.name.clone());
                }
                DeclarationKind::Capability => {
                    definitions.capabilities.insert(declaration.name.clone());
                }
                DeclarationKind::Resource => {
                    definitions.resources.insert(declaration.name.clone());
                }
                DeclarationKind::Enum => {
                    definitions.declared_types.insert(declaration.name.clone());
                }
                // RFC-0039 (STEP-0143): module/use carry no type surface.
                DeclarationKind::Function
                | DeclarationKind::Interface
                | DeclarationKind::Module
                | DeclarationKind::Use => {}
            }
        }
        let mut next_function = first_function_id;
        for declaration in declarations {
            match declaration.kind {
                DeclarationKind::Newtype | DeclarationKind::Record => {
                    if declaration.kind == DeclarationKind::Record {
                        for line in &declaration.lines {
                            // RFC-0047 D1 (STEP-0271): bare `name: Type`
                            // field lines join the pre-existing
                            // `field name: Type` surface.
                            let bare_field = line.kind == LineKind::Expression
                                && line.tokens.len() >= 3
                                && line.tokens[0].kind == TokenKind::Identifier
                                && line.tokens[1].kind == TokenKind::Colon;
                            if line.kind == LineKind::Field && line.tokens.len() >= 4 {
                                let ty = definitions.resolve_type(parse_type(&line.tokens[3..]));
                                definitions.fields.insert(
                                    (declaration.name.clone(), line.tokens[1].text.clone()),
                                    ty,
                                );
                            } else if bare_field {
                                let ty = definitions.resolve_type(parse_type(&line.tokens[2..]));
                                definitions.fields.insert(
                                    (declaration.name.clone(), line.tokens[0].text.clone()),
                                    ty,
                                );
                            }
                        }
                    }
                }
                DeclarationKind::Enum => {
                    for line in &declaration.lines {
                        if line.kind == LineKind::Variant && line.tokens.len() >= 2 {
                            definitions.variants.insert(
                                format!("{}.{}", declaration.name, line.tokens[1].text),
                                Type::Named(declaration.name.clone()),
                            );
                            let payload = line
                                .tokens
                                .iter()
                                .position(|token| token.kind == TokenKind::LeftParen)
                                .and_then(|left| {
                                    matching_close(&line.tokens, left).map(|right| (left, right))
                                })
                                .map_or_else(Vec::new, |(left, right)| {
                                    split_top_level(&line.tokens[left + 1..right], TokenKind::Comma)
                                        .into_iter()
                                        .filter(|tokens| !tokens.is_empty())
                                        .filter_map(|tokens| {
                                            tokens
                                                .iter()
                                                .position(|t| t.kind == TokenKind::Colon)
                                                .map(|colon| parse_type(&tokens[colon + 1..]))
                                        })
                                        .collect()
                                });
                            definitions.variant_payloads.insert(
                                (declaration.name.clone(), line.tokens[1].text.clone()),
                                payload,
                            );
                        }
                    }
                }
                DeclarationKind::Function => {
                    if let Some((name, mut signature)) =
                        function_signature(&definitions, declaration, FunctionId(next_function))
                    {
                        if let Some(prefix) = module_prefix {
                            let mut qualified = signature.clone();
                            qualified.id = FunctionId(next_function);
                            definitions
                                .functions
                                .insert(format!("{prefix}.{name}"), qualified);
                        }
                        signature.id = FunctionId(next_function);
                        definitions.functions.insert(name, signature);
                        next_function += 1;
                    }
                }
                DeclarationKind::Module | DeclarationKind::Use => {}
                DeclarationKind::Capability
                | DeclarationKind::Resource
                | DeclarationKind::Interface => {
                    for line in &declaration.lines {
                        if line.kind != LineKind::FunctionSignature {
                            continue;
                        }
                        let method = method_name(&line.tokens);
                        let parameters = parse_method_parameters(&line.tokens)
                            .into_iter()
                            .map(|ty| definitions.resolve_type(ty))
                            .collect();
                        let return_type = definitions.resolve_type(parse_return_type(&line.tokens));
                        definitions.methods.insert(
                            (declaration.name.clone(), method),
                            MethodSignature {
                                parameters,
                                return_type,
                            },
                        );
                    }
                }
            }
        }
        definitions
    }

    /// RFC-0039 (STEP-0143): registers `prefix.name` aliases for another
    /// file's functions so qualified cross-module calls resolve against
    /// that file's own globally-based ids. Only the qualified key is
    /// inserted; bare names stay file-local.
    fn add_qualified_aliases(
        &mut self,
        declarations: &[Declaration],
        prefix: &str,
        first_function_id: u32,
    ) {
        let mut next_function = first_function_id;
        for declaration in declarations {
            if declaration.kind != DeclarationKind::Function {
                continue;
            }
            if let Some((name, mut signature)) =
                function_signature(self, declaration, FunctionId(next_function))
            {
                signature.id = FunctionId(next_function);
                self.functions.insert(format!("{prefix}.{name}"), signature);
                next_function += 1;
            }
        }
    }

    fn resolve_type(&self, ty: Type) -> Type {
        match ty {
            Type::Named(name) if self.capabilities.contains(&name) => Type::Capability(name),
            Type::Named(name) if self.resources.contains(&name) => Type::OwnedResource(name),
            Type::Bytes if self.declared_types.contains("Bytes") => Type::Named("Bytes".into()),
            Type::List(_) if self.declared_types.contains("List") => Type::Named("List".into()),
            Type::Option(value) => Type::Option(Box::new(self.resolve_type(*value))),
            Type::Result { ok, error } => Type::Result {
                ok: Box::new(self.resolve_type(*ok)),
                error: Box::new(self.resolve_type(*error)),
            },
            Type::Task(value) => Type::Task(Box::new(self.resolve_type(*value))),
            Type::Future(value) => Type::Future(Box::new(self.resolve_type(*value))),
            Type::Stream(value) => Type::Stream(Box::new(self.resolve_type(*value))),
            Type::List(value) => Type::List(Box::new(self.resolve_type(*value))),
            other => other,
        }
    }
}

/// RFC-0039 (STEP-0143): computes a function declaration's resolved
/// signature without inserting it, so `from_declarations` and
/// `add_qualified_aliases` share one code path.
fn function_signature(
    definitions: &Definitions,
    declaration: &Declaration,
    id: FunctionId,
) -> Option<(String, Signature)> {
    if declaration.kind != DeclarationKind::Function {
        return None;
    }
    let header = &declaration.lines[0].tokens;
    let (mut parameters, return_type) = parse_signature(header);
    for (_, ty, _) in &mut parameters {
        *ty = definitions.resolve_type(ty.clone());
    }
    let async_function = header.iter().any(|token| token.kind == TokenKind::Async);
    let return_type = definitions.resolve_type(return_type);
    // RFC-0036 §5.2: an async function's IR signature returns
    // `Future[T]`; the body resolves it by returning `T`.
    let return_type = if async_function {
        Type::Future(Box::new(return_type))
    } else {
        return_type
    };
    Some((
        declaration.name.clone(),
        Signature {
            id,
            parameters,
            return_type,
            async_function,
        },
    ))
}

fn lower_function(
    declaration: &Declaration,
    definitions: &Definitions,
) -> Result<(Function, Vec<TaskScope>), CoreLowerError> {
    let signature = &definitions.functions[&declaration.name];
    // Structured concurrency (RFC-0036): `spawn`/`await`/`collect_tasks`
    // lower to explicit typed operations inside declared task-scope regions;
    // the affine discipline is enforced by semantic analysis and re-proven
    // by the independent IR verifier. The sequential profile (STEP-0104
    // phase E) projects these operations to the exact M9 behavior.
    let body_return_type = match (&signature.return_type, signature.async_function) {
        (Type::Future(inner), true) => inner.as_ref().clone(),
        _ => signature.return_type.clone(),
    };
    let parameters: Vec<_> = signature
        .parameters
        .iter()
        .enumerate()
        .map(|(index, (name, ty, range))| Parameter {
            id: ValueId(u32::try_from(index).expect("source limits bound parameters")),
            name: name.clone(),
            ty: ty.clone(),
            range: *range,
        })
        .collect();
    let mut effects = parse_effects(declaration)?;
    effects.sort();
    effects.dedup();
    let bindings = parameters
        .iter()
        .map(|parameter| (parameter.name.clone(), (parameter.id, parameter.ty.clone())))
        .collect();
    let mut builder = FunctionBuilder {
        definitions,
        next_value: u32::try_from(parameters.len()).expect("source limits bound parameters"),
        parameter_count: u32::try_from(parameters.len()).expect("source limits bound parameters"),
        bindings,
        declared_effects: effects.clone(),
        scope_stack: Vec::new(),
        spawn_scopes: BTreeMap::new(),
        cells: BTreeMap::new(),
        locals: Vec::new(),
    };
    let scope_plan = TaskScopePlan::of(declaration);
    let match_index = declaration
        .lines
        .iter()
        .position(|line| line.kind == LineKind::Match);
    let if_index = declaration
        .lines
        .iter()
        .position(|line| line.kind == LineKind::If);
    let has_general_control = body_needs_general_cfg(declaration);
    let blocks = if let Some(index) = if_index {
        if is_revision_if_shape(declaration, index) {
            // RFC-0044: the frozen revision-guard path declines non-Revision
            // equality (the common `if a == b: return ...` shape); those
            // fall back to the general CFG, which lowers infix equality.
            let saved_next_value = builder.next_value;
            let saved_bindings = builder.bindings.clone();
            let saved_cells = builder.cells.clone();
            let saved_locals = builder.locals.clone();
            if let Some(blocks) =
                lower_revision_if(declaration, index, &mut builder, &body_return_type)?
            {
                blocks
            } else {
                builder.next_value = saved_next_value;
                builder.bindings = saved_bindings;
                builder.cells = saved_cells;
                builder.locals = saved_locals;
                lower_general(declaration, &mut builder, &body_return_type, &scope_plan)?
            }
        } else {
            lower_general(declaration, &mut builder, &body_return_type, &scope_plan)?
        }
    } else if let Some(index) = match_index {
        if is_strict_match_shape(declaration, index) {
            lower_match(declaration, index, &mut builder, &body_return_type)?
        } else {
            lower_general(declaration, &mut builder, &body_return_type, &scope_plan)?
        }
    } else if has_general_control {
        lower_general(declaration, &mut builder, &body_return_type, &scope_plan)?
    } else {
        vec![lower_straight_line(
            declaration,
            &mut builder,
            &body_return_type,
            &scope_plan,
        )?]
    };
    Ok((
        Function {
            id: signature.id,
            name: declaration.name.clone(),
            parameters,
            return_type: signature.return_type.clone(),
            effects,
            locals: std::mem::take(&mut builder.locals),
            entry: BlockId(0),
            blocks,
            range: source_range(declaration.range),
        },
        scope_plan.scopes,
    ))
}

/// One in-flight CFG block; the id equals the index in the materialized
/// `Vec<Block>`. Sealed exactly once.
pub(crate) struct PendingBlock {
    instructions: Vec<Instruction>,
    terminator: Option<Terminator>,
    range: TextRange,
    /// Creation index (pre-renumbering), for reference remapping.
    creation: usize,
    /// When the block first became the lowering target; `ValueId`s are
    /// assigned in this order, so materialization must follow it.
    became_current: Option<u32>,
}

#[derive(Clone, Copy)]
pub(crate) struct LoopFrame {
    header: usize,
    after: usize,
}

pub(crate) struct RegionClose {
    else_index: Option<usize>,
    end_index: usize,
}

/// General structured lowering (M14 STEP-0130): arbitrary nesting of
/// `if`/`else`, `while` loops with `break`/`continue`, fall-through match
/// arms, and `set` reassignment through IR local cells. Bindings introduced
/// inside a region are dropped when the region closes; cells persist.
pub(crate) struct GeneralLowering<'a, 'b> {
    builder: &'a mut FunctionBuilder<'b>,
    blocks: Vec<PendingBlock>,
    current: Option<usize>,
    loop_stack: Vec<LoopFrame>,
    return_type: &'a Type,
    scope_plan: &'a TaskScopePlan,
    metadata: bool,
    using_resource: Option<ValueId>,
    nested: usize,
    next_creation: usize,
    emission_seq: u32,
}

/// One resolved payload binding for a match arm (RFC-0056 D1).
pub(crate) enum PayloadBinding {
    /// Result ok/error — the STEP-0083 legacy path; emission stays
    /// byte-identical to the pre-RFC-0056 shape.
    Result { variant: String, binding: String },
    /// Option `some(x)` (RFC-0056 D4): single-slot payload projection off
    /// an `Option[T]` subject, field `"some"`.
    Some { binding: String, inner: Type },
    /// A declared enum variant: `bindings[i] = Some(name)` marks the slots
    /// to project (`None` = wildcard slot). `payload_types` comes from
    /// `Definitions::variant_payloads`.
    Enum {
        case: String,
        bindings: Vec<Option<String>>,
        payload_types: Vec<Type>,
    },
}
