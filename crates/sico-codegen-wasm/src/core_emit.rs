use std::collections::BTreeMap;

use sico_ir::{Module as IrModule, Type, verify};
use wasm_encoder::{
    BlockType, CanonicalOption, CodeSection, ComponentBuilder, ComponentExportKind,
    ComponentValType, ExportKind, ExportSection, Function, FunctionSection, Instruction,
    MemorySection, MemoryType, Module, ModuleArg, PrimitiveValType, TypeSection, ValType,
};

use crate::canonical;
use crate::debug::{CoreCompilation, CoreDebugFunction, LocalDebugMapping};
use crate::script_emit::{
    VariantTags, async_unsupported, compile_function, is_checked_fixed_result, unsupported,
};
use crate::{CodegenError, CoreAbi};

pub(crate) fn compile_core(
    module: &IrModule,
    abi: CoreAbi,
) -> Result<CoreCompilation, CodegenError> {
    let errors = verify(module);
    if !errors.is_empty() {
        return Err(CodegenError::InvalidIr(errors));
    }
    let mut types = TypeSection::new();
    let mut functions = FunctionSection::new();
    let mut exports = ExportSection::new();
    let mut code = CodeSection::new();
    let mut debug_functions = Vec::with_capacity(module.functions.len());
    let function_indices = module
        .functions
        .iter()
        .enumerate()
        .map(|(index, function)| {
            u32::try_from(index)
                .map(|index| (function.id, index))
                .map_err(|_| CodegenError::ModuleTooLarge {
                    functions: module.functions.len(),
                })
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    let variant_tags = VariantTags::new(module, None)?;
    for (index, function) in module.functions.iter().enumerate() {
        if !function.effects.is_empty() {
            return Err(unsupported(
                &function.name,
                "effectful function without a Component host adapter",
            ));
        }
        let function_index = u32::try_from(index).map_err(|_| CodegenError::ModuleTooLarge {
            functions: module.functions.len(),
        })?;
        let params = function
            .parameters
            .iter()
            .map(|parameter| lower_parameter_type(&function.name, &parameter.ty))
            .collect::<Result<Vec<_>, _>>()?;
        let results = lower_result_type(&function.name, &function.return_type, abi)?;
        types.ty().function(params, results);
        functions.function(function_index);
        exports.export(&function.name, ExportKind::Func, function_index);
        let compiled = compile_function(function, abi, &function_indices, &variant_tags, None)?;
        code.function(&compiled.body);
        debug_functions.push(CoreDebugFunction {
            id: format!("function-{:010}", function.id.0),
            core_index: function_index,
            mappings: compiled.mappings,
        });
    }
    let mut output = Module::new();
    output.section(&types);
    output.section(&functions);
    let needs_memory = abi == CoreAbi::ComponentLift
        && module
            .functions
            .iter()
            .any(|function| is_checked_fixed_result(&function.return_type));
    let mut memories = MemorySection::new();
    if needs_memory {
        memories.memory(MemoryType {
            minimum: 1,
            maximum: None,
            memory64: false,
            shared: false,
            page_size_log2: None,
        });
        output.section(&memories);
        exports.export("memory", ExportKind::Memory, 0);
    }
    output.section(&exports);
    output.section(&code);
    Ok(CoreCompilation {
        bytes: output.finish(),
        functions: debug_functions,
    })
}
pub(crate) fn compile_component_parts(
    module: &IrModule,
) -> Result<(CoreCompilation, Vec<u8>), CodegenError> {
    let core = compile_core(module, CoreAbi::ComponentLift)?;
    let mut builder = ComponentBuilder::default();
    let core_module = builder.core_module_raw(Some("sico-core"), &core.bytes);
    let core_instance = builder.core_instantiate(
        Some("sico-core"),
        core_module,
        std::iter::empty::<(&str, ModuleArg)>(),
    );
    let core_memory = module
        .functions
        .iter()
        .any(|function| is_checked_fixed_result(&function.return_type))
        .then(|| {
            builder.core_alias_export(Some("memory"), core_instance, "memory", ExportKind::Memory)
        });

    let mut numeric_types = None;
    for function in &module.functions {
        let core_function = builder.core_alias_export(
            Some(&function.name),
            core_instance,
            &function.name,
            ExportKind::Func,
        );
        let parameters = function
            .parameters
            .iter()
            .map(|parameter| {
                component_type(
                    &mut builder,
                    &mut numeric_types,
                    &function.name,
                    &parameter.ty,
                )
                .map(|ty| (component_extern_name(&parameter.name), ty))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let result = match function.return_type {
            Type::Unit => None,
            _ => Some(component_type(
                &mut builder,
                &mut numeric_types,
                &function.name,
                &function.return_type,
            )?),
        };
        let (type_index, mut function_type) = builder.type_function(Some(&function.name));
        function_type.params(parameters.iter().map(|(name, ty)| (name.as_str(), *ty)));
        function_type.result(result);
        let options = core_memory
            .filter(|_| is_checked_fixed_result(&function.return_type))
            .map(CanonicalOption::Memory);
        let lifted = builder.lift_func(Some(&function.name), core_function, type_index, options);
        builder.export(
            component_extern_name(&function.name),
            ComponentExportKind::Func,
            lifted,
            None,
        );
    }

    Ok((core, builder.finish()))
}
fn component_extern_name(name: &str) -> String {
    name.replace('_', "-")
}
/// Maps an intrinsic to the helper functions it needs at runtime.
pub(crate) fn helper_dependencies(name: &str) -> &'static [&'static str] {
    // STEP-0131 collection helpers are monomorphized per instantiation; each
    // self-contained helper leaks its own canonical name once (bounded by the
    // closed `collection_intrinsic` grammar: 11 operations × ≤25 instantiations).
    if sico_ir::collection_intrinsic(name).is_some()
        || sico_ir::record_list_intrinsic(name).is_some()
    {
        // RFC-0047 D5 (STEP-0274): record-list monomorphs join the scalar
        // monomorphs — each self-contained helper leaks its canonical name
        // once (bounded by the module's declared flat record types).
        let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
        return Box::leak(vec![leaked].into_boxed_slice());
    }
    match name {
        "sico.json.is_valid" => &[
            "sico.json.ws",
            "sico.json.string",
            "sico.json.number",
            "sico.json.scan",
        ],
        "sico.json.get" | "sico.json.has" => &[
            "sico.json.ws",
            "sico.json.string",
            "sico.json.number",
            "sico.json.scan",
            "sico.json.find",
        ],
        "sico.json.quote" => &["sico.json.quote"],
        // RFC-0045 stdlib batch 2 (STEP-0174). `list.sort`/`min`/`max`
        // share the `sico.text.compare` helper via cross-helper calls.
        "sico.bytes.equal" => &["sico.bytes.equal"],
        // STEP-0613 O1: the inline `is_utf8` arm (STEP-0610) calls the
        // `utf8_decode` runtime helper, so a module that uses only `is_utf8`
        // (and never calls `utf8_decode` directly) must still register the
        // helper. Without this entry the backend reported the phantom
        // `stdlib helper layout` refusal for the W3-a fixture (STEP-0612 §2).
        "sico.bytes.is_utf8" => &["sico.bytes.utf8_decode"],
        "sico.text.compare" => &["sico.text.compare"],
        "sico.text.char_at" => &["sico.text.char_loc"],
        "sico.text.format" => &["sico.text.format"],
        "sico.text.ends_with" => &["sico.text.ends_with"],
        // STEP-0179: the leading-whitespace scan is emitted inline; it
        // registers no helper.
        "sico.text.leading_spaces" => &[],
        "sico.list.sort" => &["sico.list.sort", "sico.text.compare"],
        "sico.list.min" => &["sico.list.min", "sico.text.compare"],
        "sico.list.max" => &["sico.list.max", "sico.text.compare"],
        _ => INTRINSIC_HELPERS
            .iter()
            .find(|helper| **helper == name)
            .map_or(&[], |helper| std::slice::from_ref(helper)),
    }
}
/// Script standard-library intrinsics implemented by emitted helper
/// functions (STEP-0083); every other registered intrinsic is emitted inline.
const INTRINSIC_HELPERS: &[&str] = &[
    "sico.arena.enter_scratch",
    "sico.arena.exit_scratch",
    "sico.arena.push_chunk",
    "sico.bytes.concat",
    "sico.bytes.utf8_decode",
    "sico.i64.to_text",
    "sico.json.find",
    "sico.json.quote",
    "sico.json.scan",
    "sico.list.append",
    "sico.text.concat",
    "sico.text.join",
    "sico.text.split_lines",
    "sico.text.split_words",
    "sico.text.contains",
    "sico.text.ends_with",
    "sico.text.length",
    "sico.text.leading_spaces",
    "sico.text.starts_with",
    "sico.text.trim",
    "sico.u64.to_text",
];
/// `alloc(size)` forwarding to the imported transport realloc (core import 0).
pub(crate) fn emit_alloc_forwarded() -> Function {
    let mut body = Function::new(vec![]);
    body.instruction(&Instruction::I32Const(0));
    body.instruction(&Instruction::I32Const(0));
    body.instruction(&Instruction::I32Const(8));
    body.instruction(&Instruction::LocalGet(0));
    body.instruction(&Instruction::Call(0));
    body.instruction(&Instruction::End);
    body
}
/// `cabi_realloc` forwarding to the imported transport realloc (import 0).
pub(crate) fn emit_realloc_forwarded() -> Function {
    let mut body = Function::new(vec![]);
    for parameter in 0..4 {
        body.instruction(&Instruction::LocalGet(parameter));
    }
    body.instruction(&Instruction::Call(0));
    body.instruction(&Instruction::End);
    body
}
/// No-op `cabi_post_run`: the transport allocator outlives one call, and the
/// runner drops the whole Store (and memory) after every invocation.
pub(crate) fn emit_post_return_noop() -> Function {
    let mut body = Function::new(vec![]);
    body.instruction(&Instruction::End);
    body
}
/// Arena allocation with checked 32-bit arithmetic: any wrap or ceiling
/// crossing traps instead of silently corrupting memory. Mode 0 (default)
/// is the legacy upward perm bump with ceiling `min(ARENA_LIMIT, scratch
/// floor)` — identical to the historical behavior while the treadmill is
/// unused; mode 1 allocates downward from the scratch floor so per-function
/// garbage can be reclaimed by resetting the floor (STEP-0484).
pub(crate) fn emit_alloc() -> Function {
    let mut body = Function::new(vec![(3, ValType::I32)]);
    body.instruction(&Instruction::GlobalGet(2));
    body.instruction(&Instruction::I32Const(0));
    body.instruction(&Instruction::I32Ne);
    body.instruction(&Instruction::If(BlockType::Empty));
    // Scratch: trap on size > floor (underflow), then start = (floor -
    // size) & -8; trap when start crosses the perm bump; floor = start.
    body.instruction(&Instruction::LocalGet(0));
    body.instruction(&Instruction::GlobalGet(1));
    body.instruction(&Instruction::I32GtU);
    body.instruction(&Instruction::If(BlockType::Empty));
    body.instruction(&Instruction::Unreachable);
    body.instruction(&Instruction::End);
    body.instruction(&Instruction::GlobalGet(1));
    body.instruction(&Instruction::LocalGet(0));
    body.instruction(&Instruction::I32Sub);
    body.instruction(&Instruction::I32Const(-8));
    body.instruction(&Instruction::I32And);
    body.instruction(&Instruction::LocalSet(1));
    body.instruction(&Instruction::LocalGet(1));
    body.instruction(&Instruction::GlobalGet(0));
    body.instruction(&Instruction::I32LtU);
    body.instruction(&Instruction::If(BlockType::Empty));
    body.instruction(&Instruction::Unreachable);
    body.instruction(&Instruction::End);
    body.instruction(&Instruction::LocalGet(1));
    body.instruction(&Instruction::GlobalSet(1));
    body.instruction(&Instruction::Else);
    // Perm: aligned = (bump + 7) & -8; end = aligned + size; ceiling is the
    // live scratch floor (ARENA_LIMIT when the treadmill is unused).
    body.instruction(&Instruction::GlobalGet(0));
    body.instruction(&Instruction::I32Const(7));
    body.instruction(&Instruction::I32Add);
    body.instruction(&Instruction::I32Const(-8));
    body.instruction(&Instruction::I32And);
    body.instruction(&Instruction::LocalSet(1));
    body.instruction(&Instruction::LocalGet(1));
    body.instruction(&Instruction::LocalGet(0));
    body.instruction(&Instruction::I32Add);
    body.instruction(&Instruction::LocalTee(2));
    body.instruction(&Instruction::LocalGet(1));
    body.instruction(&Instruction::I32LtU);
    body.instruction(&Instruction::If(BlockType::Empty));
    body.instruction(&Instruction::Unreachable);
    body.instruction(&Instruction::End);
    body.instruction(&Instruction::LocalGet(2));
    body.instruction(&Instruction::GlobalGet(1));
    body.instruction(&Instruction::I32GtU);
    body.instruction(&Instruction::If(BlockType::Empty));
    body.instruction(&Instruction::Unreachable);
    body.instruction(&Instruction::End);
    canonical::emit_ensure_memory_end(&mut body, 2, 3);
    body.instruction(&Instruction::LocalGet(2));
    body.instruction(&Instruction::GlobalSet(0));
    body.instruction(&Instruction::End);
    body.instruction(&Instruction::LocalGet(1));
    body.instruction(&Instruction::End);
    body
}
/// Canonical `cabi_realloc` over the same bounded arena.
pub(crate) fn emit_realloc() -> Function {
    let mut body = Function::new(vec![(3, ValType::I32)]);
    // new_ptr = (heap + align - 1) & -align
    body.instruction(&Instruction::GlobalGet(0));
    body.instruction(&Instruction::LocalGet(2));
    body.instruction(&Instruction::I32Add);
    body.instruction(&Instruction::I32Const(-1));
    body.instruction(&Instruction::I32Add);
    body.instruction(&Instruction::I32Const(0));
    body.instruction(&Instruction::LocalGet(2));
    body.instruction(&Instruction::I32Sub);
    body.instruction(&Instruction::I32And);
    body.instruction(&Instruction::LocalSet(4));
    // new_end = new_ptr + new_size, checked
    body.instruction(&Instruction::LocalGet(4));
    body.instruction(&Instruction::LocalGet(3));
    body.instruction(&Instruction::I32Add);
    body.instruction(&Instruction::LocalTee(5));
    body.instruction(&Instruction::LocalGet(4));
    body.instruction(&Instruction::I32LtU);
    body.instruction(&Instruction::If(BlockType::Empty));
    body.instruction(&Instruction::Unreachable);
    body.instruction(&Instruction::End);
    // Ceiling is the live scratch floor (ARENA_LIMIT while the treadmill
    // is unused) so result marshalling can never overwrite scratch data.
    body.instruction(&Instruction::LocalGet(5));
    body.instruction(&Instruction::GlobalGet(1));
    body.instruction(&Instruction::I32GtU);
    body.instruction(&Instruction::If(BlockType::Empty));
    body.instruction(&Instruction::Unreachable);
    body.instruction(&Instruction::End);
    canonical::emit_ensure_memory_end(&mut body, 5, 6);
    body.instruction(&Instruction::LocalGet(5));
    body.instruction(&Instruction::GlobalSet(0));
    // if old_ptr != 0: memory.copy(new_ptr, old_ptr, min(old_size, new_size))
    body.instruction(&Instruction::LocalGet(0));
    body.instruction(&Instruction::If(BlockType::Empty));
    body.instruction(&Instruction::LocalGet(4));
    body.instruction(&Instruction::LocalGet(0));
    body.instruction(&Instruction::LocalGet(1));
    body.instruction(&Instruction::LocalGet(3));
    body.instruction(&Instruction::LocalGet(1));
    body.instruction(&Instruction::LocalGet(3));
    body.instruction(&Instruction::I32LtU);
    body.instruction(&Instruction::Select);
    body.instruction(&Instruction::MemoryCopy {
        dst_mem: 0,
        src_mem: 0,
    });
    body.instruction(&Instruction::End);
    body.instruction(&Instruction::LocalGet(4));
    body.instruction(&Instruction::End);
    body
}
/// `cabi_post_run`: deterministic per-call arena cleanup. Resetting the bump
/// pointer is idempotent, so a repeated cleanup cannot corrupt state. The
/// Canonical ABI passes the core function results (the return-area pointer).
pub(crate) fn emit_post_return(arena_base: u32) -> Function {
    let mut body = Function::new(Vec::new());
    body.instruction(&Instruction::I32Const(
        i32::try_from(arena_base).unwrap_or(i32::MAX),
    ));
    body.instruction(&Instruction::GlobalSet(0));
    // STEP-0484: restoring the scratch floor and mode keeps repeated
    // cleanup idempotent even after a guest left the treadmill armed.
    body.instruction(&Instruction::I32Const(
        i32::try_from(canonical::ARENA_LIMIT).unwrap_or(i32::MAX),
    ));
    body.instruction(&Instruction::GlobalSet(1));
    body.instruction(&Instruction::I32Const(0));
    body.instruction(&Instruction::GlobalSet(2));
    body.instruction(&Instruction::End);
    body
}
#[derive(Clone, Copy)]
struct NumericComponentTypes {
    i64_result: u32,
    u64_result: u32,
}
fn component_type(
    builder: &mut ComponentBuilder,
    numeric_types: &mut Option<NumericComponentTypes>,
    function: &str,
    ty: &Type,
) -> Result<ComponentValType, CodegenError> {
    match ty {
        Type::Bool => Ok(ComponentValType::Primitive(PrimitiveValType::Bool)),
        Type::Int | Type::I64 => Ok(ComponentValType::Primitive(PrimitiveValType::S64)),
        Type::U64 => Ok(ComponentValType::Primitive(PrimitiveValType::U64)),
        Type::Result { ok, error }
            if matches!(ok.as_ref(), Type::I64 | Type::U64)
                && matches!(error.as_ref(), Type::Named(name) if name == sico_ir::NUMERIC_ERROR_TYPE) =>
        {
            let types = *numeric_types.get_or_insert_with(|| define_numeric_types(builder));
            Ok(ComponentValType::Type(match ok.as_ref() {
                Type::I64 => types.i64_result,
                Type::U64 => types.u64_result,
                _ => unreachable!("guarded fixed result"),
            }))
        }
        _ => Err(unsupported(function, "non-scalar Component value")),
    }
}
fn define_numeric_types(builder: &mut ComponentBuilder) -> NumericComponentTypes {
    let (error_type, error) = builder.type_defined(Some("numeric-error"));
    error.enum_type(["overflow", "underflow", "division-by-zero"]);
    let error_type = builder.export("numeric-error", ComponentExportKind::Type, error_type, None);

    let (i64_result, result) = builder.type_defined(Some("checked-i64"));
    result.result(
        Some(ComponentValType::Primitive(PrimitiveValType::S64)),
        Some(ComponentValType::Type(error_type)),
    );
    let i64_result = builder.export("checked-i64", ComponentExportKind::Type, i64_result, None);

    let (u64_result, result) = builder.type_defined(Some("checked-u64"));
    result.result(
        Some(ComponentValType::Primitive(PrimitiveValType::U64)),
        Some(ComponentValType::Type(error_type)),
    );
    let u64_result = builder.export("checked-u64", ComponentExportKind::Type, u64_result, None);
    NumericComponentTypes {
        i64_result,
        u64_result,
    }
}
pub(crate) fn lower_parameter_type(function: &str, ty: &Type) -> Result<ValType, CodegenError> {
    match ty {
        Type::Bool => Ok(ValType::I32),
        Type::I64 | Type::U64 => Ok(ValType::I64),
        Type::Int => Err(unsupported(function, "unbounded Int parameter")),
        Type::Task(_) => Err(async_unsupported(function, "Task")),
        Type::Future(_) => Err(async_unsupported(function, "Future")),
        Type::Stream(_) => Err(async_unsupported(function, "Stream")),
        _ => Err(unsupported(function, "non-scalar parameter")),
    }
}
pub(crate) fn lower_result_type(
    function: &str,
    ty: &Type,
    abi: CoreAbi,
) -> Result<Vec<ValType>, CodegenError> {
    match ty {
        Type::Unit => Ok(Vec::new()),
        Type::Bool => Ok(vec![ValType::I32]),
        Type::Int | Type::I64 | Type::U64 => Ok(vec![ValType::I64]),
        Type::Result { ok, error }
            if matches!(ok.as_ref(), Type::I64 | Type::U64)
                && matches!(error.as_ref(), Type::Named(name) if name == sico_ir::NUMERIC_ERROR_TYPE) =>
        {
            if abi == CoreAbi::ComponentLift {
                Ok(vec![ValType::I32])
            } else {
                // STEP-0148 (A6 repair): the Direct path declares the same
                // full flat width the script profile declares — [tag, ok,
                // error] — and `emit_return`/the call site widen and re-pack
                // the packed value form at the seam.
                Ok(vec![ValType::I32, ValType::I64, ValType::I32])
            }
        }
        Type::Task(_) => Err(async_unsupported(function, "Task")),
        Type::Future(_) => Err(async_unsupported(function, "Future")),
        Type::Stream(_) => Err(async_unsupported(function, "Stream")),
        _ => Err(unsupported(function, "non-scalar result")),
    }
}
pub(crate) fn add_generated_gaps(
    mappings: &mut Vec<LocalDebugMapping>,
    first_mapping: usize,
    start: usize,
    end: usize,
    source: Option<sico_ir::SourceRange>,
) {
    let mut cursor = start;
    let mut gaps = Vec::new();
    for mapping in &mappings[first_mapping..] {
        if cursor < mapping.start {
            gaps.push(LocalDebugMapping {
                start: cursor,
                end: mapping.start,
                source,
                generated: true,
            });
        }
        cursor = cursor.max(mapping.end);
    }
    if cursor < end {
        gaps.push(LocalDebugMapping {
            start: cursor,
            end,
            source,
            generated: true,
        });
    }
    mappings.extend(gaps);
}
