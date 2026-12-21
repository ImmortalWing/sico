// Generated: expr module of lower.rs split (pure move).

use super::match_ir::{
    argument_value, join_path, matching_close, named_argument, position, source_range,
    split_top_level, strip_outer_parens, token_range, top_level_call_open, top_level_position,
    unquote, unsupported, unsupported_error,
};
use super::{CoreLowerError, FunctionBuilder, GeneralLowering, TaskScopePlan};
use crate::{
    Block, BlockId, ConstructField, Instruction, MatchArm, Operation, SourceRange, Terminator,
    Type, ValueId,
};
use sico_hir::{Declaration, HirToken, LineKind};
use sico_lexer::TokenKind;
use sico_source::TextRange;
use std::collections::BTreeMap;

/// Canonical collection element spelling for one executable IR type.
pub(crate) fn collection_element_spelling(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::String => Some("Text"),
        Type::Bytes => Some("Bytes"),
        Type::Bool => Some("Bool"),
        Type::I64 => Some("I64"),
        Type::U64 => Some("U64"),
        _ => None,
    }
}

/// Collection registry element for one IR type (typed refusal when the
/// type is outside the closed element set).
pub(crate) fn collection_element_of(ty: &Type) -> Result<crate::CollectionElement, CoreLowerError> {
    match ty {
        Type::String => Ok(crate::CollectionElement::Text),
        Type::Bytes => Ok(crate::CollectionElement::Bytes),
        Type::Bool => Ok(crate::CollectionElement::Bool),
        Type::I64 => Ok(crate::CollectionElement::I64),
        Type::U64 => Ok(crate::CollectionElement::U64),
        _ => Err(unsupported_error(
            "collection element type",
            TextRange::default(),
        )),
    }
}

/// Lowers one function body through the general structured CFG path.
pub(crate) fn lower_general(
    declaration: &Declaration,
    builder: &mut FunctionBuilder<'_>,
    return_type: &Type,
    scope_plan: &TaskScopePlan,
) -> Result<Vec<Block>, CoreLowerError> {
    let mut lowering = GeneralLowering {
        builder,
        blocks: Vec::new(),
        current: None,
        loop_stack: Vec::new(),
        return_type,
        scope_plan,
        metadata: false,
        using_resource: None,
        nested: 0,
        next_creation: 0,
        emission_seq: 0,
    };
    let entry = lowering.new_block(declaration.range);
    lowering.set_current(entry);
    lowering.run(&declaration.lines, 1, declaration.lines.len())?;
    lowering.seal_current(Terminator::Unreachable);
    // Materialize blocks in first-emission order so instruction results stay
    // sequential per block (the verifier's canonical-id rule), then remap
    // every terminator reference from creation ids to final ids.
    // Stamped (emitted-into) blocks first in emission order; never-emitted
    // blocks (empty joins/else arms) trail in creation order. The entry —
    // stamped first — therefore stays at index 0.
    lowering.blocks.sort_by_key(|block| {
        (
            block.became_current.is_none(),
            block.became_current.unwrap_or(0),
            block.creation,
        )
    });
    let mut id_map = BTreeMap::<usize, usize>::new();
    for (index, block) in lowering.blocks.iter().enumerate() {
        id_map.insert(block.creation, index);
    }
    let remap = |id: BlockId| -> BlockId {
        let creation = id.0 as usize;
        let target = id_map.get(&creation).copied().unwrap_or(creation);
        BlockId(u32::try_from(target).expect("block bound"))
    };
    let blocks = lowering
        .blocks
        .iter()
        .enumerate()
        .map(|(index, pending)| {
            let terminator = pending
                .terminator
                .as_ref()
                .map(|terminator| match terminator {
                    Terminator::Jump(target) => Terminator::Jump(remap(*target)),
                    Terminator::Branch {
                        condition,
                        then_block,
                        else_block,
                    } => Terminator::Branch {
                        condition: *condition,
                        then_block: remap(*then_block),
                        else_block: remap(*else_block),
                    },
                    Terminator::Match { values, arms } => Terminator::Match {
                        values: values.clone(),
                        arms: arms
                            .iter()
                            .map(|arm| MatchArm {
                                patterns: arm.patterns.clone(),
                                target: remap(arm.target),
                                range: arm.range,
                            })
                            .collect(),
                    },
                    other => other.clone(),
                });
            Block {
                id: BlockId(u32::try_from(index).expect("block bound")),
                instructions: pending.instructions.clone(),
                terminator: terminator.unwrap_or(Terminator::Unreachable),
                range: source_range(pending.range),
            }
        })
        .collect();
    let entry_id = remap(BlockId(u32::try_from(entry).expect("block bound")));
    debug_assert_eq!(entry_id, BlockId(0));
    Ok(blocks)
}

