// Generated: stmt module of lower.rs split (pure move).

use super::expr::{collection_element_of, collection_element_spelling};
use super::match_ir::{
    arm_has_payload_binding, batch3_condition_surface, is_atom_operand_tokens,
    is_let_bound_block_header, parse_pattern, position, scan_arm_payload_binding,
    single_arm_expression, source_range, split_top_level, strip_outer_parens, top_level_comparison,
    top_level_position, unsupported, unsupported_error,
};
use super::{
    CoreLowerError, FunctionBuilder, GeneralLowering, LoopFrame, PayloadBinding, PendingBlock,
    RegionClose, TaskScopePlan,
};
use crate::{Block, BlockId, Local, MatchArm, Operation, Pattern, Terminator, Type, ValueId};
use sico_hir::{Declaration, HirToken, Line, LineKind};
use sico_lexer::TokenKind;
use sico_source::TextRange;

/// Whether a function body needs the general structured CFG: loop/branch
/// keywords and reassignment, a D2 propagating let (`let x = e?` desugars
/// to the match/return shape even in an otherwise straight body — the
/// keyword `try expr` stays on the straight path so the STEP-0148 frozen
/// shapes are unchanged), or a let-bound block form (RFC-0049, STEP-0329:
/// cell + branch writes + join read always carries control flow).
pub(crate) fn body_needs_general_cfg(declaration: &Declaration) -> bool {
    declaration.lines.iter().skip(1).any(|line| {
        matches!(
            line.kind,
            LineKind::While
                | LineKind::For
                | LineKind::Break
                | LineKind::Continue
                | LineKind::Set
                | LineKind::Else
        )
    }) || declaration.lines.iter().skip(1).any(|line| {
        line.kind == LineKind::Let
            && line
                .tokens
                .last()
                .is_some_and(|token| token.kind == TokenKind::QuestionMark)
    }) || declaration
        .lines
        .iter()
        .skip(1)
        .any(|line| line.kind == LineKind::Let && is_let_bound_block_header(&line.tokens))
}

/// True when the function matches the frozen revision-guard shape exactly
/// (metadata/expressions prefix, one top-level `==` if, single-return
/// branches), keeping it on the specialized `RevisionCheck` path.
pub(crate) fn is_revision_if_shape(declaration: &Declaration, if_index: usize) -> bool {
    if declaration.lines[1..if_index].iter().any(|line| {
        !matches!(
            line.kind,
            LineKind::Effects | LineKind::Capabilities | LineKind::Expression
        )
    }) {
        return false;
    }
    let if_line = &declaration.lines[if_index];
    let condition_tokens = &if_line.tokens[1..if_line.tokens.len().saturating_sub(1)];
    if top_level_position(condition_tokens, TokenKind::EqualEqual).is_none() {
        return false;
    }
    // RFC-0048 (STEP-0328): a condition with a batch-3 shape (`&&` or a
    // non-`==` comparison) leaves the specialized path to the general CFG.
    if batch3_condition_surface(condition_tokens) {
        return false;
    }
    let Some(then_line) = declaration.lines.get(if_index + 1) else {
        return false;
    };
    if then_line.kind != LineKind::Return {
        return false;
    }
    let Some(end_index) = declaration
        .lines
        .iter()
        .enumerate()
        .skip(if_index + 2)
        .find_map(|(index, line)| (line.kind == LineKind::End).then_some(index))
    else {
        return false;
    };
    declaration
        .lines
        .get(end_index + 1)
        .is_some_and(|line| line.kind == LineKind::Return)
}

/// True when the function matches the frozen all-return match shape
/// (metadata prefix, every arm exactly one `return` line) so lowering stays
/// on the byte-stable specialized path.
pub(crate) fn is_strict_match_shape(declaration: &Declaration, match_index: usize) -> bool {
    if declaration.lines[1..match_index]
        .iter()
        .any(|line| !matches!(line.kind, LineKind::Effects | LineKind::Capabilities))
    {
        return false;
    }
    let depth = declaration.lines[match_index].depth;
    let mut cursor = match_index + 1;
    let mut saw_arm = false;
    while cursor < declaration.lines.len() {
        let line = &declaration.lines[cursor];
        if line.kind == LineKind::End && line.depth == depth {
            return saw_arm;
        }
        if !(line.kind == LineKind::MatchArm && line.depth == depth + 1) {
            return false;
        }
        saw_arm = true;
        match declaration.lines.get(cursor + 1) {
            Some(body) if body.kind == LineKind::Return && body.depth > depth => {
                cursor += 1;
            }
            _ => return false,
        }
        cursor += 1;
    }
    false
}

/// Finds the close of an `if`/`while` region opened at `depth`: the first
/// same-depth `else` (when allowed) and the same-depth `end`.
fn find_region_close(
    lines: &[Line],
    start: usize,
    end: usize,
    depth: u16,
    allow_else: bool,
    error_range: TextRange,
) -> Result<RegionClose, CoreLowerError> {
    let mut else_index = None;
    for (index, line) in lines.iter().enumerate().take(end).skip(start) {
        match line.kind {
            // `else` sits at the body level, one below the `if` itself; a
            // nested if's own `else` is deeper and cannot match here.
            LineKind::Else if allow_else && else_index.is_none() && line.depth == depth + 1 => {
                else_index = Some(index);
            }
            LineKind::End if line.depth == depth => {
                return Ok(RegionClose {
                    else_index,
                    end_index: index,
                });
            }
            _ => {}
        }
    }
    Err(unsupported_error("unterminated region", error_range))
}

impl GeneralLowering<'_, '_> {
    pub(crate) fn new_block(&mut self, range: TextRange) -> usize {
        let creation = self.next_creation;
        self.next_creation += 1;
        self.blocks.push(PendingBlock {
            instructions: Vec::new(),
            terminator: None,
            range,
            creation,
            became_current: None,
        });
        self.blocks.len() - 1
    }

    pub(crate) fn seal_current(&mut self, terminator: Terminator) {
        if let Some(index) = self.current.take() {
            self.blocks[index].terminator = Some(terminator);
        }
    }

    pub(crate) fn set_current(&mut self, index: usize) {
        let seq = self.emission_seq;
        if self.blocks[index].became_current.is_none() {
            self.blocks[index].became_current = Some(seq);
            self.emission_seq += 1;
        }
        self.current = Some(index);
    }

    fn ensure_current(&mut self, range: TextRange) {
        if self.current.is_none() {
            let id = self.new_block(range);
            self.set_current(id);
        }
    }

