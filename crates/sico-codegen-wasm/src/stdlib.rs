//! Emitted helper functions for the STEP-0083 Script standard-library
//! intrinsics. Every helper works on canonical `(ptr, len)` pairs inside the
//! single bounded arena; all size arithmetic flows through the checked
//! `$alloc` and hardware bounds checks fail closed.

use wasm_encoder::{BlockType, Function, Instruction, MemArg, ValType};

use sico_ir::{
    CollectionElement, CollectionIntrinsic, CollectionOperation, RecordListIntrinsic,
    RecordListOperation,
};

use crate::canonical::ScriptAbi;

/// Core signature of one emitted helper. `abi` is required exactly for the
/// RFC-0047 D5 record-list monomorphs (the field count is part of the core
/// signature); every other helper ignores it.
pub(crate) fn helper_signature(
    name: &str,
    abi: Option<&ScriptAbi>,
) -> (Vec<ValType>, Vec<ValType>) {
    if let Some(intrinsic) = sico_ir::collection_intrinsic(name) {
        return collection_helper_signature(intrinsic);
    }
    if let Some(intrinsic) = sico_ir::record_list_intrinsic(name) {
        return record_list_helper_signature(
            &intrinsic,
            abi.expect("record list signature needs the script ABI"),
        );
    }
    let i32s = |count: usize| vec![ValType::I32; count];
    match name {
        "sico.bytes.concat" | "sico.text.concat" | "sico.list.append" | "sico.text.join"
        | "sico.json.find" | "sico.text.format" | "sico.list.min" | "sico.list.max" => {
            (i32s(4), i32s(2))
        }
        "sico.json.number"
        | "sico.json.ws"
        | "sico.json.string"
        | "sico.bytes.utf8_decode"
        | "sico.text.length"
        | "sico.text.leading_spaces" => (i32s(2), i32s(1)),
        "sico.json.quote"
        | "sico.text.split_lines"
        | "sico.text.split_words"
        | "sico.text.trim"
        | "sico.list.sort" => (i32s(2), i32s(2)),
        "sico.json.scan" => (vec![ValType::I32, ValType::I32, ValType::I32], i32s(1)),

        "sico.text.contains"
        | "sico.text.starts_with"
        | "sico.text.ends_with"
        | "sico.bytes.equal" => (i32s(4), i32s(1)),
        "sico.u64.to_text" | "sico.i64.to_text" => (vec![ValType::I64], i32s(2)),
        // STEP-0674 (M22 compact binary IR transport): I64 -> U64 bit-pattern
        // passthrough; both are i64, so no helper function is needed.
        "sico.u64.from_i64" => (vec![ValType::I64], vec![ValType::I64]),

        // STEP-0484 arena treadmill (RFC-0029 amendment): owned-arena cores.
        "sico.arena.enter_scratch" | "sico.arena.exit_scratch" => (vec![], vec![ValType::I64]),
        "sico.arena.push_chunk" => (i32s(4), i32s(2)),

        // RFC-0045 stdlib batch 2 (STEP-0174).
        "sico.text.compare" => (i32s(4), vec![ValType::I64]),
        "sico.text.char_loc" => (i32s(3), i32s(2)),

        _ => unreachable!("helper signatures exist for every helper name"),
    }
}

fn mem(offset: u32, align: u32) -> MemArg {
    MemArg {
        offset: u64::from(offset),
        align,
        memory_index: 0,
    }
}

macro_rules! ops {
    ($body:ident; $($instruction:expr),+ $(,)?) => {
        $( $body.instruction(&$instruction); )+
    };
}

/// Emits the helper body for `name`; `alloc` is the checked arena allocator
/// and `helpers` maps helper names to their core function indices for
/// cross-helper calls.
#[allow(clippy::too_many_lines)]
pub(crate) fn emit_helper(
    name: &str,
    alloc: u32,
    helpers: &std::collections::BTreeMap<&'static str, u32>,
    abi: Option<&ScriptAbi>,
) -> Function {
    if let Some(intrinsic) = sico_ir::collection_intrinsic(name) {
        return emit_collection_helper(intrinsic, alloc);
    }
    if let Some(intrinsic) = sico_ir::record_list_intrinsic(name) {
        let fields = abi
            .and_then(|abi| abi.user_records.get(&intrinsic.record))
            .map_or(0, |record| record.fields.len());
        return match intrinsic.operation {
            RecordListOperation::Empty => emit_collection_empty(),
            RecordListOperation::Length => emit_collection_length(),
            RecordListOperation::Get => emit_record_list_get(fields),
            RecordListOperation::Append => emit_record_list_append(alloc, fields),
        };
    }
    // `list.min`/`list.max` share one body shape with a boolean flip, so
    // they are dispatched here instead of as duplicate match arms.
    if name == "sico.list.min" {
        return emit_list_extreme(helpers, true);
    }
    if name == "sico.list.max" {
        return emit_list_extreme(helpers, false);
    }
    match name {
        "sico.bytes.concat" | "sico.text.concat" => emit_concat(alloc),
        "sico.bytes.utf8_decode" => emit_utf8_validate(),
        "sico.text.length" => emit_text_length(),
        "sico.text.trim" => emit_trim(),
        "sico.text.contains" => emit_contains(),
        "sico.text.starts_with" => emit_starts_with(),
        "sico.text.ends_with" => emit_ends_with(),
        "sico.u64.to_text" => emit_u64_to_text(alloc),
        "sico.i64.to_text" => emit_i64_to_text(alloc),
        "sico.list.append" => emit_list_append(alloc),
        "sico.json.find" => crate::json::emit_find(alloc, helpers),
        "sico.json.number" => crate::json::emit_number(),
        "sico.json.quote" => crate::json::emit_quote(alloc),
        "sico.json.scan" => crate::json::emit_scan(alloc, helpers),
        "sico.json.string" => crate::json::emit_string(),
        "sico.json.ws" => crate::json::emit_ws(),
        "sico.text.join" => emit_join(alloc),
        "sico.text.split_lines" => emit_split_lines(alloc),
        "sico.text.split_words" => emit_split_words(alloc),
        "sico.bytes.equal" => emit_bytes_equal(),
        "sico.text.compare" => emit_text_compare(),
        "sico.text.char_loc" => emit_char_loc(),
        "sico.text.format" => emit_format(alloc),
        "sico.list.sort" => emit_list_sort(alloc, helpers),
        "sico.arena.enter_scratch" => emit_arena_enter_scratch(),
        "sico.arena.exit_scratch" => emit_arena_exit_scratch(),
        "sico.arena.push_chunk" => emit_arena_push_chunk(),
        _ => unreachable!("helpers exist for every helper name"),
    }
}

/// `(out, total) = concat(a_ptr, a_len, b_ptr, b_len)`.
///
/// Text and Bytes values expose only `(ptr, len)`. A buffer allocated here
/// carries a private 16-byte header immediately before the visible pointer:
/// `magic1 ("SICO")`, `used_len`, `capacity`, `magic2 ("TEXT")`. Appending
/// onto the latest logical version (`a_len == used_len`) with spare capacity
/// writes `b` in place and advances `used_len`. Appending onto a static
/// literal, a foreign buffer, a full buffer, or a stale alias
/// (`a_len != used_len`) takes the geometric-growth copy path, preserving
/// persistent immutable semantics while making linear builders amortized O(n).
#[allow(clippy::too_many_lines)]
fn emit_concat(alloc: u32) -> Function {
    let mut body = Function::new(vec![(5, ValType::I32)]);
    // params: a_ptr(0), a_len(1), b_ptr(2), b_len(3)
    // locals: base(4), out(5), capacity(6), total(7), old_base(8)
    ops!(body;
        // Empty-operand fast paths preserve immutable value semantics with zero
        // allocation or copy.
        Instruction::LocalGet(3), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::Return,
        Instruction::End,
        Instruction::LocalGet(1), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(3), Instruction::Return,
        Instruction::End,
        // Checked total = a_len + b_len (fail closed on u32 wrap).
        Instruction::LocalGet(1), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::LocalTee(7), Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::Unreachable,
        Instruction::End,
        // Reuse only a buffer carrying both private header magics, whose caller
        // holds its latest logical version, and whose capacity covers `total`.
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32Sub,
        Instruction::LocalSet(8),
        Instruction::LocalGet(8), Instruction::I32Load(mem(0, 2)),
        Instruction::I32Const(0x5349_434f), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(8), Instruction::I32Load(mem(12, 2)),
        Instruction::I32Const(0x5445_5854), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(8), Instruction::I32Load(mem(4, 2)),
        Instruction::LocalGet(1), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(8), Instruction::I32Load(mem(8, 2)),
        Instruction::LocalGet(7), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::I32Add,
        Instruction::LocalGet(2), Instruction::LocalGet(3),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(8), Instruction::LocalGet(7),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(0), Instruction::LocalGet(7), Instruction::Return,
        Instruction::End, Instruction::End, Instruction::End,
        Instruction::End, Instruction::End,
        // Allocate a geometrically sized private buffer (starting at 32 bytes)
        // for a foreign buffer, a full buffer, or an append from a stale alias.
        Instruction::I32Const(32), Instruction::LocalSet(6),
        Instruction::Block(BlockType::Empty), Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(6), Instruction::LocalGet(7), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(6), Instruction::I32Const(0x4000_0000), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::LocalSet(6), Instruction::Br(2),
        Instruction::End,
        Instruction::LocalGet(6), Instruction::I32Const(1), Instruction::I32Shl,
        Instruction::LocalSet(6), Instruction::Br(0),
        Instruction::End, Instruction::End,
        // Checked alloc_size = capacity + 16.
        Instruction::LocalGet(6), Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalTee(4), Instruction::LocalGet(6), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::Unreachable,
        Instruction::End,
        Instruction::LocalGet(4), Instruction::Call(alloc), Instruction::LocalSet(4),
        Instruction::LocalGet(4), Instruction::I32Const(0x5349_434f),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(4), Instruction::LocalGet(7),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(4), Instruction::LocalGet(6),
        Instruction::I32Store(mem(8, 2)),
        Instruction::LocalGet(4), Instruction::I32Const(0x5445_5854),
        Instruction::I32Store(mem(12, 2)),
        Instruction::LocalGet(4), Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalSet(5),
        Instruction::LocalGet(5), Instruction::LocalGet(0), Instruction::LocalGet(1),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(5), Instruction::LocalGet(1), Instruction::I32Add,
        Instruction::LocalGet(2), Instruction::LocalGet(3),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(5), Instruction::LocalGet(7),
        Instruction::End,
    );
    body
}

// STEP-0484 arena treadmill (RFC-0029 amendment). The owned-arena core
// carries three globals: 0 = perm bump (legacy behavior, ceiling = global 1),
// 1 = scratch floor (init ARENA_LIMIT), 2 = mode (init 0 = perm). These
// helpers are refused in transport modules by `build_script_core`.

/// `enter_scratch()`: grows linear memory to cover `ARENA_LIMIT` if needed,
/// then sets mode := 1 (idempotent). Returns 0.
fn emit_arena_enter_scratch() -> Function {
    let mut body = Function::new(vec![]);
    let scratch_pages = i32::try_from(crate::canonical::ARENA_LIMIT / 65_536).unwrap_or(i32::MAX);
    ops!(body;
        Instruction::I32Const(scratch_pages), Instruction::MemorySize(0), Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(scratch_pages), Instruction::MemorySize(0), Instruction::I32Sub,
        Instruction::MemoryGrow(0), Instruction::I32Const(-1), Instruction::I32Eq,
        Instruction::If(BlockType::Empty), Instruction::Unreachable, Instruction::End,
        Instruction::End,
        Instruction::I32Const(1), Instruction::GlobalSet(2),
        Instruction::I64Const(0), Instruction::End,
    );
    body
}

/// `exit_scratch()`: mode := 0. Returns 0.
fn emit_arena_exit_scratch() -> Function {
    let mut body = Function::new(vec![]);
    ops!(body;
        Instruction::I32Const(0), Instruction::GlobalSet(2),
        Instruction::I64Const(0), Instruction::End,
    );
    body
}