impl FunctionBuilder<'_> {
    #[allow(clippy::too_many_lines)]
    pub(crate) fn expression(
        &mut self,
        tokens: &[HirToken],
        expected: Option<&Type>,
        output: &mut Vec<Instruction>,
    ) -> Result<(ValueId, Type), CoreLowerError> {
        let tokens = strip_outer_parens(tokens);
        if tokens
            .first()
            .is_some_and(|token| token.kind == TokenKind::Spawn)
        {
            // RFC-0036 §5.2: spawn is an eager structured creation inside
            // the innermost open task scope, producing a `Task[T]` handle.
            return self.spawn(&tokens[1..], token_range(tokens), output);
        }
        if tokens
            .first()
            .is_some_and(|token| token.kind == TokenKind::Await)
        {
            // RFC-0036 §5.2: await consumes a `Task[T]`/`Future[T]` handle
            // and yields `T`; awaiting anything else (the `collect_tasks`
            // result surface) stays the sequential identity.
            let (value, ty) = self.expression(&tokens[1..], expected, output)?;
            return match ty {
                Type::Task(inner) | Type::Future(inner) => {
                    let awaited = self.emit(
                        inner.as_ref().clone(),
                        Operation::Await(value),
                        token_range(tokens),
                        output,
                    );
                    Ok((awaited, inner.as_ref().clone()))
                }
                _ => Ok((value, ty)),
            };
        }
        // RFC-0046 D2: a trailing `?` is only valid in a let binding, where
        // the line-level desugar (`lower_propagating_let`) turns it into the
        // match/return shape before expressions are built. Any other position
        // is a typed refusal (the check phase diagnoses it first).
        if tokens
            .last()
            .is_some_and(|token| token.kind == TokenKind::QuestionMark)
        {
            return unsupported("? outside a let binding", token_range(tokens));
        }
        if tokens
            .first()
            .is_some_and(|token| token.kind == TokenKind::Try)
        {
            let (source, source_type) = self.expression(&tokens[1..], None, output)?;
            let Type::Result { ok, .. } = source_type else {
                return unsupported("try on non-Result", token_range(tokens));
            };
            let ty = *ok;
            let value = self.emit(
                ty.clone(),
                Operation::Try(source),
                token_range(tokens),
                output,
            );
            return Ok((value, ty));
        }
        // RFC-0048 (STEP-0328): `&&` is only a condition-position operator;
        // in a value position it is the named build-channel refusal the RFC
        // §7 records, never a Boolean value.
        if top_level_position(tokens, TokenKind::AmpAmp).is_some() {
            return unsupported("&& outside a condition position", token_range(tokens));
        }
        if let Some(index) = top_level_position(tokens, TokenKind::Plus) {
            let (left, _) = self.expression(&tokens[..index], Some(&Type::Int), output)?;
            let (right, _) = self.expression(&tokens[index + 1..], Some(&Type::Int), output)?;
            let value = self.emit(
                Type::Int,
                Operation::AddInt { left, right },
                token_range(tokens),
                output,
            );
            return Ok((value, Type::Int));
        }
        if tokens.len() == 1 {
            let token = &tokens[0];
            return match token.kind {
                TokenKind::Integer => {
                    let value = self.emit(
                        Type::Int,
                        Operation::ConstInt(token.text.clone()),
                        token.range,
                        output,
                    );
                    Ok((value, Type::Int))
                }
                TokenKind::String => {
                    let value = self.emit(
                        Type::String,
                        Operation::ConstString(unquote(&token.text)),
                        token.range,
                        output,
                    );
                    Ok((value, Type::String))
                }
                TokenKind::True | TokenKind::False => {
                    let value = self.emit(
                        Type::Bool,
                        Operation::ConstBool(token.kind == TokenKind::True),
                        token.range,
                        output,
                    );
                    Ok((value, Type::Bool))
                }
                // RFC-0056 D4: bare `none` lowers to the payload-less
                // Option variant; the expected type must be a concrete
                // `Option[T]` (the `unconstrained ok` precedent).
                TokenKind::None => {
                    let Some(Type::Option(_)) = expected else {
                        return Err(unsupported_error("unconstrained none", token.range));
                    };
                    let ty = expected.expect("checked above").clone();
                    let value = self.emit(
                        ty.clone(),
                        Operation::Variant {
                            name: "none".into(),
                            payload: Vec::new(),
                        },
                        token.range,
                        output,
                    );
                    Ok((value, ty))
                }
                TokenKind::Identifier => self.resolve_name(&token.text, token.range, output),
                _ => Err(unsupported_error("atomic expression", token.range)),
            };
        }
        // M92: unary minus on an integer literal is the negative `Int`
        // constant. `I64.literal(-N)`/`U64.literal(-N)` already lower through
        // the fixed-literal path; this closes the bare `-5` check/build
        // divergence (the checker folds it to a negative `Int`, the lowerer
        // previously refused it as `unsupported core expression`). Canonicalize
        // from the parsed value: `canonical_integer` rejects a leading zero
        // except the literal "0", so raw text would emit invalid IR (`-0` ->
        // "0", `-007` -> "-7"). The checker refuses magnitudes outside i64
        // before lowering, so the parse here always succeeds for what reaches
        // this arm; the fallback is a clean error rather than invalid IR.
        if let [minus, integer] = tokens
            && minus.kind == TokenKind::Minus
            && integer.kind == TokenKind::Integer
        {
            let canonical = integer
                .text
                .parse::<i128>()
                .ok()
                .and_then(i128::checked_neg)
                .map(|value| value.to_string());
            let Some(constant) = canonical else {
                return Err(unsupported_error(
                    "integer literal outside the i64 range",
                    token_range(tokens),
                ));
            };
            let value = self.emit(
                Type::Int,
                Operation::ConstInt(constant),
                token_range(tokens),
                output,
            );
            return Ok((value, Type::Int));
        }
        if let Some(open) = top_level_call_open(tokens) {
            return self.call(tokens, open, expected, output);
        }
        if tokens.len() >= 3 && tokens.len() % 2 == 1 && tokens[1].kind == TokenKind::Dot {
            let joined = format!("{}.{}", tokens[0].text, tokens[2].text);
            if tokens.len() == 3
                && let Some(ty) = self.definitions.variants.get(&joined).cloned()
            {
                let value = self.emit(
                    ty.clone(),
                    Operation::Variant {
                        name: joined,
                        payload: Vec::new(),
                    },
                    token_range(tokens),
                    output,
                );
                return Ok((value, ty));
            }
            // RFC-0047 EC-1 (STEP-0272): dot access chains
            // (`seg.b.x`) lower as iterated field projections; every
            // intermediate base must be a named record with the field.
            if self.cells.contains_key(&tokens[0].text)
                || self.bindings.contains_key(&tokens[0].text)
            {
                let (mut base, mut base_type) =
                    self.resolve_name(&tokens[0].text, tokens[0].range, output)?;
                let mut index = 1;
                while index < tokens.len() {
                    if tokens[index].kind != TokenKind::Dot
                        || tokens
                            .get(index + 1)
                            .is_none_or(|t| t.kind != TokenKind::Identifier)
                    {
                        return unsupported("field projection", token_range(tokens));
                    }
                    let field = tokens[index + 1].text.clone();
                    let Type::Named(record) = base_type else {
                        return unsupported("field projection", token_range(tokens));
                    };
                    let Some(ty) = self
                        .definitions
                        .fields
                        .get(&(record, field.clone()))
                        .cloned()
                    else {
                        return unsupported("unknown field projection", token_range(tokens));
                    };
                    base = self.emit(
                        ty.clone(),
                        Operation::Project {
                            base,
                            field: field.clone(),
                        },
                        token_range(&tokens[index..index + 2]),
                        output,
                    );
                    base_type = ty;
                    index += 2;
                }
                return Ok((base, base_type));
            }
        }
        Err(unsupported_error("core expression", token_range(tokens)))
    }

    #[allow(clippy::too_many_lines)]
    /// Lowers `spawn f(args)`: `f` must be a known async function (so its IR
    /// signature returns `Future[T]`), arguments evaluate in RFC-0009 order,
    /// and the resulting `Task[T]` handle belongs to the innermost open
    /// task scope (RFC-0036 §3).
    fn spawn(
        &mut self,
        tokens: &[HirToken],
        range: TextRange,
        output: &mut Vec<Instruction>,
    ) -> Result<(ValueId, Type), CoreLowerError> {
        let Some(open) = top_level_call_open(tokens) else {
            return unsupported("spawn target", range);
        };
        let callee = join_path(&tokens[..open]);
        let Some(signature) = self.definitions.functions.get(&callee) else {
            return unsupported(format!("spawn target {callee}"), range);
        };
        if !signature.async_function {
            return unsupported(format!("spawn of non-async function {callee}"), range);
        }
        let Type::Future(inner) = &signature.return_type else {
            return unsupported(format!("spawn target {callee}"), range);
        };
        let arguments = split_top_level(&tokens[open + 1..tokens.len() - 1], TokenKind::Comma);
        if arguments.len() != signature.parameters.len() {
            return unsupported("spawn arity", range);
        }
        let mut values = Vec::new();
        for (argument, (_, ty, _)) in arguments.iter().zip(&signature.parameters) {
            values.push(
                self.expression(argument_value(argument), Some(ty), output)?
                    .0,
            );
        }
        let Some(&scope) = self.scope_stack.last() else {
            // Semantic analysis rejects detached spawns with E5104 first.
            return unsupported("detached spawn", range);
        };
        let ty = Type::Task(inner.clone());
        let value = self.emit(
            ty.clone(),
            Operation::Spawn {
                scope,
                callee: signature.id,
                arguments: values,
            },
            range,
            output,
        );
        self.spawn_scopes.insert(value, scope);
        Ok((value, ty))
    }

    /// Lowers `collect_tasks([handles], order: input)`: the list literal
    /// becomes a positional `Construct` of `Task[T]` handles and the collect
    /// consumes it in creation order, yielding `List[T]` (RFC-0036 §4).
    fn collect_tasks(
        &mut self,
        arguments: &[&[HirToken]],
        expected: Option<&Type>,
        range: TextRange,
        output: &mut Vec<Instruction>,
    ) -> Result<(ValueId, Type), CoreLowerError> {
        let [tasks_argument, order_argument] = arguments else {
            return unsupported("collect_tasks arity", range);
        };
        let order_ok = named_argument(order_argument) == Some("order")
            && matches!(
                argument_value(order_argument),
                [token] if token.kind == TokenKind::Identifier && token.text == "input"
            );
        if !order_ok {
            return unsupported("collect_tasks order", range);
        }
        let list = strip_outer_parens(tasks_argument);
        if list.len() < 2
            || list[0].kind != TokenKind::LeftBracket
            || matching_close(list, 0) != Some(list.len() - 1)
        {
            return unsupported("collect_tasks list literal", range);
        }
        let elements = split_top_level(&list[1..list.len() - 1], TokenKind::Comma);
        let mut inner: Option<Type> = None;
        let mut fields = Vec::with_capacity(elements.len());
        let mut owner: Option<u32> = None;
        for (index, element) in elements.iter().enumerate() {
            let (value, ty) = self.expression(element, None, output)?;
            let Type::Task(element_inner) = ty else {
                return unsupported("collect_tasks element", range);
            };
            match &inner {
                None => inner = Some(element_inner.as_ref().clone()),
                Some(existing) if *existing == *element_inner => {}
                Some(_) => return unsupported("mixed collect_tasks elements", range),
            }
            match (owner, self.spawn_scopes.get(&value).copied()) {
                (None, Some(scope)) => owner = Some(scope),
                (Some(existing), Some(scope)) if existing == scope => {}
                // Handles from different scopes never mix (RFC-0036 §5.3);
                // an untracked handle means it crossed a scope boundary.
                _ => return unsupported("collect_tasks scope mismatch", range),
            }
            fields.push(ConstructField {
                name: index.to_string(),
                value,
            });
        }
        let inner = match (inner, expected) {
            (Some(inner), _) => inner,
            // An empty list takes its element type from the expected
            // `List[T]` result type (RFC-0036 §4: empty collect is legal).
            (None, Some(Type::List(element))) => element.as_ref().clone(),
            (None, _) => return unsupported("unconstrained empty collect_tasks", range),
        };
        let scope = match owner {
            Some(scope) => scope,
            None => match self.scope_stack.last() {
                Some(&scope) => scope,
                None => return unsupported("detached collect_tasks", range),
            },
        };
        let tasks = self.emit(
            Type::List(Box::new(Type::Task(Box::new(inner.clone())))),
            Operation::Construct {
                name: String::new(),
                fields,
            },
            range,
            output,
        );
        let ty = Type::List(Box::new(inner));
        let value = self.emit(
            ty.clone(),
            Operation::TaskCollect { scope, tasks },
            range,
            output,
        );
        Ok((value, ty))
    }

    #[allow(clippy::too_many_lines)]
    fn call(
        &mut self,
        tokens: &[HirToken],
        open: usize,
        expected: Option<&Type>,
        output: &mut Vec<Instruction>,
    ) -> Result<(ValueId, Type), CoreLowerError> {
        let callee = join_path(&tokens[..open]);
        let arguments = split_top_level(&tokens[open + 1..tokens.len() - 1], TokenKind::Comma);
        if callee == "collect_tasks" {
            return self.collect_tasks(&arguments, expected, token_range(tokens), output);
        }
        if matches!(callee.as_str(), "I64.literal" | "U64.literal") {
            let [argument] = arguments.as_slice() else {
                return unsupported("fixed literal arity", token_range(tokens));
            };
            let literal = strip_outer_parens(argument_value(argument));
            let (text, range) = match literal {
                [token] if token.kind == TokenKind::Integer => (token.text.clone(), token.range),
                [minus, token]
                    if minus.kind == TokenKind::Minus && token.kind == TokenKind::Integer =>
                {
                    (format!("-{}", token.text), token_range(literal))
                }
                _ => return unsupported("non-literal fixed conversion", token_range(tokens)),
            };
            return if callee.starts_with("I64") {
                let parsed = text
                    .parse::<i64>()
                    .map_err(|_| unsupported_error("I64 literal outside range", range))?;
                let value = self.emit(Type::I64, Operation::ConstI64(parsed), range, output);
                Ok((value, Type::I64))
            } else {
                let parsed = text
                    .parse::<u64>()
                    .map_err(|_| unsupported_error("U64 literal outside range", range))?;
                let value = self.emit(Type::U64, Operation::ConstU64(parsed), range, output);
                Ok((value, Type::U64))
            };
        }
        if let Some((target, operation)) = callee.split_once('.')
            && matches!(target, "I64" | "U64")
            && matches!(
                operation,
                "checked_add"
                    | "checked_sub"
                    | "checked_mul"
                    | "checked_div"
                    | "equal"
                    | "less_than"
                    | "bit_and"
                    | "bit_or"
                    | "bit_xor"
                    | "shl"
                    | "shr"
            )
        {
            let [left, right] = arguments.as_slice() else {
                return unsupported("fixed intrinsic arity", token_range(tokens));
            };
            let fixed = if target == "I64" {
                Type::I64
            } else {
                Type::U64
            };
            let left = self
                .expression(argument_value(left), Some(&fixed), output)?
                .0;
            let right = self
                .expression(argument_value(right), Some(&fixed), output)?
                .0;
            let (ty, operation) = match operation {
                "checked_add" => (
                    checked_fixed_result(fixed.clone()),
                    Operation::CheckedAdd { left, right },
                ),
                "checked_sub" => (
                    checked_fixed_result(fixed.clone()),
                    Operation::CheckedSub { left, right },
                ),
                "checked_mul" => (
                    checked_fixed_result(fixed.clone()),
                    Operation::CheckedMul { left, right },
                ),
                "checked_div" => (
                    checked_fixed_result(fixed.clone()),
                    Operation::CheckedDiv { left, right },
                ),
                "equal" => (Type::Bool, Operation::EqualFixed { left, right }),
                "less_than" => (Type::Bool, Operation::LessFixed { left, right }),
                // Bit operations are infallible and stay in the operand type
                // (STEP-0132). Shift amounts share the operand type; wasm
                // masks counts to [0, 63].
                "bit_and" => (fixed.clone(), Operation::BitAnd { left, right }),
                "bit_or" => (fixed.clone(), Operation::BitOr { left, right }),
                "bit_xor" => (fixed.clone(), Operation::BitXor { left, right }),
                "shl" => (
                    fixed.clone(),
                    Operation::Shl {
                        value: left,
                        amount: right,
                    },
                ),
                "shr" => (
                    fixed.clone(),
                    Operation::Shr {
                        value: left,
                        amount: right,
                    },
                ),
                _ => unreachable!("matched fixed intrinsic above"),
            };
            let value = self.emit(ty.clone(), operation, token_range(tokens), output);
            return Ok((value, ty));
        }
        if callee.starts_with("sico.")
            && let Some((parameters, result)) = crate::intrinsic_signature(&callee)
        {
            if parameters.len() != arguments.len() {
                return unsupported("stdlib intrinsic arity", token_range(tokens));
            }
            let mut values = Vec::with_capacity(arguments.len());
            for (argument, parameter) in arguments.iter().zip(&parameters) {
                values.push(
                    self.expression(argument_value(argument), Some(parameter), output)?
                        .0,
                );
            }
            let value = self.emit(
                result.clone(),
                Operation::Intrinsic {
                    name: callee,
                    arguments: values,
                },
                token_range(tokens),
                output,
            );
            return Ok((value, result));
        }
        if let Some(package) = self.definitions.package_functions.get(&callee) {
            if package.parameters.len() != arguments.len() {
                return unsupported("package call arity", token_range(tokens));
            }
            let mut values = Vec::with_capacity(arguments.len());
            for (argument, parameter) in arguments.iter().zip(&package.parameters) {
                values.push(
                    self.expression(argument_value(argument), Some(parameter), output)?
                        .0,
                );
            }
            let ty = package.result.clone();
            let value = self.emit(
                ty.clone(),
                Operation::Intrinsic {
                    name: package.import_name.clone(),
                    arguments: values,
                },
                token_range(tokens),
                output,
            );
            return Ok((value, ty));
        }
        if let Some(signature) = self.definitions.functions.get(&callee) {
            if arguments.len() != signature.parameters.len() {
                return unsupported("call arity", token_range(tokens));
            }
            let mut values = Vec::new();
            for (argument, (_, ty, _)) in arguments.iter().zip(&signature.parameters) {
                values.push(
                    self.expression(argument_value(argument), Some(ty), output)?
                        .0,
                );
            }
            let ty = signature.return_type.clone();
            let value = self.emit(
                ty.clone(),
                Operation::Call {
                    function: signature.id,
                    arguments: values,
                },
                token_range(tokens),
                output,
            );
            return Ok((value, ty));
        }
        if callee == "Float64.from_int" {
            let [argument] = arguments.as_slice() else {
                return unsupported("Float64.from_int arity", token_range(tokens));
            };
            let argument = self
                .expression(argument_value(argument), Some(&Type::Int), output)?
                .0;
            let value = self.emit(
                Type::Float64,
                Operation::Intrinsic {
                    name: callee,
                    arguments: vec![argument],
                },
                token_range(tokens),
                output,
            );
            return Ok((value, Type::Float64));
        }
        if tokens[..open].len() == 3 && tokens[1].kind == TokenKind::Dot {
            let receiver_name = &tokens[0].text;
            let method = &tokens[2].text;
            let receiver = if let Some((index, ty)) = self.cells.get(receiver_name).cloned() {
                Some((
                    self.emit(
                        ty.clone(),
                        Operation::ReadLocal { local: index },
                        tokens[0].range,
                        output,
                    ),
                    ty,
                ))
            } else {
                self.bindings.get(receiver_name).cloned()
            };
            if let Some((receiver, receiver_type)) = receiver {
                let owner = match &receiver_type {
                    Type::Capability(name) | Type::OwnedResource(name) => name.clone(),
                    _ => String::new(),
                };
                if let Some(signature) = self
                    .definitions
                    .methods
                    .get(&(owner.clone(), method.clone()))
                    .cloned()
                {
                    if arguments.len() != signature.parameters.len() {
                        return unsupported("method call arity", token_range(tokens));
                    }
                    let mut values = Vec::new();
                    for (argument, ty) in arguments.iter().zip(&signature.parameters) {
                        values.push(
                            self.expression(argument_value(argument), Some(ty), output)?
                                .0,
                        );
                    }
                    match receiver_type {
                        Type::Capability(_) => {
                            values.insert(0, receiver);
                            let ty = signature.return_type;
                            let effect = self
                                .declared_effects
                                .iter()
                                .find(|effect| effect.starts_with(&format!("{receiver_name}.")))
                                .cloned()
                                .unwrap_or(callee);
                            let value = self.emit(
                                ty.clone(),
                                Operation::EffectCall {
                                    effect,
                                    arguments: values,
                                },
                                token_range(tokens),
                                output,
                            );
                            return Ok((value, ty));
                        }
                        Type::OwnedResource(_) if method == "close" => {
                            let value = self.emit(
                                Type::Unit,
                                Operation::ResourceDrop(receiver),
                                token_range(tokens),
                                output,
                            );
                            return Ok((value, Type::Unit));
                        }
                        Type::OwnedResource(name) => {
                            let borrowed_type = Type::BorrowedResource(name);
                            let borrowed = self.emit(
                                borrowed_type,
                                Operation::ResourceBorrow(receiver),
                                token_range(tokens),
                                output,
                            );
                            let ty = signature.return_type;
                            let value = self.emit(
                                ty.clone(),
                                Operation::ResourceCall {
                                    resource: borrowed,
                                    method: format!("{owner}.{method}"),
                                    arguments: values,
                                },
                                token_range(tokens),
                                output,
                            );
                            return Ok((value, ty));
                        }
                        _ => {}
                    }
                }
            }
        }
        if callee == "ok" {
            let Some(Type::Result { ok, .. }) = expected else {
                return unsupported("unconstrained ok", token_range(tokens));
            };
            let ty = expected.expect("checked above").clone();
            if matches!(ok.as_ref(), Type::Unit) && arguments.is_empty() {
                let value = self.emit(
                    ty.clone(),
                    Operation::Variant {
                        name: "ok".into(),
                        payload: Vec::new(),
                    },
                    token_range(tokens),
                    output,
                );
                return Ok((value, ty));
            }
            let [argument] = arguments.as_slice() else {
                return unsupported("ok arity", token_range(tokens));
            };
            let argument = self
                .expression(argument_value(argument), Some(ok), output)?
                .0;
            let value = self.emit(
                ty.clone(),
                Operation::Variant {
                    name: "ok".into(),
                    payload: vec![argument],
                },
                token_range(tokens),
                output,
            );
            return Ok((value, ty));
        }
        if callee == "some" {
            // RFC-0056 D4: `some(x)` mirrors `ok(x)` — the expected type
            // must be a concrete `Option[T]` (the `unconstrained ok`
            // precedent).
            let Some(Type::Option(inner)) = expected else {
                return unsupported("unconstrained some", token_range(tokens));
            };
            let [argument] = arguments.as_slice() else {
                return unsupported("some arity", token_range(tokens));
            };
            let argument = self
                .expression(argument_value(argument), Some(inner), output)?
                .0;
            let ty = expected.expect("checked above").clone();
            let value = self.emit(
                ty.clone(),
                Operation::Variant {
                    name: "some".into(),
                    payload: vec![argument],
                },
                token_range(tokens),
                output,
            );
            return Ok((value, ty));
        }
        if callee == "error" {
            let Some(Type::Result { error, .. }) = expected else {
                return unsupported("unconstrained error", token_range(tokens));
            };
            let [argument] = arguments.as_slice() else {
                return unsupported("error arity", token_range(tokens));
            };
            let argument = self
                .expression(argument_value(argument), Some(error), output)?
                .0;
            let ty = expected.expect("checked above").clone();
            let value = self.emit(
                ty.clone(),
                Operation::Variant {
                    name: "error".into(),
                    payload: vec![argument],
                },
                token_range(tokens),
                output,
            );
            return Ok((value, ty));
        }
        if let Some(ty) = self.definitions.constructors.get(&callee).cloned() {
            let mut values = Vec::new();
            for (index, argument) in arguments.into_iter().enumerate() {
                let field =
                    named_argument(argument).map_or_else(|| format!("#{index}"), str::to_owned);
                let expected_field = named_argument(argument).and_then(|field| {
                    self.definitions
                        .fields
                        .get(&(callee.clone(), field.to_owned()))
                });
                values.push(ConstructField {
                    name: field,
                    value: self
                        .expression(argument_value(argument), expected_field, output)?
                        .0,
                });
            }
            let value = self.emit(
                ty.clone(),
                Operation::Construct {
                    name: callee,
                    fields: values,
                },
                token_range(tokens),
                output,
            );
            return Ok((value, ty));
        }
        if let Some(ty) = self.definitions.variants.get(&callee).cloned() {
            let mut payload = Vec::new();
            for argument in arguments {
                payload.push(self.expression(argument_value(argument), None, output)?.0);
            }
            let value = self.emit(
                ty.clone(),
                Operation::Variant {
                    name: callee,
                    payload,
                },
                token_range(tokens),
                output,
            );
            return Ok((value, ty));
        }
        Err(unsupported_error(
            format!("call target {callee}"),
            token_range(tokens),
        ))
    }

    /// Resolves one name: a mutable cell reads through `ReadLocal`, any
    /// other binding is its SSA value.
    fn resolve_name(
        &mut self,
        name: &str,
        range: TextRange,
        output: &mut Vec<Instruction>,
    ) -> Result<(ValueId, Type), CoreLowerError> {
        if let Some((index, ty)) = self.cells.get(name).cloned() {
            let value = self.emit(
                ty.clone(),
                Operation::ReadLocal { local: index },
                range,
                output,
            );
            return Ok((value, ty));
        }
        self.bindings
            .get(name)
            .cloned()
            .ok_or_else(|| unsupported_error(format!("unresolved value {name}"), range))
    }

    pub(crate) fn emit(
        &mut self,
        ty: Type,
        operation: Operation,
        range: TextRange,
        output: &mut Vec<Instruction>,
    ) -> ValueId {
        let result = ValueId(self.next_value);
        self.next_value = self
            .next_value
            .checked_add(1)
            .expect("source limits bound value ids");
        output.push(Instruction {
            result,
            ty,
            operation,
            range: source_range(range),
        });
        result
    }
}

