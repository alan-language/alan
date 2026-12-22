pub mod errors;
pub mod hir;
pub mod symbol;

use crate::{
    ctxt::{CompileCtxt, source_map::FileId},
    lex::span::Span,
    parse::ast::{self, AssignOp, BinOp, UnOp},
    resolve::{
        errors::ResolveError,
        hir::Program,
        symbol::{SymbolId, SymbolKind, SymbolTable},
    },
};
use miette::NamedSource;
use phf::phf_map;
use std::{collections::HashMap, sync::Arc};
use thin_vec::ThinVec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builtin {
    S8,
    S16,
    S32,
    S64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Bool,
    Void,
}

const BUILTINS: phf::Map<&'static str, Builtin> = phf_map! {
    "s8" => Builtin::S8,
    "s16" => Builtin::S16,
    "s32" => Builtin::S32,
    "s64" => Builtin::S64,
    "u8" => Builtin::U8,
    "u16" => Builtin::U16,
    "u32" => Builtin::U32,
    "u64" => Builtin::U64,
    "f32" => Builtin::F32,
    "f64" => Builtin::F64,
    "bool" => Builtin::Bool,
    "void" => Builtin::Void,
};

pub type ResolveResult<T> = Result<T, ResolveError>;
pub type ResolvedBuiltins = HashMap<SymbolId, Builtin>;

pub struct ResolveResults {
    pub program: hir::Program,
    pub builtins: ResolvedBuiltins,
    pub symbol_table: SymbolTable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    File,
    Proc,
    ExternProc,
    Block,
}

pub struct Scope {
    pub kind: ScopeKind,
    pub symbols: HashMap<String, SymbolId>,
}

impl Scope {
    pub fn new(kind: ScopeKind) -> Self {
        Self {
            kind,
            symbols: HashMap::new(),
        }
    }

    /// Returns `false` if symbol is already defined and symbol kind is const
    pub fn insert(&mut self, table: &SymbolTable, name: &str, sym: SymbolId) -> bool {
        if let Some(old) = self.symbols.get(name)
            && (table.lookup(*old).kind == SymbolKind::Const
                || table.lookup(sym).kind == SymbolKind::Const)
        {
            return false;
        }

        self.symbols.insert(name.to_owned(), sym);
        true
    }

    pub fn resolve(&self, name: &str) -> Option<SymbolId> {
        self.symbols.get(name).copied()
    }
}

pub struct Resolver<'a> {
    ctxt: &'a CompileCtxt,
    symbol_table: SymbolTable,
    scopes_chain: Vec<Scope>,
}

impl<'a> Resolver<'a> {
    pub fn new(ctxt: &'a CompileCtxt) -> Self {
        Self {
            ctxt,
            symbol_table: SymbolTable::new(),
            scopes_chain: Vec::new(),
        }
    }

    fn push_scope(&mut self, kind: ScopeKind) {
        self.scopes_chain.push(Scope::new(kind));
    }

    fn pop_scope(&mut self) {
        let _ = self.scopes_chain.pop();
    }

    fn named_source(&self, file: FileId) -> Arc<NamedSource<String>> {
        self.ctxt.source_map.get(file).clone()
    }

    fn lookup_symbol(&self, span: Span, name: &str) -> ResolveResult<SymbolId> {
        let mut crossed_proc = false;

        for scope in self.scopes_chain.iter().rev() {
            if let Some(sym) = scope.resolve(name) {
                if crossed_proc && scope.kind != ScopeKind::File {
                    return Err(ResolveError::VariableCapture {
                        name: name.to_owned(),
                        src: self.named_source(span.file),
                        span: span.span,
                    });
                } else {
                    return Ok(sym);
                }
            }

            if scope.kind == ScopeKind::Proc {
                crossed_proc = true;
            }
        }

        Err(ResolveError::UndefinedName {
            name: name.to_string(),
            src: self.named_source(span.file),
            span: span.span,
        })
    }

    fn insert_symbol(
        &mut self,
        span: Span,
        name: &str,
        kind: SymbolKind,
    ) -> ResolveResult<SymbolId> {
        let sym = self.symbol_table.fresh(span.file, kind);

        if !self
            .scopes_chain
            .last_mut()
            .expect("bug: scopes chain is empty")
            .insert(&self.symbol_table, name, sym)
        {
            return Err(ResolveError::ConstRedeclaration {
                name: name.to_owned(),
                src: self.named_source(span.file),
                span: span.span,
            });
        }

        Ok(sym)
    }

