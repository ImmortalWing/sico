//! Deterministic Core Wasm generation from independently verified Sico IR.

#![forbid(unsafe_code)]

use sico_ir::{Module as IrModule, VerifyError};

mod canonical;
mod json;
pub mod package_builder;
mod stdlib;

mod core_emit;
mod debug;
mod script_emit;

pub use canonical::{
    FsUse, SCRIPT_MAX_MEMORY_BYTES, SCRIPT_MEMORY_BYTES, SCRIPT_WIT, StreamUse, UiVersion,
    script_types_instance, wrap_script_component,
};
pub use debug::{DebugArtifact, DebugBuildInput};
pub use sico_ir;

use core_emit::{compile_component_parts, compile_core};
use debug::build_debug_artifact;
use script_emit::compile_script_program_parts;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CodegenError {
    InvalidIr(Vec<VerifyError>),
    ModuleTooLarge {
        functions: usize,
    },
    AsyncUnsupported {
        function: String,
        feature: String,
        contract: &'static str,
    },
    Unsupported {
        function: String,
        feature: String,
    },
    IntegerOutsideProvenI64 {
        function: String,
        bytes: usize,
    },
    DebugArtifact(String),
}
/// Compiles the proven scalar/control subset to deterministic Core Wasm.
///
/// `Int` parameters and non-constant `Int` results are refused: RFC-0003 has
/// not accepted a fixed-width representation, so this backend only emits an
/// i64 when the mathematical value is compile-time proven to fit.
///
/// # Errors
///
/// Returns verifier errors or a typed unsupported/representation refusal.
pub fn compile(module: &IrModule) -> Result<Vec<u8>, CodegenError> {
    Ok(compile_core(module, CoreAbi::Direct)?.bytes)
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum CoreAbi {
    Direct,
    ComponentLift,
}
/// Compiles the proven scalar/control subset to a deterministic WebAssembly Component.
///
/// Each Core Wasm export is canonically lifted to a root Component function.
/// The fixed-width numeric `Result` subset uses a private Canonical ABI return
/// area. Other aggregates, resources, strings, and async boundaries remain
/// refused until their memory and ownership adapters are implemented.
///
/// # Errors
///
/// Returns verifier errors or a typed unsupported/representation refusal.
pub fn compile_component(module: &IrModule) -> Result<Vec<u8>, CodegenError> {
    Ok(compile_component_parts(module)?.1)
}
/// Compiles and binds a deterministic debug map and identity to a Component.
///
/// # Errors
///
/// Returns the ordinary code-generation refusals or a closed debug-contract
/// failure if any identity, offset, limit or digest invariant is violated.
pub fn compile_component_with_debug(
    module: &IrModule,
    input: &DebugBuildInput<'_>,
) -> Result<DebugArtifact, CodegenError> {
    let (core, component) = compile_component_parts(module)?;
    build_debug_artifact(&core, &component, "sico-core", input)
}
/// Compiles a verified module to a deterministic `sico:script/program@0.1.0`
/// Program Component.
///
/// Exactly one function named `run` must have the signature
/// `run(input: ScriptInput) -> Result[ScriptOutput, ScriptError]`; every other
/// function stays an internal scalar helper. The core module owns one bounded
/// arena reclaimed per call by `cabi_post_run`, and `run` crosses the boundary
/// through the Canonical ABI layouts derived from the frozen Script WIT.
///
/// # Errors
///
/// Returns verifier errors, a typed refusal for a non-Script signature or an
/// aggregate feature outside the frozen Script v0 boundary.
///
/// # Panics
///
/// Panics only if the repository-frozen Script WIT no longer matches the
/// embedded boundary or the intrinsic helper table is inconsistent.
#[allow(clippy::too_many_lines)]
pub fn compile_script_program(module: &IrModule) -> Result<Vec<u8>, CodegenError> {
    Ok(compile_script_program_parts(module)?.1)
}
/// Compiles a Script Component and emits its deterministic debug sidecars.
///
/// # Errors
///
/// Returns the ordinary Script boundary refusals or a closed debug-contract
/// failure if any identity, offset, limit or digest invariant is violated.
pub fn compile_script_program_with_debug(
    module: &IrModule,
    input: &DebugBuildInput<'_>,
) -> Result<DebugArtifact, CodegenError> {
    let (core, component) = compile_script_program_parts(module)?;
    build_debug_artifact(&core, &component, "sico-script-core", input)
}
/// Compiles a pure, zero-authority IR module to a deterministic
/// `sico:user/<interface>@<version>` package Component.
///
/// Exported functions are exposed under their kebab-case names (`_ -> -`) with
/// signatures restricted to the frozen v0 user-WIT value set (RFC-0039 §2.4 A7,
/// RFC-0063). Any declared effect, host intrinsic, or `sico:user/*` import
/// anywhere in the module is refused as a typed [`CodegenError::Unsupported`].
///
/// # Errors
///
/// Returns verifier errors or a typed refusal if the module is impure, the
/// export list is empty/duplicate/missing, or a signature leaves the frozen v0
/// user-WIT value set.
pub fn compile_package_component(
    module: &IrModule,
    interface: &str,
    version: u32,
    export_names: &[&str],
) -> Result<Vec<u8>, CodegenError> {
    script_emit::compile_package_component(module, interface, version, export_names)
}
