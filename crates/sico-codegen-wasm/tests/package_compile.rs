use sico_codegen_wasm::{CodegenError, compile_package_component};
use sico_ir::{
    Block, BlockId, Function, FunctionId, Instruction, Module, Operation, Parameter, SourceRange,
    Terminator, Type, ValueId,
};

fn range() -> SourceRange {
    SourceRange { start: 0, end: 0 }
}

fn pure_echo_module() -> Module {
    let result_ty = Type::Result {
        ok: Box::new(Type::Bytes),
        error: Box::new(Type::String),
    };
    let mut module = Module::new("echo.sico", 0);
    module.functions.push(Function {
        id: FunctionId(1),
        name: "echo_bytes".into(),
        parameters: vec![Parameter {
            id: ValueId(0),
            name: "data".into(),
            ty: Type::Bytes,
            range: range(),
        }],
        return_type: result_ty.clone(),
        effects: Vec::new(),
        locals: Vec::new(),
        entry: BlockId(0),
        blocks: vec![Block {
            id: BlockId(0),
            instructions: vec![Instruction {
                result: ValueId(1),
                ty: result_ty,
                operation: Operation::Variant {
                    name: "ok".into(),
                    payload: vec![ValueId(0)],
                },
                range: range(),
            }],
            terminator: Terminator::Return(Some(ValueId(1))),
            range: range(),
        }],
        range: range(),
    });
    module
}

#[test]
fn pure_package_compilation_is_deterministic() {
    let module = pure_echo_module();
    let first = compile_package_component(&module, "echo", 1, &["echo_bytes"]).expect("compile 1");
    let second = compile_package_component(&module, "echo", 1, &["echo_bytes"]).expect("compile 2");
    assert_eq!(first, second, "package component must be byte-identical");
    assert_ne!(first, [] as [u8; 0]);
}

#[test]
fn impure_package_module_is_refused() {
    let mut module = pure_echo_module();
    module.functions[0].effects.push("fs".into());
    let err = compile_package_component(&module, "echo", 1, &["echo_bytes"]).unwrap_err();
    assert!(matches!(err, CodegenError::Unsupported { .. }), "{err:?}");
}

#[test]
fn host_intrinsic_inside_package_is_refused() {
    let mut module = pure_echo_module();
    module.functions[0].blocks[0].instructions.insert(
        0,
        Instruction {
            result: ValueId(1),
            ty: Type::U64,
            operation: Operation::Intrinsic {
                name: "sico.env.now_monotonic_ms".into(),
                arguments: Vec::new(),
            },
            range: range(),
        },
    );
    module.functions[0].blocks[0].instructions[1].result = ValueId(2);
    module.functions[0].blocks[0].terminator = Terminator::Return(Some(ValueId(2)));
    let err = compile_package_component(&module, "echo", 1, &["echo_bytes"]).unwrap_err();
    assert!(matches!(err, CodegenError::Unsupported { .. }), "{err:?}");
}

#[test]
fn missing_and_duplicate_exports_are_refused() {
    let module = pure_echo_module();
    assert!(matches!(
        compile_package_component(&module, "echo", 1, &[]),
        Err(CodegenError::Unsupported { .. })
    ));
    assert!(matches!(
        compile_package_component(&module, "echo", 1, &["does_not_exist"]),
        Err(CodegenError::Unsupported { .. })
    ));
    assert!(matches!(
        compile_package_component(&module, "echo", 1, &["echo_bytes", "echo_bytes"]),
        Err(CodegenError::Unsupported { .. })
    ));
}
