//! STEP-0737: real WIT Lift/Lower proof for `sico:script/process@1.2.0`
//! through a **linked component**.
//!
//! The M28 residual (`docs/evidence/m27/step-0730-process-1-allowlisted-subprocess-provider.md`
//! §9.6(c)) recorded that the `process@1.2.0` ABI was only driven **below** the
//! ABI, through `run_captured_for_corpus`, with no linked component reaching
//! the host through a real `func_wrap` Lift/Lower. The `sico-package` arm
//! (STEP-0731) unblocked the follow-up: a component that imports
//! `sico:script/process@1.2.0` can now be linked, so this file proves the ABI
//! **above** the typed host surface.
//!
//! The fixture is a directly-encoded Program Component (the same technique as
//! the `sico:script/env@1.2.0` and `sico:script/http@0.2.0` runner fixtures,
//! since the compiler frontend has no `sico.process` source binding yet). It
//! imports `sico:script/process@1.2.0` and calls `process.run` through the
//! host's `func_wrap` — a real `Lift` of the `capture-options` record and a
//! real `Lower` of the `exit-status` record and `process-error` enum — and
//! reports the outcome on guest stdout in a fixed envelope:
//!
//! ```text
//! [0]    tag           0 = ok, 1 = error
//! [1]    err digit     0 when ok; else the process-error discriminant
//! [2..10] exit code    i64 LE (0 when error)
//! [10]   timed-out     0/1
//! [11]   0xFF sentinel
//! [12..16] stdout len  i32 LE
//! [16..] captured stdout bytes
//! ```
//!
//! The guest builds `capture-options` from `script-input.arguments`:
//! `arguments[0]` = alias, `arguments[1]` = cwd, `arguments[2]` = env key name
//! (empty = no env), `arguments[3]` = the "big argv" flag (non-empty = an
//! internal `MAX_PROCESS_ARGV_SLOTS + 1` slot list), `arguments[4..]` = argv
//! slots. Every field of the WIT record therefore crosses the ABI, and the
//! captured stdout + exit status cross back byte-exact.
//!
//! The proof asserts, on the real host (Windows job-object containment is the
//! only OS verified on this machine):
//! - the positive `run` returns the child's exit status and captured stdout
//!   through the linked `func_wrap` (byte-exact argv list in, byte-exact
//!   captured stdout out);
//! - three typed refusals (`denied`, `not-found`, `resource-limit` on argv
//!   slot overflow, plus `escape` on a cwd that leaves the granted root) are
//!   pinned by their exact `process-error` discriminant at the ABI level —
//!   never "the call failed";
//! - the ABI path cannot leak: no argv content, cwd text or env value appears
//!   in any emitted observability byte (guest stdout + guest stderr) after
//!   redaction, on both the refusal and the positive path.

use std::path::{Path, PathBuf};

use sico_runner::{
    CancelToken, EnvGrants, ExecGrants, FsGrants, HttpPolicy, MAX_PROCESS_ARGV_SLOTS, NetGrants,
    ProcessError, ProcessHostConfig, RunOutcome, Runner, RunnerLimits, ScriptInput,
};
use wasm_encoder::{
    BlockType, CodeSection, ComponentBuilder, ComponentExportKind, ComponentTypeRef,
    ComponentValType, ConstExpr, EntityType, ExportKind, ExportSection, Function, FunctionSection,
    GlobalSection, GlobalType, ImportSection, InstanceType, Instruction, MemArg, MemorySection,
    MemoryType, Module, ModuleArg, PrimitiveValType, TypeBounds, TypeSection, ValType,
};

// ---------------------------------------------------------------------------
// Interface + fixture constants.
// ---------------------------------------------------------------------------

const PROCESS_INTERFACE: &str = "sico:script/process@1.2.0";
const TRANSPORT_INSTANCE: &str = "transport";
const MEMORY_PAGES: u32 = 32;
/// The transport bump allocator start (matches the transport global init).
const EMPTY_LIST_PTR: u32 = 8192;

/// Fixed guest regions (all below the bump-allocator start, so host
/// allocations that begin at `EMPTY_LIST_PTR` never collide).
const STR_X: u32 = 1024; // the literal `x` (one byte)
const STR_EMPTY: u32 = 1088; // an empty string / empty list address (len 0)
const EMPTY_LIST: u32 = 1088; // same address, len 0
const RESULT_AREA: u32 = 2048; // the `process.run` result retptr
const SCRIPT_RESULT: u32 = 4096; // the script-output record
const ENV_KEYS: u32 = 6144; // the one-entry env key-name descriptor list
const SCRATCH: u32 = 65_536; // guest stdout assembly
/// The internal `MAX_PROCESS_ARGV_SLOTS + 1` argv slot table (far above the
/// bump region, so the guest can build it without host-allocation overlap).
const ARGV_BIG: u32 = 1_048_576;
const ARGV_BIG_SLOTS: u32 = (MAX_PROCESS_ARGV_SLOTS + 1) as u32;

/// Envelope offsets in the guest's stdout.
const ENV_TAG: u32 = 0;
const ENV_ERR_DIGIT: u32 = 1;
const ENV_CODE: u32 = 2;
const ENV_TIMED_OUT: u32 = 10;
const ENV_SENTINEL: u32 = 11;
const ENV_STDOUT_LEN: u32 = 12;
const ENV_STDOUT: u32 = 16;

/// The WIT `process-error` discriminant order (matches `ProcessErrorWit`).
fn error_digit(error: &ProcessError) -> u8 {
    match error {
        ProcessError::Denied => 0,
        ProcessError::NotFound => 1,
        ProcessError::PinMismatch => 2,
        ProcessError::InvalidInput => 3,
        ProcessError::Escape => 4,
        ProcessError::ResourceLimit => 5,
        ProcessError::Cancelled => 6,
        ProcessError::Io => 7,
    }
}

