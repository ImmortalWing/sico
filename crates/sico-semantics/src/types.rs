//! Source type and model shapes used while building and checking the model.

use std::{collections::BTreeMap, fmt};

use sico_hir::{HirId, HirToken, Line};
use sico_source::TextRange;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Type {
    Named(String),
    Generic { name: String, arguments: Vec<Type> },
    Unknown,
}

impl Type {
    pub(crate) fn named(name: impl Into<String>) -> Self {
        Self::Named(name.into())
    }

    pub(crate) fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown)
    }
}

impl fmt::Display for Type {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => formatter.write_str(name),
            Self::Generic { name, arguments } => write!(
                formatter,
                "{}[{}]",
                name,
                arguments
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Unknown => formatter.write_str("<unknown>"),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum TypeDefinition {
    Newtype {
        base: Type,
    },
    Record {
        fields: BTreeMap<String, FieldDefinition>,
        invariant: Option<Invariant>,
    },
    Enum {
        variants: Vec<VariantDefinition>,
    },
    Resource {
        methods: BTreeMap<String, ResourceMethod>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct VariantDefinition {
    pub(crate) name: String,
    pub(crate) payload: Vec<Type>,
}

#[derive(Clone, Debug)]
pub(crate) struct FieldDefinition {
    pub(crate) ty: Type,
    pub(crate) range: TextRange,
}

#[derive(Clone, Debug)]
pub(crate) struct Invariant {
    pub(crate) left: String,
    pub(crate) right: String,
    pub(crate) expression: String,
}

#[derive(Clone, Debug)]
pub(crate) struct FunctionDefinition {
    pub(crate) name: String,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) returns: Type,
    pub(crate) body: Vec<Line>,
    pub(crate) range: TextRange,
    pub(crate) declared_effects: Vec<(String, HirId, TextRange)>,
    pub(crate) declared_capabilities: Vec<(String, HirId, TextRange)>,
    pub(crate) component_version_range: Option<TextRange>,
    pub(crate) is_async: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Parameter {
    pub(crate) name: String,
    pub(crate) ty: Type,
    pub(crate) range: TextRange,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Model {
    pub(crate) types: BTreeMap<String, TypeDefinition>,
    pub(crate) functions: BTreeMap<String, FunctionDefinition>,
    /// RFC-0039 §2.2 (STEP-0144): qualified `module.item` signatures of
    /// the analyzed file's imports; consulted after local functions.
    /// Package functions (STEP-0147) ride the same table under their
    /// `<package>.<function>` qualified name.
    pub(crate) imported_functions: BTreeMap<String, ImportedFunction>,
    pub(crate) capabilities: BTreeMap<String, BTreeMap<String, CapabilityMethod>>,
    /// RFC-0039 §2.4 (STEP-0147): user WIT interfaces declared in this
    /// file, keyed by interface name.
    pub(crate) interfaces: BTreeMap<String, ModelInterface>,
    /// True when the module calls any `ui@1.1` intrinsic (`button_role`,
    /// `set_enabled`, `set_focus`, `wait_event`), matching `script_emit`.
    pub(crate) uses_ui_1_1: bool,
    /// True when the module calls any `ui@2.0` extended widget intrinsic.
    pub(crate) uses_ui_2_0: bool,
}

/// One user WIT interface's check-time shape (RFC-0039 §2.4, STEP-0147).
/// A `None` version is the accepted version-less corpus form: registered
/// and shape-parsed, with no boundary meaning in v0.
#[derive(Clone, Debug, Default)]
pub struct ModelInterface {
    pub version: Option<u64>,
    pub functions: BTreeMap<String, ImportedFunction>,
}

/// One resolved package's check-time surface (RFC-0039 §2.3/§2.4,
/// STEP-0147): the exposed interface identity plus its qualified function
/// signatures.
#[derive(Clone, Debug)]
pub struct PackageInterface {
    pub package: String,
    pub version: u64,
    pub interface: String,
    pub functions: BTreeMap<String, ImportedFunction>,
}

/// One resource method's check-time signature (RFC-0039 §2.2,
/// STEP-0144).
#[derive(Clone, Debug)]
pub(crate) struct ResourceMethod {
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) returns: Type,
    pub(crate) consumes_self: bool,
}

/// One capability method's check-time signature (RFC-0039 §2.2,
/// STEP-0144).
#[derive(Clone, Debug)]
pub(crate) struct CapabilityMethod {
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) returns: Type,
}

/// One imported module function's check-time signature (RFC-0039 §2.2,
/// STEP-0144).
#[derive(Clone, Debug)]
pub struct ImportedFunction {
    pub parameters: Vec<Type>,
    pub returns: Type,
    pub is_async: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Value {
    pub(crate) ty: Type,
    pub(crate) range: TextRange,
    pub(crate) integer: Option<i128>,
}

#[derive(Clone, Debug)]
pub(crate) struct Argument<'a> {
    pub(crate) name: Option<String>,
    pub(crate) tokens: &'a [HirToken],
}