/// One treadmill lap: keep `chunk` in the perm zone, append its `(ptr, len)`
/// to a fresh private-header table holding `chunks_len + 1` elements, then
/// reset the scratch floor to `ARENA_LIMIT` (reclaiming every scratch
/// allocation made since the previous lap). Traps with the registered
/// arena-exhaustion `unreachable` when the perm bump would cross the live
/// scratch floor. Params: `(chunks_ptr, chunks_len, chunk_ptr, chunk_len)`;
/// locals: kept(4), aligned(5), `end`(6), `new_count`(7), table(8), visible(9).
fn emit_arena_push_chunk() -> Function {
    let mut body = Function::new(vec![(6, ValType::I32)]);
    ops!(body;
        // kept = perm_alloc(align8(chunk_len)); copy chunk bytes into it.
        Instruction::GlobalGet(0), Instruction::I32Const(7), Instruction::I32Add,
        Instruction::I32Const(-8), Instruction::I32And, Instruction::LocalSet(5),
        Instruction::LocalGet(5), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::LocalTee(6), Instruction::LocalGet(5),
        Instruction::I32LtU, Instruction::If(BlockType::Empty), Instruction::Unreachable,
        Instruction::End,
        Instruction::LocalGet(6), Instruction::GlobalGet(1), Instruction::I32GtU,
        Instruction::If(BlockType::Empty), Instruction::Unreachable, Instruction::End,
        Instruction::LocalGet(6), Instruction::GlobalSet(0),
        Instruction::LocalGet(5), Instruction::LocalSet(4),
        Instruction::LocalGet(4), Instruction::LocalGet(2), Instruction::LocalGet(3),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        // table = perm_alloc(16 + (chunks_len + 1) * 8) with SICO/LIST header.
        Instruction::LocalGet(1), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(7),
        Instruction::GlobalGet(0), Instruction::I32Const(7), Instruction::I32Add,
        Instruction::I32Const(-8), Instruction::I32And, Instruction::LocalSet(5),
        Instruction::LocalGet(5), Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalGet(7), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::I32Add, Instruction::LocalTee(6),
        Instruction::LocalGet(5), Instruction::I32LtU,
        Instruction::If(BlockType::Empty), Instruction::Unreachable, Instruction::End,
        Instruction::LocalGet(6), Instruction::GlobalGet(1), Instruction::I32GtU,
        Instruction::If(BlockType::Empty), Instruction::Unreachable, Instruction::End,
        Instruction::LocalGet(6), Instruction::GlobalSet(0),
        Instruction::LocalGet(5), Instruction::LocalSet(8),
        Instruction::LocalGet(8), Instruction::I32Const(0x5349_434f), Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(8), Instruction::LocalGet(7), Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(8), Instruction::LocalGet(7), Instruction::I32Store(mem(8, 2)),
        Instruction::LocalGet(8), Instruction::I32Const(0x4c49_5354), Instruction::I32Store(mem(12, 2)),
        // visible = table + 16; copy chunks_len elements, then append kept.
        Instruction::LocalGet(8), Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalTee(9),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(9), Instruction::LocalGet(1), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::LocalGet(4),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(9), Instruction::LocalGet(1), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::LocalGet(3),
        Instruction::I32Store(mem(4, 2)),
        // Reclaim every scratch allocation; stay in the current mode.
        Instruction::I32Const(i32::try_from(crate::canonical::ARENA_LIMIT).unwrap_or(i32::MAX)),
        Instruction::GlobalSet(1),
        Instruction::LocalGet(9), Instruction::LocalGet(7), Instruction::End,
    );
    body
}

/// Strict UTF-8 validation loop; returns 1 for valid, 0 for invalid.
#[allow(clippy::too_many_lines)]
fn emit_utf8_validate() -> Function {
    let mut body = Function::new(vec![(5, ValType::I32)]);
    // locals: result(2), i(3), byte(4), second(5), advance(6)
    // result starts as valid; any violation writes 0 and leaves the loop.
    ops!(body;
        Instruction::I32Const(1), Instruction::LocalSet(2),
        Instruction::Block(BlockType::Empty),   // $done (depth 3 from inner Ifs)
        Instruction::Loop(BlockType::Empty),    // $l
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::LocalSet(4),
        Instruction::Block(BlockType::Empty),   // $adv
        // ASCII
        Instruction::LocalGet(4), Instruction::I32Const(0x80), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(1), Instruction::LocalSet(6),
        Instruction::Br(1),
        Instruction::End,
        // 2-byte lead 0xC2..=0xDF
        Instruction::LocalGet(4), Instruction::I32Const(0xE0), Instruction::I32And,
        Instruction::I32Const(0xC0), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::I32Const(0xC2), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(1, 0)), Instruction::I32Const(0xC0),
        Instruction::I32And, Instruction::I32Const(0x80), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::I32Const(2), Instruction::LocalSet(6),
        Instruction::Br(1),
        Instruction::End,
        // 3-byte lead 0xE0..=0xEF
        Instruction::LocalGet(4), Instruction::I32Const(0xF0), Instruction::I32And,
        Instruction::I32Const(0xE0), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::I32Const(2), Instruction::I32Add,
        Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(1, 0)), Instruction::LocalSet(5),
        Instruction::LocalGet(5), Instruction::I32Const(0xC0), Instruction::I32And,
        Instruction::I32Const(0x80), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::LocalGet(4), Instruction::I32Const(0xE0), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::I32Const(0xA0), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(4), Instruction::I32Const(0xED), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::I32Const(0xA0), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(2, 0)), Instruction::I32Const(0xC0),
        Instruction::I32And, Instruction::I32Const(0x80), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::I32Const(3), Instruction::LocalSet(6),
        Instruction::Br(1),
        Instruction::End,
        // 4-byte lead 0xF0..=0xF4
        Instruction::LocalGet(4), Instruction::I32Const(0xF8), Instruction::I32And,
        Instruction::I32Const(0xF0), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::I32Const(0xF4), Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::LocalGet(3), Instruction::I32Const(3), Instruction::I32Add,
        Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(1, 0)), Instruction::LocalSet(5),
        Instruction::LocalGet(5), Instruction::I32Const(0xC0), Instruction::I32And,
        Instruction::I32Const(0x80), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::LocalGet(4), Instruction::I32Const(0xF0), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::I32Const(0x90), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(4), Instruction::I32Const(0xF4), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::I32Const(0x90), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(2, 0)), Instruction::I32Const(0xC0),
        Instruction::I32And, Instruction::I32Const(0x80), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(3, 0)), Instruction::I32Const(0xC0),
        Instruction::I32And, Instruction::I32Const(0x80), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2), Instruction::Br(4),
        Instruction::End,
        Instruction::I32Const(4), Instruction::LocalSet(6),
        Instruction::Br(1),
        Instruction::End,
        // any other lead byte is invalid
        Instruction::I32Const(0), Instruction::LocalSet(2),
        Instruction::Br(2),
        Instruction::End, // $adv
        Instruction::LocalGet(3), Instruction::LocalGet(6), Instruction::I32Add,
        Instruction::LocalSet(3),
        Instruction::Br(0),
        Instruction::End, // $l
        Instruction::End, // $done
        Instruction::LocalGet(2),
        Instruction::End,
    );
    body
}

/// Counts bytes that are not UTF-8 continuation bytes.
fn emit_text_length() -> Function {
    let mut body = Function::new(vec![(2, ValType::I32)]);
    // locals: i(2), count(3)
    ops!(body;
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::If(BlockType::Empty), Instruction::LocalGet(3), Instruction::Return, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(2), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::I32Const(0xC0),
        Instruction::I32And, Instruction::I32Const(0x80), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(3),
        Instruction::End,
        Instruction::LocalGet(2), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(2),
        Instruction::Br(0), Instruction::End, Instruction::Unreachable, Instruction::End,
    );
    body
}

/// Trims ASCII whitespace (space, tab, LF, CR) from both ends.
#[allow(clippy::too_many_lines)]
fn emit_trim() -> Function {
    let mut body = Function::new(vec![(3, ValType::I32)]);
    // locals: start(2), end(3), byte(4)
    let is_space = |body: &mut Function| {
        ops!(body;
            Instruction::LocalTee(4),
            Instruction::I32Const(32), Instruction::I32Eq,
            Instruction::LocalGet(4), Instruction::I32Const(9), Instruction::I32GeU,
            Instruction::LocalGet(4), Instruction::I32Const(13), Instruction::I32LeU,
            Instruction::I32And, Instruction::I32Or,
        );
    };
    ops!(body;
        Instruction::LocalGet(1), Instruction::LocalSet(3),
        // forward scan
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(3), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(2), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
    );
    is_space(&mut body);
    ops!(body;
        Instruction::I32Eqz, Instruction::BrIf(1),
        Instruction::LocalGet(2), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(2),
        Instruction::Br(0), Instruction::End, Instruction::End,
        // backward scan
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalGet(2), Instruction::I32LeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Const(-1), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
    );
    is_space(&mut body);
    ops!(body;
        Instruction::I32Eqz, Instruction::BrIf(1),
        Instruction::LocalGet(3), Instruction::I32Const(-1), Instruction::I32Add, Instruction::LocalSet(3),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(2), Instruction::I32Add,
        Instruction::LocalGet(3), Instruction::LocalGet(2), Instruction::I32Sub,
        Instruction::End,
    );
    body
}

/// Naive substring search; empty needle always matches.
#[allow(clippy::too_many_lines)]
fn emit_contains() -> Function {
    let mut body = Function::new(vec![(2, ValType::I32)]);
    // locals: i(4), j(5)
    ops!(body;
        Instruction::LocalGet(3), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty), Instruction::I32Const(1), Instruction::Return, Instruction::End,
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GtU,
        Instruction::If(BlockType::Empty), Instruction::I32Const(0), Instruction::Return, Instruction::End,
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::LocalGet(1), Instruction::LocalGet(3), Instruction::I32Sub,
        Instruction::I32GtU,
        Instruction::If(BlockType::Empty), Instruction::I32Const(0), Instruction::Return, Instruction::End,
        Instruction::I32Const(0), Instruction::LocalSet(5),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::LocalGet(3), Instruction::I32GeU,
        Instruction::If(BlockType::Empty), Instruction::I32Const(1), Instruction::Return, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(4), Instruction::I32Add, Instruction::LocalGet(5),
        Instruction::I32Add, Instruction::I32Load8U(mem(0, 0)),
        Instruction::LocalGet(2), Instruction::LocalGet(5), Instruction::I32Add, Instruction::I32Load8U(mem(0, 0)),
        Instruction::I32Ne, Instruction::BrIf(1),
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(5),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(4), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(4),
        Instruction::Br(0), Instruction::End, Instruction::Unreachable, Instruction::End,
    );
    body
}

/// Prefix comparison.
fn emit_starts_with() -> Function {
    let mut body = Function::new(vec![(1, ValType::I32)]);
    // locals: i(4)
    ops!(body;
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GtU,
        Instruction::If(BlockType::Empty), Instruction::I32Const(0), Instruction::Return, Instruction::End,
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::LocalGet(3), Instruction::I32GeU,
        Instruction::If(BlockType::Empty), Instruction::I32Const(1), Instruction::Return, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(4), Instruction::I32Add, Instruction::I32Load8U(mem(0, 0)),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Add, Instruction::I32Load8U(mem(0, 0)),
        Instruction::I32Ne,
        Instruction::If(BlockType::Empty), Instruction::I32Const(0), Instruction::Return, Instruction::End,
        Instruction::LocalGet(4), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(4),
        Instruction::Br(0), Instruction::End, Instruction::Unreachable, Instruction::End,
    );
    body
}