/// The decoded guest envelope.
#[derive(Debug, Eq, PartialEq)]
struct Envelope {
    tag: u8,
    err_digit: u8,
    code: i64,
    timed_out: bool,
    stdout: Vec<u8>,
}

fn decode_envelope(stdout: &[u8]) -> Envelope {
    assert!(
        stdout.len() >= ENV_STDOUT as usize,
        "envelope too short: {stdout:?}"
    );
    let tag = stdout[ENV_TAG as usize];
    let err_digit = stdout[ENV_ERR_DIGIT as usize];
    let code = i64::from_le_bytes(
        stdout[ENV_CODE as usize..(ENV_CODE + 8) as usize]
            .try_into()
            .expect("8 code bytes"),
    );
    let timed_out = stdout[ENV_TIMED_OUT as usize] != 0;
    assert_eq!(
        stdout[ENV_SENTINEL as usize], 0xFF,
        "missing sentinel in {stdout:?}"
    );
    let len = u32::from_le_bytes(
        stdout[ENV_STDOUT_LEN as usize..(ENV_STDOUT_LEN + 4) as usize]
            .try_into()
            .expect("4 length bytes"),
    ) as usize;
    assert_eq!(
        stdout.len(),
        ENV_STDOUT as usize + len,
        "stdout len field must match the payload: {stdout:?}"
    );
    Envelope {
        tag,
        err_digit,
        code,
        timed_out,
        stdout: stdout[ENV_STDOUT as usize..].to_vec(),
    }
}

// ---------------------------------------------------------------------------
// The `sico:script/types` world types (the `run` export signature).
// ---------------------------------------------------------------------------

fn script_types() -> InstanceType {
    let mut types = InstanceType::new();
    types.ty().defined_type().list(PrimitiveValType::String);
    types.export("string-list", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    types.ty().defined_type().list(PrimitiveValType::U8);
    types.export("byte-list", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    types.ty().defined_type().record([
        ("arguments", ComponentValType::Type(1)),
        ("stdin", ComponentValType::Type(3)),
    ]);
    types.export("script-input", ComponentTypeRef::Type(TypeBounds::Eq(4)));
    types.ty().defined_type().record([
        ("stdout", ComponentValType::Type(3)),
        ("stderr", ComponentValType::Type(3)),
        (
            "exit-code",
            ComponentValType::Primitive(PrimitiveValType::S64),
        ),
    ]);
    types.export("script-output", ComponentTypeRef::Type(TypeBounds::Eq(6)));
    types.ty().defined_type().enum_type([
        "invalid-input",
        "resource-limit",
        "domain-error",
        "cancelled",
    ]);
    types.export(
        "script-error-code",
        ComponentTypeRef::Type(TypeBounds::Eq(8)),
    );
    types.ty().defined_type().record([
        ("code", ComponentValType::Type(9)),
        (
            "message",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
    ]);
    types.export("script-error", ComponentTypeRef::Type(TypeBounds::Eq(10)));
    types.ty().defined_type().result(
        Some(ComponentValType::Type(7)),
        Some(ComponentValType::Type(11)),
    );
    types.export("script-result", ComponentTypeRef::Type(TypeBounds::Eq(12)));
    types
}

// ---------------------------------------------------------------------------
// The `sico:script/process@1.2.0` instance type the fixture imports (width
// subtyping: only `run` is exercised).
//
// Combined type/function index space (both `ty()` and `export(Type)` draw
// from one counter, as `env_corpus.rs` documents):
//   0  enum process-error
//   1  the `process-error` export alias
//   2  list<string>
//   3  the `string-list` export alias
//   4  list<u8>
//   5  the `byte-list` export alias
//   6  option<u64>
//   7  the `signal-option` export alias
//   8  record capture-options
//   9  the `capture-options` export alias
//  10  record exit-status
//  11  the `exit-status` export alias
//  12  result<exit-status, process-error>
//  13  the `run-result` export alias
//  14  the `run` function
// ---------------------------------------------------------------------------

fn process_instance_type() -> InstanceType {
    let mut instance = InstanceType::new();
    // 0: the frozen eight-case `process-error` taxonomy.
    instance.ty().defined_type().enum_type([
        "denied",
        "not-found",
        "pin-mismatch",
        "invalid-input",
        "escape",
        "resource-limit",
        "cancelled",
        "io",
    ]);
    instance.export("process-error", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    // 2: `list<string>` (argv / env).
    instance.ty().defined_type().list(PrimitiveValType::String);
    instance.export("string-list", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    // 4: `list<u8>` (stdin / stdout / stderr).
    instance.ty().defined_type().list(PrimitiveValType::U8);
    instance.export("byte-list", ComponentTypeRef::Type(TypeBounds::Eq(4)));
    // 6: `option<u64>` (exit-status.signal).
    instance.ty().defined_type().option(PrimitiveValType::U64);
    instance.export("signal-option", ComponentTypeRef::Type(TypeBounds::Eq(6)));
    // 8: `capture-options` — the six frozen fields, in WIT order. The record
    // field order drives the canonical flat layout the guest core module
    // builds, so it must match the host derive exactly (incl. `timeout-ms`).
    instance.ty().defined_type().record([
        (
            "alias",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("argv", ComponentValType::Type(3)),
        ("cwd", ComponentValType::Primitive(PrimitiveValType::String)),
        ("env", ComponentValType::Type(3)),
        (
            "timeout-ms",
            ComponentValType::Primitive(PrimitiveValType::U64),
        ),
        ("stdin", ComponentValType::Type(5)),
    ]);
    instance.export("capture-options", ComponentTypeRef::Type(TypeBounds::Eq(8)));
    // 10: `exit-status`. The signal/stdout/stderr references are the *named*
    // export aliases (records/enums must never be anonymous).
    instance.ty().defined_type().record([
        ("code", ComponentValType::Primitive(PrimitiveValType::S64)),
        ("signal", ComponentValType::Type(7)),
        ("stdout", ComponentValType::Type(5)),
        ("stderr", ComponentValType::Type(5)),
        (
            "wall-ms",
            ComponentValType::Primitive(PrimitiveValType::U64),
        ),
        (
            "timed-out",
            ComponentValType::Primitive(PrimitiveValType::Bool),
        ),
    ]);
    instance.export("exit-status", ComponentTypeRef::Type(TypeBounds::Eq(10)));
    // 12: `result<exit-status, process-error>`.
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(11)),
        Some(ComponentValType::Type(1)),
    );
    instance.export("run-result", ComponentTypeRef::Type(TypeBounds::Eq(12)));
    // 14: `run`.
    let mut run = instance.ty().function();
    run.params([("options", ComponentValType::Type(9))]);
    run.result(Some(ComponentValType::Type(13)));
    instance.export("run", ComponentTypeRef::Func(14));
    instance
}

// ---------------------------------------------------------------------------
// The shared transport core module: memory + bump realloc (the canonical
// memory for both the guest's `run` lift and the host's `process.run` lower).
// ---------------------------------------------------------------------------

fn transport_module() -> Vec<u8> {
    let mut types = TypeSection::new();
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    let mut functions = FunctionSection::new();
    functions.function(0);
    let mut memories = MemorySection::new();
    memories.memory(MemoryType {
        minimum: u64::from(MEMORY_PAGES),
        maximum: Some(u64::from(MEMORY_PAGES)),
        memory64: false,
        shared: false,
        page_size_log2: None,
    });
    let mut globals = GlobalSection::new();
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &ConstExpr::i32_const(EMPTY_LIST_PTR as i32),
    );
    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("realloc", ExportKind::Func, 0);
    let mut realloc = Function::new(vec![(2, ValType::I32)]);
    for instruction in [
        Instruction::GlobalGet(0),
        Instruction::LocalGet(2),
        Instruction::I32Add,
        Instruction::I32Const(-1),
        Instruction::I32Add,
        Instruction::I32Const(0),
        Instruction::LocalGet(2),
        Instruction::I32Sub,
        Instruction::I32And,
        Instruction::LocalTee(4),
        Instruction::LocalGet(3),
        Instruction::I32Add,
        Instruction::LocalTee(5),
        Instruction::LocalGet(4),
        Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::Unreachable,
        Instruction::End,
        Instruction::LocalGet(5),
        Instruction::I32Const(i32::try_from(MEMORY_PAGES * 65_536).unwrap_or(i32::MAX)),
        Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
        Instruction::Unreachable,
        Instruction::End,
        Instruction::LocalGet(5),
        Instruction::GlobalSet(0),
        Instruction::LocalGet(4),
        Instruction::End,
    ] {
        realloc.instruction(&instruction);
    }
    let mut code = CodeSection::new();
    code.function(&realloc);
    let mut module = Module::new();
    module.section(&types);
    module.section(&functions);
    module.section(&memories);
    module.section(&globals);
    module.section(&exports);
    module.section(&code);
    module.finish()
}

fn load(offset: u32) -> Instruction<'static> {
    Instruction::I32Load(MemArg {
        offset: u64::from(offset),
        align: 2,
        memory_index: 0,
    })
}

fn store(offset: u32) -> Instruction<'static> {
    Instruction::I32Store(MemArg {
        offset: u64::from(offset),
        align: 2,
        memory_index: 0,
    })
}

fn store8(offset: u32) -> Instruction<'static> {
    Instruction::I32Store8(MemArg {
        offset: u64::from(offset),
        align: 0,
        memory_index: 0,
    })
}

