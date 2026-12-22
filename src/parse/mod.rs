pub mod ast;
pub mod errors;

use crate::{
    ctxt::{CompileCtxt, source_map::FileId},
    lex::{
        Lexer,
        span::Span,
        token::{Token, TokenKind},
    },
    parse::{
        ast::{
            AssignOp, BinOp, Block, CaseArm, ConstDecl, ConstValue, Decl, DeclInit, DeclKind,
            DeferKind, Directive, EnumMember, Expr, ExprKind, FieldAccess, File, Lit, ProcParam,
            Stmt, StmtKind, StructField, StructFieldInit, StructInitFields, TypeHint, TypeHintKind,
            UnOp, UnionMember, VarDecl,
        },
        errors::ParseError,
    },
};
use miette::NamedSource;
use std::sync::Arc;
use thin_vec::ThinVec;

pub type ParseResult<T> = Result<T, ParseError>;

/// Defines a parser, an entity that uses tokens iterator (lexer)
///  to build an AST (abstract syntax tree)
pub struct Parser<'a, 'b> {
    pub(crate) ctxt: &'a CompileCtxt,

    pub(crate) file: FileId,
    pub(crate) lexer: Lexer<'a, 'b>,

    /// Previously consumed token's span
    pub(crate) previous_span: Option<Span>,

    /// Current token under inspection
    pub(crate) current: Option<Token>,

    /// Lookahead token
    pub(crate) next: Option<Token>,
}

impl<'a, 'b> Parser<'a, 'b> {
    pub fn new(ctxt: &'a CompileCtxt, file: FileId, mut lexer: Lexer<'a, 'b>) -> ParseResult<Self> {
        let current = lexer.next().transpose()?;
        let next = lexer.next().transpose()?;

        Ok(Self {
            ctxt,
            file,
            lexer,
            previous_span: None,
            current,
            next,
        })
    }

    fn named_source(&self) -> Arc<NamedSource<String>> {
        self.ctxt.source_map.get(self.file).clone()
    }

    fn array_expr(&mut self) -> ParseResult<Expr> {
        let (span, values) =
            self.thin_sep_by(TokenKind::Comma, None, Some(TokenKind::Rbracket), |p| {
                p.expr()
            })?;

        Ok(Expr {
            span,
            kind: ExprKind::Array(values),
        })
    }

    fn tuple_expr(&mut self) -> ParseResult<Expr> {
        let (span, values) =
            self.thin_sep_by(TokenKind::Comma, None, Some(TokenKind::Rparen), |p| {
                p.expr()
            })?;

        Ok(Expr {
            span,
            kind: ExprKind::Tuple(values),
        })
    }

    fn proc_expr(&mut self, empty_params: bool) -> ParseResult<Expr> {
        let (start, params) = if empty_params {
            let start = self.prev_span()?;
            (start, vec![])
        } else {
            self.sep_by(TokenKind::Comma, None, Some(TokenKind::Bar), |p| {
                let name = p.expect(TokenKind::Id)?;
                p.expect(TokenKind::Colon)?;
                let hint = p.type_hint()?;

                Ok(ProcParam {
                    span: name.span + hint.span,
                    name: name.lexeme,
                    hint,
                })
            })?
        };

        let result = if self.check(TokenKind::Arrow) {
            self.bump()?;
            Some(self.type_hint()?)
        } else {
            None
        };

        let block = self.block()?;

        Ok(Expr {
            span: start + block.span,
            kind: ExprKind::Proc {
                params,
                result,
                block,
            },
        })
    }