    /// Lowers `lines[start..end]` (absolute indices) into the open block.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn run(
        &mut self,
        lines: &[Line],
        start: usize,
        end: usize,
    ) -> Result<(), CoreLowerError> {
        let mut index = start;
        while index < end {
            let line = &lines[index];
            match line.kind {
                LineKind::Let => {
                    // RFC-0049 (STEP-0329): the let-bound if/match forms
                    // desugar through the same cell + branch writes + join
                    // read machinery as the manual pattern they replace.
                    if is_let_bound_block_header(&line.tokens) {
                        index = if line.tokens[3].kind == TokenKind::If {
                            self.lower_let_bound_if(lines, index, end)?
                        } else {
                            self.lower_let_bound_match(lines, index, end)?
                        };
                        continue;
                    }
                    self.ensure_current(line.range);
                    let equal = position(&line.tokens, TokenKind::Equal)
                        .ok_or_else(|| unsupported_error("let without value", line.range))?;
                    let name = line.tokens.get(1).map_or("", |token| token.text.as_str());
                    let value_tokens = &line.tokens[equal + 1..];
                    // RFC-0046 D2: `let x = expr?` desugars to the match
                    // shape (ok binds x, error returns the payload verbatim),
                    // not a value-level unwrap.
                    if value_tokens
                        .last()
                        .is_some_and(|token| token.kind == TokenKind::QuestionMark)
                    {
                        self.lower_propagating_let(
                            name,
                            &value_tokens[..value_tokens.len() - 1],
                            line.range,
                        )?;
                        index += 1;
                        continue;
                    }
                    let (value, ty) = self.builder.expression(
                        value_tokens,
                        None,
                        &mut self.blocks[self.current.expect("current")].instructions,
                    )?;
                    if self.builder.cells.contains_key(name) {
                        return unsupported("cell redeclared", line.range);
                    }
                    // Inside a general CFG every `let` becomes a mutable
                    // local cell: IR values are block-scoped, so a binding
                    // read in a later block (loop body, arm, join) must live
                    // in a cell, whether or not the source reassigns it.
                    // Straight-line bodies keep plain bindings via
                    // `lower_straight_line`, so frozen shapes are unchanged.
                    if name.is_empty() || !name.starts_with('#') {
                        let local = u32::try_from(self.builder.locals.len())
                            .map_err(|_| unsupported_error("local limit", line.range))?;
                        self.builder.locals.push(Local {
                            name: name.to_owned(),
                            ty: ty.clone(),
                            range: source_range(line.tokens[1].range),
                        });
                        self.builder
                            .cells
                            .insert(name.to_owned(), (local, ty.clone()));
                        self.builder.emit(
                            Type::Unit,
                            Operation::WriteLocal { local, value },
                            line.range,
                            &mut self.blocks[self.current.expect("current")].instructions,
                        );
                    } else {
                        self.builder.bindings.insert(name.to_owned(), (value, ty));
                    }
                }
                LineKind::Set => {
                    self.ensure_current(line.range);
                    let equal = position(&line.tokens, TokenKind::Equal)
                        .ok_or_else(|| unsupported_error("set without value", line.range))?;
                    let name = line.tokens.get(1).map_or("", |token| token.text.as_str());
                    let Some((local, ty)) = self.builder.cells.get(name).cloned() else {
                        return unsupported("set without prior let", line.range);
                    };
                    let (value, value_ty) = self.builder.expression(
                        &line.tokens[equal + 1..],
                        Some(&ty),
                        &mut self.blocks[self.current.expect("current")].instructions,
                    )?;
                    if value_ty != ty {
                        return unsupported("set type mismatch", line.range);
                    }
                    self.builder.emit(
                        Type::Unit,
                        Operation::WriteLocal { local, value },
                        line.range,
                        &mut self.blocks[self.current.expect("current")].instructions,
                    );
                }
                LineKind::Return => {
                    self.ensure_current(line.range);
                    self.metadata = false;
                    let current = self.current.expect("current");
                    let mut instructions = std::mem::take(&mut self.blocks[current].instructions);
                    let terminator = if *self.return_type == Type::Unit
                        && (line.tokens.len() == 1
                            || line.tokens.get(1).is_some_and(|token| token.text == "Unit"))
                    {
                        if let Some(resource) = self.using_resource.take() {
                            self.builder.emit(
                                Type::Unit,
                                Operation::ResourceDrop(resource),
                                line.range,
                                &mut instructions,
                            );
                        }
                        Terminator::Return(None)
                    } else {
                        let (value, _) = self.builder.expression(
                            &line.tokens[1..],
                            Some(self.return_type),
                            &mut instructions,
                        )?;
                        if let Some(resource) = self.using_resource.take() {
                            self.builder.emit(
                                Type::Unit,
                                Operation::ResourceDrop(resource),
                                line.range,
                                &mut instructions,
                            );
                        }
                        Terminator::Return(Some(value))
                    };
                    self.blocks[current].instructions = instructions;
                    self.seal_current(terminator);
                }
                LineKind::Expression => {
                    if self.metadata {
                        index += 1;
                        continue;
                    }
                    self.ensure_current(line.range);
                    let (_, ty) = self.builder.expression(
                        &line.tokens,
                        None,
                        &mut self.blocks[self.current.expect("current")].instructions,
                    )?;
                    if ty != Type::Unit {
                        return unsupported("non-Unit expression statement", line.range);
                    }
                }
                LineKind::Effects | LineKind::Capabilities => {
                    self.metadata = !line
                        .tokens
                        .iter()
                        .any(|token| token.kind == TokenKind::None);
                }
                LineKind::TaskGroup => {
                    self.ensure_current(line.range);
                    let scope = self
                        .scope_plan
                        .opens
                        .get(&index)
                        .copied()
                        .expect("task group lines are planned");
                    self.builder.emit(
                        Type::Unit,
                        Operation::TaskScopeOpen { scope },
                        line.range,
                        &mut self.blocks[self.current.expect("current")].instructions,
                    );
                    self.builder.scope_stack.push(scope);
                }
                LineKind::End => {
                    if let Some(scope) = self.scope_plan.closes.get(&index).copied() {
                        self.ensure_current(line.range);
                        self.builder.emit(
                            Type::Unit,
                            Operation::TaskScopeClose { scope },
                            line.range,
                            &mut self.blocks[self.current.expect("current")].instructions,
                        );
                        let popped = self.builder.scope_stack.pop();
                        debug_assert_eq!(popped, Some(scope));
                    }
                    // Non-task `end` lines (`end function`, leftovers) are
                    // structural markers; the region walkers consume their
                    // own and the rest is ignored, as in the linear paths.
                }
                LineKind::Using => {
                    if self.nested > 0 {
                        return unsupported("using inside control flow", line.range);
                    }
                    self.ensure_current(line.range);
                    let Some(name) = line.tokens.get(1) else {
                        return unsupported("using scope", line.range);
                    };
                    let Some((value, Type::OwnedResource(_))) =
                        self.builder.bindings.get(&name.text)
                    else {
                        return unsupported("using non-resource", line.range);
                    };
                    self.using_resource = Some(*value);
                }
                LineKind::While => {
                    let depth = line.depth;
                    let condition_tokens =
                        strip_outer_parens(&line.tokens[1..line.tokens.len().saturating_sub(1)]);
                    if batch3_condition_surface(condition_tokens) {
                        // RFC-0048 (STEP-0328): comparisons and `&&` in loop
                        // headers route through the shared branch desugar
                        // (the census demand: range-scan `while i < n`
                        // headers). This widens today's build refusal for
                        // infix operators in while conditions into an accept.
                        let header = self.new_block(line.range);
                        self.seal_current(Terminator::Jump(BlockId(
                            u32::try_from(header).expect("block bound"),
                        )));
                        self.set_current(header);
                        let body_entry = self.new_block(line.range);
                        let after = self.new_block(line.range);
                        self.lower_condition_branch(
                            condition_tokens,
                            line.range,
                            body_entry,
                            after,
                        )?;
                        self.set_current(body_entry);
                        self.loop_stack.push(LoopFrame { header, after });
                        self.nested += 1;
                        let close =
                            find_region_close(lines, index + 1, end, depth, false, line.range)?;
                        let snapshot = self.builder.bindings.clone();
                        self.run(lines, index + 1, close.end_index)?;
                        self.builder.bindings = snapshot;
                        self.nested -= 1;
                        self.loop_stack.pop();
                        self.seal_current(Terminator::Jump(BlockId(
                            u32::try_from(header).expect("block bound"),
                        )));
                        self.set_current(after);
                        index = close.end_index;
                        continue;
                    }
                    let header = self.new_block(line.range);
                    self.seal_current(Terminator::Jump(BlockId(
                        u32::try_from(header).expect("block bound"),
                    )));
                    self.set_current(header);
                    let (condition, condition_ty) = self.builder.expression(
                        condition_tokens,
                        None,
                        &mut self.blocks[header].instructions,
                    )?;
                    if condition_ty != Type::Bool {
                        return unsupported("non-Bool loop condition", line.range);
                    }
                    let body_entry = self.new_block(line.range);
                    let after = self.new_block(line.range);
                    self.blocks[header].terminator = Some(Terminator::Branch {
                        condition,
                        then_block: BlockId(u32::try_from(body_entry).expect("block bound")),
                        else_block: BlockId(u32::try_from(after).expect("block bound")),
                    });
                    self.set_current(body_entry);
                    self.loop_stack.push(LoopFrame { header, after });
                    self.nested += 1;
                    let close = find_region_close(lines, index + 1, end, depth, false, line.range)?;
                    let snapshot = self.builder.bindings.clone();
                    self.run(lines, index + 1, close.end_index)?;
                    self.builder.bindings = snapshot;
                    self.nested -= 1;
                    self.loop_stack.pop();
                    self.seal_current(Terminator::Jump(BlockId(
                        u32::try_from(header).expect("block bound"),
                    )));
                    self.set_current(after);
                    index = close.end_index;
                }
                LineKind::For => {
                    // RFC-0046 (STEP-0175): `for x in expr:` desugars to the
                    // general CFG — subject spill cell, U64 index cell, and a
                    // while over `index < list.length` whose body binds the
                    // element through `list.get`. The bounds predicate makes
                    // the fetch statically in-range, so the ok projection
                    // needs no dispatcher; values crossing blocks travel
                    // through cells (IR values are block-scoped), and every
                    // block is created immediately before its content is
                    // emitted (the verifier's sequential value-id rule).
                    let depth = line.depth;
                    let binding = line.tokens.get(1).map_or("", |t| t.text.as_str());
                    if binding.is_empty()
                        || line.tokens.get(2).is_none_or(|t| t.kind != TokenKind::In)
                    {
                        return Err(unsupported_error("for loop header", line.range));
                    }
                    let subject_tokens =
                        strip_outer_parens(&line.tokens[3..line.tokens.len().saturating_sub(1)]);
                    self.ensure_current(line.range);
                    let entry = self.current.expect("current");
                    let (subject_value, subject_ty) = self.builder.expression(
                        subject_tokens,
                        None,
                        &mut self.blocks[entry].instructions,
                    )?;
                    let (subject_value, element_ty) = match &subject_ty {
                        Type::List(element) => (subject_value, (**element).clone()),
                        // RFC-0046 §2: `Map[K,V]`/`Set[K]` subjects iterate the
                        // first-insertion key order — the desugar materializes
                        // the key list up front and runs the ordinary list
                        // loop over it. Only `Text`-keyed traversal is
                        // executable (the frozen `map.keys`/`set.to_list`
                        // surface); the check phase diagnoses other keys.
                        Type::Map { key, value } => {
                            let Some(spelling) = collection_element_spelling(key) else {
                                return Err(unsupported_error(
                                    "for over a map with non-executable keys",
                                    line.range,
                                ));
                            };
                            if spelling != "Text" {
                                return Err(unsupported_error(
                                    "for over a map with non-Text keys",
                                    line.range,
                                ));
                            }
                            let name = crate::collection_intrinsic_name(
                                crate::CollectionOperation::MapKeys,
                                crate::CollectionElement::Text,
                                Some(collection_element_of(value)?),
                            );
                            let keys_ty = Type::List(Box::new((**key).clone()));
                            let keys = self.builder.emit(
                                keys_ty.clone(),
                                Operation::Intrinsic {
                                    name,
                                    arguments: vec![subject_value],
                                },
                                line.range,
                                &mut self.blocks[entry].instructions,
                            );
                            (keys, (**key).clone())
                        }
                        Type::Set(key) => {
                            if **key != Type::String {
                                return Err(unsupported_error(
                                    "for over a set with non-Text keys",
                                    line.range,
                                ));
                            }
                            let name = crate::collection_intrinsic_name(
                                crate::CollectionOperation::SetToList,
                                crate::CollectionElement::Text,
                                None,
                            );
                            let keys_ty = Type::List(Box::new((**key).clone()));
                            let keys = self.builder.emit(
                                keys_ty,
                                Operation::Intrinsic {
                                    name,
                                    arguments: vec![subject_value],
                                },
                                line.range,
                                &mut self.blocks[entry].instructions,
                            );
                            (keys, (**key).clone())
                        }
                        _ => {
                            return Err(unsupported_error(
                                "for over a non-iterable subject",
                                line.range,
                            ));
                        }
                    };
                    let subject_ty = Type::List(Box::new(element_ty.clone()));
                    // `Text` lists keep the frozen plain intrinsic names;
                    // numeric lists use the RFC-0046 D4 bracket monomorphs.
                    let (length_name, get_name) = match &element_ty {
                        Type::String => ("sico.list.length".to_owned(), "sico.list.get".to_owned()),
                        Type::I64 => (
                            "sico.list.length[I64]".to_owned(),
                            "sico.list.get[I64]".to_owned(),
                        ),
                        Type::U64 => (
                            "sico.list.length[U64]".to_owned(),
                            "sico.list.get[U64]".to_owned(),
                        ),
                        // RFC-0047 D5 (STEP-0275): record elements ride the
                        // D5 bracket monomorphs; the check phase has already
                        // established the record is declared and flat.
                        Type::Named(record) => (
                            crate::record_list_intrinsic_name(
                                crate::RecordListOperation::Length,
                                record,
                            ),
                            crate::record_list_intrinsic_name(
                                crate::RecordListOperation::Get,
                                record,
                            ),
                        ),
                        _ => {
                            return Err(unsupported_error(
                                "for over a list with a non-executable element",
                                line.range,
                            ));
                        }
                    };
                    if self.builder.cells.contains_key(binding) {
                        return Err(unsupported_error("cell redeclared", line.range));
                    }
                    let fresh_cell = |builder: &mut FunctionBuilder, name: &str, ty: &Type| {
                        let local = u32::try_from(builder.locals.len())
                            .map_err(|_| unsupported_error("local limit", line.range))?;
                        builder.locals.push(Local {
                            name: name.to_owned(),
                            ty: ty.clone(),
                            range: source_range(line.range),
                        });
                        builder.cells.insert(name.to_owned(), (local, ty.clone()));
                        Ok(local)
                    };
                    let subject_cell = fresh_cell(self.builder, "#for-subject", &subject_ty)?;
                    let index_cell = fresh_cell(self.builder, "#for-index", &Type::U64)?;
                    let x_cell = fresh_cell(self.builder, binding, &element_ty)?;
                    // entry: spill the subject and zero the index
                    self.builder.emit(
                        Type::Unit,
                        Operation::WriteLocal {
                            local: subject_cell,
                            value: subject_value,
                        },
                        line.range,
                        &mut self.blocks[entry].instructions,
                    );
                    let zero = self.builder.emit(
                        Type::U64,
                        Operation::ConstU64(0),
                        line.range,
                        &mut self.blocks[entry].instructions,
                    );
                    self.builder.emit(
                        Type::Unit,
                        Operation::WriteLocal {
                            local: index_cell,
                            value: zero,
                        },
                        line.range,
                        &mut self.blocks[entry].instructions,
                    );
                    // header: index < list.length(subject)
                    let header = self.new_block(line.range);
                    self.seal_current(Terminator::Jump(BlockId(
                        u32::try_from(header).expect("block bound"),
                    )));
                    self.set_current(header);
                    let subject_read = self.builder.emit(
                        subject_ty.clone(),
                        Operation::ReadLocal {
                            local: subject_cell,
                        },
                        line.range,
                        &mut self.blocks[header].instructions,
                    );
                    let len = self.builder.emit(
                        Type::U64,
                        Operation::Intrinsic {
                            name: length_name.clone(),
                            arguments: vec![subject_read],
                        },
                        line.range,
                        &mut self.blocks[header].instructions,
                    );
                    let index_read = self.builder.emit(
                        Type::U64,
                        Operation::ReadLocal { local: index_cell },
                        line.range,
                        &mut self.blocks[header].instructions,
                    );
                    let condition = self.builder.emit(
                        Type::Bool,
                        Operation::LessFixed {
                            left: index_read,
                            right: len,
                        },
                        line.range,
                        &mut self.blocks[header].instructions,
                    );
                    let body_entry = self.new_block(line.range);
                    let after = self.new_block(line.range);
                    self.blocks[header].terminator = Some(Terminator::Branch {
                        condition,
                        then_block: BlockId(u32::try_from(body_entry).expect("block bound")),
                        else_block: BlockId(u32::try_from(after).expect("block bound")),
                    });
                    // body: fetch the element (statically in-range) and bind it
                    self.set_current(body_entry);
                    let subject_body_read = self.builder.emit(
                        subject_ty.clone(),
                        Operation::ReadLocal {
                            local: subject_cell,
                        },
                        line.range,
                        &mut self.blocks[body_entry].instructions,
                    );
                    let index_body_read = self.builder.emit(
                        Type::U64,
                        Operation::ReadLocal { local: index_cell },
                        line.range,
                        &mut self.blocks[body_entry].instructions,
                    );
                    let fetched = self.builder.emit(
                        Type::Result {
                            ok: Box::new(element_ty.clone()),
                            error: Box::new(Type::Named(crate::NUMERIC_ERROR_TYPE.to_owned())),
                        },
                        Operation::Intrinsic {
                            name: get_name,
                            arguments: vec![subject_body_read, index_body_read],
                        },
                        line.range,
                        &mut self.blocks[body_entry].instructions,
                    );
                    let element = self.builder.emit(
                        element_ty.clone(),
                        Operation::Project {
                            base: fetched,
                            field: "ok".to_owned(),
                        },
                        line.range,
                        &mut self.blocks[body_entry].instructions,
                    );
                    self.builder.emit(
                        Type::Unit,
                        Operation::WriteLocal {
                            local: x_cell,
                            value: element,
                        },
                        line.range,
                        &mut self.blocks[body_entry].instructions,
                    );
                    // run the body with break/continue routed to the loop.
                    // `continue` targets the increment block (RFC-0046 §2:
                    // like `while`, the next iteration re-checks the
                    // condition — but only after the index advanced, or the
                    // loop spins on the same element forever).
                    let inc_entry = self.new_block(line.range);
                    self.loop_stack.push(LoopFrame {
                        header: inc_entry,
                        after,
                    });
                    self.nested += 1;
                    let close = find_region_close(lines, index + 1, end, depth, false, line.range)?;
                    let snapshot = self.builder.bindings.clone();
                    self.run(lines, index + 1, close.end_index)?;
                    self.builder.bindings = snapshot;
                    // The per-iteration binding is loop-scoped (RFC-0046 D1):
                    // a later loop may reuse the name, so its cell must not
                    // outlive the region.
                    self.builder.cells.remove(binding);
                    self.nested -= 1;
                    self.loop_stack.pop();
                    self.seal_current(Terminator::Jump(BlockId(
                        u32::try_from(inc_entry).expect("block bound"),
                    )));
                    // increment: index = checked_add(index, 1); the overflow
                    // arm is statically impossible (index < length <= u32),
                    // so the ok projection is direct.
                    self.set_current(inc_entry);
                    let index_inc_read = self.builder.emit(
                        Type::U64,
                        Operation::ReadLocal { local: index_cell },
                        line.range,
                        &mut self.blocks[inc_entry].instructions,
                    );
                    let one = self.builder.emit(
                        Type::U64,
                        Operation::ConstU64(1),
                        line.range,
                        &mut self.blocks[inc_entry].instructions,
                    );
                    let bumped = self.builder.emit(
                        Type::Result {
                            ok: Box::new(Type::U64),
                            error: Box::new(Type::Named("NumericError".to_owned())),
                        },
                        Operation::CheckedAdd {
                            left: index_inc_read,
                            right: one,
                        },
                        line.range,
                        &mut self.blocks[inc_entry].instructions,
                    );
                    let next = self.builder.emit(
                        Type::U64,
                        Operation::Project {
                            base: bumped,
                            field: "ok".to_owned(),
                        },
                        line.range,
                        &mut self.blocks[inc_entry].instructions,
                    );
                    self.builder.emit(
                        Type::Unit,
                        Operation::WriteLocal {
                            local: index_cell,
                            value: next,
                        },
                        line.range,
                        &mut self.blocks[inc_entry].instructions,
                    );
                    self.seal_current(Terminator::Jump(BlockId(
                        u32::try_from(header).expect("block bound"),
                    )));
                    self.set_current(after);
                    index = close.end_index;
                }
                LineKind::If => {
                    let depth = line.depth;
                    let condition_tokens =
                        strip_outer_parens(&line.tokens[1..line.tokens.len().saturating_sub(1)]);
                    // RFC-0048 (STEP-0328): a condition carrying any batch-3
                    // shape (top-level `&&` or a non-`==` comparison) yields
                    // to the shared branch desugar below; bare RFC-0044
                    // equality keeps its frozen byte-exact path.
                    if !batch3_condition_surface(condition_tokens)
                        && let Some(position) =
                            top_level_position(condition_tokens, TokenKind::EqualEqual)
                    {
                        // RFC-0044 (language v1 batch 1): infix equality on
                        // two same-width fixed operands lowers to the
                        // EqualFixed comparison — the exact shape the
                        // typed `.equal` dispatch emits.
                        let left_tokens = &condition_tokens[..position];
                        let right_tokens = &condition_tokens[position + 1..];
                        self.ensure_current(line.range);
                        let current = self.current.expect("current");
                        let (left_value, left_ty) = self.builder.expression(
                            left_tokens,
                            None,
                            &mut self.blocks[current].instructions,
                        )?;
                        let (right_value, right_ty) = self.builder.expression(
                            right_tokens,
                            None,
                            &mut self.blocks[current].instructions,
                        )?;
                        if left_ty != right_ty || !matches!(left_ty, Type::I64 | Type::U64) {
                            return unsupported(
                                "infix comparison condition operand types",
                                line.range,
                            );
                        }
                        let condition = self.builder.emit(
                            Type::Bool,
                            Operation::EqualFixed {
                                left: left_value,
                                right: right_value,
                            },
                            line.range,
                            &mut self.blocks[current].instructions,
                        );
                        let then_block = self.new_block(line.range);
                        let else_block = self.new_block(line.range);
                        let join = self.new_block(line.range);
                        self.seal_current(Terminator::Branch {
                            condition,
                            then_block: BlockId(u32::try_from(then_block).expect("block bound")),
                            else_block: BlockId(u32::try_from(else_block).expect("block bound")),
                        });
                        let close =
                            find_region_close(lines, index + 1, end, depth, true, line.range)?;
                        self.nested += 1;
                        let snapshot = self.builder.bindings.clone();
                        self.set_current(then_block);
                        self.run(
                            lines,
                            index + 1,
                            close.else_index.unwrap_or(close.end_index),
                        )?;
                        self.seal_current(Terminator::Jump(BlockId(
                            u32::try_from(join).expect("block bound"),
                        )));
                        if let Some(else_index) = close.else_index {
                            let arm_snapshot = self.builder.bindings.clone();
                            self.set_current(else_block);
                            self.run(lines, else_index + 1, close.end_index)?;
                            self.builder.bindings = arm_snapshot;
                            self.seal_current(Terminator::Jump(BlockId(
                                u32::try_from(join).expect("block bound"),
                            )));
                        } else {
                            self.blocks[else_block].terminator = Some(Terminator::Jump(BlockId(
                                u32::try_from(join).expect("block bound"),
                            )));
                        }
                        self.builder.bindings = snapshot;
                        self.nested -= 1;
                        self.set_current(join);
                        index = close.end_index;
                        continue;
                    }
                    if batch3_condition_surface(condition_tokens) {
                        // RFC-0048 (STEP-0328): batch-3 comparisons and `&&`
                        // route through the shared branch desugar.
                        self.ensure_current(line.range);
                        let then_block = self.new_block(line.range);
                        let else_block = self.new_block(line.range);
                        let join = self.new_block(line.range);
                        self.lower_condition_branch(
                            condition_tokens,
                            line.range,
                            then_block,
                            else_block,
                        )?;
                        let close =
                            find_region_close(lines, index + 1, end, depth, true, line.range)?;
                        self.nested += 1;
                        let snapshot = self.builder.bindings.clone();
                        self.set_current(then_block);
                        self.run(
                            lines,
                            index + 1,
                            close.else_index.unwrap_or(close.end_index),
                        )?;
                        self.seal_current(Terminator::Jump(BlockId(
                            u32::try_from(join).expect("block bound"),
                        )));
                        if let Some(else_index) = close.else_index {
                            let arm_snapshot = self.builder.bindings.clone();
                            self.set_current(else_block);
                            self.run(lines, else_index + 1, close.end_index)?;
                            self.builder.bindings = arm_snapshot;
                            self.seal_current(Terminator::Jump(BlockId(
                                u32::try_from(join).expect("block bound"),
                            )));
                        } else {
                            self.blocks[else_block].terminator = Some(Terminator::Jump(BlockId(
                                u32::try_from(join).expect("block bound"),
                            )));
                        }
                        self.builder.bindings = snapshot;
                        self.nested -= 1;
                        self.set_current(join);
                        index = close.end_index;
                        continue;
                    }
                    self.ensure_current(line.range);
                    let (condition, condition_ty) = self.builder.expression(
                        condition_tokens,
                        None,
                        &mut self.blocks[self.current.expect("current")].instructions,
                    )?;
                    if condition_ty != Type::Bool {
                        return unsupported("non-Bool if condition", line.range);
                    }
                    let then_block = self.new_block(line.range);
                    let else_block = self.new_block(line.range);
                    let join = self.new_block(line.range);
                    self.seal_current(Terminator::Branch {
                        condition,
                        then_block: BlockId(u32::try_from(then_block).expect("block bound")),
                        else_block: BlockId(u32::try_from(else_block).expect("block bound")),
                    });
                    let close = find_region_close(lines, index + 1, end, depth, true, line.range)?;
                    self.nested += 1;
                    let snapshot = self.builder.bindings.clone();
                    self.set_current(then_block);
                    self.run(
                        lines,
                        index + 1,
                        close.else_index.unwrap_or(close.end_index),
                    )?;
                    self.seal_current(Terminator::Jump(BlockId(
                        u32::try_from(join).expect("block bound"),
                    )));
                    if let Some(else_index) = close.else_index {
                        let arm_snapshot = self.builder.bindings.clone();
                        self.set_current(else_block);
                        self.run(lines, else_index + 1, close.end_index)?;
                        self.builder.bindings = arm_snapshot;
                        self.seal_current(Terminator::Jump(BlockId(
                            u32::try_from(join).expect("block bound"),
                        )));
                    } else {
                        self.blocks[else_block].terminator = Some(Terminator::Jump(BlockId(
                            u32::try_from(join).expect("block bound"),
                        )));
                    }
                    self.builder.bindings = snapshot;
                    self.nested -= 1;
                    self.set_current(join);
                    index = close.end_index;
                }
                LineKind::Match => {
                    let depth = line.depth;
                    let subject_tokens =
                        strip_outer_parens(&line.tokens[1..line.tokens.len().saturating_sub(1)]);
                    self.ensure_current(line.range);
                    let expression_parts = split_top_level(subject_tokens, TokenKind::Comma);
                    let mut values = Vec::new();
                    let mut value_types = Vec::new();
                    for expression in expression_parts {
                        let (value, ty) = self.builder.expression(
                            expression,
                            None,
                            &mut self.blocks[self.current.expect("current")].instructions,
                        )?;
                        values.push(value);
                        value_types.push(ty);
                    }
                    // Scan arm regions first: (arm line index, body end).
                    // Arms sit one level below the match (indentation
                    // blocks); the `end match` closes at the match depth.
                    let mut arm_ranges = Vec::new();
                    let mut cursor = index + 1;
                    while cursor < end {
                        let arm_line = &lines[cursor];
                        if arm_line.depth == depth && arm_line.kind == LineKind::End {
                            break;
                        }
                        if !(arm_line.depth == depth + 1 && arm_line.kind == LineKind::MatchArm) {
                            return unsupported("match arm body", arm_line.range);
                        }
                        let mut body_end = cursor + 1;
                        while body_end < end {
                            let body_line = &lines[body_end];
                            if body_line.depth == depth && body_line.kind == LineKind::End {
                                break;
                            }
                            if body_line.depth == depth + 1 && body_line.kind == LineKind::MatchArm
                            {
                                break;
                            }
                            if body_line.depth <= depth {
                                return unsupported("match arm body", body_line.range);
                            }
                            body_end += 1;
                        }
                        arm_ranges.push((cursor, body_end));
                        cursor = body_end;
                    }
                    if arm_ranges.is_empty() {
                        return unsupported("empty match", line.range);
                    }
                    let match_entry = self.current.expect("current");
                    // Payload-binding arms read the subject inside their own
                    // block; IR values are block-scoped, so a non-parameter
                    // subject spills into a compiler-generated cell first.
                    // STEP-0137: the spill triggers on the payload binding
                    // itself, not on ok/error tokens in arm bodies — the
                    // token heuristic refused payload bindings in
                    // plain-value matches (e.g. recursive functions
                    // returning scalars). Programs that compiled before
                    // either took the parameter path or already spilled, so
                    // no previously accepted shape changes. RFC-0056 D1
                    // widens the detector from ok/error-only to any
                    // single-pattern payload binding (byte-identical on
                    // legacy programs).
                    let binds_payload = arm_ranges.iter().any(|(arm_index, _)| {
                        let arm_line = &lines[*arm_index];
                        let pattern_tokens =
                            strip_outer_parens(&arm_line.tokens[1..arm_line.tokens.len() - 1]);
                        let patterns: Vec<_> = split_top_level(pattern_tokens, TokenKind::Comma)
                            .into_iter()
                            .map(parse_pattern)
                            .collect();
                        arm_has_payload_binding(&patterns)
                    });
                    let needs_spill = binds_payload
                        && values
                            .first()
                            .is_some_and(|value| value.0 >= self.builder.parameter_count);
                    let spill_cell = if needs_spill {
                        let Some(subject_type) = value_types.first().cloned() else {
                            return unsupported("match payload binding", lines[index].range);
                        };
                        let name = format!("#match{}", self.builder.locals.len());
                        let local = u32::try_from(self.builder.locals.len())
                            .map_err(|_| unsupported_error("local limit", lines[index].range))?;
                        self.builder.locals.push(Local {
                            name,
                            ty: subject_type.clone(),
                            range: source_range(lines[index].range),
                        });
                        let value = values.first().copied().expect("match subject");
                        self.builder.emit(
                            Type::Unit,
                            Operation::WriteLocal { local, value },
                            lines[index].range,
                            &mut self.blocks[match_entry].instructions,
                        );
                        Some(local)
                    } else {
                        None
                    };
                    let join = self.new_block(lines[index].range);
                    let mut arms = Vec::new();
                    for (arm_index, body_end) in arm_ranges {
                        let arm_line = &lines[arm_index];
                        let pattern_tokens =
                            strip_outer_parens(&arm_line.tokens[1..arm_line.tokens.len() - 1]);
                        let patterns: Vec<_> = split_top_level(pattern_tokens, TokenKind::Comma)
                            .into_iter()
                            .map(parse_pattern)
                            .collect();
                        let payload_binding = scan_arm_payload_binding(
                            &patterns,
                            value_types.first(),
                            self.builder.definitions,
                            arm_line.range,
                        )?;
                        let arm_block = self.new_block(arm_line.range);
                        arms.push(MatchArm {
                            patterns,
                            target: BlockId(u32::try_from(arm_block).expect("block bound")),
                            range: source_range(arm_line.range),
                        });
                        self.set_current(arm_block);
                        let arm_snapshot = self.builder.bindings.clone();
                        if let Some(binding) = payload_binding {
                            let base = if let Some(local) = spill_cell {
                                let Some(subject_type) = value_types.first().cloned() else {
                                    return unsupported("match payload binding", arm_line.range);
                                };
                                self.builder.emit(
                                    subject_type,
                                    Operation::ReadLocal { local },
                                    arm_line.range,
                                    &mut self.blocks[arm_block].instructions,
                                )
                            } else {
                                let Some(base) = values.first().copied() else {
                                    return unsupported("match payload binding", arm_line.range);
                                };
                                if base.0 >= self.builder.parameter_count {
                                    return unsupported("match payload binding", arm_line.range);
                                }
                                base
                            };
                            // A payload binding may be read after the match
                            // joins (IR values are block-scoped), so each
                            // bound slot spills into a compiler-generated
                            // cell; the binding then resolves through
                            // `ReadLocal` in every block. RFC-0056 D1: the
                            // Result arm keeps the STEP-0083 emission
                            // byte-identically; the Enum arm applies the same
                            // cell treatment per bound slot.
                            let spill_binding =
                                |this: &mut Self,
                                 binding: &str,
                                 payload_type: Type,
                                 base: ValueId,
                                 field: String| {
                                    let payload = this.builder.emit(
                                        payload_type.clone(),
                                        Operation::Project { base, field },
                                        arm_line.range,
                                        &mut this.blocks[arm_block].instructions,
                                    );
                                    let cell_name = format!("#match{binding}");
                                    let local =
                                        u32::try_from(this.builder.locals.len()).map_err(|_| {
                                            unsupported_error("local limit", arm_line.range)
                                        })?;
                                    this.builder.locals.push(Local {
                                        name: cell_name,
                                        ty: payload_type.clone(),
                                        range: source_range(arm_line.range),
                                    });
                                    this.builder
                                        .cells
                                        .insert(binding.to_owned(), (local, payload_type.clone()));
                                    this.builder.emit(
                                        Type::Unit,
                                        Operation::WriteLocal {
                                            local,
                                            value: payload,
                                        },
                                        arm_line.range,
                                        &mut this.blocks[arm_block].instructions,
                                    );
                                    Ok::<(), CoreLowerError>(())
                                };
                            match binding {
                                PayloadBinding::Result { variant, binding } => {
                                    let Some(Type::Result { ok, error }) = value_types.first()
                                    else {
                                        return unsupported(
                                            "match payload binding on non-Result",
                                            arm_line.range,
                                        );
                                    };
                                    let payload_type = if variant == "ok" {
                                        (**ok).clone()
                                    } else {
                                        (**error).clone()
                                    };
                                    spill_binding(self, &binding, payload_type, base, variant)?;
                                }
                                PayloadBinding::Some { binding, inner } => {
                                    spill_binding(
                                        self,
                                        &binding,
                                        inner.clone(),
                                        base,
                                        "some".into(),
                                    )?;
                                }
                                PayloadBinding::Enum {
                                    case,
                                    bindings,
                                    payload_types,
                                } => {
                                    for (index, bound) in bindings.iter().enumerate() {
                                        let Some(binding) = bound else {
                                            continue;
                                        };
                                        // RFC-0056 D3: arity-1 payloads project
                                        // by case name (the `"ok"` precedent);
                                        // arity-N uses `"<case>.<i>"`.
                                        let field = if payload_types.len() == 1 {
                                            case.clone()
                                        } else {
                                            format!("{case}.{index}")
                                        };
                                        spill_binding(
                                            self,
                                            binding,
                                            payload_types[index].clone(),
                                            base,
                                            field,
                                        )?;
                                    }
                                }
                            }
                        }
                        self.nested += 1;
                        self.run(lines, arm_index + 1, body_end)?;
                        self.nested -= 1;
                        self.builder.bindings = arm_snapshot;
                        self.seal_current(Terminator::Jump(BlockId(
                            u32::try_from(join).expect("block bound"),
                        )));
                    }
                    self.blocks[match_entry].terminator = Some(Terminator::Match { values, arms });
                    self.set_current(join);
                    index = cursor;
                }
                LineKind::Break => {
                    let Some(frame) = self.loop_stack.last().copied() else {
                        return unsupported("break outside loop", line.range);
                    };
                    self.ensure_current(line.range);
                    self.seal_current(Terminator::Jump(BlockId(
                        u32::try_from(frame.after).expect("block bound"),
                    )));
                }
                LineKind::Continue => {
                    let Some(frame) = self.loop_stack.last().copied() else {
                        return unsupported("continue outside loop", line.range);
                    };
                    self.ensure_current(line.range);
                    self.seal_current(Terminator::Jump(BlockId(
                        u32::try_from(frame.header).expect("block bound"),
                    )));
                }
                LineKind::DeclarationHeader | LineKind::FunctionSignature => {}
                LineKind::Field | LineKind::Invariant | LineKind::Variant => {
                    return unsupported("non-function line", line.range);
                }
                LineKind::MatchArm => return unsupported("match arm body", line.range),
                LineKind::Else => return unsupported("else outside if", line.range),
            }
            index += 1;
        }
        Ok(())
    }

    /// RFC-0048 (STEP-0328): lowers a condition as a `Branch` routed to
    /// `then_target`/`else_target`, sealing the current block (and any
    /// short-circuit mid blocks) with the terminator.
    ///
    /// `&&` becomes nested branches — the right condition is evaluated only
    /// when the left held, so skipped fuel/traps are defined behavior, and
    /// left-to-right order is preserved (RFC-0048 §3). Each `&&` operand
    /// must itself be a comparison/equality condition (or a nested `&&`);
    /// anything else is the build-channel refusal RFC-0048 §7 records. A
    /// top-level comparison lowers through the two existing fixed-width
    /// operations per the §3 desugar table; every other condition shape
    /// falls back to the pre-batch-3 Bool-expression surface.
    fn lower_condition_branch(
        &mut self,
        tokens: &[HirToken],
        range: TextRange,
        then_target: usize,
        else_target: usize,
    ) -> Result<(), CoreLowerError> {
        let tokens = strip_outer_parens(tokens);
        if let Some(index) = top_level_position(tokens, TokenKind::AmpAmp) {
            let left = &tokens[..index];
            let right = &tokens[index + 1..];
            for side in [left, right] {
                if top_level_position(side, TokenKind::AmpAmp).is_none()
                    && top_level_comparison(side).is_none()
                {
                    return unsupported(
                        "&& operand is not a comparison condition (RFC-0048 §3)",
                        range,
                    );
                }
            }
            let mid = self.new_block(range);
            self.lower_condition_branch(left, range, mid, else_target)?;
            self.set_current(mid);
            self.lower_condition_branch(right, range, then_target, else_target)?;
            return Ok(());
        }
        if let Some((position, kind)) = top_level_comparison(tokens) {
            return self.lower_comparison_branch(
                tokens,
                position,
                kind,
                range,
                then_target,
                else_target,
            );
        }
        let current = self.current.expect("current");
        let (condition, condition_ty) =
            self.builder
                .expression(tokens, None, &mut self.blocks[current].instructions)?;
        if condition_ty != Type::Bool {
            return unsupported("condition is not Bool", range);
        }
        self.seal_current(Terminator::Branch {
            condition,
            then_block: BlockId(u32::try_from(then_target).expect("block bound")),
            else_block: BlockId(u32::try_from(else_target).expect("block bound")),
        });
        Ok(())
    }

    /// RFC-0048 §3 (STEP-0328): one top-level comparison on two identical
    /// fixed-width operands, lowered through `EqualFixed`/`LessFixed` with
    /// branch inversion (`!=`, `<=`, `>=`) and operand swap (`>`, `<=`).
    /// No Boolean-negation operation exists or is added.
    fn lower_comparison_branch(
        &mut self,
        tokens: &[HirToken],
        position: usize,
        kind: TokenKind,
        range: TextRange,
        then_target: usize,
        else_target: usize,
    ) -> Result<(), CoreLowerError> {
        // Chained comparisons (`a < b < c`) stay refused in v0 (RFC-0048 §10).
        if top_level_comparison(&tokens[..position]).is_some()
            || top_level_comparison(&tokens[position + 1..]).is_some()
        {
            return unsupported("chained comparison", range);
        }
        let left_tokens = strip_outer_parens(&tokens[..position]);
        let right_tokens = strip_outer_parens(&tokens[position + 1..]);
        // Swap-form operators evaluate their source-left operand second, so
        // v0 restricts their operands to atoms and evaluates them in the
        // desugar's `b < a` order — the swap stays unobservable (RFC-0048 §3).
        let (first_tokens, second_tokens) = match kind {
            TokenKind::GreaterThan | TokenKind::LessEqual => {
                for side in [left_tokens, right_tokens] {
                    if !is_atom_operand_tokens(side) {
                        return unsupported(
                            "swap-form comparison operand is not an atom; evaluate it into a binding first or rewrite as `b < a` (E2025)",
                            range,
                        );
                    }
                }
                (right_tokens, left_tokens)
            }
            _ => (left_tokens, right_tokens),
        };
        let current = self.current.expect("current");
        let (first_value, first_ty) =
            self.builder
                .expression(first_tokens, None, &mut self.blocks[current].instructions)?;
        let (second_value, second_ty) =
            self.builder
                .expression(second_tokens, None, &mut self.blocks[current].instructions)?;
        if first_ty != second_ty || !matches!(first_ty, Type::I64 | Type::U64) {
            return unsupported("infix comparison condition operand types", range);
        }
        let (operation, inverted) = match kind {
            TokenKind::EqualEqual | TokenKind::BangEqual => (
                Operation::EqualFixed {
                    left: first_value,
                    right: second_value,
                },
                kind == TokenKind::BangEqual,
            ),
            _ => (
                Operation::LessFixed {
                    left: first_value,
                    right: second_value,
                },
                matches!(kind, TokenKind::LessEqual | TokenKind::GreaterEqual),
            ),
        };
        let condition = self.builder.emit(
            Type::Bool,
            operation,
            range,
            &mut self.blocks[current].instructions,
        );
        let (then_block, else_block) = if inverted {
            (else_target, then_target)
        } else {
            (then_target, else_target)
        };
        self.seal_current(Terminator::Branch {
            condition,
            then_block: BlockId(u32::try_from(then_block).expect("block bound")),
            else_block: BlockId(u32::try_from(else_block).expect("block bound")),
        });
        Ok(())
    }

    /// RFC-0049 (STEP-0329): `let x = if cond: <expr> else: <expr> end if`
    /// desugars to a fresh cell + one unconditional write per branch + the
    /// join read. Only the taken arm evaluates; both arms must unify to one
    /// type; the binding is inserted only after both arms so neither arm can
    /// read the cell. Returns the index after the region's `end`.
    fn lower_let_bound_if(
        &mut self,
        lines: &[Line],
        index: usize,
        end: usize,
    ) -> Result<usize, CoreLowerError> {
        let line = &lines[index];
        let depth = line.depth;
        let name = line.tokens.get(1).map_or("", |token| token.text.as_str());
        if name.is_empty() || self.builder.cells.contains_key(name) {
            return unsupported("cell redeclared", line.range);
        }
        let condition_tokens = strip_outer_parens(&line.tokens[4..line.tokens.len() - 1]);
        let close = find_region_close(lines, index + 1, end, depth, true, line.range)?;
        let Some(else_index) = close.else_index else {
            return unsupported("let-bound if requires else (E2027)", line.range);
        };
        let then_line = single_arm_expression(lines, index + 1, else_index, line.range)?;
        let else_line = single_arm_expression(lines, else_index + 1, close.end_index, line.range)?;
        self.ensure_current(line.range);
        let then_block = self.new_block(line.range);
        let else_block = self.new_block(line.range);
        let join = self.new_block(line.range);
        self.lower_condition_branch(condition_tokens, line.range, then_block, else_block)?;
        self.set_current(then_block);
        let (value, ty) = self.builder.expression(
            &then_line.tokens,
            None,
            &mut self.blocks[then_block].instructions,
        )?;
        let local = u32::try_from(self.builder.locals.len())
            .map_err(|_| unsupported_error("local limit", line.range))?;
        self.builder.locals.push(Local {
            name: name.to_owned(),
            ty: ty.clone(),
            range: source_range(then_line.range),
        });
        self.builder.emit(
            Type::Unit,
            Operation::WriteLocal { local, value },
            then_line.range,
            &mut self.blocks[then_block].instructions,
        );
        self.seal_current(Terminator::Jump(BlockId(
            u32::try_from(join).expect("block bound"),
        )));
        self.set_current(else_block);
        let (else_value, else_ty) = self.builder.expression(
            &else_line.tokens,
            None,
            &mut self.blocks[else_block].instructions,
        )?;
        if else_ty != ty {
            return unsupported("let-bound arm types differ", else_line.range);
        }
        self.builder.emit(
            Type::Unit,
            Operation::WriteLocal {
                local,
                value: else_value,
            },
            else_line.range,
            &mut self.blocks[else_block].instructions,
        );
        self.seal_current(Terminator::Jump(BlockId(
            u32::try_from(join).expect("block bound"),
        )));
        self.builder.cells.insert(name.to_owned(), (local, ty));
        self.set_current(join);
        Ok(close.end_index + 1)
    }

    /// RFC-0049 (STEP-0329): `let x = match subject: case p: <expr> … end
    /// match` — the statement match's arm machinery with single-expression
    /// arms writing the join cell. Payload bindings spill exactly as the
    /// statement match spills them; only the taken arm evaluates.
    #[allow(clippy::too_many_lines)]
    fn lower_let_bound_match(
        &mut self,
        lines: &[Line],
        index: usize,
        end: usize,
    ) -> Result<usize, CoreLowerError> {
        let line = &lines[index];
        let depth = line.depth;
        let name = line.tokens.get(1).map_or("", |token| token.text.as_str());
        if name.is_empty() || self.builder.cells.contains_key(name) {
            return unsupported("cell redeclared", line.range);
        }
        let subject_tokens = strip_outer_parens(&line.tokens[4..line.tokens.len() - 1]);
        self.ensure_current(line.range);
        let entry = self.current.expect("current");
        let expression_parts = split_top_level(subject_tokens, TokenKind::Comma);
        let mut values = Vec::new();
        let mut value_types = Vec::new();
        for expression in expression_parts {
            let (value, ty) =
                self.builder
                    .expression(expression, None, &mut self.blocks[entry].instructions)?;
            values.push(value);
            value_types.push(ty);
        }
        let mut arm_ranges = Vec::new();
        let mut cursor = index + 1;
        while cursor < end {
            let arm_line = &lines[cursor];
            if arm_line.depth == depth && arm_line.kind == LineKind::End {
                break;
            }
            if !(arm_line.depth == depth + 1 && arm_line.kind == LineKind::MatchArm) {
                return unsupported("let-bound match arm body", arm_line.range);
            }
            let mut body_end = cursor + 1;
            while body_end < end {
                let body_line = &lines[body_end];
                if body_line.depth == depth && body_line.kind == LineKind::End {
                    break;
                }
                if body_line.depth == depth + 1 && body_line.kind == LineKind::MatchArm {
                    break;
                }
                if body_line.depth <= depth {
                    return unsupported("let-bound match arm body", body_line.range);
                }
                body_end += 1;
            }
            arm_ranges.push((cursor, body_end));
            cursor = body_end;
        }
        if arm_ranges.is_empty() {
            return unsupported("empty match", line.range);
        }
        for (arm_index, body_end) in &arm_ranges {
            if *body_end != arm_index + 2 || lines[arm_index + 1].kind != LineKind::Expression {
                return unsupported(
                    "let-bound match arm must be exactly one expression statement (E2026)",
                    lines[*arm_index].range,
                );
            }
        }
        let binds_payload = arm_ranges.iter().any(|(arm_index, _)| {
            let arm_line = &lines[*arm_index];
            let pattern_tokens = strip_outer_parens(&arm_line.tokens[1..arm_line.tokens.len() - 1]);
            let patterns: Vec<_> = split_top_level(pattern_tokens, TokenKind::Comma)
                .into_iter()
                .map(parse_pattern)
                .collect();
            arm_has_payload_binding(&patterns)
        });
        let needs_spill = binds_payload
            && values
                .first()
                .is_some_and(|value| value.0 >= self.builder.parameter_count);
        let spill_cell = if needs_spill {
            let Some(subject_type) = value_types.first().cloned() else {
                return unsupported("match payload binding", line.range);
            };
            let name = format!("#match{}", self.builder.locals.len());
            let local = u32::try_from(self.builder.locals.len())
                .map_err(|_| unsupported_error("local limit", line.range))?;
            self.builder.locals.push(Local {
                name,
                ty: subject_type.clone(),
                range: source_range(line.range),
            });
            let value = values.first().copied().expect("match subject");
            self.builder.emit(
                Type::Unit,
                Operation::WriteLocal { local, value },
                line.range,
                &mut self.blocks[entry].instructions,
            );
            Some(local)
        } else {
            None
        };
        let join = self.new_block(line.range);
        let mut arms = Vec::new();
        let mut cell_local: Option<u32> = None;
        let mut cell_ty: Option<Type> = None;
        for (arm_index, _) in arm_ranges {
            let arm_line = &lines[arm_index];
            let arm_body = &lines[arm_index + 1];
            let pattern_tokens = strip_outer_parens(&arm_line.tokens[1..arm_line.tokens.len() - 1]);
            let patterns: Vec<_> = split_top_level(pattern_tokens, TokenKind::Comma)
                .into_iter()
                .map(parse_pattern)
                .collect();
            let payload_binding = scan_arm_payload_binding(
                &patterns,
                value_types.first(),
                self.builder.definitions,
                arm_line.range,
            )?;
            let arm_block = self.new_block(arm_line.range);
            arms.push(MatchArm {
                patterns,
                target: BlockId(u32::try_from(arm_block).expect("block bound")),
                range: source_range(arm_line.range),
            });
            self.set_current(arm_block);
            let arm_snapshot = self.builder.bindings.clone();
            if let Some(binding) = payload_binding {
                let base = if let Some(local) = spill_cell {
                    let Some(subject_type) = value_types.first().cloned() else {
                        return unsupported("match payload binding", arm_line.range);
                    };
                    self.builder.emit(
                        subject_type,
                        Operation::ReadLocal { local },
                        arm_line.range,
                        &mut self.blocks[arm_block].instructions,
                    )
                } else {
                    let Some(base) = values.first().copied() else {
                        return unsupported("match payload binding", arm_line.range);
                    };
                    if base.0 >= self.builder.parameter_count {
                        return unsupported("match payload binding", arm_line.range);
                    }
                    base
                };
                // RFC-0056 D1: same cell-per-bound-slot treatment as the
                // statement match (the Result arm is byte-identical legacy).
                let spill_binding = |this: &mut Self,
                                     binding: &str,
                                     payload_type: Type,
                                     base: ValueId,
                                     field: String| {
                    let payload = this.builder.emit(
                        payload_type.clone(),
                        Operation::Project { base, field },
                        arm_line.range,
                        &mut this.blocks[arm_block].instructions,
                    );
                    let cell_name = format!("#match{binding}");
                    let local = u32::try_from(this.builder.locals.len())
                        .map_err(|_| unsupported_error("local limit", arm_line.range))?;
                    this.builder.locals.push(Local {
                        name: cell_name,
                        ty: payload_type.clone(),
                        range: source_range(arm_line.range),
                    });
                    this.builder
                        .cells
                        .insert(binding.to_owned(), (local, payload_type.clone()));
                    this.builder.emit(
                        Type::Unit,
                        Operation::WriteLocal {
                            local,
                            value: payload,
                        },
                        arm_line.range,
                        &mut this.blocks[arm_block].instructions,
                    );
                    Ok::<(), CoreLowerError>(())
                };
                match binding {
                    PayloadBinding::Result { variant, binding } => {
                        let Some(Type::Result { ok, error }) = value_types.first() else {
                            return unsupported(
                                "match payload binding on non-Result",
                                arm_line.range,
                            );
                        };
                        let payload_type = if variant == "ok" {
                            (**ok).clone()
                        } else {
                            (**error).clone()
                        };
                        spill_binding(self, &binding, payload_type, base, variant)?;
                    }
                    PayloadBinding::Some { binding, inner } => {
                        spill_binding(self, &binding, inner.clone(), base, "some".into())?;
                    }
                    PayloadBinding::Enum {
                        case,
                        bindings,
                        payload_types,
                    } => {
                        for (index, bound) in bindings.iter().enumerate() {
                            let Some(binding) = bound else {
                                continue;
                            };
                            let field = if payload_types.len() == 1 {
                                case.clone()
                            } else {
                                format!("{case}.{index}")
                            };
                            spill_binding(
                                self,
                                binding,
                                payload_types[index].clone(),
                                base,
                                field,
                            )?;
                        }
                    }
                }
            }
            let (arm_value, arm_ty) = self.builder.expression(
                &arm_body.tokens,
                None,
                &mut self.blocks[arm_block].instructions,
            )?;
            let local = if let (Some(local), Some(expected)) = (&cell_local, &cell_ty) {
                if *expected != arm_ty {
                    return unsupported("let-bound arm types differ", arm_body.range);
                }
                *local
            } else {
                let local = u32::try_from(self.builder.locals.len())
                    .map_err(|_| unsupported_error("local limit", arm_body.range))?;
                self.builder.locals.push(Local {
                    name: name.to_owned(),
                    ty: arm_ty.clone(),
                    range: source_range(arm_body.range),
                });
                cell_local = Some(local);
                cell_ty = Some(arm_ty.clone());
                local
            };
            self.builder.emit(
                Type::Unit,
                Operation::WriteLocal {
                    local,
                    value: arm_value,
                },
                arm_body.range,
                &mut self.blocks[arm_block].instructions,
            );
            self.builder.bindings = arm_snapshot;
            self.seal_current(Terminator::Jump(BlockId(
                u32::try_from(join).expect("block bound"),
            )));
        }
        self.blocks[entry].terminator = Some(Terminator::Match { values, arms });
        if let (Some(local), Some(ty)) = (cell_local, cell_ty) {
            self.builder.cells.insert(name.to_owned(), (local, ty));
        }
        self.set_current(join);
        Ok(cursor + 1)
    }

    /// RFC-0046 D2: `let x = expr?` in the general CFG. The source Result
    /// spills into a cell; a `match` terminator routes ok (payload binds the
    /// `x` cell, control continues) and error (the `NumericError` payload is
    /// forwarded verbatim through the function's own Result and the block
    /// returns). There is no value-level unwrap operation: the error path is
    /// control flow, exactly the frozen `match` shape.
    #[allow(clippy::too_many_lines)]
    fn lower_propagating_let(
        &mut self,
        name: &str,
        expr_tokens: &[HirToken],
        range: TextRange,
    ) -> Result<(), CoreLowerError> {
        if self.using_resource.is_some() {
            return unsupported("? inside using scope", range);
        }
        if name.is_empty() || self.builder.cells.contains_key(name) {
            return unsupported("cell redeclared", range);
        }
        let entry = self.current.expect("current");
        let (source, source_ty) =
            self.builder
                .expression(expr_tokens, None, &mut self.blocks[entry].instructions)?;
        let Type::Result { ok, error } = source_ty.clone() else {
            return unsupported("? on non-Result", range);
        };
        if *error != Type::Named(crate::NUMERIC_ERROR_TYPE.to_owned()) {
            return unsupported("? on a non-NumericError Result", range);
        }
        let local = u32::try_from(self.builder.locals.len())
            .map_err(|_| unsupported_error("local limit", range))?;
        self.builder.locals.push(Local {
            name: format!("#letq{local}"),
            ty: source_ty.clone(),
            range: source_range(range),
        });
        self.builder.emit(
            Type::Unit,
            Operation::WriteLocal {
                local,
                value: source,
            },
            range,
            &mut self.blocks[entry].instructions,
        );
        let x_local = u32::try_from(self.builder.locals.len())
            .map_err(|_| unsupported_error("local limit", range))?;
        self.builder.locals.push(Local {
            name: name.to_owned(),
            ty: (*ok).clone(),
            range: source_range(range),
        });
        self.builder
            .cells
            .insert(name.to_owned(), (x_local, (*ok).clone()));
        let ok_block = self.new_block(range);
        let err_block = self.new_block(range);
        let continue_block = self.new_block(range);
        self.blocks[entry].terminator = Some(Terminator::Match {
            values: vec![source],
            arms: vec![
                MatchArm {
                    patterns: vec![Pattern::Variant {
                        name: "ok".to_owned(),
                        payload: Vec::new(),
                    }],
                    target: BlockId(u32::try_from(ok_block).expect("block bound")),
                    range: source_range(range),
                },
                MatchArm {
                    patterns: vec![Pattern::Variant {
                        name: "error".to_owned(),
                        payload: Vec::new(),
                    }],
                    target: BlockId(u32::try_from(err_block).expect("block bound")),
                    range: source_range(range),
                },
            ],
        });
        // ok arm: bind the payload and continue after the let.
        self.set_current(ok_block);
        let read = self.builder.emit(
            source_ty.clone(),
            Operation::ReadLocal { local },
            range,
            &mut self.blocks[ok_block].instructions,
        );
        let payload = self.builder.emit(
            (*ok).clone(),
            Operation::Project {
                base: read,
                field: "ok".to_owned(),
            },
            range,
            &mut self.blocks[ok_block].instructions,
        );
        self.builder.emit(
            Type::Unit,
            Operation::WriteLocal {
                local: x_local,
                value: payload,
            },
            range,
            &mut self.blocks[ok_block].instructions,
        );
        self.seal_current(Terminator::Jump(BlockId(
            u32::try_from(continue_block).expect("block bound"),
        )));
        // error arm: forward the source Result verbatim (tag, payload and
        // NumericError discriminant intact) and return. The check phase
        // freezes the source type to the function's own
        // `Result[T, NumericError]`, so the spilled cell IS the return
        // value — no re-encoding through the packed-Result payload
        // projection (the A6 fixed-width seam stays unexercised).
        self.set_current(err_block);
        let read = self.builder.emit(
            source_ty,
            Operation::ReadLocal { local },
            range,
            &mut self.blocks[err_block].instructions,
        );
        self.seal_current(Terminator::Return(Some(read)));
        self.set_current(continue_block);
        Ok(())
    }
}