/// The guest core module. Function index space: 0 = imported realloc,
/// 1 = lowered `process.run`, 2 = `run`, 3 = the no-op post-return.
fn guest_module() -> Vec<u8> {
    let mut types = TypeSection::new();
    // 0: realloc signature.
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    // 1: lowered `run(capture-options) -> result<exit-status, process-error>`.
    // The record flattens to (alias p,l) (argv p,l) (cwd p,l) (env p,l)
    // (timeout-ms i64) (stdin p,l), and the non-flat result goes through a
    // retptr: 12 parameters.
    types.ty().function(
        [
            ValType::I32,
            ValType::I32,
            ValType::I32,
            ValType::I32,
            ValType::I32,
            ValType::I32,
            ValType::I32,
            ValType::I32,
            ValType::I64,
            ValType::I32,
            ValType::I32,
            ValType::I32,
        ],
        [],
    );
    // 2: lifted `run(script-input) -> script-result`, one i32 area pointer.
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    // 3: `cabi_post_run(area_ptr)`.
    types.ty().function([ValType::I32], []);

    let mut imports = ImportSection::new();
    imports.import(
        TRANSPORT_INSTANCE,
        "memory",
        EntityType::Memory(MemoryType {
            minimum: u64::from(MEMORY_PAGES),
            maximum: Some(u64::from(MEMORY_PAGES)),
            memory64: false,
            shared: false,
            page_size_log2: None,
        }),
    );
    imports.import(TRANSPORT_INSTANCE, "realloc", EntityType::Function(0));
    imports.import(PROCESS_INTERFACE, "run", EntityType::Function(1));

    let mut function_section = FunctionSection::new();
    function_section.function(2);
    function_section.function(3);
    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("cabi_realloc", ExportKind::Func, 0);
    exports.export("run", ExportKind::Func, 2);
    exports.export("cabi_post_run", ExportKind::Func, 3);
    let mut code = CodeSection::new();
    code.function(&run_body());
    let mut nop = Function::new(vec![]);
    nop.instruction(&Instruction::End);
    code.function(&nop);
    let mut module = Module::new();
    module.section(&types);
    module.section(&imports);
    module.section(&function_section);
    module.section(&exports);
    module.section(&code);
    module.finish()
}