/// Decimal formatting for U64 into the arena.
fn emit_u64_to_text(alloc: u32) -> Function {
    let mut body = Function::new(vec![(4, ValType::I32), (1, ValType::I64)]);
    // locals: scratch(1), i(2), len(3), out(4), value(5 i64)
    ops!(body;
        Instruction::I32Const(24), Instruction::Call(alloc), Instruction::LocalSet(1),
        Instruction::LocalGet(0), Instruction::I64Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(1), Instruction::I32Const(48), Instruction::I32Store8(mem(0, 0)),
        Instruction::LocalGet(1), Instruction::I32Const(1), Instruction::Return,
        Instruction::End,
        Instruction::I32Const(24), Instruction::LocalSet(2),
        Instruction::LocalGet(0), Instruction::LocalSet(5),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::I64Eqz, Instruction::BrIf(1),
        Instruction::LocalGet(2), Instruction::I32Const(-1), Instruction::I32Add, Instruction::LocalSet(2),
        Instruction::LocalGet(1), Instruction::LocalGet(2), Instruction::I32Add,
        Instruction::LocalGet(5), Instruction::I64Const(10), Instruction::I64RemU,
        Instruction::I32WrapI64, Instruction::I32Const(48), Instruction::I32Add,
        Instruction::I32Store8(mem(0, 0)),
        Instruction::LocalGet(5), Instruction::I64Const(10), Instruction::I64DivU, Instruction::LocalSet(5),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::I32Const(24), Instruction::LocalGet(2), Instruction::I32Sub, Instruction::LocalSet(3),
        Instruction::LocalGet(3), Instruction::Call(alloc), Instruction::LocalSet(4),
        Instruction::LocalGet(4), Instruction::LocalGet(1), Instruction::LocalGet(2), Instruction::I32Add,
        Instruction::LocalGet(3),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(4), Instruction::LocalGet(3), Instruction::End,
    );
    body
}

/// Decimal formatting for I64 with sign handling (magnitude via bit tricks,
/// so `i64::MIN` is correct).
fn emit_i64_to_text(alloc: u32) -> Function {
    let mut body = Function::new(vec![(4, ValType::I32), (1, ValType::I64)]);
    // locals: scratch(1), i(2), len(3), out(4), magnitude(5 i64)
    ops!(body;
        Instruction::I32Const(24), Instruction::Call(alloc), Instruction::LocalSet(1),
        Instruction::LocalGet(0), Instruction::I64Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(1), Instruction::I32Const(48), Instruction::I32Store8(mem(0, 0)),
        Instruction::LocalGet(1), Instruction::I32Const(1), Instruction::Return,
        Instruction::End,
        Instruction::LocalGet(0), Instruction::I64Const(0), Instruction::I64LtS,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::I64Const(-1), Instruction::I64Xor,
        Instruction::I64Const(1), Instruction::I64Add, Instruction::LocalSet(5),
        Instruction::Else,
        Instruction::LocalGet(0), Instruction::LocalSet(5),
        Instruction::End,
        Instruction::I32Const(24), Instruction::LocalSet(2),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::I64Eqz, Instruction::BrIf(1),
        Instruction::LocalGet(2), Instruction::I32Const(-1), Instruction::I32Add, Instruction::LocalSet(2),
        Instruction::LocalGet(1), Instruction::LocalGet(2), Instruction::I32Add,
        Instruction::LocalGet(5), Instruction::I64Const(10), Instruction::I64RemU,
        Instruction::I32WrapI64, Instruction::I32Const(48), Instruction::I32Add,
        Instruction::I32Store8(mem(0, 0)),
        Instruction::LocalGet(5), Instruction::I64Const(10), Instruction::I64DivU, Instruction::LocalSet(5),
        Instruction::Br(0), Instruction::End, Instruction::End,
        // negative: place the sign right before the digits
        Instruction::LocalGet(0), Instruction::I64Const(0), Instruction::I64LtS,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::I32Const(-1), Instruction::I32Add, Instruction::LocalSet(2),
        Instruction::LocalGet(1), Instruction::LocalGet(2), Instruction::I32Add,
        Instruction::I32Const(45), Instruction::I32Store8(mem(0, 0)),
        Instruction::End,
        Instruction::I32Const(24), Instruction::LocalGet(2), Instruction::I32Sub, Instruction::LocalSet(3),
        Instruction::LocalGet(3), Instruction::Call(alloc), Instruction::LocalSet(4),
        Instruction::LocalGet(4), Instruction::LocalGet(1), Instruction::LocalGet(2), Instruction::I32Add,
        Instruction::LocalGet(3),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(4), Instruction::LocalGet(3), Instruction::End,
    );
    body
}

/// `(table, count) = append(table, count, element ptr, element len)`.
fn emit_list_append(alloc: u32) -> Function {
    let mut body = Function::new(vec![(5, ValType::I32)]);
    // locals: base(4), table(5), capacity(6), next count(7), old base(8).
    //
    // List values expose only `(table, count)`.  A table created here carries
    // a private 16-byte header immediately before the visible pointer:
    // magic, used version, capacity, magic2.  Appending the latest version may
    // fill an unobservable spare slot in place.  Appending an older alias
    // (`count != used`) takes the copy path, which preserves persistent-list
    // semantics while making the common linear builder path amortized O(n).
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(7),
        // Reuse only a table carrying both private header magics, and only
        // when the caller holds its latest logical version.
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32Sub,
        Instruction::LocalSet(8),
        Instruction::LocalGet(8), Instruction::I32Load(mem(0, 2)),
        Instruction::I32Const(0x5349_434f), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(8), Instruction::I32Load(mem(12, 2)),
        Instruction::I32Const(0x4c49_5354), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(8), Instruction::I32Load(mem(4, 2)),
        Instruction::LocalGet(1), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(8), Instruction::I32Load(mem(8, 2)),
        Instruction::LocalGet(1), Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(2), Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(3), Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(8), Instruction::LocalGet(7),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(0), Instruction::LocalGet(7), Instruction::Return,
        Instruction::End, Instruction::End, Instruction::End,
        Instruction::End, Instruction::End,
        // Allocate a geometrically sized private table for a foreign table,
        // a full table, or an append from a stale alias.
        Instruction::I32Const(1), Instruction::LocalSet(6),
        Instruction::Block(BlockType::Empty), Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(6), Instruction::LocalGet(7), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(6), Instruction::I32Const(1), Instruction::I32Shl,
        Instruction::LocalSet(6), Instruction::Br(0),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(6), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::I32Const(16), Instruction::I32Add,
        Instruction::Call(alloc), Instruction::LocalSet(4),
        Instruction::LocalGet(4), Instruction::I32Const(0x5349_434f),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(4), Instruction::LocalGet(7),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(4), Instruction::LocalGet(6),
        Instruction::I32Store(mem(8, 2)),
        Instruction::LocalGet(4), Instruction::I32Const(0x4c49_5354),
        Instruction::I32Store(mem(12, 2)),
        Instruction::LocalGet(4), Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalSet(5),
        Instruction::LocalGet(5), Instruction::LocalGet(0), Instruction::LocalGet(1),
        Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(5), Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::I32Add, Instruction::LocalGet(2), Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(5), Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::I32Add, Instruction::LocalGet(3), Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(5), Instruction::LocalGet(7),
        Instruction::End,
    );
    body
}

/// `(out, total) = join(table, count, separator)`: total length pass, then a
/// copy pass interleaving the separator.
fn emit_join(alloc: u32) -> Function {
    let mut body = Function::new(vec![(6, ValType::I32)]);
    // locals: total(4), i(5), out(6), dst(7), elem_ptr(8), elem_len(9)
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::Call(alloc), Instruction::LocalSet(6),
        Instruction::LocalGet(6), Instruction::I32Const(0), Instruction::Return,
        Instruction::End,
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32Const(1),
        Instruction::I32Sub, Instruction::I32Mul, Instruction::LocalSet(4),
        // length pass
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(4), Instruction::LocalGet(0), Instruction::LocalGet(5),
        Instruction::I32Const(3), Instruction::I32Shl, Instruction::I32Add,
        Instruction::I32Load(mem(4, 2)), Instruction::I32Add, Instruction::LocalSet(4),
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(5),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(4), Instruction::Call(alloc), Instruction::LocalSet(6),
        Instruction::LocalGet(6), Instruction::LocalSet(7),
        Instruction::I32Const(0), Instruction::LocalSet(5),
        // copy pass
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(0, 2)),
        Instruction::LocalSet(8),
        Instruction::LocalGet(0), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
        Instruction::LocalSet(9),
        Instruction::LocalGet(7), Instruction::LocalGet(8), Instruction::LocalGet(9),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(7), Instruction::LocalGet(9), Instruction::I32Add, Instruction::LocalSet(7),
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::LocalGet(2), Instruction::LocalGet(3),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(7), Instruction::LocalGet(3), Instruction::I32Add, Instruction::LocalSet(7),
        Instruction::End,
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(5),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(6), Instruction::LocalGet(4), Instruction::End,
    );
    body
}

/// Splits on LF, strips a trailing CR per line, and drops the empty tail
/// after a final LF.
#[allow(clippy::too_many_lines)]
fn emit_split_lines(alloc: u32) -> Function {
    let mut body = Function::new(vec![(7, ValType::I32)]);
    // locals: count(2), i(3), table(4), out_index(5), line_start(6), line_len(7), byte(8)
    ops!(body;
        // count = (len > 0) ? 1 : 0, plus one per LF, minus one for a final LF
        Instruction::LocalGet(1), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(2),
        Instruction::Else,
        Instruction::I32Const(1), Instruction::LocalSet(2),
        Instruction::End,
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::I32Const(10), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(2),
        Instruction::End,
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(3),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(1),
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::I32Add,
        Instruction::I32Const(-1), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::I32Const(10), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::I32Const(-1), Instruction::I32Add, Instruction::LocalSet(2),
        Instruction::End, Instruction::End,
        // table = alloc(count * 8)
        Instruction::LocalGet(2), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::Call(alloc), Instruction::LocalSet(4),
        Instruction::I32Const(0), Instruction::LocalSet(3),
        Instruction::LocalGet(0), Instruction::LocalSet(6),
        // fill pass
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::I32Const(10), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(3),
        Instruction::Br(1),
        Instruction::End,
        // line = [line_start, ptr+i), strip a trailing CR
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::LocalGet(6), Instruction::I32Sub, Instruction::LocalSet(7),
        Instruction::LocalGet(7),
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(6), Instruction::LocalGet(7), Instruction::I32Add,
        Instruction::I32Const(-1), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::I32Const(13), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::I32Const(-1), Instruction::I32Add, Instruction::LocalSet(7),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::LocalGet(6),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::LocalGet(7),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(5),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(6),
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(3),
        Instruction::Br(0), Instruction::End, Instruction::End,
        // tail line (never empty: a final LF was excluded above)
        Instruction::LocalGet(6), Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::I32Add,
        Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::I32Add,
        Instruction::LocalGet(6), Instruction::I32Sub, Instruction::LocalSet(7),
        Instruction::LocalGet(7),
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(6), Instruction::LocalGet(7), Instruction::I32Add,
        Instruction::I32Const(-1), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::I32Const(13), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::I32Const(-1), Instruction::I32Add, Instruction::LocalSet(7),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::LocalGet(6),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::LocalGet(7),
        Instruction::I32Store(mem(4, 2)),
        Instruction::End,
        Instruction::LocalGet(4), Instruction::LocalGet(2), Instruction::End,
    );
    body
}

/// Splits on ASCII-whitespace runs; empty tokens are never produced.
#[allow(clippy::too_many_lines)]
fn emit_split_words(alloc: u32) -> Function {
    let mut body = Function::new(vec![(7, ValType::I32)]);
    // locals: count(2), i(3), table(4), out_index(5), start(6), in_token(7), byte(8)
    let is_space = |body: &mut Function| {
        ops!(body;
            Instruction::LocalTee(8),
            Instruction::I32Const(32), Instruction::I32Eq,
            Instruction::LocalGet(8), Instruction::I32Const(9), Instruction::I32GeU,
            Instruction::LocalGet(8), Instruction::I32Const(13), Instruction::I32LeU,
            Instruction::I32And, Instruction::I32Or,
        );
    };
    ops!(body;
        // pass 1: count tokens
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
    );
    is_space(&mut body);
    ops!(body;
        Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(2),
        Instruction::I32Const(1), Instruction::LocalSet(7),
        Instruction::End,
        Instruction::Else,
        Instruction::I32Const(0), Instruction::LocalSet(7),
        Instruction::End,
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(3),
        Instruction::Br(0), Instruction::End, Instruction::End,
        // table = alloc(count * 8)
        Instruction::LocalGet(2), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::Call(alloc), Instruction::LocalSet(4),
        Instruction::I32Const(0), Instruction::LocalSet(3),
        Instruction::I32Const(0), Instruction::LocalSet(7),
        // pass 2: record tokens
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
    );
    is_space(&mut body);
    ops!(body;
        Instruction::If(BlockType::Empty),
        // whitespace: close the open token if any (the branch fires when
        // in_token != 0)
        Instruction::LocalGet(7),
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(0), Instruction::LocalGet(6), Instruction::I32Add,
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(3), Instruction::LocalGet(6), Instruction::I32Sub,
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(5),
        Instruction::I32Const(0), Instruction::LocalSet(7),
        Instruction::End,
        Instruction::Else,
        Instruction::LocalGet(7), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalSet(6),
        Instruction::I32Const(1), Instruction::LocalSet(7),
        Instruction::End,
        Instruction::End,
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(3),
        Instruction::Br(0), Instruction::End, Instruction::End,
        // final token (write when the input ended inside a token)
        Instruction::LocalGet(7),
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(0), Instruction::LocalGet(6), Instruction::I32Add,
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(1), Instruction::LocalGet(6), Instruction::I32Sub,
        Instruction::I32Store(mem(4, 2)),
        Instruction::End,
        Instruction::LocalGet(4), Instruction::LocalGet(2), Instruction::End,
    );
    body
}

