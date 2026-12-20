// Generated: match_ir module of lower.rs split (pure move).

use super::{CoreLowerError, Definitions, FunctionBuilder, PayloadBinding};
use crate::{
    Block, BlockId, Local, MatchArm, Operation, Pattern, SourceRange, Terminator, Type, ValueId,
};
use sico_hir::{Declaration, HirToken, Line, LineKind};
use sico_lexer::TokenKind;
use sico_source::TextRange;

/// Whether an arm's single pattern carries a payload binding (RFC-0056 D1:
/// any single-pattern variant binding, not just ok/error). Drives the
/// subject-spill decision for computed subjects; byte-identical to the
/// ok/error-only heuristic on legacy programs.
pub(crate) fn arm_has_payload_binding(patterns: &[Pattern]) -> bool {
    patterns.len() == 1
        && matches!(&patterns[0], Pattern::Variant { .. })
        && pattern_binds(&patterns[0])
}

/// Scans one arm's patterns and resolves its payload binding, if any.
/// Refusal identities follow the frozen STEP-0629 probe table.
pub(crate) fn scan_arm_payload_binding(
    patterns: &[Pattern],
    subject: Option<&Type>,
    definitions: &Definitions,
    range: TextRange,
) -> Result<Option<PayloadBinding>, CoreLowerError> {
    let mut payload_binding = None;
    for pattern in patterns {
        if !pattern_binds(pattern) {
            continue;
        }
        let Pattern::Variant { name, payload } = pattern else {
            return unsupported("match payload binding", range);
        };
        if payload
            .iter()
            .any(|slot| matches!(slot, Pattern::Variant { .. }))
        {
            return unsupported("nested match pattern", range);
        }
        // A binding arm stands alone: no tuple/multi-pattern arm carries a
        // payload binding (same rule the ok/error path has today).
        if patterns.len() != 1 || payload_binding.is_some() {
            return unsupported("match payload binding", range);
        }
        payload_binding = Some(resolve_payload_binding(
            name,
            payload,
            subject,
            definitions,
            range,
        )?);
    }
    Ok(payload_binding)
}

/// Resolves one binding match pattern against the match subject type.
/// Refusal identities follow the frozen STEP-0629 probe table.
fn resolve_payload_binding(
    name: &str,
    payload: &[Pattern],
    subject: Option<&Type>,
    definitions: &Definitions,
    range: TextRange,
) -> Result<PayloadBinding, CoreLowerError> {
    let mut bindings = Vec::with_capacity(payload.len());
    for slot in payload {
        match slot {
            Pattern::Binding(binding) => bindings.push(Some(binding.clone())),
            Pattern::Wildcard => bindings.push(None),
            _ => return unsupported("match payload binding", range),
        }
    }
    match subject {
        Some(Type::Result { .. }) if name == "ok" || name == "error" => {
            // Legacy shape: exactly one bound slot (`ok(x)`/`error(x)`).
            if payload.len() != 1 {
                return unsupported("match payload binding", range);
            }
            let Some(binding) = bindings[0].clone() else {
                return unsupported("match payload binding", range);
            };
            Ok(PayloadBinding::Result {
                variant: name.to_owned(),
                binding,
            })
        }
        Some(Type::Option(inner)) if name == "some" => {
            // RFC-0056 D4: `case some(x)` binds the single Option payload;
            // `case none` never binds (payload-less).
            if payload.len() != 1 {
                return unsupported("match payload binding", range);
            }
            let Some(binding) = bindings[0].clone() else {
                return unsupported("match payload binding", range);
            };
            Ok(PayloadBinding::Some {
                binding,
                inner: inner.as_ref().clone(),
            })
        }
        Some(Type::Named(enum_name)) => {
            // The pattern must be fully qualified with the subject's type
            // name (`case Notice.Message(t)` over a `Notice` subject).
            let Some((enum_part, case)) = name.rsplit_once('.') else {
                return unsupported("match payload binding on non-Result", range);
            };
            if enum_part != enum_name {
                return unsupported("match payload binding on non-Result", range);
            }
            let key = (enum_name.clone(), case.to_owned());
            let Some(payload_types) = definitions.variant_payloads.get(&key) else {
                return unsupported("match payload binding", range);
            };
            if payload_types.len() != bindings.len() {
                return unsupported("match payload binding arity", range);
            }
            Ok(PayloadBinding::Enum {
                case: case.to_owned(),
                bindings,
                payload_types: payload_types.clone(),
            })
        }
        _ => unsupported("match payload binding on non-Result", range),
    }
}

