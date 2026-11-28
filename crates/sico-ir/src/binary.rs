//! Compact, deterministic, fail-closed binary encoding for [`Module`] (`sico.ir.binary.v1`).
//!
//! Layout:
//! - 6-byte magic `b"SICOIR"` + 2-byte little-endian version (`1u16`)
//! - String interning table (ULEB128 count, then ULEB128 byte len + UTF-8 bytes)
//! - Type interning table in bottom-up topological order (every child `TypeId`
//!   is strictly less than the enclosing type's index, guaranteeing acyclic,
//!   non-recursive single-pass decoding)
//! - Module body using string/type table indices, ULEB128/SLEB128 integers, and
//!   single-byte tags for `Operation`, `Terminator`, and `Pattern`.
//!
//! Every parser boundary fails closed on bad magic/version, truncated input,
//! trailing bytes, unknown tags, invalid UTF-8, varint overflow, out-of-range
//! table indices, and `limit + 1` counts.

use std::collections::BTreeMap;
use std::fmt;

use crate::{
    Block, BlockId, ConstructField, EnumVariant, Function, FunctionId, Instruction, Local,
    MAX_BLOCKS_PER_FUNCTION, MAX_FUNCTIONS, MAX_INSTRUCTIONS_PER_FUNCTION, MAX_LOCALS_PER_FUNCTION,
    MatchArm, Module, Operation, Parameter, Pattern, RecordField, SourceRange, TaskScope,
    Terminator, Type, ValueId,
};

pub const BINARY_IR_MAGIC: &[u8; 6] = b"SICOIR";
pub const BINARY_IR_VERSION: u16 = 1;

pub const MAX_STRING_TABLE: usize = 262_144;
pub const MAX_STRING_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_TYPE_TABLE: usize = 65_536;
pub const MAX_PATTERN_DEPTH: usize = 64;
pub const MAX_LIST_ENTRIES: usize = 1_000_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BinaryIrError {
    BadMagic,
    UnsupportedVersion(u16),
    UnexpectedEof,
    TrailingBytes(usize),
    InvalidUtf8,
    VarintOverflow,
    UnknownTag(&'static str, u8),
    InvalidIndex(&'static str, u32),
    LimitExceeded(&'static str),
}

impl fmt::Display for BinaryIrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => f.write_str("invalid binary IR magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported binary IR version {v}"),
            Self::UnexpectedEof => f.write_str("unexpected end of binary IR input"),
            Self::TrailingBytes(n) => write!(f, "unexpected {n} trailing bytes in binary IR"),
            Self::InvalidUtf8 => f.write_str("invalid UTF-8 string in binary IR"),
            Self::VarintOverflow => f.write_str("varint overflow in binary IR"),
            Self::UnknownTag(kind, tag) => write!(f, "unknown {kind} tag {tag:#04x}"),
            Self::InvalidIndex(kind, idx) => write!(f, "out-of-range {kind} index {idx}"),
            Self::LimitExceeded(which) => write!(f, "binary IR limit exceeded: {which}"),
        }
    }
}

impl std::error::Error for BinaryIrError {}

// ---- Wire tags ----

mod type_tag {
    pub const UNIT: u8 = 0;
    pub const BOOL: u8 = 1;
    pub const INT: u8 = 2;
    pub const I64: u8 = 3;
    pub const U64: u8 = 4;
    pub const FLOAT64: u8 = 5;
    pub const STRING: u8 = 6;
    pub const BYTES: u8 = 7;
    pub const LIST: u8 = 8;
    pub const MAP: u8 = 9;
    pub const SET: u8 = 10;
    pub const NAMED: u8 = 11;
    pub const OPTION: u8 = 12;
    pub const RESULT: u8 = 13;
    pub const CAPABILITY: u8 = 14;
    pub const OWNED_RESOURCE: u8 = 15;
    pub const BORROWED_RESOURCE: u8 = 16;
    pub const TASK: u8 = 17;
    pub const FUTURE: u8 = 18;
    pub const STREAM: u8 = 19;
}

mod op_tag {
    pub const CONST_INT: u8 = 0;
    pub const CONST_I64: u8 = 1;
    pub const CONST_U64: u8 = 2;
    pub const CONST_BOOL: u8 = 3;
    pub const CONST_STRING: u8 = 4;
    pub const CONST_BYTES: u8 = 5;
    pub const COPY: u8 = 6;
    pub const ADD_INT: u8 = 7;
    pub const CHECKED_ADD: u8 = 8;
    pub const CHECKED_SUB: u8 = 9;
    pub const CHECKED_MUL: u8 = 10;
    pub const CHECKED_DIV: u8 = 11;
    pub const EQUAL_FIXED: u8 = 12;
    pub const LESS_FIXED: u8 = 13;
    pub const BIT_AND: u8 = 14;
    pub const BIT_OR: u8 = 15;
    pub const BIT_XOR: u8 = 16;
    pub const SHL: u8 = 17;
    pub const SHR: u8 = 18;
    pub const CALL: u8 = 19;
    pub const INTRINSIC: u8 = 20;
    pub const CONSTRUCT: u8 = 21;
    pub const PROJECT: u8 = 22;
    pub const VARIANT: u8 = 23;
    pub const EFFECT_CALL: u8 = 24;
    pub const RESOURCE_CALL: u8 = 25;
    pub const RESOURCE_MOVE: u8 = 26;
    pub const RESOURCE_BORROW: u8 = 27;
    pub const RESOURCE_DROP: u8 = 28;
    pub const REVISION_CHECK: u8 = 29;
    pub const TRY: u8 = 30;
    pub const AWAIT: u8 = 31;
    pub const STREAM_NEXT: u8 = 32;
    pub const READ_LOCAL: u8 = 33;
    pub const WRITE_LOCAL: u8 = 34;
    pub const TASK_SCOPE_OPEN: u8 = 35;
    pub const TASK_SCOPE_CLOSE: u8 = 36;
    pub const SPAWN: u8 = 37;
    pub const TASK_COLLECT: u8 = 38;
}

mod term_tag {
    pub const RETURN_NONE: u8 = 0;
    pub const RETURN_SOME: u8 = 1;
    pub const JUMP: u8 = 2;
    pub const BRANCH: u8 = 3;
    pub const MATCH: u8 = 4;
    pub const UNREACHABLE: u8 = 5;
}

mod pat_tag {
    pub const WILDCARD: u8 = 0;
    pub const BINDING: u8 = 1;
    pub const BOOL_FALSE: u8 = 2;
    pub const BOOL_TRUE: u8 = 3;
    pub const VARIANT: u8 = 4;
}

// ---- Encoder ----

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
enum InternedType {
    Unit,
    Bool,
    Int,
    I64,
    U64,
    Float64,
    String,
    Bytes,
    List(u32),
    Map { key: u32, value: u32 },
    Set(u32),
    Named(u32),
    Option(u32),
    Result { ok: u32, error: u32 },
    Capability(u32),
    OwnedResource(u32),
    BorrowedResource(u32),
    Task(u32),
    Future(u32),
    Stream(u32),
}

struct Encoder {
    strings: Vec<String>,
    string_map: BTreeMap<String, u32>,
    types: Vec<InternedType>,
    type_map: BTreeMap<InternedType, u32>,
    body: Vec<u8>,
}

impl Encoder {
    fn new() -> Self {
        Self {
            strings: Vec::new(),
            string_map: BTreeMap::new(),
            types: Vec::new(),
            type_map: BTreeMap::new(),
            body: Vec::new(),
        }
    }

    fn intern_str(&mut self, value: &str) -> Result<u32, BinaryIrError> {
        if value.len() > MAX_STRING_BYTES {
            return Err(BinaryIrError::LimitExceeded("string-bytes"));
        }
        if let Some(&id) = self.string_map.get(value) {
            return Ok(id);
        }
        if self.strings.len() >= MAX_STRING_TABLE {
            return Err(BinaryIrError::LimitExceeded("string-table"));
        }
        let id = u32::try_from(self.strings.len())
            .map_err(|_| BinaryIrError::LimitExceeded("string-table"))?;
        self.strings.push(value.to_owned());
        self.string_map.insert(value.to_owned(), id);
        Ok(id)
    }

    fn intern_type(&mut self, ty: &Type) -> Result<u32, BinaryIrError> {
        let repr = match ty {
            Type::Unit => InternedType::Unit,
            Type::Bool => InternedType::Bool,
            Type::Int => InternedType::Int,
            Type::I64 => InternedType::I64,
            Type::U64 => InternedType::U64,
            Type::Float64 => InternedType::Float64,
            Type::String => InternedType::String,
            Type::Bytes => InternedType::Bytes,
            Type::List(inner) => InternedType::List(self.intern_type(inner)?),
            Type::Map { key, value } => InternedType::Map {
                key: self.intern_type(key)?,
                value: self.intern_type(value)?,
            },
            Type::Set(inner) => InternedType::Set(self.intern_type(inner)?),
            Type::Named(name) => InternedType::Named(self.intern_str(name)?),
            Type::Option(inner) => InternedType::Option(self.intern_type(inner)?),
            Type::Result { ok, error } => InternedType::Result {
                ok: self.intern_type(ok)?,
                error: self.intern_type(error)?,
            },
            Type::Capability(name) => InternedType::Capability(self.intern_str(name)?),
            Type::OwnedResource(name) => InternedType::OwnedResource(self.intern_str(name)?),
            Type::BorrowedResource(name) => InternedType::BorrowedResource(self.intern_str(name)?),
            Type::Task(inner) => InternedType::Task(self.intern_type(inner)?),
            Type::Future(inner) => InternedType::Future(self.intern_type(inner)?),
            Type::Stream(inner) => InternedType::Stream(self.intern_type(inner)?),
        };
        if let Some(&id) = self.type_map.get(&repr) {
            return Ok(id);
        }
        if self.types.len() >= MAX_TYPE_TABLE {
            return Err(BinaryIrError::LimitExceeded("type-table"));
        }
        let id = u32::try_from(self.types.len())
            .map_err(|_| BinaryIrError::LimitExceeded("type-table"))?;
        self.types.push(repr.clone());
        self.type_map.insert(repr, id);
        Ok(id)
    }