// ---------------------------------------------------------------------------
// STEP-0131 insertion-ordered Map/Set helpers.
//
// Runtime representation: a map/set value is the `(entries pointer, count)`
// pair, exactly like a `List[Text]` table. Each entry is one 8-byte key slot
// plus, for maps, one 8-byte value slot:
//
//   map entry  [key: 8 bytes][value: 8 bytes]
//   set entry  [key: 8 bytes]
//
// Key/value slot encodings: `Text`/`Bytes` are canonical `(ptr, len)` i32
// pairs; `Bool`/`I64`/`U64` are one i64. All operations are functional
// (copy-on-write): every mutation allocates a fresh entries table, so values
// stay valid and iteration order is first-insertion order by construction —
// a re-put keeps the original entry position and only overwrites the value
// slot inside the fresh copy. A set is a map without value slots; adding an
// existing key keeps the original table contents.
// ---------------------------------------------------------------------------

/// Byte width of one key slot (every element form is 8 bytes).
fn collection_slot_width(_element: CollectionElement) -> i32 {
    8
}

/// Byte width of one full entry (key + optional value).
fn collection_entry_width(intrinsic: CollectionIntrinsic) -> i32 {
    let mut width = collection_slot_width(intrinsic.key);
    if intrinsic.value.is_some() {
        width += collection_slot_width(intrinsic.key);
    }
    width
}

/// Whether this element is stored as a canonical `(ptr, len)` i32 pair.
fn collection_is_pair(element: CollectionElement) -> bool {
    matches!(element, CollectionElement::Text | CollectionElement::Bytes)
}

/// Core signature of one monomorphized collection helper.
fn collection_helper_signature(intrinsic: CollectionIntrinsic) -> (Vec<ValType>, Vec<ValType>) {
    use CollectionOperation::{
        ListAppend, ListEmpty, ListGet, ListLength, ListMax, ListMin, ListSort, MapEmpty, MapGet,
        MapHas, MapKeys, MapLength, MapPut, MapValues, SetAdd, SetEmpty, SetHas, SetLength,
        SetToList,
    };
    let key_params = || {
        if collection_is_pair(intrinsic.key) {
            vec![ValType::I32, ValType::I32]
        } else {
            vec![ValType::I64]
        }
    };
    match intrinsic.operation {
        MapEmpty | SetEmpty | ListEmpty => (vec![], vec![ValType::I32, ValType::I32]),
        MapPut => {
            let mut params = vec![ValType::I32, ValType::I32];
            params.extend(key_params());
            match intrinsic.value {
                Some(value) if collection_is_pair(value) => {
                    params.extend([ValType::I32, ValType::I32]);
                }
                Some(_) => params.push(ValType::I64),
                None => {}
            }
            (params, vec![ValType::I32, ValType::I32])
        }
        MapGet => {
            let mut params = vec![ValType::I32, ValType::I32];
            params.extend(key_params());
            (params, vec![ValType::I32, ValType::I64])
        }
        MapHas | SetHas => {
            let mut params = vec![ValType::I32, ValType::I32];
            params.extend(key_params());
            (params, vec![ValType::I32])
        }
        MapLength | SetLength | MapKeys | MapValues | SetToList | ListLength | ListSort => (
            vec![ValType::I32, ValType::I32],
            vec![ValType::I32, ValType::I32],
        ),
        // RFC-0046 D4 numeric list monomorphs: a list is the same
        // `(table i32, count i32)` pair regardless of element; scalar
        // elements ride one i64 slot.
        ListGet => (
            vec![ValType::I32, ValType::I32, ValType::I64],
            vec![ValType::I32, ValType::I64],
        ),
        ListAppend => (
            vec![ValType::I32, ValType::I32, ValType::I64],
            vec![ValType::I32, ValType::I32],
        ),
        ListMin | ListMax => (
            vec![ValType::I32, ValType::I32, ValType::I64],
            vec![ValType::I64],
        ),
        SetAdd => {
            let mut params = vec![ValType::I32, ValType::I32];
            params.extend(key_params());
            (params, vec![ValType::I32, ValType::I32])
        }
    }
}

/// RFC-0047 D5 (STEP-0274): core signature of one `List[record]` monomorph.
/// The element spreads into one `I64` cell per flat record field; `get`
/// returns the general `Result[record, NumericError]` flat shape
/// `[tag, field..., error-tag]`.
fn record_list_helper_signature(
    intrinsic: &RecordListIntrinsic,
    abi: &ScriptAbi,
) -> (Vec<ValType>, Vec<ValType>) {
    let fields = abi
        .user_records
        .get(&intrinsic.record)
        .map_or(0, |record| record.fields.len());
    let mut element = vec![ValType::I64; fields];
    match intrinsic.operation {
        RecordListOperation::Empty => (vec![], vec![ValType::I32, ValType::I32]),
        RecordListOperation::Length => (
            vec![ValType::I32, ValType::I32],
            vec![ValType::I32, ValType::I32],
        ),
        RecordListOperation::Get => {
            let params = vec![ValType::I32, ValType::I32, ValType::I64];
            let mut results = vec![ValType::I32];
            results.extend(element);
            results.push(ValType::I32);
            (params, results)
        }
        RecordListOperation::Append => {
            let mut params = vec![ValType::I32, ValType::I32];
            params.append(&mut element);
            (params, vec![ValType::I32, ValType::I32])
        }
    }
}

/// Emits the monomorphized helper body for one collection intrinsic.
/// Parameter slots: table(0), count(1), key(2..), then the value for
/// `map.put`; scratch locals start after the widest parameter list (slot 6).
fn emit_collection_helper(intrinsic: CollectionIntrinsic, alloc: u32) -> Function {
    match intrinsic.operation {
        CollectionOperation::MapEmpty
        | CollectionOperation::SetEmpty
        | CollectionOperation::ListEmpty => emit_collection_empty(),
        CollectionOperation::MapPut => emit_map_put(intrinsic, alloc),
        CollectionOperation::MapGet => emit_map_get(intrinsic),
        CollectionOperation::MapHas | CollectionOperation::SetHas => emit_map_has(intrinsic),
        CollectionOperation::SetAdd => emit_set_add(intrinsic, alloc),
        CollectionOperation::MapLength
        | CollectionOperation::SetLength
        | CollectionOperation::ListLength => emit_collection_length(),
        CollectionOperation::MapKeys => emit_map_keys(alloc),
        CollectionOperation::MapValues => emit_map_values(alloc),
        CollectionOperation::SetToList => emit_set_to_list(),
        // RFC-0046 D4 (STEP-0175): numeric list monomorphs.
        CollectionOperation::ListGet => emit_list_get_scalar(),
        CollectionOperation::ListAppend => emit_list_append_scalar(alloc),
        CollectionOperation::ListSort => {
            emit_list_sort_scalar(alloc, intrinsic.key == CollectionElement::I64)
        }
        CollectionOperation::ListMin => {
            emit_list_extreme_scalar(true, intrinsic.key == CollectionElement::I64)
        }
        CollectionOperation::ListMax => {
            emit_list_extreme_scalar(false, intrinsic.key == CollectionElement::I64)
        }
    }
}

/// `() -> (0, 0)`: the empty map/set is the null table with count 0.
fn emit_collection_empty() -> Function {
    let mut body = Function::new(vec![]);
    ops!(body;
        Instruction::I32Const(0), Instruction::I32Const(0), Instruction::End,
    );
    body
}

/// `(table, count)` passthrough for `length`.
fn emit_collection_length() -> Function {
    let mut body = Function::new(vec![]);
    ops!(body;
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::End,
    );
    body
}

/// Number of flat parameters one element contributes (a `Text`/`Bytes`
/// pair is two i32s; a scalar is one i64).
fn element_param_count(element: CollectionElement) -> u32 {
    if collection_is_pair(element) { 2 } else { 1 }
}

/// Linear scan: pushes the index of the first entry whose key equals the
/// argument, or `count` when absent. `index` is the scratch local holding
/// the scan position; parameters are table(0), count(1), key(2..).
fn emit_find_entry(body: &mut Function, intrinsic: CollectionIntrinsic, index: u32) {
    let entry_width = collection_entry_width(intrinsic);
    let key = intrinsic.key;
    // verdict lives in local 9; the byte-loop cursor in local 8 (pair keys).
    ops!(body;
        Instruction::I32Const(0), Instruction::LocalSet(index),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(index), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
    );
    if collection_is_pair(key) {
        // Content equality: equal length and equal bytes. Pointer identity
        // would be a semantic trap — dynamic Text built at runtime never
        // shares addresses even when its contents match. The verdict is
        // computed into local 9 with flat, stack-neutral If arms; label
        // depths here (innermost first): byte-If(0), byte-Loop(1),
        // byte-Block(2), len-If(3), scan-Loop(4), scan-Block(5).
        ops!(body;
            Instruction::I32Const(1), Instruction::LocalSet(9),
            Instruction::LocalGet(3),
            Instruction::LocalGet(0), Instruction::LocalGet(index), Instruction::I32Const(entry_width), Instruction::I32Mul,
            Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
            Instruction::I32Ne,
            Instruction::If(BlockType::Empty),
            Instruction::I32Const(0), Instruction::LocalSet(9),
            Instruction::Else,
            Instruction::I32Const(0), Instruction::LocalSet(8),
            Instruction::Block(BlockType::Empty),
            Instruction::Loop(BlockType::Empty),
            Instruction::LocalGet(8), Instruction::LocalGet(3), Instruction::I32GeU,
            Instruction::BrIf(1),
            Instruction::LocalGet(2), Instruction::LocalGet(8), Instruction::I32Add,
            Instruction::I32Load8U(mem(0, 0)),
            Instruction::LocalGet(0), Instruction::LocalGet(index), Instruction::I32Const(entry_width), Instruction::I32Mul,
            Instruction::I32Add, Instruction::I32Load(mem(0, 2)), Instruction::LocalGet(8), Instruction::I32Add,
            Instruction::I32Load8U(mem(0, 0)),
            Instruction::I32Ne,
            Instruction::If(BlockType::Empty),
            Instruction::I32Const(0), Instruction::LocalSet(9),
            Instruction::Br(2),
            Instruction::End,
            Instruction::LocalGet(8), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(8),
            Instruction::Br(0),
            Instruction::End, Instruction::End,
            Instruction::End,
        );
    } else {
        ops!(body;
            Instruction::LocalGet(0), Instruction::LocalGet(index), Instruction::I32Const(entry_width), Instruction::I32Mul,
            Instruction::I32Add, Instruction::I64Load(mem(0, 3)),
            Instruction::LocalGet(2), Instruction::I64Eq,
            Instruction::LocalSet(9),
        );
    }
    // A verdict of 1 exits the scan (index = match position); 0 continues.
    // Depths from here: scan-Loop(0), scan-Block(1).
    ops!(body;
        Instruction::LocalGet(9),
        Instruction::BrIf(1),
        Instruction::LocalGet(index), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(index),
        Instruction::Br(0),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(index),
    );
}

