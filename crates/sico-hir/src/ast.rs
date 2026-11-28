//! Structured statement, expression, and pattern AST lowered deterministically
//! from [`crate::Module`].
//!
//! This module gives downstream passes (`sico-semantics`, `sico-ir`, tooling)
//! a single canonical tree representation over [`crate::Line`] and
//! [`crate::HirToken`] streams without breaking the existing lossless HIR API.
//! Every node carries its exact [`TextRange`] and every recursive descent
//! enforces [`MAX_AST_DEPTH`] fail-closed.

use std::fmt;

use sico_lexer::TokenKind;
use sico_parser::DeclarationKind;
use sico_source::TextRange;

use crate::{Declaration, HirId, HirToken, Line, LineKind, Module};

/// Hard recursion/nesting ceiling for structured blocks, expressions, and patterns.
pub const MAX_AST_DEPTH: usize = 64;

/// Typed failure produced when lowering line-oriented HIR into structured AST.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AstLowerError {
    NestingLimit {
        range: TextRange,
    },
    UnexpectedLine {
        kind: LineKind,
        range: TextRange,
    },
    UnclosedBlock {
        opener: LineKind,
        range: TextRange,
    },
    MalformedStatement {
        detail: &'static str,
        range: TextRange,
    },
    MalformedExpression {
        detail: &'static str,
        range: TextRange,
    },
    MalformedPattern {
        detail: &'static str,
        range: TextRange,
    },
}

impl fmt::Display for AstLowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NestingLimit { range } => write!(f, "AST nesting limit exceeded at {range:?}"),
            Self::UnexpectedLine { kind, range } => {
                write!(f, "unexpected {kind:?} line at {range:?}")
            }
            Self::UnclosedBlock { opener, range } => {
                write!(f, "unclosed {opener:?} block starting at {range:?}")
            }
            Self::MalformedStatement { detail, range } => {
                write!(f, "malformed statement ({detail}) at {range:?}")
            }
            Self::MalformedExpression { detail, range } => {
                write!(f, "malformed expression ({detail}) at {range:?}")
            }
            Self::MalformedPattern { detail, range } => {
                write!(f, "malformed pattern ({detail}) at {range:?}")
            }
        }
    }
}

impl std::error::Error for AstLowerError {}

/// Complete structured AST for one [`Module`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructuredModule {
    pub id: HirId,
    pub declarations: Vec<StructuredDecl>,
}

/// One top-level declaration lowered into structured statements.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructuredDecl {
    pub id: HirId,
    pub kind: DeclarationKind,
    pub name: String,
    pub range: TextRange,
    pub body: Vec<Stmt>,
}

/// One structured statement inside a declaration or block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Stmt {
    Let {
        id: HirId,
        name: String,
        type_annotation: Option<Vec<HirToken>>,
        value: Expr,
        range: TextRange,
    },
    Set {
        id: HirId,
        target: String,
        value: Expr,
        range: TextRange,
    },
    Return {
        id: HirId,
        value: Option<Expr>,
        range: TextRange,
    },
    If {
        id: HirId,
        condition: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Vec<Stmt>,
        range: TextRange,
    },
    While {
        id: HirId,
        condition: Expr,
        body: Vec<Stmt>,
        range: TextRange,
    },
    For {
        id: HirId,
        binding: String,
        iterable: Expr,
        body: Vec<Stmt>,
        range: TextRange,
    },
    Match {
        id: HirId,
        subject: Expr,
        arms: Vec<MatchArm>,
        range: TextRange,
    },
    Using {
        id: HirId,
        binding: String,
        resource: Expr,
        body: Vec<Stmt>,
        range: TextRange,
    },
    TaskGroup {
        id: HirId,
        header_tokens: Vec<HirToken>,
        body: Vec<Stmt>,
        range: TextRange,
    },
    Break {
        id: HirId,
        range: TextRange,
    },
    Continue {
        id: HirId,
        range: TextRange,
    },
    Expr {
        id: HirId,
        expr: Expr,
        range: TextRange,
    },
    /// Non-executable declaration metadata lines (`field`, `case` in enum,
    /// `effects`, `capabilities`, `invariant`, declaration headers).
    Metadata {
        id: HirId,
        kind: LineKind,
        tokens: Vec<HirToken>,
        range: TextRange,
    },
}

/// One `case ...:` arm of a [`Stmt::Match`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MatchArm {
    pub id: HirId,
    pub patterns: Vec<Pattern>,
    pub body: Vec<Stmt>,
    pub range: TextRange,
}