#[allow(clippy::too_many_lines)]
pub(crate) fn lower_match(
    declaration: &Declaration,
    match_index: usize,
    builder: &mut FunctionBuilder<'_>,
    return_type: &Type,
) -> Result<Vec<Block>, CoreLowerError> {
    if declaration.lines[1..match_index]
        .iter()
        .any(|line| !matches!(line.kind, LineKind::Effects | LineKind::Capabilities))
    {
        return unsupported("pre-match statements", declaration.lines[match_index].range);
    }
    let match_line = &declaration.lines[match_index];
    let expressions = strip_outer_parens(&match_line.tokens[1..match_line.tokens.len() - 1]);
    let expression_parts = split_top_level(expressions, TokenKind::Comma);
    let mut entry_instructions = Vec::new();
    let mut values = Vec::new();
    let mut value_types = Vec::new();
    for expression in expression_parts {
        let (value, ty) = builder.expression(expression, None, &mut entry_instructions)?;
        values.push(value);
        value_types.push(ty);
    }

    // STEP-0137: a computed match subject with payload-binding arms spills
    // into a cell; the WriteLocal must be emitted into the entry block
    // BEFORE any arm instructions allocate value ids (the verifier requires
    // canonical id order across the whole function).
    let mut spill = None;
    {
        let binds_payload = declaration.lines[match_index + 1..]
            .iter()
            .take_while(|line| line.kind != LineKind::End)
            .any(|line| {
                if line.kind != LineKind::MatchArm {
                    return false;
                }
                let pattern_tokens = strip_outer_parens(&line.tokens[1..line.tokens.len() - 1]);
                let patterns: Vec<_> = split_top_level(pattern_tokens, TokenKind::Comma)
                    .into_iter()
                    .map(parse_pattern)
                    .collect();
                arm_has_payload_binding(&patterns)
            });
        let subject_computed = values
            .first()
            .is_some_and(|value| value.0 >= builder.parameter_count);
        if binds_payload && subject_computed {
            let Some(subject_type) = value_types.first().cloned() else {
                return unsupported(
                    "match payload binding",
                    declaration.lines[match_index].range,
                );
            };
            let name = format!("#match{}", builder.locals.len());
            let local = u32::try_from(builder.locals.len()).map_err(|_| {
                unsupported_error("local limit", declaration.lines[match_index].range)
            })?;
            builder.locals.push(Local {
                name,
                ty: subject_type,
                range: source_range(declaration.lines[match_index].range),
            });
            let subject = values.first().copied().expect("match subject");
            builder.emit(
                Type::Unit,
                Operation::WriteLocal {
                    local,
                    value: subject,
                },
                declaration.lines[match_index].range,
                &mut entry_instructions,
            );
            spill = Some(local);
        }
    }

    let mut blocks = Vec::new();
    let mut arms = Vec::new();
    let mut cursor = match_index + 1;
    while cursor < declaration.lines.len() {
        let line = &declaration.lines[cursor];
        if line.kind == LineKind::End {
            break;
        }
        if line.kind != LineKind::MatchArm {
            return unsupported("match arm body", line.range);
        }
        let pattern_tokens = strip_outer_parens(&line.tokens[1..line.tokens.len() - 1]);
        let patterns: Vec<_> = split_top_level(pattern_tokens, TokenKind::Comma)
            .into_iter()
            .map(parse_pattern)
            .collect();
        // `case ok(x)` / `case error(x)` bind the variant payload through a
        // Project instruction; RFC-0056 D1 extends the same lowering to
        // declared payload enums (`case Notice.Message(t)`, multi-slot
        // `case Pair(a, b)`). Nested patterns stay refused in v0 (the
        // semantics layer expands non-binding nested arms as a cross
        // product, STEP-0629 p4b; binding+nested needs its own ruling).
        let payload_binding = scan_arm_payload_binding(
            &patterns,
            value_types.first(),
            builder.definitions,
            line.range,
        )?;
        cursor += 1;
        let Some(body) = declaration.lines.get(cursor) else {
            return unsupported("empty match arm", line.range);
        };
        if body.kind != LineKind::Return {
            return unsupported("non-return match arm", body.range);
        }
        let mut instructions = Vec::new();
        // Enum-arm bindings are arm-scoped: they enter `builder.bindings` for
        // the arm body and are withdrawn afterwards, so a later arm cannot
        // observe them. The legacy Result path intentionally keeps its
        // pre-RFC-0056 behavior (no withdrawal) to stay byte-identical on
        // frozen fixtures.
        let mut withdraw: Option<std::collections::BTreeMap<String, (ValueId, Type)>> = None;
        if let Some(binding) = &payload_binding {
            // Legacy shape: exactly one match subject carried the binding
            // arms (a tuple subject failed the old `[base]` destructure with
            // "match payload binding on non-Result"; keep that identity).
            if values.len() != 1 {
                return unsupported("match payload binding on non-Result", line.range);
            }
            // IR values are block-scoped: a match subject that is a function
            // parameter stays visible inside the arm block; a computed
            // subject reads the entry-block spill cell (allocated before the
            // arm loop so value ids stay canonical; STEP-0137).
            let base = if values[0].0 >= builder.parameter_count {
                let Some(local) = spill else {
                    return unsupported("match payload binding", line.range);
                };
                builder.emit(
                    value_types.first().expect("match subject").clone(),
                    Operation::ReadLocal { local },
                    line.range,
                    &mut instructions,
                )
            } else {
                values[0]
            };
            match binding {
                PayloadBinding::Result { variant, binding } => {
                    let Some(Type::Result { ok, error }) = value_types.first() else {
                        return unsupported("match payload binding on non-Result", line.range);
                    };
                    let payload_type = match variant.as_str() {
                        "ok" => ok.as_ref().clone(),
                        _ => error.as_ref().clone(),
                    };
                    let value = builder.emit(
                        payload_type.clone(),
                        Operation::Project {
                            base,
                            field: variant.clone(),
                        },
                        line.range,
                        &mut instructions,
                    );
                    builder
                        .bindings
                        .insert(binding.clone(), (value, payload_type));
                }
                PayloadBinding::Some { binding, inner } => {
                    // Like the Enum arm, the binding is arm-scoped.
                    withdraw = Some(builder.bindings.clone());
                    let value = builder.emit(
                        inner.clone(),
                        Operation::Project {
                            base,
                            field: "some".into(),
                        },
                        line.range,
                        &mut instructions,
                    );
                    builder
                        .bindings
                        .insert(binding.clone(), (value, inner.clone()));
                }
                PayloadBinding::Enum {
                    case,
                    bindings,
                    payload_types,
                } => {
                    withdraw = Some(builder.bindings.clone());
                    for (index, bound) in bindings.iter().enumerate() {
                        let Some(name) = bound else {
                            continue;
                        };
                        // RFC-0056 D3: arity-1 payloads project by case name
                        // (the `"ok"` precedent); arity-N uses `"<case>.<i>"`.
                        let field = if payload_types.len() == 1 {
                            case.clone()
                        } else {
                            format!("{case}.{index}")
                        };
                        let payload_type = payload_types[index].clone();
                        let value = builder.emit(
                            payload_type.clone(),
                            Operation::Project { base, field },
                            line.range,
                            &mut instructions,
                        );
                        builder.bindings.insert(name.clone(), (value, payload_type));
                    }
                }
            }
        }
        let (value, _) =
            builder.expression(&body.tokens[1..], Some(return_type), &mut instructions)?;
        if let Some(saved) = withdraw {
            builder.bindings = saved;
        }
        let target = BlockId(u32::try_from(blocks.len() + 1).expect("source limits bound blocks"));
        arms.push(MatchArm {
            patterns,
            target,
            range: source_range(line.range),
        });
        blocks.push(Block {
            id: target,
            instructions,
            terminator: Terminator::Return(Some(value)),
            range: source_range(TextRange::new(line.range.start(), body.range.end())),
        });
        cursor += 1;
    }
    let entry = Block {
        id: BlockId(0),
        instructions: entry_instructions,
        terminator: Terminator::Match { values, arms },
        range: source_range(match_line.range),
    };
    blocks.insert(0, entry);
    Ok(blocks)
}