/// Emits the key/value write at byte offset `table + slot * entry_width`.
fn emit_store_key(
    body: &mut Function,
    key: CollectionElement,
    table_local: u32,
    slot_local: u32,
    entry_width: i32,
) {
    ops!(body;
        Instruction::LocalGet(table_local), Instruction::LocalGet(slot_local),
        Instruction::I32Const(entry_width), Instruction::I32Mul, Instruction::I32Add,
    );
    if collection_is_pair(key) {
        ops!(body;
            Instruction::LocalGet(2), Instruction::I32Store(mem(0, 2)),
            Instruction::LocalGet(table_local), Instruction::LocalGet(slot_local),
            Instruction::I32Const(entry_width), Instruction::I32Mul,
            Instruction::I32Add, Instruction::I32Const(4), Instruction::I32Add,
            Instruction::LocalGet(3), Instruction::I32Store(mem(0, 2)),
        );
    } else {
        ops!(body;
            Instruction::LocalGet(2), Instruction::I64Store(mem(0, 3)),
        );
    }
}

fn emit_store_value(
    body: &mut Function,
    value: CollectionElement,
    value_base: u32,
    table_local: u32,
    slot_local: u32,
    entry_width: i32,
) {
    ops!(body;
        Instruction::LocalGet(table_local), Instruction::LocalGet(slot_local),
        Instruction::I32Const(entry_width), Instruction::I32Mul,
        Instruction::I32Add, Instruction::I32Const(8), Instruction::I32Add,
    );
    if collection_is_pair(value) {
        ops!(body;
            Instruction::LocalGet(value_base), Instruction::I32Store(mem(0, 2)),
            Instruction::LocalGet(table_local), Instruction::LocalGet(slot_local),
            Instruction::I32Const(entry_width), Instruction::I32Mul,
            Instruction::I32Add, Instruction::I32Const(12), Instruction::I32Add,
            Instruction::LocalGet(value_base + 1), Instruction::I32Store(mem(0, 2)),
        );
    } else {
        ops!(body;
            Instruction::LocalGet(value_base), Instruction::I64Store(mem(0, 3)),
        );
    }
}

/// Allocates a geometrically sized collection table with a 16-byte private
/// header (`SICO`, `used`, `capacity`, `magic2`) and copies `count` existing
/// entries from param 0 into `new_local`.
#[allow(clippy::too_many_arguments)]
fn emit_alloc_collection_table(
    body: &mut Function,
    alloc: u32,
    entry_width: i32,
    magic2: i32,
    used_local: u32,
    cap_local: u32,
    raw_base_local: u32,
    new_local: u32,
) {
    // Compute geometric capacity >= max(4, used_local).
    ops!(body;
        Instruction::I32Const(4), Instruction::LocalSet(cap_local),
        Instruction::Block(BlockType::Empty), Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(cap_local), Instruction::LocalGet(used_local), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(cap_local), Instruction::I32Const(0x0400_0000), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(used_local), Instruction::LocalSet(cap_local), Instruction::Br(2),
        Instruction::End,
        Instruction::LocalGet(cap_local), Instruction::I32Const(1), Instruction::I32Shl,
        Instruction::LocalSet(cap_local), Instruction::Br(0),
        Instruction::End, Instruction::End,
        // alloc_bytes = capacity * entry_width + 16 (checked against wrap).
        Instruction::LocalGet(cap_local), Instruction::I32Const(entry_width), Instruction::I32Mul,
        Instruction::LocalTee(raw_base_local),
        Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalTee(new_local), Instruction::LocalGet(raw_base_local), Instruction::I32LtU,
        Instruction::If(BlockType::Empty), Instruction::Unreachable, Instruction::End,
        Instruction::LocalGet(new_local), Instruction::Call(alloc), Instruction::LocalSet(raw_base_local),
        Instruction::LocalGet(raw_base_local), Instruction::I32Const(0x5349_434f), Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(raw_base_local), Instruction::LocalGet(used_local), Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(raw_base_local), Instruction::LocalGet(cap_local), Instruction::I32Store(mem(8, 2)),
        Instruction::LocalGet(raw_base_local), Instruction::I32Const(magic2), Instruction::I32Store(mem(12, 2)),
        Instruction::LocalGet(raw_base_local), Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalSet(new_local),
        Instruction::LocalGet(new_local), Instruction::LocalGet(0), Instruction::LocalGet(1),
        Instruction::I32Const(entry_width), Instruction::I32Mul,
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
    );
}

/// `(out_table, out_count) = put(table, count, key..., value...)`:
/// persistent copy-on-put. A new key on the latest logical version with spare
/// capacity in its private 16-byte header (`SICO`/`MAPS`) appends in place
/// (amortized O(1) allocation); updating an existing key or appending to a
/// stale alias takes the geometric-growth copy path so older versions stay
/// immutable and first-insertion order is preserved.
#[allow(clippy::too_many_lines)]
fn emit_map_put(intrinsic: CollectionIntrinsic, alloc: u32) -> Function {
    const MAP_MAGIC2: i32 = 0x4d41_5053; // "MAPS"
    let entry_width = collection_entry_width(intrinsic);
    let key = intrinsic.key;
    let value = intrinsic.value.expect("map.put carries a value element");
    let params = 2 + element_param_count(key) + element_param_count(value);
    let value_base = 2 + element_param_count(key);
    // Locals 8 and 9 are reserved for `emit_find_entry`; place all helper
    // locals at >= 10 so they never alias the scan scratch slots.
    let base = params.max(10);
    let new = base;
    let found = base + 1;
    let index = base + 2;
    let next_count = base + 3;
    let capacity = base + 4;
    let old_base = base + 5;
    let raw_base = base + 6;
    let locals_needed = (base + 7) - params;
    let mut body = Function::new(vec![(locals_needed, ValType::I32)]);

    emit_find_entry(&mut body, intrinsic, index);
    ops!(body;
        Instruction::LocalSet(found),
        // Existing key (found < count): copy-on-write overwrite at `found`.
        Instruction::LocalGet(found), Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
    );
    emit_alloc_collection_table(
        &mut body,
        alloc,
        entry_width,
        MAP_MAGIC2,
        1,
        capacity,
        raw_base,
        new,
    );
    emit_store_value(&mut body, value, value_base, new, found, entry_width);
    ops!(body;
        Instruction::LocalGet(new), Instruction::LocalGet(1), Instruction::Return,
        Instruction::End,
        // New key: next_count = count + 1 (checked).
        Instruction::LocalGet(1), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalTee(next_count), Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Empty), Instruction::Unreachable, Instruction::End,
        // Fast path: append in place when `table` carries our private header,
        // is the latest logical version, and has spare capacity.
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32Sub,
        Instruction::LocalSet(old_base),
        Instruction::LocalGet(old_base), Instruction::I32Load(mem(0, 2)),
        Instruction::I32Const(0x5349_434f), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(old_base), Instruction::I32Load(mem(12, 2)),
        Instruction::I32Const(MAP_MAGIC2), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(old_base), Instruction::I32Load(mem(4, 2)),
        Instruction::LocalGet(1), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(old_base), Instruction::I32Load(mem(8, 2)),
        Instruction::LocalGet(next_count), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
    );
    emit_store_key(&mut body, key, 0, 1, entry_width);
    emit_store_value(&mut body, value, value_base, 0, 1, entry_width);
    ops!(body;
        Instruction::LocalGet(old_base), Instruction::LocalGet(next_count), Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(0), Instruction::LocalGet(next_count), Instruction::Return,
        Instruction::End, Instruction::End, Instruction::End,
        Instruction::End, Instruction::End,
    );
    // Slow path: allocate geometrically sized table, copy prefix, append entry.
    emit_alloc_collection_table(
        &mut body,
        alloc,
        entry_width,
        MAP_MAGIC2,
        next_count,
        capacity,
        raw_base,
        new,
    );
    emit_store_key(&mut body, key, new, 1, entry_width);
    emit_store_value(&mut body, value, value_base, new, 1, entry_width);
    ops!(body;
        Instruction::LocalGet(new), Instruction::LocalGet(next_count),
        Instruction::End,
    );
    body
}

/// `(out_table, out_count) = add(set, count, key...)`: persistent copy-on-add.
/// An existing key returns `(set, count)` directly with zero allocation; a new
/// key appends in place when the latest logical version has spare capacity in
/// its private 16-byte header (`SICO`/`SETS`), otherwise grows geometrically.
#[allow(clippy::too_many_lines)]
fn emit_set_add(intrinsic: CollectionIntrinsic, alloc: u32) -> Function {
    const SET_MAGIC2: i32 = 0x5345_5453; // "SETS"
    let entry_width = collection_entry_width(intrinsic);
    let key = intrinsic.key;
    let params = 2 + element_param_count(key);
    let base = params.max(10);
    let new = base;
    let found = base + 1;
    let index = base + 2;
    let next_count = base + 3;
    let capacity = base + 4;
    let old_base = base + 5;
    let raw_base = base + 6;
    let locals_needed = (base + 7) - params;
    let mut body = Function::new(vec![(locals_needed, ValType::I32)]);

    emit_find_entry(&mut body, intrinsic, index);
    ops!(body;
        Instruction::LocalSet(found),
        // Existing key: return unchanged with zero allocation.
        Instruction::LocalGet(found), Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::Return,
        Instruction::End,
        // New key: next_count = count + 1 (checked).
        Instruction::LocalGet(1), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalTee(next_count), Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Empty), Instruction::Unreachable, Instruction::End,
        // Fast path: append in place on latest version with spare capacity.
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32Sub,
        Instruction::LocalSet(old_base),
        Instruction::LocalGet(old_base), Instruction::I32Load(mem(0, 2)),
        Instruction::I32Const(0x5349_434f), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(old_base), Instruction::I32Load(mem(12, 2)),
        Instruction::I32Const(SET_MAGIC2), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(old_base), Instruction::I32Load(mem(4, 2)),
        Instruction::LocalGet(1), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(old_base), Instruction::I32Load(mem(8, 2)),
        Instruction::LocalGet(next_count), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
    );
    emit_store_key(&mut body, key, 0, 1, entry_width);
    ops!(body;
        Instruction::LocalGet(old_base), Instruction::LocalGet(next_count), Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(0), Instruction::LocalGet(next_count), Instruction::Return,
        Instruction::End, Instruction::End, Instruction::End,
        Instruction::End, Instruction::End,
    );
    emit_alloc_collection_table(
        &mut body,
        alloc,
        entry_width,
        SET_MAGIC2,
        next_count,
        capacity,
        raw_base,
        new,
    );
    emit_store_key(&mut body, key, new, 1, entry_width);
    ops!(body;
        Instruction::LocalGet(new), Instruction::LocalGet(next_count),
        Instruction::End,
    );
    body
}

/// `(found) = has(table, count, key...)`. Scratch local after params: scan.
fn emit_map_has(intrinsic: CollectionIntrinsic) -> Function {
    let params = 2 + element_param_count(intrinsic.key);
    let index = params;
    let mut body = Function::new(vec![(index + 9, ValType::I32)]);
    emit_find_entry(&mut body, intrinsic, index);
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32LtU, Instruction::End,
    );
    body
}

/// `(tag, payload) = get(table, count, key...)`: found -> tag 0 and the
/// value slot; missing -> tag 1 with the overflow discriminant 0. Locals
/// after params: tag, payload, scan.
fn emit_map_get(intrinsic: CollectionIntrinsic) -> Function {
    let entry_width = collection_entry_width(intrinsic);
    let value = intrinsic.value.expect("map.get carries a value element");
    let params = 2 + element_param_count(intrinsic.key);
    let tag = params;
    let payload = params + 1;
    let index = params + 2;
    // tag and scan index are i32; only the payload is i64. Local groups
    // are declared in index order: tag, payload, index, then i32 scratch.
    let scratch_count = index + 10 - tag - 2;
    let mut body = Function::new(vec![
        (1, ValType::I32),
        (1, ValType::I64),
        (scratch_count, ValType::I32),
    ]);
    emit_find_entry(&mut body, intrinsic, index);
    ops!(body;
        Instruction::LocalSet(index),
        Instruction::LocalGet(index), Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::LocalSet(tag),
        Instruction::LocalGet(0), Instruction::LocalGet(index), Instruction::I32Const(entry_width), Instruction::I32Mul,
        Instruction::I32Add, Instruction::I32Const(8), Instruction::I32Add,
    );
    if collection_is_pair(value) {
        ops!(body;
            Instruction::I32Load(mem(0, 2)), Instruction::I64ExtendI32U, Instruction::LocalSet(payload),
        );
    } else {
        ops!(body;
            Instruction::I64Load(mem(0, 3)), Instruction::LocalSet(payload),
        );
    }
    ops!(body;
        Instruction::Else,
        Instruction::I32Const(1), Instruction::LocalSet(tag),
        Instruction::I64Const(0), Instruction::LocalSet(payload),
        Instruction::End,
        Instruction::LocalGet(tag), Instruction::LocalGet(payload), Instruction::End,
    );
    body
}