    fn atom_expr(&mut self) -> ParseResult<Expr> {
        let tok = self.bump()?;
        match &tok.kind {
            TokenKind::Number => Ok(if tok.lexeme.contains("e") || tok.lexeme.contains(".") {
                Expr {
                    span: tok.span,
                    kind: ExprKind::Lit(Lit::Float(tok)),
                }
            } else {
                Expr {
                    span: tok.span,
                    kind: ExprKind::Lit(Lit::Int(tok)),
                }
            }),
            TokenKind::String => Ok(Expr {
                span: tok.span,
                kind: ExprKind::Lit(Lit::String(tok)),
            }),
            TokenKind::Char => Ok(Expr {
                span: tok.span,
                kind: ExprKind::Lit(Lit::Char(tok)),
            }),
            TokenKind::True | TokenKind::False => Ok(Expr {
                span: tok.span,
                kind: ExprKind::Lit(Lit::Bool(tok)),
            }),
            TokenKind::Nil => Ok(Expr {
                span: tok.span,
                kind: ExprKind::Lit(Lit::Nil),
            }),
            TokenKind::Id => Ok(Expr {
                span: tok.span,
                kind: ExprKind::Id(tok.lexeme),
            }),
            TokenKind::Lparen => {
                let expr = self.expr()?;
                let end = self.expect(TokenKind::Rparen)?;

                Ok(Expr {
                    span: tok.span + end.span,
                    kind: expr.kind,
                })
            }
            TokenKind::DotBracket => self.array_expr(),
            TokenKind::DotParen => self.tuple_expr(),
            TokenKind::SizeOf => {
                self.expect(TokenKind::Lparen)?;
                let ty = self.type_hint()?;
                let end = self.expect(TokenKind::Rparen)?;

                Ok(Expr {
                    span: tok.span + end.span,
                    kind: ExprKind::SizeOf(ty),
                })
            }
            TokenKind::Bar => self.proc_expr(false),
            TokenKind::DoubleBar => self.proc_expr(true),
            other => Err(ParseError::ExpectedOneOf {
                got: *other,
                expected: vec![
                    TokenKind::Number,
                    TokenKind::String,
                    TokenKind::Char,
                    TokenKind::True,
                    TokenKind::False,
                    TokenKind::Nil,
                    TokenKind::Id,
                    TokenKind::Lparen,
                    TokenKind::DotBracket,
                    TokenKind::DotParen,
                    TokenKind::Bar,
                    TokenKind::DoubleBar,
                ],
                src: self.named_source(),
                span: tok.span.into(),
            }),
        }
    }

    fn postfix_expr(&mut self) -> ParseResult<Expr> {
        let mut expr = self.atom_expr()?;

        loop {
            match self.peek()?.kind {
                TokenKind::Dot => {
                    self.bump()?;
                    match self.peek()?.kind {
                        TokenKind::Id => {
                            let name = self.expect(TokenKind::Id)?;
                            expr = Expr {
                                span: expr.span + name.span,
                                kind: ExprKind::Field {
                                    value: Box::new(expr),
                                    kind: FieldAccess::Name(name.lexeme),
                                },
                            }
                        }
                        TokenKind::Star => {
                            let tok = self.bump()?;
                            expr = Expr {
                                span: expr.span + tok.span,
                                kind: ExprKind::Field {
                                    value: Box::new(expr),
                                    kind: FieldAccess::Deref,
                                },
                            }
                        }
                        _ => break,
                    }
                }
                TokenKind::Lparen => {
                    let (span, args) = self.thin_sep_by(
                        TokenKind::Comma,
                        Some(TokenKind::Lparen),
                        Some(TokenKind::Rparen),
                        |p| p.expr(),
                    )?;

                    expr = Expr {
                        span: expr.span + span,
                        kind: ExprKind::Call {
                            value: Box::new(expr),
                            args,
                        },
                    }
                }
                TokenKind::Lbracket => {
                    self.bump()?;
                    let index = self.expr()?;
                    let end = self.expect(TokenKind::Rbracket)?;

                    expr = Expr {
                        span: expr.span + end.span,
                        kind: ExprKind::Index {
                            value: Box::new(expr),
                            index: Box::new(index),
                        },
                    }
                }
                TokenKind::DotBrace => {
                    self.bump()?;

                    // `id = ` => named args
                    if self.check(TokenKind::Id) && self.check_next(TokenKind::Eq) {
                        let (end, args) = self.thin_sep_by(
                            TokenKind::Comma,
                            None,
                            Some(TokenKind::Rbrace),
                            |p| {
                                let name = p.expect(TokenKind::Id)?;
                                p.expect(TokenKind::Eq)?;
                                let value = p.expr()?;

                                Ok(StructFieldInit {
                                    span: name.span + value.span,
                                    name: name.lexeme,
                                    value,
                                })
                            },
                        )?;

                        expr = Expr {
                            span: expr.span + end,
                            kind: ExprKind::Struct {
                                ty: Box::new(expr),
                                fields: StructInitFields::Named(args),
                            },
                        }
                    }
                    // other => ordered args
                    else {
                        let (end, args) = self.thin_sep_by(
                            TokenKind::Comma,
                            None,
                            Some(TokenKind::Rbrace),
                            |p| p.expr(),
                        )?;

                        expr = Expr {
                            span: expr.span + end,
                            kind: ExprKind::Struct {
                                ty: Box::new(expr),
                                fields: StructInitFields::Ordered(args),
                            },
                        }
                    }
                }
                _ => break,
            }
        }

        Ok(expr)
    }