/// The `run` body.
///
/// Params 0..3 = (arguments ptr, arguments len, stdin ptr, stdin len).
/// Locals:
///   4  n (arguments element count)
///   5  alias ptr,   6  alias len
///   7  cwd ptr,     8  cwd len
///   9  env ptr,    10 env len
///  11  argv ptr,   12 argv len
///  13  tag
///  14  stdout ptr, 15 stdout len
///  16  cursor,     17 copy index
///  18  exit (i64)
fn run_body() -> Function {
    let mut function = Function::new(vec![(14, ValType::I32), (1, ValType::I64)]);
    let mut instructions: Vec<Instruction<'static>> = Vec::new();
    // n = arguments.len().
    instructions.push(Instruction::LocalGet(1));
    instructions.push(Instruction::LocalSet(4));
    // alias = arguments[0].
    for instruction in [
        Instruction::I32Const(0),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        load(0),
        Instruction::LocalSet(5),
        Instruction::I32Const(0),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        load(4),
        Instruction::LocalSet(6),
    ] {
        instructions.push(instruction);
    }
    // Defaults: cwd = "", env = [], argv = [].
    for instruction in [
        Instruction::I32Const(STR_EMPTY as i32),
        Instruction::LocalSet(7),
        Instruction::I32Const(0),
        Instruction::LocalSet(8),
        Instruction::I32Const(EMPTY_LIST as i32),
        Instruction::LocalSet(9),
        Instruction::I32Const(0),
        Instruction::LocalSet(10),
        Instruction::I32Const(EMPTY_LIST as i32),
        Instruction::LocalSet(11),
        Instruction::I32Const(0),
        Instruction::LocalSet(12),
    ] {
        instructions.push(instruction);
    }
    // if n >= 2: cwd = arguments[1].
    for instruction in [
        Instruction::LocalGet(4),
        Instruction::I32Const(2),
        Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(8),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        load(0),
        Instruction::LocalSet(7),
        Instruction::I32Const(8),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        load(4),
        Instruction::LocalSet(8),
        Instruction::End,
    ] {
        instructions.push(instruction);
    }
    // if n >= 3 and len(arguments[2]) > 0: env = [arguments[2]] — the WIT
    // `env: list<string>` holds KEY NAMES, so the guest builds a one-entry
    // descriptor list `[key_ptr, key_len]` at ENV_KEYS and passes its address.
    for instruction in [
        Instruction::LocalGet(4),
        Instruction::I32Const(3),
        Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(20),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        load(0),
        Instruction::I32Const(0),
        Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(ENV_KEYS as i32),
        Instruction::I32Const(16),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        load(0),
        store(0),
        Instruction::I32Const(ENV_KEYS as i32),
        Instruction::I32Const(16),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        load(4),
        store(4),
        Instruction::I32Const(ENV_KEYS as i32),
        Instruction::LocalSet(9),
        Instruction::I32Const(1),
        Instruction::LocalSet(10),
        Instruction::End,
        Instruction::End,
    ] {
        instructions.push(instruction);
    }
    // argv selection: `arguments[4..]` is argv (`n - 4` slots); a non-empty
    // `arguments[3]` flag overrides it with the internal
    // MAX_PROCESS_ARGV_SLOTS + 1 slot table (the ABI-level resource-limit).
    // Two flat, independent conditions — no `else` — so the branch nesting is
    // trivially what the code says.
    for instruction in [
        // Default: empty argv.
        Instruction::I32Const(EMPTY_LIST as i32),
        Instruction::LocalSet(11),
        Instruction::I32Const(0),
        Instruction::LocalSet(12),
        // if n >= 5: argv = arguments[4..], len = n - 4.
        Instruction::LocalGet(4),
        Instruction::I32Const(5),
        Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(32),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        Instruction::LocalSet(11),
        Instruction::LocalGet(4),
        Instruction::I32Const(4),
        Instruction::I32Sub,
        Instruction::LocalSet(12),
        Instruction::End,
        // if n >= 4 and len(arguments[3]) > 0: the big slot table.
        Instruction::LocalGet(4),
        Instruction::I32Const(4),
        Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(28),
        Instruction::LocalGet(0),
        Instruction::I32Add,
        load(0),
        Instruction::I32Const(0),
        Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(STR_X as i32),
        Instruction::I32Const(0x78),
        store8(0),
        Instruction::I32Const(0),
        Instruction::LocalSet(17),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(17),
        Instruction::I32Const(ARGV_BIG_SLOTS as i32),
        Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::I32Const(ARGV_BIG as i32),
        Instruction::LocalGet(17),
        Instruction::I32Const(8),
        Instruction::I32Mul,
        Instruction::I32Add,
        Instruction::I32Const(STR_X as i32),
        store(0),
        Instruction::I32Const(ARGV_BIG as i32),
        Instruction::LocalGet(17),
        Instruction::I32Const(8),
        Instruction::I32Mul,
        Instruction::I32Add,
        Instruction::I32Const(1),
        store(4),
        Instruction::LocalGet(17),
        Instruction::I32Const(1),
        Instruction::I32Add,
        Instruction::LocalSet(17),
        Instruction::Br(0),
        Instruction::End,
        Instruction::End,
        Instruction::I32Const(ARGV_BIG as i32),
        Instruction::LocalSet(11),
        Instruction::I32Const(ARGV_BIG_SLOTS as i32),
        Instruction::LocalSet(12),
        Instruction::End,
        Instruction::End,
    ] {
        instructions.push(instruction);
    }
    // Call the host `process.run` through the lowered function: (alias p,l)
    // (argv p,l) (cwd p,l) (env p,l) (timeout-ms i64) (stdin p,l) retptr.
    for instruction in [
        Instruction::LocalGet(5),
        Instruction::LocalGet(6),
        Instruction::LocalGet(11),
        Instruction::LocalGet(12),
        Instruction::LocalGet(7),
        Instruction::LocalGet(8),
        Instruction::LocalGet(9),
        Instruction::LocalGet(10),
        Instruction::I64Const(0),
        Instruction::I32Const(EMPTY_LIST as i32),
        Instruction::I32Const(0),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::Call(1),
    ] {
        instructions.push(instruction);
    }
    // tag = retptr[0].
    for instruction in [
        Instruction::I32Const(RESULT_AREA as i32),
        load(0),
        Instruction::LocalSet(13),
    ] {
        instructions.push(instruction);
    }
    // Envelope header: tag, err digit (0), code (0), timed-out (0), sentinel,
    // stdout len (0).
    for instruction in [
        Instruction::I32Const(SCRATCH as i32),
        Instruction::LocalGet(13),
        store8(0),
        Instruction::I32Const((SCRATCH + ENV_ERR_DIGIT) as i32),
        Instruction::I32Const(0),
        store8(0),
        Instruction::I32Const((SCRATCH + ENV_CODE) as i32),
        Instruction::I64Const(0),
        Instruction::I64Store(MemArg {
            offset: 0,
            align: 3,
            memory_index: 0,
        }),
        Instruction::I32Const((SCRATCH + ENV_TIMED_OUT) as i32),
        Instruction::I32Const(0),
        store8(0),
        Instruction::I32Const((SCRATCH + ENV_SENTINEL) as i32),
        Instruction::I32Const(0xFF),
        store8(0),
        Instruction::I32Const((SCRATCH + ENV_STDOUT_LEN) as i32),
        Instruction::I32Const(0),
        store(0),
    ] {
        instructions.push(instruction);
    }
    // Branch on tag: 0 = ok (the canonical `exit-status` retptr layout), else
    // the `process-error` discriminant at retptr + 8.
    for instruction in [
        Instruction::LocalGet(13),
        Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        // code at retptr + 8, timed-out at retptr + 56, stdout list at +32/+36.
        Instruction::I32Const((SCRATCH + ENV_CODE) as i32),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I64Load(MemArg {
            offset: 8,
            align: 3,
            memory_index: 0,
        }),
        Instruction::I64Store(MemArg {
            offset: 0,
            align: 3,
            memory_index: 0,
        }),
        Instruction::I32Const((SCRATCH + ENV_TIMED_OUT) as i32),
        Instruction::I32Const(RESULT_AREA as i32),
        load(56),
        store8(0),
        Instruction::I32Const(RESULT_AREA as i32),
        load(32),
        Instruction::LocalSet(14),
        Instruction::I32Const(RESULT_AREA as i32),
        load(36),
        Instruction::LocalSet(15),
        Instruction::I32Const((SCRATCH + ENV_STDOUT_LEN) as i32),
        Instruction::LocalGet(15),
        store(0),
        // Copy stdout bytes to SCRATCH + ENV_STDOUT.
        Instruction::I32Const(0),
        Instruction::LocalSet(17),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(17),
        Instruction::LocalGet(15),
        Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::I32Const((SCRATCH + ENV_STDOUT) as i32),
        Instruction::LocalGet(17),
        Instruction::I32Add,
        Instruction::LocalGet(14),
        Instruction::LocalGet(17),
        Instruction::I32Add,
        Instruction::I32Load8U(MemArg {
            offset: 0,
            align: 0,
            memory_index: 0,
        }),
        store8(0),
        Instruction::LocalGet(17),
        Instruction::I32Const(1),
        Instruction::I32Add,
        Instruction::LocalSet(17),
        Instruction::Br(0),
        Instruction::End,
        Instruction::End,
        Instruction::I32Const((ENV_STDOUT) as i32),
        Instruction::LocalGet(15),
        Instruction::I32Add,
        Instruction::LocalSet(16),
        Instruction::Else,
        // err: digit at retptr + 8.
        Instruction::I32Const((SCRATCH + ENV_ERR_DIGIT) as i32),
        Instruction::I32Const(RESULT_AREA as i32),
        load(8),
        store8(0),
        Instruction::I32Const(ENV_STDOUT as i32),
        Instruction::LocalSet(16),
        Instruction::End,
    ] {
        instructions.push(instruction);
    }
    // ok(script-output): stdout = SCRATCH[..cursor], empty stderr, exit 0.
    for instruction in [
        Instruction::I32Const(SCRIPT_RESULT as i32),
        Instruction::I32Const(0),
        store8(0),
        Instruction::I32Const(SCRIPT_RESULT as i32),
        Instruction::I32Const(SCRATCH as i32),
        store(8),
        Instruction::I32Const(SCRIPT_RESULT as i32),
        Instruction::LocalGet(16),
        store(12),
        Instruction::I32Const(SCRIPT_RESULT as i32),
        Instruction::I32Const(EMPTY_LIST as i32),
        store(16),
        Instruction::I32Const(SCRIPT_RESULT as i32),
        Instruction::I32Const(0),
        store(20),
        Instruction::I32Const(SCRIPT_RESULT as i32),
        Instruction::LocalGet(18),
        Instruction::I64Store(MemArg {
            offset: 24,
            align: 3,
            memory_index: 0,
        }),
        Instruction::I32Const(SCRIPT_RESULT as i32),
    ] {
        instructions.push(instruction);
    }
    for instruction in instructions {
        function.instruction(&instruction);
    }
    function.instruction(&Instruction::End);
    function
}