pub(crate) fn parse_signature(tokens: &[HirToken]) -> (Vec<(String, Type, SourceRange)>, Type) {
    let open = position(tokens, TokenKind::LeftParen).expect("parser guarantees function params");
    let close = matching_close(tokens, open).expect("parser balances params");
    let parameters = split_top_level(&tokens[open + 1..close], TokenKind::Comma)
        .into_iter()
        .filter(|tokens| !tokens.is_empty())
        .map(|tokens| {
            let colon = position(tokens, TokenKind::Colon).expect("parser guarantees param type");
            (
                tokens[0].text.clone(),
                parse_type(&tokens[colon + 1..]),
                source_range(tokens[0].range),
            )
        })
        .collect();
    let returns = position(tokens, TokenKind::Returns).expect("parser guarantees return type");
    let end = tokens
        .iter()
        .enumerate()
        .skip(returns + 1)
        .find_map(|(index, token)| (token.kind == TokenKind::Colon).then_some(index))
        .unwrap_or(tokens.len());
    (parameters, parse_type(&tokens[returns + 1..end]))
}

pub(crate) fn method_name(tokens: &[HirToken]) -> String {
    let function = position(tokens, TokenKind::Function).expect("method signature has function");
    tokens[function + 1].text.clone()
}

pub(crate) fn parse_method_parameters(tokens: &[HirToken]) -> Vec<Type> {
    let open = position(tokens, TokenKind::LeftParen).expect("method signature has params");
    let close = matching_close(tokens, open).expect("parser balances method params");
    split_top_level(&tokens[open + 1..close], TokenKind::Comma)
        .into_iter()
        .filter(|parameter| {
            !parameter.is_empty()
                && !parameter
                    .iter()
                    .any(|token| token.kind == TokenKind::SelfKeyword)
        })
        .filter_map(|parameter| {
            position(parameter, TokenKind::Colon).map(|colon| parse_type(&parameter[colon + 1..]))
        })
        .collect()
}

