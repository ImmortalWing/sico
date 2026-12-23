//! Statement and expression checks over the built model.

use std::collections::{BTreeMap, BTreeSet};

use sico_hir::{HirId, HirToken, Line, LineKind};
use sico_lexer::TokenKind;
use sico_source::TextRange;

use super::diagnostics::{
    DiagnosticArgument, FactId, MAX_SEMANTIC_DIAGNOSTICS, SemanticDiagnostic, SemanticFact,
    SemanticFactKind,
};
use super::types::{
    Argument, FieldDefinition, FunctionDefinition, ImportedFunction, Invariant, Model, Type,
    TypeDefinition, Value, VariantDefinition,
};

struct ActiveMatchScope {
    depth: u16,
    scrutinee: Option<Type>,
    bindings: Vec<(String, Option<Type>)>,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn analyze_function(
    function: &FunctionDefinition,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
    // M101 rework (P3-1): the annotation shape-refusal names the annotation
    // source verbatim, so the checker needs the source text to slice the exact
    // token span (a token-text join would drop inter-token whitespace).
    source_text: &str,
) {
    check_boundary_semantics(function, diagnostics, facts);
    check_resource_async_stream(function, model, diagnostics, facts);
    check_revision_contracts(function, model, diagnostics, facts);
    let mut locals: BTreeMap<String, Type> = function
        .parameters
        .iter()
        .map(|parameter| (parameter.name.clone(), parameter.ty.clone()))
        .collect();
    let spawned: BTreeSet<String> = function
        .body
        .iter()
        .filter(|line| {
            line.kind == LineKind::Let
                && line
                    .tokens
                    .get(3)
                    .is_some_and(|token| token.kind == TokenKind::Spawn)
        })
        .map(|line| line.tokens[1].text.clone())
        .collect();
    // M14 STEP-0130 scoped walk: names bound inside a while/if/match region
    // are removed when the region closes (mirrors the general lowering).
    // Each entry tracks the region's close index and the names bound inside.
    let mut open_scopes: Vec<(usize, Vec<String>)> = Vec::new();
    // Close indices of open `while` regions, for break/continue validation.
    let mut open_loops: Vec<usize> = Vec::new();
    let region_closes = region_close_map(&function.body);
    // RFC-0059: for-loop bindings are loop-scoped (RFC-0046 §3 D1). The
    // build channel drops a for binding's cell at `end for`
    // (`sico-ir::lower` `cells.remove(binding)`); the check channel must
    // mirror it or a binding read after the loop passes `check` but is
    // refused by `build`. Each active name keeps the locals value it
    // shadowed so closing a loop can restore an outer binding instead of
    // confusing a later same-name binding with the escaped one.
    let open_to_close: BTreeMap<usize, usize> = region_closes
        .iter()
        .map(|(end_index, open_index)| (*open_index, *end_index))
        .collect();
    let mut for_binding_closes: BTreeMap<usize, String> = BTreeMap::new();
    let mut active_for_bindings: BTreeMap<String, Vec<Option<Type>>> = BTreeMap::new();
    let mut escaped_for_bindings: BTreeSet<String> = BTreeSet::new();
    // RFC-0049 (STEP-0329): let-bound bindings keyed by their region's
    // `end` line — they become visible only after the region joins.
    let mut pending_let_binds: BTreeMap<usize, (String, Type)> = BTreeMap::new();
    let mut active_matches: Vec<ActiveMatchScope> = Vec::new();
    for (line_index, line) in function.body.iter().enumerate() {
        open_scopes.retain(|(close_index, _)| *close_index > line_index);
        open_loops.retain(|close_index| *close_index > line_index);
        match line.kind {
            LineKind::While | LineKind::If => {
                let condition_tokens = &line.tokens[1..line.tokens.len().saturating_sub(1)];
                // RFC-0048 (STEP-0328): the swap-form comparison operators
                // carry the check-time atom-operand rule (E2025); every other
                // new-operator refusal stays on the build channel per the
                // RFC §7 channel split.
                check_condition_atoms(condition_tokens, diagnostics);
                let condition =
                    infer_expression(condition_tokens, &locals, model, diagnostics, false);
                require_type(&Type::named("Bool"), &condition, diagnostics);
            }
            LineKind::For => {
                // RFC-0046 (STEP-0175): the executable iterable set is
                // `List[Text|I64|U64]` values plus `Map[K,V]`/`Set[K]`
                // (iterating first-insertion key order); the loop variable
                // binds the element/key type until the region closes.
                let in_position = line
                    .tokens
                    .iter()
                    .position(|token| token.kind == TokenKind::In);
                let Some(in_position) = in_position else {
                    continue;
                };
                let subject = infer_expression(
                    &line.tokens[in_position + 1..line.tokens.len().saturating_sub(1)],
                    &locals,
                    model,
                    diagnostics,
                    false,
                );
                let executable_element = |ty: &Type| {
                    matches!(
                        ty,
                        Type::Named(name) if matches!(name.as_str(), "Text" | "I64" | "U64")
                    ) || matches!(
                        ty,
                        Type::Named(name)
                            if matches!(
                                model.types.get(name),
                                Some(TypeDefinition::Record { fields, .. })
                                    if fields.values().all(|field| matches!(&field.ty, Type::Named(n) if n == "I64" || n == "U64"))
                            ) || is_pinned_fs_dir_list_record(model, name)
                    )
                };
                let binding_ty = match &subject.ty {
                    Type::Generic { name, arguments }
                        if name == "List"
                            && arguments.len() == 1
                            && executable_element(&arguments[0]) =>
                    {
                        arguments[0].clone()
                    }
                    Type::Generic { name, arguments }
                        if name == "Map"
                            && arguments.len() == 2
                            && matches!(&arguments[0], Type::Named(key) if key == "Text") =>
                    {
                        arguments[0].clone()
                    }
                    Type::Generic { name, arguments }
                        if name == "Set"
                            && arguments.len() == 1
                            && matches!(&arguments[0], Type::Named(key) if key == "Text") =>
                    {
                        arguments[0].clone()
                    }
                    _ => {
                        push_diagnostic(
                            diagnostics,
                            "E2001",
                            "TYPE_MISMATCH",
                            "for-loop subject must be an executable iterable (List[Text|I64|U64], List[record] with I64/U64 fields, Map, Set)".to_owned(),
                            [],
                            subject.range,
                        );
                        continue;
                    }
                };
                if let Some(name) = line.tokens.get(1) {
                    let shadowed = active_for_bindings.entry(name.text.clone()).or_default();
                    if shadowed.is_empty() {
                        escaped_for_bindings.remove(&name.text);
                    }
                    shadowed.push(locals.get(&name.text).cloned());
                    locals.insert(name.text.clone(), binding_ty);
                    // RFC-0059: remember which `end for` drops this binding.
                    if let Some(close_index) = open_to_close.get(&line_index) {
                        for_binding_closes.insert(*close_index, name.text.clone());
                    }
                    for scope in &mut open_scopes {
                        scope.1.push(name.text.clone());
                    }
                }
            }
            LineKind::Set => {
                let Some(equal) = line
                    .tokens
                    .iter()
                    .position(|token| token.kind == TokenKind::Equal)
                else {
                    continue;
                };
                // RFC-0047 D3 (STEP-0273): per-field `set p.x = …` is a
                // typed refusal (E2023) — fields are immutable in v0; the
                // misleading whole-cell type check stands down.
                if line
                    .tokens
                    .get(2)
                    .is_some_and(|token| token.kind == TokenKind::Dot)
                    && let Some(field) = line.tokens.get(3)
                {
                    push_diagnostic(
                        diagnostics,
                        "E2023",
                        "FIELD_IMMUTABLE",
                        format!(
                            "field {}.{} is immutable; replace the whole record with set",
                            line.tokens[1].text, field.text
                        ),
                        [
                            ("record", line.tokens[1].text.as_str()),
                            ("field", field.text.as_str()),
                        ],
                        field.range,
                    );
                    continue;
                }
                let name = line.tokens.get(1).map_or("", |token| token.text.as_str());
                let declared = locals.get(name).cloned();
                let value = infer_expression(
                    &line.tokens[equal + 1..],
                    &locals,
                    model,
                    diagnostics,
                    false,
                );
                if let Some(declared) = declared {
                    require_type(&declared, &value, diagnostics);
                    locals.insert(name.to_owned(), value.ty);
                }
            }
            // RFC-0049 (STEP-0329): the two let-bound block forms. The
            // binding becomes visible only when the region's `end` line is
            // walked, so an arm expression cannot read the cell it feeds.
            LineKind::Let if is_let_bound_block_header(&line.tokens) => {
                if line.tokens[3].kind == TokenKind::If {
                    check_let_bound_if(
                        line_index,
                        function,
                        &locals,
                        model,
                        diagnostics,
                        &mut pending_let_binds,
                    );
                } else {
                    check_let_bound_match(
                        line_index,
                        function,
                        &locals,
                        model,
                        diagnostics,
                        facts,
                        &mut pending_let_binds,
                    );
                }
            }
            LineKind::Let if line.tokens.len() >= 4 => {
                // M101 STEP-0759: the RHS is the slice after `=`, never
                // `tokens[3..]`. For an annotated `let x: T = v` the token-3
                // slice starts at the annotation and silently degraded the
                // binding to `unknown` — the annotation was accepted and then
                // dropped. A degenerate `let` without `=` keeps the legacy
                // token-3 fallback for its malformed shape.
                let equal = line
                    .tokens
                    .iter()
                    .position(|token| token.kind == TokenKind::Equal);
                let rhs_start = equal.map_or(3, |index| index + 1);
                let annotation: Option<&[HirToken]> = match equal {
                    Some(index)
                        if index >= 4
                            && line
                                .tokens
                                .get(2)
                                .is_some_and(|token| token.kind == TokenKind::Colon) =>
                    {
                        Some(&line.tokens[3..index])
                    }
                    _ => None,
                };
                let rhs = &line.tokens[rhs_start..];
                let propagates = rhs
                    .first()
                    .is_some_and(|token| token.kind == TokenKind::Try)
                    || (rhs
                        .last()
                        .is_some_and(|token| token.kind == TokenKind::QuestionMark)
                        && rhs.len() >= 2);
                let value = if rhs
                    .first()
                    .is_some_and(|token| token.kind == TokenKind::Try)
                {
                    infer_try(&rhs[1..], &function.returns, &locals, model, diagnostics)
                } else if propagates {
                    infer_propagate(
                        &rhs[..rhs.len() - 1],
                        &function.returns,
                        &locals,
                        model,
                        diagnostics,
                    )
                } else {
                    infer_expression(rhs, &locals, model, diagnostics, false)
                };
                // M101 STEP-0759 (RFC-0049 §3): an annotation is a verified
                // constraint on the binding, never a silently dropped one.
                // The initializer is checked against it (typed E2001/E2002
                // refusal with the initializer's span on mismatch) and the
                // binding takes the initializer's type, which equals the
                // annotated type for every program that passes. `sico-ir`
                // already binds the initializer type, so check and build
                // stay in agreement and no annotated let can pass check and
                // fail build.
                if let Some(annotation_tokens) = annotation {
                    // M101 rework (P2-1/P2-2/P3-2): the annotation must be a v0
                    // type expression — a single identifier, or `Ident[ … ]`
                    // whose every generic argument is itself such an expression.
                    // `resolver::parse_type` silently returns `Unknown` (which
                    // `types_compatible` accepts as compatible with everything)
                    // for any other element, so a parenthesized/tuple
                    // `(Int, Int)`, a `[Int]`, a qualified `sico.text.Text`,
                    // trailing junk or a non-v0 inner argument would be
                    // accepted and dropped. Those shapes are not v0 annotation
                    // syntax, so they get a typed E2001 refusal naming the
                    // annotation's exact source text instead.
                    let annotation_well_formed = annotation_is_well_formed(annotation_tokens);
                    if annotation_well_formed {
                        require_type(
                            &super::resolver::parse_type(annotation_tokens),
                            &value,
                            diagnostics,
                        );
                    } else {
                        // The exact slice between the first and last
                        // annotation token, so `let x: Int Int = 0` reports
                        // `expected Int Int` (not `expected IntInt`) and
                        // `let x: (Int, Int) = 0` reports `expected (Int, Int)`.
                        let start = usize::from(annotation_tokens[0].range.start());
                        let end = usize::from(
                            annotation_tokens
                                .last()
                                .unwrap_or(&annotation_tokens[0])
                                .range
                                .end(),
                        );
                        let annotation_text = &source_text[start..end];
                        let found_name = value.ty.to_string();
                        push_diagnostic(
                            diagnostics,
                            "E2001",
                            "TYPE_MISMATCH",
                            format!("expected {annotation_text}, found {found_name}"),
                            [
                                ("expected", annotation_text),
                                ("found", found_name.as_str()),
                            ],
                            value.range,
                        );
                    }
                }
                // RFC-0046 D2: a propagating `let` yields the ok payload
                // (numeric in both supported forms), never the Result
                // shape itself.
                locals.insert(line.tokens[1].text.clone(), value.ty.clone());
                if !active_for_bindings.contains_key(&line.tokens[1].text) {
                    escaped_for_bindings.remove(&line.tokens[1].text);
                }
                for scope in &mut open_scopes {
                    scope.1.push(line.tokens[1].text.clone());
                }
                facts.push(SemanticFact {
                    id: FactId {
                        node: line.id,
                        slot: 0,
                    },
                    kind: SemanticFactKind::Local,
                    name: format!("{}.{}", function.name, line.tokens[1].text),
                    ty: Some(value.ty),
                    range: line.tokens[1].range,
                });
            }
            LineKind::Return if line.tokens.len() >= 2 => {
                let value = infer_expression(&line.tokens[1..], &locals, model, diagnostics, false);
                if is_task_type(&value.ty)
                    && task_escapes_via_return(&line.tokens[1..], line.depth, &spawned)
                {
                    push_diagnostic(
                        diagnostics,
                        "E5102",
                        "TASK_ESCAPES_SCOPE",
                        "task cannot leave its task group".to_owned(),
                        [],
                        line.range,
                    );
                }
                if line.depth <= 1 {
                    require_type(&function.returns, &value, diagnostics);
                }
            }
            LineKind::Expression => {
                check_expression_statement(&line.tokens, &locals, model, diagnostics, line.range);
            }
            LineKind::Match => {
                let scrutinee = infer_match_scrutinee(line, &locals, model, diagnostics);
                active_matches.push(ActiveMatchScope {
                    depth: line.depth,
                    scrutinee,
                    bindings: Vec::new(),
                });
                check_match(line_index, function, model, diagnostics, facts);
            }
            LineKind::MatchArm => {
                if let Some(scope) = active_matches.last_mut()
                    && line.depth == scope.depth + 1
                {
                    for (name, previous) in scope.bindings.drain(..) {
                        if let Some(previous) = previous {
                            locals.insert(name, previous);
                        } else {
                            locals.remove(&name);
                        }
                    }
                    if let Some((binding, bound_ty)) =
                        match_arm_binding(line, scope.scrutinee.as_ref())
                    {
                        let previous = locals.insert(binding.clone(), bound_ty);
                        scope.bindings.push((binding, previous));
                    }
                }
            }
            LineKind::End => {
                while active_matches
                    .last()
                    .is_some_and(|scope| scope.depth >= line.depth)
                {
                    if let Some(scope) = active_matches.pop() {
                        for (name, previous) in scope.bindings {
                            if let Some(previous) = previous {
                                locals.insert(name, previous);
                            } else {
                                locals.remove(&name);
                            }
                        }
                    }
                }
                if let Some((name, ty)) = pending_let_binds.remove(&line_index) {
                    locals.insert(name.clone(), ty);
                    if !active_for_bindings.contains_key(&name) {
                        escaped_for_bindings.remove(&name);
                    }
                    for scope in &mut open_scopes {
                        scope.1.push(name.clone());
                    }
                }
                if let Some(close) = region_closes.get(&line_index) {
                    open_loops.retain(|loop_close| *loop_close != line_index);
                    // RFC-0059: drop the for binding at its `end`, mirroring
                    // the build channel. Only for-loop bindings are removed:
                    // `let` cells inside if/while persist in build (verified
                    // 2026-11-20), so removing them here would create a new
                    // check-rejects/build-accepts mismatch.
                    if let Some(name) = for_binding_closes.remove(&line_index) {
                        let shadowed = active_for_bindings.get_mut(&name).and_then(Vec::pop);
                        if let Some(shadowed) = shadowed {
                            if let Some(shadowed) = shadowed {
                                locals.insert(name, shadowed);
                            } else {
                                active_for_bindings.remove(&name);
                                locals.remove(&name);
                                escaped_for_bindings.insert(name);
                            }
                        }
                    }
                    if let Some((_, names)) = open_scopes.iter().find(|(c, _)| c == close) {
                        for name in names {
                            locals.remove(name);
                        }
                    }
                    open_scopes.retain(|(c, _)| c != close);
                }
            }
            _ => {}
        }
        // RFC-0059 D2: a read of a for binding after its region closed is
        // rejected here, matching the build channel's `unresolved value`.
        // Scan only value-reading line kinds and only identifier tokens that
        // are not the binding target positions (`let <name>` / `for <name>` /
        // the LHS of `set`), so redeclarations stay legal. `set <name> = …`
        // where `<name>` is escaped is intentionally reported (D3).
        check_escaped_for_refs(line, &escaped_for_bindings, diagnostics);
    }
}

/// RFC-0059: report a typed `E2029` for reads of for-loop bindings that left
/// scope. Mirrors `sico-ir::lower`'s per-region `cells.remove(binding)` so the
/// check and build channels agree on loop-scoped bindings (RFC-0046 §3 D1).
pub(crate) fn check_escaped_for_refs(
    line: &Line,
    escaped: &BTreeSet<String>,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    if escaped.is_empty() {
        return;
    }
    let reading_kinds = matches!(
        line.kind,
        LineKind::Expression
            | LineKind::Return
            | LineKind::Set
            | LineKind::While
            | LineKind::If
            | LineKind::For
            | LineKind::Match
    );
    if !reading_kinds {
        return;
    }
    for (index, token) in line.tokens.iter().enumerate() {
        if token.kind != TokenKind::Identifier || !escaped.contains(&token.text) {
            continue;
        }
        // Binding-target positions are not reads:
        //   `let <name> …`  -> token 1
        //   `for <name> in …` -> token 1
        if matches!(line.kind, LineKind::Let | LineKind::For) && index == 1 {
            continue;
        }
        push_diagnostic(
            diagnostics,
            "E2029",
            "UNRESOLVED_NAME",
            format!(
                "name {} is not in scope after its for-loop end; bind into an outer variable with set before the loop closes",
                token.text
            ),
            [("name", token.text.as_str())],
            token.range,
        );
    }
}

/// RFC-0039 section 2.2 (STEP-0144): infers a bare expression statement and
/// enforces the affine result-handling rule.
pub(crate) fn check_expression_statement(
    tokens: &[HirToken],
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
) {
    let value = infer_expression(tokens, locals, model, diagnostics, false);
    if result_parts(&value.ty).is_some() {
        push_diagnostic(
            diagnostics,
            "E3104",
            "UNHANDLED_RESULT",
            "Result must be handled, returned, or propagated".to_owned(),
            [],
            range,
        );
    }
}

/// RFC-0049 (STEP-0329): whether a `let` line is one of the two let-bound
/// block forms. Detection is positional — `let`, name, `=`, `if`/`match`,
/// … trailing `:` — matching the lowering's rule exactly.
pub(crate) fn is_let_bound_block_header(tokens: &[HirToken]) -> bool {
    tokens.len() >= 5
        && tokens
            .last()
            .is_some_and(|token| token.kind == TokenKind::Colon)
        && tokens
            .get(3)
            .is_some_and(|token| matches!(token.kind, TokenKind::If | TokenKind::Match))
}

/// Locates the `else` (when present) and `end` lines of an if-style region
/// opened at `start_index` at the header's depth. A successful parse
/// balances blocks, so the `end` line always exists.
pub(crate) fn let_region_close(
    body: &[Line],
    start_index: usize,
    depth: u16,
) -> (Option<usize>, usize) {
    let mut else_index = None;
    for (index, line) in body.iter().enumerate().skip(start_index) {
        match line.kind {
            LineKind::Else if else_index.is_none() && line.depth == depth + 1 => {
                else_index = Some(index);
            }
            LineKind::End if line.depth == depth => return (else_index, index),
            _ => {}
        }
    }
    (else_index, body.len())
}

/// RFC-0049 §3 (STEP-0329): one let-bound arm is exactly one expression
/// statement — no `return`, no `set`, no nested blocks, no multi-statement
/// arms (E2026, span = the offending statement). Returns the arm's inferred
/// type, or `None` when the arm was refused.
pub(crate) fn check_let_arm(
    body: &[Line],
    start: usize,
    end: usize,
    header_range: TextRange,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<Value> {
    if end != start + 1 {
        let range = body.get(start).map_or(header_range, |line| line.range);
        push_diagnostic(
            diagnostics,
            "E2026",
            "LET_BIND_ARM_NOT_EXPRESSION",
            "let-bound arm must be exactly one expression".to_owned(),
            [],
            range,
        );
        return None;
    }
    let line = &body[start];
    if line.kind != LineKind::Expression {
        push_diagnostic(
            diagnostics,
            "E2026",
            "LET_BIND_ARM_NOT_EXPRESSION",
            "let-bound arm must be exactly one expression".to_owned(),
            [],
            line.range,
        );
        return None;
    }
    Some(infer_expression(
        &line.tokens,
        locals,
        model,
        diagnostics,
        false,
    ))
}

pub(crate) fn check_let_arm_mismatch(
    first: &Value,
    second: &Value,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    if types_compatible(&first.ty, &second.ty) {
        return;
    }
    push_diagnostic(
        diagnostics,
        "E2001",
        "TYPE_MISMATCH",
        format!("expected {}, found {}", first.ty, second.ty),
        [
            ("expected", first.ty.to_string().as_str()),
            ("found", second.ty.to_string().as_str()),
        ],
        second.range,
    );
}

/// RFC-0049 §3 (STEP-0329): `let x = if cond: <expr> else: <expr> end if` —
/// the condition uses the statement grammar (RFC-0044/0048), `else:` is
/// mandatory (E2027), both arms are single expressions, and their types
/// unify onto the binding (visible only after the region joins).
pub(crate) fn check_let_bound_if(
    line_index: usize,
    function: &FunctionDefinition,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    pending_let_binds: &mut BTreeMap<usize, (String, Type)>,
) {
    let line = &function.body[line_index];
    let condition_tokens = &line.tokens[4..line.tokens.len() - 1];
    check_condition_atoms(condition_tokens, diagnostics);
    let condition = infer_expression(condition_tokens, locals, model, diagnostics, false);
    require_type(&Type::named("Bool"), &condition, diagnostics);
    let (else_index, end_index) = let_region_close(&function.body, line_index + 1, line.depth);
    let Some(else_index) = else_index else {
        push_diagnostic(
            diagnostics,
            "E2027",
            "LET_BIND_MISSING_ELSE",
            "let-bound if requires an else arm".to_owned(),
            [],
            line.range,
        );
        return;
    };
    let then_value = check_let_arm(
        &function.body,
        line_index + 1,
        else_index,
        line.range,
        locals,
        model,
        diagnostics,
    );
    let else_value = check_let_arm(
        &function.body,
        else_index + 1,
        end_index,
        line.range,
        locals,
        model,
        diagnostics,
    );
    if let (Some(first), Some(second)) = (&then_value, &else_value) {
        check_let_arm_mismatch(first, second, diagnostics);
    }
    let bind_ty = match (then_value, else_value) {
        (Some(first), Some(second)) if first.ty == Type::Unknown => second.ty,
        (Some(first), _) => first.ty,
        (None, Some(second)) => second.ty,
        (None, None) => return,
    };
    pending_let_binds.insert(end_index, (line.tokens[1].text.clone(), bind_ty));
}

/// RFC-0049 §3 (STEP-0329): `let x = match subject: case p: <expr> … end
/// match` — the statement match's exhaustiveness rules apply unchanged and
/// each single-expression arm unifies onto the binding. Pattern variables
/// scope to their arm expression (inferred as unknown at check, concretely
/// bound at lowering).
pub(crate) fn check_let_bound_match(
    line_index: usize,
    function: &FunctionDefinition,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
    pending_let_binds: &mut BTreeMap<usize, (String, Type)>,
) {
    let line = &function.body[line_index];
    let subject_tokens = &line.tokens[4..line.tokens.len() - 1];
    infer_expression(subject_tokens, locals, model, diagnostics, false);
    check_match(line_index, function, model, diagnostics, facts);
    let mut arm_ranges: Vec<(usize, usize)> = Vec::new();
    let mut end_index = None;
    let mut cursor = line_index + 1;
    while cursor < function.body.len() {
        let arm_line = &function.body[cursor];
        if arm_line.kind == LineKind::End && arm_line.depth == line.depth {
            end_index = Some(cursor);
            break;
        }
        if !(arm_line.kind == LineKind::MatchArm && arm_line.depth == line.depth + 1) {
            push_diagnostic(
                diagnostics,
                "E2026",
                "LET_BIND_ARM_NOT_EXPRESSION",
                "let-bound arm must be exactly one expression".to_owned(),
                [],
                arm_line.range,
            );
            return;
        }
        let mut body_end = cursor + 1;
        while body_end < function.body.len() {
            let body_line = &function.body[body_end];
            if (body_line.kind == LineKind::End && body_line.depth == line.depth)
                || (body_line.kind == LineKind::MatchArm && body_line.depth == line.depth + 1)
            {
                break;
            }
            if body_line.depth <= line.depth {
                push_diagnostic(
                    diagnostics,
                    "E2026",
                    "LET_BIND_ARM_NOT_EXPRESSION",
                    "let-bound arm must be exactly one expression".to_owned(),
                    [],
                    body_line.range,
                );
                return;
            }
            body_end += 1;
        }
        arm_ranges.push((cursor, body_end));
        cursor = body_end;
    }
    let Some(end_index) = end_index else {
        return;
    };
    let mut unified: Option<Value> = None;
    for (arm_index, body_end) in arm_ranges {
        let value = check_let_arm(
            &function.body,
            arm_index + 1,
            body_end,
            line.range,
            locals,
            model,
            diagnostics,
        );
        match (&unified, value) {
            (None, Some(value)) => unified = Some(value),
            (Some(first), Some(second)) => {
                check_let_arm_mismatch(first, &second, diagnostics);
            }
            (_, None) => {}
        }
    }
    if let Some(value) = unified {
        pending_let_binds.insert(end_index, (line.tokens[1].text.clone(), value.ty));
    }
}

/// RFC-0039 section 2.2 (STEP-0144): the match scrutinee is a normal
/// expression -- route it through inference so its callees resolve and
/// type-check at check time (If/While conditions already do).
pub(crate) fn infer_match_scrutinee(
    line: &Line,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<Type> {
    if line.tokens.len() >= 3 {
        let scrutinee = &line.tokens[1..line.tokens.len() - 1];
        return Some(infer_expression(scrutinee, locals, model, diagnostics, false).ty);
    }
    None
}

fn match_arm_binding(line: &Line, scrutinee: Option<&Type>) -> Option<(String, Type)> {
    let scrutinee = scrutinee?;
    // Pattern form: `case ok(name):` | `case error(name):` | `case some(name):`
    if line.tokens.len() < 6
        || line.tokens.get(2).map(|token| token.kind) != Some(TokenKind::LeftParen)
        || line.tokens.get(4).map(|token| token.kind) != Some(TokenKind::RightParen)
    {
        return None;
    }
    let ident = line.tokens.get(3)?;
    if ident.kind != TokenKind::Identifier {
        return None;
    }
    let bound_ty = match (line.tokens.get(1)?.kind, scrutinee) {
        (TokenKind::OkKeyword, _) => result_parts(scrutinee)?.0,
        (TokenKind::ErrorKeyword, _) => result_parts(scrutinee)?.1,
        (TokenKind::SomeKeyword, Type::Generic { name, arguments })
            if name == "Option" && arguments.len() == 1 =>
        {
            &arguments[0]
        }
        _ => return None,
    };
    if matches!(bound_ty, Type::Unknown) {
        return None;
    }
    Some((ident.text.clone(), bound_ty.clone()))
}

/// Maps each `end` line index to the absolute index of the construct it
/// closes, for while/if/match regions (M14 STEP-0130).
pub(crate) fn region_close_map(body: &[Line]) -> BTreeMap<usize, usize> {
    let mut opens: Vec<(u16, usize)> = Vec::new();
    let mut closes = BTreeMap::new();
    for (index, line) in body.iter().enumerate() {
        match line.kind {
            // RFC-0059: `For` included so a for header's `end` maps back to
            // it, letting check mirror the build channel's loop-scoped drop.
            LineKind::While | LineKind::If | LineKind::Match | LineKind::For => {
                opens.push((line.depth, index));
            }
            LineKind::End => {
                if let Some(position) = opens.iter().rposition(|(depth, _)| *depth == line.depth) {
                    let (_, open_index) = opens.remove(position);
                    closes.insert(index, open_index);
                }
            }
            _ => {}
        }
    }
    closes
}

pub(crate) fn check_revision_contracts(
    function: &FunctionDefinition,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    check_revision_calls(function, model, diagnostics, facts);
    check_loaded_revision_guards(function, model, diagnostics, facts);
}

pub(crate) fn check_revision_calls(
    function: &FunctionDefinition,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    for line in &function.body {
        let Some((receiver, method, _)) = receiver_method(line) else {
            continue;
        };
        let Some(Type::Named(capability)) = function
            .parameters
            .iter()
            .find(|parameter| parameter.name == receiver)
            .map(|parameter| &parameter.ty)
        else {
            continue;
        };
        let Some(parameters) = model
            .capabilities
            .get(capability)
            .and_then(|methods| methods.get(&method))
        else {
            continue;
        };
        if !matches!(
            parameters.parameters.first().map(|parameter| &parameter.ty),
            Some(Type::Named(name)) if name == "Revision"
        ) {
            continue;
        }
        facts.push(flow_fact(
            line,
            0,
            SemanticFactKind::Revision,
            format!("{receiver}.{method}:expected-revision"),
            Some(Type::named("Revision")),
        ));
        if !call_has_revision_argument(line, function) {
            push_diagnostic(
                diagnostics,
                "E7001",
                "MISSING_REVISION",
                "commit requires the expected revision".to_owned(),
                [],
                line.range,
            );
        }
    }
}

pub(crate) fn call_has_revision_argument(line: &Line, function: &FunctionDefinition) -> bool {
    let Some(left) = line
        .tokens
        .iter()
        .position(|token| token.kind == TokenKind::LeftParen)
    else {
        return false;
    };
    let Some(right) = matching_close(&line.tokens, left) else {
        return false;
    };
    let arguments = split_arguments(&line.tokens[left + 1..right]);
    let Some(first) = arguments
        .first()
        .and_then(|argument| argument.tokens.first())
    else {
        return false;
    };
    function
        .parameters
        .iter()
        .any(|parameter| parameter.name == first.text && parameter.ty == Type::named("Revision"))
}

pub(crate) fn check_loaded_revision_guards(
    function: &FunctionDefinition,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    let versioned_payloads: Vec<_> = function
        .parameters
        .iter()
        .filter_map(|parameter| {
            let Type::Named(type_name) = &parameter.ty else {
                return None;
            };
            let Some(TypeDefinition::Record { fields, .. }) = model.types.get(type_name) else {
                return None;
            };
            (fields.contains_key("text")
                && matches!(fields.get("revision").map(|field| &field.ty), Some(Type::Named(name)) if name == "Revision"))
            .then(|| parameter.name.clone())
        })
        .collect();
    for (payload_index, payload) in versioned_payloads.into_iter().enumerate() {
        let slot = u16::try_from(payload_index).expect("parameter count is bounded");
        let guards = revision_guard_ranges(function, &payload, slot, facts);
        for (index, line) in function.body.iter().enumerate() {
            if !contains_field_access(&line.tokens, &payload, "text") {
                continue;
            }
            facts.push(flow_fact(
                line,
                slot,
                SemanticFactKind::Revision,
                format!("{payload}.text:apply"),
                None,
            ));
            if !guards
                .iter()
                .any(|(start, end)| *start < index && index < *end)
            {
                push_diagnostic(
                    diagnostics,
                    "E7002",
                    "UNCHECKED_STALE_RESULT",
                    "compare loaded.revision before applying loaded.text".to_owned(),
                    [],
                    line.range,
                );
            }
        }
    }
}

pub(crate) fn revision_guard_ranges(
    function: &FunctionDefinition,
    payload: &str,
    slot: u16,
    facts: &mut Vec<SemanticFact>,
) -> Vec<(usize, usize)> {
    let mut guards = Vec::new();
    for (index, line) in function.body.iter().enumerate() {
        if line.kind != LineKind::If
            || !contains_field_access(&line.tokens, payload, "revision")
            || !line
                .tokens
                .iter()
                .any(|token| token.kind == TokenKind::EqualEqual)
        {
            continue;
        }
        let end = function.body[index + 1..]
            .iter()
            .position(|candidate| {
                candidate.kind == LineKind::End
                    && candidate.depth == line.depth
                    && candidate
                        .tokens
                        .get(1)
                        .is_some_and(|token| token.kind == TokenKind::If)
            })
            .map_or(function.body.len(), |offset| index + 1 + offset);
        guards.push((index, end));
        facts.push(flow_fact(
            line,
            slot,
            SemanticFactKind::Revision,
            format!("{payload}.revision:guard"),
            Some(Type::named("Revision")),
        ));
    }
    guards
}

pub(crate) fn contains_field_access(tokens: &[HirToken], base: &str, field: &str) -> bool {
    tokens.windows(3).any(|window| {
        window[0].text == base && window[1].kind == TokenKind::Dot && window[2].text == field
    })
}

#[derive(Clone, Debug)]
pub(crate) enum ResourceStatus {
    Available,
    Moved(String),
    Closed,
}

pub(crate) const MAX_TASK_SCOPE_NESTING: usize = 64;
pub(crate) const MAX_SPAWNS_PER_SCOPE: usize = 1024;
pub(crate) const MAX_COLLECT_TASKS: usize = 1024;

#[derive(Clone, Debug)]
pub(crate) struct FutureState {
    pub(crate) consumed: bool,
    pub(crate) scope: Option<usize>,
}

#[derive(Clone, Debug)]
pub(crate) struct SpawnState {
    pub(crate) consumed: bool,
    pub(crate) binding: TextRange,
}

#[derive(Clone, Debug)]
pub(crate) struct TaskScope {
    pub(crate) id: usize,
    pub(crate) spawns: BTreeMap<String, SpawnState>,
    pub(crate) spawn_count: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct BorrowState {
    pub(crate) resource: String,
    pub(crate) depth: u16,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn check_resource_async_stream(
    function: &FunctionDefinition,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    let mut resources: BTreeMap<String, (String, ResourceStatus)> = function
        .parameters
        .iter()
        .filter_map(|parameter| {
            let Type::Named(type_name) = &parameter.ty else {
                return None;
            };
            matches!(
                model.types.get(type_name),
                Some(TypeDefinition::Resource { .. })
            )
            .then(|| {
                (
                    parameter.name.clone(),
                    (type_name.clone(), ResourceStatus::Available),
                )
            })
        })
        .collect();
    let streams: Vec<_> = function
        .parameters
        .iter()
        .filter(|parameter| matches!(&parameter.ty, Type::Generic { name, .. } if name == "Stream"))
        .map(|parameter| parameter.name.clone())
        .collect();
    let mut futures = BTreeMap::<String, FutureState>::new();
    let mut scopes = Vec::<TaskScope>::new();
    let mut next_scope = 0_usize;
    let mut spawned = BTreeSet::<String>::new();
    let mut borrows = BTreeMap::<String, BorrowState>::new();

    for line in &function.body {
        borrows.retain(|_, borrow| borrow.depth <= line.depth);
        track_resource_move(line, &mut resources, facts);
        check_resource_use(line, &mut resources, model, diagnostics, facts);
        borrows.retain(|_, borrow| {
            matches!(
                resources.get(&borrow.resource),
                Some((_, ResourceStatus::Available))
            )
        });
        track_borrow_binding(line, &resources, &mut borrows);
        check_borrow_across_suspension(line, &borrows, diagnostics);
        if line.kind == LineKind::TaskGroup {
            let id = next_scope;
            next_scope += 1;
            scopes.push(TaskScope {
                id,
                spawns: BTreeMap::new(),
                spawn_count: 0,
            });
            if scopes.len() > MAX_TASK_SCOPE_NESTING {
                push_diagnostic(
                    diagnostics,
                    "E5105",
                    "TASK_SCOPE_LIMIT",
                    "task scope limit exceeded: nesting".to_owned(),
                    [("dimension", "nesting")],
                    line.range,
                );
            }
        }
        for (idx, token) in line.tokens.iter().enumerate() {
            if token.kind != TokenKind::Spawn
                || (idx > 0 && line.tokens[idx - 1].kind == TokenKind::Dot)
            {
                continue;
            }
            if let Some(scope) = scopes.last_mut() {
                scope.spawn_count += 1;
                if scope.spawn_count > MAX_SPAWNS_PER_SCOPE {
                    push_diagnostic(
                        diagnostics,
                        "E5105",
                        "TASK_SCOPE_LIMIT",
                        "task scope limit exceeded: spawns".to_owned(),
                        [("dimension", "spawns")],
                        token.range,
                    );
                }
            } else {
                push_diagnostic(
                    diagnostics,
                    "E5104",
                    "TASK_DETACHED",
                    "spawn requires an open task group".to_owned(),
                    [],
                    token.range,
                );
            }
        }
        track_future_binding(line, model, &mut scopes, &mut futures, &mut spawned, facts);
        check_future_await(line, &mut scopes, &mut futures, diagnostics, facts);
        check_collect_tasks(line, &mut scopes, &mut futures, diagnostics, facts);
        check_task_argument_escape(line, &spawned, diagnostics);
        check_stream_operation(line, &streams, diagnostics, facts);
        if line.kind == LineKind::End
            && line
                .tokens
                .get(1)
                .is_some_and(|token| token.kind == TokenKind::Task)
            && let Some(scope) = scopes.pop()
        {
            close_task_scope(&scope, &mut futures, diagnostics);
        }
    }
}

pub(crate) fn close_task_scope(
    scope: &TaskScope,
    futures: &mut BTreeMap<String, FutureState>,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    for (name, spawn) in &scope.spawns {
        if spawn.consumed {
            continue;
        }
        push_diagnostic(
            diagnostics,
            "E5103",
            "TASK_NOT_CONSUMED",
            format!("{name} was not consumed before its task group closed"),
            [("task", name.as_str())],
            spawn.binding,
        );
        futures.remove(name);
    }
}

pub(crate) fn track_borrow_binding(
    line: &Line,
    resources: &BTreeMap<String, (String, ResourceStatus)>,
    borrows: &mut BTreeMap<String, BorrowState>,
) {
    if line.kind != LineKind::Let
        || line
            .tokens
            .get(3)
            .is_none_or(|token| token.kind != TokenKind::Borrow)
    {
        return;
    }
    let Some(source) = line.tokens.get(4) else {
        return;
    };
    if !resources.contains_key(&source.text) {
        return;
    }
    borrows.insert(
        line.tokens[1].text.clone(),
        BorrowState {
            resource: source.text.clone(),
            depth: line.depth,
        },
    );
}

pub(crate) fn check_borrow_across_suspension(
    line: &Line,
    borrows: &BTreeMap<String, BorrowState>,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    for token in &line.tokens {
        if token.kind != TokenKind::Await {
            continue;
        }
        for borrow in borrows.values() {
            push_diagnostic(
                diagnostics,
                "E5003",
                "BORROW_ACROSS_SUSPENSION",
                format!("borrow of {} is live across await", borrow.resource),
                [("resource", borrow.resource.as_str())],
                token.range,
            );
        }
    }
}

pub(crate) fn track_resource_move(
    line: &Line,
    resources: &mut BTreeMap<String, (String, ResourceStatus)>,
    facts: &mut Vec<SemanticFact>,
) {
    if line.kind != LineKind::Let
        || line
            .tokens
            .get(3)
            .is_none_or(|token| token.kind != TokenKind::Move)
    {
        return;
    }
    let Some(source) = line.tokens.get(4).map(|token| token.text.clone()) else {
        return;
    };
    let target = line.tokens[1].text.clone();
    let Some((type_name, status)) = resources.get_mut(&source) else {
        return;
    };
    if matches!(status, ResourceStatus::Available) {
        *status = ResourceStatus::Moved(target.clone());
        let moved_type = type_name.clone();
        resources.insert(
            target.clone(),
            (moved_type.clone(), ResourceStatus::Available),
        );
        facts.push(flow_fact(
            line,
            1,
            SemanticFactKind::ResourceState,
            format!("{source}->moved:{target}"),
            Some(Type::named(moved_type)),
        ));
    }
}

pub(crate) fn check_resource_use(
    line: &Line,
    resources: &mut BTreeMap<String, (String, ResourceStatus)>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    let Some((receiver, method, _)) = receiver_method(line) else {
        return;
    };
    let Some((type_name, status)) = resources.get_mut(&receiver) else {
        return;
    };
    match status {
        ResourceStatus::Moved(target) => push_diagnostic(
            diagnostics,
            "E5001",
            "RESOURCE_MOVED",
            format!("{receiver} was moved to {target}"),
            [("resource", receiver.as_str()), ("target", target.as_str())],
            line.range,
        ),
        ResourceStatus::Closed => push_diagnostic(
            diagnostics,
            "E5002",
            "RESOURCE_CLOSED",
            format!("{receiver} was already closed"),
            [("resource", receiver.as_str())],
            line.range,
        ),
        ResourceStatus::Available => {
            let consuming = matches!(
                model.types.get(type_name),
                Some(TypeDefinition::Resource { methods })
                    if methods
                        .get(&method)
                        .is_some_and(|method| method.consumes_self)
            );
            if consuming {
                *status = ResourceStatus::Closed;
                facts.push(flow_fact(
                    line,
                    0,
                    SemanticFactKind::ResourceState,
                    format!("{receiver}->closed"),
                    Some(Type::named(type_name.clone())),
                ));
            }
        }
    }
}

pub(crate) fn track_future_binding(
    line: &Line,
    model: &Model,
    scopes: &mut [TaskScope],
    futures: &mut BTreeMap<String, FutureState>,
    spawned: &mut BTreeSet<String>,
    facts: &mut Vec<SemanticFact>,
) {
    if line.kind != LineKind::Let || line.tokens.len() < 5 {
        return;
    }
    let spawn = line.tokens[3].kind == TokenKind::Spawn;
    let asynchronous = spawn
        || model
            .functions
            .get(&line.tokens[3].text)
            .is_some_and(|function| function.is_async);
    if !asynchronous {
        return;
    }
    let name = line.tokens[1].text.clone();
    let scope = scopes.last().map(|current| current.id);
    futures.insert(
        name.clone(),
        FutureState {
            consumed: false,
            scope,
        },
    );
    if spawn {
        spawned.insert(name.clone());
        if let Some(current) = scopes.last_mut() {
            current.spawns.insert(
                name.clone(),
                SpawnState {
                    consumed: false,
                    binding: line.tokens[1].range,
                },
            );
        }
    }
    facts.push(flow_fact(
        line,
        1,
        SemanticFactKind::AsyncState,
        async_fact_name(scope, &name, "pending"),
        None,
    ));
}

pub(crate) fn async_fact_name(scope: Option<usize>, name: &str, state: &str) -> String {
    scope.map_or_else(
        || format!("{name}->{state}"),
        |id| format!("scope-{id}:{name}->{state}"),
    )
}

pub(crate) fn mark_spawn_consumed(scopes: &mut [TaskScope], name: &str) {
    for scope in scopes.iter_mut().rev() {
        if let Some(spawn) = scope.spawns.get_mut(name) {
            spawn.consumed = true;
            return;
        }
    }
}

pub(crate) fn check_future_await(
    line: &Line,
    scopes: &mut [TaskScope],
    futures: &mut BTreeMap<String, FutureState>,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    for window in line.tokens.windows(2) {
        if window[0].kind != TokenKind::Await {
            continue;
        }
        let name = &window[1].text;
        let Some(state) = futures.get_mut(name) else {
            continue;
        };
        if state.consumed {
            push_diagnostic(
                diagnostics,
                "E5101",
                "FUTURE_CONSUMED",
                format!("{name} was already awaited"),
                [("future", name.as_str())],
                window[1].range,
            );
        } else {
            state.consumed = true;
            let scope = state.scope;
            mark_spawn_consumed(scopes, name);
            let slot = u16::from(line.kind == LineKind::Let);
            facts.push(flow_fact(
                line,
                slot,
                SemanticFactKind::AsyncState,
                async_fact_name(scope, name, "awaited"),
                None,
            ));
        }
    }
}

pub(crate) fn check_collect_tasks(
    line: &Line,
    scopes: &mut [TaskScope],
    futures: &mut BTreeMap<String, FutureState>,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    let Some(collect) = line
        .tokens
        .iter()
        .position(|token| token.text == "collect_tasks")
    else {
        return;
    };
    if line
        .tokens
        .get(collect + 1)
        .is_none_or(|token| token.kind != TokenKind::LeftParen)
    {
        return;
    }
    let Some(right) = matching_close(&line.tokens, collect + 1) else {
        return;
    };
    let arguments = split_arguments(&line.tokens[collect + 2..right]);
    let Some(tasks) = arguments
        .first()
        .and_then(|argument| list_elements(argument.tokens))
    else {
        return;
    };
    if tasks.len() > MAX_COLLECT_TASKS {
        push_diagnostic(
            diagnostics,
            "E5105",
            "TASK_SCOPE_LIMIT",
            "task scope limit exceeded: collect".to_owned(),
            [("dimension", "collect")],
            line.range,
        );
    }
    for (index, element) in tasks.iter().enumerate() {
        let [name] = *element else {
            continue;
        };
        let Some(state) = futures.get_mut(&name.text) else {
            continue;
        };
        if state.consumed {
            push_diagnostic(
                diagnostics,
                "E5101",
                "FUTURE_CONSUMED",
                format!("{} was already awaited", name.text),
                [("future", name.text.as_str())],
                name.range,
            );
            continue;
        }
        state.consumed = true;
        let scope = state.scope;
        mark_spawn_consumed(scopes, &name.text);
        let slot = u16::try_from(index + 2).expect("collect list length is bounded");
        facts.push(flow_fact(
            line,
            slot,
            SemanticFactKind::AsyncState,
            async_fact_name(scope, &name.text, "collected"),
            None,
        ));
    }
}

pub(crate) fn list_elements(tokens: &[HirToken]) -> Option<Vec<&[HirToken]>> {
    if tokens.first()?.kind != TokenKind::LeftBracket {
        return None;
    }
    let close = matching_close(tokens, 0)?;
    if close != tokens.len() - 1 {
        return None;
    }
    Some(
        split_top_level(&tokens[1..close], TokenKind::Comma)
            .into_iter()
            .filter(|tokens| !tokens.is_empty())
            .collect(),
    )
}

pub(crate) fn check_task_argument_escape(
    line: &Line,
    spawned: &BTreeSet<String>,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    if spawned.is_empty() {
        return;
    }
    for (index, token) in line.tokens.iter().enumerate() {
        if token.kind != TokenKind::LeftParen {
            continue;
        }
        let Some(callee) = index
            .checked_sub(1)
            .and_then(|previous| line.tokens.get(previous))
            .filter(|token| token.kind == TokenKind::Identifier)
            .map(|token| token.text.as_str())
        else {
            continue;
        };
        if callee == "collect_tasks" {
            continue;
        }
        let Some(right) = matching_close(&line.tokens, index) else {
            continue;
        };
        for argument in split_arguments(&line.tokens[index + 1..right]) {
            if argument.tokens.len() == 1 && spawned.contains(&argument.tokens[0].text) {
                push_diagnostic(
                    diagnostics,
                    "E5102",
                    "TASK_ESCAPES_SCOPE",
                    "task cannot leave its task group".to_owned(),
                    [],
                    line.range,
                );
            }
        }
    }
}

pub(crate) fn task_escapes_via_return(
    tokens: &[HirToken],
    depth: u16,
    spawned: &BTreeSet<String>,
) -> bool {
    tokens.iter().any(|token| spawned.contains(&token.text))
        || (depth > 0
            && tokens.iter().enumerate().any(|(idx, token)| {
                token.kind == TokenKind::Spawn
                    && !(idx > 0 && tokens[idx - 1].kind == TokenKind::Dot)
            }))
}

pub(crate) fn is_task_type(ty: &Type) -> bool {
    matches!(ty, Type::Generic { name, arguments } if name == "Task" && arguments.len() == 1)
}

pub(crate) fn check_stream_operation(
    line: &Line,
    streams: &[String],
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    let Some((receiver, operation, receiver_index)) = receiver_method(line) else {
        return;
    };
    if !streams.contains(&receiver) || !matches!(operation.as_str(), "next" | "collect") {
        return;
    }
    facts.push(flow_fact(
        line,
        0,
        SemanticFactKind::StreamOperation,
        format!("{receiver}.{operation}"),
        None,
    ));
    let awaited = line.tokens[..receiver_index]
        .iter()
        .any(|token| token.kind == TokenKind::Await);
    if operation == "next" && !awaited {
        let full_name = format!("{receiver}.{operation}");
        push_diagnostic(
            diagnostics,
            "E5202",
            "ASYNC_VALUE_REQUIRES_AWAIT",
            format!("{full_name} returns a Future; await it"),
            [("operation", full_name.as_str())],
            line.range,
        );
    } else if operation == "collect" && !line.tokens.iter().any(|token| token.text == "limit") {
        push_diagnostic(
            diagnostics,
            "E5201",
            "UNBOUNDED_STREAM_COLLECT",
            "stream collection requires an explicit limit".to_owned(),
            [],
            line.range,
        );
    }
}

pub(crate) fn receiver_method(line: &Line) -> Option<(String, String, usize)> {
    let dot = line
        .tokens
        .iter()
        .position(|token| token.kind == TokenKind::Dot)?;
    let receiver_index = dot.checked_sub(1)?;
    Some((
        line.tokens.get(receiver_index)?.text.clone(),
        line.tokens.get(dot + 1)?.text.clone(),
        receiver_index,
    ))
}

pub(crate) fn flow_fact(
    line: &Line,
    slot: u16,
    kind: SemanticFactKind,
    name: String,
    ty: Option<Type>,
) -> SemanticFact {
    SemanticFact {
        id: FactId {
            node: line.id,
            slot,
        },
        kind,
        name,
        ty,
        range: line.range,
    }
}

#[derive(Clone, Debug)]
pub(crate) struct BoundaryCall {
    pub(crate) effect: String,
    pub(crate) capability: String,
    pub(crate) component: bool,
    pub(crate) node: HirId,
    pub(crate) range: TextRange,
}

pub(crate) fn check_boundary_semantics(
    function: &FunctionDefinition,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    push_boundary_facts(function, facts);
    check_component_version(function, diagnostics);

    let has_boundary = function
        .body
        .iter()
        .any(|line| matches!(line.kind, LineKind::Effects | LineKind::Capabilities));
    if !has_boundary {
        return;
    }
    for call in function.body.iter().filter_map(boundary_call) {
        check_boundary_call(function, &call, diagnostics, facts);
    }
}

pub(crate) fn push_boundary_facts(function: &FunctionDefinition, facts: &mut Vec<SemanticFact>) {
    for (name, node, range) in &function.declared_effects {
        facts.push(SemanticFact {
            id: FactId {
                node: *node,
                slot: 0,
            },
            kind: SemanticFactKind::Effect,
            name: format!("{}.effect.{name}", function.name),
            ty: None,
            range: *range,
        });
    }
    for (name, node, range) in &function.declared_capabilities {
        facts.push(SemanticFact {
            id: FactId {
                node: *node,
                slot: 0,
            },
            kind: SemanticFactKind::Capability,
            name: format!("{}.capability.{name}", function.name),
            ty: None,
            range: *range,
        });
    }
}

pub(crate) fn check_component_version(
    function: &FunctionDefinition,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    if function
        .parameters
        .iter()
        .any(|parameter| matches!(&parameter.ty, Type::Generic { name, .. } if name == "Component"))
        && let Some(range) = function.component_version_range
    {
        push_diagnostic(
            diagnostics,
            "E6001",
            "COMPONENT_VERSION_IN_TYPE",
            "component version is package metadata, not a type argument".to_owned(),
            [],
            range,
        );
    }
}

pub(crate) fn check_boundary_call(
    function: &FunctionDefinition,
    call: &BoundaryCall,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    if call.component {
        facts.push(SemanticFact {
            id: FactId {
                node: call.node,
                slot: 0,
            },
            kind: SemanticFactKind::ComponentCall,
            name: format!("{}.component-call", function.name),
            ty: Some(function.returns.clone()),
            range: call.range,
        });
        if !matches!(&function.returns, Type::Generic { name, .. } if name == "ComponentCall") {
            push_diagnostic(
                diagnostics,
                "E6002",
                "COMPONENT_FAILURE_COLLAPSE",
                "ComponentCall cannot be returned as a domain Result".to_owned(),
                [],
                call.range,
            );
        }
    }
    if !function
        .declared_capabilities
        .iter()
        .any(|(name, _, _)| name == &call.capability)
    {
        push_diagnostic(
            diagnostics,
            "E4001",
            "UNDECLARED_CAPABILITY",
            format!(
                "capability {} is not declared at this boundary",
                call.capability
            ),
            [("capability", call.capability.as_str())],
            call.range,
        );
    }
    let explicitly_pure = function.body.iter().any(|line| {
        line.kind == LineKind::Effects
            && line
                .tokens
                .iter()
                .any(|token| token.kind == TokenKind::None)
    });
    if explicitly_pure {
        push_diagnostic(
            diagnostics,
            "E4002",
            "UNDECLARED_EFFECT",
            format!("missing declared effect: {}", call.effect),
            [("effect", call.effect.as_str())],
            call.range,
        );
    }
}

pub(crate) fn boundary_call(line: &Line) -> Option<BoundaryCall> {
    let dot = line
        .tokens
        .iter()
        .position(|token| token.kind == TokenKind::Dot)?;
    if !line
        .tokens
        .iter()
        .any(|token| token.kind == TokenKind::LeftParen)
    {
        return None;
    }
    let receiver = line.tokens.get(dot.checked_sub(1)?)?.text.clone();
    let method = line.tokens.get(dot + 1)?.text.clone();
    let component = line
        .tokens
        .iter()
        .any(|token| token.kind == TokenKind::Call);
    Some(BoundaryCall {
        effect: if component {
            "component.call".to_owned()
        } else {
            format!("{receiver}.{method}")
        },
        capability: receiver,
        component,
        node: line.id,
        range: line.range,
    })
}

/// RFC-0046 D2: `let x = expr?` typing. The source must be
/// `Result[U, NumericError]` and the enclosing function must return
/// `Result[T, NumericError]`: the lowering desugars to a match whose error
/// arm forwards the `NumericError` payload verbatim, so both error types are
/// frozen to `NumericError` (E3101 family, same identity as `infer_try`).
pub(crate) fn infer_propagate(
    tokens: &[HirToken],
    target_return: &Type,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Value {
    let source = infer_expression(tokens, locals, model, diagnostics, false);
    let Some((ok_type, source_error)) = result_parts(&source.ty) else {
        return unknown(source.range);
    };
    let numeric_error = Type::named("NumericError");
    if !types_compatible(source_error, &numeric_error) {
        let source_name = source_error.to_string();
        push_diagnostic(
            diagnostics,
            "E3101",
            "ERROR_TYPE_MISMATCH",
            format!("cannot propagate {source_name} as NumericError"),
            [
                ("source_error", source_name.as_str()),
                ("target_error", "NumericError"),
            ],
            source.range,
        );
    }
    let Some((target_ok, target_error)) = result_parts(target_return) else {
        push_diagnostic(
            diagnostics,
            "E3101",
            "ERROR_TYPE_MISMATCH",
            "? is only valid in a function returning Result[T, NumericError]".to_owned(),
            [
                ("expected", "Result[T, NumericError]"),
                ("found", "non-Result return"),
            ],
            source.range,
        );
        return unknown(source.range);
    };
    if !types_compatible(target_error, &numeric_error) {
        let target_name = target_error.to_string();
        push_diagnostic(
            diagnostics,
            "E3101",
            "ERROR_TYPE_MISMATCH",
            format!("cannot propagate NumericError as {target_name}"),
            [
                ("source_error", "NumericError"),
                ("target_error", target_name.as_str()),
            ],
            source.range,
        );
    }
    if !types_compatible(ok_type, target_ok) {
        let source_name = ok_type.to_string();
        let target_name = target_ok.to_string();
        push_diagnostic(
            diagnostics,
            "E3101",
            "ERROR_TYPE_MISMATCH",
            format!("cannot propagate {source_name} as {target_name}"),
            [
                ("source_ok", source_name.as_str()),
                ("target_ok", target_name.as_str()),
            ],
            source.range,
        );
    }
    Value {
        ty: ok_type.clone(),
        range: source.range,
        integer: None,
    }
}

pub(crate) fn infer_try(
    tokens: &[HirToken],
    target_return: &Type,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Value {
    let source = infer_expression(tokens, locals, model, diagnostics, false);
    let Some((ok_type, source_error)) = result_parts(&source.ty) else {
        return unknown(source.range);
    };
    if let Some((_, target_error)) = result_parts(target_return)
        && !types_compatible(source_error, target_error)
    {
        let source_name = source_error.to_string();
        let target_name = target_error.to_string();
        push_diagnostic(
            diagnostics,
            "E3101",
            "ERROR_TYPE_MISMATCH",
            format!("cannot propagate {source_name} as {target_name}"),
            [
                ("source_error", source_name.as_str()),
                ("target_error", target_name.as_str()),
            ],
            source.range,
        );
    }
    Value {
        ty: ok_type.clone(),
        range: source.range,
        integer: None,
    }
}

#[derive(Clone, Debug)]
// The head-kind flags mirror the surface grammar's keyword heads
// (else/ok/error/some/none); they are intentionally flat — the match
// checks read them in combinations that a packed enum would obscure.
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct MatchPattern {
    pub(crate) key: String,
    pub(crate) variants: Vec<(String, String)>,
    pub(crate) wildcard: bool,
    pub(crate) result_ok: bool,
    pub(crate) result_error: bool,
    /// RFC-0056 D4: `some`/`none` arms take the Result-match slot — the
    /// sealed-exhaustiveness demand does not apply to Option matches in v0
    /// (same precedent as Result matches).
    pub(crate) option_some: bool,
    pub(crate) option_none: bool,
    pub(crate) range: TextRange,
}

pub(crate) fn check_match(
    line_index: usize,
    function: &FunctionDefinition,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    facts: &mut Vec<SemanticFact>,
) {
    let line = &function.body[line_index];
    let patterns = collect_match_patterns(line_index, function);
    if patterns.is_empty() {
        return;
    }
    facts.push(SemanticFact {
        id: FactId {
            node: line.id,
            slot: 0,
        },
        kind: SemanticFactKind::Match,
        name: format!("{}.match", function.name),
        ty: None,
        range: line.range,
    });

    let Some(covered) = unique_covered_patterns(&patterns, diagnostics) else {
        return;
    };

    let is_error_map = function.body[..line_index].iter().any(|candidate| {
        candidate.depth < line.depth
            && candidate
                .tokens
                .iter()
                .any(|token| token.text == "map_error")
    });
    let is_result_match = patterns
        .iter()
        .any(|pattern| pattern.result_ok || pattern.result_error);
    let is_option_match = patterns
        .iter()
        .any(|pattern| pattern.option_some || pattern.option_none);
    let enum_names = ordered_enum_names(&patterns);
    let wildcard = patterns.iter().find(|pattern| pattern.wildcard);

    if is_error_map {
        check_error_map(line, &patterns, &enum_names, wildcard, model, diagnostics);
        return;
    }

    if let Some(wildcard) = wildcard {
        check_sealed_wildcard(wildcard, &patterns, &enum_names, model, diagnostics);
        return;
    }

    if is_result_match || is_option_match {
        return;
    }
    check_match_exhaustiveness(line, &patterns, &enum_names, &covered, model, diagnostics);
}

pub(crate) fn check_error_map(
    line: &Line,
    patterns: &[MatchPattern],
    enum_names: &[String],
    wildcard: Option<&MatchPattern>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    let Some(enum_name) = enum_names.first() else {
        return;
    };
    let missing = missing_enum_variants(enum_name, patterns, model);
    if let Some(wildcard) = wildcard {
        if !missing.is_empty() {
            push_list_diagnostic(
                diagnostics,
                "E3103",
                "SEALED_ERROR_WILDCARD",
                format!(
                    "wildcard hides sealed error variants: {}",
                    missing.join(", ")
                ),
                "hidden",
                missing,
                wildcard.range,
            );
        }
    } else if !missing.is_empty() {
        push_list_diagnostic(
            diagnostics,
            "E3102",
            "INCOMPLETE_ERROR_MAP",
            format!("missing error mapping: {}", missing.join(", ")),
            "missing",
            missing,
            line.range,
        );
    }
}

pub(crate) fn check_sealed_wildcard(
    wildcard: &MatchPattern,
    patterns: &[MatchPattern],
    enum_names: &[String],
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    if enum_names.len() > 1 {
        push_diagnostic(
            diagnostics,
            "E3002",
            "SEALED_MATCH_WILDCARD",
            "wildcard hides sealed state/event combinations".to_owned(),
            [("hidden", "state/event combinations")],
            wildcard.range,
        );
    } else if let Some(enum_name) = enum_names.first() {
        let missing = missing_enum_variants(enum_name, patterns, model);
        if !missing.is_empty() {
            let hidden = format!("variants: {}", missing.join(", "));
            push_diagnostic(
                diagnostics,
                "E3002",
                "SEALED_MATCH_WILDCARD",
                format!("wildcard hides sealed {hidden}"),
                [("hidden", hidden.as_str())],
                wildcard.range,
            );
        }
    }
}

pub(crate) fn check_match_exhaustiveness(
    line: &Line,
    patterns: &[MatchPattern],
    enum_names: &[String],
    covered: &[String],
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    // Bool-literal matches have no enum variants: require both literals.
    if enum_names.is_empty() && patterns.iter().all(|pattern| pattern.variants.is_empty()) {
        let missing: Vec<String> = ["true", "false"]
            .into_iter()
            .filter(|literal| !covered.iter().any(|case| *case == *literal))
            .map(str::to_owned)
            .collect();
        if !missing.is_empty() {
            push_list_diagnostic(
                diagnostics,
                "E3001",
                "NON_EXHAUSTIVE_MATCH",
                format!("missing case: {}", missing.join(", ")),
                "missing",
                missing,
                line.range,
            );
        }
        return;
    }
    let missing = if enum_names.len() == 1 {
        missing_enum_variants(&enum_names[0], patterns, model)
    } else {
        product_patterns(enum_names, model)
            .into_iter()
            .filter(|pattern| !covered.contains(pattern))
            .collect()
    };
    if !missing.is_empty() {
        push_list_diagnostic(
            diagnostics,
            "E3001",
            "NON_EXHAUSTIVE_MATCH",
            format!("missing case: {}", missing.join(", ")),
            "missing",
            missing,
            line.range,
        );
    }
}

pub(crate) fn collect_match_patterns(
    line_index: usize,
    function: &FunctionDefinition,
) -> Vec<MatchPattern> {
    let line = &function.body[line_index];
    let mut patterns = Vec::new();
    for candidate in function.body.iter().skip(line_index + 1) {
        if candidate.kind == LineKind::End
            && candidate.depth == line.depth
            && candidate
                .tokens
                .get(1)
                .is_some_and(|token| token.kind == TokenKind::Match)
        {
            break;
        }
        if candidate.kind == LineKind::MatchArm && candidate.depth == line.depth + 1 {
            patterns.push(parse_match_pattern(candidate));
        }
    }
    patterns
}

pub(crate) fn unique_covered_patterns(
    patterns: &[MatchPattern],
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<Vec<String>> {
    let mut covered = Vec::new();
    for pattern in patterns {
        if !pattern.wildcard && covered.contains(&pattern.key) {
            let case_name = pattern
                .variants
                .last()
                .map_or(pattern.key.as_str(), |(_, variant)| variant.as_str());
            push_diagnostic(
                diagnostics,
                "E3003",
                "UNREACHABLE_MATCH_ARM",
                format!("match arm is already covered: {case_name}"),
                [("case", case_name)],
                pattern.range,
            );
            return None;
        }
        if !pattern.wildcard {
            covered.push(pattern.key.clone());
        }
    }
    Some(covered)
}

pub(crate) fn parse_match_pattern(line: &Line) -> MatchPattern {
    let end = line
        .tokens
        .iter()
        .rposition(|token| token.kind == TokenKind::Colon)
        .unwrap_or(line.tokens.len());
    let tokens = &line.tokens[1..end];
    let wildcard = tokens
        .first()
        .is_some_and(|token| token.kind == TokenKind::Else);
    let result_ok = tokens
        .first()
        .is_some_and(|token| token.kind == TokenKind::OkKeyword);
    let result_error = tokens
        .first()
        .is_some_and(|token| token.kind == TokenKind::ErrorKeyword);
    let option_some = tokens
        .first()
        .is_some_and(|token| token.kind == TokenKind::SomeKeyword);
    let option_none = tokens
        .first()
        .is_some_and(|token| token.kind == TokenKind::None);
    let variants: Vec<_> = tokens
        .windows(3)
        .filter(|window| window[1].kind == TokenKind::Dot)
        .map(|window| (window[0].text.clone(), window[2].text.clone()))
        .collect();
    let key = if result_ok {
        "ok".to_owned()
    } else if result_error {
        format!(
            "error:{}",
            variants
                .last()
                .map_or("<unknown>", |(_, variant)| variant.as_str())
        )
    } else if option_some {
        "some".to_owned()
    } else if option_none {
        "none".to_owned()
    } else if variants.is_empty()
        && let Some(token) = tokens
            .iter()
            .find(|token| matches!(token.kind, TokenKind::True | TokenKind::False))
    {
        token.text.clone()
    } else {
        variants
            .iter()
            .map(|(enum_name, variant)| format!("{enum_name}.{variant}"))
            .collect::<Vec<_>>()
            .join("|")
    };
    MatchPattern {
        key,
        variants,
        wildcard,
        result_ok,
        result_error,
        option_some,
        option_none,
        range: line.range,
    }
}

pub(crate) fn ordered_enum_names(patterns: &[MatchPattern]) -> Vec<String> {
    let mut names = Vec::new();
    for pattern in patterns {
        for (enum_name, _) in &pattern.variants {
            if !names.contains(enum_name) {
                names.push(enum_name.clone());
            }
        }
    }
    names
}

pub(crate) fn missing_enum_variants(
    enum_name: &str,
    patterns: &[MatchPattern],
    model: &Model,
) -> Vec<String> {
    let Some(TypeDefinition::Enum { variants }) = model.types.get(enum_name) else {
        return Vec::new();
    };
    variants
        .iter()
        .filter(|variant| {
            !patterns.iter().any(|pattern| {
                pattern
                    .variants
                    .iter()
                    .any(|(name, covered)| name == enum_name && covered == &variant.name)
            })
        })
        .map(|variant| variant.name.clone())
        .collect()
}

pub(crate) fn product_patterns(enum_names: &[String], model: &Model) -> Vec<String> {
    let mut products = vec![String::new()];
    for enum_name in enum_names {
        let Some(TypeDefinition::Enum { variants }) = model.types.get(enum_name) else {
            return Vec::new();
        };
        products = products
            .into_iter()
            .flat_map(|prefix| {
                variants.iter().map(move |variant| {
                    let item = format!("{enum_name}.{}", variant.name);
                    if prefix.is_empty() {
                        item
                    } else {
                        format!("{prefix}|{item}")
                    }
                })
            })
            .collect();
    }
    products
}

#[allow(clippy::too_many_lines)]
/// Top-level comparison/equality operator kinds (RFC-0044 infix equality
/// extended by RFC-0048, STEP-0328). `&&` is handled before this list so a
/// conjoined condition splits at the conjunction, not inside an operand.
pub(crate) const COMPARISON_KINDS: &[TokenKind] = &[
    TokenKind::EqualEqual,
    TokenKind::LessEqual,
    TokenKind::LessThan,
    TokenKind::GreaterThan,
    TokenKind::GreaterEqual,
    TokenKind::BangEqual,
];

/// The two swap-form operators (RFC-0048 §3): they evaluate their
/// source-left operand second, so v0 restricts their operands to atoms.
pub(crate) const SWAP_FORM_KINDS: &[TokenKind] = &[TokenKind::GreaterThan, TokenKind::LessEqual];

pub(crate) fn comparison_operator_text(kind: TokenKind) -> &'static str {
    const OPERATORS: [&str; COMPARISON_KINDS.len()] = ["==", "<=", "<", ">", ">=", "!="];
    COMPARISON_KINDS
        .iter()
        .position(|candidate| *candidate == kind)
        .map_or(OPERATORS[0], |index| OPERATORS[index])
}

/// RFC-0048 §7 (STEP-0328): E2025 — a non-atom operand in a `>` / `<=`
/// condition. Diagnosed at check time with the offending operand span; the
/// message names the equivalent non-swap rewrite. One diagnostic per
/// condition (the first offending operand).
pub(crate) fn check_condition_atoms(
    tokens: &[HirToken],
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    if let Some(index) = top_level_kind(tokens, TokenKind::AmpAmp) {
        check_condition_atoms(&tokens[..index], diagnostics);
        check_condition_atoms(&tokens[index + 1..], diagnostics);
        return;
    }
    let Some(index) = top_level_any(tokens, SWAP_FORM_KINDS) else {
        return;
    };
    for side in [&tokens[..index], &tokens[index + 1..]] {
        if !is_atom_operand(side) {
            let (operator, rewrite) = if tokens[index].kind == TokenKind::GreaterThan {
                (">", "b < a")
            } else {
                ("<=", "b >= a")
            };
            push_diagnostic(
                diagnostics,
                "E2025",
                "INFIX_SWAP_OPERAND_NOT_ATOM",
                format!(
                    "non-atom operand in a swap-form {operator} condition; evaluate the operand into a binding first or rewrite as {rewrite}"
                ),
                // The operator and its non-swap rewrite are the varying
                // values of this diagnostic: they used to live only in the
                // human-readable message, so a machine consumer of the
                // envelope could not recover them. The catalog template
                // renders from exactly these two arguments.
                [("operator", operator), ("rewrite", rewrite)],
                token_range(side),
            );
            return;
        }
    }
}

/// RFC-0048 §3 atom surface: integer/string/bool literals, identifier
/// bindings, and field-access chains rooted at an identifier or literal.
/// Paren-wrapped atoms stay atoms (parentheses do not change the
/// expression); calls, indexed reads and computed chains are not atoms.
pub(crate) fn is_atom_operand(tokens: &[HirToken]) -> bool {
    let mut tokens = tokens;
    while tokens.len() >= 2
        && tokens[0].kind == TokenKind::LeftParen
        && tokens[tokens.len() - 1].kind == TokenKind::RightParen
    {
        tokens = &tokens[1..tokens.len() - 1];
    }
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

#[allow(clippy::too_many_lines)] // the batch-3 comparison arms read best inline
pub(crate) fn infer_expression(
    tokens: &[HirToken],
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    // M92 (review P1-1): true when this expression is the direct argument of an
    // `I64.literal`/`U64.literal` call, so the negative-literal arm defers the
    // out-of-i64 refusal to `infer_fixed_width_call` (which emits the
    // fixed-width-specific range diagnostic).
    in_fixed_width_literal_argument: bool,
) -> Value {
    let range = token_range(tokens);
    if tokens.is_empty() {
        return unknown(range);
    }
    if tokens[0].kind == TokenKind::Await {
        let awaited = infer_expression(&tokens[1..], locals, model, diagnostics, false);
        if let Type::Generic { name, arguments } = awaited.ty
            && matches!(name.as_str(), "Future" | "Task")
            && arguments.len() == 1
        {
            return Value {
                ty: arguments[0].clone(),
                range,
                integer: None,
            };
        }
        return unknown(range);
    }
    if tokens[0].kind == TokenKind::Spawn {
        let spawned = infer_expression(&tokens[1..], locals, model, diagnostics, false);
        let result = match spawned.ty {
            Type::Generic { name, arguments } if name == "Future" && arguments.len() == 1 => {
                arguments[0].clone()
            }
            _ => Type::Unknown,
        };
        return Value {
            ty: Type::Generic {
                name: "Task".to_owned(),
                arguments: vec![result],
            },
            range,
            integer: None,
        };
    }
    if let [minus, integer] = tokens
        && minus.kind == TokenKind::Minus
        && integer.kind == TokenKind::Integer
    {
        // M92 (review P1-1): the magnitude must fit i64 or the build channel
        // rejects the constant ("Int is outside the proven i64 probe") after
        // this check channel returned `unknown`. Refuse here so check and
        // build agree; the lowerer canonicalizes in-range literals (so `-0`
        // -> "0" and `-007` -> "-7", which canonical_integer requires).
        let negated = integer
            .text
            .parse::<i128>()
            .ok()
            .and_then(i128::checked_neg);
        // M92 (review P1-1): the magnitude must fit i64, otherwise the build
        // channel would reject the constant ("Int is outside the proven i64
        // probe") after this check channel returned `unknown`. Canonicalization
        // from the parsed value (so `-0` -> "0" and `-007` -> "-7") lives in the
        // lowerer; `canonical_integer` rejects a leading zero.
        if let Some(value) = negated
            && value >= i128::from(i64::MIN)
        {
            return Value {
                ty: Type::named("Int"),
                range,
                integer: Some(value),
            };
        }
        // An out-of-range `-N` argument to `I64.literal`/`U64.literal` keeps
        // its folded value so `infer_fixed_width_call` emits the
        // fixed-width-specific range diagnostic instead of this one.
        if in_fixed_width_literal_argument {
            return Value {
                ty: Type::named("Int"),
                range,
                integer: negated,
            };
        }
        let found = format!("-{}", integer.text);
        push_diagnostic(
            diagnostics,
            "E2001",
            "TYPE_MISMATCH",
            format!("integer literal {found} is outside the i64 range"),
            [
                ("expected", "an integer literal within the i64 range"),
                ("found", found.as_str()),
            ],
            range,
        );
        return unknown(range);
    }
    // RFC-0048 (STEP-0328): `&&` splits before the comparisons it conjoins —
    // both operands are condition shapes and the result is Bool. Left-to-right
    // evaluation order and short-circuit behavior are fixed by the lowering's
    // nested-branch desugar; the condition-position operand rules live in
    // `check_condition_atoms`.
    if let Some(index) = top_level_kind(tokens, TokenKind::AmpAmp) {
        let left = infer_expression(&tokens[..index], locals, model, diagnostics, false);
        let right = infer_expression(&tokens[index + 1..], locals, model, diagnostics, false);
        require_type(&Type::named("Bool"), &left, diagnostics);
        require_type(&Type::named("Bool"), &right, diagnostics);
        return Value {
            ty: Type::named("Bool"),
            range,
            integer: None,
        };
    }
    if let Some(index) = top_level_any(tokens, COMPARISON_KINDS) {
        let left = infer_expression(&tokens[..index], locals, model, diagnostics, false);
        let right = infer_expression(&tokens[index + 1..], locals, model, diagnostics, false);
        // RFC-0047 D3 (STEP-0273): record equality/ordering is refused in
        // v0 (no consumer; field-wise comparison composes explicitly).
        // One diagnostic per comparison, on the first record-typed side.
        let record_side = [&left, &right].into_iter().find(|side| {
            matches!(&side.ty, Type::Named(name) if matches!(model.types.get(name), Some(TypeDefinition::Record { .. })))
        });
        if let Some(side) = record_side
            && let Type::Named(name) = &side.ty
        {
            let operator = comparison_operator_text(tokens[index].kind);
            push_diagnostic(
                diagnostics,
                "E2024",
                "RECORD_COMPARISON",
                format!(
                    "records of type {name} do not support {operator}; compare fields explicitly"
                ),
                // The refused operator used to live only in the message; the
                // record type name used to live only in the arguments. Both
                // are varying values of this diagnostic, so both are carried
                // as arguments and the catalog template renders from them.
                [("type", name.as_str()), ("operator", operator)],
                side.range,
            );
        }
        return Value {
            ty: Type::named("Bool"),
            range,
            integer: None,
        };
    }
    if let Some(index) = top_level_kind(tokens, TokenKind::Plus) {
        let left = infer_expression(&tokens[..index], locals, model, diagnostics, false);
        let right = infer_expression(&tokens[index + 1..], locals, model, diagnostics, false);
        if left.ty == right.ty
            && matches!(&left.ty, Type::Named(name) if matches!(name.as_str(), "I64" | "U64"))
        {
            let expected = format!("{}.checked_add", left.ty);
            push_diagnostic(
                diagnostics,
                "E2001",
                "TYPE_MISMATCH",
                format!("expected {expected}, found unchecked +"),
                [("expected", expected.as_str()), ("found", "unchecked +")],
                range,
            );
            return unknown(range);
        }
        if left.ty == Type::named("Int") && right.ty == Type::named("Int") {
            return Value {
                ty: Type::named("Int"),
                range,
                integer: left
                    .integer
                    .zip(right.integer)
                    .and_then(|(a, b)| a.checked_add(b)),
            };
        }
        // `+` is executable only on `Int` (IR `AddInt`). Text, Bool, records
        // and mixed operand pairs are a typed refusal here, so no construct
        // passes `check` and fails `build`: the lowerer emits `AddInt`
        // regardless of the operand types and the IR verifier then rejects it
        // with `TypeMismatch` (the M88 check/build divergence).
        // M102: the refusal is unconditional, mirroring M92's binary `-`. An
        // operand that infers `unknown` (for example an unresolved name)
        // cannot make the expression buildable, so gating on known operands
        // would let `"a" + undefinedName` pass `check` and fail `build`.
        let operand_ty = if left.ty == Type::named("Int") {
            right.ty.clone()
        } else {
            left.ty.clone()
        };
        let operand_text = operand_ty.to_string();
        push_diagnostic(
            diagnostics,
            "E2001",
            "TYPE_MISMATCH",
            format!("expected Int, found {operand_text}"),
            [("expected", "Int"), ("found", operand_text.as_str())],
            range,
        );
        return unknown(range);
    }
    // M92: the unchecked binary `-` has no IR operation in script-v0. The
    // lowerer refuses it as `unsupported core expression` after the check
    // channel returned `unknown` (the M88 check/build divergence class), so
    // every binary `-` is a typed refusal here, before the build channel is
    // reached. The refusal is unconditional: an operand that infers `unknown`
    // (for example an unresolved name) cannot make the expression buildable,
    // so gating on known operands would let `a - undefinedName` pass `check`
    // and fail `build`. Same-width `I64`/`U64` keep the RFC-0003
    // unchecked-arithmetic refusal verbatim; every other operand pair reports
    // the executable subtraction surface (the checked fixed-width method).
    if let Some(index) = top_level_kind(tokens, TokenKind::Minus)
        && index > 0
    // a leading minus is the unary negation handled below
    {
        let left = infer_expression(&tokens[..index], locals, model, diagnostics, false);
        let right = infer_expression(&tokens[index + 1..], locals, model, diagnostics, false);
        if left.ty == right.ty
            && matches!(&left.ty, Type::Named(name) if matches!(name.as_str(), "I64" | "U64"))
        {
            let expected = format!("{}.checked_sub", left.ty);
            push_diagnostic(
                diagnostics,
                "E2001",
                "TYPE_MISMATCH",
                format!("expected {expected}, found unchecked -"),
                [("expected", expected.as_str()), ("found", "unchecked -")],
                range,
            );
        } else {
            push_diagnostic(
                diagnostics,
                "E2001",
                "TYPE_MISMATCH",
                "expected I64.checked_sub or U64.checked_sub, found the - operator".to_owned(),
                [
                    ("expected", "I64.checked_sub or U64.checked_sub"),
                    ("found", "the - operator"),
                ],
                range,
            );
        }
        return unknown(range);
    }
    // M92: unary minus. `-N` on an integer literal folds to a negative `Int`
    // constant (the `[minus, integer]` arm above) and lowers via `ConstInt`,
    // but unary minus on any other operand has no lowering (the lowerer
    // refuses it as `unsupported core expression`), so it is a typed refusal
    // here with the same stable diagnostic and span.
    if tokens[0].kind == TokenKind::Minus && tokens.len() >= 2 {
        push_diagnostic(
            diagnostics,
            "E2001",
            "TYPE_MISMATCH",
            "expected I64.checked_sub or U64.checked_sub, found the - operator".to_owned(),
            [
                ("expected", "I64.checked_sub or U64.checked_sub"),
                ("found", "the - operator"),
            ],
            range,
        );
        return unknown(range);
    }

    if matches!(tokens[0].kind, TokenKind::Move | TokenKind::Borrow) {
        return infer_expression(&tokens[1..], locals, model, diagnostics, false);
    }
    if tokens[0].kind == TokenKind::LeftParen && matching_close(tokens, 0) == Some(tokens.len() - 1)
    {
        return infer_expression(
            &tokens[1..tokens.len() - 1],
            locals,
            model,
            diagnostics,
            false,
        );
    }
    if let Some(left) = top_level_kind(tokens, TokenKind::LeftParen)
        && matching_close(tokens, left) == Some(tokens.len() - 1)
    {
        return infer_call(tokens, left, locals, model, diagnostics);
    }
    if tokens.len() == 1 {
        let token = &tokens[0];
        return match token.kind {
            TokenKind::Integer => Value {
                ty: Type::named("Int"),
                range,
                integer: token.text.parse().ok(),
            },
            TokenKind::String => Value {
                ty: Type::named("Text"),
                range,
                integer: None,
            },
            TokenKind::True | TokenKind::False => Value {
                ty: Type::named("Bool"),
                range,
                integer: None,
            },
            // RFC-0056 D4: bare `none` is the payload-less Option case; the
            // inner type is constrained by the binding/return context at
            // lowering (`unconstrained none` refusal, the ok/error
            // precedent).
            TokenKind::None => Value {
                ty: Type::Generic {
                    name: "Option".to_owned(),
                    arguments: vec![Type::Unknown],
                },
                range,
                integer: None,
            },
            TokenKind::Identifier if token.text == "Unit" => Value {
                ty: Type::named("Unit"),
                range,
                integer: None,
            },
            TokenKind::Identifier => Value {
                ty: locals.get(&token.text).cloned().unwrap_or(Type::Unknown),
                range,
                integer: None,
            },
            _ => unknown(range),
        };
    }
    if tokens.len() == 3 && tokens[1].kind == TokenKind::Dot {
        if enum_variant(model, &tokens[0].text, &tokens[2].text).is_some() {
            return Value {
                ty: Type::named(tokens[0].text.clone()),
                range,
                integer: None,
            };
        }
        let base = infer_expression(&tokens[..1], locals, model, diagnostics, false);
        if let Type::Named(type_name) = &base.ty
            && let Some(TypeDefinition::Record { fields, .. }) = model.types.get(type_name)
            && let Some(field) = fields.get(&tokens[2].text)
        {
            return Value {
                ty: field.ty.clone(),
                range,
                integer: None,
            };
        }
        // RFC-0047 D7 (STEP-0271): dot access on a record-typed value with
        // an unknown field is a typed refusal (E2011), never a silent
        // unknown-type hole.
        if let Type::Named(type_name) = &base.ty
            && let Some(TypeDefinition::Record { .. }) = model.types.get(type_name)
        {
            push_diagnostic(
                diagnostics,
                "E2011",
                "UNKNOWN_FIELD",
                format!("unknown field: {}", tokens[2].text),
                [("field", tokens[2].text.as_str())],
                tokens[2].range,
            );
            return unknown(range);
        }
    }
    unknown(range)
}

/// RFC-0039 §2.2 (STEP-0144): resolves `receiver.method` when the receiver
/// local is capability- or resource-typed, against the declared method
/// surface. A Revision-headed capability method called without its head is
/// the revision-guard surface: E7001 owns that diagnosis
/// (`check_revision_calls`), so argument checking stands down (REV-101).
/// Returns `Some` when the call resolved (with any diagnostics), `None`
/// when the receiver is not a capability/resource.
pub(crate) fn infer_capability_or_resource_method(
    receiver_name: &str,
    method: &str,
    values: &[Value],
    range: TextRange,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<Value> {
    let receiver = locals.get(receiver_name)?;
    let Type::Named(type_name) = receiver else {
        return None;
    };
    if let Some(cap_method) = model
        .capabilities
        .get(type_name)
        .and_then(|methods| methods.get(method))
    {
        // Capability-typed parameters stay `Named` in semantics; the
        // capability table is the authority for the method surface.
        let revision_managed = cap_method.parameters.first().is_some_and(
            |parameter| matches!(&parameter.ty, Type::Named(name) if name == "Revision"),
        ) && values.len() + 1 == cap_method.parameters.len();
        if !revision_managed {
            for (parameter, value) in cap_method.parameters.iter().zip(values) {
                require_type(&parameter.ty, value, diagnostics);
            }
        }
        return Some(Value {
            ty: cap_method.returns.clone(),
            range,
            integer: None,
        });
    }
    if let Some(TypeDefinition::Resource { methods }) = model.types.get(type_name)
        && let Some(resource_method) = methods.get(method)
    {
        // The affine `using`/move discipline is enforced by the
        // resource-state facts; here only the method surface is resolved
        // and type-checked.
        for (parameter, value) in resource_method.parameters.iter().zip(values) {
            require_type(&parameter.ty, value, diagnostics);
        }
        return Some(Value {
            ty: resource_method.returns.clone(),
            range,
            integer: None,
        });
    }
    None
}

/// RFC-0039 section 2.2 (STEP-0144): the check-time value of a qualified
/// imported call, with argument types enforced against the module surface.
pub(crate) fn imported_call_value(
    imported: &ImportedFunction,
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Value {
    for (parameter, value) in imported.parameters.iter().zip(values) {
        require_type(parameter, value, diagnostics);
    }
    Value {
        ty: if imported.is_async {
            Type::Generic {
                name: "Future".to_owned(),
                arguments: vec![imported.returns.clone()],
            }
        } else {
            imported.returns.clone()
        },
        range,
        integer: None,
    }
}

/// RFC-0039 section 2.2 (STEP-0144): the value of an enum variant call,
/// with payload types enforced.
pub(crate) fn variant_call_value(
    enum_name: &str,
    variant: &VariantDefinition,
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Value {
    for (expected, value) in variant.payload.iter().zip(values) {
        require_type(expected, value, diagnostics);
    }
    Value {
        ty: Type::named(enum_name),
        range,
        integer: None,
    }
}

/// RFC-0039 section 2.2 (STEP-0144): checks a newtype/record constructor
/// call against its declared shape; enum/resource names construct nothing.
pub(crate) fn type_constructor_call(
    callee: &str,
    definition: &TypeDefinition,
    arguments: &[Argument<'_>],
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    match definition {
        TypeDefinition::Newtype { base } => {
            if let Some(value) = values.first() {
                require_type(base, value, diagnostics);
            }
        }
        TypeDefinition::Record { fields, invariant } => {
            check_record_constructor(
                callee,
                fields,
                invariant.as_ref(),
                arguments,
                values,
                range,
                diagnostics,
            );
        }
        TypeDefinition::Enum { .. } | TypeDefinition::Resource { .. } => {}
    }
}

/// RFC-0039 section 2.2 (STEP-0144): the `Float64.from_int` conversion
/// call, extracted from `infer_call` for clarity.
pub(crate) fn float_from_int_call(
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Value {
    if let Some(value) = values.first() {
        require_type(&Type::named("Int"), value, diagnostics);
    }
    Value {
        ty: Type::named("Float64"),
        range,
        integer: None,
    }
}

#[allow(clippy::too_many_lines)]
pub(crate) fn infer_call(
    tokens: &[HirToken],
    left: usize,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Value {
    let range = token_range(tokens);
    // The M5 component-call prefix (`call receiver.method(args)`) lexes as
    // a keyword; it is not part of the callee path.
    let mut callee = tokens[..left]
        .iter()
        .map(|token| token.text.as_str())
        .collect::<String>();
    if tokens[0].kind == TokenKind::Call
        && let Some(stripped) = callee.strip_prefix("call").map(str::to_owned)
    {
        callee = stripped;
    }
    let arguments = split_arguments(&tokens[left + 1..tokens.len() - 1]);
    // M92 (review P1-1): an out-of-i64 `-N` argument to `I64.literal`/`U64.literal`
    // must keep the fixed-width literal's own range diagnostic (`infer_fixed_width_call`),
    // so the negative-literal arm below is told it is a fixed-width literal argument
    // and defers the out-of-range refusal.
    let fixed_width_literal = matches!(callee.as_str(), "I64.literal" | "U64.literal");
    let values: Vec<_> = arguments
        .iter()
        .map(|argument| {
            infer_expression(
                argument.tokens,
                locals,
                model,
                diagnostics,
                fixed_width_literal,
            )
        })
        .collect();

    if let Some(result) = infer_result_constructor(&callee, &values, range) {
        return result;
    }

    if let Some(value) = infer_fixed_width_call(&callee, &values, range, diagnostics) {
        return value;
    }

    if let Some(value) = infer_stdlib_call(&callee, &values, range, diagnostics) {
        if callee == "sico.ui.poll_event" {
            if model.uses_ui_2_0 {
                check_ui_2_0_event_shape(model, diagnostics, range);
            } else if model.uses_ui_1_1 {
                check_ui_1_1_event_shape(model, diagnostics, range);
            } else {
                check_ui_event_shape(model, diagnostics, range);
            }
        } else if callee == "sico.ui.wait_event" {
            if model.uses_ui_2_0 {
                check_ui_2_0_event_shape(model, diagnostics, range);
            } else {
                check_ui_1_1_event_shape(model, diagnostics, range);
            }
        } else if callee == "sico.ui.button_role" {
            check_ui_role_shape(model, diagnostics, range);
        } else if callee == "sico.env.get" {
            check_env_error_shape(model, diagnostics, range);
        } else if callee == "sico.env.platform" {
            check_platform_tag_shape(model, diagnostics, range);
        } else if callee.starts_with("sico.fs_dir.") {
            check_fs_dir_shape(&callee, model, diagnostics, range);
        } else if callee.starts_with("sico.process.") {
            check_process_shape(&callee, model, diagnostics, range);
        }
        return value;
    }

    // RFC-0047 D5 (STEP-0274): `List[record]` monomorphs. Only record
    // types whose fields are all flat `I64`/`U64` (plus RFC-0060 pinned
    // `DirEntry` and `WalkEntry`) get an executable typing here; anything
    // else keeps its typed unknown-callee refusal.
    if let Some((operation, record)) = parse_record_list_suffix(&callee)
        && let Some(TypeDefinition::Record { fields, .. }) = model.types.get(record)
        && (fields
            .values()
            .all(|field| matches!(&field.ty, Type::Named(name) if name == "I64" || name == "U64"))
            || is_pinned_fs_dir_list_record(model, record))
    {
        return infer_record_list_call(operation, record, &values, range, diagnostics);
    }

    if callee == "collect_tasks" {
        return infer_collect_tasks(&arguments, &values, range, locals, model, diagnostics);
    }

    if callee == "Float64.from_int" {
        return float_from_int_call(&values, range, diagnostics);
    }
    if let Some(function) = model.functions.get(&callee) {
        for (parameter, value) in function.parameters.iter().zip(&values) {
            require_type(&parameter.ty, value, diagnostics);
        }
        return Value {
            ty: if function.is_async {
                Type::Generic {
                    name: "Future".to_owned(),
                    arguments: vec![function.returns.clone()],
                }
            } else {
                function.returns.clone()
            },
            range,
            integer: None,
        };
    }
    if let Some(imported) = model.imported_functions.get(&callee) {
        return imported_call_value(imported, &values, range, diagnostics);
    }
    if let Some((enum_name, variant_name)) = callee.split_once('.')
        && let Some(variant) = enum_variant(model, enum_name, variant_name)
    {
        return variant_call_value(enum_name, variant, &values, range, diagnostics);
    }
    if let Some(definition) = model.types.get(&callee) {
        type_constructor_call(&callee, definition, &arguments, &values, range, diagnostics);
        return Value {
            ty: Type::named(callee),
            range,
            integer: None,
        };
    }
    // RFC-0039 section 2.2 (STEP-0144): capability and resource method
    // calls resolve against the declared surface instead of falling
    // through as silent Unknowns.
    if let Some((receiver_name, method)) = callee.split_once('.')
        && let Some(resolved) = infer_capability_or_resource_method(
            receiver_name,
            method,
            &values,
            range,
            locals,
            model,
            diagnostics,
        )
    {
        return resolved;
    }
    // Declared tolerance (until the user-WIT slice, RFC-0039 section 2.4):
    // the M5 component-call surface (call receiver.method(...) on
    // Component[Interface] values) and the M9 stream-helper candidates
    // (stream.collect/stream.next on Stream values) have no check-time
    // model yet and keep the historical check-pass/build-refuse behavior.
    if let Some((receiver_name, _)) = callee.split_once('.')
        && matches!(
            locals.get(receiver_name),
            Some(Type::Generic { name, .. }) if matches!(name.as_str(), "Component" | "Stream")
        )
    {
        return unknown(range);
    }
    // RFC-0039 section 2.2 (STEP-0144): check-time call-target resolution.
    // An unbound callee is a typed diagnostic with the callee identity,
    // never a silent Unknown that defers to the build backend.
    push_diagnostic(
        diagnostics,
        "E2031",
        "UNRESOLVED_CALL_TARGET",
        format!("unresolved call target {callee}"),
        [("callee", callee.as_str())],
        range,
    );
    unknown(range)
}

/// RFC-0056 D5: the `ui_event` host-surface enum must be declared with the
/// pinned shape `click(U64) | select(U64, U64) | closed` (name, order and
/// payload types exactly). A missing declaration or any mismatch is the
/// typed refusal `E2028 HOST_ENUM_SHAPE_MISMATCH`; nothing is guessed.
fn check_ui_role_shape(model: &Model, diagnostics: &mut Vec<SemanticDiagnostic>, range: TextRange) {
    let valid = matches!(
        model.types.get("ui_role"),
        Some(TypeDefinition::Enum { variants })
            if variants.len() == 2
                && variants[0].name == "primary"
                && variants[0].payload.is_empty()
                && variants[1].name == "secondary"
                && variants[1].payload.is_empty()
    );
    if !valid {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "enum ui_role must be declared as case primary, case secondary".to_owned(),
            [("enum", "ui_role")],
            range,
        );
    }
}

pub(crate) fn check_ui_event_shape(
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
) {
    check_ui_event_shape_impl(model, diagnostics, range, false, false);
}

fn check_ui_1_1_event_shape(
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
) {
    check_ui_event_shape_impl(model, diagnostics, range, true, false);
}

fn check_ui_2_0_event_shape(
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
) {
    check_ui_event_shape_impl(model, diagnostics, range, true, true);
}

fn check_ui_event_shape_impl(
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
    extended: bool,
    allow_v2: bool,
) {
    const V1: [(&str, &[&str]); 3] = [
        ("click", &["U64"]),
        ("select", &["U64", "U64"]),
        ("closed", &[]),
    ];
    const V1_1: [(&str, &[&str]); 4] = [
        ("click", &["U64"]),
        ("select", &["U64", "U64"]),
        ("closed", &[]),
        ("focus", &["U64"]),
    ];
    const V2_0: [(&str, &[&str]); 9] = [
        ("click", &["U64"]),
        ("select", &["U64", "U64"]),
        ("closed", &[]),
        ("focus", &["U64"]),
        ("text_change", &["Text"]),
        ("text_submit", &["Text"]),
        ("toggle", &["U64"]),
        ("slider_change", &["I64"]),
        ("tab_change", &["U64"]),
    ];
    let matches_shape = |pinned: &[(&str, &[&str])]| match model.types.get("ui_event") {
        Some(TypeDefinition::Enum { variants }) => {
            variants.len() == pinned.len()
                && variants
                    .iter()
                    .zip(pinned)
                    .all(|(declared, (name, payload))| {
                        declared.name == *name
                            && declared.payload.len() == payload.len()
                            && declared.payload.iter().zip(payload.iter()).all(
                                |(ty, expected)| matches!(ty, Type::Named(got) if got == expected),
                            )
                    })
        }
        _ => false,
    };
    let valid = if allow_v2 {
        matches_shape(&V2_0) || matches_shape(&V1_1)
    } else if extended {
        matches_shape(&V1_1)
    } else {
        matches_shape(&V1)
    };
    if !valid {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            if allow_v2 {
                "enum ui_event must be declared with the pinned ui@1.1 (4-variant) or ui@2.0 (9-variant) host shape"
                    .to_owned()
            } else if extended {
                "enum ui_event must be declared with the pinned ui@1.1 host shape: \
                 case click(id: U64), case select(handle: U64, index: U64), case closed, case focus(id: U64)"
                    .to_owned()
            } else {
                "enum ui_event must be declared with the pinned host shape: \
                 case click(id: U64), case select(handle: U64, index: U64), case closed"
                    .to_owned()
            },
            [("enum", "ui_event")],
            range,
        );
    }
}

fn enum_matches_pinned(model: &Model, enum_name: &str, expected_variants: &[&str]) -> bool {
    matches!(
        model.types.get(enum_name),
        Some(TypeDefinition::Enum { variants })
            if variants.len() == expected_variants.len()
                && variants.iter().zip(expected_variants).all(|(declared, expected)| {
                    declared.name == *expected && declared.payload.is_empty()
                })
    )
}

/// RFC-0062 & Tower Ruling 1 (S3): `EnvError` must be declared with the pinned
/// host enum shape `Denied | InvalidInput | ResourceLimit | Io` (exact order,
/// zero payload). Any missing declaration or mismatch is `E2028`.
fn check_env_error_shape(
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
) {
    const VARIANTS: [&str; 4] = ["Denied", "InvalidInput", "ResourceLimit", "Io"];
    if !enum_matches_pinned(model, "EnvError", &VARIANTS) {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "enum EnvError must be declared with the pinned host shape: \
             case Denied, case InvalidInput, case ResourceLimit, case Io"
                .to_owned(),
            [("enum", "EnvError")],
            range,
        );
    }
}

/// RFC-0062 & Tower Ruling 1 (S4): `EnvOs`, `EnvArch`, and `PlatformTag` must
/// be declared with the pinned host shapes in exact variant/field order.
fn check_platform_tag_shape(
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
) {
    const OS_VARIANTS: [&str; 4] = ["Windows", "Linux", "Macos", "Unknown"];
    const ARCH_VARIANTS: [&str; 3] = ["X86_64", "Aarch64", "Unknown"];
    if !enum_matches_pinned(model, "EnvOs", &OS_VARIANTS) {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "enum EnvOs must be declared with the pinned host shape: \
             case Windows, case Linux, case Macos, case Unknown"
                .to_owned(),
            [("enum", "EnvOs")],
            range,
        );
    }
    if !enum_matches_pinned(model, "EnvArch", &ARCH_VARIANTS) {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "enum EnvArch must be declared with the pinned host shape: \
             case X86_64, case Aarch64, case Unknown"
                .to_owned(),
            [("enum", "EnvArch")],
            range,
        );
    }
    let valid_record = match model.types.get("PlatformTag") {
        Some(TypeDefinition::Record { fields, .. }) => {
            fields.len() == 2
                && match (fields.get("os"), fields.get("cpu")) {
                    (Some(os), Some(cpu)) => {
                        matches!(&os.ty, Type::Named(name) if name == "EnvOs")
                            && matches!(&cpu.ty, Type::Named(name) if name == "EnvArch")
                            && os.range.start() < cpu.range.start()
                    }
                    _ => false,
                }
        }
        _ => false,
    };
    if !valid_record {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "record PlatformTag must be declared with the pinned host shape: \
             field os: EnvOs, field cpu: EnvArch"
                .to_owned(),
            [("record", "PlatformTag")],
            range,
        );
    }
}

fn record_matches_pinned(model: &Model, record_name: &str, expected: &[(&str, &str)]) -> bool {
    let expected: Vec<(&str, Type)> = expected
        .iter()
        .map(|(field_name, type_name)| (*field_name, Type::named(*type_name)))
        .collect();
    record_matches_pinned_types(model, record_name, &expected)
}

fn record_matches_pinned_types(
    model: &Model,
    record_name: &str,
    expected: &[(&str, Type)],
) -> bool {
    let Some(TypeDefinition::Record { fields, .. }) = model.types.get(record_name) else {
        return false;
    };
    if fields.len() != expected.len() {
        return false;
    }
    let mut prev_start = None;
    for (field_name, expected_type) in expected {
        let Some(field) = fields.get(*field_name) else {
            return false;
        };
        if &field.ty != expected_type {
            return false;
        }
        let start = field.range.start();
        if let Some(prev) = prev_start
            && start <= prev
        {
            return false;
        }
        prev_start = Some(start);
    }
    true
}

fn is_pinned_fs_dir_list_record(model: &Model, record_name: &str) -> bool {
    const ENTRY_KIND_VARIANTS: [&str; 3] = ["File", "Directory", "Symlink"];
    enum_matches_pinned(model, "EntryKind", &ENTRY_KIND_VARIANTS)
        && match record_name {
            "DirEntry" => record_matches_pinned(
                model,
                "DirEntry",
                &[("name", "Text"), ("kind", "EntryKind")],
            ),
            "WalkEntry" => record_matches_pinned(
                model,
                "WalkEntry",
                &[
                    ("relative_path", "Text"),
                    ("kind", "EntryKind"),
                    ("size", "U64"),
                ],
            ),
            _ => false,
        }
}

/// RFC-0060 (M27 Gate 2): validates the pinned source types required by each
/// `sico.fs_dir.*` call (`EntryKind`, `DirError`, `ListOptions`, `WalkOptions`,
/// `DirEntry`, `FileInfo`, `WalkEntry`). Any missing declaration or shape/order
/// mismatch triggers `E2028`.
#[allow(clippy::too_many_lines)]
fn check_fs_dir_shape(
    callee: &str,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
) {
    const ENTRY_KIND_VARIANTS: [&str; 3] = ["File", "Directory", "Symlink"];
    const DIR_ERROR_VARIANTS: [&str; 9] = [
        "Denied",
        "Escape",
        "NotFound",
        "NotDirectory",
        "Exists",
        "InvalidInput",
        "ResourceLimit",
        "Cancelled",
        "Io",
    ];
    if !enum_matches_pinned(model, "DirError", &DIR_ERROR_VARIANTS) {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "enum DirError must be declared with the pinned host shape: \
             case Denied, case Escape, case NotFound, case NotDirectory, case Exists, \
             case InvalidInput, case ResourceLimit, case Cancelled, case Io"
                .to_owned(),
            [("enum", "DirError")],
            range,
        );
    }
    if matches!(
        callee,
        "sico.fs_dir.list_entries" | "sico.fs_dir.stat" | "sico.fs_dir.walk"
    ) && !enum_matches_pinned(model, "EntryKind", &ENTRY_KIND_VARIANTS)
    {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "enum EntryKind must be declared with the pinned host shape: \
             case File, case Directory, case Symlink"
                .to_owned(),
            [("enum", "EntryKind")],
            range,
        );
    }
    match callee {
        "sico.fs_dir.list_entries" => {
            if !record_matches_pinned(model, "ListOptions", &[("max_entries", "U64")]) {
                push_diagnostic(
                    diagnostics,
                    "E2028",
                    "HOST_ENUM_SHAPE_MISMATCH",
                    "record ListOptions must be declared with the pinned host shape: \
                     field max_entries: U64"
                        .to_owned(),
                    [("record", "ListOptions")],
                    range,
                );
            }
            if !record_matches_pinned(
                model,
                "DirEntry",
                &[("name", "Text"), ("kind", "EntryKind")],
            ) {
                push_diagnostic(
                    diagnostics,
                    "E2028",
                    "HOST_ENUM_SHAPE_MISMATCH",
                    "record DirEntry must be declared with the pinned host shape: \
                     field name: Text, field kind: EntryKind"
                        .to_owned(),
                    [("record", "DirEntry")],
                    range,
                );
            }
        }
        "sico.fs_dir.stat" => {
            if !record_matches_pinned(model, "FileInfo", &[("kind", "EntryKind"), ("size", "U64")])
            {
                push_diagnostic(
                    diagnostics,
                    "E2028",
                    "HOST_ENUM_SHAPE_MISMATCH",
                    "record FileInfo must be declared with the pinned host shape: \
                     field kind: EntryKind, field size: U64"
                        .to_owned(),
                    [("record", "FileInfo")],
                    range,
                );
            }
        }
        "sico.fs_dir.walk" => {
            if !record_matches_pinned(
                model,
                "WalkOptions",
                &[
                    ("max_entries", "U64"),
                    ("max_depth", "U64"),
                    ("follow_symlinks", "Bool"),
                ],
            ) {
                push_diagnostic(
                    diagnostics,
                    "E2028",
                    "HOST_ENUM_SHAPE_MISMATCH",
                    "record WalkOptions must be declared with the pinned host shape: \
                     field max_entries: U64, field max_depth: U64, field follow_symlinks: Bool"
                        .to_owned(),
                    [("record", "WalkOptions")],
                    range,
                );
            }
            if !record_matches_pinned(
                model,
                "WalkEntry",
                &[
                    ("relative_path", "Text"),
                    ("kind", "EntryKind"),
                    ("size", "U64"),
                ],
            ) {
                push_diagnostic(
                    diagnostics,
                    "E2028",
                    "HOST_ENUM_SHAPE_MISMATCH",
                    "record WalkEntry must be declared with the pinned host shape: \
                     field relative_path: Text, field kind: EntryKind, field size: U64"
                        .to_owned(),
                    [("record", "WalkEntry")],
                    range,
                );
            }
        }
        _ => {}
    }
}

/// RFC-0061 (M27 Gate 3): validates the pinned source types required by each
/// `sico.process.*` call (`ProcessError`, `CaptureOptions`, `SpawnOptions`,
/// `ExitStatus`). Any missing declaration or shape/order mismatch is `E2028`.
#[allow(clippy::too_many_lines)]
fn check_process_shape(
    callee: &str,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
    range: TextRange,
) {
    const PROCESS_ERROR_VARIANTS: [&str; 8] = [
        "Denied",
        "NotFound",
        "PinMismatch",
        "InvalidInput",
        "Escape",
        "ResourceLimit",
        "Cancelled",
        "Io",
    ];
    if !enum_matches_pinned(model, "ProcessError", &PROCESS_ERROR_VARIANTS) {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "enum ProcessError must be declared with the pinned host shape: \
             case Denied, case NotFound, case PinMismatch, case InvalidInput, \
             case Escape, case ResourceLimit, case Cancelled, case Io"
                .to_owned(),
            [("enum", "ProcessError")],
            range,
        );
    }
    let list_text = Type::Generic {
        name: "List".to_owned(),
        arguments: vec![Type::named("Text")],
    };
    let option_u64 = Type::Generic {
        name: "Option".to_owned(),
        arguments: vec![Type::named("U64")],
    };
    if callee == "sico.process.run"
        && !record_matches_pinned_types(
            model,
            "CaptureOptions",
            &[
                ("alias", Type::named("Text")),
                ("argv", list_text.clone()),
                ("cwd", Type::named("Text")),
                ("env", list_text.clone()),
                ("timeout_ms", Type::named("U64")),
                ("stdin", Type::named("Bytes")),
            ],
        )
    {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "record CaptureOptions must be declared with the pinned host shape: \
             field alias: Text, field argv: List[Text], field cwd: Text, \
             field env: List[Text], field timeout_ms: U64, field stdin: Bytes"
                .to_owned(),
            [("record", "CaptureOptions")],
            range,
        );
    }
    if callee == "sico.process.spawn"
        && !record_matches_pinned_types(
            model,
            "SpawnOptions",
            &[
                ("alias", Type::named("Text")),
                ("argv", list_text.clone()),
                ("cwd", Type::named("Text")),
                ("env", list_text),
                ("timeout_ms", Type::named("U64")),
            ],
        )
    {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "record SpawnOptions must be declared with the pinned host shape: \
             field alias: Text, field argv: List[Text], field cwd: Text, \
             field env: List[Text], field timeout_ms: U64"
                .to_owned(),
            [("record", "SpawnOptions")],
            range,
        );
    }
    if matches!(callee, "sico.process.run" | "sico.process.wait")
        && !record_matches_pinned_types(
            model,
            "ExitStatus",
            &[
                ("code", Type::named("I64")),
                ("signal", option_u64),
                ("stdout", Type::named("Bytes")),
                ("stderr", Type::named("Bytes")),
                ("wall_ms", Type::named("U64")),
                ("timed_out", Type::named("Bool")),
            ],
        )
    {
        push_diagnostic(
            diagnostics,
            "E2028",
            "HOST_ENUM_SHAPE_MISMATCH",
            "record ExitStatus must be declared with the pinned host shape: \
             field code: I64, field signal: Option[U64], field stdout: Bytes, \
             field stderr: Bytes, field wall_ms: U64, field timed_out: Bool"
                .to_owned(),
            [("record", "ExitStatus")],
            range,
        );
    }
}

pub(crate) fn infer_collect_tasks(
    arguments: &[Argument<'_>],
    values: &[Value],
    range: TextRange,
    locals: &BTreeMap<String, Type>,
    model: &Model,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Value {
    let list_of = |element: Type| Type::Generic {
        name: "List".to_owned(),
        arguments: vec![element],
    };
    if arguments.len() != 2 {
        let found = format!("{} arguments", arguments.len());
        push_diagnostic(
            diagnostics,
            "E2001",
            "TYPE_MISMATCH",
            format!("expected 2 arguments, found {found}"),
            [("expected", "2 arguments"), ("found", found.as_str())],
            range,
        );
        return unknown(range);
    }
    // `order` only accepts the prelude TaskOrder literal `input` (RFC-0036 §4).
    let order = &arguments[1];
    let is_input = order.name.as_deref() == Some("order")
        && order.tokens.len() == 1
        && order.tokens[0].kind == TokenKind::Identifier
        && order.tokens[0].text == "input";
    if !is_input {
        require_type(&Type::named("TaskOrder"), &values[1], diagnostics);
    }
    let mut element = Type::Unknown;
    if let Some(elements) = list_elements(arguments[0].tokens) {
        for element_tokens in elements {
            let value = infer_expression(element_tokens, locals, model, diagnostics, false);
            let expected = Type::Generic {
                name: "Task".to_owned(),
                arguments: vec![element.clone()],
            };
            require_type(&expected, &value, diagnostics);
            if element.is_unknown()
                && let Type::Generic { name, arguments } = &value.ty
                && name == "Task"
                && arguments.len() == 1
            {
                element = arguments[0].clone();
            }
        }
    } else {
        let expected = list_of(Type::Generic {
            name: "Task".to_owned(),
            arguments: vec![Type::Unknown],
        });
        require_type(&expected, &values[0], diagnostics);
        if let Type::Generic { name, arguments } = &values[0].ty
            && name == "List"
            && arguments.len() == 1
            && let Type::Generic {
                name: inner,
                arguments: inner_arguments,
            } = &arguments[0]
            && inner == "Task"
            && inner_arguments.len() == 1
        {
            element = inner_arguments[0].clone();
        }
    }
    Value {
        ty: list_of(element),
        range,
        integer: None,
    }
}

pub(crate) fn infer_fixed_width_call(
    callee: &str,
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<Value> {
    if matches!(callee, "I64.literal" | "U64.literal") {
        if values.len() != 1 {
            let found = format!("{} arguments", values.len());
            push_diagnostic(
                diagnostics,
                "E2001",
                "TYPE_MISMATCH",
                format!("expected 1 argument, found {found}"),
                [("expected", "1 argument"), ("found", found.as_str())],
                range,
            );
            return Some(unknown(range));
        }
        let value = &values[0];
        require_type(&Type::named("Int"), value, diagnostics);
        let target = callee.trim_end_matches(".literal");
        let in_range = match (target, value.integer) {
            ("I64", Some(integer)) => i64::try_from(integer).is_ok(),
            ("U64", Some(integer)) => u64::try_from(integer).is_ok(),
            _ => false,
        };
        if !in_range {
            let expected = format!("{target} literal in range");
            let found = value.integer.map_or_else(
                || "non-literal Int".to_owned(),
                |integer| integer.to_string(),
            );
            push_diagnostic(
                diagnostics,
                "E2001",
                "TYPE_MISMATCH",
                format!("expected {expected}, found {found}"),
                [("expected", expected.as_str()), ("found", found.as_str())],
                value.range,
            );
        }
        return Some(Value {
            ty: Type::named(target),
            range,
            integer: value.integer,
        });
    }

    let (target, operation) = callee.split_once('.')?;
    if !matches!(target, "I64" | "U64")
        || !matches!(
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
        return None;
    }
    if values.len() != 2 {
        let found = format!("{} arguments", values.len());
        push_diagnostic(
            diagnostics,
            "E2001",
            "TYPE_MISMATCH",
            format!("expected 2 arguments, found {found}"),
            [("expected", "2 arguments"), ("found", found.as_str())],
            range,
        );
        return Some(unknown(range));
    }
    let fixed = Type::named(target);
    for value in values {
        require_type(&fixed, value, diagnostics);
    }
    let ty = if matches!(operation, "equal" | "less_than") {
        Type::named("Bool")
    } else if matches!(operation, "bit_and" | "bit_or" | "bit_xor" | "shl" | "shr") {
        // Bit operations are infallible and stay in the operand type
        // (STEP-0132).
        fixed
    } else {
        Type::Generic {
            name: "Result".to_owned(),
            arguments: vec![fixed, Type::named("NumericError")],
        }
    };
    Some(Value {
        ty,
        range,
        integer: None,
    })
}

/// STEP-0131 canonical `sico.map.*[K,V]` / `sico.set.*[K]` collection
/// intrinsics. The suffix grammar mirrors `sico_ir::collection_intrinsic`
/// (the authoritative compiler-side parser); `sico-semantics` lives in the
/// language module and must not depend on the compiler module, so the closed
/// grammar is intentionally duplicated here — keep the two in sync. An
/// instantiation that parses but is outside the v0 executable surface
/// (non-fixed-width `map.get` values, non-`Text` `keys`/`to_list` key
/// elements) returns `None` so the call falls through to the unknown-callee
/// diagnostic instead of an undeclared check/build gap.
/// RFC-0047 D5 (STEP-0274): parses `sico.list.{empty,length,get,append}[Ident]`
/// into its operation and record element. The five scalar element names are
/// excluded so they stay on the closed scalar grammar; anything else returns
/// `None` and keeps its typed unknown-callee refusal.
pub(crate) fn parse_record_list_suffix(callee: &str) -> Option<(&str, &str)> {
    const OPERATIONS: &[&str] = &["empty", "length", "get", "append"];
    let path = callee.strip_prefix("sico.list.")?;
    let (operation, suffix) = path.split_once('[')?;
    if !OPERATIONS.contains(&operation) || !suffix.ends_with(']') {
        return None;
    }
    let record = &suffix[..suffix.len() - 1];
    let mut chars = record.chars();
    let first = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_')
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        || matches!(record, "Text" | "Bytes" | "Bool" | "I64" | "U64")
    {
        return None;
    }
    Some((operation, record))
}

/// RFC-0047 D5 (STEP-0274): executable typing for one
/// `sico.list.{empty,length,get,append}[Record]` monomorph. The caller has
/// already established that the record exists and is flat (`I64`/`U64`
/// fields only), so every operand shape materializes here.
pub(crate) fn infer_record_list_call(
    operation: &str,
    record: &str,
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Value {
    let named = |name: &str| Type::Named(name.to_owned());
    let element = named(record);
    let list_of = Type::Generic {
        name: "List".to_owned(),
        arguments: vec![element.clone()],
    };
    let numeric_result = Type::Generic {
        name: "Result".to_owned(),
        arguments: vec![element.clone(), named("NumericError")],
    };
    let (parameters, result) = match operation {
        "empty" => (Vec::new(), list_of),
        "length" => (vec![list_of], named("U64")),
        "get" => (vec![list_of.clone(), named("U64")], numeric_result),
        "append" => (vec![list_of.clone(), element], list_of),
        _ => unreachable!("parse_record_list_suffix only yields the four list operations"),
    };
    if parameters.len() != values.len() {
        let expected = format!("{} arguments", parameters.len());
        let found = format!("{} arguments", values.len());
        push_diagnostic(
            diagnostics,
            "E2001",
            "TYPE_MISMATCH",
            format!("expected {expected}, found {found}"),
            [("expected", expected.as_str()), ("found", found.as_str())],
            range,
        );
        return unknown(range);
    }
    for (parameter, value) in parameters.iter().zip(values) {
        require_type(parameter, value, diagnostics);
    }
    Value {
        ty: result,
        range,
        integer: None,
    }
}

pub(crate) fn infer_collection_call(
    callee: &str,
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<Value> {
    let named = |name: &str| Type::Named(name.to_owned());
    let generic = |name: &str, arguments: Vec<Type>| Type::Generic {
        name: name.to_owned(),
        arguments,
    };
    let numeric_result = |ok: Type| generic("Result", vec![ok, named("NumericError")]);
    let (operation, key, value) = parse_collection_suffix(callee)?;
    let key_type = named(key);
    let list_of = |element: Type| generic("List", vec![element]);
    let map_type = |value: Option<&str>| match value {
        Some(value) => generic("Map", vec![key_type.clone(), named(value)]),
        None => generic("Set", vec![key_type.clone()]),
    };
    let (parameters, result) = match operation {
        "map.empty" | "set.empty" => {
            if !values.is_empty() {
                let found = format!("{} arguments", values.len());
                push_diagnostic(
                    diagnostics,
                    "E2001",
                    "TYPE_MISMATCH",
                    format!("expected 0 arguments, found {found}"),
                    [("expected", "0 arguments"), ("found", found.as_str())],
                    range,
                );
                return Some(unknown(range));
            }
            (Vec::new(), map_type(value.as_deref()))
        }
        "map.put" => (
            vec![
                map_type(value.as_deref()),
                key_type.clone(),
                named(value.as_deref()?),
            ],
            map_type(value.as_deref()),
        ),
        "map.get" => (
            vec![map_type(value.as_deref()), key_type],
            numeric_result(named(value.as_deref()?)),
        ),
        "map.has" | "set.has" => (vec![map_type(value.as_deref()), key_type], named("Bool")),
        // STEP-0144: set.add was previously never resolved by semantics (it
        // slipped through the silent-Unknown fallback); the surface mirrors
        // the IR registry: (set, key) -> set.
        "set.add" => (
            vec![map_type(value.as_deref()), key_type.clone()],
            map_type(value.as_deref()),
        ),
        "map.length" | "set.length" => (vec![map_type(value.as_deref())], named("U64")),
        "map.keys" | "set.to_list" => (
            vec![map_type(value.as_deref())],
            generic("List", vec![key_type]),
        ),
        "map.values" => (
            vec![map_type(value.as_deref())],
            generic("List", vec![named(value.as_deref()?)]),
        ),
        // RFC-0046 D4 (STEP-0175): numeric list monomorphs. The element is
        // the single suffix element; `List[Text]` keeps the frozen plain
        // `sico.list.*` names and is not accepted in bracket spelling.
        "list.length" => (vec![list_of(named(key))], named("U64")),
        "list.get" => (
            vec![list_of(named(key)), named("U64")],
            numeric_result(named(key)),
        ),
        "list.append" => (vec![list_of(named(key)), named(key)], list_of(named(key))),
        "list.sort" => (vec![list_of(named(key))], list_of(named(key))),
        "list.min" | "list.max" => (vec![list_of(named(key)), named(key)], named(key)),
        "list.empty" => (Vec::new(), list_of(named(key))),
        _ => return None,
    };
    if parameters.len() != values.len() {
        let expected = format!("{} arguments", parameters.len());
        let found = format!("{} arguments", values.len());
        push_diagnostic(
            diagnostics,
            "E2001",
            "TYPE_MISMATCH",
            format!("expected {expected}, found {found}"),
            [("expected", expected.as_str()), ("found", found.as_str())],
            range,
        );
        return Some(unknown(range));
    }
    for (parameter, value) in parameters.iter().zip(values) {
        require_type(parameter, value, diagnostics);
    }
    Some(Value {
        ty: result,
        range,
        integer: None,
    })
}

/// Parses one canonical suffixed collection intrinsic name, e.g.
/// `sico.map.put[Text,I64]` or `sico.set.add[I64]`, into its operation and
/// element spellings. Returns `None` for every non-canonical spelling.
pub(crate) fn parse_collection_suffix(callee: &str) -> Option<(&str, &str, Option<String>)> {
    const OPERATIONS: &[(&str, bool)] = &[
        ("map.empty", true),
        ("map.put", true),
        ("map.get", true),
        ("map.has", true),
        ("map.length", true),
        ("map.keys", true),
        ("map.values", true),
        ("set.empty", false),
        ("set.add", false),
        ("set.has", false),
        ("set.length", false),
        ("set.to_list", false),
        // RFC-0046 D4 (STEP-0175): numeric list monomorphs, one element.
        ("list.empty", false),
        ("list.length", false),
        ("list.get", false),
        ("list.append", false),
        ("list.sort", false),
        ("list.min", false),
        ("list.max", false),
    ];
    const ELEMENTS: &[&str] = &["Text", "Bytes", "Bool", "I64", "U64"];
    // STEP-0144: strip the `sico.` family prefix so the canonical
    // collection intrinsics genuinely resolve at check time (previously
    // they slipped through the silent-Unknown fallback and were only
    // resolved by the IR's own parser at lowering).
    let path = callee.strip_prefix("sico.")?;
    let (path, suffix) = path.split_once('[')?;
    if !suffix.ends_with(']') {
        return None;
    }
    let (_operation, carries_value) = OPERATIONS.iter().find(|entry| entry.0 == path)?;
    let mut elements = suffix[..suffix.len() - 1].split(',');
    let key = elements.next()?;
    if !ELEMENTS.contains(&key) {
        return None;
    }
    let value = if *carries_value {
        let value = elements.next()?;
        if !ELEMENTS.contains(&value) {
            return None;
        }
        Some(value.to_owned())
    } else {
        None
    };
    if elements.next().is_some() {
        return None;
    }
    // v0 executable surface: `map.get` materializes only the fixed-width
    // `Result[I64|U64, NumericError]` local layout; traversal helpers
    // (`map.keys`/`set.to_list`) materialize only `List[Text]`;
    // `map.values` materializes `List[V]` for the executable list element
    // set (RFC-0046 D4 adds `List[I64]`/`List[U64]`, keyed `Text` maps only
    // — no frozen corpus builds other keyed maps); numeric list monomorphs
    // carry `I64`/`U64`. Everything else returns `None` so the call falls
    // to the unknown-callee diagnostic instead of an undeclared
    // check/build gap.
    let executable = match path {
        "map.get" => matches!(value.as_deref(), Some("I64" | "U64")),
        "map.keys" | "set.to_list" => key == "Text",
        "map.values" => key == "Text" && matches!(value.as_deref(), Some("Text" | "I64" | "U64")),
        "list.length" | "list.get" | "list.append" | "list.sort" | "list.min" | "list.max" => {
            matches!(key, "I64" | "U64")
        }
        "list.empty" => matches!(key, "I64" | "U64"),
        _ => true,
    };
    if !executable {
        return None;
    }
    Some((path, key, value))
}

#[allow(clippy::too_many_lines)]
pub(crate) fn infer_stdlib_call(
    callee: &str,
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<Value> {
    if let Some(value) = infer_collection_call(callee, values, range, diagnostics) {
        return Some(value);
    }
    let named = |name: &str| Type::Named(name.to_owned());
    let generic = |name: &str, argument: Type| Type::Generic {
        name: name.to_owned(),
        arguments: vec![argument],
    };
    let list_text = || generic("List", named("Text"));
    let numeric_result = |ok: Type| Type::Generic {
        name: "Result".to_owned(),
        arguments: vec![ok, named("NumericError")],
    };
    let (parameters, result) = match callee {
        "sico.bytes.length" => (vec![named("Bytes")], named("U64")),
        "sico.bytes.concat" => (vec![named("Bytes"), named("Bytes")], named("Bytes")),
        "sico.bytes.slice" => (
            vec![named("Bytes"), named("U64"), named("U64")],
            numeric_result(named("Bytes")),
        ),
        "sico.bytes.is_utf8" => (vec![named("Bytes")], named("Bool")),
        "sico.bytes.utf8_decode" => (vec![named("Bytes")], named("Text")),
        "sico.text.encode" => (vec![named("Text")], named("Bytes")),
        "sico.text.length" | "sico.text.leading_spaces" => (vec![named("Text")], named("U64")),
        "sico.text.concat" | "sico.json.get" => (vec![named("Text"), named("Text")], named("Text")),
        "sico.text.trim" | "sico.json.quote" => (vec![named("Text")], named("Text")),
        "sico.text.contains" | "sico.text.starts_with" | "sico.text.ends_with" => {
            (vec![named("Text"), named("Text")], named("Bool"))
        }
        "sico.text.split_lines" | "sico.text.split_words" => (vec![named("Text")], list_text()),
        "sico.text.join" | "sico.list.min" | "sico.list.max" => {
            (vec![list_text(), named("Text")], named("Text"))
        }
        "sico.json.is_valid" => (vec![named("Text")], named("Bool")),

        "sico.json.has" => (vec![named("Text"), named("Text")], named("Bool")),

        "sico.list.length" => (vec![list_text()], named("U64")),
        "sico.list.get" => (
            vec![list_text(), named("U64")],
            numeric_result(named("Text")),
        ),
        // STEP-0484: arena push_chunk shares the list append shape.
        "sico.list.append" | "sico.arena.push_chunk" => {
            (vec![list_text(), named("Text")], list_text())
        }
        // RFC-0045 stdlib batch 2 (STEP-0174).
        "sico.bytes.at" => (
            vec![named("Bytes"), named("U64"), named("I64")],
            named("I64"),
        ),
        "sico.bytes.equal" => (vec![named("Bytes"), named("Bytes")], named("Bool")),
        "sico.text.compare" => (vec![named("Text"), named("Text")], named("I64")),
        "sico.text.char_at" => (
            vec![named("Text"), named("U64")],
            numeric_result(named("Text")),
        ),
        "sico.text.format" => (vec![named("Text"), list_text()], named("Text")),
        "sico.list.sort" => (vec![list_text()], list_text()),
        "sico.u64.to_text" => (vec![named("U64")], named("Text")),
        "sico.i64.to_text" => (vec![named("I64")], named("Text")),
        // STEP-0674 (M22 compact binary IR transport): I64 -> U64 bit-pattern
        // passthrough for the guest binary decoder's ULEB/SLEB arithmetic.
        "sico.u64.from_i64" => (vec![named("I64")], named("U64")),
        // STEP-0484 arena treadmill (RFC-0029 amendment): owned-arena cores.
        // STEP-0741 (RFC-0062 §Clock contract, env.wit:86-99): the S1 env
        // clock pair — no parameters, no option, no record, a plain
        // monotonic millisecond read, so no shape gate is needed here. The
        // three unimplemented env functions stay typed refusals (E2031
        // below).
        "sico.arena.enter_scratch"
        | "sico.arena.exit_scratch"
        | "sico.env.now_monotonic_ms"
        | "sico.env.elapsed_ms" => (vec![], named("U64")),
        "sico.env.list_keys" => (vec![], list_text()),
        "sico.env.get" => (
            vec![named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![
                    Type::Generic {
                        name: "Option".to_owned(),
                        arguments: vec![named("Text")],
                    },
                    named("EnvError"),
                ],
            },
        ),
        "sico.env.platform" => (vec![], named("PlatformTag")),
        // RFC-0060 (M27 Gate 2): `sico:script/fs-dir@1.2.0`.
        "sico.fs_dir.list_entries" => (
            vec![named("Text"), named("ListOptions")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![generic("List", named("DirEntry")), named("DirError")],
            },
        ),
        "sico.fs_dir.stat" => (
            vec![named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("FileInfo"), named("DirError")],
            },
        ),
        "sico.fs_dir.mkdir_all" | "sico.fs_dir.remove_file" => (
            vec![named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Unit"), named("DirError")],
            },
        ),
        "sico.fs_dir.rename" => (
            vec![named("Text"), named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Unit"), named("DirError")],
            },
        ),
        "sico.fs_dir.walk" => (
            vec![named("Text"), named("WalkOptions")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![generic("List", named("WalkEntry")), named("DirError")],
            },
        ),
        "sico.fs_dir.open_read" => (
            vec![named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("InputStream"), named("DirError")],
            },
        ),
        "sico.fs_dir.open_write" => (
            vec![named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("OutputStream"), named("DirError")],
            },
        ),
        // RFC-0061 (M27 Gate 3): `sico:script/process@1.2.0`.
        "sico.process.run" => (
            vec![named("CaptureOptions")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("ExitStatus"), named("ProcessError")],
            },
        ),
        "sico.process.spawn" => (
            vec![
                named("SpawnOptions"),
                generic("Option", named("InputStream")),
                generic("Option", named("OutputStream")),
                generic("Option", named("OutputStream")),
            ],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Child"), named("ProcessError")],
            },
        ),
        "sico.process.wait" => (
            vec![named("Child")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("ExitStatus"), named("ProcessError")],
            },
        ),
        "sico.process.kill" => (
            vec![named("Child")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Unit"), named("ProcessError")],
            },
        ),
        "sico.fs.read" => (
            vec![named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bytes"), named("Text")],
            },
        ),
        "sico.fs.exists"
        | "sico.ui.set_theme"
        | "sico.ui.set_window_title"
        | "sico.ui.tray_set"
        | "sico.ui.clipboard_write" => (
            vec![named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.fs.write" => (
            vec![named("Text"), named("Bytes")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.http.request" => (
            vec![named("Text"), named("Text"), named("Bytes")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("HttpResponse"), named("Text")],
            },
        ),
        // STEP-0136: buffered one-shot over http@0.2.0 with Host-default
        // options; the typed http-error enum surfaces as its case-name Text.
        "sico.http2.request" => (
            vec![named("Text"), named("Text"), named("Bytes")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Http2Response"), named("Text")],
            },
        ),
        // STEP-0627 (RFC-0055): flattened picker source binding — the dialog
        // returns a path only. ok side = user-selected path, EMPTY string =
        // `cancelled` (unambiguous: a dialog never selects an empty path);
        // error side = typed picker-error case name.
        "sico.picker.open" => (
            vec![named("Text"), list_text()],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Text"), named("Text")],
            },
        ),
        "sico.picker.save" => (
            vec![named("Text"), named("Text"), list_text()],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Text"), named("Text")],
            },
        ),
        // STEP-0628 (RFC-0052 §2 + Amendment A1): the source-visible
        // `sico:script/ui@1.0.0` surface, mirroring the IR table. The
        // `ui-handle` record flattens to its u64 node id and the typed
        // `ui-error` variant surfaces as its case-name Text.
        // RFC-0056 D5/D7 (STEP-0632): `poll_event` recovers its typed
        // source signature `Option[ui_event]`; the host keeps the WIT
        // `option<ui-event>` bytes unchanged (ui.wit/runner untouched).
        "sico.ui.window" => (
            vec![named("Text"), named("I64"), named("I64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.column" | "sico.ui.row" | "sico.ui.progress" | "sico.ui.card"
        | "sico.ui.divider" | "sico.ui.tabs" | "sico.ui.toast" => (
            vec![named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.text" | "sico.ui.button" | "sico.ui.checkbox" | "sico.ui.toggle"
        | "sico.ui.text_input" | "sico.ui.modal" => (
            vec![named("U64"), named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.button_role" => (
            vec![named("U64"), named("Text"), named("ui_role")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.dropdown"
        | "sico.ui.radio_group"
        | "sico.ui.nav_list"
        | "sico.ui.context_menu" => (
            vec![named("U64"), list_text()],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.image_preview" => (
            vec![named("U64"), named("U64"), named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.set_text" | "sico.ui.set_table_rows" | "sico.ui.set_tree_items" => (
            vec![named("U64"), named("Text")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.set_progress" | "sico.ui.set_scroll_offset" => (
            vec![named("U64"), named("U64"), named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.draw_image" => (
            vec![named("U64"), named("U64"), named("U64"), named("Bytes")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.run" | "sico.ui.tray_clear" => (
            vec![],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.poll_event" | "sico.ui.wait_event" => (
            if callee == "sico.ui.wait_event" {
                vec![named("U64")]
            } else {
                vec![]
            },
            Type::Generic {
                name: "Option".to_owned(),
                arguments: vec![named("ui_event")],
            },
        ),
        "sico.ui.set_enabled" | "sico.ui.set_checked" | "sico.ui.set_modal_open" => (
            vec![named("U64"), named("Bool")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.set_focus" | "sico.ui.toast_clear" | "sico.ui.set_window_state" => (
            vec![named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.slider" => (
            vec![named("U64"), named("I64"), named("I64"), named("I64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.scroll" => (
            vec![named("U64"), named("I64"), named("I64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.set_value" => (
            vec![named("U64"), named("I64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.set_active_tab" | "sico.ui.set_text_role" | "sico.ui.set_selected" => (
            vec![named("U64"), named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.badge" => (
            vec![named("U64"), named("Text"), named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.spacer" | "sico.ui.split" => (
            vec![named("U64"), named("I64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.table" => (
            vec![named("U64"), list_text(), named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.tree_view" => (
            vec![named("U64"), named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.ui.text_area" | "sico.ui.toast_push" => (
            vec![named("U64"), named("Text"), named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![
                    named(if callee == "sico.ui.text_area" {
                        "U64"
                    } else {
                        "Bool"
                    }),
                    named("Text"),
                ],
            },
        ),
        "sico.ui.open_context_menu" => (
            vec![named("U64"), named("I64"), named("I64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.ui.clipboard_read" | "sico.ui.take_dropped_files" => (
            vec![],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Text"), named("Text")],
            },
        ),
        "sico.stream.stdin" => (vec![], named("InputStream")),
        "sico.stream.stdout" | "sico.stream.stderr" => (vec![], named("OutputStream")),
        "sico.stream.read" => (
            vec![named("InputStream"), named("U64")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bytes"), named("Text")],
            },
        ),
        "sico.stream.write" => (
            vec![named("OutputStream"), named("Bytes")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.stream.flush" => (
            vec![named("OutputStream")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("Bool"), named("Text")],
            },
        ),
        "sico.stream.pump" => (
            vec![named("InputStream"), named("OutputStream")],
            Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![named("U64"), named("Text")],
            },
        ),
        "sico.stream.close_input" => (vec![named("InputStream")], named("Bool")),
        "sico.stream.close_output" => (vec![named("OutputStream")], named("Bool")),
        _ => return None,
    };
    for (parameter, value) in parameters.iter().zip(values) {
        require_type(parameter, value, diagnostics);
    }
    Some(Value {
        ty: result,
        range,
        integer: None,
    })
}

pub(crate) fn infer_result_constructor(
    callee: &str,
    values: &[Value],
    range: TextRange,
) -> Option<Value> {
    let value_type = values.first().map_or_else(
        || {
            if callee == "ok" {
                Type::named("Unit")
            } else {
                Type::Unknown
            }
        },
        |value| value.ty.clone(),
    );
    if callee == "some" {
        // RFC-0056 D4: `some(x)` mirrors `ok(x)` — the payload type comes
        // from the argument; the Option's full type is constrained by the
        // binding/return context at lowering.
        return Some(Value {
            ty: Type::Generic {
                name: "Option".to_owned(),
                arguments: vec![value_type],
            },
            range,
            integer: None,
        });
    }
    let arguments = match callee {
        "ok" => vec![value_type, Type::Unknown],
        "error" => vec![Type::Unknown, value_type],
        _ => return None,
    };
    Some(Value {
        ty: Type::Generic {
            name: "Result".to_owned(),
            arguments,
        },
        range,
        integer: None,
    })
}

pub(crate) fn check_record_constructor(
    record: &str,
    fields: &BTreeMap<String, FieldDefinition>,
    invariant: Option<&Invariant>,
    arguments: &[Argument<'_>],
    values: &[Value],
    range: TextRange,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    let mut provided = BTreeMap::new();
    for (argument, value) in arguments.iter().zip(values) {
        let Some(name) = &argument.name else {
            continue;
        };
        if let Some(field) = fields.get(name) {
            // RFC-0047 D7 (STEP-0271): a duplicate literal field is a
            // typed refusal (E2021), never a silent last-write-wins.
            if provided.insert(name.clone(), value.clone()).is_some() {
                push_diagnostic(
                    diagnostics,
                    "E2021",
                    "DUPLICATE_FIELD",
                    format!("duplicate field: {name}"),
                    [("field", name.as_str())],
                    argument.tokens.first().map_or(range, |token| token.range),
                );
            }
            require_type(&field.ty, value, diagnostics);
        } else {
            push_diagnostic(
                diagnostics,
                "E2011",
                "UNKNOWN_FIELD",
                format!("unknown field: {name}"),
                [("field", name.as_str())],
                argument.tokens.first().map_or(range, |token| token.range),
            );
        }
    }
    for (name, field) in fields {
        if !provided.contains_key(name) {
            push_diagnostic(
                diagnostics,
                "E2010",
                "MISSING_FIELD",
                format!("missing field: {name}"),
                [("field", name.as_str())],
                TextRange::empty(range.end()),
            );
            let _ = field.range;
        }
    }
    if let Some(invariant) = invariant
        && let (Some(left), Some(right)) = (
            provided
                .get(&invariant.left)
                .and_then(|value| value.integer),
            provided
                .get(&invariant.right)
                .and_then(|value| value.integer),
        )
        && left > right
    {
        push_diagnostic(
            diagnostics,
            "E2020",
            "INVARIANT_VIOLATION",
            format!("{record} invariant is false: {}", invariant.expression),
            [
                ("record", record),
                ("expression", invariant.expression.as_str()),
            ],
            range,
        );
    }
}

pub(crate) fn require_type(
    expected: &Type,
    value: &Value,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    if types_compatible(expected, &value.ty) {
        return;
    }
    let expected_name = expected.to_string();
    let found_name = value.ty.to_string();
    let numeric = matches!(expected, Type::Named(name) if matches!(name.as_str(), "Float32" | "Float64" | "I64" | "U64"))
        && value.ty == Type::named("Int");
    let (code, key, message) = if numeric {
        (
            "E2002",
            "IMPLICIT_NUMERIC_CONVERSION",
            format!("expected {expected_name}, found {found_name}; convert explicitly"),
        )
    } else {
        (
            "E2001",
            "TYPE_MISMATCH",
            format!("expected {expected_name}, found {found_name}"),
        )
    };
    push_diagnostic(
        diagnostics,
        code,
        key,
        message,
        [
            ("expected", expected_name.as_str()),
            ("found", found_name.as_str()),
        ],
        value.range,
    );
}

pub(crate) fn types_compatible(left: &Type, right: &Type) -> bool {
    match (left, right) {
        (Type::Unknown, _) | (_, Type::Unknown) => true,
        (Type::Named(left), Type::Named(right)) => left == right,
        (
            Type::Generic {
                name: left_name,
                arguments: left_arguments,
            },
            Type::Generic {
                name: right_name,
                arguments: right_arguments,
            },
        ) => {
            left_name == right_name
                && left_arguments.len() == right_arguments.len()
                && left_arguments
                    .iter()
                    .zip(right_arguments)
                    .all(|(left, right)| types_compatible(left, right))
        }
        _ => false,
    }
}

pub(crate) fn result_parts(ty: &Type) -> Option<(&Type, &Type)> {
    let Type::Generic { name, arguments } = ty else {
        return None;
    };
    if name != "Result" || arguments.len() != 2 {
        return None;
    }
    Some((&arguments[0], &arguments[1]))
}

pub(crate) fn enum_variant<'a>(
    model: &'a Model,
    enum_name: &str,
    variant_name: &str,
) -> Option<&'a VariantDefinition> {
    let TypeDefinition::Enum { variants } = model.types.get(enum_name)? else {
        return None;
    };
    variants.iter().find(|variant| variant.name == variant_name)
}

pub(crate) fn push_diagnostic<'a, const N: usize>(
    diagnostics: &mut Vec<SemanticDiagnostic>,
    code: &'static str,
    key: &'static str,
    message: String,
    arguments: [(&'a str, &'a str); N],
    range: TextRange,
) {
    if diagnostics.len() == MAX_SEMANTIC_DIAGNOSTICS {
        return;
    }
    diagnostics.push(SemanticDiagnostic {
        code,
        key,
        message,
        arguments: arguments
            .into_iter()
            .map(|(name, value)| (name.to_owned(), DiagnosticArgument::Text(value.to_owned())))
            .collect(),
        range,
    });
}

pub(crate) fn push_list_diagnostic(
    diagnostics: &mut Vec<SemanticDiagnostic>,
    code: &'static str,
    key: &'static str,
    message: String,
    argument_name: &str,
    values: Vec<String>,
    range: TextRange,
) {
    if diagnostics.len() == MAX_SEMANTIC_DIAGNOSTICS {
        return;
    }
    diagnostics.push(SemanticDiagnostic {
        code,
        key,
        message,
        arguments: BTreeMap::from([(argument_name.to_owned(), DiagnosticArgument::List(values))]),
        range,
    });
}

pub(crate) fn split_arguments(tokens: &[HirToken]) -> Vec<Argument<'_>> {
    split_top_level(tokens, TokenKind::Comma)
        .into_iter()
        .filter(|tokens| !tokens.is_empty())
        .map(|tokens| {
            if let Some(colon) = top_level_kind(tokens, TokenKind::Colon) {
                Argument {
                    name: tokens.first().map(|token| token.text.clone()),
                    tokens: &tokens[colon + 1..],
                }
            } else {
                Argument { name: None, tokens }
            }
        })
        .collect()
}

pub(crate) fn split_top_level(tokens: &[HirToken], separator: TokenKind) -> Vec<&[HirToken]> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut depth = 0_usize;
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket => depth += 1,
            TokenKind::RightParen | TokenKind::RightBracket => depth = depth.saturating_sub(1),
            kind if kind == separator && depth == 0 => {
                result.push(&tokens[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    result.push(&tokens[start..]);
    result
}

pub(crate) fn top_level_any(tokens: &[HirToken], kinds: &[TokenKind]) -> Option<usize> {
    let mut depth = 0_usize;
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket => {
                if depth == 0 && kinds.contains(&token.kind) {
                    return Some(index);
                }
                depth += 1;
            }
            TokenKind::RightParen | TokenKind::RightBracket => depth = depth.saturating_sub(1),
            kind if depth == 0 && kinds.contains(&kind) => return Some(index),
            _ => {}
        }
    }
    None
}

pub(crate) fn top_level_kind(tokens: &[HirToken], kind: TokenKind) -> Option<usize> {
    top_level_any(tokens, &[kind])
}

pub(crate) fn matching_close(tokens: &[HirToken], open: usize) -> Option<usize> {
    let expected = match tokens.get(open)?.kind {
        TokenKind::LeftParen => TokenKind::RightParen,
        TokenKind::LeftBracket => TokenKind::RightBracket,
        _ => return None,
    };
    let mut depth = 0_usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        if token.kind == tokens[open].kind {
            depth += 1;
        } else if token.kind == expected {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

/// M101 rework (P2-1/P2-2/P3-2): whether a `let` annotation token slice is a
/// v0 type expression — a single identifier, or `Ident[ … ]` whose matching
/// close bracket is the last token and whose every top-level generic argument
/// is itself well-formed. `resolver::parse_type` yields `Unknown` for any
/// non-identifier-led element (and `types_compatible` accepts `Unknown` as
/// compatible), so an inner shape like `(Int, Int)` in `List[(Int, Int)]`
/// would otherwise be accepted and silently dropped; a recursive predicate
/// closes that one level down.
fn annotation_is_well_formed(tokens: &[HirToken]) -> bool {
    match tokens {
        [first] => first.kind == TokenKind::Identifier,
        [first, second, ..]
            if first.kind == TokenKind::Identifier && second.kind == TokenKind::LeftBracket =>
        {
            let Some(close) = matching_close(tokens, 1) else {
                return false;
            };
            if close != tokens.len() - 1 {
                return false;
            }
            split_top_level(&tokens[2..close], TokenKind::Comma)
                .iter()
                .all(|argument| annotation_is_well_formed(argument))
        }
        _ => false,
    }
}

pub(crate) fn token_range(tokens: &[HirToken]) -> TextRange {
    match (tokens.first(), tokens.last()) {
        (Some(first), Some(last)) => TextRange::new(first.range.start(), last.range.end()),
        _ => TextRange::empty(0.into()),
    }
}

pub(crate) fn unknown(range: TextRange) -> Value {
    Value {
        ty: Type::Unknown,
        range,
        integer: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn infer(callee: &str) -> Option<Type> {
        let range = TextRange::new(sico_source::TextSize::new(0), sico_source::TextSize::new(0));
        let mut diagnostics = Vec::new();
        infer_stdlib_call(callee, &[], range, &mut diagnostics).map(|value| value.ty)
    }

    /// STEP-0741 (RFC-0062 §Clock contract): the S1 clock pair types as a
    /// plain `U64` with no parameters.
    #[test]
    fn env_clock_pair_types_as_u64() {
        assert_eq!(
            Some(Type::Named("U64".to_owned())),
            infer("sico.env.now_monotonic_ms")
        );
        assert_eq!(
            Some(Type::Named("U64".to_owned())),
            infer("sico.env.elapsed_ms")
        );
    }

    /// RFC-0062 S2–S4: `list_keys`, `get`, and `platform` resolve to their
    /// pinned source types (`List[Text]`, `Result[Option[Text], EnvError]`,
    /// `PlatformTag`); unknown `sico.env.*` names stay typed refusals
    /// (`E2031 UNRESOLVED_CALL_TARGET`).
    #[test]
    fn env_s2_s3_s4_types_and_unknown_refusal() {
        assert_eq!(
            Some(Type::Generic {
                name: "List".to_owned(),
                arguments: vec![Type::Named("Text".to_owned())],
            }),
            infer("sico.env.list_keys")
        );
        assert_eq!(
            Some(Type::Generic {
                name: "Result".to_owned(),
                arguments: vec![
                    Type::Generic {
                        name: "Option".to_owned(),
                        arguments: vec![Type::Named("Text".to_owned())],
                    },
                    Type::Named("EnvError".to_owned()),
                ],
            }),
            infer("sico.env.get")
        );
        assert_eq!(
            Some(Type::Named("PlatformTag".to_owned())),
            infer("sico.env.platform")
        );
        assert_eq!(
            infer("sico.env.bogus"),
            None,
            "unknown env function must stay a typed refusal"
        );
    }

    #[test]
    fn env_shape_mismatch_triggers_e2028() {
        let missing_env_error = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(0),
            "env_missing_err.sico",
            "function main() returns U64:\n  let _r = sico.env.get(\"K\")\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&missing_env_error).expect("analyze");
        assert!(
            analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 when EnvError is missing: {:?}",
            analysis.diagnostics
        );

        let wrong_order_env_error = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(1),
            "env_wrong_order_err.sico",
            "enum EnvError:\n  case Io\n  case Denied\n  case InvalidInput\n  case ResourceLimit\nend enum\nfunction main() returns U64:\n  let _r = sico.env.get(\"K\")\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&wrong_order_env_error).expect("analyze");
        assert!(
            analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 when EnvError order is wrong: {:?}",
            analysis.diagnostics
        );

        let payload_env_error = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(2),
            "env_payload_err.sico",
            "enum EnvError:\n  case Denied(msg: Text)\n  case InvalidInput\n  case ResourceLimit\n  case Io\nend enum\nfunction main() returns U64:\n  let _r = sico.env.get(\"K\")\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&payload_env_error).expect("analyze");
        assert!(
            analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 when EnvError variant carries payload: {:?}",
            analysis.diagnostics
        );

        let swapped_platform_fields = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(3),
            "env_swapped_platform.sico",
            "enum EnvOs:\n  case Windows\n  case Linux\n  case Macos\n  case Unknown\nend enum\nenum EnvArch:\n  case X86_64\n  case Aarch64\n  case Unknown\nend enum\nrecord PlatformTag:\n  field cpu: EnvArch\n  field os: EnvOs\nend record\nfunction main() returns U64:\n  let _p = sico.env.platform()\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&swapped_platform_fields).expect("analyze");
        assert!(
            analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 when PlatformTag field order is wrong: {:?}",
            analysis.diagnostics
        );

        let valid_env_shapes = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(4),
            "env_valid_shapes.sico",
            "enum EnvError:\n  case Denied\n  case InvalidInput\n  case ResourceLimit\n  case Io\nend enum\nenum EnvOs:\n  case Windows\n  case Linux\n  case Macos\n  case Unknown\nend enum\nenum EnvArch:\n  case X86_64\n  case Aarch64\n  case Unknown\nend enum\nrecord PlatformTag:\n  field os: EnvOs\n  field cpu: EnvArch\nend record\nfunction main() returns U64:\n  let _k = sico.env.list_keys()\n  let _g = sico.env.get(\"K\")\n  let _p = sico.env.platform()\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&valid_env_shapes).expect("analyze");
        assert!(
            !analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "unexpected E2028 for valid env shapes: {:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn poll_event_uses_v11_shape_when_module_uses_v11_intrinsic() {
        let v11_source = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(0),
            "ui_1_1_poll.sico",
            "enum ui_role:\n  case primary\n  case secondary\nend enum\nenum ui_event:\n  case click(id: U64)\n  case select(handle: U64, index: U64)\n  case closed\n  case focus(id: U64)\nend enum\nfunction main() returns U64:\n  match sico.ui.window(\"t\", I64.literal(100), I64.literal(100)):\n    case ok(w):\n      let b = sico.ui.button_role(w, \"ok\", ui_role.primary)\n      let ev = sico.ui.poll_event()\n      return U64.literal(0)\n    case err(_):\n      return U64.literal(1)\n  end match\nend function\n",
        )
        .expect("v1.1 source");
        let analysis = crate::analyze(&v11_source).expect("analyze v1.1");
        assert!(
            !analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "unexpected E2028 for ui@1.1 poll_event: {:?}",
            analysis.diagnostics
        );

        let v10_with_4_variants = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(0),
            "ui_1_0_poll_bad.sico",
            "enum ui_event:\n  case click(id: U64)\n  case select(handle: U64, index: U64)\n  case closed\n  case focus(id: U64)\nend enum\nfunction main() returns U64:\n  let ev = sico.ui.poll_event()\n  return U64.literal(0)\nend function\n",
        )
        .expect("v1.0 source");
        let analysis_v10 = crate::analyze(&v10_with_4_variants).expect("analyze v1.0");
        assert!(
            analysis_v10.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 for v1.0 poll_event with 4-variant ui_event: {:?}",
            analysis_v10.diagnostics
        );
    }

    #[test]
    fn fs_dir_shape_checks_and_unit_result_coverage() {
        let missing_dir_error = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(0),
            "fs_dir_missing_err.sico",
            "function main() returns U64:\n  let _r = sico.fs_dir.mkdir_all(\"sub\")\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&missing_dir_error).expect("analyze");
        assert!(
            analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 when DirError is missing: {:?}",
            analysis.diagnostics
        );

        let wrong_dir_error = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(1),
            "fs_dir_wrong_err.sico",
            "enum DirError:\n  case Io\n  case Denied\nend enum\nfunction main() returns U64:\n  let _r = sico.fs_dir.remove_file(\"a\")\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&wrong_dir_error).expect("analyze");
        assert!(
            analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 when DirError variants are wrong: {:?}",
            analysis.diagnostics
        );

        let swapped_walk_opts = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(2),
            "fs_dir_swapped_walk_opts.sico",
            "enum EntryKind:\n  case File\n  case Directory\n  case Symlink\nend enum\nenum DirError:\n  case Denied\n  case Escape\n  case NotFound\n  case NotDirectory\n  case Exists\n  case InvalidInput\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord WalkOptions:\n  field max_depth: U64\n  field max_entries: U64\n  field follow_symlinks: Bool\nend record\nrecord WalkEntry:\n  field relative_path: Text\n  field kind: EntryKind\n  field size: U64\nend record\nfunction main() returns U64:\n  let opts = WalkOptions(max_depth: U64.literal(1), max_entries: U64.literal(10), follow_symlinks: false)\n  let _w = sico.fs_dir.walk(\".\", opts)\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&swapped_walk_opts).expect("analyze");
        assert!(
            analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 when WalkOptions field order is wrong: {:?}",
            analysis.diagnostics
        );

        let valid_fs_dir = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(3),
            "fs_dir_valid.sico",
            "enum EntryKind:\n  case File\n  case Directory\n  case Symlink\nend enum\nenum DirError:\n  case Denied\n  case Escape\n  case NotFound\n  case NotDirectory\n  case Exists\n  case InvalidInput\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord ListOptions:\n  field max_entries: U64\nend record\nrecord WalkOptions:\n  field max_entries: U64\n  field max_depth: U64\n  field follow_symlinks: Bool\nend record\nrecord DirEntry:\n  field name: Text\n  field kind: EntryKind\nend record\nrecord FileInfo:\n  field kind: EntryKind\n  field size: U64\nend record\nrecord WalkEntry:\n  field relative_path: Text\n  field kind: EntryKind\n  field size: U64\nend record\nfunction helper() returns Result[Unit, DirError]:\n  return ok()\nend function\nfunction main() returns U64:\n  match helper():\n    case ok:\n      let _d = U64.literal(0)\n    case error(_):\n      return U64.literal(1)\n  end match\n  match sico.fs_dir.mkdir_all(\"sub\"):\n    case ok(_):\n      let _k = U64.literal(0)\n    case error(_):\n      return U64.literal(2)\n  end match\n  let _rm = sico.fs_dir.remove_file(\"a\")\n  let _rn = sico.fs_dir.rename(\"a\", \"b\")\n  let _st = sico.fs_dir.stat(\"b\")\n  match sico.fs_dir.list_entries(\".\", ListOptions(max_entries: U64.literal(10))):\n    case ok(entries):\n      for entry in entries:\n        let _n = entry.name\n      end for\n    case error(_):\n      return U64.literal(3)\n  end match\n  match sico.fs_dir.walk(\".\", WalkOptions(max_entries: U64.literal(10), max_depth: U64.literal(4), follow_symlinks: false)):\n    case ok(items):\n      for item in items:\n        let _p = item.relative_path\n        let _s = item.size\n      end for\n    case error(_):\n      return U64.literal(4)\n  end match\n  let _or = sico.fs_dir.open_read(\"b\")\n  let _ow = sico.fs_dir.open_write(\"c\")\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&valid_fs_dir).expect("analyze");
        assert!(
            analysis.diagnostics.is_empty(),
            "expected zero diagnostics for valid fs_dir program: {:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn process_shape_checks_and_signatures() {
        let missing_process_error = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(0),
            "process_missing_err.sico",
            "function main() returns U64:\n  let _k = sico.process.kill\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let _ = missing_process_error;

        let wrong_order_opts = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(1),
            "process_wrong_opts.sico",
            "enum ProcessError:\n  case Denied\n  case NotFound\n  case PinMismatch\n  case InvalidInput\n  case Escape\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord CaptureOptions:\n  field argv: List[Text]\n  field alias: Text\n  field cwd: Text\n  field env: List[Text]\n  field timeout_ms: U64\n  field stdin: Bytes\nend record\nrecord ExitStatus:\n  field code: I64\n  field signal: Option[U64]\n  field stdout: Bytes\n  field stderr: Bytes\n  field wall_ms: U64\n  field timed_out: Bool\nend record\nfunction main() returns U64:\n  let opts = CaptureOptions(argv: sico.text.split_lines(\"\"), alias: \"echo\", cwd: \"\", env: sico.text.split_lines(\"\"), timeout_ms: U64.literal(0), stdin: sico.text.encode(\"\"))\n  let _r = sico.process.run(opts)\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&wrong_order_opts).expect("analyze");
        assert!(
            analysis.diagnostics.iter().any(|d| d.code == "E2028"),
            "expected E2028 when CaptureOptions field order is wrong: {:?}",
            analysis.diagnostics
        );

        let valid_process = sico_source::SourceFile::from_text(
            sico_source::SourceId::new(2),
            "process_valid.sico",
            "enum ProcessError:\n  case Denied\n  case NotFound\n  case PinMismatch\n  case InvalidInput\n  case Escape\n  case ResourceLimit\n  case Cancelled\n  case Io\nend enum\nrecord CaptureOptions:\n  field alias: Text\n  field argv: List[Text]\n  field cwd: Text\n  field env: List[Text]\n  field timeout_ms: U64\n  field stdin: Bytes\nend record\nrecord SpawnOptions:\n  field alias: Text\n  field argv: List[Text]\n  field cwd: Text\n  field env: List[Text]\n  field timeout_ms: U64\nend record\nrecord ExitStatus:\n  field code: I64\n  field signal: Option[U64]\n  field stdout: Bytes\n  field stderr: Bytes\n  field wall_ms: U64\n  field timed_out: Bool\nend record\nfunction main() returns U64:\n  let cap = CaptureOptions(alias: \"echo\", argv: sico.text.split_lines(\"\"), cwd: \"\", env: sico.text.split_lines(\"\"), timeout_ms: U64.literal(0), stdin: sico.text.encode(\"\"))\n  match sico.process.run(cap):\n    case ok(st):\n      let _c = st.code\n      let _t = st.timed_out\n    case error(_):\n      return U64.literal(1)\n  end match\n  let sp = SpawnOptions(alias: \"echo\", argv: sico.text.split_lines(\"\"), cwd: \"\", env: sico.text.split_lines(\"\"), timeout_ms: U64.literal(0))\n  match sico.process.spawn(sp, none, some(sico.stream.stdout()), none):\n    case ok(child):\n      match sico.process.kill(child):\n        case ok(_):\n          let _x = U64.literal(0)\n        case error(_):\n          return U64.literal(2)\n      end match\n      match sico.process.wait(child):\n        case ok(st2):\n          let _w = st2.wall_ms\n        case error(_):\n          return U64.literal(3)\n      end match\n    case error(_):\n      return U64.literal(4)\n  end match\n  return U64.literal(0)\nend function\n",
        )
        .expect("source");
        let analysis = crate::analyze(&valid_process).expect("analyze");
        assert!(
            analysis.diagnostics.is_empty(),
            "expected zero diagnostics for valid process program: {:?}",
            analysis.diagnostics
        );
    }
}
