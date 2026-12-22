use crate::{
    lex::{span::Span, token::Token},
    parse::ast::{AssignOp, BinOp, DeclInit, FieldAccess, Lit, UnOp},
    resolve::symbol::SymbolId,
};
use thin_vec::ThinVec;

#[derive(Clone, Debug)]
pub enum TypeHintKind {
    Id(SymbolId),
    Never,
    Ptr(Box<TypeHint>),
    Proc {
        params: Vec<TypeHint>,
        result: Option<Box<TypeHint>>,
    },
    Tuple(Vec<TypeHint>),
    Slice(Box<TypeHint>),
    Array {
        len: Token,
        ty: Box<TypeHint>,
    },
}

#[derive(Clone, Debug)]
pub struct TypeHint {
    pub span: Span,
    pub kind: TypeHintKind,
}

#[derive(Clone, Debug)]
pub struct ConstructorField {
    pub span: Span,
    pub name: String,
    pub value: Expr,
}

#[derive(Clone, Debug)]
pub enum ConstructorFields {
    Named(ThinVec<ConstructorField>),
    Ordered(ThinVec<Expr>),
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Lit(Lit),
    Tuple(ThinVec<Expr>),
    Array(ThinVec<Expr>),
    Constructor {
        ty: SymbolId,
        fields: ConstructorFields,
    },
    Bin {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        op: BinOp,
    },
    Un {
        value: Box<Expr>,
        op: UnOp,
    },
    Cast {
        value: Box<Expr>,
        ty: TypeHint,
    },
    Id(SymbolId),
    Field {
        value: Box<Expr>,
        kind: FieldAccess,
    },
    Index {
        value: Box<Expr>,
        index: Box<Expr>,
    },
    Call {
        value: Box<Expr>,
        args: ThinVec<Expr>,
    },
    SizeOf(TypeHint),
    Proc {
        params: Vec<ProcParam>,
        result: Option<TypeHint>,
        block: Block,
    },
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub span: Span,
    pub kind: ExprKind,
}

#[derive(Clone, Debug)]
pub enum DeferKind {
    Single(Box<Stmt>),
    Block(Block),
}

#[derive(Clone, Debug)]
pub struct CaseArm {
    pub value: Expr,
    pub then: Block,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Decl(Decl),
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
    },
    If {
        condition: Expr,
        then: Block,
        else_: Option<Box<Stmt>>,
    },
    Case {
        value: Expr,
        arms: Vec<CaseArm>,
        else_: Option<Block>,
    },
    While {
        condition: Expr,
        block: Block,
    },
    For {
        init: Box<Stmt>,
        condition: Expr,
        step: Box<Stmt>,
        block: Block,
    },
    Block(Block),
    Return(Option<Expr>),
    Defer(DeferKind),
    Break,
    Continue,
    Expr(Expr),
}

impl StmtKind {
    pub fn has_closing_brace(&self) -> bool {
        match self {
            StmtKind::Decl(_)
            | StmtKind::Assign { .. }
            | StmtKind::Block(_)
            | StmtKind::Return(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Expr(_) => false,
            StmtKind::If { .. }
            | Self::Case { .. }
            | StmtKind::While { .. }
            | StmtKind::For { .. } => true,
            StmtKind::Defer(kind) => match kind {
                DeferKind::Single(_) => false,
                DeferKind::Block(_) => true,
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub span: Span,
    pub kind: StmtKind,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub span: Span,
    pub stmts: Vec<Stmt>,
}

#[derive(Clone, Debug)]
pub struct StructField {
    pub span: Span,
    pub name: String,
    pub hint: TypeHint,
}

#[derive(Clone, Debug)]
pub struct EnumMember {
    pub span: Span,
    pub sym: SymbolId,
    pub value: Option<Expr>,
}

#[derive(Clone, Debug)]
pub struct UnionMember {
    pub span: Span,
    pub name: String,
    pub hint: TypeHint,
}

#[derive(Clone, Debug)]
pub struct ProcParam {
    pub span: Span,
    pub name: String,
    pub sym: SymbolId,
    pub hint: TypeHint,
}

#[derive(Clone, Debug)]
pub enum ConstValue {
    Struct {
        fields: Vec<StructField>,
    },
    Enum {
        repr: Option<TypeHint>,
        members: Vec<EnumMember>,
    },
    Union {
        members: Vec<UnionMember>,
    },
    Proc {
        params: Vec<ProcParam>,
        result: Option<TypeHint>,
        block: Block,
    },
    ExternalProc {
        name: String,
        params: Vec<ProcParam>,
        result: Option<TypeHint>,
    },
    Value(Expr),
}

#[derive(Clone, Debug)]
pub struct ConstDecl {
    pub name: String,
    pub sym: SymbolId,
    pub hint: Option<TypeHint>,
    pub value: ConstValue,
}

#[derive(Clone, Debug)]
pub struct VarDecl {
    pub name: String,
    pub sym: SymbolId,
    pub hint: Option<TypeHint>,
    pub value: Option<Expr>,
}

#[derive(Clone, Debug)]
pub enum DeclKind {
    Const(ConstDecl),
    Var(VarDecl),
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub span: Span,
    pub kind: DeclKind,
    pub init: DeclInit,
}

#[derive(Clone, Debug)]
pub struct Directive {
    pub name: String,
    pub args: Vec<Token>,
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub declarations: Vec<Decl>,
    pub directives: Vec<Directive>,
}