pub(crate) fn parse_return_type(tokens: &[HirToken]) -> Type {
    let returns = position(tokens, TokenKind::Returns).expect("signature has return type");
    let end = tokens
        .iter()
        .enumerate()
        .skip(returns + 1)
        .find_map(|(index, token)| (token.kind == TokenKind::Colon).then_some(index))
        .unwrap_or(tokens.len());
    parse_type(&tokens[returns + 1..end])
}

pub(crate) fn parse_type(tokens: &[HirToken]) -> Type {
    let Some(first) = tokens.first() else {
        return Type::Unit;
    };
    let name = first.text.as_str();
    let arguments = if tokens
        .get(1)
        .is_some_and(|token| token.kind == TokenKind::LeftBracket)
    {
        split_top_level(&tokens[2..tokens.len() - 1], TokenKind::Comma)
            .into_iter()
            .map(parse_type)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    match name {
        "Unit" => Type::Unit,
        "Bool" => Type::Bool,
        "Int" => Type::Int,
        "I64" => Type::I64,
        "U64" => Type::U64,
        "Float64" => Type::Float64,
        "Text" => Type::String,
        "Bytes" => Type::Bytes,
        "List" if arguments.len() == 1 => Type::List(Box::new(arguments[0].clone())),
        "Map" if arguments.len() == 2 => Type::Map {
            key: Box::new(arguments[0].clone()),
            value: Box::new(arguments[1].clone()),
        },
        "Set" if arguments.len() == 1 => Type::Set(Box::new(arguments[0].clone())),
        "Option" if arguments.len() == 1 => Type::Option(Box::new(arguments[0].clone())),
        "Result" if arguments.len() == 2 => Type::Result {
            ok: Box::new(arguments[0].clone()),
            error: Box::new(arguments[1].clone()),
        },
        "Task" if arguments.len() == 1 => Type::Task(Box::new(arguments[0].clone())),
        "Future" if arguments.len() == 1 => Type::Future(Box::new(arguments[0].clone())),
        "Stream" if !arguments.is_empty() => Type::Stream(Box::new(arguments[0].clone())),
        _ => Type::Named(name.to_owned()),
    }
}

fn checked_fixed_result(fixed: Type) -> Type {
    Type::Result {
        ok: Box::new(fixed),
        error: Box::new(Type::Named(crate::NUMERIC_ERROR_TYPE.to_owned())),
    }
}

pub(crate) fn parse_effects(declaration: &Declaration) -> Result<Vec<String>, CoreLowerError> {
    let mut effects = Vec::new();
    let mut collecting = false;
    for line in &declaration.lines {
        if line.kind == LineKind::Effects {
            collecting = true;
            let tail = &line.tokens[2..];
            if tail.iter().any(|token| token.kind == TokenKind::None) {
                collecting = false;
            } else if !tail.is_empty() {
                effects.push(join_path(tail));
                collecting = false;
            }
            continue;
        }
        if collecting {
            if line.kind == LineKind::Capabilities {
                collecting = false;
            } else if line.kind == LineKind::Expression {
                effects.push(join_path(&line.tokens));
            } else {
                return unsupported("effect declaration", line.range);
            }
        }
    }
    Ok(effects)
}
