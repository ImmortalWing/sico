use wasm_encoder::Function;
use wasmparser::{Parser, Payload};

use sico_observability::{
    CompilerIdentity, DEBUG_IDENTITY_SCHEMA, DEBUG_LINK_SCHEMA, DEBUG_MAP_SCHEMA, DebugBinding,
    DebugDocument, DebugFunction, DebugIdentity, DebugLink, DebugMap, DebugMapping, DebugSpan,
    MAX_DEBUG_MAP_BYTES, SourceIdentity, canonical_json, link_component, sha256_hex,
    validate_debug_map, verify_debug_artifacts,
};

use crate::CodegenError;

/// Exact source/compiler inputs needed to bind a deterministic debug artifact.
pub struct DebugBuildInput<'a> {
    pub document_id: &'a str,
    pub source_bytes: &'a [u8],
    pub display_uri: Option<&'a str>,
    pub compiler_package: &'a str,
    pub compiler_version: &'a str,
    pub compiler_executable_sha256: &'a str,
    pub adapter_identities: Vec<String>,
    pub wit_identities: Vec<String>,
}
/// A linked Component and its canonical sidecar/identity JSON bytes.
pub struct DebugArtifact {
    pub component: Vec<u8>,
    pub debug_map: Vec<u8>,
    pub identity: Vec<u8>,
}
#[derive(Clone)]
pub(crate) struct LocalDebugMapping {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) source: Option<sico_ir::SourceRange>,
    pub(crate) generated: bool,
}
pub(crate) struct CompiledFunction {
    pub(crate) body: Function,
    pub(crate) mappings: Vec<LocalDebugMapping>,
}
pub(crate) struct CoreDebugFunction {
    pub(crate) id: String,
    pub(crate) core_index: u32,
    pub(crate) mappings: Vec<LocalDebugMapping>,
}
pub(crate) struct CoreCompilation {
    pub(crate) bytes: Vec<u8>,
    pub(crate) functions: Vec<CoreDebugFunction>,
}
#[allow(clippy::too_many_lines)]
pub(crate) fn build_debug_artifact(
    core: &CoreCompilation,
    component_code: &[u8],
    core_module: &str,
    input: &DebugBuildInput<'_>,
) -> Result<DebugArtifact, CodegenError> {
    let source_sha256 = sha256_hex(input.source_bytes);
    let component_code_sha256 = sha256_hex(component_code);
    let core_base = embedded_guest_core_base(component_code)?;
    let body_ranges = Parser::new(0)
        .parse_all(&core.bytes)
        .filter_map(|payload| match payload {
            Ok(Payload::CodeSectionEntry(body)) => Some(Ok(body.range())),
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            CodegenError::DebugArtifact(format!("invalid emitted core module: {error}"))
        })?;
    if body_ranges.len() < core.functions.len() {
        return Err(CodegenError::DebugArtifact(
            "emitted core module lost a compiled function body".into(),
        ));
    }

    let mut functions = Vec::with_capacity(core.functions.len());
    let mut mappings = Vec::new();
    for (function, body_range) in core.functions.iter().zip(body_ranges) {
        let function_id = function.id.clone();
        functions.push(DebugFunction {
            id: function_id.clone(),
            core_module: core_module.into(),
            component_function: u64::from(function.core_index),
        });
        for local in &function.mappings {
            if local.start >= local.end {
                continue;
            }
            let instruction_start = body_range
                .start
                .checked_add(local.start)
                .and_then(|value| value.checked_add(core_base))
                .and_then(|value| u64::try_from(value).ok())
                .ok_or_else(|| CodegenError::DebugArtifact("instruction offset overflow".into()))?;
            let instruction_end = body_range
                .start
                .checked_add(local.end)
                .and_then(|value| value.checked_add(core_base))
                .and_then(|value| u64::try_from(value).ok())
                .ok_or_else(|| CodegenError::DebugArtifact("instruction offset overflow".into()))?;
            mappings.push(DebugMapping {
                core_module: core_module.into(),
                component_function: u64::from(function.core_index),
                instruction_start,
                instruction_end,
                function_id: function_id.clone(),
                source: local.source.map(|source| DebugSpan {
                    document_id: input.document_id.into(),
                    start: u64::from(source.start),
                    end: u64::from(source.end),
                }),
                call_site: None,
                inline_parent: None,
                generated: local.generated,
            });
        }
    }
    functions.sort_by(|left, right| left.id.cmp(&right.id));
    mappings.sort_by(|left, right| {
        (
            &left.core_module,
            left.component_function,
            left.instruction_start,
            left.instruction_end,
            &left.function_id,
        )
            .cmp(&(
                &right.core_module,
                right.component_function,
                right.instruction_start,
                right.instruction_end,
                &right.function_id,
            ))
    });

    let map = DebugMap {
        schema: DEBUG_MAP_SCHEMA.into(),
        binding: DebugBinding {
            source_sha256: source_sha256.clone(),
            compiler_executable_sha256: input.compiler_executable_sha256.into(),
            component_code_sha256: component_code_sha256.clone(),
        },
        coordinate_system: "utf8-byte-half-open".into(),
        documents: vec![DebugDocument {
            id: input.document_id.into(),
            sha256: source_sha256.clone(),
            byte_length: u64::try_from(input.source_bytes.len())
                .map_err(|_| CodegenError::DebugArtifact("source length overflow".into()))?,
        }],
        functions,
        mappings,
    };
    validate_debug_map(&map).map_err(|error| CodegenError::DebugArtifact(error.to_string()))?;
    let debug_map =
        canonical_json(&map).map_err(|error| CodegenError::DebugArtifact(error.to_string()))?;
    if debug_map.len() > MAX_DEBUG_MAP_BYTES {
        return Err(CodegenError::DebugArtifact(
            "debug map exceeds the 16 MiB contract".into(),
        ));
    }
    let debug_map_sha256 = sha256_hex(&debug_map);
    let link = DebugLink {
        schema: DEBUG_LINK_SCHEMA.into(),
        source_sha256: source_sha256.clone(),
        compiler_executable_sha256: input.compiler_executable_sha256.into(),
        component_code_sha256: component_code_sha256.clone(),
        debug_map_sha256: debug_map_sha256.clone(),
    };
    let component = link_component(component_code, &link)
        .map_err(|error| CodegenError::DebugArtifact(error.to_string()))?;
    let mut adapter_identities = input.adapter_identities.clone();
    let mut wit_identities = input.wit_identities.clone();
    adapter_identities.sort();
    wit_identities.sort();
    let identity = DebugIdentity {
        schema: DEBUG_IDENTITY_SCHEMA.into(),
        source: SourceIdentity {
            document_id: input.document_id.into(),
            sha256: source_sha256,
            byte_length: u64::try_from(input.source_bytes.len())
                .map_err(|_| CodegenError::DebugArtifact("source length overflow".into()))?,
            display_uri: input.display_uri.map(str::to_owned),
        },
        compiler: CompilerIdentity {
            package: input.compiler_package.into(),
            version: input.compiler_version.into(),
            executable_sha256: input.compiler_executable_sha256.into(),
        },
        language_semantics: "sico.semantics.v0".into(),
        ir_schema: sico_ir::SCHEMA.into(),
        component_code_sha256,
        component_sha256: sha256_hex(&component),
        debug_map_sha256,
        adapter_identities,
        wit_identities,
    };
    let identity = canonical_json(&identity)
        .map_err(|error| CodegenError::DebugArtifact(error.to_string()))?;
    verify_debug_artifacts(&component, &debug_map, &identity)
        .map_err(|error| CodegenError::DebugArtifact(error.to_string()))?;
    Ok(DebugArtifact {
        component,
        debug_map,
        identity,
    })
}
fn embedded_guest_core_base(component: &[u8]) -> Result<usize, CodegenError> {
    Parser::new(0)
        .parse_all(component)
        .filter_map(|payload| match payload {
            Ok(Payload::ModuleSection {
                unchecked_range, ..
            }) => Some(Ok(unchecked_range.start)),
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            CodegenError::DebugArtifact(format!("invalid emitted Component: {error}"))
        })?
        .into_iter()
        .last()
        .ok_or_else(|| CodegenError::DebugArtifact("Component has no embedded guest core".into()))
}
pub(crate) fn generated_debug_function(
    id: &str,
    core_index: u32,
    body: &Function,
) -> CoreDebugFunction {
    CoreDebugFunction {
        id: id.into(),
        core_index,
        mappings: vec![LocalDebugMapping {
            start: 0,
            end: body.byte_len(),
            source: None,
            generated: true,
        }],
    }
}