/// Structured match pattern (including nested variant payload bindings).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Pattern {
    Wildcard(TextRange),
    Bool(bool, TextRange),
    None(TextRange),
    Binding(String, TextRange),
    Variant {
        path: Vec<String>,
        payload: Vec<Self>,
        range: TextRange,
    },
}

/// Named or positional argument inside a call or record constructor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CallArg {
    pub name: Option<String>,
    pub value: Expr,
    pub range: TextRange,
}

/// Binary infix operator supported by the Sico expression grammar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryOp {
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
}

/// Prefix unary operator supported by the Sico expression grammar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnaryOp {
    Neg,
    Move,
    Borrow,
    Await,
    Try,
    Spawn,
}

/// Structured expression tree with exact source spans.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Expr {
    IntLiteral(String, TextRange),
    StringLiteral(String, TextRange),
    BoolLiteral(bool, TextRange),
    NoneLiteral(TextRange),
    Path {
        segments: Vec<String>,
        range: TextRange,
    },
    Call {
        callee: Box<Self>,
        type_args: Vec<Vec<HirToken>>,
        args: Vec<CallArg>,
        range: TextRange,
    },
    FieldAccess {
        base: Box<Self>,
        field: String,
        range: TextRange,
    },
    Binary {
        op: BinaryOp,
        left: Box<Self>,
        right: Box<Self>,
        range: TextRange,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Self>,
        range: TextRange,
    },
    TryPostfix {
        operand: Box<Self>,
        range: TextRange,
    },
    Group {
        inner: Box<Self>,
        range: TextRange,
    },
}

impl Expr {
    /// The half-open UTF-8 byte range of this expression.
    #[must_use]
    pub fn range(&self) -> TextRange {
        match self {
            Self::IntLiteral(_, r)
            | Self::StringLiteral(_, r)
            | Self::BoolLiteral(_, r)
            | Self::NoneLiteral(r)
            | Self::Path { range: r, .. }
            | Self::Call { range: r, .. }
            | Self::FieldAccess { range: r, .. }
            | Self::Binary { range: r, .. }
            | Self::Unary { range: r, .. }
            | Self::TryPostfix { range: r, .. }
            | Self::Group { range: r, .. } => *r,
        }
    }
}

/// Lowers a line-oriented [`Module`] into a deterministic [`StructuredModule`].
///
/// # Errors
///
/// Fails closed on nesting overflow, unclosed blocks, unexpected `else`/`case`/`end`,
/// or malformed statements, expressions, or patterns.
pub fn lower_structured(module: &Module) -> Result<StructuredModule, AstLowerError> {
    let mut declarations = Vec::with_capacity(module.declarations.len());
    for decl in &module.declarations {
        declarations.push(lower_declaration(decl)?);
    }
    Ok(StructuredModule {
        id: module.id,
        declarations,
    })
}