pub(crate) fn lower_revision_if(
    declaration: &Declaration,
    if_index: usize,
    builder: &mut FunctionBuilder<'_>,
    return_type: &Type,
) -> Result<Option<Vec<Block>>, CoreLowerError> {
    if declaration.lines[1..if_index].iter().any(|line| {
        !matches!(
            line.kind,
            LineKind::Effects | LineKind::Capabilities | LineKind::Expression
        )
    }) {
        return unsupported("pre-if statements", declaration.lines[if_index].range);
    }
    let if_line = &declaration.lines[if_index];
    let condition_tokens = &if_line.tokens[1..if_line.tokens.len() - 1];
    let Some(equal) = top_level_position(condition_tokens, TokenKind::EqualEqual) else {
        // Not an equality guard at all: fall back to the general CFG.
        return Ok(None);
    };
    let mut entry_instructions = Vec::new();
    let (left, left_type) =
        builder.expression(&condition_tokens[..equal], None, &mut entry_instructions)?;
    let (right, right_type) = builder.expression(
        &condition_tokens[equal + 1..],
        None,
        &mut entry_instructions,
    )?;
    if left_type != right_type || !matches!(left_type, Type::Named(ref name) if name == "Revision")
    {
        // RFC-0044: non-Revision equality (e.g. bare-integer comparisons)
        // routes to the general CFG, which lowers EqualFixed directly.
        return Ok(None);
    }
    let condition = builder.emit(
        Type::Bool,
        Operation::RevisionCheck {
            value: left,
            expected: right,
        },
        token_range(condition_tokens),
        &mut entry_instructions,
    );
    let Some(then_line) = declaration.lines.get(if_index + 1) else {
        return unsupported("empty revision branch", if_line.range);
    };
    if then_line.kind != LineKind::Return {
        return unsupported("non-return revision branch", then_line.range);
    }
    let end_index = declaration
        .lines
        .iter()
        .enumerate()
        .skip(if_index + 2)
        .find_map(|(index, line)| (line.kind == LineKind::End).then_some(index))
        .ok_or_else(|| unsupported_error("unterminated revision branch", if_line.range))?;
    let Some(else_line) = declaration.lines.get(end_index + 1) else {
        return unsupported("missing revision fallback", if_line.range);
    };
    if else_line.kind != LineKind::Return {
        return unsupported("non-return revision fallback", else_line.range);
    }
    let mut then_instructions = Vec::new();
    let then_value = builder
        .expression(
            &then_line.tokens[1..],
            Some(return_type),
            &mut then_instructions,
        )?
        .0;
    let mut else_instructions = Vec::new();
    let else_value = builder
        .expression(
            &else_line.tokens[1..],
            Some(return_type),
            &mut else_instructions,
        )?
        .0;
    Ok(Some(vec![
        Block {
            id: BlockId(0),
            instructions: entry_instructions,
            terminator: Terminator::Branch {
                condition,
                then_block: BlockId(1),
                else_block: BlockId(2),
            },
            range: source_range(if_line.range),
        },
        Block {
            id: BlockId(1),
            instructions: then_instructions,
            terminator: Terminator::Return(Some(then_value)),
            range: source_range(then_line.range),
        },
        Block {
            id: BlockId(2),
            instructions: else_instructions,
            terminator: Terminator::Return(Some(else_value)),
            range: source_range(else_line.range),
        },
    ]))
}