    fn resolve_type_hint(&mut self, hint: ast::TypeHint) -> ResolveResult<hir::TypeHint> {
        Ok(hir::TypeHint {
            span: hint.span,
            kind: match hint.kind {
                ast::TypeHintKind::Id(name) => {
                    hir::TypeHintKind::Id(self.lookup_symbol(hint.span, &name)?)
                }
                ast::TypeHintKind::Never => hir::TypeHintKind::Never,
                ast::TypeHintKind::Ptr(hint) => {
                    hir::TypeHintKind::Ptr(Box::new(self.resolve_type_hint(*hint)?))
                }
                ast::TypeHintKind::Proc { params, result } => hir::TypeHintKind::Proc {
                    params: params
                        .into_iter()
                        .map(|p| self.resolve_type_hint(p))
                        .collect::<ResolveResult<Vec<hir::TypeHint>>>()?,
                    result: match result {
                        Some(result) => Some(Box::new(self.resolve_type_hint(*result)?)),
                        None => None,
                    },
                },
                ast::TypeHintKind::Tuple(tys) => hir::TypeHintKind::Tuple(
                    tys.into_iter()
                        .map(|p| self.resolve_type_hint(p))
                        .collect::<ResolveResult<Vec<hir::TypeHint>>>()?,
                ),
                ast::TypeHintKind::Slice(ty) => {
                    hir::TypeHintKind::Slice(Box::new(self.resolve_type_hint(*ty)?))
                }
                ast::TypeHintKind::Array { len, ty } => hir::TypeHintKind::Array {
                    len,
                    ty: Box::new(self.resolve_type_hint(*ty)?),
                },
            },
        })
    }