    fn unary_expr(&mut self) -> ParseResult<Expr> {
        let tok = self.peek()?;
        match tok.kind {
            TokenKind::Minus | TokenKind::Bang | TokenKind::Amp => {
                let tok = self.bump()?;
                let op = match tok.kind {
                    TokenKind::Minus => UnOp::Neg,
                    TokenKind::Bang => UnOp::Not,
                    TokenKind::Amp => UnOp::AddressOf,
                    _ => unreachable!(),
                };
                let start = tok.span;
                let value = self.unary_expr()?;

                Ok(Expr {
                    span: start + value.span,
                    kind: ExprKind::Un {
                        value: Box::new(value),
                        op,
                    },
                })
            }
            TokenKind::DoubleAmp => {
                let start = self.bump()?.span;
                let value = self.unary_expr()?;
                let value_span = value.span;

                let inner_span = Span {
                    span: (start.span.offset() + 1
                        ..(value_span.span.offset() + value_span.span.len()))
                        .into(),
                    file: start.file,
                };

                let inner = Expr {
                    span: inner_span,
                    kind: ExprKind::Un {
                        value: Box::new(value),
                        op: UnOp::AddressOf,
                    },
                };

                Ok(Expr {
                    span: start + value_span,
                    kind: ExprKind::Un {
                        value: Box::new(inner),
                        op: UnOp::AddressOf,
                    },
                })
            }
            _ => self.postfix_expr(),
        }
    }

    fn cast_expr(&mut self) -> ParseResult<Expr> {
        let mut expr = self.unary_expr()?;

        while self.check(TokenKind::As) {
            self.bump()?;
            let ty = self.type_hint()?;

            expr = Expr {
                span: expr.span + ty.span,
                kind: ExprKind::Cast {
                    value: Box::new(expr),
                    ty,
                },
            };
        }

        Ok(expr)
    }

    fn mul_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.cast_expr()?;

        loop {
            let op = self.peek()?;

            if matches!(
                op.kind,
                TokenKind::Star | TokenKind::Slash | TokenKind::Percent
            ) {
                let op = match self.bump()?.kind {
                    TokenKind::Star => BinOp::Mul,
                    TokenKind::Slash => BinOp::Div,
                    TokenKind::Percent => BinOp::Rem,
                    _ => unreachable!(),
                };
                let rhs = self.cast_expr()?;

                lhs = Expr {
                    span: lhs.span + rhs.span,
                    kind: ExprKind::Bin {
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                        op,
                    },
                };
            } else {
                break;
            }
        }