#[allow(clippy::too_many_lines)]
pub(crate) fn lower_straight_line(
    declaration: &Declaration,
    builder: &mut FunctionBuilder<'_>,
    return_type: &Type,
    scope_plan: &TaskScopePlan,
) -> Result<Block, CoreLowerError> {
    let mut instructions = Vec::new();
    let mut terminator = None;
    let mut using_resource: Option<ValueId> = None;
    let mut metadata_lines = false;
    for (line_index, line) in declaration.lines.iter().enumerate().skip(1) {
        match line.kind {
            LineKind::Let => {
                let equal = position(&line.tokens, TokenKind::Equal)
                    .ok_or_else(|| unsupported_error("let without value", line.range))?;
                let name = line.tokens.get(1).map_or("", |token| token.text.as_str());
                let (value, ty) =
                    builder.expression(&line.tokens[equal + 1..], None, &mut instructions)?;
                builder.bindings.insert(name.to_owned(), (value, ty));
            }
            LineKind::Return => {
                metadata_lines = false;
                if *return_type == Type::Unit
                    && (line.tokens.len() == 1
                        || line.tokens.get(1).is_some_and(|token| token.text == "Unit"))
                {
                    if let Some(resource) = using_resource.take() {
                        builder.emit(
                            Type::Unit,
                            Operation::ResourceDrop(resource),
                            line.range,
                            &mut instructions,
                        );
                    }
                    terminator = Some(Terminator::Return(None));
                } else {
                    let (value, _) = builder.expression(
                        &line.tokens[1..],
                        Some(return_type),
                        &mut instructions,
                    )?;
                    if let Some(resource) = using_resource.take() {
                        builder.emit(
                            Type::Unit,
                            Operation::ResourceDrop(resource),
                            line.range,
                            &mut instructions,
                        );
                    }
                    terminator = Some(Terminator::Return(Some(value)));
                }
            }
            LineKind::Effects | LineKind::Capabilities => {
                metadata_lines = !line
                    .tokens
                    .iter()
                    .any(|token| token.kind == TokenKind::None);
            }
            // A task group opens an explicit scope region (RFC-0036 §5.2);
            // the region closes at its paired `end task` line, which the HIR
            // annotates with the `Task` token.
            LineKind::TaskGroup => {
                let scope = scope_plan
                    .opens
                    .get(&line_index)
                    .copied()
                    .expect("task group lines are planned");
                builder.emit(
                    Type::Unit,
                    Operation::TaskScopeOpen { scope },
                    line.range,
                    &mut instructions,
                );
                builder.scope_stack.push(scope);
            }
            LineKind::End => {
                if let Some(scope) = scope_plan.closes.get(&line_index).copied() {
                    builder.emit(
                        Type::Unit,
                        Operation::TaskScopeClose { scope },
                        line.range,
                        &mut instructions,
                    );
                    let popped = builder.scope_stack.pop();
                    debug_assert_eq!(popped, Some(scope));
                }
            }
            LineKind::DeclarationHeader | LineKind::FunctionSignature => {}
            LineKind::If
            | LineKind::Else
            | LineKind::While
            | LineKind::For
            | LineKind::Break
            | LineKind::Continue
            | LineKind::Set => return unsupported("nested if control flow", line.range),
            LineKind::Using => {
                let Some(name) = line.tokens.get(1) else {
                    return unsupported("using scope", line.range);
                };
                let Some((value, Type::OwnedResource(_))) = builder.bindings.get(&name.text) else {
                    return unsupported("using non-resource", line.range);
                };
                using_resource = Some(*value);
            }
            LineKind::Match | LineKind::MatchArm => {
                return unsupported("nested match", line.range);
            }
            LineKind::Expression if metadata_lines => {}
            LineKind::Expression => {
                let (_, ty) = builder.expression(&line.tokens, None, &mut instructions)?;
                if ty != Type::Unit {
                    return unsupported("non-Unit expression statement", line.range);
                }
            }
            LineKind::Field | LineKind::Invariant | LineKind::Variant => {
                return unsupported("non-function line", line.range);
            }
        }
    }
    let terminator = terminator.unwrap_or(Terminator::Unreachable);
    Ok(Block {
        id: BlockId(0),
        instructions,
        terminator,
        range: source_range(declaration.range),
    })
}