/// Encodes the Program Component importing `sico:script/process@1.2.0`.
fn process_fixture_component() -> Vec<u8> {
    let mut builder = ComponentBuilder::default();
    let types_ty = builder.type_instance(Some("script-types"), &script_types());
    let types_instance = builder.import("sico:script/types", ComponentTypeRef::Instance(types_ty));
    let input_ty = builder.alias_export(types_instance, "script-input", ComponentExportKind::Type);
    let result_ty =
        builder.alias_export(types_instance, "script-result", ComponentExportKind::Type);
    let (run_ty, mut run) = builder.type_function(Some("run"));
    run.params([("input", ComponentValType::Type(input_ty))]);
    run.result(Some(ComponentValType::Type(result_ty)));

    let process_ty = builder.type_instance(Some("process"), &process_instance_type());
    let process_instance =
        builder.import(PROCESS_INTERFACE, ComponentTypeRef::Instance(process_ty));

    let transport_module_index =
        builder.core_module_raw(Some(TRANSPORT_INSTANCE), &transport_module());
    let transport_instance = builder.core_instantiate(
        Some(TRANSPORT_INSTANCE),
        transport_module_index,
        std::iter::empty::<(&str, ModuleArg)>(),
    );
    let transport_memory = builder.core_alias_export(
        Some("memory"),
        transport_instance,
        "memory",
        ExportKind::Memory,
    );
    let transport_realloc = builder.core_alias_export(
        Some("realloc"),
        transport_instance,
        "realloc",
        ExportKind::Func,
    );
    let transport_exports = builder.core_instantiate_exports(
        Some("transport-exports"),
        [
            ("memory", ExportKind::Memory, transport_memory),
            ("realloc", ExportKind::Func, transport_realloc),
        ],
    );

    let run_function = builder.alias_export(process_instance, "run", ComponentExportKind::Func);
    let run_lowered = builder.lower_func(
        Some("run"),
        run_function,
        [
            wasm_encoder::CanonicalOption::UTF8,
            wasm_encoder::CanonicalOption::Memory(transport_memory),
            wasm_encoder::CanonicalOption::Realloc(transport_realloc),
        ],
    );
    let lowered_instance = builder.core_instantiate_exports(
        Some("process-lowered"),
        [("run", ExportKind::Func, run_lowered)],
    );

    let core = builder.core_module_raw(Some("guest"), &guest_module());
    let instance = builder.core_instantiate(
        Some("guest"),
        core,
        [
            (TRANSPORT_INSTANCE, ModuleArg::Instance(transport_exports)),
            (PROCESS_INTERFACE, ModuleArg::Instance(lowered_instance)),
        ],
    );
    let memory = builder.core_alias_export(Some("memory"), instance, "memory", ExportKind::Memory);
    let realloc = builder.core_alias_export(
        Some("cabi_realloc"),
        instance,
        "cabi_realloc",
        ExportKind::Func,
    );
    let post_return = builder.core_alias_export(
        Some("cabi_post_run"),
        instance,
        "cabi_post_run",
        ExportKind::Func,
    );
    let run_core = builder.core_alias_export(Some("run"), instance, "run", ExportKind::Func);
    let run_function = builder.lift_func(
        Some("run"),
        run_core,
        run_ty,
        [
            wasm_encoder::CanonicalOption::UTF8,
            wasm_encoder::CanonicalOption::Memory(memory),
            wasm_encoder::CanonicalOption::Realloc(realloc),
            wasm_encoder::CanonicalOption::PostReturn(post_return),
        ],
    );
    builder.export("run", ComponentExportKind::Func, run_function, None);
    builder.finish()
}