    fn resolve_tuple_expr(&mut self, vec: ThinVec<ast::Expr>) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Tuple(
            vec.into_iter()
                .map(|a| self.resolve_expr(a))
                .collect::<ResolveResult<ThinVec<hir::Expr>>>()?,
        ))
    }

    fn resolve_array_expr(&mut self, vec: ThinVec<ast::Expr>) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Array(
            vec.into_iter()
                .map(|a| self.resolve_expr(a))
                .collect::<ResolveResult<ThinVec<hir::Expr>>>()?,
        ))
    }

    fn resolve_struct_expr(
        &mut self,
        ty: Box<ast::Expr>,
        fields: ast::StructInitFields,
    ) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Constructor {
            ty: match ty.kind {
                ast::ExprKind::Id(id) => self.lookup_symbol(ty.span, &id)?,
                _ => {
                    return Err(ResolveError::InvalidStructLit {
                        src: self.named_source(ty.span.file),
                        span: ty.span.span,
                    });
                }
            },
            fields: match fields {
                ast::StructInitFields::Named(vec) => hir::ConstructorFields::Named(
                    vec.into_iter()
                        .map(|f| {
                            Ok(hir::ConstructorField {
                                span: f.span,
                                name: f.name,
                                value: self.resolve_expr(f.value)?,
                            })
                        })
                        .collect::<ResolveResult<ThinVec<hir::ConstructorField>>>()?,
                ),
                ast::StructInitFields::Ordered(vec) => hir::ConstructorFields::Ordered(
                    vec.into_iter()
                        .map(|e| self.resolve_expr(e))
                        .collect::<ResolveResult<ThinVec<hir::Expr>>>()?,
                ),
            },
        })
    }

    fn resolve_bin_expr(
        &mut self,
        lhs: Box<ast::Expr>,
        rhs: Box<ast::Expr>,
        op: BinOp,
    ) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Bin {
            lhs: Box::new(self.resolve_expr(*lhs)?),
            rhs: Box::new(self.resolve_expr(*rhs)?),
            op,
        })
    }

    fn resolve_un_expr(&mut self, value: Box<ast::Expr>, op: UnOp) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Un {
            value: Box::new(self.resolve_expr(*value)?),
            op,
        })
    }

    fn resolve_cast_expr(
        &mut self,
        value: Box<ast::Expr>,
        ty: ast::TypeHint,
    ) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Cast {
            value: Box::new(self.resolve_expr(*value)?),
            ty: self.resolve_type_hint(ty)?,
        })
    }

    fn resolve_id_expr(&mut self, span: Span, name: String) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Id(self.lookup_symbol(span, &name)?))
    }

    fn resolve_field_expr(
        &mut self,
        value: Box<ast::Expr>,
        kind: ast::FieldAccess,
    ) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Field {
            value: Box::new(self.resolve_expr(*value)?),
            kind,
        })
    }

    fn resolve_index_expr(
        &mut self,
        value: Box<ast::Expr>,
        index: Box<ast::Expr>,
    ) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Index {
            value: Box::new(self.resolve_expr(*value)?),
            index: Box::new(self.resolve_expr(*index)?),
        })
    }

    fn resolve_call_expr(
        &mut self,
        value: Box<ast::Expr>,
        args: ThinVec<ast::Expr>,
    ) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::Call {
            value: Box::new(self.resolve_expr(*value)?),
            args: args
                .into_iter()
                .map(|a| self.resolve_expr(a))
                .collect::<ResolveResult<ThinVec<hir::Expr>>>()?,
        })
    }

    fn resolve_size_of_expr(&mut self, ty: ast::TypeHint) -> ResolveResult<hir::ExprKind> {
        Ok(hir::ExprKind::SizeOf(self.resolve_type_hint(ty)?))
    }

    fn resolve_proc_params(
        &mut self,
        params: Vec<ast::ProcParam>,
    ) -> ResolveResult<Vec<hir::ProcParam>> {
        params
            .into_iter()
            .map(|p| {
                let sym = self.insert_symbol(p.span, &p.name, SymbolKind::Var)?;
                Ok(hir::ProcParam {
                    span: p.span,
                    name: p.name,
                    sym,
                    hint: self.resolve_type_hint(p.hint)?,
                })
            })
            .collect::<ResolveResult<Vec<_>>>()
    }

    fn resolve_proc_expr(
        &mut self,
        params: Vec<ast::ProcParam>,
        result: Option<ast::TypeHint>,
        block: ast::Block,
    ) -> ResolveResult<hir::ExprKind> {
        self.push_scope(ScopeKind::Proc);

        let params = self.resolve_proc_params(params)?;
        let result = match result {
            Some(result) => Some(self.resolve_type_hint(result)?),
            None => None,
        };
        let block = self.resolve_block(block)?;

        self.pop_scope();

        Ok(hir::ExprKind::Proc {
            params,
            result,
            block,
        })
    }

    fn resolve_expr(&mut self, expr: ast::Expr) -> ResolveResult<hir::Expr> {
        Ok(hir::Expr {
            span: expr.span,
            kind: match expr.kind {
                ast::ExprKind::Lit(lit) => hir::ExprKind::Lit(lit),
                ast::ExprKind::Tuple(vec) => self.resolve_tuple_expr(vec)?,
                ast::ExprKind::Array(vec) => self.resolve_array_expr(vec)?,
                ast::ExprKind::Struct { ty, fields } => self.resolve_struct_expr(ty, fields)?,
                ast::ExprKind::Bin { lhs, rhs, op } => self.resolve_bin_expr(lhs, rhs, op)?,
                ast::ExprKind::Un { value, op } => self.resolve_un_expr(value, op)?,
                ast::ExprKind::Cast { value, ty } => self.resolve_cast_expr(value, ty)?,
                ast::ExprKind::Id(id) => self.resolve_id_expr(expr.span, id)?,
                ast::ExprKind::Field { value, kind } => self.resolve_field_expr(value, kind)?,
                ast::ExprKind::Index { value, index } => self.resolve_index_expr(value, index)?,
                ast::ExprKind::Call { value, args } => self.resolve_call_expr(value, args)?,
                ast::ExprKind::SizeOf(ty) => self.resolve_size_of_expr(ty)?,
                ast::ExprKind::Proc {
                    params,
                    result,
                    block,
                } => self.resolve_proc_expr(params, result, block)?,
            },
        })
    }

    fn resolve_assign_stmt(
        &mut self,
        target: ast::Expr,
        op: AssignOp,
        value: ast::Expr,
    ) -> ResolveResult<hir::StmtKind> {
        Ok(hir::StmtKind::Assign {
            target: self.resolve_expr(target)?,
            op,
            value: self.resolve_expr(value)?,
        })
    }

    fn resolve_if_stmt(
        &mut self,
        condition: ast::Expr,
        then: ast::Block,
        else_: Option<Box<ast::Stmt>>,
    ) -> ResolveResult<hir::StmtKind> {
        let condition = self.resolve_expr(condition)?;

        self.push_scope(ScopeKind::Block);
        let then = self.resolve_block(then)?;
        self.pop_scope();

        let else_ = match else_ {
            Some(stmt) => Some(Box::new(self.resolve_stmt(*stmt)?)),
            None => None,
        };

        Ok(hir::StmtKind::If {
            condition,
            then,
            else_,
        })
    }

    fn resolve_case_arm(&mut self, arm: ast::CaseArm) -> ResolveResult<hir::CaseArm> {
        let value = self.resolve_expr(arm.value)?;

        self.push_scope(ScopeKind::Block);
        let then = self.resolve_block(arm.then)?;
        self.pop_scope();

        Ok(hir::CaseArm { value, then })
    }

    fn resolve_case_stmt(
        &mut self,
        value: ast::Expr,
        arms: Vec<ast::CaseArm>,
        else_: Option<ast::Block>,
    ) -> ResolveResult<hir::StmtKind> {
        let value = self.resolve_expr(value)?;

        self.push_scope(ScopeKind::Block);
        let arms = arms
            .into_iter()
            .map(|arm| self.resolve_case_arm(arm))
            .collect::<ResolveResult<_>>()?;
        self.pop_scope();

        let else_ = match else_ {
            Some(block) => {
                self.push_scope(ScopeKind::Block);
                let block = self.resolve_block(block)?;
                self.pop_scope();

                Some(block)
            }
            None => None,
        };

        Ok(hir::StmtKind::Case { value, arms, else_ })
    }

    fn resolve_while_stmt(
        &mut self,
        condition: ast::Expr,
        block: ast::Block,
    ) -> ResolveResult<hir::StmtKind> {
        let condition = self.resolve_expr(condition)?;

        self.push_scope(ScopeKind::Block);
        let block = self.resolve_block(block)?;
        self.pop_scope();

        Ok(hir::StmtKind::While { condition, block })
    }

    fn resolve_for_stmt(
        &mut self,
        init: Box<ast::Stmt>,
        condition: ast::Expr,
        step: Box<ast::Stmt>,
        block: ast::Block,
    ) -> ResolveResult<hir::StmtKind> {
        self.push_scope(ScopeKind::Block);

        let init = self.resolve_stmt(*init)?;
        let condition = self.resolve_expr(condition)?;
        let step = self.resolve_stmt(*step)?;
        let block = self.resolve_block(block)?;

        self.pop_scope();

        Ok(hir::StmtKind::For {
            init: Box::new(init),
            condition,
            step: Box::new(step),
            block,
        })
    }

    fn resolve_return_stmt(&mut self, expr: Option<ast::Expr>) -> ResolveResult<hir::StmtKind> {
        Ok(hir::StmtKind::Return(match expr {
            Some(expr) => Some(self.resolve_expr(expr)?),
            None => None,
        }))
    }

    fn resolve_defer_stmt(&mut self, defer_kind: ast::DeferKind) -> ResolveResult<hir::StmtKind> {
        Ok(hir::StmtKind::Defer(match defer_kind {
            ast::DeferKind::Single(stmt) => {
                hir::DeferKind::Single(Box::new(self.resolve_stmt(*stmt)?))
            }
            ast::DeferKind::Block(block) => {
                self.push_scope(ScopeKind::Block);
                let kind = hir::DeferKind::Block(self.resolve_block(block)?);
                self.pop_scope();

                kind
            }
        }))
    }

    fn resolve_stmt(&mut self, stmt: ast::Stmt) -> ResolveResult<hir::Stmt> {
        Ok(hir::Stmt {
            span: stmt.span,
            kind: match stmt.kind {
                ast::StmtKind::Decl(decl) => hir::StmtKind::Decl(self.resolve_decl(decl)?),
                ast::StmtKind::Assign { target, op, value } => {
                    self.resolve_assign_stmt(target, op, value)?
                }
                ast::StmtKind::If {
                    condition,
                    then,
                    else_,
                } => self.resolve_if_stmt(condition, then, else_)?,
                ast::StmtKind::Case { value, arms, else_ } => {
                    self.resolve_case_stmt(value, arms, else_)?
                }
                ast::StmtKind::While { condition, block } => {
                    self.resolve_while_stmt(condition, block)?
                }
                ast::StmtKind::For {
                    init,
                    condition,
                    step,
                    block,
                } => self.resolve_for_stmt(init, condition, step, block)?,
                ast::StmtKind::Block(block) => {
                    self.push_scope(ScopeKind::Block);
                    let block = hir::StmtKind::Block(self.resolve_block(block)?);
                    self.pop_scope();
                    block
                }
                ast::StmtKind::Return(expr) => self.resolve_return_stmt(expr)?,
                ast::StmtKind::Defer(defer_kind) => self.resolve_defer_stmt(defer_kind)?,
                ast::StmtKind::Break => hir::StmtKind::Break,
                ast::StmtKind::Continue => hir::StmtKind::Continue,
                ast::StmtKind::Expr(expr) => hir::StmtKind::Expr(self.resolve_expr(expr)?),
            },
        })
    }

    fn resolve_block(&mut self, block: ast::Block) -> ResolveResult<hir::Block> {
        let mut stmts = vec![];

        for stmt in &block.stmts {
            if let ast::StmtKind::Decl(decl) = &stmt.kind {
                self.declare_decl(decl.span, &decl.kind)?
            }
        }

        for stmt in block.stmts {
            stmts.push(self.resolve_stmt(stmt)?);
        }

        Ok(hir::Block {
            span: block.span,
            stmts,
        })
    }

    fn resolve_struct_const_value(
        &mut self,
        fields: Vec<ast::StructField>,
    ) -> ResolveResult<hir::ConstValue> {
        Ok(hir::ConstValue::Struct {
            fields: fields
                .into_iter()
                .map(|f| {
                    Ok(hir::StructField {
                        span: f.span,
                        name: f.name,
                        hint: self.resolve_type_hint(f.hint)?,
                    })
                })
                .collect::<ResolveResult<Vec<_>>>()?,
        })
    }

    fn resolve_enum_const_value(
        &mut self,
        repr: Option<ast::TypeHint>,
        members: Vec<ast::EnumMember>,
    ) -> ResolveResult<hir::ConstValue> {
        Ok(hir::ConstValue::Enum {
            repr: match repr {
                Some(ty) => Some(self.resolve_type_hint(ty)?),
                None => None,
            },
            members: members
                .into_iter()
                .map(|m| {
                    let sym = self.insert_symbol(m.span, &m.name, SymbolKind::Const)?;
                    Ok(hir::EnumMember {
                        span: m.span,
                        sym,
                        value: match m.value {
                            Some(value) => Some(self.resolve_expr(value)?),
                            None => None,
                        },
                    })
                })
                .collect::<ResolveResult<Vec<_>>>()?,
        })
    }

    fn resolve_union_const_value(
        &mut self,
        members: Vec<ast::UnionMember>,
    ) -> ResolveResult<hir::ConstValue> {
        Ok(hir::ConstValue::Union {
            members: members
                .into_iter()
                .map(|f| {
                    Ok(hir::UnionMember {
                        span: f.span,
                        name: f.name,
                        hint: self.resolve_type_hint(f.hint)?,
                    })
                })
                .collect::<ResolveResult<Vec<_>>>()?,
        })
    }

    fn resolve_proc_const_value(
        &mut self,
        params: Vec<ast::ProcParam>,
        result: Option<ast::TypeHint>,
        block: ast::Block,
    ) -> ResolveResult<hir::ConstValue> {
        self.push_scope(ScopeKind::Proc);

        let params = self.resolve_proc_params(params)?;
        let result = match result {
            Some(result) => Some(self.resolve_type_hint(result)?),
            None => None,
        };
        let block = self.resolve_block(block)?;

        self.pop_scope();

        Ok(hir::ConstValue::Proc {
            params,
            result,
            block,
        })
    }

    fn resolve_extern_proc_const_value(
        &mut self,
        name: String,
        params: Vec<ast::ProcParam>,
        result: Option<ast::TypeHint>,
    ) -> ResolveResult<hir::ConstValue> {
        self.push_scope(ScopeKind::ExternProc);

        let params = self.resolve_proc_params(params)?;
        let result = match result {
            Some(result) => Some(self.resolve_type_hint(result)?),
            None => None,
        };

        self.pop_scope();

        Ok(hir::ConstValue::ExternalProc {
            name,
            params,
            result,
        })
    }

    fn resolve_const_decl_kind(
        &mut self,
        span: Span,
        const_decl: ast::ConstDecl,
    ) -> ResolveResult<hir::ConstDecl> {
        let sym = self
            .lookup_symbol(span, &const_decl.name)
            .unwrap_or_else(|_| {
                panic!(
                    "bug: no constant named `{}` found after declaration",
                    const_decl.name
                )
            });

        let hint = match const_decl.hint {
            Some(hint) => Some(self.resolve_type_hint(hint)?),
            None => None,
        };

        let value = match const_decl.value {
            ast::ConstValue::Struct { fields } => self.resolve_struct_const_value(fields)?,
            ast::ConstValue::Enum { repr, members } => {
                self.resolve_enum_const_value(repr, members)?
            }
            ast::ConstValue::Union { members } => self.resolve_union_const_value(members)?,
            ast::ConstValue::Proc {
                params,
                result,
                block,
            } => self.resolve_proc_const_value(params, result, block)?,
            ast::ConstValue::ExternalProc {
                name,
                params,
                result,
            } => self.resolve_extern_proc_const_value(name, params, result)?,
            ast::ConstValue::Value(expr) => hir::ConstValue::Value(self.resolve_expr(expr)?),
        };

        Ok(hir::ConstDecl {
            name: const_decl.name,
            sym,
            hint,
            value,
        })
    }

    fn resolve_var_decl_kind(
        &mut self,
        span: Span,
        var_decl: ast::VarDecl,
    ) -> ResolveResult<hir::VarDecl> {
        let hint = match var_decl.hint {
            Some(hint) => Some(self.resolve_type_hint(hint)?),
            None => None,
        };

        let value = match var_decl.value {
            Some(value) => {
                let expr = self.resolve_expr(value)?;
                Some(expr)
            }
            None => None,
        };

        let sym = self.insert_symbol(span, &var_decl.name, SymbolKind::Var)?;

        Ok(hir::VarDecl {
            name: var_decl.name,
            sym,
            hint,
            value,
        })
    }

    fn resolve_decl_kind(
        &mut self,
        span: Span,
        decl_kind: ast::DeclKind,
    ) -> ResolveResult<hir::DeclKind> {
        match decl_kind {
            ast::DeclKind::Const(const_decl) => Ok(hir::DeclKind::Const(
                self.resolve_const_decl_kind(span, const_decl)?,
            )),
            ast::DeclKind::Var(var_decl) => Ok(hir::DeclKind::Var(
                self.resolve_var_decl_kind(span, var_decl)?,
            )),
        }
    }

    fn resolve_decl(&mut self, decl: ast::Decl) -> ResolveResult<hir::Decl> {
        Ok(hir::Decl {
            span: decl.span,
            kind: self.resolve_decl_kind(decl.span, decl.kind)?,
            init: decl.init,
        })
    }

    fn resolve_builtins(&mut self) -> ResolveResult<ResolvedBuiltins> {
        let mut symbols = HashMap::new();

        for (name, builtin) in BUILTINS.entries() {
            symbols.insert(
                self.insert_symbol(Span::POISONED, name, SymbolKind::Const)?,
                *builtin,
            );
        }

        Ok(symbols)
    }

    fn declare_constant(&mut self, span: Span, decl: &ast::ConstDecl) -> ResolveResult<SymbolId> {
        self.insert_symbol(span, &decl.name, SymbolKind::Const)
    }

    fn declare_decl(&mut self, span: Span, decl: &ast::DeclKind) -> ResolveResult<()> {
        if let ast::DeclKind::Const(constant) = decl {
            self.declare_constant(span, constant)?;
        }

        Ok(())
    }

    pub fn resolve(mut self, files: Vec<ast::File>) -> ResolveResult<ResolveResults> {
        let mut program = Program::default();

        self.push_scope(ScopeKind::File);
        let builtins = self.resolve_builtins()?;

        for file in &files {
            for decl in &file.declarations {
                self.declare_decl(decl.span, &decl.kind)?
            }
        }

        for file in files {
            for decl in file.declarations {
                program.declarations.push(self.resolve_decl(decl)?);
            }
        }

        self.pop_scope();

        Ok(ResolveResults {
            program,
            builtins,
            symbol_table: self.symbol_table,
        })
    }
}