pub(crate) fn parse_pattern(tokens: &[HirToken]) -> Pattern {
    let tokens = strip_outer_parens(tokens);
    if tokens.len() == 1 {
        return match tokens[0].kind {
            TokenKind::Ignore | TokenKind::Underscore => Pattern::Wildcard,
            TokenKind::True => Pattern::Bool(true),
            TokenKind::False => Pattern::Bool(false),
            TokenKind::OkKeyword => Pattern::Variant {
                name: "ok".into(),
                payload: Vec::new(),
            },
            // RFC-0056 D4: bare `none` is the payload-less Option case.
            TokenKind::None => Pattern::Variant {
                name: "none".into(),
                payload: Vec::new(),
            },
            _ => Pattern::Binding(tokens[0].text.clone()),
        };
    }
    if let Some(open) = top_level_call_open(tokens) {
        let name = join_path(&tokens[..open]);
        let payload = split_top_level(&tokens[open + 1..tokens.len() - 1], TokenKind::Comma)
            .into_iter()
            .map(parse_pattern)
            .collect();
        return Pattern::Variant { name, payload };
    }
    Pattern::Variant {
        name: join_path(tokens),
        payload: Vec::new(),
    }
}

fn pattern_binds(pattern: &Pattern) -> bool {
    match pattern {
        Pattern::Binding(_) => true,
        Pattern::Variant { payload, .. } => payload.iter().any(pattern_binds),
        Pattern::Wildcard | Pattern::Bool(_) => false,
    }
}