        Ok(lhs)
    }

    fn add_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.mul_expr()?;

        loop {
            let op = self.peek()?;

            if matches!(op.kind, TokenKind::Plus | TokenKind::Minus) {
                let op = match self.bump()?.kind {
                    TokenKind::Plus => BinOp::Add,
                    TokenKind::Minus => BinOp::Sub,
                    _ => unreachable!(),
                };
                let rhs = self.mul_expr()?;

                lhs = Expr {
                    span: lhs.span + rhs.span,
                    kind: ExprKind::Bin {
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                        op,
                    },
                };
            } else {
                break;
            }
        }

        Ok(lhs)
    }

    fn shift_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.add_expr()?;

        loop {
            let op = self.peek()?;

            if matches!(op.kind, TokenKind::Shl | TokenKind::Shr) {
                let op = match self.bump()?.kind {
                    TokenKind::Shl => BinOp::Shl,
                    TokenKind::Shr => BinOp::Shr,
                    _ => unreachable!(),
                };
                let rhs = self.add_expr()?;

                lhs = Expr {
                    span: lhs.span + rhs.span,
                    kind: ExprKind::Bin {
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                        op,
                    },
                };
            } else {
                break;
            }
        }

        Ok(lhs)
    }

    fn bit_and_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.shift_expr()?;

        while self.check(TokenKind::Amp) {
            self.bump()?;

            let rhs = self.shift_expr()?;
            lhs = Expr {
                span: lhs.span + rhs.span,
                kind: ExprKind::Bin {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    op: BinOp::Band,
                },
            };
        }

        Ok(lhs)
    }

    fn bit_xor_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.bit_and_expr()?;

        while self.check(TokenKind::Caret) {
            self.bump()?;

            let rhs = self.bit_and_expr()?;
            lhs = Expr {
                span: lhs.span + rhs.span,
                kind: ExprKind::Bin {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    op: BinOp::Xor,
                },
            };
        }

        Ok(lhs)
    }

    fn bit_or_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.bit_xor_expr()?;

        while self.check(TokenKind::Bar) {
            self.bump()?;

            let rhs = self.bit_xor_expr()?;
            lhs = Expr {
                span: lhs.span + rhs.span,
                kind: ExprKind::Bin {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    op: BinOp::Bor,
                },
            };
        }

        Ok(lhs)
    }

    fn compare_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.bit_or_expr()?;

        loop {
            let op = self.peek()?;

            if matches!(
                op.kind,
                TokenKind::DoubleEq
                    | TokenKind::BangEq
                    | TokenKind::Gt
                    | TokenKind::Ge
                    | TokenKind::Lt
                    | TokenKind::Le
            ) {
                let op = match self.bump()?.kind {
                    TokenKind::DoubleEq => BinOp::Eq,
                    TokenKind::BangEq => BinOp::Ne,
                    TokenKind::Gt => BinOp::Gt,
                    TokenKind::Ge => BinOp::Ge,
                    TokenKind::Lt => BinOp::Lt,
                    TokenKind::Le => BinOp::Le,
                    _ => unreachable!(),
                };
                let rhs = self.bit_and_expr()?;

                lhs = Expr {
                    span: lhs.span + rhs.span,
                    kind: ExprKind::Bin {
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                        op,
                    },
                };
            } else {
                break;
            }
        }

        Ok(lhs)
    }

    fn logical_and_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.compare_expr()?;

        while self.check(TokenKind::DoubleAmp) {
            self.bump()?;

            let rhs = self.compare_expr()?;
            lhs = Expr {
                span: lhs.span + rhs.span,
                kind: ExprKind::Bin {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    op: BinOp::And,
                },
            };
        }

        Ok(lhs)
    }

    fn logical_or_expr(&mut self) -> ParseResult<Expr> {
        let mut lhs = self.logical_and_expr()?;

        while self.check(TokenKind::DoubleBar) {
            self.bump()?;

            let rhs = self.logical_and_expr()?;
            lhs = Expr {
                span: lhs.span + rhs.span,
                kind: ExprKind::Bin {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    op: BinOp::Or,
                },
            };
        }

        Ok(lhs)
    }

    #[inline]
    fn expr(&mut self) -> ParseResult<Expr> {
        self.logical_or_expr()
    }

    fn if_stmt(&mut self) -> ParseResult<Stmt> {
        let start = self.bump()?;

        let condition = self.expr()?;
        let then = self.block()?;

        let else_ = if self.check(TokenKind::Else) {
            let start = self.bump()?;
            Some(Box::new(if self.check(TokenKind::Lbrace) {
                let block = self.block()?;
                Stmt {
                    span: start.span + block.span,
                    kind: StmtKind::Block(block),
                }
            } else {
                self.if_stmt()?
            }))
        } else {
            None
        };
        let end = self.prev_span()?;

        Ok(Stmt {
            span: start.span + end,
            kind: StmtKind::If {
                condition,
                then,
                else_,
            },
        })
    }

    fn case_stmt(&mut self) -> ParseResult<Stmt> {
        let start = self.bump()?;

        let value = self.expr()?;
        let (_, arms) = self.sep_by(
            TokenKind::Comma,
            Some(TokenKind::Lbrace),
            Some(TokenKind::Rbrace),
            |p| {
                let value = p.expr()?;
                p.expect(TokenKind::Arrow)?;
                let then = p.block()?;

                Ok(CaseArm { value, then })
            },
        )?;

        let else_ = if self.check(TokenKind::Else) {
            self.bump()?;
            Some(self.block()?)
        } else {
            None
        };

        let end = self.prev_span()?;

        Ok(Stmt {
            span: start.span + end,
            kind: StmtKind::Case { value, arms, else_ },
        })
    }

    fn while_stmt(&mut self) -> ParseResult<Stmt> {
        let start = self.bump()?;

        let condition = self.expr()?;
        let block = self.block()?;

        Ok(Stmt {
            span: start.span + block.span,
            kind: StmtKind::While { condition, block },
        })
    }

    fn for_stmt(&mut self) -> ParseResult<Stmt> {
        let start = self.bump()?;

        let init = Box::new(self.stmt()?);
        self.expect(TokenKind::Semi)?;
        let condition = self.expr()?;
        self.expect(TokenKind::Semi)?;
        let step = Box::new(self.stmt()?);

        let block = self.block()?;

        Ok(Stmt {
            span: start.span + block.span,
            kind: StmtKind::For {
                init,
                condition,
                step,
                block,
            },
        })
    }

    fn break_stmt(&mut self) -> ParseResult<Stmt> {
        let tok = self.bump()?;
        Ok(Stmt {
            span: tok.span,
            kind: StmtKind::Break,
        })
    }

    fn continue_stmt(&mut self) -> ParseResult<Stmt> {
        let tok = self.bump()?;
        Ok(Stmt {
            span: tok.span,
            kind: StmtKind::Continue,
        })
    }

    fn return_stmt(&mut self) -> ParseResult<Stmt> {
        let start = self.bump()?;
        if self.check(TokenKind::Semi) {
            Ok(Stmt {
                span: start.span,
                kind: StmtKind::Return(None),
            })
        } else {
            let value = self.expr()?;
            Ok(Stmt {
                span: start.span + value.span,
                kind: StmtKind::Return(Some(value)),
            })
        }
    }

    fn defer_stmt(&mut self) -> ParseResult<Stmt> {
        let start = self.bump()?;
        if self.check(TokenKind::Lbrace) {
            let block = self.block()?;
            Ok(Stmt {
                span: start.span,
                kind: StmtKind::Defer(DeferKind::Block(block)),
            })
        } else {
            let stmt = self.stmt()?;
            Ok(Stmt {
                span: start.span,
                kind: StmtKind::Defer(DeferKind::Single(Box::new(stmt))),
            })
        }
    }

    #[inline(always)]
    fn block_stmt(&mut self) -> ParseResult<Stmt> {
        let block = self.block()?;
        Ok(Stmt {
            span: block.span,
            kind: StmtKind::Block(block),
        })
    }

    fn decl_stmt(&mut self) -> ParseResult<Stmt> {
        let decl = self.declaration()?;
        Ok(Stmt {
            span: decl.span,
            kind: StmtKind::Decl(decl),
        })
    }

    /// Catches a declaration or falls through to the expression statement parsing
    fn maybe_decl_stmt(&mut self) -> ParseResult<Stmt> {
        if let Some(next) = &self.next {
            match &next.kind {
                // `:, :=, ::` => declaration
                TokenKind::Colon | TokenKind::Walrus | TokenKind::DoubleColon => self.decl_stmt(),
                // other => expression
                _ => self.expr_stmt(),
            }
        } else {
            self.expr_stmt()
        }
    }

    fn assign_op(&mut self) -> ParseResult<AssignOp> {
        let op = self.bump()?;
        match op.kind {
            TokenKind::Eq => Ok(AssignOp::Default),
            TokenKind::PlusEq => Ok(AssignOp::Add),
            TokenKind::MinusEq => Ok(AssignOp::Sub),
            TokenKind::StarEq => Ok(AssignOp::Mul),
            TokenKind::SlashEq => Ok(AssignOp::Div),
            TokenKind::PercentEq => Ok(AssignOp::Rem),
            TokenKind::AmpEq => Ok(AssignOp::Band),
            TokenKind::BarEq => Ok(AssignOp::Bor),
            TokenKind::CaretEq => Ok(AssignOp::Xor),
            other => Err(ParseError::ExpectedOneOf {
                got: other,
                expected: vec![
                    TokenKind::Eq,
                    TokenKind::PlusEq,
                    TokenKind::MinusEq,
                    TokenKind::StarEq,
                    TokenKind::SlashEq,
                    TokenKind::PercentEq,
                    TokenKind::AmpEq,
                    TokenKind::BarEq,
                    TokenKind::CaretEq,
                ],
                src: self.named_source(),
                span: op.span.into(),
            }),
        }
    }

    fn assign_stmt(&mut self, target: Expr) -> ParseResult<Stmt> {
        let op = self.assign_op()?;
        let value = self.expr()?;

        Ok(Stmt {
            span: target.span + value.span,
            kind: StmtKind::Assign { target, op, value },
        })
    }

    #[inline(always)]
    fn expr_stmt(&mut self) -> ParseResult<Stmt> {
        let expr = self.expr()?;

        match self.peek()?.kind {
            TokenKind::Eq
            | TokenKind::PlusEq
            | TokenKind::MinusEq
            | TokenKind::StarEq
            | TokenKind::SlashEq
            | TokenKind::PercentEq
            | TokenKind::AmpEq
            | TokenKind::BarEq
            | TokenKind::CaretEq => self.assign_stmt(expr),
            _ => Ok(Stmt {
                span: expr.span,
                kind: StmtKind::Expr(expr),
            }),
        }
    }

    fn stmt(&mut self) -> ParseResult<Stmt> {
        match self.peek()?.kind {
            TokenKind::If => self.if_stmt(),
            TokenKind::Case => self.case_stmt(),
            TokenKind::While => self.while_stmt(),
            TokenKind::For => self.for_stmt(),
            TokenKind::Break => self.break_stmt(),
            TokenKind::Continue => self.continue_stmt(),
            TokenKind::Return => self.return_stmt(),
            TokenKind::Defer => self.defer_stmt(),
            TokenKind::Lbrace => self.block_stmt(),
            TokenKind::Id => self.maybe_decl_stmt(),
            _ => self.expr_stmt(),
        }
    }

    fn block(&mut self) -> ParseResult<Block> {
        let start = self.expect(TokenKind::Lbrace)?;

        let stmts = if self.check(TokenKind::Rbrace) {
            self.bump()?;
            vec![]
        } else {
            let mut stmts = vec![];
            while !self.check(TokenKind::Rbrace) {
                let stmt = self.stmt()?;
                if !stmt.kind.has_closing_brace() {
                    self.expect(TokenKind::Semi)?;
                }
                stmts.push(stmt);
            }
            self.expect(TokenKind::Rbrace)?;
            stmts
        };

        let end = self.prev_span()?;

        Ok(Block {
            span: start.span + end,
            stmts,
        })
    }

    fn type_hint(&mut self) -> ParseResult<TypeHint> {
        let tok = self.bump()?;
        match tok.kind {
            TokenKind::Id => Ok(TypeHint {
                span: tok.span,
                kind: TypeHintKind::Id(tok.lexeme),
            }),
            TokenKind::Bang => Ok(TypeHint {
                span: tok.span,
                kind: TypeHintKind::Never,
            }),
            TokenKind::Star => {
                let ty = self.type_hint()?;
                Ok(TypeHint {
                    span: tok.span + ty.span,
                    kind: TypeHintKind::Ptr(Box::new(ty)),
                })
            }
            TokenKind::Bar => {
                let (_, params) =
                    self.sep_by(TokenKind::Comma, None, Some(TokenKind::Bar), |p| {
                        p.type_hint()
                    })?;

                let result = if self.check(TokenKind::Arrow) {
                    self.bump()?;
                    Some(Box::new(self.type_hint()?))
                } else {
                    None
                };

                let end = self.prev_span()?;
                Ok(TypeHint {
                    span: tok.span + end,
                    kind: TypeHintKind::Proc { params, result },
                })
            }
            TokenKind::Lparen => {
                let (end, tys) =
                    self.sep_by(TokenKind::Comma, None, Some(TokenKind::Rparen), |p| {
                        p.type_hint()
                    })?;

                Ok(TypeHint {
                    span: tok.span + end,
                    kind: TypeHintKind::Tuple(tys),
                })
            }
            TokenKind::Lbracket => {
                if self.check(TokenKind::Rbracket) {
                    self.bump()?;
                    let ty = self.type_hint()?;
                    Ok(TypeHint {
                        span: tok.span + ty.span,
                        kind: TypeHintKind::Slice(Box::new(ty)),
                    })
                } else {
                    let amount = self.expect(TokenKind::Number)?;
                    self.expect(TokenKind::Rbracket)?;
                    let ty = self.type_hint()?;
                    Ok(TypeHint {
                        span: tok.span + ty.span,
                        kind: TypeHintKind::Array {
                            len: amount,
                            ty: Box::new(ty),
                        },
                    })
                }
            }
            other => Err(ParseError::ExpectedOneOf {
                got: other,
                expected: vec![
                    TokenKind::Id,
                    TokenKind::Bang,
                    TokenKind::Star,
                    TokenKind::Bar,
                    TokenKind::Lparen,
                    TokenKind::Lbracket,
                ],
                src: self.named_source(),
                span: tok.span.into(),
            }),
        }
    }

    fn struct_value(&mut self) -> ParseResult<ConstValue> {
        self.bump()?;

        let (_, fields) = self.sep_by(
            TokenKind::Semi,
            Some(TokenKind::Lbrace),
            Some(TokenKind::Rbrace),
            |p| {
                let name = p.expect(TokenKind::Id)?;
                p.expect(TokenKind::Colon)?;
                let hint = p.type_hint()?;
                Ok(StructField {
                    span: name.span + hint.span,
                    name: name.lexeme,
                    hint,
                })
            },
        )?;

        Ok(ConstValue::Struct { fields })
    }

    fn enum_value(&mut self) -> ParseResult<ConstValue> {
        self.bump()?;

        let repr = if self.check(TokenKind::Lbrace) {
            None
        } else {
            Some(self.type_hint()?)
        };

        let (_, members) = self.sep_by(
            TokenKind::Semi,
            Some(TokenKind::Lbrace),
            Some(TokenKind::Rbrace),
            |p| {
                let tok = p.expect(TokenKind::Id)?;
                let value = if p.check(TokenKind::DoubleColon) {
                    p.bump()?;
                    Some(p.expr()?)
                } else {
                    None
                };

                Ok(EnumMember {
                    span: tok.span,
                    name: tok.lexeme,
                    value,
                })
            },
        )?;

        Ok(ConstValue::Enum { repr, members })
    }

    fn union_value(&mut self) -> ParseResult<ConstValue> {
        self.bump()?;

        let (_, members) = self.sep_by(
            TokenKind::Semi,
            Some(TokenKind::Lbrace),
            Some(TokenKind::Rbrace),
            |p| {
                let name = p.expect(TokenKind::Id)?;
                p.expect(TokenKind::Colon)?;
                let hint = p.type_hint()?;
                Ok(UnionMember {
                    span: name.span + hint.span,
                    name: name.lexeme,
                    hint,
                })
            },
        )?;

        Ok(ConstValue::Union { members })
    }

    fn proc_value(&mut self, empty_params: bool) -> ParseResult<ConstValue> {
        let (_, params) = if empty_params {
            let start = self.bump()?;
            (start.span, vec![])
        } else {
            self.sep_by(
                TokenKind::Comma,
                Some(TokenKind::Bar),
                Some(TokenKind::Bar),
                |p| {
                    let name = p.expect(TokenKind::Id)?;
                    p.expect(TokenKind::Colon)?;
                    let hint = p.type_hint()?;

                    Ok(ProcParam {
                        span: name.span + hint.span,
                        name: name.lexeme,
                        hint,
                    })
                },
            )?
        };

        let result = if self.check(TokenKind::Arrow) {
            self.bump()?;
            Some(self.type_hint()?)
        } else {
            None
        };

        let block = self.block()?;

        Ok(ConstValue::Proc {
            params,
            result,
            block,
        })
    }

    fn extern_proc_value(&mut self) -> ParseResult<ConstValue> {
        self.bump()?;
        let name = self.expect(TokenKind::String)?.lexeme;

        let (_, params) = if self.check(TokenKind::DoubleBar) {
            let start = self.bump()?;
            (start.span, vec![])
        } else {
            self.sep_by(
                TokenKind::Comma,
                Some(TokenKind::Bar),
                Some(TokenKind::Bar),
                |p| {
                    let name = p.expect(TokenKind::Id)?;
                    p.expect(TokenKind::Colon)?;
                    let hint = p.type_hint()?;

                    Ok(ProcParam {
                        span: name.span + hint.span,
                        name: name.lexeme,
                        hint,
                    })
                },
            )?
        };

        let result = if self.check(TokenKind::Arrow) {
            self.bump()?;
            Some(self.type_hint()?)
        } else {
            None
        };

        Ok(ConstValue::ExternalProc {
            name,
            params,
            result,
        })
    }

    #[inline(always)]
    fn expr_value(&mut self) -> ParseResult<ConstValue> {
        let expr = self.expr()?;
        Ok(ConstValue::Value(expr))
    }

    fn constant_value(&mut self) -> ParseResult<ConstValue> {
        match self.peek()?.kind {
            TokenKind::Struct => self.struct_value(),
            TokenKind::Enum => self.enum_value(),
            TokenKind::Union => self.union_value(),
            TokenKind::DoubleBar => self.proc_value(true),
            TokenKind::Bar => self.proc_value(false),
            TokenKind::Extern => self.extern_proc_value(),
            _ => self.expr_value(),
        }
    }

    fn declaration(&mut self) -> ParseResult<Decl> {
        let name = self.bump()?;
        let tok = self.bump()?;

        let (hint, init) = match tok.kind {
            TokenKind::DoubleColon => (None, DeclInit::Const),
            TokenKind::Walrus => (None, DeclInit::Var),
            TokenKind::Colon => {
                let hint = self.type_hint()?;
                let init = if self.check(TokenKind::Colon) {
                    self.bump()?;
                    DeclInit::Const
                } else if self.check(TokenKind::Eq) {
                    self.bump()?;
                    DeclInit::Var
                } else {
                    DeclInit::None
                };
                (Some(hint), init)
            }
            other => {
                return Err(ParseError::ExpectedOneOf {
                    got: other,
                    expected: vec![TokenKind::DoubleColon, TokenKind::Walrus, TokenKind::Colon],
                    src: self.named_source(),
                    span: tok.span.into(),
                });
            }
        };

        let kind = match init {
            DeclInit::Const => DeclKind::Const(ConstDecl {
                name: name.lexeme,
                hint,
                value: self.constant_value()?,
            }),
            DeclInit::Var => DeclKind::Var(VarDecl {
                name: name.lexeme,
                hint,
                value: Some(self.expr()?),
            }),
            DeclInit::None => DeclKind::Var(VarDecl {
                name: name.lexeme,
                hint,
                value: None,
            }),
        };

        let end = self.prev_span()?;
        Ok(Decl {
            span: name.span + end,
            kind,
            init,
        })
    }

    fn directive(&mut self) -> ParseResult<Directive> {
        self.bump()?;
        let id = self.expect(TokenKind::Id)?;

        let args = {
            let mut args = vec![];
            while !self.check(TokenKind::Semi) {
                args.push(self.bump()?);
            }
            args
        };

        Ok(Directive {
            name: id.lexeme,
            args,
        })
    }

    pub fn file(&mut self, id: FileId) -> ParseResult<File> {
        let mut file = File {
            id,
            declarations: vec![],
            directives: vec![],
        };

        if self.current.is_some() {
            loop {
                match &self.current {
                    Some(tok) => match tok.kind {
                        TokenKind::Hash => {
                            file.directives.push(self.directive()?);
                            self.expect(TokenKind::Semi)?;
                        }
                        TokenKind::Id => {
                            let decl = self.declaration()?;

                            if decl.requires_semi() {
                                self.expect(TokenKind::Semi)?;
                            }

                            file.declarations.push(decl)
                        }
                        other => {
                            return Err(ParseError::ExpectedOneOf {
                                got: other,
                                expected: vec![TokenKind::Hash, TokenKind::Id],
                                src: self.named_source(),
                                span: tok.span.into(),
                            });
                        }
                    },
                    None => break,
                }
            }
        }

        Ok(file)
    }

    fn sep_by<T>(
        &mut self,
        sep: TokenKind,
        open: Option<TokenKind>,
        close: Option<TokenKind>,
        mut parse_item: impl FnMut(&mut Self) -> ParseResult<T>,
    ) -> ParseResult<(Span, Vec<T>)> {
        let mut items = Vec::new();
        let start = if let Some(open) = open {
            self.expect(open)?.span
        } else {
            self.peek()?.span
        };

        if let Some(close) = close
            && self.check(close)
        {
            self.bump()?;
            return Ok((start, items));
        }

        loop {
            items.push(parse_item(self)?);

            if self.check(sep) {
                self.expect(sep)?;
            } else {
                break;
            }

            if let Some(close) = close
                && self.check(close)
            {
                break;
            }
        }

        let end = if let Some(close) = close {
            self.expect(close)?.span
        } else {
            self.prev_span()?
        };

        Ok((start + end, items))
    }

    fn thin_sep_by<T>(
        &mut self,
        sep: TokenKind,
        open: Option<TokenKind>,
        close: Option<TokenKind>,
        mut parse_item: impl FnMut(&mut Self) -> ParseResult<T>,
    ) -> ParseResult<(Span, ThinVec<T>)> {
        let mut items = ThinVec::new();
        let start = if let Some(open) = open {
            self.expect(open)?.span
        } else {
            self.peek()?.span
        };

        if let Some(close) = close
            && self.check(close)
        {
            self.bump()?;
            return Ok((start, items));
        }

        loop {
            items.push(parse_item(self)?);

            if self.check(sep) {
                self.expect(sep)?;
            } else {
                break;
            }

            if let Some(close) = close
                && self.check(close)
            {
                break;
            }
        }

        let end = if let Some(close) = close {
            self.expect(close)?.span
        } else {
            self.prev_span()?
        };

        Ok((start + end, items))
    }

    /// Returns whether current token kind is specified one.
    /// Returns `false` if current token is `None`.
    #[inline]
    fn check(&self, tk: TokenKind) -> bool {
        match &self.current {
            Some(it) => it.kind == tk,
            None => false,
        }
    }

    /// Returns whether next token kind is specified one.
    /// Returns `false` if current token is `None`.
    #[inline]
    fn check_next(&self, tk: TokenKind) -> bool {
        match &self.next {
            Some(it) => it.kind == tk,
            None => false,
        }
    }

    /// Returns current token.
    /// Bails if current token is `None`.
    #[inline]
    fn peek(&self) -> ParseResult<&Token> {
        match &self.current {
            Some(tk) => Ok(tk),
            None => Err(ParseError::UnexpectedEof {
                src: self.named_source(),
            }),
        }
    }

    /// Returns previous token's span.
    /// Bails if previous token's span is `None`.
    #[inline]
    fn prev_span(&self) -> ParseResult<Span> {
        match &self.previous_span {
            Some(span) => Ok(*span),
            None => Err(ParseError::UnexpectedEof {
                src: self.named_source(),
            }),
        }
    }

    /// Compares current token kind with expected one
    /// Bails if current token is `None` and on token kinds missmatch.
    #[inline]
    fn expect(&mut self, tk: TokenKind) -> ParseResult<Token> {
        match &self.current {
            Some(it) => {
                if it.kind == tk {
                    self.bump()
                } else {
                    Err(ParseError::ExpectedOne {
                        got: it.kind,
                        expected: tk,
                        src: self.named_source(),
                        span: it.span.into(),
                    })
                }
            }
            None => Err(ParseError::UnexpectedEof {
                src: self.named_source(),
            }),
        }
    }

    /// Returns current token and takes a step in an iterator of tokens
    #[inline]
    fn bump(&mut self) -> ParseResult<Token> {
        let previous = self.current.take().unwrap();

        self.previous_span = Some(previous.span);
        self.current = self.next.take();
        self.next = self.lexer.next().transpose()?;

        Ok(previous)
    }
}
