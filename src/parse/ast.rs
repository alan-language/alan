use crate::{
    ctxt::source_map::FileId,
    lex::{span::Span, token::Token},
};
use thin_vec::ThinVec;

#[derive(Clone, Debug)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Band,
    Bor,
    Xor,
    And,
    Or,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl BinOp {
    pub fn is_arith(&self) -> bool {
        matches!(
            self,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem
        )
    }

    pub fn is_bitwise(&self) -> bool {
        matches!(
            self,
            BinOp::Band | BinOp::Bor | BinOp::Xor | BinOp::Shl | BinOp::Shr
        )
    }

    pub fn is_compare(&self) -> bool {
        matches!(
            self,
            BinOp::Eq | BinOp::Ne | BinOp::Gt | BinOp::Ge | BinOp::Lt | BinOp::Le
        )
    }

    pub fn is_logical(&self) -> bool {
        matches!(self, BinOp::And | BinOp::Or)
    }
}

#[derive(Clone, Debug)]
pub enum UnOp {
    Neg,
    Not,
    AddressOf,
}

impl UnOp {
    pub fn is_arith(&self) -> bool {
        matches!(self, UnOp::Neg)
    }

    pub fn is_logical(&self) -> bool {
        matches!(self, UnOp::Not)
    }
}

#[derive(Clone, Debug)]
pub enum AssignOp {
    Default,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Band,
    Bor,
    Xor,
}

#[derive(Clone, Debug)]
pub enum TypeHintKind {
    Id(String),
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
pub enum Lit {
    Int(Token),
    Float(Token),
    Bool(Token),
    String(Token),
    Char(Token),
    Nil,
}

#[derive(Clone, Debug)]
pub struct StructFieldInit {
    pub span: Span,
    pub name: String,
    pub value: Expr,
}

#[derive(Clone, Debug)]
pub enum StructInitFields {
    Named(ThinVec<StructFieldInit>),
    Ordered(ThinVec<Expr>),
}

#[derive(Clone, Debug)]
pub enum FieldAccess {
    Name(String),
    Deref,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Lit(Lit),
    Tuple(ThinVec<Expr>),
    Array(ThinVec<Expr>),
    Struct {
        ty: Box<Expr>,
        fields: StructInitFields,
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
    Id(String),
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
            | StmtKind::Case { .. }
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
pub struct UnionMember {
    pub span: Span,
    pub name: String,
    pub hint: TypeHint,
}

#[derive(Clone, Debug)]
pub struct EnumMember {
    pub span: Span,
    pub name: String,
    pub value: Option<Expr>,
}

#[derive(Clone, Debug)]
pub struct ProcParam {
    pub span: Span,
    pub name: String,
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

impl ConstValue {
    pub(crate) fn has_closing_brace(&self) -> bool {
        match self {
            ConstValue::Struct { .. }
            | ConstValue::Enum { .. }
            | ConstValue::Union { .. }
            | ConstValue::Proc { .. } => true,
            ConstValue::ExternalProc { .. } | ConstValue::Value(_) => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ConstDecl {
    pub name: String,
    pub hint: Option<TypeHint>,
    pub value: ConstValue,
}

#[derive(Clone, Debug)]
pub struct VarDecl {
    pub name: String,
    pub hint: Option<TypeHint>,
    pub value: Option<Expr>,
}

#[derive(Clone, Copy, Debug)]
pub enum DeclInit {
    Const,
    Var,
    None,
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

impl Decl {
    pub(crate) fn requires_semi(&self) -> bool {
        match &self.kind {
            DeclKind::Const(decl) => !decl.value.has_closing_brace(),
            DeclKind::Var(_) => true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Directive {
    pub name: String,
    pub args: Vec<Token>,
}

#[derive(Clone, Debug)]
pub struct File {
    pub id: FileId,
    pub declarations: Vec<Decl>,
    pub directives: Vec<Directive>,
}