    fn write_u8(&mut self, value: u8) {
        self.body.push(value);
    }

    fn write_u32(&mut self, value: u32) {
        write_uleb_u64(&mut self.body, u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        write_uleb_u64(&mut self.body, value);
    }

    fn write_i64(&mut self, value: i64) {
        write_sleb_i64(&mut self.body, value);
    }

    fn write_usize(
        &mut self,
        value: usize,
        limit: usize,
        which: &'static str,
    ) -> Result<(), BinaryIrError> {
        if value > limit {
            return Err(BinaryIrError::LimitExceeded(which));
        }
        let n = u32::try_from(value).map_err(|_| BinaryIrError::LimitExceeded(which))?;
        self.write_u32(n);
        Ok(())
    }

    fn write_str(&mut self, value: &str) -> Result<(), BinaryIrError> {
        let id = self.intern_str(value)?;
        self.write_u32(id);
        Ok(())
    }

    fn write_type(&mut self, ty: &Type) -> Result<(), BinaryIrError> {
        let id = self.intern_type(ty)?;
        self.write_u32(id);
        Ok(())
    }

    fn write_range(&mut self, range: SourceRange) {
        self.write_u32(range.start);
        self.write_u32(range.end);
    }

    fn write_value_ids(&mut self, ids: &[ValueId]) -> Result<(), BinaryIrError> {
        self.write_usize(ids.len(), MAX_LIST_ENTRIES, "value-list")?;
        for id in ids {
            self.write_u32(id.0);
        }
        Ok(())
    }

    fn encode_module(&mut self, module: &Module) -> Result<(), BinaryIrError> {
        self.write_str(&module.schema)?;
        self.write_str(&module.source_name)?;
        self.write_u32(module.source_len);

        self.write_usize(module.functions.len(), MAX_FUNCTIONS, "functions")?;
        for function in &module.functions {
            self.encode_function(function)?;
        }

        match &module.task_scopes {
            None => self.write_u8(0),
            Some(map) => {
                self.write_u8(1);
                self.write_usize(map.len(), MAX_FUNCTIONS, "task-scopes")?;
                for (func_id, scopes) in map {
                    self.write_u32(func_id.0);
                    self.write_usize(scopes.len(), MAX_LIST_ENTRIES, "function-task-scopes")?;
                    for scope in scopes {
                        self.write_u32(scope.scope);
                        match scope.parent {
                            None => self.write_u8(0),
                            Some(parent) => {
                                self.write_u8(1);
                                self.write_u32(parent);
                            }
                        }
                    }
                }
            }
        }

        self.write_usize(
            module.import_signatures.len(),
            MAX_LIST_ENTRIES,
            "import-signatures",
        )?;
        for (name, (params, ret)) in &module.import_signatures {
            self.write_str(name)?;
            self.write_usize(params.len(), MAX_LIST_ENTRIES, "import-params")?;
            for param in params {
                self.write_type(param)?;
            }
            self.write_type(ret)?;
        }

        self.write_usize(module.records.len(), MAX_LIST_ENTRIES, "records")?;
        for (name, fields) in &module.records {
            self.write_str(name)?;
            self.write_usize(fields.len(), MAX_LIST_ENTRIES, "record-fields")?;
            for field in fields {
                self.write_str(&field.name)?;
                self.write_type(&field.ty)?;
            }
        }

        self.write_usize(module.enums.len(), MAX_LIST_ENTRIES, "enums")?;
        for (name, variants) in &module.enums {
            self.write_str(name)?;
            self.write_usize(variants.len(), MAX_LIST_ENTRIES, "enum-variants")?;
            for variant in variants {
                self.write_str(&variant.name)?;
                self.write_usize(variant.payload.len(), MAX_LIST_ENTRIES, "variant-payload")?;
                for ty in &variant.payload {
                    self.write_type(ty)?;
                }
            }
        }
        Ok(())
    }

    fn encode_function(&mut self, function: &Function) -> Result<(), BinaryIrError> {
        self.write_u32(function.id.0);
        self.write_str(&function.name)?;
        self.write_usize(function.parameters.len(), MAX_LIST_ENTRIES, "parameters")?;
        for param in &function.parameters {
            self.write_u32(param.id.0);
            self.write_str(&param.name)?;
            self.write_type(&param.ty)?;
            self.write_range(param.range);
        }
        self.write_type(&function.return_type)?;
        self.write_usize(function.effects.len(), MAX_LIST_ENTRIES, "effects")?;
        for effect in &function.effects {
            self.write_str(effect)?;
        }
        self.write_usize(function.locals.len(), MAX_LOCALS_PER_FUNCTION, "locals")?;
        for local in &function.locals {
            self.write_str(&local.name)?;
            self.write_type(&local.ty)?;
            self.write_range(local.range);
        }
        self.write_u32(function.entry.0);
        self.write_usize(function.blocks.len(), MAX_BLOCKS_PER_FUNCTION, "blocks")?;
        for block in &function.blocks {
            self.encode_block(block)?;
        }
        self.write_range(function.range);
        Ok(())
    }

    fn encode_block(&mut self, block: &Block) -> Result<(), BinaryIrError> {
        self.write_u32(block.id.0);
        self.write_usize(
            block.instructions.len(),
            MAX_INSTRUCTIONS_PER_FUNCTION,
            "instructions",
        )?;
        for inst in &block.instructions {
            self.write_u32(inst.result.0);
            self.write_type(&inst.ty)?;
            self.encode_operation(&inst.operation)?;
            self.write_range(inst.range);
        }
        self.encode_terminator(&block.terminator)?;
        self.write_range(block.range);
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn encode_operation(&mut self, op: &Operation) -> Result<(), BinaryIrError> {
        match op {
            Operation::ConstInt(value) => {
                self.write_u8(op_tag::CONST_INT);
                self.write_str(value)?;
            }
            Operation::ConstI64(value) => {
                self.write_u8(op_tag::CONST_I64);
                self.write_i64(*value);
            }
            Operation::ConstU64(value) => {
                self.write_u8(op_tag::CONST_U64);
                self.write_u64(*value);
            }
            Operation::ConstBool(value) => {
                self.write_u8(op_tag::CONST_BOOL);
                self.write_u8(u8::from(*value));
            }
            Operation::ConstString(value) => {
                self.write_u8(op_tag::CONST_STRING);
                self.write_str(value)?;
            }
            Operation::ConstBytes(bytes) => {
                self.write_u8(op_tag::CONST_BYTES);
                self.write_usize(bytes.len(), MAX_STRING_BYTES, "const-bytes")?;
                self.body.extend_from_slice(bytes);
            }
            Operation::Copy(v) => {
                self.write_u8(op_tag::COPY);
                self.write_u32(v.0);
            }
            Operation::AddInt { left, right } => {
                self.write_u8(op_tag::ADD_INT);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::CheckedAdd { left, right } => {
                self.write_u8(op_tag::CHECKED_ADD);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::CheckedSub { left, right } => {
                self.write_u8(op_tag::CHECKED_SUB);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::CheckedMul { left, right } => {
                self.write_u8(op_tag::CHECKED_MUL);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::CheckedDiv { left, right } => {
                self.write_u8(op_tag::CHECKED_DIV);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::EqualFixed { left, right } => {
                self.write_u8(op_tag::EQUAL_FIXED);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::LessFixed { left, right } => {
                self.write_u8(op_tag::LESS_FIXED);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::BitAnd { left, right } => {
                self.write_u8(op_tag::BIT_AND);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::BitOr { left, right } => {
                self.write_u8(op_tag::BIT_OR);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::BitXor { left, right } => {
                self.write_u8(op_tag::BIT_XOR);
                self.write_u32(left.0);
                self.write_u32(right.0);
            }
            Operation::Shl { value, amount } => {
                self.write_u8(op_tag::SHL);
                self.write_u32(value.0);
                self.write_u32(amount.0);
            }
            Operation::Shr { value, amount } => {
                self.write_u8(op_tag::SHR);
                self.write_u32(value.0);
                self.write_u32(amount.0);
            }
            Operation::Call {
                function,
                arguments,
            } => {
                self.write_u8(op_tag::CALL);
                self.write_u32(function.0);
                self.write_value_ids(arguments)?;
            }
            Operation::Intrinsic { name, arguments } => {
                self.write_u8(op_tag::INTRINSIC);
                self.write_str(name)?;
                self.write_value_ids(arguments)?;
            }
            Operation::Construct { name, fields } => {
                self.write_u8(op_tag::CONSTRUCT);
                self.write_str(name)?;
                self.write_usize(fields.len(), MAX_LIST_ENTRIES, "construct-fields")?;
                for field in fields {
                    self.write_str(&field.name)?;
                    self.write_u32(field.value.0);
                }
            }
            Operation::Project { base, field } => {
                self.write_u8(op_tag::PROJECT);
                self.write_u32(base.0);
                self.write_str(field)?;
            }
            Operation::Variant { name, payload } => {
                self.write_u8(op_tag::VARIANT);
                self.write_str(name)?;
                self.write_value_ids(payload)?;
            }
            Operation::EffectCall { effect, arguments } => {
                self.write_u8(op_tag::EFFECT_CALL);
                self.write_str(effect)?;
                self.write_value_ids(arguments)?;
            }
            Operation::ResourceCall {
                resource,
                method,
                arguments,
            } => {
                self.write_u8(op_tag::RESOURCE_CALL);
                self.write_u32(resource.0);
                self.write_str(method)?;
                self.write_value_ids(arguments)?;
            }
            Operation::ResourceMove(v) => {
                self.write_u8(op_tag::RESOURCE_MOVE);
                self.write_u32(v.0);
            }
            Operation::ResourceBorrow(v) => {
                self.write_u8(op_tag::RESOURCE_BORROW);
                self.write_u32(v.0);
            }
            Operation::ResourceDrop(v) => {
                self.write_u8(op_tag::RESOURCE_DROP);
                self.write_u32(v.0);
            }
            Operation::RevisionCheck { value, expected } => {
                self.write_u8(op_tag::REVISION_CHECK);
                self.write_u32(value.0);
                self.write_u32(expected.0);
            }
            Operation::Try(v) => {
                self.write_u8(op_tag::TRY);
                self.write_u32(v.0);
            }
            Operation::Await(v) => {
                self.write_u8(op_tag::AWAIT);
                self.write_u32(v.0);
            }
            Operation::StreamNext(v) => {
                self.write_u8(op_tag::STREAM_NEXT);
                self.write_u32(v.0);
            }
            Operation::ReadLocal { local } => {
                self.write_u8(op_tag::READ_LOCAL);
                self.write_u32(*local);
            }
            Operation::WriteLocal { local, value } => {
                self.write_u8(op_tag::WRITE_LOCAL);
                self.write_u32(*local);
                self.write_u32(value.0);
            }
            Operation::TaskScopeOpen { scope } => {
                self.write_u8(op_tag::TASK_SCOPE_OPEN);
                self.write_u32(*scope);
            }
            Operation::TaskScopeClose { scope } => {
                self.write_u8(op_tag::TASK_SCOPE_CLOSE);
                self.write_u32(*scope);
            }
            Operation::Spawn {
                scope,
                callee,
                arguments,
            } => {
                self.write_u8(op_tag::SPAWN);
                self.write_u32(*scope);
                self.write_u32(callee.0);
                self.write_value_ids(arguments)?;
            }
            Operation::TaskCollect { scope, tasks } => {
                self.write_u8(op_tag::TASK_COLLECT);
                self.write_u32(*scope);
                self.write_u32(tasks.0);
            }
        }
        Ok(())
    }

    fn encode_terminator(&mut self, term: &Terminator) -> Result<(), BinaryIrError> {
        match term {
            Terminator::Return(None) => self.write_u8(term_tag::RETURN_NONE),
            Terminator::Return(Some(v)) => {
                self.write_u8(term_tag::RETURN_SOME);
                self.write_u32(v.0);
            }
            Terminator::Jump(block) => {
                self.write_u8(term_tag::JUMP);
                self.write_u32(block.0);
            }
            Terminator::Branch {
                condition,
                then_block,
                else_block,
            } => {
                self.write_u8(term_tag::BRANCH);
                self.write_u32(condition.0);
                self.write_u32(then_block.0);
                self.write_u32(else_block.0);
            }
            Terminator::Match { values, arms } => {
                self.write_u8(term_tag::MATCH);
                self.write_value_ids(values)?;
                self.write_usize(arms.len(), MAX_LIST_ENTRIES, "match-arms")?;
                for arm in arms {
                    self.write_usize(arm.patterns.len(), MAX_LIST_ENTRIES, "arm-patterns")?;
                    for pat in &arm.patterns {
                        self.encode_pattern(pat, 0)?;
                    }
                    self.write_u32(arm.target.0);
                    self.write_range(arm.range);
                }
            }
            Terminator::Unreachable => self.write_u8(term_tag::UNREACHABLE),
        }
        Ok(())
    }

    fn encode_pattern(&mut self, pattern: &Pattern, depth: usize) -> Result<(), BinaryIrError> {
        if depth > MAX_PATTERN_DEPTH {
            return Err(BinaryIrError::LimitExceeded("pattern-depth"));
        }
        match pattern {
            Pattern::Wildcard => self.write_u8(pat_tag::WILDCARD),
            Pattern::Binding(name) => {
                self.write_u8(pat_tag::BINDING);
                self.write_str(name)?;
            }
            Pattern::Bool(false) => self.write_u8(pat_tag::BOOL_FALSE),
            Pattern::Bool(true) => self.write_u8(pat_tag::BOOL_TRUE),
            Pattern::Variant { name, payload } => {
                self.write_u8(pat_tag::VARIANT);
                self.write_str(name)?;
                self.write_usize(payload.len(), MAX_LIST_ENTRIES, "pattern-payload")?;
                for child in payload {
                    self.encode_pattern(child, depth + 1)?;
                }
            }
        }
        Ok(())
    }

    fn finish(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.body.len());
        out.extend_from_slice(BINARY_IR_MAGIC);
        out.extend_from_slice(&BINARY_IR_VERSION.to_le_bytes());

        write_uleb_u64(&mut out, self.strings.len() as u64);
        for s in &self.strings {
            write_uleb_u64(&mut out, s.len() as u64);
            out.extend_from_slice(s.as_bytes());
        }

        write_uleb_u64(&mut out, self.types.len() as u64);
        for ty in &self.types {
            match *ty {
                InternedType::Unit => out.push(type_tag::UNIT),
                InternedType::Bool => out.push(type_tag::BOOL),
                InternedType::Int => out.push(type_tag::INT),
                InternedType::I64 => out.push(type_tag::I64),
                InternedType::U64 => out.push(type_tag::U64),
                InternedType::Float64 => out.push(type_tag::FLOAT64),
                InternedType::String => out.push(type_tag::STRING),
                InternedType::Bytes => out.push(type_tag::BYTES),
                InternedType::List(inner) => {
                    out.push(type_tag::LIST);
                    write_uleb_u64(&mut out, u64::from(inner));
                }
                InternedType::Map { key, value } => {
                    out.push(type_tag::MAP);
                    write_uleb_u64(&mut out, u64::from(key));
                    write_uleb_u64(&mut out, u64::from(value));
                }
                InternedType::Set(inner) => {
                    out.push(type_tag::SET);
                    write_uleb_u64(&mut out, u64::from(inner));
                }
                InternedType::Named(name) => {
                    out.push(type_tag::NAMED);
                    write_uleb_u64(&mut out, u64::from(name));
                }
                InternedType::Option(inner) => {
                    out.push(type_tag::OPTION);
                    write_uleb_u64(&mut out, u64::from(inner));
                }
                InternedType::Result { ok, error } => {
                    out.push(type_tag::RESULT);
                    write_uleb_u64(&mut out, u64::from(ok));
                    write_uleb_u64(&mut out, u64::from(error));
                }
                InternedType::Capability(name) => {
                    out.push(type_tag::CAPABILITY);
                    write_uleb_u64(&mut out, u64::from(name));
                }
                InternedType::OwnedResource(name) => {
                    out.push(type_tag::OWNED_RESOURCE);
                    write_uleb_u64(&mut out, u64::from(name));
                }
                InternedType::BorrowedResource(name) => {
                    out.push(type_tag::BORROWED_RESOURCE);
                    write_uleb_u64(&mut out, u64::from(name));
                }
                InternedType::Task(inner) => {
                    out.push(type_tag::TASK);
                    write_uleb_u64(&mut out, u64::from(inner));
                }
                InternedType::Future(inner) => {
                    out.push(type_tag::FUTURE);
                    write_uleb_u64(&mut out, u64::from(inner));
                }
                InternedType::Stream(inner) => {
                    out.push(type_tag::STREAM);
                    write_uleb_u64(&mut out, u64::from(inner));
                }
            }
        }

        out.extend_from_slice(&self.body);
        out
    }
}

// ---- Decoder ----

struct Decoder<'a> {
    input: &'a [u8],
    cursor: usize,
    strings: Vec<String>,
    types: Vec<Type>,
}

impl<'a> Decoder<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            cursor: 0,
            strings: Vec::new(),
            types: Vec::new(),
        }
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], BinaryIrError> {
        let end = self
            .cursor
            .checked_add(len)
            .ok_or(BinaryIrError::UnexpectedEof)?;
        if end > self.input.len() {
            return Err(BinaryIrError::UnexpectedEof);
        }
        let slice = &self.input[self.cursor..end];
        self.cursor = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, BinaryIrError> {
        let bytes = self.read_bytes(1)?;
        Ok(bytes[0])
    }

    fn read_u64(&mut self) -> Result<u64, BinaryIrError> {
        let mut result = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = self.read_u8()?;
            if shift == 63 && byte > 1 {
                return Err(BinaryIrError::VarintOverflow);
            }
            result |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(result);
            }
            shift += 7;
            if shift >= 64 {
                return Err(BinaryIrError::VarintOverflow);
            }
        }
    }

    fn read_i64(&mut self) -> Result<i64, BinaryIrError> {
        let mut result = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = self.read_u8()?;
            if shift == 63 && byte != 0x00 && byte != 0x7f {
                return Err(BinaryIrError::VarintOverflow);
            }
            result |= u64::from(byte & 0x7f) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                if shift < 64 && (byte & 0x40) != 0 {
                    result |= !0u64 << shift;
                }
                return Ok(result.cast_signed());
            }
            if shift >= 64 {
                return Err(BinaryIrError::VarintOverflow);
            }
        }
    }

    fn read_u32(&mut self) -> Result<u32, BinaryIrError> {
        let v = self.read_u64()?;
        u32::try_from(v).map_err(|_| BinaryIrError::VarintOverflow)
    }

    fn read_len(&mut self, limit: usize, which: &'static str) -> Result<usize, BinaryIrError> {
        let n =
            usize::try_from(self.read_u64()?).map_err(|_| BinaryIrError::LimitExceeded(which))?;
        if n > limit {
            return Err(BinaryIrError::LimitExceeded(which));
        }
        Ok(n)
    }

    fn read_bool(&mut self) -> Result<bool, BinaryIrError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(BinaryIrError::UnknownTag("bool", other)),
        }
    }

    fn lookup_str(&self, id: u32) -> Result<String, BinaryIrError> {
        self.strings
            .get(id as usize)
            .cloned()
            .ok_or(BinaryIrError::InvalidIndex("string", id))
    }

    fn read_str(&mut self) -> Result<String, BinaryIrError> {
        let id = self.read_u32()?;
        self.lookup_str(id)
    }

    fn lookup_type(&self, id: u32) -> Result<Type, BinaryIrError> {
        self.types
            .get(id as usize)
            .cloned()
            .ok_or(BinaryIrError::InvalidIndex("type", id))
    }

    fn read_type(&mut self) -> Result<Type, BinaryIrError> {
        let id = self.read_u32()?;
        self.lookup_type(id)
    }

    fn read_range(&mut self) -> Result<SourceRange, BinaryIrError> {
        let start = self.read_u32()?;
        let end = self.read_u32()?;
        Ok(SourceRange { start, end })
    }

    fn read_value_ids(&mut self) -> Result<Vec<ValueId>, BinaryIrError> {
        let count = self.read_len(MAX_LIST_ENTRIES, "value-list")?;
        let mut out = Vec::with_capacity(count.min(256));
        for _ in 0..count {
            out.push(ValueId(self.read_u32()?));
        }
        Ok(out)
    }

    fn decode_header_and_tables(&mut self) -> Result<(), BinaryIrError> {
        let magic = self.read_bytes(6)?;
        if magic != BINARY_IR_MAGIC {
            return Err(BinaryIrError::BadMagic);
        }
        let ver_bytes = self.read_bytes(2)?;
        let version = u16::from_le_bytes([ver_bytes[0], ver_bytes[1]]);
        if version != BINARY_IR_VERSION {
            return Err(BinaryIrError::UnsupportedVersion(version));
        }

        let str_count = self.read_len(MAX_STRING_TABLE, "string-table")?;
        self.strings = Vec::with_capacity(str_count.min(1024));
        for _ in 0..str_count {
            let len = self.read_len(MAX_STRING_BYTES, "string-bytes")?;
            let bytes = self.read_bytes(len)?;
            let text = std::str::from_utf8(bytes)
                .map_err(|_| BinaryIrError::InvalidUtf8)?
                .to_owned();
            self.strings.push(text);
        }

        let type_count = self.read_len(MAX_TYPE_TABLE, "type-table")?;
        self.types = Vec::with_capacity(type_count.min(256));
        for _ in 0..type_count {
            let tag = self.read_u8()?;
            let ty = match tag {
                type_tag::UNIT => Type::Unit,
                type_tag::BOOL => Type::Bool,
                type_tag::INT => Type::Int,
                type_tag::I64 => Type::I64,
                type_tag::U64 => Type::U64,
                type_tag::FLOAT64 => Type::Float64,
                type_tag::STRING => Type::String,
                type_tag::BYTES => Type::Bytes,
                type_tag::LIST => Type::List(Box::new(self.read_type()?)),
                type_tag::MAP => {
                    let key = self.read_type()?;
                    let value = self.read_type()?;
                    Type::Map {
                        key: Box::new(key),
                        value: Box::new(value),
                    }
                }
                type_tag::SET => Type::Set(Box::new(self.read_type()?)),
                type_tag::NAMED => Type::Named(self.read_str()?),
                type_tag::OPTION => Type::Option(Box::new(self.read_type()?)),
                type_tag::RESULT => {
                    let ok = self.read_type()?;
                    let error = self.read_type()?;
                    Type::Result {
                        ok: Box::new(ok),
                        error: Box::new(error),
                    }
                }
                type_tag::CAPABILITY => Type::Capability(self.read_str()?),
                type_tag::OWNED_RESOURCE => Type::OwnedResource(self.read_str()?),
                type_tag::BORROWED_RESOURCE => Type::BorrowedResource(self.read_str()?),
                type_tag::TASK => Type::Task(Box::new(self.read_type()?)),
                type_tag::FUTURE => Type::Future(Box::new(self.read_type()?)),
                type_tag::STREAM => Type::Stream(Box::new(self.read_type()?)),
                other => return Err(BinaryIrError::UnknownTag("type", other)),
            };
            self.types.push(ty);
        }
        Ok(())
    }

    fn decode_module(&mut self) -> Result<Module, BinaryIrError> {
        self.decode_header_and_tables()?;
        let schema = self.read_str()?;
        let source_name = self.read_str()?;
        let source_len = self.read_u32()?;

        let fn_count = self.read_len(MAX_FUNCTIONS, "functions")?;
        let mut functions = Vec::with_capacity(fn_count.min(256));
        for _ in 0..fn_count {
            functions.push(self.decode_function()?);
        }

        let task_scopes = if self.read_bool()? {
            let map_count = self.read_len(MAX_FUNCTIONS, "task-scopes")?;
            let mut map = BTreeMap::new();
            for _ in 0..map_count {
                let func_id = FunctionId(self.read_u32()?);
                let scope_count = self.read_len(MAX_LIST_ENTRIES, "function-task-scopes")?;
                let mut scopes = Vec::with_capacity(scope_count.min(64));
                for _ in 0..scope_count {
                    let scope = self.read_u32()?;
                    let parent = if self.read_bool()? {
                        Some(self.read_u32()?)
                    } else {
                        None
                    };
                    scopes.push(TaskScope { scope, parent });
                }
                map.insert(func_id, scopes);
            }
            Some(map)
        } else {
            None
        };

        let import_count = self.read_len(MAX_LIST_ENTRIES, "import-signatures")?;
        let mut import_signatures = BTreeMap::new();
        for _ in 0..import_count {
            let name = self.read_str()?;
            let param_count = self.read_len(MAX_LIST_ENTRIES, "import-params")?;
            let mut params = Vec::with_capacity(param_count.min(16));
            for _ in 0..param_count {
                params.push(self.read_type()?);
            }
            let ret = self.read_type()?;
            import_signatures.insert(name, (params, ret));
        }

        let record_count = self.read_len(MAX_LIST_ENTRIES, "records")?;
        let mut records = BTreeMap::new();
        for _ in 0..record_count {
            let name = self.read_str()?;
            let field_count = self.read_len(MAX_LIST_ENTRIES, "record-fields")?;
            let mut fields = Vec::with_capacity(field_count.min(16));
            for _ in 0..field_count {
                fields.push(RecordField {
                    name: self.read_str()?,
                    ty: self.read_type()?,
                });
            }
            records.insert(name, fields);
        }

        let enum_count = self.read_len(MAX_LIST_ENTRIES, "enums")?;
        let mut enums = BTreeMap::new();
        for _ in 0..enum_count {
            let name = self.read_str()?;
            let var_count = self.read_len(MAX_LIST_ENTRIES, "enum-variants")?;
            let mut variants = Vec::with_capacity(var_count.min(16));
            for _ in 0..var_count {
                let vname = self.read_str()?;
                let pcount = self.read_len(MAX_LIST_ENTRIES, "variant-payload")?;
                let mut payload = Vec::with_capacity(pcount.min(8));
                for _ in 0..pcount {
                    payload.push(self.read_type()?);
                }
                variants.push(EnumVariant {
                    name: vname,
                    payload,
                });
            }
            enums.insert(name, variants);
        }

        if self.cursor != self.input.len() {
            return Err(BinaryIrError::TrailingBytes(self.input.len() - self.cursor));
        }

        Ok(Module {
            schema,
            source_name,
            source_len,
            functions,
            task_scopes,
            import_signatures,
            records,
            enums,
        })
    }

    fn decode_function(&mut self) -> Result<Function, BinaryIrError> {
        let id = FunctionId(self.read_u32()?);
        let name = self.read_str()?;
        let param_count = self.read_len(MAX_LIST_ENTRIES, "parameters")?;
        let mut parameters = Vec::with_capacity(param_count.min(16));
        for _ in 0..param_count {
            parameters.push(Parameter {
                id: ValueId(self.read_u32()?),
                name: self.read_str()?,
                ty: self.read_type()?,
                range: self.read_range()?,
            });
        }
        let return_type = self.read_type()?;
        let effect_count = self.read_len(MAX_LIST_ENTRIES, "effects")?;
        let mut effects = Vec::with_capacity(effect_count.min(8));
        for _ in 0..effect_count {
            effects.push(self.read_str()?);
        }
        let local_count = self.read_len(MAX_LOCALS_PER_FUNCTION, "locals")?;
        let mut locals = Vec::with_capacity(local_count.min(32));
        for _ in 0..local_count {
            locals.push(Local {
                name: self.read_str()?,
                ty: self.read_type()?,
                range: self.read_range()?,
            });
        }
        let entry = BlockId(self.read_u32()?);
        let block_count = self.read_len(MAX_BLOCKS_PER_FUNCTION, "blocks")?;
        let mut blocks = Vec::with_capacity(block_count.min(64));
        for _ in 0..block_count {
            blocks.push(self.decode_block()?);
        }
        let range = self.read_range()?;
        Ok(Function {
            id,
            name,
            parameters,
            return_type,
            effects,
            locals,
            entry,
            blocks,
            range,
        })
    }

    fn decode_block(&mut self) -> Result<Block, BinaryIrError> {
        let id = BlockId(self.read_u32()?);
        let inst_count = self.read_len(MAX_INSTRUCTIONS_PER_FUNCTION, "instructions")?;
        let mut instructions = Vec::with_capacity(inst_count.min(64));
        for _ in 0..inst_count {
            instructions.push(Instruction {
                result: ValueId(self.read_u32()?),
                ty: self.read_type()?,
                operation: self.decode_operation()?,
                range: self.read_range()?,
            });
        }
        let terminator = self.decode_terminator()?;
        let range = self.read_range()?;
        Ok(Block {
            id,
            instructions,
            terminator,
            range,
        })
    }

    #[allow(clippy::too_many_lines)]
    fn decode_operation(&mut self) -> Result<Operation, BinaryIrError> {
        let tag = self.read_u8()?;
        let op = match tag {
            op_tag::CONST_INT => Operation::ConstInt(self.read_str()?),
            op_tag::CONST_I64 => Operation::ConstI64(self.read_i64()?),
            op_tag::CONST_U64 => Operation::ConstU64(self.read_u64()?),
            op_tag::CONST_BOOL => Operation::ConstBool(self.read_bool()?),
            op_tag::CONST_STRING => Operation::ConstString(self.read_str()?),
            op_tag::CONST_BYTES => {
                let len = self.read_len(MAX_STRING_BYTES, "const-bytes")?;
                Operation::ConstBytes(self.read_bytes(len)?.to_vec())
            }
            op_tag::COPY => Operation::Copy(ValueId(self.read_u32()?)),
            op_tag::ADD_INT => Operation::AddInt {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::CHECKED_ADD => Operation::CheckedAdd {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::CHECKED_SUB => Operation::CheckedSub {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::CHECKED_MUL => Operation::CheckedMul {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::CHECKED_DIV => Operation::CheckedDiv {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::EQUAL_FIXED => Operation::EqualFixed {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::LESS_FIXED => Operation::LessFixed {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::BIT_AND => Operation::BitAnd {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::BIT_OR => Operation::BitOr {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::BIT_XOR => Operation::BitXor {
                left: ValueId(self.read_u32()?),
                right: ValueId(self.read_u32()?),
            },
            op_tag::SHL => Operation::Shl {
                value: ValueId(self.read_u32()?),
                amount: ValueId(self.read_u32()?),
            },
            op_tag::SHR => Operation::Shr {
                value: ValueId(self.read_u32()?),
                amount: ValueId(self.read_u32()?),
            },
            op_tag::CALL => Operation::Call {
                function: FunctionId(self.read_u32()?),
                arguments: self.read_value_ids()?,
            },
            op_tag::INTRINSIC => Operation::Intrinsic {
                name: self.read_str()?,
                arguments: self.read_value_ids()?,
            },
            op_tag::CONSTRUCT => {
                let name = self.read_str()?;
                let count = self.read_len(MAX_LIST_ENTRIES, "construct-fields")?;
                let mut fields = Vec::with_capacity(count.min(16));
                for _ in 0..count {
                    fields.push(ConstructField {
                        name: self.read_str()?,
                        value: ValueId(self.read_u32()?),
                    });
                }
                Operation::Construct { name, fields }
            }
            op_tag::PROJECT => Operation::Project {
                base: ValueId(self.read_u32()?),
                field: self.read_str()?,
            },
            op_tag::VARIANT => Operation::Variant {
                name: self.read_str()?,
                payload: self.read_value_ids()?,
            },
            op_tag::EFFECT_CALL => Operation::EffectCall {
                effect: self.read_str()?,
                arguments: self.read_value_ids()?,
            },
            op_tag::RESOURCE_CALL => Operation::ResourceCall {
                resource: ValueId(self.read_u32()?),
                method: self.read_str()?,
                arguments: self.read_value_ids()?,
            },
            op_tag::RESOURCE_MOVE => Operation::ResourceMove(ValueId(self.read_u32()?)),
            op_tag::RESOURCE_BORROW => Operation::ResourceBorrow(ValueId(self.read_u32()?)),
            op_tag::RESOURCE_DROP => Operation::ResourceDrop(ValueId(self.read_u32()?)),
            op_tag::REVISION_CHECK => Operation::RevisionCheck {
                value: ValueId(self.read_u32()?),
                expected: ValueId(self.read_u32()?),
            },
            op_tag::TRY => Operation::Try(ValueId(self.read_u32()?)),
            op_tag::AWAIT => Operation::Await(ValueId(self.read_u32()?)),
            op_tag::STREAM_NEXT => Operation::StreamNext(ValueId(self.read_u32()?)),
            op_tag::READ_LOCAL => Operation::ReadLocal {
                local: self.read_u32()?,
            },
            op_tag::WRITE_LOCAL => Operation::WriteLocal {
                local: self.read_u32()?,
                value: ValueId(self.read_u32()?),
            },
            op_tag::TASK_SCOPE_OPEN => Operation::TaskScopeOpen {
                scope: self.read_u32()?,
            },
            op_tag::TASK_SCOPE_CLOSE => Operation::TaskScopeClose {
                scope: self.read_u32()?,
            },
            op_tag::SPAWN => Operation::Spawn {
                scope: self.read_u32()?,
                callee: FunctionId(self.read_u32()?),
                arguments: self.read_value_ids()?,
            },
            op_tag::TASK_COLLECT => Operation::TaskCollect {
                scope: self.read_u32()?,
                tasks: ValueId(self.read_u32()?),
            },
            other => return Err(BinaryIrError::UnknownTag("operation", other)),
        };
        Ok(op)
    }

    fn decode_terminator(&mut self) -> Result<Terminator, BinaryIrError> {
        let tag = self.read_u8()?;
        let term = match tag {
            term_tag::RETURN_NONE => Terminator::Return(None),
            term_tag::RETURN_SOME => Terminator::Return(Some(ValueId(self.read_u32()?))),
            term_tag::JUMP => Terminator::Jump(BlockId(self.read_u32()?)),
            term_tag::BRANCH => Terminator::Branch {
                condition: ValueId(self.read_u32()?),
                then_block: BlockId(self.read_u32()?),
                else_block: BlockId(self.read_u32()?),
            },
            term_tag::MATCH => {
                let values = self.read_value_ids()?;
                let arm_count = self.read_len(MAX_LIST_ENTRIES, "match-arms")?;
                let mut arms = Vec::with_capacity(arm_count.min(16));
                for _ in 0..arm_count {
                    let pat_count = self.read_len(MAX_LIST_ENTRIES, "arm-patterns")?;
                    let mut patterns = Vec::with_capacity(pat_count.min(8));
                    for _ in 0..pat_count {
                        patterns.push(self.decode_pattern(0)?);
                    }
                    arms.push(MatchArm {
                        patterns,
                        target: BlockId(self.read_u32()?),
                        range: self.read_range()?,
                    });
                }
                Terminator::Match { values, arms }
            }
            term_tag::UNREACHABLE => Terminator::Unreachable,
            other => return Err(BinaryIrError::UnknownTag("terminator", other)),
        };
        Ok(term)
    }

    fn decode_pattern(&mut self, depth: usize) -> Result<Pattern, BinaryIrError> {
        if depth > MAX_PATTERN_DEPTH {
            return Err(BinaryIrError::LimitExceeded("pattern-depth"));
        }
        let tag = self.read_u8()?;
        match tag {
            pat_tag::WILDCARD => Ok(Pattern::Wildcard),
            pat_tag::BINDING => Ok(Pattern::Binding(self.read_str()?)),
            pat_tag::BOOL_FALSE => Ok(Pattern::Bool(false)),
            pat_tag::BOOL_TRUE => Ok(Pattern::Bool(true)),
            pat_tag::VARIANT => {
                let name = self.read_str()?;
                let count = self.read_len(MAX_LIST_ENTRIES, "pattern-payload")?;
                let mut payload = Vec::with_capacity(count.min(8));
                for _ in 0..count {
                    payload.push(self.decode_pattern(depth + 1)?);
                }
                Ok(Pattern::Variant { name, payload })
            }
            other => Err(BinaryIrError::UnknownTag("pattern", other)),
        }
    }
}

fn write_uleb_u64(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn write_sleb_i64(out: &mut Vec<u8>, mut value: i64) {
    loop {
        let mut byte = (value.cast_unsigned() & 0x7f) as u8;
        value >>= 7;
        let sign_bit = (byte & 0x40) != 0;
        let done = (value == 0 && !sign_bit) || (value == -1 && sign_bit);
        if !done {
            byte |= 0x80;
        }
        out.push(byte);
        if done {
            break;
        }
    }
}

/// Encodes a [`Module`] into deterministic compact binary IR v1 bytes.
///
/// # Errors
///
/// Returns [`BinaryIrError::LimitExceeded`] if any table or string exceeds
/// the declared bounded limits.
pub fn encode_binary(module: &Module) -> Result<Vec<u8>, BinaryIrError> {
    let mut encoder = Encoder::new();
    encoder.encode_module(module)?;
    Ok(encoder.finish())
}

/// Decodes deterministic compact binary IR v1 bytes back into a [`Module`].
///
/// # Errors
///
/// Fails closed on invalid magic/version, truncation, trailing bytes, invalid
/// UTF-8, varint overflow, unknown tags, out-of-range table indices, or
/// `limit + 1` counts.
pub fn decode_binary(bytes: &[u8]) -> Result<Module, BinaryIrError> {
    let mut decoder = Decoder::new(bytes);
    decoder.decode_module()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[allow(clippy::too_many_lines)] // one fixture covering every record, enum, scope and term shape
    fn sample_module() -> Module {
        let mut module = Module::new("sample.sico", 4096);
        module.records.insert(
            "Point".to_owned(),
            vec![
                RecordField {
                    name: "x".to_owned(),
                    ty: Type::I64,
                },
                RecordField {
                    name: "y".to_owned(),
                    ty: Type::U64,
                },
            ],
        );
        module.enums.insert(
            "Outcome".to_owned(),
            vec![
                EnumVariant {
                    name: "Ok".to_owned(),
                    payload: vec![Type::String],
                },
                EnumVariant {
                    name: "Err".to_owned(),
                    payload: vec![Type::I64],
                },
            ],
        );
        module.import_signatures.insert(
            "sico:user/demo@1.0.0.ping".to_owned(),
            (vec![Type::String], Type::Bool),
        );
        let mut scopes = BTreeMap::new();
        scopes.insert(
            FunctionId(0),
            vec![
                TaskScope {
                    scope: 0,
                    parent: None,
                },
                TaskScope {
                    scope: 1,
                    parent: Some(0),
                },
            ],
        );
        module.task_scopes = Some(scopes);

        let range = SourceRange { start: 10, end: 25 };
        let mut instructions = Vec::new();
        for i in 0u32..50 {
            instructions.push(Instruction {
                result: ValueId(i + 1),
                ty: Type::I64,
                operation: if i % 2 == 0 {
                    Operation::ConstI64(-i64::from(i) * 1000)
                } else {
                    Operation::CheckedAdd {
                        left: ValueId(i),
                        right: ValueId(0),
                    }
                },
                range,
            });
        }
        module.functions.push(Function {
            id: FunctionId(0),
            name: "main".to_owned(),
            parameters: vec![Parameter {
                id: ValueId(0),
                name: "n".to_owned(),
                ty: Type::Map {
                    key: Box::new(Type::String),
                    value: Box::new(Type::List(Box::new(Type::I64))),
                },
                range,
            }],
            return_type: Type::Result {
                ok: Box::new(Type::I64),
                error: Box::new(Type::Named("NumericError".to_owned())),
            },
            effects: vec!["io".to_owned()],
            locals: vec![Local {
                name: "acc".to_owned(),
                ty: Type::I64,
                range,
            }],
            entry: BlockId(0),
            blocks: vec![Block {
                id: BlockId(0),
                instructions,
                terminator: Terminator::Match {
                    values: vec![ValueId(50)],
                    arms: vec![
                        MatchArm {
                            patterns: vec![Pattern::Variant {
                                name: "ok".to_owned(),
                                payload: vec![Pattern::Binding("v".to_owned())],
                            }],
                            target: BlockId(0),
                            range,
                        },
                        MatchArm {
                            patterns: vec![Pattern::Wildcard],
                            target: BlockId(0),
                            range,
                        },
                    ],
                },
                range,
            }],
            range,
        });
        module
    }

    #[test]
    fn binary_ir_roundtrips_deterministically_and_compresses_vs_json() {
        let module = sample_module();
        let encoded_a = encode_binary(&module).unwrap();
        let encoded_b = encode_binary(&module).unwrap();
        assert_eq!(
            encoded_a, encoded_b,
            "binary encoding must be deterministic"
        );

        let decoded = decode_binary(&encoded_a).unwrap();
        assert_eq!(decoded, module, "binary roundtrip must be lossless");

        let json_len = serde_json::to_vec(&module).unwrap().len();
        assert!(
            encoded_a.len() * 4 < json_len,
            "binary IR ({} B) should be >4x smaller than JSON ({} B)",
            encoded_a.len(),
            json_len
        );
    }

    #[test]
    fn binary_ir_decoder_fails_closed_on_malformed_inputs() {
        let valid = encode_binary(&sample_module()).unwrap();

        assert_eq!(
            decode_binary(b"BADMAG\x01\x00"),
            Err(BinaryIrError::BadMagic)
        );
        assert_eq!(
            decode_binary(b"SICOIR\x02\x00"),
            Err(BinaryIrError::UnsupportedVersion(2))
        );
        assert_eq!(
            decode_binary(&valid[..valid.len() - 1]),
            Err(BinaryIrError::UnexpectedEof)
        );
        let mut trailing = valid.clone();
        trailing.push(0x00);
        assert_eq!(
            decode_binary(&trailing),
            Err(BinaryIrError::TrailingBytes(1))
        );

        // limit+1 string table count fails closed immediately.
        let mut over_limit = Vec::new();
        over_limit.extend_from_slice(BINARY_IR_MAGIC);
        over_limit.extend_from_slice(&BINARY_IR_VERSION.to_le_bytes());
        write_uleb_u64(&mut over_limit, (MAX_STRING_TABLE + 1) as u64);
        assert_eq!(
            decode_binary(&over_limit),
            Err(BinaryIrError::LimitExceeded("string-table"))
        );
    }

    // ---- Exhaustive variant coverage ----

    /// One of every `Operation` variant; the roundtrip test asserts the length.
    #[allow(clippy::too_many_lines)]
    fn exhaustive_ops() -> Vec<Operation> {
        vec![
            Operation::ConstInt("7".to_owned()),
            Operation::ConstI64(i64::MIN),
            Operation::ConstU64(u64::MAX),
            Operation::ConstBool(true),
            Operation::ConstString("sico".to_owned()),
            Operation::ConstBytes(vec![0x00, 0x7f, 0xff]),
            Operation::Copy(ValueId(4)),
            Operation::AddInt {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::CheckedAdd {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::CheckedSub {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::CheckedMul {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::CheckedDiv {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::EqualFixed {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::LessFixed {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::BitAnd {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::BitOr {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::BitXor {
                left: ValueId(1),
                right: ValueId(2),
            },
            Operation::Shl {
                value: ValueId(1),
                amount: ValueId(2),
            },
            Operation::Shr {
                value: ValueId(1),
                amount: ValueId(2),
            },
            Operation::Call {
                function: FunctionId(3),
                arguments: vec![ValueId(9), ValueId(10)],
            },
            Operation::Intrinsic {
                name: "sico.int.checked_add".to_owned(),
                arguments: vec![ValueId(9)],
            },
            Operation::Construct {
                name: "Point".to_owned(),
                fields: vec![
                    ConstructField {
                        name: "x".to_owned(),
                        value: ValueId(11),
                    },
                    ConstructField {
                        name: "y".to_owned(),
                        value: ValueId(12),
                    },
                ],
            },
            Operation::Project {
                base: ValueId(13),
                field: "y".to_owned(),
            },
            Operation::Variant {
                name: "Outcome::Err".to_owned(),
                payload: vec![ValueId(14)],
            },
            Operation::EffectCall {
                effect: "io".to_owned(),
                arguments: vec![ValueId(15)],
            },
            Operation::ResourceCall {
                resource: ValueId(16),
                method: "read".to_owned(),
                arguments: vec![ValueId(17)],
            },
            Operation::ResourceMove(ValueId(18)),
            Operation::ResourceBorrow(ValueId(19)),
            Operation::ResourceDrop(ValueId(20)),
            Operation::RevisionCheck {
                value: ValueId(21),
                expected: ValueId(22),
            },
            Operation::Try(ValueId(23)),
            Operation::Await(ValueId(24)),
            Operation::StreamNext(ValueId(25)),
            Operation::ReadLocal { local: 0 },
            Operation::WriteLocal {
                local: 1,
                value: ValueId(26),
            },
            Operation::TaskScopeOpen { scope: 0 },
            Operation::TaskScopeClose { scope: 0 },
            Operation::Spawn {
                scope: 0,
                callee: FunctionId(4),
                arguments: vec![ValueId(27)],
            },
            Operation::TaskCollect {
                scope: 0,
                tasks: ValueId(28),
            },
        ]
    }

    /// One match arm per arm index, cycling through every [`Pattern`] shape so
    /// a single terminator roundtrips all five variants (including nested
    /// `Variant` payloads on both encode and decode).
    fn all_pattern_arms() -> Vec<MatchArm> {
        vec![
            MatchArm {
                patterns: vec![Pattern::Wildcard],
                target: BlockId(1),
                range: SourceRange { start: 40, end: 41 },
            },
            MatchArm {
                patterns: vec![Pattern::Binding("value".to_owned())],
                target: BlockId(1),
                range: SourceRange { start: 41, end: 42 },
            },
            MatchArm {
                patterns: vec![
                    Pattern::Bool(false),
                    Pattern::Bool(true),
                    Pattern::Variant {
                        name: "Shape::Pair".to_owned(),
                        payload: vec![
                            Pattern::Variant {
                                name: "Shape::Either".to_owned(),
                                payload: vec![
                                    Pattern::Binding("inner".to_owned()),
                                    Pattern::Wildcard,
                                ],
                            },
                            Pattern::Bool(true),
                        ],
                    },
                ],
                target: BlockId(1),
                range: SourceRange { start: 42, end: 43 },
            },
        ]
    }

    /// A module that instantiates every `Type` variant and every operation,
    /// terminator and pattern variant at least once.
    #[allow(clippy::too_many_lines)]
    fn exhaustive_module() -> Module {
        let mut module = Module::new("exhaustive.sico", 4096);
        module.import_signatures.insert(
            "sico:user/demo@1.0.0.add".to_owned(),
            (
                vec![Type::I64, Type::Stream(Box::new(Type::U64))],
                Type::BorrowedResource("demo.Token".to_owned()),
            ),
        );
        module.records.insert(
            "TypeTable".to_owned(),
            vec![
                RecordField {
                    name: "t_unit".to_owned(),
                    ty: Type::Unit,
                },
                RecordField {
                    name: "t_bool".to_owned(),
                    ty: Type::Bool,
                },
                RecordField {
                    name: "t_int".to_owned(),
                    ty: Type::Int,
                },
                RecordField {
                    name: "t_i64".to_owned(),
                    ty: Type::I64,
                },
                RecordField {
                    name: "t_u64".to_owned(),
                    ty: Type::U64,
                },
                RecordField {
                    name: "t_float64".to_owned(),
                    ty: Type::Float64,
                },
                RecordField {
                    name: "t_string".to_owned(),
                    ty: Type::String,
                },
                RecordField {
                    name: "t_bytes".to_owned(),
                    ty: Type::Bytes,
                },
                RecordField {
                    name: "t_list".to_owned(),
                    ty: Type::List(Box::new(Type::Bool)),
                },
                RecordField {
                    name: "t_set".to_owned(),
                    ty: Type::Set(Box::new(Type::String)),
                },
                RecordField {
                    name: "t_option".to_owned(),
                    ty: Type::Option(Box::new(Type::Bytes)),
                },
                RecordField {
                    name: "t_capability".to_owned(),
                    ty: Type::Capability("net.connect".to_owned()),
                },
                RecordField {
                    name: "t_owned".to_owned(),
                    ty: Type::OwnedResource("fs.Handle".to_owned()),
                },
                RecordField {
                    name: "t_borrowed".to_owned(),
                    ty: Type::BorrowedResource("fs.Reader".to_owned()),
                },
                RecordField {
                    name: "t_task".to_owned(),
                    ty: Type::Task(Box::new(Type::Float64)),
                },
                RecordField {
                    name: "t_future".to_owned(),
                    ty: Type::Future(Box::new(Type::I64)),
                },
                RecordField {
                    name: "t_stream".to_owned(),
                    ty: Type::Stream(Box::new(Type::U64)),
                },
                RecordField {
                    name: "t_map".to_owned(),
                    ty: Type::Map {
                        key: Box::new(Type::String),
                        value: Box::new(Type::List(Box::new(Type::I64))),
                    },
                },
                RecordField {
                    name: "t_result".to_owned(),
                    ty: Type::Result {
                        ok: Box::new(Type::I64),
                        error: Box::new(Type::Named("NumericError".to_owned())),
                    },
                },
            ],
        );
        module.enums.insert(
            "Shape".to_owned(),
            vec![
                EnumVariant {
                    name: "Nothing".to_owned(),
                    payload: vec![],
                },
                EnumVariant {
                    name: "Pair".to_owned(),
                    payload: vec![Type::Named("Shape".to_owned()), Type::Int],
                },
            ],
        );

        let ops = exhaustive_ops();
        let mut blocks = Vec::new();
        for (i, op) in (0u32..).zip(ops) {
            blocks.push(Block {
                id: BlockId(i),
                instructions: vec![Instruction {
                    result: ValueId(100 + i),
                    ty: Type::I64,
                    operation: op,
                    range: SourceRange { start: 1, end: 2 },
                }],
                terminator: if i == 0 {
                    Terminator::Match {
                        values: vec![ValueId(1)],
                        arms: all_pattern_arms(),
                    }
                } else if i == 1 {
                    Terminator::Return(None)
                } else if i == 2 {
                    Terminator::Return(Some(ValueId(7)))
                } else if i == 3 {
                    Terminator::Jump(BlockId(4))
                } else if i == 4 {
                    Terminator::Branch {
                        condition: ValueId(8),
                        then_block: BlockId(5),
                        else_block: BlockId(6),
                    }
                } else {
                    Terminator::Unreachable
                },
                range: SourceRange { start: 1, end: 2 },
            });
        }
        module.functions.push(Function {
            id: FunctionId(0),
            name: "exhaustive".to_owned(),
            parameters: vec![],
            return_type: Type::Result {
                ok: Box::new(Type::I64),
                error: Box::new(Type::Named("NumericError".to_owned())),
            },
            effects: vec!["io".to_owned()],
            locals: vec![Local {
                name: "acc".to_owned(),
                ty: Type::Set(Box::new(Type::String)),
                range: SourceRange { start: 1, end: 2 },
            }],
            entry: BlockId(0),
            blocks,
            range: SourceRange { start: 1, end: 2 },
        });
        module
    }

    /// Collects the names of every [`Type`] variant appearing in `ty`, so a
    /// fixture can prove it exercises the whole enum rather than part of it.
    fn every_type_variant(ty: &Type, kinds: &mut BTreeSet<&'static str>) -> bool {
        match ty {
            Type::Unit => kinds.insert("Unit"),
            Type::Bool => kinds.insert("Bool"),
            Type::Int => kinds.insert("Int"),
            Type::I64 => kinds.insert("I64"),
            Type::U64 => kinds.insert("U64"),
            Type::Float64 => kinds.insert("Float64"),
            Type::String => kinds.insert("String"),
            Type::Bytes => kinds.insert("Bytes"),
            Type::List(inner) => {
                kinds.insert("List");
                every_type_variant(inner, kinds)
            }
            Type::Map { key, value } => {
                kinds.insert("Map");
                every_type_variant(key, kinds);
                every_type_variant(value, kinds)
            }
            Type::Set(inner) => {
                kinds.insert("Set");
                every_type_variant(inner, kinds)
            }
            Type::Named(_) => kinds.insert("Named"),
            Type::Option(inner) => {
                kinds.insert("Option");
                every_type_variant(inner, kinds)
            }
            Type::Result { ok, error } => {
                kinds.insert("Result");
                every_type_variant(ok, kinds);
                every_type_variant(error, kinds)
            }
            Type::Capability(_) => kinds.insert("Capability"),
            Type::OwnedResource(_) => kinds.insert("OwnedResource"),
            Type::BorrowedResource(_) => kinds.insert("BorrowedResource"),
            Type::Task(inner) => {
                kinds.insert("Task");
                every_type_variant(inner, kinds)
            }
            Type::Future(inner) => {
                kinds.insert("Future");
                every_type_variant(inner, kinds)
            }
            Type::Stream(inner) => {
                kinds.insert("Stream");
                every_type_variant(inner, kinds)
            }
        }
    }

    /// Discriminant tag of a terminator, for coverage accounting.
    fn terminator_kind(t: &Terminator) -> &'static str {
        match t {
            Terminator::Return(_) => "Return",
            Terminator::Jump(_) => "Jump",
            Terminator::Branch { .. } => "Branch",
            Terminator::Match { .. } => "Match",
            Terminator::Unreachable => "Unreachable",
        }
    }

    /// Discriminant tag of a pattern, recursing into nested variants.
    fn every_pattern_kind(pat: &Pattern, kinds: &mut BTreeSet<&'static str>) {
        match pat {
            Pattern::Wildcard => {
                kinds.insert("Wildcard");
            }
            Pattern::Binding(_) => {
                kinds.insert("Binding");
            }
            Pattern::Bool(_) => {
                kinds.insert("Bool");
            }
            Pattern::Variant { payload, .. } => {
                kinds.insert("Variant");
                for inner in payload {
                    every_pattern_kind(inner, kinds);
                }
            }
        }
    }

    #[test]
    fn binary_ir_roundtrips_every_type_operation_terminator_and_pattern_variant() {
        let module = exhaustive_module();

        // The fixture itself must exercise the full variant surface, so a
        // newly added variant fails here instead of silently escaping coverage.
        assert_eq!(
            exhaustive_ops().len(),
            39,
            "Operation fixture must cover every operation variant"
        );
        let mut kinds = BTreeSet::new();
        for record_fields in module.records.values() {
            for field in record_fields {
                every_type_variant(&field.ty, &mut kinds);
            }
        }
        for variants in module.enums.values() {
            for variant in variants {
                for ty in &variant.payload {
                    every_type_variant(ty, &mut kinds);
                }
            }
        }
        for (params, ret) in module.import_signatures.values() {
            for ty in params {
                every_type_variant(ty, &mut kinds);
            }
            every_type_variant(ret, &mut kinds);
        }
        assert_eq!(
            kinds.len(),
            20,
            "Type fixture must cover every type variant"
        );
        let mut terminator_kinds = BTreeSet::new();
        let mut pattern_kinds = BTreeSet::new();
        for func in &module.functions {
            for block in &func.blocks {
                terminator_kinds.insert(terminator_kind(&block.terminator));
                if let Terminator::Match { arms, .. } = &block.terminator {
                    for arm in arms {
                        for pat in &arm.patterns {
                            every_pattern_kind(pat, &mut pattern_kinds);
                        }
                    }
                }
            }
        }
        assert_eq!(
            terminator_kinds.len(),
            5,
            "Terminator fixture must cover every terminator variant"
        );
        assert_eq!(
            pattern_kinds.len(),
            4,
            "Pattern fixture must cover every pattern variant"
        );

        let encoded = encode_binary(&module).expect("exhaustive fixture must encode");
        let decoded = decode_binary(&encoded).expect("binary roundtrip must decode");
        assert_eq!(
            decoded, module,
            "every type/operation/terminator/pattern variant must roundtrip losslessly"
        );
    }

    // ---- Negative cases for the remaining error variants ----

    /// Header (magic + version) plus a one-string / one-type interned table,
    /// reporting where each table tag byte sits.
    fn header_with_tables() -> (Vec<u8>, usize) {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(BINARY_IR_MAGIC);
        bytes.extend_from_slice(&BINARY_IR_VERSION.to_le_bytes());
        write_uleb_u64(&mut bytes, 1); // string-table count
        write_uleb_u64(&mut bytes, 4); // string byte length
        bytes.extend_from_slice(b"base");
        write_uleb_u64(&mut bytes, 1); // type-table count
        let type_tag_at = bytes.len();
        bytes.push(type_tag::I64);
        (bytes, type_tag_at)
    }

    /// One function, one block, one `ConstInt` instruction, stopping exactly
    /// where the terminator tag will go. Reports the offsets of the op tag, the
    /// terminator tag, and the return-type index (the first type-table
    /// reference in the body).
    fn minimal_body_prefix() -> (Vec<u8>, usize, usize, usize) {
        let mut body = Vec::new();
        write_uleb_u64(&mut body, 0); // schema -> string 0
        write_uleb_u64(&mut body, 0); // source name -> string 0
        write_uleb_u64(&mut body, 8); // source len
        write_uleb_u64(&mut body, 1); // function count
        write_uleb_u64(&mut body, 0); // function id
        write_uleb_u64(&mut body, 0); // function name -> string 0
        write_uleb_u64(&mut body, 0); // parameter count
        let return_type_at = body.len();
        write_uleb_u64(&mut body, 0); // return type -> type 0
        write_uleb_u64(&mut body, 0); // effect count
        write_uleb_u64(&mut body, 0); // local count
        write_uleb_u64(&mut body, 0); // entry block
        write_uleb_u64(&mut body, 1); // block count
        write_uleb_u64(&mut body, 0); // block id
        write_uleb_u64(&mut body, 1); // instruction count
        write_uleb_u64(&mut body, 0); // instruction result
        write_uleb_u64(&mut body, 0); // instruction type
        let op_tag_at = body.len();
        body.push(op_tag::CONST_INT);
        write_uleb_u64(&mut body, 0); // operand -> string 0
        write_uleb_u64(&mut body, 0); // instruction range start
        write_uleb_u64(&mut body, 1); // instruction range end
        let terminator_at = body.len();
        (body, op_tag_at, terminator_at, return_type_at)
    }

    fn finish_body(mut body: Vec<u8>) -> Vec<u8> {
        write_uleb_u64(&mut body, 0); // block range start
        write_uleb_u64(&mut body, 1); // block range end
        write_uleb_u64(&mut body, 0); // function range start
        write_uleb_u64(&mut body, 1); // function range end
        body
    }

    /// Wraps `body` in the interned tables above and reports `body`'s offset.
    fn minimal_module(body: &[u8]) -> (Vec<u8>, usize) {
        let (mut bytes, _) = header_with_tables();
        let body_at = bytes.len();
        bytes.extend_from_slice(body);
        // Module trailer: no task scopes, no imports, no records, no enums.
        bytes.push(0x00); // task-scopes flag
        bytes.push(0x00); // import-signature count
        bytes.push(0x00); // record count
        bytes.push(0x00); // enum count
        (bytes, body_at)
    }

    /// The single-instruction block, closed out with a plain terminator tag.
    /// `terminator_at` is that tag's offset within the returned body.
    fn minimal_body(terminator_tag: u8) -> (Vec<u8>, usize, usize, usize) {
        let (mut body, op_tag_at, _, return_type_at) = minimal_body_prefix();
        body.push(terminator_tag);
        let terminator_at = body.len() - 1;
        (finish_body(body), op_tag_at, terminator_at, return_type_at)
    }

    /// One match arm holding one pattern is enough to reach the pattern tag.
    /// Reports that tag's offset.
    fn minimal_match_body() -> (Vec<u8>, usize) {
        let (mut body, _, _, _) = minimal_body_prefix();
        body.push(term_tag::MATCH);
        write_uleb_u64(&mut body, 1); // matched values
        write_uleb_u64(&mut body, 0); // value -> id 0
        write_uleb_u64(&mut body, 1); // arm count
        write_uleb_u64(&mut body, 1); // patterns per arm
        let pattern_tag_at = body.len();
        body.push(pat_tag::WILDCARD);
        write_uleb_u64(&mut body, 0); // arm target block
        write_uleb_u64(&mut body, 0); // arm range start
        write_uleb_u64(&mut body, 1); // arm range end
        (finish_body(body), pattern_tag_at)
    }

    fn patched(mut bytes: Vec<u8>, at: usize, value: u8) -> Vec<u8> {
        bytes[at] = value;
        bytes
    }

    #[test]
    fn binary_ir_rejects_invalid_utf8_in_the_string_table() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(BINARY_IR_MAGIC);
        bytes.extend_from_slice(&BINARY_IR_VERSION.to_le_bytes());
        write_uleb_u64(&mut bytes, 1); // string-table count
        write_uleb_u64(&mut bytes, 1); // string byte length
        bytes.push(0xff); // invalid UTF-8 lead byte
        assert_eq!(decode_binary(&bytes), Err(BinaryIrError::InvalidUtf8));
    }

    /// `VarintOverflow` fires two ways: payload in the ninth group at shift 63,
    /// and a varint too long to be a `u32` count. Both are reachable from a
    /// count field — a ninth group needs the byte's continuation bit set, and a
    /// tenth group needs one too — so a short varint is rejected by the limit
    /// before the shift guards matter.
    #[test]
    fn binary_ir_rejects_unbounded_varints() {
        /// Magic + version + `groups` continuation groups + `tail`.
        fn varint_prefix(groups: usize, tail: &[u8]) -> Vec<u8> {
            let mut bytes = Vec::new();
            bytes.extend_from_slice(BINARY_IR_MAGIC);
            bytes.extend_from_slice(&BINARY_IR_VERSION.to_le_bytes());
            bytes.extend(std::iter::repeat_n(0x80u8, groups));
            bytes.extend_from_slice(tail);
            bytes
        }

        // Ninth group holds payload at shift 63: the shift guard trips.
        for ninth in 2u8..=0x7fu8 {
            let bytes = varint_prefix(9, &[ninth | 0x80]);
            assert_eq!(
                decode_binary(&bytes),
                Err(BinaryIrError::VarintOverflow),
                "a ninth group of {ninth:#04x} must overflow"
            );
        }

        // A tenth group means the count is too long to be a `u32` either.
        assert_eq!(
            decode_binary(&varint_prefix(10, &[0x01])),
            Err(BinaryIrError::VarintOverflow)
        );

        // Never terminated: the reader still stops at the input end.
        assert_eq!(
            decode_binary(&varint_prefix(10, &[0x80])),
            Err(BinaryIrError::VarintOverflow)
        );

        // A single-group count still decodes, so the guard is not over-broad.
        let (body, _, _, _) = minimal_body(term_tag::RETURN_NONE);
        let (bytes, _) = minimal_module(&body);
        assert_eq!(decode_binary(&bytes).unwrap().source_name, "base");
    }

    #[test]
    fn binary_ir_rejects_unknown_tags_in_types_operations_terminators_and_patterns() {
        let (bytes, type_tag_at) = header_with_tables();
        let unknown_type_tag = type_tag::STREAM + 1;
        assert_eq!(
            decode_binary(&patched(bytes, type_tag_at, unknown_type_tag)),
            Err(BinaryIrError::UnknownTag("type", unknown_type_tag))
        );

        let (body, op_tag_at, _, _) = minimal_body(term_tag::RETURN_NONE);
        let (bytes, body_at) = minimal_module(&body);
        let unknown_op_tag = op_tag::TASK_COLLECT + 1;
        assert_eq!(
            decode_binary(&patched(bytes, body_at + op_tag_at, unknown_op_tag)),
            Err(BinaryIrError::UnknownTag("operation", unknown_op_tag))
        );

        let (body, _, terminator_at, _) = minimal_body(term_tag::RETURN_NONE);
        let (bytes, body_at) = minimal_module(&body);
        assert_eq!(
            decode_binary(&patched(bytes, body_at + terminator_at, 0xff)),
            Err(BinaryIrError::UnknownTag("terminator", 0xff))
        );

        let (body, pattern_tag_at) = minimal_match_body();
        let (bytes, body_at) = minimal_module(&body);
        let unknown_pattern_tag = pat_tag::VARIANT + 1;
        assert_eq!(
            decode_binary(&patched(
                bytes,
                body_at + pattern_tag_at,
                unknown_pattern_tag
            )),
            Err(BinaryIrError::UnknownTag("pattern", unknown_pattern_tag))
        );
        let (body, pattern_tag_at) = minimal_match_body();
        let (bytes, body_at) = minimal_module(&body);
        let decoded = decode_binary(&patched(bytes, body_at + pattern_tag_at, pat_tag::WILDCARD))
            .unwrap_or_else(|e| panic!("wildcard pattern must decode: {e:?}"));
        assert_eq!(decoded.functions.len(), 1);
    }

    #[test]
    fn binary_ir_rejects_out_of_range_table_indices() {
        let (body, _, _, return_type_at) = minimal_body(term_tag::RETURN_NONE);
        let (bytes, body_at) = minimal_module(&body);
        assert_eq!(
            decode_binary(&patched(bytes, body_at + return_type_at, 1)),
            Err(BinaryIrError::InvalidIndex("type", 1))
        );

        // The function name is the first string-table reference in the body.
        let (body, _, _, _) = minimal_body(term_tag::RETURN_NONE);
        let (bytes, body_at) = minimal_module(&body);
        assert_eq!(
            decode_binary(&patched(bytes, body_at, 1)),
            Err(BinaryIrError::InvalidIndex("string", 1))
        );
    }

    #[test]
    fn binary_ir_rejects_limits_plus_one_and_oversized_strings() {
        // Encode side: a single string over `MAX_STRING_BYTES`.
        let mut module = Module::new("limit.sico", 8);
        module.functions.push(Function {
            id: FunctionId(0),
            name: "huge".repeat(MAX_STRING_BYTES / 4 + 1),
            parameters: vec![],
            return_type: Type::Unit,
            effects: vec![],
            locals: vec![],
            entry: BlockId(0),
            blocks: vec![],
            range: SourceRange { start: 0, end: 1 },
        });
        assert_eq!(
            encode_binary(&module),
            Err(BinaryIrError::LimitExceeded("string-bytes"))
        );

        // Decode side: the same limit as a `limit + 1` byte count.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(BINARY_IR_MAGIC);
        bytes.extend_from_slice(&BINARY_IR_VERSION.to_le_bytes());
        write_uleb_u64(&mut bytes, 1);
        write_uleb_u64(&mut bytes, MAX_STRING_BYTES as u64 + 1);
        assert_eq!(
            decode_binary(&bytes),
            Err(BinaryIrError::LimitExceeded("string-bytes"))
        );

        // Decode side: the type-table limit.
        let mut types = Vec::new();
        types.extend_from_slice(BINARY_IR_MAGIC);
        types.extend_from_slice(&BINARY_IR_VERSION.to_le_bytes());
        write_uleb_u64(&mut types, 0);
        write_uleb_u64(&mut types, MAX_TYPE_TABLE as u64 + 1);
        assert_eq!(
            decode_binary(&types),
            Err(BinaryIrError::LimitExceeded("type-table"))
        );
    }
}