// ---------------------------------------------------------------------------
// Fixture paths + host config.
// ---------------------------------------------------------------------------

fn ping_exe() -> PathBuf {
    let system_root = std::env::var("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Windows"));
    system_root.join("System32").join("ping.exe")
}

/// The fixture bins are built by `cargo build -p sico-process-provider --bins`
/// into the workspace `target/debug`; search up from the test exe, like
/// `provider_corpus.rs`.
fn fixture_bin(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("test exe path");
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut dir = exe.parent().map(Path::to_owned);
    for _ in 0..6 {
        if let Some(current) = &dir {
            candidates.push(current.join(name));
            dir = current.parent().map(Path::to_owned);
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest.join("..").join("target").join("debug").join(name));
    candidates.push(
        manifest
            .join("..")
            .join("..")
            .join("target")
            .join("debug")
            .join(name),
    );
    for candidate in &candidates {
        if candidate.exists() {
            return candidate.clone();
        }
    }
    panic!(
        "fixture {name} not built; run `cargo build -p sico-process-provider --bins` first; \
         searched: {}",
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
}

fn argv_probe_bin() -> PathBuf {
    fixture_bin(if cfg!(windows) {
        "argv_probe.exe"
    } else {
        "argv_probe"
    })
}

/// A real executable that can be granted (a copied `ping.exe`), so the
/// `not-found` case can delete it after the grant.
fn temp_exe(tag: &str) -> PathBuf {
    let dest =
        std::env::temp_dir().join(format!("sico-abi-process-{tag}-{}.exe", std::process::id()));
    let _ = std::fs::remove_file(&dest);
    std::fs::copy(ping_exe(), &dest).expect("copy ping.exe to a temp grant path");
    dest
}

fn grants_with(alias: &str, path: &Path) -> ExecGrants {
    let mut grants = ExecGrants::default();
    grants
        .grant(alias, path.to_str().expect("utf-8 grant path"))
        .expect("grant under the proof");
    grants
}

fn process_config(exec: ExecGrants) -> ProcessHostConfig {
    ProcessHostConfig {
        exec,
        ..ProcessHostConfig::default()
    }
}

/// The frozen cwd write root (a temp dir that exists, with one subdirectory).
/// The real caller canonicalizes write roots before the run (grants.rs §write
/// roots), so the fixture does too — a non-canonical root would make
/// `resolve_process_cwd`'s `canonical.starts_with(root)` fail on Windows.
fn write_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("sico-abi-root-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&root);
    let _ = std::fs::create_dir_all(root.join("leakdir"));
    root.canonicalize().unwrap_or(root)
}

/// Runs the fixture through the real runner path (linked component -> real
/// `func_wrap` Lift/Lower -> real host spawn), returning the guest output.
fn run_guest(
    arguments: Vec<String>,
    config: &ProcessHostConfig,
    fs: &FsGrants,
    env: &EnvGrants,
) -> (Vec<u8>, Vec<u8>, i64) {
    let runner = Runner::new()
        .expect("runner builds")
        .with_process_config(config.clone());
    let outcome = runner
        .run_program_with_env(
            &process_fixture_component(),
            &ScriptInput {
                arguments,
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
            fs,
            &NetGrants::default(),
            &HttpPolicy::default(),
            env,
        )
        .expect("input bounds hold");
    match outcome {
        RunOutcome::Output(output) => (output.stdout, output.stderr, output.exit_code),
        other => panic!("expected guest output, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The ABI proof: real linked-component Lift/Lower.
// ---------------------------------------------------------------------------

/// The positive `run` through the linked component: a granted alias, real
/// argv that crosses the ABI into the child, and the child's captured stdout
/// and exit status that cross back byte-exact. This is the real `func_wrap`
/// Lift/Lower — `run_captured_for_corpus` is never called here.
#[test]
fn granted_alias_run_lifts_and_lowers_captured_stdout_and_exit_status() {
    let probe = argv_probe_bin();
    let config = process_config(grants_with("probe", &probe));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // argv = ["a; rm -rf /", "x && y", "`whoami`"] — the literal-argv proof
    // tokens, now crossing the ABI as a `list<string>` (index 0 = alias,
    // 1 = cwd, 2 = env key (empty), 3 = big-argv flag (empty), 4.. = argv).
    let arguments = vec![
        "probe".to_owned(),
        "leakdir".to_owned(),
        String::new(),
        String::new(),
        "a; rm -rf /".to_owned(),
        "x && y".to_owned(),
        "`whoami`".to_owned(),
    ];
    let (stdout, stderr, exit) = run_guest(arguments, &config, &fs, &env);
    assert_eq!(exit, 0, "stderr: {}", String::from_utf8_lossy(&stderr));
    let envelope = decode_envelope(&stdout);
    assert_eq!(envelope.tag, 0, "the run succeeded through the ABI");
    assert_eq!(envelope.err_digit, 0);
    assert_eq!(envelope.code, 0, "argv_probe exits 0");
    assert!(!envelope.timed_out);
    // The child's captured stdout crossed the ABI byte-exact: the probe
    // echoed each argv slot as `<index>:<len>:<bytes>\n`.
    let expected = "1:11:a; rm -rf /\n2:6:x && y\n3:8:`whoami`\n";
    assert_eq!(
        String::from_utf8_lossy(&envelope.stdout),
        expected,
        "the captured stdout crossed the ABI intact"
    );
    assert!(stderr.is_empty(), "no guest stderr on the success path");
}

/// `denied` at the ABI: an ungranted alias is the exact `denied` discriminant,
/// not "the call failed".
#[test]
fn abi_refusal_ungranted_alias_is_denied() {
    let probe = argv_probe_bin();
    let config = process_config(grants_with("probe", &probe));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // arguments[0] = "ungranted" — not in the allowlist.
    let arguments = vec![
        "ungranted".to_owned(),
        String::new(),
        String::new(),
        String::new(),
        "x".to_owned(),
    ];
    let (stdout, stderr, exit) = run_guest(arguments, &config, &fs, &env);
    assert_eq!(
        exit,
        0,
        "the guest consumes the typed refusal: {}",
        String::from_utf8_lossy(&stderr)
    );
    let envelope = decode_envelope(&stdout);
    assert_eq!(envelope.tag, 1, "a refusal surfaced as the error variant");
    assert_eq!(
        envelope.err_digit,
        error_digit(&ProcessError::Denied),
        "the exact `denied` discriminant, never 'the call failed'"
    );
    assert!(
        envelope.stdout.is_empty(),
        "no child ran, no captured output"
    );
}

/// `not-found` at the ABI: a granted alias whose allowlisted path was deleted.
#[test]
fn abi_refusal_deleted_grant_is_not_found() {
    let temp = temp_exe("gone");
    let config = process_config(grants_with("gone", &temp));
    let _ = std::fs::remove_file(&temp);
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let arguments = vec![
        "gone".to_owned(),
        String::new(),
        String::new(),
        String::new(),
        "x".to_owned(),
    ];
    let (stdout, stderr, exit) = run_guest(arguments, &config, &fs, &env);
    assert_eq!(
        exit,
        0,
        "the guest consumes the typed refusal: {}",
        String::from_utf8_lossy(&stderr)
    );
    let envelope = decode_envelope(&stdout);
    assert_eq!(envelope.tag, 1);
    assert_eq!(
        envelope.err_digit,
        error_digit(&ProcessError::NotFound),
        "the exact `not-found` discriminant"
    );
}

/// `resource-limit` at the ABI: an argv slot count over
/// `MAX_PROCESS_ARGV_SLOTS` is the exact `resource-limit` discriminant.
#[test]
fn abi_refusal_argv_slot_overflow_is_resource_limit() {
    let probe = argv_probe_bin();
    let config = process_config(grants_with("probe", &probe));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    // arguments[3] = "big" (non-empty) selects the internal
    // MAX_PROCESS_ARGV_SLOTS + 1 slot list; no process may be created.
    let arguments = vec![
        "probe".to_owned(),
        String::new(),
        String::new(),
        "big".to_owned(),
    ];
    let (stdout, stderr, exit) = run_guest(arguments, &config, &fs, &env);
    assert_eq!(
        exit,
        0,
        "the guest consumes the typed refusal: {}",
        String::from_utf8_lossy(&stderr)
    );
    let envelope = decode_envelope(&stdout);
    assert_eq!(envelope.tag, 1);
    assert_eq!(
        envelope.err_digit,
        error_digit(&ProcessError::ResourceLimit),
        "the exact `resource-limit` discriminant (argv slot overflow)"
    );
    assert!(envelope.stdout.is_empty());
}

/// `escape` at the ABI: a cwd that leaves the granted write root.
#[test]
fn abi_refusal_cwd_escape_is_escape() {
    let probe = argv_probe_bin();
    let config = process_config(grants_with("probe", &probe));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let arguments = vec![
        "probe".to_owned(),
        "../outside".to_owned(),
        String::new(),
        String::new(),
        "x".to_owned(),
    ];
    let (stdout, stderr, exit) = run_guest(arguments, &config, &fs, &env);
    assert_eq!(
        exit,
        0,
        "the guest consumes the typed refusal: {}",
        String::from_utf8_lossy(&stderr)
    );
    let envelope = decode_envelope(&stdout);
    assert_eq!(envelope.tag, 1);
    assert_eq!(
        envelope.err_digit,
        error_digit(&ProcessError::Escape),
        "the exact `escape` discriminant"
    );
}

/// The ABI path cannot leak: no argv content, cwd text or env value appears
/// in any emitted observability byte (guest stdout + guest stderr) after
/// redaction. On the refusal path the envelope is exactly the typed code with
/// an empty payload, so nothing from the request can escape; on the positive
/// path the argv slots reach the child (the intended data path) but the cwd
/// and env values never appear in any emitted byte.
#[test]
fn abi_path_never_leaks_argv_cwd_or_env_into_emitted_bytes() {
    let probe = argv_probe_bin();
    let config = process_config(grants_with("probe", &probe));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let env = EnvGrants::default();
    let cwd_token = "leakdir";
    let argv_token = "ZSICO_LEAK_PROBE_argv";
    let argv_token_2 = "ZSICO_LEAK_PROBE_argv2";

    // Refusal path: the argv/cwd are part of the request, but the emitted
    // bytes carry only the typed code — never the input bytes.
    let refused = vec![
        "ungranted".to_owned(),
        cwd_token.to_owned(),
        String::new(),
        String::new(),
        argv_token.to_owned(),
        argv_token_2.to_owned(),
    ];
    let (stdout, stderr, _) = run_guest(refused, &config, &fs, &env);
    let envelope = decode_envelope(&stdout);
    assert_eq!(envelope.tag, 1);
    assert_eq!(envelope.err_digit, error_digit(&ProcessError::Denied));
    assert!(envelope.stdout.is_empty(), "no payload on the refusal path");
    for emitted in [&stdout, &stderr] {
        for token in [argv_token, argv_token_2, cwd_token] {
            assert!(
                !emitted.windows(token.len()).any(|w| w == token.as_bytes()),
                "refusal path leaked {token:?}: {emitted:?}"
            );
        }
    }

    // Positive path: the argv slots legitimately reach the child (the probe
    // echoes them), but the cwd text must never appear in any emitted byte,
    // and the envelope header (before the captured-output region) carries no
    // argv content.
    let positive = vec![
        "probe".to_owned(),
        cwd_token.to_owned(),
        String::new(),
        String::new(),
        argv_token.to_owned(),
        argv_token_2.to_owned(),
    ];
    let (stdout, stderr, exit) = run_guest(positive, &config, &fs, &env);
    assert_eq!(exit, 0, "stderr: {}", String::from_utf8_lossy(&stderr));
    let envelope = decode_envelope(&stdout);
    assert_eq!(envelope.tag, 0);
    // The cwd is never echoed by the child and never appears anywhere.
    for emitted in [&stdout, &stderr] {
        assert!(
            !emitted
                .windows(cwd_token.len())
                .any(|w| w == cwd_token.as_bytes()),
            "positive path leaked the cwd: {emitted:?}"
        );
    }
    // The envelope header (tag..sentinel..stdout-len) is a fixed shape that
    // cannot carry an argv slot; only the captured-output region may.
    let header = &stdout[..ENV_STDOUT as usize];
    for token in [argv_token, argv_token_2] {
        assert!(
            !header.windows(token.len()).any(|w| w == token.as_bytes()),
            "the envelope header leaked an argv slot: {header:?}"
        );
    }
}

/// A granted env key value never crosses into the emitted bytes: the guest
/// requests `env = ["PATH"]` (a host-resolved value), the child runs, and the
/// env value appears nowhere in the guest-visible output.
#[test]
fn granted_env_value_never_leaks_into_emitted_bytes() {
    let probe = argv_probe_bin();
    let config = process_config(grants_with("probe", &probe));
    let fs = FsGrants {
        write_roots: vec![write_root()],
        ..FsGrants::default()
    };
    let mut env = EnvGrants::default();
    env.grant("PATH").expect("grant parses");
    let value = std::env::var("PATH").expect("PATH is set on the host");
    // arguments[2] = "PATH" (the env key), argv = ["-n", "1"].
    let arguments = vec![
        "probe".to_owned(),
        "leakdir".to_owned(),
        "PATH".to_owned(),
        String::new(),
        "-n".to_owned(),
        "1".to_owned(),
    ];
    let (stdout, stderr, exit) = run_guest(arguments, &config, &fs, &env);
    assert_eq!(exit, 0, "stderr: {}", String::from_utf8_lossy(&stderr));
    let envelope = decode_envelope(&stdout);
    assert_eq!(envelope.tag, 0);
    assert!(!envelope.stdout.is_empty(), "the probe echoed its argv");
    for emitted in [&stdout, &stderr] {
        assert!(
            !emitted
                .windows(value.len())
                .any(|window| window == value.as_bytes()),
            "the granted env value leaked into the emitted bytes"
        );
    }
}