/// `(out_table, out_count) = keys(table, count)`: a map entry is 16 bytes
/// (key slot + value slot) while a `List[Text]` table strides 8, so the key
/// pairs are compacted into a fresh table. Returning the entries table
/// directly would read the value slot of entry `i` as key `i + 1`. A
/// zero-count map allocates a zero-size block that is never stored to (the
/// copy loop exits immediately), matching the proven-empty split tables.
fn emit_map_keys(alloc: u32) -> Function {
    let mut body = Function::new(vec![(2, ValType::I32)]);
    // locals: i(2), new(3); entries stride 16, list slots stride 8.
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::Call(alloc), Instruction::LocalSet(3),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(3), Instruction::LocalGet(2), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(0), Instruction::LocalGet(2), Instruction::I32Const(4),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(0, 2)),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(3), Instruction::LocalGet(2), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(0), Instruction::LocalGet(2), Instruction::I32Const(4),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(2), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(2),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::End,
    );
    body
}

/// `(out_table, out_count) = values(table, count)`: mirrors `keys`, but
/// copies the value slot (entries offset +8). The copy is two 32-bit loads
/// and stores, which is byte-identical for both slot widths: a `Text` value
/// slot is a `(ptr, len)` pair, a fixed-width value slot is one little-endian
/// 8-byte scalar — and the RFC-0046 D4 numeric list tables stride the same
/// 8-byte slots, so `map.values[Text,I64]` needs no separate emitter.
fn emit_map_values(alloc: u32) -> Function {
    let mut body = Function::new(vec![(2, ValType::I32)]);
    // locals: i(2), new(3); entries stride 16, list slots stride 8.
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::Call(alloc), Instruction::LocalSet(3),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(3), Instruction::LocalGet(2), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(0), Instruction::LocalGet(2), Instruction::I32Const(4),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Const(8), Instruction::I32Add,
        Instruction::I32Load(mem(0, 2)),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(3), Instruction::LocalGet(2), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(0), Instruction::LocalGet(2), Instruction::I32Const(4),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Const(8), Instruction::I32Add,
        Instruction::I32Load(mem(4, 2)),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(2), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(2),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::End,
    );
    body
}

/// `(out_table, out_count) = to_list(table, count)`: a set entry IS one
/// 8-byte key slot, so the entries table already has the `List[Text]`
/// layout and the pair is returned unchanged — zero-copy is exact, not an
/// approximation. The key material lives in the same arena as the set, and
/// copy-on-write keeps the shared table immutable after creation.
fn emit_set_to_list() -> Function {
    let mut body = Function::new(vec![]);
    ops!(body;
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::End,
    );
    body
}

// ---------------------------------------------------------------------------
// RFC-0045 stdlib batch 2 (STEP-0174).
// ---------------------------------------------------------------------------

/// `(equal) = bytes.equal(a, a_len, b, b_len)`: length gate then a byte loop.
fn emit_bytes_equal() -> Function {
    let mut body = Function::new(vec![(1, ValType::I32)]);
    // local: i(4)
    ops!(body;
        Instruction::LocalGet(1), Instruction::LocalGet(3), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::Return,
        Instruction::End,
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::If(BlockType::Empty), Instruction::I32Const(1), Instruction::Return, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(4), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
        Instruction::I32Ne,
        Instruction::If(BlockType::Empty), Instruction::I32Const(0), Instruction::Return, Instruction::End,
        Instruction::LocalGet(4), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(4),
        Instruction::Br(0), Instruction::End, Instruction::Unreachable, Instruction::End,
    );
    body
}

/// `(order) = text.compare(a, a_len, b, b_len)`: byte-order lexicographic,
/// `-1`/`0`/`+1` as i64. Shared by `list.sort`/`min`/`max` via cross-helper
/// calls, so its registration is forced through `helper_dependencies`.
fn emit_text_compare() -> Function {
    let mut body = Function::new(vec![(2, ValType::I32), (1, ValType::I64)]);
    // locals: min_len(4), i(5). Label depths from the loop body:
    // 0 = Loop (continue), 1 = Block (done).
    ops!(body;
        // min_len = min(a_len, b_len)
        Instruction::LocalGet(1), Instruction::LocalGet(3),
        Instruction::LocalGet(1), Instruction::LocalGet(3), Instruction::I32LeU,
        Instruction::Select,
        Instruction::LocalSet(4),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::LocalGet(4), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(5), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
        Instruction::LocalGet(2), Instruction::LocalGet(5), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
        Instruction::I32LtU,
        Instruction::If(BlockType::Empty), Instruction::I64Const(-1), Instruction::Return, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(5), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
        Instruction::LocalGet(2), Instruction::LocalGet(5), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
        Instruction::I32GtU,
        Instruction::If(BlockType::Empty), Instruction::I64Const(1), Instruction::Return, Instruction::End,
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(5),
        Instruction::Br(0), Instruction::End, Instruction::End,
        // equal prefix: the shorter text sorts first
        Instruction::LocalGet(1), Instruction::LocalGet(3), Instruction::I32LtU,
        Instruction::If(BlockType::Empty), Instruction::I64Const(-1), Instruction::Return, Instruction::End,
        Instruction::LocalGet(1), Instruction::LocalGet(3), Instruction::I32GtU,
        Instruction::If(BlockType::Empty), Instruction::I64Const(1), Instruction::Return, Instruction::End,
        Instruction::I64Const(0), Instruction::End,
    );
    body
}

/// `(offset, char_len) = text.char_loc(ptr, len, char_index)`; `char_len`
/// 0 is the out-of-range sentinel (`Text` chars are never zero bytes).
/// Text values are canonically valid UTF-8 in-language, so lead-byte
/// classification needs no continuation validation here.
fn emit_char_loc() -> Function {
    let mut body = Function::new(vec![(4, ValType::I32)]);
    // locals: offset(3), count(4), byte(5), advance(6)
    let decode_advance = |body: &mut Function| {
        // byte in local 5; writes the advance into local 6.
        ops!(body;
            Instruction::LocalGet(5), Instruction::I32Const(0x80), Instruction::I32LtU,
            Instruction::If(BlockType::Empty),
            Instruction::I32Const(1), Instruction::LocalSet(6),
            Instruction::Else,
            Instruction::LocalGet(5), Instruction::I32Const(0xE0), Instruction::I32LtU,
            Instruction::If(BlockType::Empty),
            Instruction::I32Const(2), Instruction::LocalSet(6),
            Instruction::Else,
            Instruction::LocalGet(5), Instruction::I32Const(0xF0), Instruction::I32LtU,
            Instruction::If(BlockType::Empty),
            Instruction::I32Const(3), Instruction::LocalSet(6),
            Instruction::Else,
            Instruction::I32Const(4), Instruction::LocalSet(6),
            Instruction::End, Instruction::End, Instruction::End,
        );
    };
    ops!(body;
        Instruction::I32Const(0), Instruction::LocalSet(3),
        Instruction::I32Const(0), Instruction::LocalSet(4),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        // exhausted: index is beyond the char count
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(0), Instruction::I32Const(0), Instruction::Return,
        Instruction::End,
        // boundary reached: report (offset, char_len at offset)
        Instruction::LocalGet(4), Instruction::LocalGet(2), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::LocalSet(5),
    );
    decode_advance(&mut body);
    ops!(body;
        Instruction::LocalGet(3), Instruction::LocalGet(6), Instruction::Return,
        Instruction::End,
        // advance to the next boundary
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::LocalSet(5),
    );
    decode_advance(&mut body);
    ops!(body;
        Instruction::LocalGet(3), Instruction::LocalGet(6), Instruction::I32Add,
        Instruction::LocalSet(3),
        Instruction::LocalGet(4), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(4),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::Unreachable, Instruction::End,
    );
    body
}