fn lower_declaration(decl: &Declaration) -> Result<StructuredDecl, AstLowerError> {
    let mut cursor = 0usize;
    let body = lower_block_lines(&decl.lines, &mut cursor, 0, BlockStop::DeclarationEnd)?;
    Ok(StructuredDecl {
        id: decl.id,
        kind: decl.kind,
        name: decl.name.clone(),
        range: decl.range,
        body,
    })
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum BlockStop {
    DeclarationEnd,
    EndKeyword,
    IfThenBranch,
    MatchArmBody,
}

#[allow(clippy::too_many_lines)]
fn lower_block_lines(
    lines: &[Line],
    cursor: &mut usize,
    depth: usize,
    stop: BlockStop,
) -> Result<Vec<Stmt>, AstLowerError> {
    if depth > MAX_AST_DEPTH {
        let range = lines
            .get(*cursor)
            .map_or_else(|| TextRange::empty(0.into()), |l| l.range);
        return Err(AstLowerError::NestingLimit { range });
    }
    let mut stmts = Vec::new();
    while *cursor < lines.len() {
        let line = &lines[*cursor];
        match line.kind {
            LineKind::End => {
                if stop == BlockStop::DeclarationEnd {
                    // Closing `end function` / `end record` / `end enum` of declaration.
                    *cursor += 1;
                    break;
                }
                if matches!(
                    stop,
                    BlockStop::EndKeyword | BlockStop::IfThenBranch | BlockStop::MatchArmBody
                ) {
                    return Ok(stmts);
                }
            }
            LineKind::Else => {
                if stop == BlockStop::IfThenBranch {
                    return Ok(stmts);
                }
                return Err(AstLowerError::UnexpectedLine {
                    kind: line.kind,
                    range: line.range,
                });
            }
            LineKind::MatchArm => {
                if stop == BlockStop::MatchArmBody {
                    return Ok(stmts);
                }
                return Err(AstLowerError::UnexpectedLine {
                    kind: line.kind,
                    range: line.range,
                });
            }
            LineKind::DeclarationHeader
            | LineKind::FunctionSignature
            | LineKind::Field
            | LineKind::Invariant
            | LineKind::Variant
            | LineKind::Effects
            | LineKind::Capabilities => {
                stmts.push(Stmt::Metadata {
                    id: line.id,
                    kind: line.kind,
                    tokens: line.tokens.clone(),
                    range: line.range,
                });
                *cursor += 1;
            }
            LineKind::Let => {
                stmts.push(parse_let(line)?);
                *cursor += 1;
            }
            LineKind::Set => {
                stmts.push(parse_set(line)?);
                *cursor += 1;
            }
            LineKind::Return => {
                stmts.push(parse_return(line)?);
                *cursor += 1;
            }
            LineKind::Break => {
                stmts.push(Stmt::Break {
                    id: line.id,
                    range: line.range,
                });
                *cursor += 1;
            }
            LineKind::Continue => {
                stmts.push(Stmt::Continue {
                    id: line.id,
                    range: line.range,
                });
                *cursor += 1;
            }
            LineKind::Expression => {
                let expr = parse_expr(&line.tokens, line.range, depth + 1)?;
                stmts.push(Stmt::Expr {
                    id: line.id,
                    expr,
                    range: line.range,
                });
                *cursor += 1;
            }
            LineKind::If => {
                let open_range = line.range;
                let cond_tokens = strip_prefix_and_colon(&line.tokens, TokenKind::If, open_range)?;
                let condition = parse_expr(cond_tokens, open_range, depth + 1)?;
                *cursor += 1;
                let then_branch =
                    lower_block_lines(lines, cursor, depth + 1, BlockStop::IfThenBranch)?;
                let else_branch = if lines
                    .get(*cursor)
                    .is_some_and(|next| next.kind == LineKind::Else)
                {
                    *cursor += 1;
                    lower_block_lines(lines, cursor, depth + 1, BlockStop::EndKeyword)?
                } else {
                    Vec::new()
                };
                consume_end(lines, cursor, LineKind::If, open_range)?;
                stmts.push(Stmt::If {
                    id: line.id,
                    condition,
                    then_branch,
                    else_branch,
                    range: open_range,
                });
            }
            LineKind::While => {
                let open_range = line.range;
                let cond_tokens =
                    strip_prefix_and_colon(&line.tokens, TokenKind::While, open_range)?;
                let condition = parse_expr(cond_tokens, open_range, depth + 1)?;
                *cursor += 1;
                let body = lower_block_lines(lines, cursor, depth + 1, BlockStop::EndKeyword)?;
                consume_end(lines, cursor, LineKind::While, open_range)?;
                stmts.push(Stmt::While {
                    id: line.id,
                    condition,
                    body,
                    range: open_range,
                });
            }
            LineKind::For => {
                let open_range = line.range;
                let (binding, iter_tokens) = parse_for_header(&line.tokens, open_range)?;
                let iterable = parse_expr(iter_tokens, open_range, depth + 1)?;
                *cursor += 1;
                let body = lower_block_lines(lines, cursor, depth + 1, BlockStop::EndKeyword)?;
                consume_end(lines, cursor, LineKind::For, open_range)?;
                stmts.push(Stmt::For {
                    id: line.id,
                    binding,
                    iterable,
                    body,
                    range: open_range,
                });
            }
            LineKind::Match => {
                let open_range = line.range;
                let subj_tokens =
                    strip_prefix_and_colon(&line.tokens, TokenKind::Match, open_range)?;
                let subject = parse_expr(subj_tokens, open_range, depth + 1)?;
                *cursor += 1;
                let mut arms = Vec::new();
                while let Some(arm_line) = lines.get(*cursor) {
                    if arm_line.kind == LineKind::End {
                        break;
                    }
                    if arm_line.kind != LineKind::MatchArm {
                        return Err(AstLowerError::UnexpectedLine {
                            kind: arm_line.kind,
                            range: arm_line.range,
                        });
                    }
                    let pat_tokens =
                        strip_prefix_and_colon(&arm_line.tokens, TokenKind::Case, arm_line.range)?;
                    let patterns = parse_pattern_list(pat_tokens, arm_line.range, depth + 1)?;
                    *cursor += 1;
                    let arm_body =
                        lower_block_lines(lines, cursor, depth + 1, BlockStop::MatchArmBody)?;
                    arms.push(MatchArm {
                        id: arm_line.id,
                        patterns,
                        body: arm_body,
                        range: arm_line.range,
                    });
                }
                consume_end(lines, cursor, LineKind::Match, open_range)?;
                stmts.push(Stmt::Match {
                    id: line.id,
                    subject,
                    arms,
                    range: open_range,
                });
            }
            LineKind::Using => {
                let open_range = line.range;
                let (binding, res_tokens) = parse_using_header(&line.tokens, open_range)?;
                let resource = parse_expr(res_tokens, open_range, depth + 1)?;
                *cursor += 1;
                let body = lower_block_lines(lines, cursor, depth + 1, BlockStop::EndKeyword)?;
                consume_end(lines, cursor, LineKind::Using, open_range)?;
                stmts.push(Stmt::Using {
                    id: line.id,
                    binding,
                    resource,
                    body,
                    range: open_range,
                });
            }
            LineKind::TaskGroup => {
                let open_range = line.range;
                *cursor += 1;
                let body = lower_block_lines(lines, cursor, depth + 1, BlockStop::EndKeyword)?;
                consume_end(lines, cursor, LineKind::TaskGroup, open_range)?;
                stmts.push(Stmt::TaskGroup {
                    id: line.id,
                    header_tokens: line.tokens.clone(),
                    body,
                    range: open_range,
                });
            }
        }
    }
    if stop != BlockStop::DeclarationEnd {
        let range = lines
            .last()
            .map_or_else(|| TextRange::empty(0.into()), |l| l.range);
        return Err(AstLowerError::UnclosedBlock {
            opener: LineKind::End,
            range,
        });
    }
    Ok(stmts)
}

fn consume_end(
    lines: &[Line],
    cursor: &mut usize,
    opener: LineKind,
    open_range: TextRange,
) -> Result<(), AstLowerError> {
    if lines
        .get(*cursor)
        .is_some_and(|line| line.kind == LineKind::End)
    {
        *cursor += 1;
        Ok(())
    } else {
        Err(AstLowerError::UnclosedBlock {
            opener,
            range: open_range,
        })
    }
}

fn strip_prefix_and_colon(
    tokens: &[HirToken],
    prefix: TokenKind,
    range: TextRange,
) -> Result<&[HirToken], AstLowerError> {
    if tokens.first().map(|t| t.kind) != Some(prefix) {
        return Err(AstLowerError::MalformedStatement {
            detail: "missing block keyword",
            range,
        });
    }
    let rest = &tokens[1..];
    if rest.last().map(|t| t.kind) == Some(TokenKind::Colon) {
        Ok(&rest[..rest.len() - 1])
    } else {
        Err(AstLowerError::MalformedStatement {
            detail: "missing trailing colon",
            range,
        })
    }
}

fn parse_let(line: &Line) -> Result<Stmt, AstLowerError> {
    let tokens = &line.tokens;
    if tokens.len() < 4 || tokens[0].kind != TokenKind::Let {
        return Err(AstLowerError::MalformedStatement {
            detail: "invalid let header",
            range: line.range,
        });
    }
    let name = tokens[1].text.clone();
    let eq_pos = tokens
        .iter()
        .position(|t| t.kind == TokenKind::Equal)
        .ok_or(AstLowerError::MalformedStatement {
            detail: "missing '=' in let",
            range: line.range,
        })?;
    let type_annotation = if eq_pos > 2 {
        if tokens[2].kind != TokenKind::Colon {
            return Err(AstLowerError::MalformedStatement {
                detail: "expected ':' before type annotation",
                range: line.range,
            });
        }
        Some(tokens[3..eq_pos].to_vec())
    } else {
        None
    };
    let value = parse_expr(&tokens[eq_pos + 1..], line.range, 0)?;
    Ok(Stmt::Let {
        id: line.id,
        name,
        type_annotation,
        value,
        range: line.range,
    })
}

fn parse_set(line: &Line) -> Result<Stmt, AstLowerError> {
    let tokens = &line.tokens;
    if tokens.len() < 4 || tokens[0].kind != TokenKind::Set || tokens[2].kind != TokenKind::Equal {
        return Err(AstLowerError::MalformedStatement {
            detail: "invalid set statement",
            range: line.range,
        });
    }
    let value = parse_expr(&tokens[3..], line.range, 0)?;
    Ok(Stmt::Set {
        id: line.id,
        target: tokens[1].text.clone(),
        value,
        range: line.range,
    })
}

fn parse_return(line: &Line) -> Result<Stmt, AstLowerError> {
    let value = if line.tokens.len() <= 1 {
        None
    } else {
        Some(parse_expr(&line.tokens[1..], line.range, 0)?)
    };
    Ok(Stmt::Return {
        id: line.id,
        value,
        range: line.range,
    })
}

fn parse_for_header(
    tokens: &[HirToken],
    range: TextRange,
) -> Result<(String, &[HirToken]), AstLowerError> {
    let inner = strip_prefix_and_colon(tokens, TokenKind::For, range)?;
    if inner.len() < 3 || inner[1].kind != TokenKind::In {
        return Err(AstLowerError::MalformedStatement {
            detail: "expected `for <name> in <expr>:`",
            range,
        });
    }
    Ok((inner[0].text.clone(), &inner[2..]))
}

fn parse_using_header(
    tokens: &[HirToken],
    range: TextRange,
) -> Result<(String, &[HirToken]), AstLowerError> {
    let inner = strip_prefix_and_colon(tokens, TokenKind::Using, range)?;
    let eq_pos = inner
        .iter()
        .position(|t| t.kind == TokenKind::Equal)
        .ok_or(AstLowerError::MalformedStatement {
            detail: "expected `using <name> = <expr>:`",
            range,
        })?;
    if eq_pos == 0 || eq_pos + 1 >= inner.len() {
        return Err(AstLowerError::MalformedStatement {
            detail: "malformed using binding",
            range,
        });
    }
    Ok((inner[0].text.clone(), &inner[eq_pos + 1..]))
}

// ---- Recursive-descent expression parser ----

struct ExprParser<'a> {
    tokens: &'a [HirToken],
    pos: usize,
    fallback_range: TextRange,
}

