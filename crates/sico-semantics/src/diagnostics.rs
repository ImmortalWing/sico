//! Diagnostic record types, semantic facts and the analysis result envelope.

use std::collections::BTreeMap;

use sico_hir::{HirId, LowerError};
use sico_source::TextRange;

use super::types::Type;

pub const MAX_SEMANTIC_DIAGNOSTICS: usize = 100;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Analysis {
    pub diagnostics: Vec<SemanticDiagnostic>,
    pub facts: Vec<SemanticFact>,
}

impl Analysis {
    #[must_use]
    pub fn is_success(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnalyzeError {
    Lower(LowerError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticDiagnostic {
    pub code: &'static str,
    pub key: &'static str,
    pub message: String,
    pub arguments: BTreeMap<String, DiagnosticArgument>,
    pub range: TextRange,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DiagnosticArgument {
    Text(String),
    List(Vec<String>),
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FactId {
    pub node: HirId,
    pub slot: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticFactKind {
    Type,
    Function,
    Parameter,
    Field,
    Local,
    Variant,
    Match,
    Effect,
    Capability,
    ComponentCall,
    ResourceState,
    AsyncState,
    StreamOperation,
    Revision,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticFact {
    pub id: FactId,
    pub kind: SemanticFactKind,
    pub name: String,
    pub ty: Option<Type>,
    pub range: TextRange,
}
