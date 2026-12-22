use miette::{Diagnostic, NamedSource, SourceSpan};
use std::sync::Arc;
use thiserror::Error;

#[derive(Error, Diagnostic, Debug)]
pub enum Marker {
    #[error("this type is `{ty}`")]
    #[diagnostic(severity(advice))]
    ThisType {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label()]
        span: SourceSpan,
    },
}

#[derive(Error, Diagnostic, Debug)]
pub enum TypeCheckError {
    #[error("expected `{expected}` type, but got `{got}` type")]
    #[diagnostic(code(tycheck::types_missmatch))]
    TypesMissmatch {
        expected: String,
        got: String,
        #[related]
        markers: Vec<Marker>,
    },
    #[error("expected `{expected}` args, but got `{got}` args")]
    #[diagnostic(code(tycheck::arity_missmatch))]
    ArityMissmatch {
        expected: usize,
        got: usize,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("arity missmatch here")]
        span: SourceSpan,
    },
    #[error("found amigious type. type hint is needed")]
    #[diagnostic(code(tycheck::type_hint_needed))]
    TypeHintNeeded {
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this type is ambigious")]
        span: SourceSpan,
    },
    #[error("found unknown type")]
    #[diagnostic(code(tycheck::unknown_type))]
    UnknownType {
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this type is unknown")]
        span: SourceSpan,
    },
    #[error("type `{ty}` has no size")]
    #[diagnostic(code(tycheck::no_size_for_type))]
    NoSizeForType {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this is invalid")]
        span: SourceSpan,
    },
    #[error("type `{ty}` is comptime-only")]
    #[diagnostic(code(tycheck::comptime_only))]
    ComptimeOnly {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("usage as a runtime value here...")]
        span: SourceSpan,
    },
    #[error("this symbol is not a type")]
    #[diagnostic(code(tycheck::not_a_type))]
    NotAType {
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this symbol is not a type")]
        span: SourceSpan,
    },
    #[error("value of type `{got}` couldn't be indexed")]
    #[diagnostic(code(tycheck::invalid_index))]
    InvalidIndex {
        got: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this value couldn't be indexed")]
        span: SourceSpan,
    },
    #[error("value of type `{got}` couldn't be called")]
    #[diagnostic(code(tycheck::invalid_call))]
    InvalidCall {
        got: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this value couldn't be call")]
        span: SourceSpan,
    },
    #[error("type `{ty}` doesn't support field access")]
    #[diagnostic(code(tycheck::invalid_field_access))]
    InvalidFieldAccess {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this field access is invalid")]
        span: SourceSpan,
    },
    #[error("value of type `{from}` couldn't be casted to of type `{to}`")]
    #[diagnostic(code(tycheck::invalid_cast))]
    InvalidCast {
        from: String,
        to: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this cast is invalid")]
        span: SourceSpan,
    },
    #[error("invalid binary operation with type `{ty}`")]
    #[diagnostic(code(tycheck::invalid_binary_operation))]
    InvalidBinOp {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this type is `{ty}`")]
        first: SourceSpan,
        #[label("this type is `{ty}`")]
        second: SourceSpan,
    },
    #[error("could not match value of type `{ty}`")]
    #[diagnostic(code(tycheck::invalid_case))]
    InvalidCase {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this `case` statement is invalid")]
        span: SourceSpan,
    },
    #[error("invalid assign operation with type `{ty}`")]
    #[diagnostic(code(tycheck::invalid_assign_op))]
    InvalidAssignOp {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this type is `{ty}`")]
        first: SourceSpan,
        #[label("this type is `{ty}`")]
        second: SourceSpan,
    },
    #[error("invalid deref operation with type `{ty}`")]
    #[diagnostic(code(tycheck::invalid_deref_operation))]
    InvalidDerefOp {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this operation is invalid")]
        span: SourceSpan,
    },
    #[error("invalid unary operation with type `{ty}`")]
    #[diagnostic(code(tycheck::invalid_unary_operation))]
    InvalidUnOp {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this operation is invalid")]
        span: SourceSpan,
    },
    #[error("`{ty}` is not a struct type")]
    #[diagnostic(code(tycheck::not_a_struct_type))]
    NotAStructType {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this literal is invalid")]
        span: SourceSpan,
    },
    #[error("value couldn't be a constant")]
    #[diagnostic(code(tycheck::non_const))]
    NonConst {
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this value couldn't be a constant")]
        span: SourceSpan,
    },
    #[error("enum couldn't be represented as `{ty}`")]
    #[diagnostic(code(tycheck::invalid_enum_repr))]
    InvalidEnumRepr {
        ty: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this representation is invalid")]
        span: SourceSpan,
    },
    #[error("could not initialize union of type `{ty}`. expected `1` field, got `{got}`")]
    #[diagnostic(code(tycheck::invalid_union_expr))]
    InvalidUnionExpr {
        ty: String,
        got: usize,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this union initialization is invalid")]
        span: SourceSpan,
    },
    #[error("`{len}` is wrong array len")]
    #[diagnostic(code(tycheck::invalid_array_length))]
    InvalidArrayLength {
        len: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this literal is invalid")]
        span: SourceSpan,
    },
    #[error("unknown field `{field}` for struct `{struct_}`")]
    #[diagnostic(code(tycheck::unknown_struct_field))]
    UnknownStructField {
        field: String,
        struct_: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this field access is invalid")]
        span: SourceSpan,
    },
    #[error("unknown member `{member}` for union `{union_}`")]
    #[diagnostic(code(tycheck::unknown_union_member))]
    UnknownUnionMember {
        member: String,
        union_: String,
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this field access is invalid")]
        span: SourceSpan,
    },
    #[error("union literal must name its field")]
    #[diagnostic(code(tycheck::union_positional_init))]
    UnionPositionalInit {
        #[source_code]
        src: Arc<NamedSource<String>>,
        #[label("this literal is invalid")]
        span: SourceSpan,
    },
}