/// `(out, written) = text.format(template, template_len, args, arg_count)`:
/// `{N}` inserts args[N]; `{{`/`}}` are literal-brace escapes; any other
/// brace sequence — unknown index, garbage, unterminated — is copied
/// verbatim (RFC-0045 D3, specified deterministic behavior).
///
/// Single pass into an upper-bound allocation (`template_len` plus every
/// argument length; placeholders never emit more than their argument, and
/// escapes never emit more than their two source bytes). The bounded arena
/// is reclaimed per call, so the slack costs address space only.
#[allow(clippy::too_many_lines)]
fn emit_format(alloc: u32) -> Function {
    let mut body = Function::new(vec![(10, ValType::I32)]);
    // params: template(0), template_len(1), args table(2), arg count(3)
    // locals: out(4), bound(5), i(6), j(7), n(8), byte(9), arg_ptr(10),
    //         arg_len(11), dst(12), seen_digit(13)
    //
    // Scan label depths: directly in the loop body 0 = Loop (continue),
    // 1 = Block (done); inside the brace-classification If 0 = If,
    // 1 = Loop, 2 = Block.
    ops!(body;
        // bound = template_len + sum of argument lengths
        Instruction::LocalGet(1), Instruction::LocalSet(5),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::LocalGet(3), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(5),
        Instruction::LocalGet(2), Instruction::LocalGet(7), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
        Instruction::I32Add, Instruction::LocalSet(5),
        Instruction::LocalGet(7), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(7),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(5), Instruction::Call(alloc), Instruction::LocalSet(4),
        Instruction::LocalGet(4), Instruction::LocalSet(12),
        Instruction::I32Const(0), Instruction::LocalSet(6),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(6), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(6), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::LocalSet(9),
        // opening brace?
        Instruction::LocalGet(9), Instruction::I32Const(123), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        // peek t[i+1] guarded: one i32 leaves each arm
        Instruction::LocalGet(6), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Result(ValType::I32)),
        Instruction::LocalGet(0), Instruction::LocalGet(6), Instruction::I32Const(1),
        Instruction::I32Add, Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
        Instruction::Else,
        Instruction::I32Const(0),
        Instruction::End,
        Instruction::LocalSet(8),
        // `{{` escape
        Instruction::LocalGet(8), Instruction::I32Const(123), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(12), Instruction::I32Const(123), Instruction::I32Store8(mem(0, 0)),
        Instruction::LocalGet(12), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(12),
        Instruction::LocalGet(6), Instruction::I32Const(2), Instruction::I32Add,
        Instruction::LocalSet(6),
        Instruction::Br(2),
        Instruction::End,
        // `{N}` placeholder parse: branch-free verdict into local 13
        Instruction::I32Const(0), Instruction::LocalSet(8),
        Instruction::I32Const(0), Instruction::LocalSet(13),
        Instruction::LocalGet(6), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(7),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(7), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::LocalSet(9),
        Instruction::LocalGet(9), Instruction::I32Const(48), Instruction::I32LtU,
        Instruction::LocalGet(9), Instruction::I32Const(57), Instruction::I32GtU,
        Instruction::I32Or,
        Instruction::BrIf(1),
        Instruction::LocalGet(8), Instruction::I32Const(100_000), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(-1), Instruction::LocalSet(8),
        Instruction::Br(2),
        Instruction::End,
        Instruction::LocalGet(8), Instruction::I32Const(10), Instruction::I32Mul,
        Instruction::LocalGet(9), Instruction::I32Const(48), Instruction::I32Sub,
        Instruction::I32Add, Instruction::LocalSet(8),
        Instruction::I32Const(1), Instruction::LocalSet(13),
        Instruction::LocalGet(7), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(7),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(13),
        Instruction::LocalGet(7), Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::I32And,
        Instruction::LocalGet(0), Instruction::LocalGet(7), Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)), Instruction::I32Const(125), Instruction::I32Eq,
        Instruction::I32And,
        Instruction::LocalGet(8), Instruction::I32Const(-1), Instruction::I32Ne,
        Instruction::I32And,
        Instruction::LocalGet(8), Instruction::LocalGet(3), Instruction::I32LtU,
        Instruction::I32And,
        Instruction::LocalSet(13),
        Instruction::LocalGet(13),
        Instruction::If(BlockType::Empty),
        // copy the referenced argument
        Instruction::LocalGet(2), Instruction::LocalGet(8), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(0, 2)),
        Instruction::LocalSet(10),
        Instruction::LocalGet(2), Instruction::LocalGet(8), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
        Instruction::LocalSet(11),
        Instruction::LocalGet(12), Instruction::LocalGet(10), Instruction::LocalGet(11),
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(12), Instruction::LocalGet(11), Instruction::I32Add,
        Instruction::LocalSet(12),
        Instruction::LocalGet(7), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(6),
        Instruction::Br(2),
        Instruction::End,
        // verbatim `{`
        Instruction::LocalGet(12), Instruction::I32Const(123), Instruction::I32Store8(mem(0, 0)),
        Instruction::LocalGet(12), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(12),
        Instruction::LocalGet(6), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(6),
        Instruction::Br(1),
        Instruction::End,
        // closing brace escape?
        Instruction::LocalGet(9), Instruction::I32Const(125), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(6), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalGet(1), Instruction::I32LtU,
        Instruction::If(BlockType::Result(ValType::I32)),
        Instruction::LocalGet(0), Instruction::LocalGet(6), Instruction::I32Const(1),
        Instruction::I32Add, Instruction::I32Add,
        Instruction::I32Load8U(mem(0, 0)),
        Instruction::Else,
        Instruction::I32Const(0),
        Instruction::End,
        Instruction::LocalSet(8),
        Instruction::LocalGet(8), Instruction::I32Const(125), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(12), Instruction::I32Const(125), Instruction::I32Store8(mem(0, 0)),
        Instruction::LocalGet(12), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(12),
        Instruction::LocalGet(6), Instruction::I32Const(2), Instruction::I32Add,
        Instruction::LocalSet(6),
        Instruction::Br(2),
        Instruction::End,
        Instruction::End,
        // plain literal byte
        Instruction::LocalGet(12), Instruction::LocalGet(9), Instruction::I32Store8(mem(0, 0)),
        Instruction::LocalGet(12), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(12),
        Instruction::LocalGet(6), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(6),
        Instruction::Br(0), Instruction::End, Instruction::End,
        // (out, written) — written is the true emitted length
        Instruction::LocalGet(4), Instruction::LocalGet(12), Instruction::LocalGet(4),
        Instruction::I32Sub, Instruction::End,
    );
    body
}
/// `(table, count) = list.sort(table, count)`: stable insertion sort into a
/// fresh table, byte-order ascending via the shared `sico.text.compare`
/// helper (registered through `helper_dependencies`).
#[allow(clippy::too_many_lines)]
fn emit_list_sort(alloc: u32, helpers: &std::collections::BTreeMap<&'static str, u32>) -> Function {
    let compare = helpers["sico.text.compare"];
    let mut body = Function::new(vec![(9, ValType::I32), (1, ValType::I64)]);
    // params: table(0), count(1)
    // i32 locals: new(2), i(3), j(4), key_ptr(5), key_len(6), prev_ptr(7),
    //             prev_len(8), tmp_ptr(9), tmp_len(10)
    // i64 local: order(11)
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::Call(alloc), Instruction::LocalSet(2),
        Instruction::LocalGet(2), Instruction::LocalGet(0), Instruction::LocalGet(1),
        Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(1), Instruction::I32Const(2), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::Return,
        Instruction::End,
        Instruction::I32Const(1), Instruction::LocalSet(3),
        // outer: for i in 1..count
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(2), Instruction::LocalGet(3), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(0, 2)),
        Instruction::LocalSet(5),
        Instruction::LocalGet(2), Instruction::LocalGet(3), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
        Instruction::LocalSet(6),
        Instruction::LocalGet(3), Instruction::LocalSet(4),
        // inner: shift larger predecessors right
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::I32Eqz,
        Instruction::BrIf(1),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(1),
        Instruction::I32Sub, Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::I32Add, Instruction::I32Load(mem(0, 2)),
        Instruction::LocalSet(7),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(1),
        Instruction::I32Sub, Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
        Instruction::LocalSet(8),
        Instruction::LocalGet(7), Instruction::LocalGet(8),
        Instruction::LocalGet(5), Instruction::LocalGet(6),
        Instruction::Call(compare),
        Instruction::LocalSet(11),
        // order > 0 -> shift; otherwise the insertion point is found
        Instruction::LocalGet(11), Instruction::I64Const(0), Instruction::I64GtS,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(0, 2)),
        Instruction::LocalSet(9),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
        Instruction::LocalSet(10),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(7), Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(8), Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(4), Instruction::I32Const(-1), Instruction::I32Add,
        Instruction::LocalSet(4),
        // continue the inner scan: from inside the If the inner Loop is
        // depth 1 (the If itself is depth 0)
        Instruction::Br(1),
        Instruction::End,
        Instruction::Br(1),
        Instruction::End, Instruction::End,
        // slot[j] = key
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(5), Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(6), Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(3),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::End,
    );
    body
}

/// `(ptr, len) = list.min|max(table, count, default_ptr, default_len)`:
/// the extreme element, or the default when the list is empty. Total
/// function by RFC-0045 D2 — no error ceremony.
fn emit_list_extreme(
    helpers: &std::collections::BTreeMap<&'static str, u32>,
    is_min: bool,
) -> Function {
    let compare = helpers["sico.text.compare"];
    let mut body = Function::new(vec![(5, ValType::I32), (1, ValType::I64)]);
    // params: table(0), count(1), default_ptr(2), default_len(3)
    // locals: best_ptr(4), best_len(5), i(6), cur_ptr(7), cur_len(8); order(9 i64)
    ops!(body;
        // empty list: return the default argument
        Instruction::LocalGet(1), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(3), Instruction::Return,
        Instruction::End,
        Instruction::LocalGet(0), Instruction::I32Load(mem(0, 2)),
        Instruction::LocalSet(4),
        Instruction::LocalGet(0), Instruction::I32Load(mem(4, 2)),
        Instruction::LocalSet(5),
        Instruction::I32Const(1), Instruction::LocalSet(6),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(6), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(6), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(0, 2)),
        Instruction::LocalSet(7),
        Instruction::LocalGet(0), Instruction::LocalGet(6), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I32Load(mem(4, 2)),
        Instruction::LocalSet(8),
        Instruction::LocalGet(4), Instruction::LocalGet(5),
        Instruction::LocalGet(7), Instruction::LocalGet(8),
        Instruction::Call(compare),
        Instruction::LocalSet(9),
        // min: replace the best when order > 0; max: when order < 0
    );
    if is_min {
        ops!(body;
            Instruction::LocalGet(9), Instruction::I64Const(0), Instruction::I64GtS,
        );
    } else {
        ops!(body;
            Instruction::LocalGet(9), Instruction::I64Const(0), Instruction::I64LtS,
        );
    }
    ops!(body;
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::LocalSet(4),
        Instruction::LocalGet(8), Instruction::LocalSet(5),
        Instruction::End,
        Instruction::LocalGet(6), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(6),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(4), Instruction::LocalGet(5), Instruction::End,
    );
    body
}

// ---------------------------------------------------------------------------
// RFC-0046 D4 numeric list monomorphs (STEP-0175). A `List[I64]`/`List[U64]`
// table strides 8 bytes per slot holding the little-endian value itself —
// the same slot width map/set scalar entries use, so `map.values[Text,I64]`
// copies are byte-layout-identical. Ordering comparisons are signed for
// `I64`, unsigned for `U64` (numeric order, matching `I64.less_than`).
// ---------------------------------------------------------------------------

/// `(tag, value) = list.get(table, count, index)`: the packed two-slot
/// `Result[I64|U64, NumericError]` shape (tag 0 + payload, or tag 1 + 0).
fn emit_list_get_scalar() -> Function {
    let mut body = Function::new(vec![(1, ValType::I32), (1, ValType::I64)]);
    // params: table(0), count(1), index(2 i64); locals: tag(3), value(4)
    ops!(body;
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::I64ExtendI32U,
        Instruction::I64GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(1), Instruction::LocalSet(3),
        Instruction::I64Const(0), Instruction::LocalSet(4),
        Instruction::Else,
        Instruction::I32Const(0), Instruction::LocalSet(3),
        Instruction::LocalGet(0), Instruction::LocalGet(2), Instruction::I32WrapI64,
        Instruction::I32Const(3), Instruction::I32Shl, Instruction::I32Add,
        Instruction::I64Load(mem(0, 3)), Instruction::LocalSet(4),
        Instruction::End,
        Instruction::LocalGet(3), Instruction::LocalGet(4), Instruction::End,
    );
    body
}

/// `(table, count) = list.append(table, count, value)`: copy-on-write into a
/// geometrically sized table, like the Text pair-slot version.
fn emit_list_append_scalar(alloc: u32) -> Function {
    let mut body = Function::new(vec![(5, ValType::I32)]);
    // params: table(0), count(1), value(2 i64)
    // locals: base(3), table(4), capacity(5), next count(6), old base(7)
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(6),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32Sub,
        Instruction::LocalSet(7),
        Instruction::LocalGet(7), Instruction::I32Load(mem(0, 2)),
        Instruction::I32Const(0x5349_4c4e), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::I32Load(mem(12, 2)),
        Instruction::I32Const(0x4c49_5354), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::I32Load(mem(4, 2)),
        Instruction::LocalGet(1), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(7), Instruction::I32Load(mem(8, 2)),
        Instruction::LocalGet(1), Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::LocalGet(1), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(2), Instruction::I64Store(mem(0, 3)),
        Instruction::LocalGet(7), Instruction::LocalGet(6),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(0), Instruction::LocalGet(6), Instruction::Return,
        Instruction::End, Instruction::End, Instruction::End,
        Instruction::End, Instruction::End,
        Instruction::I32Const(1), Instruction::LocalSet(5),
        Instruction::Block(BlockType::Empty), Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::LocalGet(6), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Shl,
        Instruction::LocalSet(5), Instruction::Br(0),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(5), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::I32Const(16), Instruction::I32Add,
        Instruction::Call(alloc), Instruction::LocalSet(3),
        Instruction::LocalGet(3), Instruction::I32Const(0x5349_4c4e),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(3), Instruction::LocalGet(6),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(3), Instruction::LocalGet(5),
        Instruction::I32Store(mem(8, 2)),
        Instruction::LocalGet(3), Instruction::I32Const(0x4c49_5354),
        Instruction::I32Store(mem(12, 2)),
        Instruction::LocalGet(3), Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalSet(4),
        Instruction::LocalGet(4), Instruction::LocalGet(0), Instruction::LocalGet(1),
        Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(4), Instruction::LocalGet(1), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(2), Instruction::I64Store(mem(0, 3)),
        Instruction::LocalGet(4), Instruction::LocalGet(6),
        Instruction::End,
    );
    body
}

/// `(table, count) = list.sort(table, count)`: stable insertion sort into a
/// fresh table, numeric ascending (signed for I64, unsigned for U64).
#[allow(clippy::too_many_lines)]
fn emit_list_sort_scalar(alloc: u32, signed: bool) -> Function {
    let gt = if signed {
        Instruction::I64GtS
    } else {
        Instruction::I64GtU
    };
    let mut body = Function::new(vec![(3, ValType::I32), (2, ValType::I64)]);
    // params: table(0), count(1)
    // i32 locals: new(2), i(3), j(4); i64 locals: key(5), prev(6)
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::Call(alloc), Instruction::LocalSet(2),
        Instruction::LocalGet(2), Instruction::LocalGet(0), Instruction::LocalGet(1),
        Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
        Instruction::LocalGet(1), Instruction::I32Const(2), Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::Return,
        Instruction::End,
        Instruction::I32Const(1), Instruction::LocalSet(3),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(2), Instruction::LocalGet(3), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I64Load(mem(0, 3)),
        Instruction::LocalSet(5),
        Instruction::LocalGet(3), Instruction::LocalSet(4),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(4), Instruction::I32Eqz,
        Instruction::BrIf(1),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(1),
        Instruction::I32Sub, Instruction::I32Const(3), Instruction::I32Shl,
        Instruction::I32Add, Instruction::I64Load(mem(0, 3)),
        Instruction::LocalSet(6),
        Instruction::LocalGet(6), Instruction::LocalGet(5),
    );
    ops!(body; gt);
    ops!(body;
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(6), Instruction::I64Store(mem(0, 3)),
        Instruction::LocalGet(4), Instruction::I32Const(-1), Instruction::I32Add,
        Instruction::LocalSet(4),
        // continue the inner scan: from inside the If the inner Loop is
        // depth 1 (the If itself is depth 0)
        Instruction::Br(1),
        Instruction::End,
        Instruction::Br(1),
        Instruction::End, Instruction::End,
        Instruction::LocalGet(2), Instruction::LocalGet(4), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add,
        Instruction::LocalGet(5), Instruction::I64Store(mem(0, 3)),
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(3),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::End,
    );
    body
}

