pub mod errors;

use crate::{
    ctxt::{CompileCtxt, source_map::FileId},
    flow::errors::ControlFlowError,
    tycheck::{
        tir::{
            Block, ConstDecl, ConstValue, Decl, DeclKind, DeferKind, Expr, ExprKind, Program, Stmt,
            StmtKind, VarDecl,
        },
        ty::{TypeId, TypeTable},
    },
};
use miette::NamedSource;
use std::sync::Arc;

pub type ControlFlowResult<T> = Result<T, ControlFlowError>;

#[derive(Debug, Clone, Copy)]
enum ScopeKind {
    Proc,
    Loop,
    Defer,
    Block,
}

pub struct ControlFlowAnalyser<'a> {
    ctxt: &'a CompileCtxt,
    types: &'a TypeTable,
    scopes: Vec<ScopeKind>,
}

impl<'a> ControlFlowAnalyser<'a> {
    pub fn new(ctxt: &'a CompileCtxt, types: &'a TypeTable) -> Self {
        Self {
            ctxt,
            types,
            scopes: Vec::new(),
        }
    }

    fn named_source(&self, file: FileId) -> Arc<NamedSource<String>> {
        self.ctxt.source_map.get(file).clone()
    }

    fn push_scope(&mut self, kind: ScopeKind) {
        self.scopes.push(kind);
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn in_loop(&mut self) -> bool {
        for scope in &self.scopes {
            if matches!(scope, ScopeKind::Loop) {
                return true;
            }
        }

        false
    }

    fn in_defer(&mut self) -> bool {
        for scope in &self.scopes {
            if matches!(scope, ScopeKind::Defer) {
                return true;
            }
        }

        false
    }

    fn stmt_always_returns(stmt: &Stmt) -> bool {
        match &stmt.kind {
            StmtKind::If { then, else_, .. } => match else_ {
                Some(else_) => {
                    Self::block_always_returns(&then) && Self::stmt_always_returns(&else_)
                }
                None => false,
            },
            StmtKind::Block(block) => Self::block_always_returns(&block),
            StmtKind::Return(_) => true,
            _ => false,
        }
    }

    fn block_always_returns(block: &Block) -> bool {
        block.stmts.iter().any(|s| Self::stmt_always_returns(s))
    }

    fn analyze_proc(&mut self, result: TypeId, block: &Block) -> ControlFlowResult<()> {
        self.push_scope(ScopeKind::Proc);
        self.analyze_block(block)?;
        self.pop_scope();

        if self.types.get_type(result).is_void() || Self::block_always_returns(block) {
            Ok(())
        } else {
            Err(ControlFlowError::NoReturnOnAllPaths {
                src: self.named_source(block.span.file),
                span: block.span.span,
            })
        }
    }

    fn analyze_expr(&mut self, expr: &Expr) -> ControlFlowResult<()> {
        match &expr.kind {
            ExprKind::Tuple(elements) => {
                for element in elements {
                    self.analyze_expr(&element)?;
                }

                Ok(())
            }
            ExprKind::Array(elements) => {
                for element in elements {
                    self.analyze_expr(&element)?;
                }

                Ok(())
            }
            ExprKind::Struct { fields, .. } => {
                for field in fields {
                    self.analyze_expr(&field.value)?;
                }

                Ok(())
            }
            ExprKind::Union { member, .. } => {
                self.analyze_expr(&member.value)?;

                Ok(())
            }
            ExprKind::Bin { lhs, rhs, .. } => {
                self.analyze_expr(&lhs)?;
                self.analyze_expr(&rhs)?;

                Ok(())
            }
            ExprKind::Un { value, .. } => {
                self.analyze_expr(&value)?;

                Ok(())
            }
            ExprKind::Cast { value, .. } => {
                self.analyze_expr(&value)?;

                Ok(())
            }
            ExprKind::Field { value, .. } => {
                self.analyze_expr(&value)?;

                Ok(())
            }
            ExprKind::IntrinsicField { value, .. } => {
                self.analyze_expr(&value)?;

                Ok(())
            }
            ExprKind::Index { value, index } => {
                self.analyze_expr(&value)?;
                self.analyze_expr(&index)?;

                Ok(())
            }
            ExprKind::Call { value, args } => {
                self.analyze_expr(&value)?;

                for arg in args {
                    self.analyze_expr(&arg)?;
                }

                Ok(())
            }
            ExprKind::Proc { result, block, .. } => self.analyze_proc(*result, block),
            ExprKind::Lit(_) | ExprKind::SizeOf(_) | ExprKind::Id(_) => Ok(()),
        }
    }

    fn analyze_stmt(&mut self, stmt: &Stmt) -> ControlFlowResult<()> {
        match &stmt.kind {
            StmtKind::Decl(decl) => self.analyze_decl(&decl),
            StmtKind::Assign { target, value, .. } => {
                self.analyze_expr(&target)?;
                self.analyze_expr(&value)?;

                Ok(())
            }
            StmtKind::If {
                condition,
                then,
                else_,
            } => {
                self.analyze_expr(&condition)?;

                self.push_scope(ScopeKind::Block);
                self.analyze_block(&then)?;
                self.pop_scope();

                if let Some(else_) = else_ {
                    self.analyze_stmt(&else_)?;
                }

                Ok(())
            }
            StmtKind::Case { value, arms, else_ } => {
                self.analyze_expr(value)?;

                for arm in arms {
                    self.analyze_expr(&value)?;

                    self.push_scope(ScopeKind::Block);
                    self.analyze_block(&arm.then)?;
                    self.pop_scope();
                }

                if let Some(else_) = else_ {
                    self.push_scope(ScopeKind::Block);
                    self.analyze_block(else_)?;
                    self.pop_scope();
                }

                Ok(())
            }
            StmtKind::While { condition, block } => {
                self.analyze_expr(&condition)?;

                self.push_scope(ScopeKind::Loop);
                self.analyze_block(&block)?;
                self.pop_scope();

                Ok(())
            }
            StmtKind::For {
                init,
                condition,
                step,
                block,
            } => {
                self.analyze_stmt(&init)?;
                self.analyze_expr(&condition)?;
                self.analyze_stmt(&step)?;

                self.push_scope(ScopeKind::Loop);
                self.analyze_block(&block)?;
                self.pop_scope();

                Ok(())
            }
            StmtKind::Block(block) => {
                self.push_scope(ScopeKind::Block);
                self.analyze_block(&block)?;
                self.pop_scope();

                Ok(())
            }
            StmtKind::Return(value) => {
                if self.in_defer() {
                    return Err(ControlFlowError::ReturnInsideDefer {
                        src: self.named_source(stmt.span.file),
                        span: stmt.span.span,
                    });
                }

                if let Some(value) = value {
                    self.analyze_expr(&value)?;
                }

                Ok(())
            }
            StmtKind::Defer(kind) => {
                self.push_scope(ScopeKind::Defer);

                match kind {
                    DeferKind::Single(stmt) => self.analyze_stmt(&stmt)?,
                    DeferKind::Block(block) => self.analyze_block(&block)?,
                }

                self.pop_scope();

                Ok(())
            }
            StmtKind::Break => {
                if self.in_loop() {
                    Ok(())
                } else {
                    Err(ControlFlowError::BreakOutsideLoop {
                        src: self.named_source(stmt.span.file),
                        span: stmt.span.span,
                    })
                }
            }
            StmtKind::Continue => {
                if self.in_loop() {
                    Ok(())
                } else {
                    Err(ControlFlowError::ContinueOutsideLoop {
                        src: self.named_source(stmt.span.file),
                        span: stmt.span.span,
                    })
                }
            }
            StmtKind::Expr(expr) => self.analyze_expr(&expr),
        }
    }

    fn analyze_block(&mut self, block: &Block) -> ControlFlowResult<()> {
        for stmt in &block.stmts {
            self.analyze_stmt(stmt)?;
        }

        Ok(())
    }

    fn analyze_const_decl(&mut self, const_decl: &ConstDecl) -> ControlFlowResult<()> {
        match &const_decl.value {
            ConstValue::Proc { result, block, .. } => self.analyze_proc(*result, block),
            ConstValue::Value(expr) => self.analyze_expr(expr),
            ConstValue::Struct { .. }
            | ConstValue::Enum { .. }
            | ConstValue::Union { .. }
            | ConstValue::ExternalProc { .. } => Ok(()),
        }
    }

    fn analyze_var_decl(&mut self, var_decl: &VarDecl) -> ControlFlowResult<()> {
        if let Some(value) = &var_decl.value {
            self.analyze_expr(value)?;
        }

        Ok(())
    }

    fn analyze_decl(&mut self, decl: &Decl) -> ControlFlowResult<()> {
        match &decl.kind {
            DeclKind::Const(const_decl) => self.analyze_const_decl(const_decl),
            DeclKind::Var(var_decl) => self.analyze_var_decl(var_decl),
        }
    }

    pub fn analyze(&mut self, program: &Program) -> ControlFlowResult<()> {
        for decl in &program.declarations {
            self.analyze_decl(decl)?;
        }

        Ok(())
    }
}