pub(crate) fn split_top_level(tokens: &[HirToken], separator: TokenKind) -> Vec<&[HirToken]> {
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut depth = 0_i32;
    let mut start = 0;
    let mut result = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket => depth += 1,
            TokenKind::RightParen | TokenKind::RightBracket => depth -= 1,
            _ if depth == 0 && token.kind == separator => {
                result.push(&tokens[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    result.push(&tokens[start..]);
    result
}

pub(crate) fn strip_outer_parens(mut tokens: &[HirToken]) -> &[HirToken] {
    while tokens.len() >= 2
        && tokens[0].kind == TokenKind::LeftParen
        && matching_close(tokens, 0) == Some(tokens.len() - 1)
    {
        tokens = &tokens[1..tokens.len() - 1];
    }
    tokens
}

pub(crate) fn matching_close(tokens: &[HirToken], open: usize) -> Option<usize> {
    let (left, right) = match tokens.get(open)?.kind {
        TokenKind::LeftParen => (TokenKind::LeftParen, TokenKind::RightParen),
        TokenKind::LeftBracket => (TokenKind::LeftBracket, TokenKind::RightBracket),
        _ => return None,
    };
    let mut depth = 0_i32;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        if token.kind == left {
            depth += 1;
        } else if token.kind == right {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

pub(crate) fn top_level_position(tokens: &[HirToken], kind: TokenKind) -> Option<usize> {
    let mut depth = 0_i32;
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket => depth += 1,
            TokenKind::RightParen | TokenKind::RightBracket => depth -= 1,
            _ if depth == 0 && token.kind == kind => return Some(index),
            _ => {}
        }
    }
    None
}

/// RFC-0048 (STEP-0328): the frozen batch-3 comparison surface, `==` kept
/// alongside the new operators so `&&` conjoins and swap desugars can route
/// through the shared comparison lowering.
const BATCH3_COMPARISON_KINDS: &[TokenKind] = &[
    TokenKind::EqualEqual,
    TokenKind::LessEqual,
    TokenKind::LessThan,
    TokenKind::GreaterThan,
    TokenKind::GreaterEqual,
    TokenKind::BangEqual,
];

/// RFC-0049 (STEP-0329): whether a `let` line opens one of the two
/// let-bound block forms. Detection is positional — `let`, name, `=`,
/// `if`/`match`, … trailing `:` — so no other `let` line qualifies.
pub(crate) fn is_let_bound_block_header(tokens: &[HirToken]) -> bool {
    tokens.len() >= 5
        && tokens
            .last()
            .is_some_and(|token| token.kind == TokenKind::Colon)
        && tokens
            .get(3)
            .is_some_and(|token| matches!(token.kind, TokenKind::If | TokenKind::Match))
}

/// RFC-0049 §3 (STEP-0329): a let-bound arm body is exactly one expression
/// statement — no `return`, no `set`, no nested blocks, no multi-statement
/// arms (E2026 at check; the named build refusal here).
pub(crate) fn single_arm_expression(
    lines: &[Line],
    start: usize,
    end: usize,
    region_range: TextRange,
) -> Result<&Line, CoreLowerError> {
    if end != start + 1 {
        return unsupported(
            "let-bound arm must be exactly one expression statement (E2026)",
            region_range,
        );
    }
    let line = &lines[start];
    if line.kind != LineKind::Expression {
        return unsupported(
            "let-bound arm must be exactly one expression statement (E2026)",
            line.range,
        );
    }
    Ok(line)
}

/// Earliest top-level comparison operator in the token slice, if any.
pub(crate) fn top_level_comparison(tokens: &[HirToken]) -> Option<(usize, TokenKind)> {
    let mut best: Option<(usize, TokenKind)> = None;
    for kind in BATCH3_COMPARISON_KINDS {
        if let Some(position) = top_level_position(tokens, *kind) {
            best = match best {
                Some((existing, _)) if existing <= position => best,
                _ => Some((position, *kind)),
            };
        }
    }
    best
}

/// RFC-0048 (STEP-0328): whether a condition carries a batch-3 shape — a
/// top-level `&&`, or a comparison beyond bare RFC-0044 equality (which
/// keeps its frozen byte-exact path).
pub(crate) fn batch3_condition_surface(tokens: &[HirToken]) -> bool {
    top_level_position(tokens, TokenKind::AmpAmp).is_some()
        || BATCH3_COMPARISON_KINDS
            .iter()
            .filter(|kind| **kind != TokenKind::EqualEqual)
            .any(|kind| top_level_position(tokens, *kind).is_some())
}

/// RFC-0048 §3 atom surface (build-side mirror of the E2025 check rule):
/// integer/string/bool literals, identifier bindings, and field-access
/// chains rooted at an identifier or literal; paren-wrapped atoms stay
/// atoms.
pub(crate) fn is_atom_operand_tokens(tokens: &[HirToken]) -> bool {
    let tokens = strip_outer_parens(tokens);
    if tokens.len() == 1 {
        return matches!(
            tokens[0].kind,
            TokenKind::Integer
                | TokenKind::String
                | TokenKind::True
                | TokenKind::False
                | TokenKind::Identifier
        );
    }
    if tokens.len() >= 3 && tokens.len() % 2 == 1 {
        let rooted = matches!(
            tokens[0].kind,
            TokenKind::Identifier | TokenKind::Integer | TokenKind::String
        );
        let chain = tokens[1..]
            .chunks(2)
            .all(|pair| pair[0].kind == TokenKind::Dot && pair[1].kind == TokenKind::Identifier);
        return rooted && chain;
    }
    false
}

pub(crate) fn top_level_call_open(tokens: &[HirToken]) -> Option<usize> {
    let mut depth = 0_i32;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::LeftParen {
            if depth == 0 && matching_close(tokens, index) == Some(tokens.len() - 1) {
                return Some(index);
            }
            depth += 1;
        } else if token.kind == TokenKind::RightParen {
            depth -= 1;
        }
    }
    None
}

pub(crate) fn argument_value(tokens: &[HirToken]) -> &[HirToken] {
    named_argument(tokens).map_or(tokens, |_| {
        let colon = position(tokens, TokenKind::Colon).expect("named argument has colon");
        &tokens[colon + 1..]
    })
}

pub(crate) fn named_argument(tokens: &[HirToken]) -> Option<&str> {
    (tokens.len() >= 3 && tokens[1].kind == TokenKind::Colon).then(|| tokens[0].text.as_str())
}

pub(crate) fn position(tokens: &[HirToken], kind: TokenKind) -> Option<usize> {
    tokens.iter().position(|token| token.kind == kind)
}

pub(crate) fn join_path(tokens: &[HirToken]) -> String {
    tokens.iter().map(|token| token.text.as_str()).collect()
}

pub(crate) fn token_range(tokens: &[HirToken]) -> TextRange {
    match (tokens.first(), tokens.last()) {
        (Some(first), Some(last)) => TextRange::new(first.range.start(), last.range.end()),
        _ => TextRange::empty(0.into()),
    }
}

pub(crate) fn source_range(range: TextRange) -> SourceRange {
    SourceRange::from_text_range(range)
}

pub(crate) fn unquote(text: &str) -> String {
    let body = text
        .strip_prefix('\"')
        .and_then(|text| text.strip_suffix('\"'))
        .unwrap_or(text);
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        #[allow(
            clippy::match_same_arms,
            reason = "an escaped backslash and a trailing lone backslash both keep one backslash"
        )]
        match chars.next() {
            Some('\"') => out.push('\"'),
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

pub(crate) fn unsupported<T>(
    feature: impl Into<String>,
    range: TextRange,
) -> Result<T, CoreLowerError> {
    Err(unsupported_error(feature, range))
}

pub(crate) fn unsupported_error(feature: impl Into<String>, range: TextRange) -> CoreLowerError {
    CoreLowerError::Unsupported {
        feature: feature.into(),
        range: source_range(range),
    }
}