// ---------------------------------------------------------------------------
// RFC-0047 D5 (STEP-0274): `List[record]` column layout. The list value is
// the same `(table, count)` pair, but the table strides `C` columns of
// 8-byte little-endian cells — column `f` starts at `table + f*capacity*8`
// (ADR-0016 parallel arrays; the capacity stride, not the count stride, is
// what keeps an in-place append from clobbering the next column). The
// 16-byte header at `table-16` carries the list magic, count, capacity and
// tail marker exactly like the scalar numeric lists.
// ---------------------------------------------------------------------------

/// `[tag, field..., error-tag] = list.get[Record](table, count, index)`: the
/// general `Result[record, NumericError]` flat shape. The out-of-range error
/// reports payload zeros; the error-tag slot is 0 (unspecified in v0 — the
/// corpus matches `case error(_)` by tag only).
fn emit_record_list_get(fields: usize) -> Function {
    let fields = u32::try_from(fields).unwrap_or(u32::MAX);
    let base = 6_u32;
    let mut body = Function::new(vec![(3, ValType::I32), (fields, ValType::I64)]);
    // params: table(0), count(1), index(2 i64)
    // i32 locals: tag(3), header(4), capacity(5); i64 locals(6..): field values
    ops!(body;
        Instruction::LocalGet(2), Instruction::LocalGet(1), Instruction::I64ExtendI32U,
        Instruction::I64GeU,
        Instruction::If(BlockType::Empty),
        Instruction::I32Const(1), Instruction::LocalSet(3),
    );
    for field in 0..fields {
        ops!(body; Instruction::I64Const(0), Instruction::LocalSet(base + field));
    }
    ops!(body;
        Instruction::Else,
        Instruction::I32Const(0), Instruction::LocalSet(3),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32Sub,
        Instruction::LocalSet(4),
        Instruction::LocalGet(4), Instruction::I32Load(mem(8, 2)),
        Instruction::LocalSet(5),
    );
    for field in 0..fields {
        // field_f = load64(table + (f*capacity + index)*8)
        ops!(body;
            Instruction::LocalGet(0), Instruction::LocalGet(5),
            Instruction::I32Const((field * 8).cast_signed()), Instruction::I32Mul, Instruction::I32Add,
            Instruction::LocalGet(2), Instruction::I32WrapI64,
            Instruction::I32Const(3), Instruction::I32Shl, Instruction::I32Add,
            Instruction::I64Load(mem(0, 3)), Instruction::LocalSet(base + field),
        );
    }
    ops!(body;
        Instruction::End,
        Instruction::LocalGet(3),
    );
    for field in 0..fields {
        ops!(body; Instruction::LocalGet(base + field));
    }
    ops!(body; Instruction::I32Const(0), Instruction::End);
    body
}

/// `(table, count) = list.append[Record](table, count, field...)`: copy-on-
/// write into a geometrically sized column table, mirroring the scalar
/// numeric append with per-column copies (old stride = old capacity).
#[allow(clippy::too_many_lines)]
fn emit_record_list_append(alloc: u32, fields: usize) -> Function {
    let fields = u32::try_from(fields).unwrap_or(u32::MAX);
    let params = 2 + fields;
    let ncount = params;
    let header = params + 1;
    let ocap = params + 2;
    let ncap = params + 3;
    let nhdr = params + 4;
    let ntable = params + 5;
    let mut body = Function::new(vec![(6, ValType::I32)]);
    // params: table(0), count(1), field_0..(2..2+fields i64)
    // i32 locals: ncount, header, ocap, ncap, nhdr, ntable
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(ncount),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32GeU,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32Sub,
        Instruction::LocalSet(header),
        Instruction::LocalGet(header), Instruction::I32Load(mem(0, 2)),
        Instruction::I32Const(0x5349_4c4e), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(header), Instruction::I32Load(mem(12, 2)),
        Instruction::I32Const(0x4c49_5354), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(header), Instruction::I32Load(mem(4, 2)),
        Instruction::LocalGet(1), Instruction::I32Eq,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(header), Instruction::I32Load(mem(8, 2)),
        Instruction::LocalTee(ocap),
        Instruction::LocalGet(1), Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
    );
    // In-place append: one store per column at (f*capacity + count)*8.
    for field in 0..fields {
        ops!(body;
            Instruction::LocalGet(0), Instruction::LocalGet(ocap),
            Instruction::I32Const((field * 8).cast_signed()), Instruction::I32Mul, Instruction::I32Add,
            Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
            Instruction::I32Add,
            Instruction::LocalGet(2 + field), Instruction::I64Store(mem(0, 3)),
        );
    }
    ops!(body;
        Instruction::LocalGet(header), Instruction::LocalGet(ncount),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(0), Instruction::LocalGet(ncount), Instruction::Return,
        Instruction::End, Instruction::End, Instruction::End,
        Instruction::End, Instruction::End,
        // Geometric growth: first capacity >= ncount, starting at 1.
        Instruction::I32Const(1), Instruction::LocalSet(ncap),
        Instruction::Block(BlockType::Empty), Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(ncap), Instruction::LocalGet(ncount), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(ncap), Instruction::I32Const(1), Instruction::I32Shl,
        Instruction::LocalSet(ncap), Instruction::Br(0),
        Instruction::End, Instruction::End,
        // nhdr = alloc(ncap*C*8 + 16); header + C columns.
        Instruction::LocalGet(ncap), Instruction::I32Const((fields * 8).cast_signed()), Instruction::I32Mul,
        Instruction::I32Const(16), Instruction::I32Add,
        Instruction::Call(alloc), Instruction::LocalSet(nhdr),
        Instruction::LocalGet(nhdr), Instruction::I32Const(0x5349_4c4e),
        Instruction::I32Store(mem(0, 2)),
        Instruction::LocalGet(nhdr), Instruction::LocalGet(ncount),
        Instruction::I32Store(mem(4, 2)),
        Instruction::LocalGet(nhdr), Instruction::LocalGet(ncap),
        Instruction::I32Store(mem(8, 2)),
        Instruction::LocalGet(nhdr), Instruction::I32Const(0x4c49_5354),
        Instruction::I32Store(mem(12, 2)),
        Instruction::LocalGet(nhdr), Instruction::I32Const(16), Instruction::I32Add,
        Instruction::LocalSet(ntable),
        // Copy each column only when there is something to copy (a fresh
        // list has table 0, whose "header" would fault).
        Instruction::LocalGet(1), Instruction::I32Const(0), Instruction::I32Ne,
        Instruction::If(BlockType::Empty),
    );
    if fields > 0 {
        ops!(body;
            Instruction::LocalGet(0), Instruction::I32Const(16), Instruction::I32Sub,
            Instruction::I32Load(mem(8, 2)),
            Instruction::LocalSet(ocap),
        );
        for field in 0..fields {
            ops!(body;
                Instruction::LocalGet(ntable),
                Instruction::LocalGet(ncap), Instruction::I32Const((field * 8).cast_signed()), Instruction::I32Mul,
                Instruction::I32Add,
                Instruction::LocalGet(0),
                Instruction::LocalGet(ocap), Instruction::I32Const((field * 8).cast_signed()), Instruction::I32Mul,
                Instruction::I32Add,
                Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
                Instruction::MemoryCopy { dst_mem: 0, src_mem: 0 },
            );
        }
    }
    ops!(body; Instruction::End);
    // Append the new element: one store per column at (f*ncap + count)*8.
    // Outside the copy guard — a fresh list (count 0) still stores it.
    for field in 0..fields {
        ops!(body;
            Instruction::LocalGet(ntable), Instruction::LocalGet(ncap),
            Instruction::I32Const((field * 8).cast_signed()), Instruction::I32Mul, Instruction::I32Add,
            Instruction::LocalGet(1), Instruction::I32Const(3), Instruction::I32Shl,
            Instruction::I32Add,
            Instruction::LocalGet(2 + field), Instruction::I64Store(mem(0, 3)),
        );
    }
    ops!(body;
        Instruction::LocalGet(ntable), Instruction::LocalGet(ncount), Instruction::End,
    );
    body
}

/// `value = list.min|max(table, count, default)`: the extreme element, or
/// the default when the list is empty (same total-function shape as the
/// Text version, RFC-0045 D2).
fn emit_list_extreme_scalar(is_min: bool, signed: bool) -> Function {
    let replace = match (is_min, signed) {
        (true, true) => Instruction::I64LtS,
        (true, false) => Instruction::I64LtU,
        (false, true) => Instruction::I64GtS,
        (false, false) => Instruction::I64GtU,
    };
    let mut body = Function::new(vec![(1, ValType::I32), (2, ValType::I64)]);
    // params: table(0), count(1), default(2 i64)
    // locals: i(3 i32), best(4 i64), cur(5 i64)
    ops!(body;
        Instruction::LocalGet(1), Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(2), Instruction::Return,
        Instruction::End,
        Instruction::LocalGet(0), Instruction::I64Load(mem(0, 3)),
        Instruction::LocalSet(4),
        Instruction::I32Const(1), Instruction::LocalSet(3),
        Instruction::Block(BlockType::Empty),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GeU,
        Instruction::BrIf(1),
        Instruction::LocalGet(0), Instruction::LocalGet(3), Instruction::I32Const(3),
        Instruction::I32Shl, Instruction::I32Add, Instruction::I64Load(mem(0, 3)),
        Instruction::LocalSet(5),
        Instruction::LocalGet(5), Instruction::LocalGet(4),
    );
    ops!(body; replace);
    ops!(body;
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::LocalSet(4),
        Instruction::End,
        Instruction::LocalGet(3), Instruction::I32Const(1), Instruction::I32Add,
        Instruction::LocalSet(3),
        Instruction::Br(0), Instruction::End, Instruction::End,
        Instruction::LocalGet(4), Instruction::End,
    );
    body
}

/// Suffix comparison: `needle_len > hay_len` -> 0; else compare from the end.
/// Mirrors `emit_starts_with` with the cursor walking backwards.
fn emit_ends_with() -> Function {
    let mut body = Function::new(vec![(2, ValType::I32)]);
    // params: hay(0), hay_len(1), needle(2), needle_len(3)
    // locals: hay_off(4) = hay_len - needle_len, i(5) = 0
    ops!(body;
        Instruction::LocalGet(3), Instruction::LocalGet(1), Instruction::I32GtU,
        Instruction::If(BlockType::Empty), Instruction::I32Const(0), Instruction::Return, Instruction::End,
        Instruction::LocalGet(1), Instruction::LocalGet(3), Instruction::I32Sub, Instruction::LocalSet(4),
        Instruction::Loop(BlockType::Empty),
        Instruction::LocalGet(5), Instruction::LocalGet(3), Instruction::I32GeU,
        Instruction::If(BlockType::Empty), Instruction::I32Const(1), Instruction::Return, Instruction::End,
        Instruction::LocalGet(0), Instruction::LocalGet(4), Instruction::I32Add, Instruction::LocalGet(5), Instruction::I32Add, Instruction::I32Load8U(mem(0, 0)),
        Instruction::LocalGet(2), Instruction::LocalGet(5), Instruction::I32Add, Instruction::I32Load8U(mem(0, 0)),
        Instruction::I32Ne,
        Instruction::If(BlockType::Empty), Instruction::I32Const(0), Instruction::Return, Instruction::End,
        Instruction::LocalGet(5), Instruction::I32Const(1), Instruction::I32Add, Instruction::LocalSet(5),
        Instruction::Br(0), Instruction::End, Instruction::Unreachable, Instruction::End,
    );
    body
}