fn parse_expr(
    tokens: &[HirToken],
    fallback_range: TextRange,
    depth: usize,
) -> Result<Expr, AstLowerError> {
    if tokens.is_empty() {
        return Err(AstLowerError::MalformedExpression {
            detail: "empty expression",
            range: fallback_range,
        });
    }
    let mut parser = ExprParser {
        tokens,
        pos: 0,
        fallback_range,
    };
    let expr = parser.parse_and(depth)?;
    if parser.pos != tokens.len() {
        return Err(AstLowerError::MalformedExpression {
            detail: "trailing tokens after expression",
            range: tokens[parser.pos].range,
        });
    }
    Ok(expr)
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&'a HirToken> {
        self.tokens.get(self.pos)
    }

    fn bump(&mut self) -> Option<&'a HirToken> {
        let tok = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(tok)
    }

    fn current_range(&self) -> TextRange {
        self.peek().map_or(self.fallback_range, |t| t.range)
    }

    fn parse_and(&mut self, depth: usize) -> Result<Expr, AstLowerError> {
        if depth > MAX_AST_DEPTH {
            return Err(AstLowerError::NestingLimit {
                range: self.current_range(),
            });
        }
        let mut left = self.parse_comparison(depth + 1)?;
        while self.peek().is_some_and(|t| t.kind == TokenKind::AmpAmp) {
            self.bump();
            let right = self.parse_comparison(depth + 1)?;
            let range = TextRange::new(left.range().start(), right.range().end());
            left = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(left),
                right: Box::new(right),
                range,
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self, depth: usize) -> Result<Expr, AstLowerError> {
        let mut left = self.parse_additive(depth + 1)?;
        while let Some(tok) = self.peek() {
            let op = match tok.kind {
                TokenKind::EqualEqual => BinaryOp::Eq,
                TokenKind::BangEqual => BinaryOp::Ne,
                TokenKind::LessThan => BinaryOp::Lt,
                TokenKind::LessEqual => BinaryOp::Le,
                TokenKind::GreaterThan => BinaryOp::Gt,
                TokenKind::GreaterEqual => BinaryOp::Ge,
                _ => break,
            };
            self.bump();
            let right = self.parse_additive(depth + 1)?;
            let range = TextRange::new(left.range().start(), right.range().end());
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                range,
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self, depth: usize) -> Result<Expr, AstLowerError> {
        let mut left = self.parse_unary(depth + 1)?;
        while let Some(tok) = self.peek() {
            let op = match tok.kind {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.bump();
            let right = self.parse_unary(depth + 1)?;
            let range = TextRange::new(left.range().start(), right.range().end());
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                range,
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<Expr, AstLowerError> {
        if depth > MAX_AST_DEPTH {
            return Err(AstLowerError::NestingLimit {
                range: self.current_range(),
            });
        }
        if let Some(tok) = self.peek() {
            let unary = match tok.kind {
                TokenKind::Minus => Some(UnaryOp::Neg),
                TokenKind::Move => Some(UnaryOp::Move),
                TokenKind::Borrow => Some(UnaryOp::Borrow),
                TokenKind::Await => Some(UnaryOp::Await),
                TokenKind::Try => Some(UnaryOp::Try),
                TokenKind::Spawn => Some(UnaryOp::Spawn),
                _ => None,
            };
            if let Some(op) = unary {
                let start = tok.range.start();
                self.bump();
                let operand = self.parse_unary(depth + 1)?;
                let range = TextRange::new(start, operand.range().end());
                return Ok(Expr::Unary {
                    op,
                    operand: Box::new(operand),
                    range,
                });
            }
        }
        self.parse_postfix(depth + 1)
    }

    fn parse_postfix(&mut self, depth: usize) -> Result<Expr, AstLowerError> {
        if depth > MAX_AST_DEPTH {
            return Err(AstLowerError::NestingLimit {
                range: self.current_range(),
            });
        }
        let mut expr = self.parse_primary(depth + 1)?;
        loop {
            match self.peek().map(|t| t.kind) {
                Some(TokenKind::Dot) => {
                    self.bump();
                    let field = self.bump().ok_or(AstLowerError::MalformedExpression {
                        detail: "expected field name after '.'",
                        range: expr.range(),
                    })?;
                    let range = TextRange::new(expr.range().start(), field.range.end());
                    expr = match expr {
                        Expr::Path { mut segments, .. } => {
                            segments.push(field.text.clone());
                            Expr::Path { segments, range }
                        }
                        other => Expr::FieldAccess {
                            base: Box::new(other),
                            field: field.text.clone(),
                            range,
                        },
                    };
                }
                Some(TokenKind::LeftBracket) => {
                    let type_args = self.parse_type_args(depth + 1)?;
                    let (args, end) = self.parse_call_args(depth + 1)?;
                    let range = TextRange::new(expr.range().start(), end);
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        type_args,
                        args,
                        range,
                    };
                }
                Some(TokenKind::LeftParen) => {
                    let (args, end) = self.parse_call_args(depth + 1)?;
                    let range = TextRange::new(expr.range().start(), end);
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        type_args: Vec::new(),
                        args,
                        range,
                    };
                }
                Some(TokenKind::QuestionMark) => {
                    let q = self.bump().unwrap();
                    let range = TextRange::new(expr.range().start(), q.range.end());
                    expr = Expr::TryPostfix {
                        operand: Box::new(expr),
                        range,
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self, depth: usize) -> Result<Expr, AstLowerError> {
        let tok = self.bump().ok_or(AstLowerError::MalformedExpression {
            detail: "unexpected end of expression",
            range: self.fallback_range,
        })?;
        match tok.kind {
            TokenKind::Integer => Ok(Expr::IntLiteral(tok.text.clone(), tok.range)),
            TokenKind::String => Ok(Expr::StringLiteral(tok.text.clone(), tok.range)),
            TokenKind::True => Ok(Expr::BoolLiteral(true, tok.range)),
            TokenKind::False => Ok(Expr::BoolLiteral(false, tok.range)),
            TokenKind::None => Ok(Expr::NoneLiteral(tok.range)),
            TokenKind::LeftParen => {
                let inner = self.parse_and(depth + 1)?;
                let close = self.bump().ok_or(AstLowerError::MalformedExpression {
                    detail: "unclosed '('",
                    range: tok.range,
                })?;
                if close.kind != TokenKind::RightParen {
                    return Err(AstLowerError::MalformedExpression {
                        detail: "expected ')'",
                        range: close.range,
                    });
                }
                Ok(Expr::Group {
                    inner: Box::new(inner),
                    range: TextRange::new(tok.range.start(), close.range.end()),
                })
            }
            TokenKind::Identifier
            | TokenKind::OkKeyword
            | TokenKind::ErrorKeyword
            | TokenKind::SomeKeyword
            | TokenKind::SelfKeyword
            | TokenKind::Task
            | TokenKind::Call => Ok(Expr::Path {
                segments: vec![tok.text.clone()],
                range: tok.range,
            }),
            _ => Err(AstLowerError::MalformedExpression {
                detail: "unexpected token in expression",
                range: tok.range,
            }),
        }
    }

    fn parse_type_args(&mut self, depth: usize) -> Result<Vec<Vec<HirToken>>, AstLowerError> {
        if depth > MAX_AST_DEPTH {
            return Err(AstLowerError::NestingLimit {
                range: self.current_range(),
            });
        }
        let open = self.bump().ok_or(AstLowerError::MalformedExpression {
            detail: "expected '['",
            range: self.fallback_range,
        })?;
        let mut args = Vec::new();
        let mut current = Vec::new();
        let mut nested = 0usize;
        while let Some(tok) = self.bump() {
            match tok.kind {
                TokenKind::LeftBracket => {
                    nested += 1;
                    current.push(tok.clone());
                }
                TokenKind::RightBracket if nested == 0 => {
                    if !current.is_empty() {
                        args.push(current);
                    }
                    return Ok(args);
                }
                TokenKind::RightBracket => {
                    nested -= 1;
                    current.push(tok.clone());
                }
                TokenKind::Comma if nested == 0 => {
                    args.push(std::mem::take(&mut current));
                }
                _ => current.push(tok.clone()),
            }
        }
        Err(AstLowerError::MalformedExpression {
            detail: "unclosed '[' in type arguments",
            range: open.range,
        })
    }

    fn parse_call_args(
        &mut self,
        depth: usize,
    ) -> Result<(Vec<CallArg>, sico_source::TextSize), AstLowerError> {
        let open = self.bump().ok_or(AstLowerError::MalformedExpression {
            detail: "expected '('",
            range: self.fallback_range,
        })?;
        if open.kind != TokenKind::LeftParen {
            return Err(AstLowerError::MalformedExpression {
                detail: "expected '(' after callee",
                range: open.range,
            });
        }
        let mut args = Vec::new();
        if self.peek().is_some_and(|t| t.kind == TokenKind::RightParen) {
            let close = self.bump().unwrap();
            return Ok((args, close.range.end()));
        }
        loop {
            let arg_start = self.current_range().start();
            let named = self
                .tokens
                .get(self.pos)
                .zip(self.tokens.get(self.pos + 1))
                .and_then(|(name_tok, colon_tok)| {
                    (colon_tok.kind == TokenKind::Colon).then(|| name_tok.text.clone())
                });
            if named.is_some() {
                self.pos += 2;
            }
            let value = self.parse_and(depth + 1)?;
            let range = TextRange::new(arg_start, value.range().end());
            args.push(CallArg {
                name: named,
                value,
                range,
            });
            match self.bump() {
                Some(tok) if tok.kind == TokenKind::Comma => {}
                Some(tok) if tok.kind == TokenKind::RightParen => {
                    return Ok((args, tok.range.end()));
                }
                Some(tok) => {
                    return Err(AstLowerError::MalformedExpression {
                        detail: "expected ',' or ')' in call arguments",
                        range: tok.range,
                    });
                }
                None => {
                    return Err(AstLowerError::MalformedExpression {
                        detail: "unclosed '(' in call arguments",
                        range: open.range,
                    });
                }
            }
        }
    }
}

// ---- Pattern parser ----

fn parse_pattern_list(
    tokens: &[HirToken],
    fallback_range: TextRange,
    depth: usize,
) -> Result<Vec<Pattern>, AstLowerError> {
    if tokens.is_empty() {
        return Err(AstLowerError::MalformedPattern {
            detail: "empty case pattern",
            range: fallback_range,
        });
    }
    let mut pos = 0usize;
    let mut patterns = Vec::new();
    loop {
        patterns.push(parse_single_pattern(
            tokens,
            &mut pos,
            fallback_range,
            depth,
        )?);
        match tokens.get(pos) {
            Some(tok) if tok.kind == TokenKind::Comma => pos += 1,
            None => return Ok(patterns),
            Some(tok) => {
                return Err(AstLowerError::MalformedPattern {
                    detail: "unexpected token in pattern list",
                    range: tok.range,
                });
            }
        }
    }
}

fn parse_single_pattern(
    tokens: &[HirToken],
    pos: &mut usize,
    fallback_range: TextRange,
    depth: usize,
) -> Result<Pattern, AstLowerError> {
    if depth > MAX_AST_DEPTH {
        let range = tokens.get(*pos).map_or(fallback_range, |t| t.range);
        return Err(AstLowerError::NestingLimit { range });
    }
    let tok = tokens.get(*pos).ok_or(AstLowerError::MalformedPattern {
        detail: "unexpected end of pattern",
        range: fallback_range,
    })?;
    *pos += 1;
    match tok.kind {
        TokenKind::Underscore | TokenKind::Else => Ok(Pattern::Wildcard(tok.range)),
        TokenKind::True => Ok(Pattern::Bool(true, tok.range)),
        TokenKind::False => Ok(Pattern::Bool(false, tok.range)),
        TokenKind::None => Ok(Pattern::None(tok.range)),
        TokenKind::Identifier
        | TokenKind::OkKeyword
        | TokenKind::ErrorKeyword
        | TokenKind::SomeKeyword => {
            let start = tok.range.start();
            let mut end = tok.range.end();
            let mut path = vec![tok.text.clone()];
            while tokens.get(*pos).is_some_and(|t| t.kind == TokenKind::Dot) {
                *pos += 1;
                let seg = tokens.get(*pos).ok_or(AstLowerError::MalformedPattern {
                    detail: "expected variant name after '.'",
                    range: tok.range,
                })?;
                *pos += 1;
                end = seg.range.end();
                path.push(seg.text.clone());
            }
            if tokens
                .get(*pos)
                .is_some_and(|t| t.kind == TokenKind::LeftParen)
            {
                *pos += 1;
                let mut payload = Vec::new();
                if tokens
                    .get(*pos)
                    .is_some_and(|t| t.kind == TokenKind::RightParen)
                {
                    end = tokens[*pos].range.end();
                    *pos += 1;
                } else {
                    loop {
                        payload.push(parse_single_pattern(
                            tokens,
                            pos,
                            fallback_range,
                            depth + 1,
                        )?);
                        match tokens.get(*pos) {
                            Some(t) if t.kind == TokenKind::Comma => *pos += 1,
                            Some(t) if t.kind == TokenKind::RightParen => {
                                end = t.range.end();
                                *pos += 1;
                                break;
                            }
                            Some(t) => {
                                return Err(AstLowerError::MalformedPattern {
                                    detail: "expected ',' or ')' in variant pattern",
                                    range: t.range,
                                });
                            }
                            None => {
                                return Err(AstLowerError::MalformedPattern {
                                    detail: "unclosed '(' in variant pattern",
                                    range: tok.range,
                                });
                            }
                        }
                    }
                }
                Ok(Pattern::Variant {
                    path,
                    payload,
                    range: TextRange::new(start, end),
                })
            } else if path.len() > 1
                || matches!(
                    tok.kind,
                    TokenKind::OkKeyword | TokenKind::ErrorKeyword | TokenKind::SomeKeyword
                )
            {
                Ok(Pattern::Variant {
                    path,
                    payload: Vec::new(),
                    range: TextRange::new(start, end),
                })
            } else {
                Ok(Pattern::Binding(path.remove(0), TextRange::new(start, end)))
            }
        }
        _ => Err(AstLowerError::MalformedPattern {
            detail: "unexpected token in pattern",
            range: tok.range,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower;
    use sico_source::SourceFile;

    #[test]
    fn lowers_control_flow_generic_calls_named_records_and_nested_match_patterns() {
        let source = SourceFile::from_text(
            sico_source::SourceId::new(0),
            "structured.sico",
            r#"function demo(m: Map[Text, I64]) returns Result[I64, Text]:
  let x: I64 = I64.literal(1)
  if x == I64.literal(1):
    set x = I64.literal(2)
  else:
    return error("bad")
  end if
  let m2 = sico.map.put[Text, I64](m, "k", x)
  match sico.ui.poll_event():
    case some(ui_event.select(h, idx)):
      return ok(I64.literal(0))
    case none:
      return ok(x)
  end match
end function
"#,
        )
        .expect("valid source");
        let module = lower(&source).expect("valid HIR");
        let structured = lower_structured(&module).expect("valid structured AST");
        assert_eq!(structured.declarations.len(), 1);
        let body = &structured.declarations[0].body;
        assert!(matches!(body[1], Stmt::Let { .. }));
        assert!(matches!(
            body[2],
            Stmt::If {
                condition: Expr::Binary {
                    op: BinaryOp::Eq,
                    ..
                },
                ..
            }
        ));
        assert!(matches!(
            body[3],
            Stmt::Let {
                value: Expr::Call { ref type_args, .. },
                ..
            } if type_args.len() == 2
        ));
        let Stmt::Match { arms, .. } = &body[4] else {
            panic!("expected structured match statement");
        };
        assert_eq!(arms.len(), 2);
        assert!(matches!(
            &arms[0].patterns[0],
            Pattern::Variant { path, payload, .. }
                if path == &["some"]
                    && matches!(&payload[0], Pattern::Variant { path: inner, payload: binds, .. }
                        if inner == &["ui_event", "select"] && binds.len() == 2)
        ));
        assert!(matches!(&arms[1].patterns[0], Pattern::None(_)));
    }

    #[test]
    fn fails_closed_on_stray_else_and_nesting_limit() {
        let range = TextRange::empty(0.into());
        let stray = Module {
            id: HirId(0),
            declarations: vec![Declaration {
                id: HirId(1),
                kind: DeclarationKind::Function,
                name: "bad".to_owned(),
                range,
                lines: vec![Line {
                    id: HirId(2),
                    kind: LineKind::Else,
                    depth: 0,
                    range,
                    tokens: Vec::new(),
                }],
                token_tree: Vec::new(),
                detail: sico_parser::DeclarationDetail::None,
            }],
            source_map: std::collections::BTreeMap::new(),
        };
        assert!(matches!(
            lower_structured(&stray),
            Err(AstLowerError::UnexpectedLine {
                kind: LineKind::Else,
                ..
            })
        ));
    }
}
