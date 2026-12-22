pub mod errors;
pub mod tir;
pub mod ty;

use crate::{
    ctxt::{CompileCtxt, source_map::FileId},
    lex::{span::Span, token::Token},
    parse::ast::{self, AssignOp, BinOp, UnOp},
    resolve::{Builtin, ResolvedBuiltins, hir, symbol::SymbolId},
    tycheck::{
        errors::{Marker, TypeCheckError},
        tir::IntrinsicField,
        ty::{
            Comptime, ComptimePrimitive, Enum, Struct, StructField, StructId, Type, TypeId,
            TypeTable, Union, UnionId, UnionMember,
        },
    },
    util::NoHashMap,
};
use miette::NamedSource;
use nohash_hasher::BuildNoHashHasher;
use std::sync::Arc;
use thin_vec::{ThinVec, thin_vec};

#[derive(Debug, Clone, Copy)]
struct Expectation {
    span: Option<Span>,
    ty: TypeId,
}

pub type TypeCheckResult<T> = Result<T, TypeCheckError>;

pub struct TypeCheckResults {
    pub types_table: TypeTable,
    pub tir: tir::Program,
}

#[derive(Clone, Copy)]
pub struct TypeCheckFnCtxt {
    span: Span,
    return_type: TypeId,
}

pub struct TypeChecker<'a, 'b> {
    ctxt: &'a CompileCtxt,
    resolved_builtins: &'b ResolvedBuiltins,
    type_table: TypeTable,
    symbol_types: NoHashMap<SymbolId, TypeId>,
    function_ctxts: Vec<TypeCheckFnCtxt>,
}

impl<'a, 'b> TypeChecker<'a, 'b> {
    pub fn new(ctxt: &'a CompileCtxt, resolved_builtins: &'b ResolvedBuiltins) -> Self {
        Self {
            ctxt,
            resolved_builtins,
            type_table: TypeTable::new(),
            symbol_types: NoHashMap::with_hasher(BuildNoHashHasher::new()),
            function_ctxts: Vec::new(),
        }
    }

    fn named_source(&self, file: FileId) -> Arc<NamedSource<String>> {
        self.ctxt.source_map.get(file).clone()
    }

    fn function_ctxt(&self) -> Option<TypeCheckFnCtxt> {
        self.function_ctxts.last().copied()
    }

    fn push_function_ctxt(&mut self, span: Span, return_type: TypeId) {
        self.function_ctxts
            .push(TypeCheckFnCtxt { span, return_type });
    }

    fn pop_function_ctxt(&mut self) {
        self.function_ctxts.pop();
    }

    fn arity_missmatch(&self, expected: usize, got: usize, span: Span) -> TypeCheckError {
        TypeCheckError::ArityMissmatch {
            expected,
            got,
            src: self.named_source(span.file),
            span: span.span,
        }
    }

    fn types_mismatch(
        &self,
        expected: &Type,
        got: &Type,
        expected_span: Option<Span>,
        got_span: Option<Span>,
    ) -> TypeCheckError {
        let expected_ty = expected.to_string(&self.type_table);
        let got_ty = got.to_string(&self.type_table);

        let mut markers = vec![];

        if let Some(expected_span) = expected_span {
            markers.push(Marker::ThisType {
                ty: expected_ty.clone(),
                src: self.named_source(expected_span.file),
                span: expected_span.span,
            })
        }

        if let Some(got_span) = got_span {
            markers.push(Marker::ThisType {
                ty: got_ty.clone(),
                src: self.named_source(got_span.file),
                span: got_span.span,
            })
        }

        TypeCheckError::TypesMissmatch {
            expected: expected_ty.clone(),
            got: got_ty.clone(),
            markers,
        }
    }

    fn types_mismatch_ids(
        &self,
        expected: TypeId,
        got: TypeId,
        expected_span: Option<Span>,
        got_span: Option<Span>,
    ) -> TypeCheckError {
        let expected_ty = self
            .type_table
            .get_type(expected)
            .to_string(&self.type_table);
        let got_ty = self.type_table.get_type(got).to_string(&self.type_table);

        let mut markers = vec![];

        if let Some(expected_span) = expected_span {
            markers.push(Marker::ThisType {
                ty: expected_ty.clone(),
                src: self.named_source(expected_span.file),
                span: expected_span.span,
            })
        }

        if let Some(got_span) = got_span {
            markers.push(Marker::ThisType {
                ty: got_ty.clone(),
                src: self.named_source(got_span.file),
                span: got_span.span,
            })
        }

        TypeCheckError::TypesMissmatch {
            expected: expected_ty,
            got: got_ty,
            markers,
        }
    }

    fn types_mismatch_str<S: AsRef<str>>(
        &self,
        expected: S,
        got: S,
        expected_span: Option<Span>,
        got_span: Option<Span>,
    ) -> TypeCheckError {
        let mut markers = vec![];

        if let Some(expected_span) = expected_span {
            markers.push(Marker::ThisType {
                ty: expected.as_ref().to_owned(),
                src: self.named_source(expected_span.file),
                span: expected_span.span,
            })
        }

        if let Some(got_span) = got_span {
            markers.push(Marker::ThisType {
                ty: got.as_ref().to_owned(),
                src: self.named_source(got_span.file),
                span: got_span.span,
            })
        }

        TypeCheckError::TypesMissmatch {
            expected: expected.as_ref().to_owned(),
            got: got.as_ref().to_owned(),
            markers,
        }
    }

    fn types_equal(
        &mut self,
        expected: TypeId,
        got: TypeId,
        expected_span: Option<Span>,
        got_span: Option<Span>,
    ) -> TypeCheckResult<()> {
        if self.type_table.eq(expected, got) {
            Ok(())
        } else {
            Err(self.types_mismatch_ids(expected, got, expected_span, got_span))
        }
    }

    fn infer_id_type_hint(&mut self, span: Span, sym: SymbolId) -> TypeCheckResult<TypeId> {
        match self.type_table.get_type(
            *self
                .symbol_types
                .get(&sym)
                .expect("bug: no type registered for symbol in type hint"),
        ) {
            Type::Comptime(ct) => match ct {
                Comptime::Struct(id) => Ok(self.type_table.struct_(*id)),
                Comptime::Enum(id) => Ok(self.type_table.enum_(*id)),
                Comptime::Union(id) => Ok(self.type_table.union_(*id)),
                Comptime::Primitive(prim) => Ok(match prim {
                    ComptimePrimitive::S8 => self.type_table.s8(),
                    ComptimePrimitive::S16 => self.type_table.s16(),
                    ComptimePrimitive::S32 => self.type_table.s32(),
                    ComptimePrimitive::S64 => self.type_table.s64(),
                    ComptimePrimitive::U8 => self.type_table.u8(),
                    ComptimePrimitive::U16 => self.type_table.u16(),
                    ComptimePrimitive::U32 => self.type_table.u32(),
                    ComptimePrimitive::U64 => self.type_table.u64(),
                    ComptimePrimitive::F32 => self.type_table.f32(),
                    ComptimePrimitive::F64 => self.type_table.f64(),
                    ComptimePrimitive::Bool => self.type_table.bool(),
                    ComptimePrimitive::Void => self.type_table.void(),
                    ComptimePrimitive::Never => self.type_table.never(),
                }),
            },
            _ => Err(TypeCheckError::NotAType {
                src: self.named_source(span.file),
                span: span.span,
            }),
        }
    }

    fn infer_never_type_hint(&mut self) -> TypeCheckResult<TypeId> {
        Ok(self.type_table.never())
    }

    fn infer_ptr_type_hint(&mut self, ty: &hir::TypeHint) -> TypeCheckResult<TypeId> {
        let inner = self.infer_type_hint(ty)?;

        Ok(self.type_table.ptr(inner))
    }

    fn infer_proc_type_hint(
        &mut self,
        params: &[hir::TypeHint],
        result: &Option<Box<hir::TypeHint>>,
    ) -> TypeCheckResult<TypeId> {
        let params = params
            .iter()
            .map(|p| self.infer_type_hint(p))
            .collect::<TypeCheckResult<Vec<_>>>()?;
        let result = match result {
            Some(ty) => self.infer_type_hint(ty)?,
            None => self.type_table.void(),
        };

        Ok(self.type_table.proc(params, result))
    }

    fn infer_tuple_type_hint(&mut self, tys: &[hir::TypeHint]) -> TypeCheckResult<TypeId> {
        let tys = tys
            .iter()
            .map(|p| self.infer_type_hint(p))
            .collect::<TypeCheckResult<Vec<_>>>()?;

        Ok(self.type_table.tuple(tys))
    }

    fn infer_slice_type_hint(&mut self, ty: &hir::TypeHint) -> TypeCheckResult<TypeId> {
        let ty = self.infer_type_hint(ty)?;

        Ok(self.type_table.slice(ty))
    }

    fn infer_array_type_hint(
        &mut self,
        span: Span,
        len: &Token,
        ty: &hir::TypeHint,
    ) -> TypeCheckResult<TypeId> {
        let ty = self.infer_type_hint(ty)?;
        let len = match len.lexeme.parse::<usize>() {
            Ok(len) => len,
            Err(_) => {
                return Err(TypeCheckError::InvalidArrayLength {
                    len: len.lexeme.clone(),
                    src: self.named_source(span.file),
                    span: span.span,
                });
            }
        };

        Ok(self.type_table.array(ty, len))
    }

    fn infer_type_hint(&mut self, hint: &hir::TypeHint) -> TypeCheckResult<TypeId> {
        match &hint.kind {
            hir::TypeHintKind::Id(sym) => self.infer_id_type_hint(hint.span, *sym),
            hir::TypeHintKind::Never => self.infer_never_type_hint(),
            hir::TypeHintKind::Ptr(ty) => self.infer_ptr_type_hint(ty),
            hir::TypeHintKind::Proc { params, result } => self.infer_proc_type_hint(params, result),
            hir::TypeHintKind::Tuple(tys) => self.infer_tuple_type_hint(tys),
            hir::TypeHintKind::Slice(ty) => self.infer_slice_type_hint(ty),
            hir::TypeHintKind::Array { len, ty } => self.infer_array_type_hint(hint.span, len, ty),
        }
    }

    fn infer_int_lit(&mut self, span: Span, expectation: Expectation) -> TypeCheckResult<TypeId> {
        match self.type_table.get_type(expectation.ty) {
            Type::S8
            | Type::S16
            | Type::S32
            | Type::S64
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64 => Ok(expectation.ty),
            expected => Err(self.types_mismatch_str(
                expected.to_string(&self.type_table).as_str(),
                "any int",
                expectation.span,
                Some(span),
            )),
        }
    }

    #[inline]
    fn infer_float_lit(&mut self, span: Span, expectation: Expectation) -> TypeCheckResult<TypeId> {
        match self.type_table.get_type(expectation.ty) {
            Type::F32 | Type::F64 => Ok(expectation.ty),
            expected => Err(self.types_mismatch_str(
                expected.to_string(&self.type_table).as_str(),
                "any float",
                expectation.span,
                Some(span),
            )),
        }
    }

    #[inline]
    fn infer_bool_lit(&mut self, span: Span, expectation: Expectation) -> TypeCheckResult<TypeId> {
        match self.type_table.get_type(expectation.ty) {
            Type::Bool => Ok(expectation.ty),
            expected => {
                Err(self.types_mismatch(expected, &Type::Bool, expectation.span, Some(span)))
            }
        }
    }

    fn infer_string_lit(
        &mut self,
        span: Span,
        expectation: Expectation,
    ) -> TypeCheckResult<TypeId> {
        let str = self.type_table.string();

        if self.type_table.eq(expectation.ty, str) {
            Ok(expectation.ty)
        } else {
            Err(self.types_mismatch_ids(expectation.ty, str, expectation.span, Some(span)))
        }
    }

    fn infer_char_lit(&mut self, span: Span, expectation: Expectation) -> TypeCheckResult<TypeId> {
        match self.type_table.get_type(expectation.ty) {
            Type::U8 => Ok(expectation.ty),
            expected => Err(self.types_mismatch(expected, &Type::S8, expectation.span, Some(span))),
        }
    }

    fn infer_nil_lit(&mut self, span: Span, expectation: Expectation) -> TypeCheckResult<TypeId> {
        match self.type_table.get_type(expectation.ty) {
            Type::Ptr(_) => Ok(expectation.ty),
            expected => Err(self.types_mismatch_str(
                expected.to_string(&self.type_table).as_str(),
                "any ptr",
                expectation.span,
                Some(span),
            )),
        }
    }

    fn infer_lit_expr(
        &mut self,
        span: Span,
        lit: ast::Lit,
        expectation: Option<Expectation>,
    ) -> TypeCheckResult<tir::Expr> {
        Ok(tir::Expr {
            span,
            ty: match expectation {
                Some(expectation) => match &lit {
                    ast::Lit::Int(_) => self.infer_int_lit(span, expectation)?,
                    ast::Lit::Float(_) => self.infer_float_lit(span, expectation)?,
                    ast::Lit::Bool(_) => self.infer_bool_lit(span, expectation)?,
                    ast::Lit::String(_) => self.infer_string_lit(span, expectation)?,
                    ast::Lit::Char(_) => self.infer_char_lit(span, expectation)?,
                    ast::Lit::Nil => self.infer_nil_lit(span, expectation)?,
                },
                None => match &lit {
                    ast::Lit::Int(_) => self.type_table.intern_type(Type::S32),
                    ast::Lit::Float(_) => self.type_table.intern_type(Type::F32),
                    ast::Lit::Bool(_) => self.type_table.intern_type(Type::Bool),
                    ast::Lit::String(_) => self.type_table.string(),
                    ast::Lit::Char(_) => self.type_table.intern_type(Type::S8),
                    ast::Lit::Nil => {
                        let void = self.type_table.intern_type(Type::Void);
                        self.type_table.intern_type(Type::Ptr(void))
                    }
                },
            },
            kind: tir::ExprKind::Lit(lit),
        })
    }

    fn infer_tuple_with_expectation(
        &mut self,
        span: Span,
        elements: ThinVec<hir::Expr>,
        expectation: Expectation,
    ) -> TypeCheckResult<tir::Expr> {
        let expected_element_tys = match self.type_table.get_type(expectation.ty) {
            Type::Tuple(tys) => Some(tys.clone()),
            // Note: type missmatch is handled below
            _ => None,
        };
        let elements = match expected_element_tys {
            Some(expected) if expected.len() == elements.len() => elements
                .into_iter()
                .zip(expected)
                .map(|(expr, expected)| {
                    self.infer_expr(
                        expr,
                        Some(Expectation {
                            span: Some(span),
                            ty: expected,
                        }),
                    )
                })
                .collect::<TypeCheckResult<ThinVec<_>>>()?,
            _ => elements
                .into_iter()
                .map(|expr| self.infer_expr(expr, None))
                .collect::<TypeCheckResult<ThinVec<_>>>()?,
        };

        let ty = self
            .type_table
            .tuple(elements.iter().map(|e| e.ty).collect());

        self.types_equal(expectation.ty, ty, expectation.span, Some(span))?;

        Ok(tir::Expr {
            span,
            ty: expectation.ty,
            kind: tir::ExprKind::Tuple(elements),
        })
    }

    fn infer_tuple_without_expectation(
        &mut self,
        span: Span,
        vec: ThinVec<hir::Expr>,
    ) -> TypeCheckResult<tir::Expr> {
        let elements = vec
            .into_iter()
            .map(|e| self.infer_expr(e, None))
            .collect::<TypeCheckResult<ThinVec<_>>>()?;
        let ty = self
            .type_table
            .tuple(elements.iter().map(|e| e.ty).collect());

        Ok(tir::Expr {
            span,
            ty,
            kind: tir::ExprKind::Tuple(elements),
        })
    }

    fn infer_tuple_expr(
        &mut self,
        span: Span,
        vec: ThinVec<hir::Expr>,
        expectation: Option<Expectation>,
    ) -> TypeCheckResult<tir::Expr> {
        match expectation {
            Some(expectation) => self.infer_tuple_with_expectation(span, vec, expectation),
            None => self.infer_tuple_without_expectation(span, vec),
        }
    }

    fn ensure_element_types_equal_and_get_elements_type(
        &mut self,
        span: Span,
        expected_ty: Option<Expectation>,
        elements: &ThinVec<tir::Expr>,
    ) -> TypeCheckResult<TypeId> {
        match elements.first() {
            Some(first) => {
                for element in elements {
                    self.types_equal(first.ty, element.ty, Some(first.span), Some(element.span))?;
                }

                Ok(first.ty)
            }
            None => match expected_ty {
                Some(expected) => Ok(expected.ty),
                None => Err(TypeCheckError::TypeHintNeeded {
                    src: self.named_source(span.file),
                    span: span.span,
                }),
            },
        }
    }

    fn infer_array_with_expectation(
        &mut self,
        span: Span,
        vec: ThinVec<hir::Expr>,
        expectation: Expectation,
    ) -> TypeCheckResult<tir::Expr> {
        let expected_element_ty = match self.type_table.get_type(expectation.ty) {
            Type::Array { ty, .. } => Some(Expectation {
                span: Some(span),
                ty: *ty,
            }),
            // Note: type missmatch will be handled below
            _ => None,
        };

        let len = vec.len();
        let elements = vec
            .into_iter()
            .map(|e| self.infer_expr(e, expected_element_ty))
            .collect::<TypeCheckResult<ThinVec<_>>>()?;

        let element_ty = self.ensure_element_types_equal_and_get_elements_type(
            span,
            expected_element_ty,
            &elements,
        )?;

        let ty = self.type_table.array(element_ty, len);

        self.types_equal(expectation.ty, ty, expectation.span, Some(span))?;

        Ok(tir::Expr {
            span,
            ty,
            kind: tir::ExprKind::Array(elements),
        })
    }

    fn infer_array_without_expectation(
        &mut self,
        span: Span,
        vec: ThinVec<hir::Expr>,
    ) -> TypeCheckResult<tir::Expr> {
        let len = vec.len();
        let elements = vec
            .into_iter()
            .map(|e| self.infer_expr(e, None))
            .collect::<TypeCheckResult<ThinVec<_>>>()?;

        let element_ty =
            self.ensure_element_types_equal_and_get_elements_type(span, None, &elements)?;
        let ty = self.type_table.array(element_ty, len);

        Ok(tir::Expr {
            span,
            ty,
            kind: tir::ExprKind::Array(elements),
        })
    }

    fn infer_array_expr(
        &mut self,
        span: Span,
        vec: ThinVec<hir::Expr>,
        expectation: Option<Expectation>,
    ) -> TypeCheckResult<tir::Expr> {
        match expectation {
            Some(expectation) => self.infer_array_with_expectation(span, vec, expectation),
            None => self.infer_array_without_expectation(span, vec),
        }
    }

    fn infer_struct_named_fields(
        &mut self,
        struct_id: StructId,
        field_initializers: ThinVec<hir::ConstructorField>,
    ) -> TypeCheckResult<ThinVec<tir::StructFieldInit>> {
        let mut result = thin_vec![];

        for field_initializer in field_initializers {
            let field = self
                .type_table
                .get_struct(struct_id)
                .field(&field_initializer.name)
                .cloned();

            match field {
                Some(field) => {
                    let value = self.infer_expr(
                        field_initializer.value,
                        Some(Expectation {
                            span: Some(field.span),
                            ty: field.ty,
                        }),
                    )?;

                    result.push(tir::StructFieldInit {
                        span: field_initializer.span,
                        name: field.name.clone(),
                        value,
                    })
                }
                None => {
                    let struct_name = self.type_table.get_struct(struct_id).name.clone();

                    return Err(TypeCheckError::UnknownStructField {
                        field: field_initializer.name,
                        struct_: struct_name,
                        src: self.named_source(field_initializer.span.file),
                        span: field_initializer.span.span,
                    });
                }
            }
        }

        Ok(result)
    }

    fn infer_struct_ordered_fields(
        &mut self,
        span: Span,
        struct_id: StructId,
        field_initializers: ThinVec<hir::Expr>,
    ) -> TypeCheckResult<ThinVec<tir::StructFieldInit>> {
        let mut result = thin_vec![];

        let fields = self.type_table.get_struct(struct_id).fields.clone();
        if fields.len() != field_initializers.len() {
            return Err(self.arity_missmatch(fields.len(), field_initializers.len(), span));
        }

        for (field, init) in fields.into_iter().zip(field_initializers) {
            let init_span = init.span;

            let value = self.infer_expr(
                init,
                Some(Expectation {
                    span: Some(field.span),
                    ty: field.ty,
                }),
            )?;

            result.push(tir::StructFieldInit {
                span: init_span,
                name: field.name.clone(),
                value,
            });
        }

        Ok(result)
    }

    fn infer_struct_constructor(
        &mut self,
        span: Span,
        struct_id: StructId,
        fields: hir::ConstructorFields,
    ) -> TypeCheckResult<tir::Expr> {
        let fields = match fields {
            hir::ConstructorFields::Named(vec) => self.infer_struct_named_fields(struct_id, vec)?,
            hir::ConstructorFields::Ordered(vec) => {
                self.infer_struct_ordered_fields(span, struct_id, vec)?
            }
        };

        Ok(tir::Expr {
            span,
            kind: tir::ExprKind::Struct {
                id: struct_id,
                fields,
            },
            ty: self.type_table.struct_(struct_id),
        })
    }

    fn infer_union_member(
        &mut self,
        span: Span,
        union_id: UnionId,
        mut field_initializers: ThinVec<hir::ConstructorField>,
    ) -> TypeCheckResult<tir::UnionMemberInit> {
        if field_initializers.len() != 1 {
            return Err(TypeCheckError::InvalidUnionExpr {
                ty: self.type_table.get_union(union_id).name.clone(),
                got: field_initializers.len(),
                src: self.named_source(span.file),
                span: span.span,
            });
        }

        // Safety: we checked above that there is one field initializer
        let member_initializer = field_initializers.pop().unwrap();

        let member = self
            .type_table
            .get_union(union_id)
            .member(&member_initializer.name)
            .cloned();

        match member {
            Some(member) => {
                let value = self.infer_expr(
                    member_initializer.value,
                    Some(Expectation {
                        span: Some(member.span),
                        ty: member.ty,
                    }),
                )?;
                Ok(tir::UnionMemberInit {
                    span: member_initializer.span,
                    name: member.name.clone(),
                    value,
                })
            }
            None => {
                let union_name = self.type_table.get_union(union_id).name.clone();

                return Err(TypeCheckError::UnknownUnionMember {
                    member: member_initializer.name,
                    union_: union_name,
                    src: self.named_source(member_initializer.span.file),
                    span: member_initializer.span.span,
                });
            }
        }
    }

    fn infer_union_constructor(
        &mut self,
        span: Span,
        union_id: UnionId,
        fields: hir::ConstructorFields,
    ) -> TypeCheckResult<tir::Expr> {
        let member = match fields {
            hir::ConstructorFields::Named(field_initializers) => {
                self.infer_union_member(span, union_id, field_initializers)?
            }
            hir::ConstructorFields::Ordered(_) => {
                return Err(TypeCheckError::UnionPositionalInit {
                    src: self.named_source(span.file),
                    span: span.span,
                });
            }
        };

        Ok(tir::Expr {
            span,
            kind: tir::ExprKind::Union {
                id: union_id,
                member: Box::new(member),
            },
            ty: self.type_table.union_(union_id),
        })
    }

    fn infer_constructor_expr(
        &mut self,
        span: Span,
        ty: SymbolId,
        fields: hir::ConstructorFields,
    ) -> TypeCheckResult<tir::Expr> {
        let struct_ty = *self
            .symbol_types
            .get(&ty)
            .expect("bug: no struct lit sym type");

        match self.type_table.get_type(struct_ty) {
            Type::Comptime(Comptime::Struct(struct_id)) => {
                self.infer_struct_constructor(span, *struct_id, fields)
            }
            Type::Comptime(Comptime::Union(union_id)) => {
                self.infer_union_constructor(span, *union_id, fields)
            }
            other => Err(TypeCheckError::NotAStructType {
                src: self.named_source(span.file),
                span: span.span,
                ty: other.to_string(&self.type_table),
            }),
        }
    }

    fn infer_bin_expr(
        &mut self,
        span: Span,
        lhs: Box<hir::Expr>,
        rhs: Box<hir::Expr>,
        op: BinOp,
        expectation: Option<Expectation>,
    ) -> TypeCheckResult<tir::Expr> {
        let expectation = if op.is_arith() | op.is_bitwise() {
            expectation
        } else {
            None
        };

        let lhs = self.infer_expr(*lhs, expectation)?;
        let rhs = self.infer_expr(
            *rhs,
            Some(Expectation {
                span: Some(lhs.span),
                ty: lhs.ty,
            }),
        )?;

        let bool_ty = self.type_table.bool();
        let lhs_ty = self.type_table.get_type(lhs.ty);
        let (ty, valid) = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                (lhs.ty, lhs_ty.is_num())
            }
            BinOp::Gt | BinOp::Ge | BinOp::Lt | BinOp::Le => (bool_ty, lhs_ty.is_num()),
            BinOp::Shl | BinOp::Shr => (lhs.ty, lhs_ty.is_int()),
            BinOp::Band | BinOp::Bor | BinOp::Xor => (lhs.ty, lhs_ty.is_int()),
            BinOp::And | BinOp::Or => (bool_ty, lhs_ty.is_bool()),
            BinOp::Eq | BinOp::Ne => (
                bool_ty,
                lhs_ty.is_num() | lhs_ty.is_enum() | lhs_ty.is_ptr(),
            ),
        };

        if !valid {
            return Err(TypeCheckError::InvalidBinOp {
                ty: self.type_table.get_type(lhs.ty).to_string(&self.type_table),
                src: self.named_source(span.file),
                first: lhs.span.span,
                second: rhs.span.span,
            });
        }

        Ok(tir::Expr {
            span,
            ty,
            kind: tir::ExprKind::Bin {
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                op,
            },
        })
    }

    fn infer_un_expr(
        &mut self,
        span: Span,
        value: Box<hir::Expr>,
        op: UnOp,
        expectation: Option<Expectation>,
    ) -> TypeCheckResult<tir::Expr> {
        let value_expectation = match expectation {
            Some(expectation) => match op {
                UnOp::Neg | UnOp::Not => Some(expectation),
                UnOp::AddressOf => match self.type_table.get_type(expectation.ty) {
                    Type::Ptr(inner) => Some(Expectation {
                        span: expectation.span,
                        ty: *inner,
                    }),
                    // Note: type missmatch is handled in `infer_expr_inner`
                    _ => None,
                },
            },
            None => None,
        };

        let value = self.infer_expr(*value, value_expectation)?;
        let value_ty = self.type_table.get_type(value.ty).clone();

        let (ty, valid) = match op {
            UnOp::Neg => (value.ty, value_ty.is_num()),
            UnOp::Not => (value.ty, value_ty.is_bool()),
            UnOp::AddressOf => (self.type_table.ptr(value.ty), !value_ty.is_proc()),
        };

        if !valid {
            return Err(TypeCheckError::InvalidUnOp {
                ty: value_ty.to_string(&self.type_table),
                src: self.named_source(span.file),
                span: span.span,
            });
        }

        Ok(tir::Expr {
            span,
            ty,
            kind: tir::ExprKind::Un {
                value: Box::new(value),
                op,
            },
        })
    }

    fn infer_cast_expr(
        &mut self,
        span: Span,
        value: Box<hir::Expr>,
        ty: hir::TypeHint,
    ) -> TypeCheckResult<tir::Expr> {
        let ty = self.infer_type_hint(&ty)?;
        let value = Box::new(self.infer_expr(*value, None)?);

        let valid = if self.type_table.eq(ty, value.ty) {
            true
        } else {
            let from_ty = self.type_table.get_type(value.ty);
            let to_ty = self.type_table.get_type(ty);

            // Todo: should we allow cast from int to ptr?
            if from_ty.is_num() {
                if from_ty.is_float() {
                    to_ty.is_num()
                } else {
                    to_ty.is_num() | to_ty.is_bool()
                }
            } else if from_ty.is_ptr() {
                if self.type_table.get_type(from_ty.inner_ty()).is_array() {
                    to_ty.is_int() | to_ty.is_ptr() | to_ty.is_slice()
                } else {
                    to_ty.is_int() | to_ty.is_ptr()
                }
            } else if from_ty.is_bool() {
                to_ty.is_num()
            } else {
                false
            }
        };

        if !valid {
            let from_ty = self.type_table.get_type(value.ty);
            let to_ty = self.type_table.get_type(ty);

            return Err(TypeCheckError::InvalidCast {
                from: from_ty.to_string(&self.type_table),
                to: to_ty.to_string(&self.type_table),
                src: self.named_source(span.file),
                span: span.span,
            });
        }

        Ok(tir::Expr {
            span,
            kind: tir::ExprKind::Cast { value, ty },
            ty,
        })
    }

    fn infer_id_expr(&mut self, span: Span, sym: SymbolId) -> TypeCheckResult<tir::Expr> {
        let ty = *self
            .symbol_types
            .get(&sym)
            .unwrap_or_else(|| panic!("bug: no sym type for id `{sym:?}`"));

        Ok(tir::Expr {
            span,
            kind: tir::ExprKind::Id(sym),
            ty,
        })
    }

    fn try_find_field_intrinsic_and_its_type<S: AsRef<str>>(
        &mut self,
        ty: &Type,
        name: S,
    ) -> Option<(IntrinsicField, TypeId)> {
        match (ty, name.as_ref()) {
            (Type::Array { .. }, "len") | (Type::Slice(_), "len") => {
                Some(((IntrinsicField::Len), self.type_table.u64()))
            }
            (Type::Slice(ty), "data") => Some(((IntrinsicField::Data), self.type_table.ptr(*ty))),
            _ => None,
        }
    }

    fn infer_name_field_expr(
        &mut self,
        span: Span,
        value: Box<hir::Expr>,
        field: String,
    ) -> TypeCheckResult<tir::Expr> {
        let value = self.infer_expr(*value, None)?;

        match self.type_table.get_type(value.ty).clone() {
            Type::Struct(struct_id) => match self.type_table.get_struct(struct_id).field(&field) {
                Some(field) => Ok(tir::Expr {
                    span,
                    kind: tir::ExprKind::Field {
                        value: Box::new(value),
                        kind: ast::FieldAccess::Name(field.name.clone()),
                    },
                    ty: field.ty,
                }),
                None => Err(TypeCheckError::UnknownStructField {
                    field: field.to_owned(),
                    struct_: self.type_table.get_struct(struct_id).name.clone(),
                    src: self.named_source(span.file),
                    span: span.span,
                }),
            },
            Type::Union(union_id) => match self.type_table.get_union(union_id).member(&field) {
                Some(member) => Ok(tir::Expr {
                    span,
                    kind: tir::ExprKind::Field {
                        value: Box::new(value),
                        kind: ast::FieldAccess::Name(member.name.clone()),
                    },
                    ty: member.ty,
                }),
                None => Err(TypeCheckError::UnknownUnionMember {
                    member: field.to_owned(),
                    union_: self.type_table.get_union(union_id).name.clone(),
                    src: self.named_source(span.file),
                    span: span.span,
                }),
            },
            other => match self.try_find_field_intrinsic_and_its_type(&other, field) {
                Some((field, ty)) => Ok(tir::Expr {
                    span,
                    kind: tir::ExprKind::IntrinsicField {
                        value: Box::new(value),
                        field,
                    },
                    ty,
                }),
                None => Err(TypeCheckError::InvalidFieldAccess {
                    ty: other.to_string(&self.type_table),
                    src: self.named_source(span.file),
                    span: span.span,
                }),
            },
        }
    }

    fn infer_deref_field_expr(
        &mut self,
        span: Span,
        value: Box<hir::Expr>,
    ) -> TypeCheckResult<tir::Expr> {
        let value = self.infer_expr(*value, None)?;

        match self.type_table.get_type(value.ty) {
            Type::Ptr(inner) => Ok(tir::Expr {
                span,
                kind: tir::ExprKind::Field {
                    value: Box::new(value),
                    kind: ast::FieldAccess::Deref,
                },
                ty: *inner,
            }),
            _ => Err(TypeCheckError::InvalidDerefOp {
                ty: self
                    .type_table
                    .get_type(value.ty)
                    .to_string(&self.type_table),
                src: self.named_source(span.file),
                span: span.span,
            }),
        }
    }

    fn infer_field_expr(
        &mut self,
        span: Span,
        value: Box<hir::Expr>,
        kind: ast::FieldAccess,
    ) -> TypeCheckResult<tir::Expr> {
        match kind {
            ast::FieldAccess::Name(field) => self.infer_name_field_expr(span, value, field),
            ast::FieldAccess::Deref => self.infer_deref_field_expr(span, value),
        }
    }

    fn infer_index_expr(
        &mut self,
        span: Span,
        value: Box<hir::Expr>,
        index: Box<hir::Expr>,
    ) -> TypeCheckResult<tir::Expr> {
        // Todo: introduce an array expectation here?
        let value = self.infer_expr(*value, None)?;
        let u64 = self.type_table.u64();
        let index = self.infer_expr(
            *index,
            Some(Expectation {
                span: None,
                ty: u64,
            }),
        )?;

        let ty = match self.type_table.get_type(value.ty) {
            Type::Array { ty, .. } => *ty,
            Type::Slice(ty) => *ty,
            Type::Ptr(ty) => *ty,
            _ => {
                return Err(TypeCheckError::InvalidIndex {
                    got: self
                        .type_table
                        .get_type(value.ty)
                        .to_string(&self.type_table),
                    src: self.named_source(value.span.file),
                    span: value.span.span,
                });
            }
        };

        Ok(tir::Expr {
            span,
            ty,
            kind: tir::ExprKind::Index {
                value: Box::new(value),
                index: Box::new(index),
            },
        })
    }

    fn infer_call_expr(
        &mut self,
        span: Span,
        value: Box<hir::Expr>,
        args: ThinVec<hir::Expr>,
    ) -> TypeCheckResult<tir::Expr> {
        let value = self.infer_expr(*value, None)?;
        let (params, result) = match self.type_table.get_type(value.ty) {
            Type::Proc { params, result } => (params.clone(), *result),
            _ => {
                return Err(TypeCheckError::InvalidCall {
                    got: self
                        .type_table
                        .get_type(value.ty)
                        .to_string(&self.type_table),
                    src: self.named_source(value.span.file),
                    span: value.span.span,
                });
            }
        };

        if params.len() != args.len() {
            return Err(self.arity_missmatch(params.len(), args.len(), span));
        }

        let args = params
            .iter()
            .zip(args)
            .map(|(p, a)| {
                let expr = self.infer_expr(a, Some(Expectation { span: None, ty: *p }))?;

                let ty = self.type_table.get_type(expr.ty);
                if ty.is_comptime() {
                    return Err(TypeCheckError::ComptimeOnly {
                        ty: ty.to_string(&self.type_table),
                        src: self.named_source(expr.span.file),
                        span: expr.span.span,
                    });
                }

                Ok(expr)
            })
            .collect::<Result<ThinVec<_>, TypeCheckError>>()?;

        Ok(tir::Expr {
            span,
            ty: result,
            kind: tir::ExprKind::Call {
                value: Box::new(value),
                args,
            },
        })
    }

    fn infer_sizeof_expr(
        &mut self,
        span: Span,
        ty: hir::TypeHint,
    ) -> Result<tir::Expr, TypeCheckError> {
        let ty = self.infer_type_hint(&ty)?;

        if let Type::Void | Type::Never | Type::INVALID = self.type_table.get_type(ty) {
            return Err(TypeCheckError::NoSizeForType {
                ty: self.type_table.get_type(ty).to_string(&self.type_table),
                src: self.named_source(span.file),
                span: span.span,
            });
        }

        Ok(tir::Expr {
            span,
            ty: self.type_table.u64(),
            kind: tir::ExprKind::SizeOf(ty),
        })
    }

    fn infer_proc_expr(
        &mut self,
        span: Span,
        params: Vec<hir::ProcParam>,
        result: Option<hir::TypeHint>,
        block: hir::Block,
    ) -> TypeCheckResult<tir::Expr> {
        let params = params
            .into_iter()
            .map(|p| {
                Ok(tir::ProcParam {
                    span,
                    name: p.name,
                    sym: p.sym,
                    ty: self.infer_type_hint(&p.hint)?,
                })
            })
            .collect::<TypeCheckResult<Vec<_>>>()?;
        let result = match result {
            Some(ty) => self.infer_type_hint(&ty)?,
            None => self.type_table.void(),
        };

        let mut param_tys = vec![];
        for param in &params {
            self.symbol_types.insert(param.sym, param.ty);
            param_tys.push(param.ty);
        }

        self.push_function_ctxt(span, result);
        let block = self.check_block(block)?;
        self.pop_function_ctxt();

        Ok(tir::Expr {
            span,
            kind: tir::ExprKind::Proc {
                params,
                result,
                block,
            },
            ty: self.type_table.proc(param_tys, result),
        })
    }

    fn infer_expr_inner(
        &mut self,
        expr: hir::Expr,
        expectation: Option<Expectation>,
    ) -> TypeCheckResult<tir::Expr> {
        match expr.kind {
            hir::ExprKind::Lit(lit) => self.infer_lit_expr(expr.span, lit, expectation),
            hir::ExprKind::Tuple(vec) => self.infer_tuple_expr(expr.span, vec, expectation),
            hir::ExprKind::Array(vec) => self.infer_array_expr(expr.span, vec, expectation),
            hir::ExprKind::Constructor { ty, fields } => {
                self.infer_constructor_expr(expr.span, ty, fields)
            }
            hir::ExprKind::Bin { lhs, rhs, op } => {
                self.infer_bin_expr(expr.span, lhs, rhs, op, expectation)
            }
            hir::ExprKind::Un { value, op } => {
                self.infer_un_expr(expr.span, value, op, expectation)
            }
            hir::ExprKind::Cast { value, ty } => self.infer_cast_expr(expr.span, value, ty),
            hir::ExprKind::Id(sym) => self.infer_id_expr(expr.span, sym),
            hir::ExprKind::Field { value, kind } => self.infer_field_expr(expr.span, value, kind),
            hir::ExprKind::Index { value, index } => self.infer_index_expr(expr.span, value, index),
            hir::ExprKind::Call { value, args } => self.infer_call_expr(expr.span, value, args),
            hir::ExprKind::SizeOf(ty) => self.infer_sizeof_expr(expr.span, ty),
            hir::ExprKind::Proc {
                params,
                result,
                block,
            } => self.infer_proc_expr(expr.span, params, result, block),
        }
    }

    fn infer_expr(
        &mut self,
        expr: hir::Expr,
        expectation: Option<Expectation>,
    ) -> TypeCheckResult<tir::Expr> {
        let expr = self.infer_expr_inner(expr, expectation)?;

        match expectation {
            Some(expectation) => {
                self.types_equal(expectation.ty, expr.ty, expectation.span, Some(expr.span))?;
                Ok(expr)
            }
            None => Ok(expr),
        }
    }

    // Note: that function doesn't handle cast safety,
    // it will be handled during MIR generation
    fn check_assign_stmt(
        &mut self,
        span: Span,
        target: hir::Expr,
        op: AssignOp,
        value: hir::Expr,
    ) -> TypeCheckResult<tir::StmtKind> {
        let target = self.infer_expr(target, None)?;
        let value = self.infer_expr(
            value,
            Some(Expectation {
                span: Some(target.span),
                ty: target.ty,
            }),
        )?;

        let ty = self.type_table.get_type(value.ty);
        let valid = match op {
            AssignOp::Default => true,
            AssignOp::Add | AssignOp::Sub | AssignOp::Mul | AssignOp::Div | AssignOp::Rem => {
                ty.is_num()
            }
            AssignOp::Band | AssignOp::Bor | AssignOp::Xor => ty.is_int(),
        };

        if !valid {
            return Err(TypeCheckError::InvalidAssignOp {
                ty: ty.to_string(&self.type_table),
                src: self.named_source(span.file),
                first: target.span.span,
                second: value.span.span,
            });
        }

        Ok(tir::StmtKind::Assign { target, op, value })
    }

    fn check_if_stmt(
        &mut self,
        condition: hir::Expr,
        then: hir::Block,
        else_: Option<Box<hir::Stmt>>,
    ) -> TypeCheckResult<tir::StmtKind> {
        let condition = self.infer_expr(condition, None)?;

        let bool = self.type_table.bool();
        self.types_equal(bool, condition.ty, None, Some(condition.span))?;

        let then = self.check_block(then)?;
        let else_ = match else_ {
            Some(stmt) => Some(Box::new(self.check_stmt(*stmt)?)),
            None => None,
        };

        Ok(tir::StmtKind::If {
            condition,
            then,
            else_,
        })
    }

    fn check_case_stmt(
        &mut self,
        span: Span,
        value: hir::Expr,
        arms: Vec<hir::CaseArm>,
        else_: Option<hir::Block>,
    ) -> TypeCheckResult<tir::StmtKind> {
        let value = self.infer_expr(value, None)?;
        let value_ty = self.type_table.get_type(value.ty);

        if !value_ty.is_num() && !value_ty.is_enum() {
            return Err(TypeCheckError::InvalidCase {
                ty: value_ty.to_string(&self.type_table),
                src: self.named_source(span.file),
                span: span.span,
            });
        }

        let arms = arms
            .into_iter()
            .map(|arm| {
                let value = self.infer_expr(
                    arm.value,
                    Some(Expectation {
                        span: Some(value.span),
                        ty: value.ty,
                    }),
                )?;
                let then = self.check_block(arm.then)?;

                Ok(tir::CaseArm { value, then })
            })
            .collect::<TypeCheckResult<_>>()?;

        let else_ = match else_ {
            Some(block) => Some(self.check_block(block)?),
            None => None,
        };

        Ok(tir::StmtKind::Case { value, arms, else_ })
    }

    fn check_while_stmt(
        &mut self,
        condition: hir::Expr,
        block: hir::Block,
    ) -> TypeCheckResult<tir::StmtKind> {
        let condition = self.infer_expr(condition, None)?;

        let bool = self.type_table.bool();
        self.types_equal(bool, condition.ty, None, Some(condition.span))?;

        let block = self.check_block(block)?;

        Ok(tir::StmtKind::While { condition, block })
    }

    fn check_for_stmt(
        &mut self,
        init: Box<hir::Stmt>,
        condition: hir::Expr,
        step: Box<hir::Stmt>,
        block: hir::Block,
    ) -> TypeCheckResult<tir::StmtKind> {
        let init = Box::new(self.check_stmt(*init)?);

        let condition = self.infer_expr(condition, None)?;
        let bool = self.type_table.bool();
        self.types_equal(bool, condition.ty, None, Some(condition.span))?;

        let step = Box::new(self.check_stmt(*step)?);
        let block = self.check_block(block)?;

        Ok(tir::StmtKind::For {
            init,
            condition,
            step,
            block,
        })
    }

    fn check_return_stmt(
        &mut self,
        span: Span,
        value: Option<hir::Expr>,
    ) -> TypeCheckResult<tir::StmtKind> {
        match value {
            Some(value) => {
                let fn_ctxt = self
                    .function_ctxt()
                    .expect("bug: return outside function context");

                let expected = fn_ctxt.return_type;
                let expected_span = fn_ctxt.span;

                let value = self.infer_expr(
                    value,
                    Some(Expectation {
                        span: Some(expected_span),
                        ty: expected,
                    }),
                )?;

                Ok(tir::StmtKind::Return(Some(value)))
            }
            None => {
                let fn_ctxt = self
                    .function_ctxt()
                    .expect("bug: return outside function context");

                let void = self.type_table.void();
                self.types_equal(fn_ctxt.return_type, void, Some(fn_ctxt.span), Some(span))?;

                Ok(tir::StmtKind::Return(None))
            }
        }
    }

    fn check_defer_stmt(&mut self, kind: hir::DeferKind) -> TypeCheckResult<tir::StmtKind> {
        Ok(tir::StmtKind::Defer(match kind {
            hir::DeferKind::Single(stmt) => {
                tir::DeferKind::Single(Box::new(self.check_stmt(*stmt)?))
            }
            hir::DeferKind::Block(block) => tir::DeferKind::Block(self.check_block(block)?),
        }))
    }

    fn check_stmt(&mut self, stmt: hir::Stmt) -> TypeCheckResult<tir::Stmt> {
        Ok(tir::Stmt {
            span: stmt.span,
            kind: match stmt.kind {
                hir::StmtKind::Decl(decl) => tir::StmtKind::Decl(self.check_decl(decl)?),
                hir::StmtKind::Assign { target, op, value } => {
                    self.check_assign_stmt(stmt.span, target, op, value)?
                }
                hir::StmtKind::If {
                    condition,
                    then,
                    else_,
                } => self.check_if_stmt(condition, then, else_)?,
                hir::StmtKind::Case { value, arms, else_ } => {
                    self.check_case_stmt(stmt.span, value, arms, else_)?
                }
                hir::StmtKind::While { condition, block } => {
                    self.check_while_stmt(condition, block)?
                }
                hir::StmtKind::For {
                    init,
                    condition,
                    step,
                    block,
                } => self.check_for_stmt(init, condition, step, block)?,
                hir::StmtKind::Block(block) => tir::StmtKind::Block(self.check_block(block)?),
                hir::StmtKind::Return(expr) => self.check_return_stmt(stmt.span, expr)?,
                hir::StmtKind::Defer(kind) => self.check_defer_stmt(kind)?,
                hir::StmtKind::Break => tir::StmtKind::Break,
                hir::StmtKind::Continue => tir::StmtKind::Continue,
                hir::StmtKind::Expr(expr) => tir::StmtKind::Expr(self.infer_expr(expr, None)?),
            },
        })
    }

    fn check_block(&mut self, block: hir::Block) -> TypeCheckResult<tir::Block> {
        // 1) Register all constants
        for stmt in &block.stmts {
            if let hir::StmtKind::Decl(decl) = &stmt.kind
                && let hir::DeclKind::Const(constant) = &decl.kind
            {
                self.register_const_decl(decl.span, constant)?;
            }
        }

        // 2) Infer all constant inner types
        for stmt in &block.stmts {
            if let hir::StmtKind::Decl(decl) = &stmt.kind
                && let hir::DeclKind::Const(constant) = &decl.kind
            {
                self.infer_const_decl(constant)?;
            }
        }

        // 3) Typecheck bodies and other statements
        let mut stmts = vec![];
        for stmt in block.stmts {
            stmts.push(self.check_stmt(stmt)?);
        }

        Ok(tir::Block {
            span: block.span,
            stmts,
        })
    }

    fn register_struct_const_decl(
        &mut self,
        name: &str,
        span: Span,
        sym: SymbolId,
    ) -> TypeCheckResult<()> {
        let struct_ = Struct {
            name: name.to_owned(),
            span,
            fields: vec![],
        };

        let struct_id = self.type_table.intern_struct(struct_);
        let type_id = self
            .type_table
            .intern_type(Type::Comptime(Comptime::Struct(struct_id)));

        self.symbol_types.insert(sym, type_id);

        Ok(())
    }

    fn choose_enum_type(&mut self, members_amount: usize) -> TypeCheckResult<TypeId> {
        if members_amount <= u8::MAX as usize {
            Ok(self.type_table.u8())
        } else if members_amount <= u16::MAX as usize {
            Ok(self.type_table.u16())
        }
        // Todo: we need to return an error if members amount > `u32::MAX`
        else {
            Ok(self.type_table.u32())
        }
    }

    fn register_enum_const_decl(
        &mut self,
        name: &str,
        span: Span,
        sym: SymbolId,
        members: &[hir::EnumMember],
    ) -> TypeCheckResult<()> {
        let enum_ = Enum {
            name: name.to_owned(),
            span,
            repr: self.choose_enum_type(members.len())?,
            members: members.iter().map(|m| m.sym).collect(),
        };

        let enum_id = self.type_table.intern_enum(enum_);
        let type_id = self
            .type_table
            .intern_type(Type::Comptime(Comptime::Enum(enum_id)));

        for member in members {
            self.symbol_types
                .insert(member.sym, self.type_table.intern_type(Type::Enum(enum_id)));
        }

        self.symbol_types.insert(sym, type_id);

        Ok(())
    }

    fn register_union_const_decl(
        &mut self,
        name: &str,
        span: Span,
        sym: SymbolId,
    ) -> TypeCheckResult<()> {
        let union_ = Union {
            name: name.to_owned(),
            span,
            members: vec![],
        };

        let union_id = self.type_table.intern_union(union_);
        let type_id = self
            .type_table
            .intern_type(Type::Comptime(Comptime::Union(union_id)));

        self.symbol_types.insert(sym, type_id);

        Ok(())
    }

    fn register_const_decl(
        &mut self,
        span: Span,
        constant: &hir::ConstDecl,
    ) -> TypeCheckResult<()> {
        match &constant.value {
            hir::ConstValue::Struct { .. } => {
                self.register_struct_const_decl(&constant.name, span, constant.sym)
            }
            hir::ConstValue::Enum { members, .. } => {
                self.register_enum_const_decl(&constant.name, span, constant.sym, members)
            }
            hir::ConstValue::Union { .. } => {
                self.register_union_const_decl(&constant.name, span, constant.sym)
            }

            // Note: we're skipping procedures, types and values because
            // we need to register types before
            hir::ConstValue::Proc { .. }
            | hir::ConstValue::ExternalProc { .. }
            | hir::ConstValue::Value(_) => Ok(()),
        }
    }

    fn infer_struct_const_decl(
        &mut self,
        sym: SymbolId,
        fields: &[hir::StructField],
    ) -> TypeCheckResult<()> {
        let type_id = self
            .symbol_types
            .get(&sym)
            .expect("bug: no type found for registered struct constant");
        let struct_id = match self.type_table.get_type(*type_id) {
            Type::Comptime(Comptime::Struct(id)) => *id,
            _ => panic!("bug: invalid comptime type for registered struct constant"),
        };

        let fields = fields
            .iter()
            .map(|f| {
                Ok(StructField {
                    name: f.name.to_owned(),
                    span: f.span,
                    ty: self.infer_type_hint(&f.hint)?,
                })
            })
            .collect::<TypeCheckResult<Vec<_>>>()?;

        let struct_ = self.type_table.get_struct_mut(struct_id);
        struct_.fields = fields;

        Ok(())
    }

    fn infer_enum_const_decl(
        &mut self,
        sym: SymbolId,
        repr: &Option<hir::TypeHint>,
    ) -> TypeCheckResult<()> {
        if let Some(repr) = repr {
            let type_id = self
                .symbol_types
                .get(&sym)
                .expect("bug: no type found for registered enum constant");
            let enum_id = match self.type_table.get_type(*type_id) {
                Type::Comptime(Comptime::Enum(id)) => *id,
                _ => panic!("bug: invalid comptime type for registered enum constant"),
            };

            let repr_ty_id = self.infer_type_hint(repr)?;
            let repr_ty = self.type_table.get_type(repr_ty_id);
            if !repr_ty.is_int() {
                return Err(TypeCheckError::InvalidEnumRepr {
                    ty: repr_ty.to_string(&self.type_table),
                    src: self.named_source(repr.span.file),
                    span: repr.span.span,
                });
            }

            let enum_ = self.type_table.get_enum_mut(enum_id);
            enum_.repr = repr_ty_id;
        }

        Ok(())
    }

    fn infer_union_const_decl(
        &mut self,
        sym: SymbolId,
        members: &[hir::UnionMember],
    ) -> TypeCheckResult<()> {
        let type_id = self
            .symbol_types
            .get(&sym)
            .expect("bug: no type found for registered union constant");
        let union_id = match self.type_table.get_type(*type_id) {
            Type::Comptime(Comptime::Union(id)) => *id,
            _ => panic!("bug: invalid comptime type for registered union constant"),
        };

        let members = members
            .iter()
            .map(|f| {
                Ok(UnionMember {
                    name: f.name.to_owned(),
                    span: f.span,
                    ty: self.infer_type_hint(&f.hint)?,
                })
            })
            .collect::<TypeCheckResult<Vec<_>>>()?;

        let union_ = self.type_table.get_union_mut(union_id);
        union_.members = members;

        Ok(())
    }

    fn infer_proc_const_decl(
        &mut self,
        sym: SymbolId,
        params: &[hir::ProcParam],
        result: &Option<hir::TypeHint>,
    ) -> TypeCheckResult<()> {
        let params = params
            .iter()
            .map(|p| self.infer_type_hint(&p.hint))
            .collect::<TypeCheckResult<Vec<_>>>()?;
        let result = match result {
            Some(result) => self.infer_type_hint(result)?,
            None => self.type_table.void(),
        };

        self.symbol_types
            .insert(sym, self.type_table.proc(params, result));
        Ok(())
    }

    fn infer_extern_proc_const_decl(
        &mut self,
        sym: SymbolId,
        params: &[hir::ProcParam],
        result: &Option<hir::TypeHint>,
    ) -> TypeCheckResult<()> {
        let params = params
            .iter()
            .map(|p| self.infer_type_hint(&p.hint))
            .collect::<TypeCheckResult<Vec<_>>>()?;
        let result = match result {
            Some(result) => self.infer_type_hint(result)?,
            None => self.type_table.void(),
        };

        self.symbol_types
            .insert(sym, self.type_table.proc(params, result));
        Ok(())
    }

    fn infer_const_decl(&mut self, constant: &hir::ConstDecl) -> TypeCheckResult<()> {
        match &constant.value {
            hir::ConstValue::Struct { fields } => {
                self.infer_struct_const_decl(constant.sym, fields)
            }
            hir::ConstValue::Enum { repr: ty, .. } => self.infer_enum_const_decl(constant.sym, ty),
            hir::ConstValue::Union { members } => {
                self.infer_union_const_decl(constant.sym, members)
            }
            hir::ConstValue::Proc { params, result, .. } => {
                self.infer_proc_const_decl(constant.sym, params, result)
            }
            hir::ConstValue::ExternalProc { params, result, .. } => {
                self.infer_extern_proc_const_decl(constant.sym, params, result)
            }

            // Note: we're skipping values because we need an information
            // about procedure signatures and struct field types before
            // typechecking value's body
            hir::ConstValue::Value(_) => Ok(()),
        }
    }

    fn check_struct_const_decl(
        &mut self,
        name: String,
        sym: SymbolId,
        fields: Vec<hir::StructField>,
    ) -> TypeCheckResult<tir::ConstDecl> {
        let type_id = self
            .symbol_types
            .get(&sym)
            .expect("bug: no type found for registered struct constant");
        let struct_id = match self.type_table.get_type(*type_id) {
            Type::Comptime(Comptime::Struct(id)) => *id,
            _ => panic!("bug: invalid comptime type for registered struct constant"),
        };

        let struct_ = self.type_table.get_struct(struct_id);

        Ok(tir::ConstDecl {
            name,
            sym,
            ty: *type_id,
            value: tir::ConstValue::Struct {
                fields: fields
                    .into_iter()
                    .zip(&struct_.fields)
                    .map(|(field, sema_field)| tir::StructField {
                        span: field.span,
                        name: field.name,
                        ty: sema_field.ty,
                    })
                    .collect(),
            },
        })
    }

    fn check_enum_const_decl(
        &mut self,
        name: String,
        sym: SymbolId,
        members: Vec<hir::EnumMember>,
    ) -> TypeCheckResult<tir::ConstDecl> {
        let type_id = *self
            .symbol_types
            .get(&sym)
            .expect("bug: no type found for registered enum constant");
        let enum_id = match self.type_table.get_type(type_id) {
            Type::Comptime(Comptime::Enum(id)) => *id,
            _ => panic!("bug: invalid comptime type for registered enum constant"),
        };

        let enum_ = self.type_table.get_enum(enum_id);
        let repr = enum_.repr;

        let members = members
            .into_iter()
            .map(|member| {
                Ok(tir::EnumMember {
                    span: member.span,
                    sym: member.sym,
                    value: match member.value {
                        Some(expr) => {
                            self.ensure_value_is_const(&expr)?;
                            Some(self.infer_expr(
                                expr,
                                Some(Expectation {
                                    span: Some(member.span),
                                    ty: repr,
                                }),
                            )?)
                        }
                        None => None,
                    },
                })
            })
            .collect::<TypeCheckResult<_>>()?;

        Ok(tir::ConstDecl {
            name,
            sym,
            ty: type_id,
            value: tir::ConstValue::Enum { repr, members },
        })
    }

    fn check_union_const_decl(
        &mut self,
        name: String,
        sym: SymbolId,
        members: Vec<hir::UnionMember>,
    ) -> TypeCheckResult<tir::ConstDecl> {
        let type_id = self
            .symbol_types
            .get(&sym)
            .expect("bug: no type found for registered union constant");
        let union_id = match self.type_table.get_type(*type_id) {
            Type::Comptime(Comptime::Union(id)) => *id,
            _ => panic!("bug: invalid comptime type for registered union constant"),
        };

        let union_ = self.type_table.get_union(union_id);

        Ok(tir::ConstDecl {
            name,
            sym,
            ty: *type_id,
            value: tir::ConstValue::Union {
                members: members
                    .into_iter()
                    .zip(&union_.members)
                    .map(|(field, sema_field)| tir::UnionMember {
                        span: field.span,
                        name: field.name,
                        ty: sema_field.ty,
                    })
                    .collect(),
            },
        })
    }

    fn check_proc_const_decl(
        &mut self,
        span: Span,
        name: String,
        sym: SymbolId,
        params: Vec<hir::ProcParam>,
        block: hir::Block,
    ) -> TypeCheckResult<tir::ConstDecl> {
        let type_id = *self
            .symbol_types
            .get(&sym)
            .expect("bug: no type found for registered procedure");
        let (param_tys, result_ty) = match self.type_table.get_type(type_id) {
            Type::Proc { params, result } => (params.clone(), *result),
            _ => panic!("bug: invalid type for registered procedure"),
        };

        for (param, param_ty) in params.iter().zip(&param_tys) {
            self.symbol_types.insert(param.sym, *param_ty);
        }

        self.push_function_ctxt(span, result_ty);
        let decl = tir::ConstDecl {
            name,
            sym,
            ty: type_id,
            value: tir::ConstValue::Proc {
                params: params
                    .into_iter()
                    .zip(param_tys)
                    .map(|(p, ty)| tir::ProcParam {
                        span: p.span,
                        name: p.name,
                        sym: p.sym,
                        ty,
                    })
                    .collect(),
                result: result_ty,
                block: self.check_block(block)?,
            },
        };
        self.pop_function_ctxt();

        Ok(decl)
    }

    fn check_extern_proc_const_decl(
        &mut self,
        name: String,
        sym: SymbolId,
        extern_name: String,
        params: Vec<hir::ProcParam>,
    ) -> TypeCheckResult<tir::ConstDecl> {
        let type_id = *self
            .symbol_types
            .get(&sym)
            .expect("bug: no type found for registered external procedure");
        let (param_tys, result_ty) = match self.type_table.get_type(type_id) {
            Type::Proc { params, result } => (params.clone(), *result),
            _ => panic!("bug: invalid type for registered external procedure"),
        };

        for (param, param_ty) in params.iter().zip(&param_tys) {
            self.symbol_types.insert(param.sym, *param_ty);
        }

        Ok(tir::ConstDecl {
            name,
            sym,
            ty: type_id,
            value: tir::ConstValue::ExternalProc {
                name: extern_name,
                params: params
                    .into_iter()
                    .zip(param_tys)
                    .map(|(p, ty)| tir::ProcParam {
                        span: p.span,
                        name: p.name,
                        sym: p.sym,
                        ty,
                    })
                    .collect(),
                result: result_ty,
            },
        })
    }

    fn ensure_value_is_const(&mut self, expr: &hir::Expr) -> TypeCheckResult<()> {
        match &expr.kind {
            hir::ExprKind::Lit(_) => Ok(()),
            hir::ExprKind::Array(elements) => {
                for element in elements {
                    self.ensure_value_is_const(&element)?;
                }

                Ok(())
            }
            hir::ExprKind::Constructor { fields, .. } => match fields {
                hir::ConstructorFields::Named(fields) => {
                    for field in fields {
                        self.ensure_value_is_const(&field.value)?;
                    }

                    Ok(())
                }
                hir::ConstructorFields::Ordered(fields) => {
                    for field in fields {
                        self.ensure_value_is_const(&field)?;
                    }

                    Ok(())
                }
            },
            _ => Err(TypeCheckError::NonConst {
                src: self.named_source(expr.span.file),
                span: expr.span.span,
            }),
        }
    }

    fn check_value_const_decl(
        &mut self,
        name: String,
        sym: SymbolId,
        hint: Option<hir::TypeHint>,
        expr: hir::Expr,
    ) -> TypeCheckResult<tir::ConstDecl> {
        self.ensure_value_is_const(&expr)?;

        let expr = {
            match hint {
                Some(hint) => {
                    let ty = self.infer_type_hint(&hint)?;
                    let expr = self.infer_expr(
                        expr,
                        Some(Expectation {
                            span: Some(hint.span),
                            ty,
                        }),
                    )?;

                    self.symbol_types.insert(sym, expr.ty);

                    expr
                }
                None => {
                    let expr = self.infer_expr(expr, None)?;
                    self.symbol_types.insert(sym, expr.ty);

                    expr
                }
            }
        };

        Ok(tir::ConstDecl {
            name,
            sym,
            ty: expr.ty,
            value: tir::ConstValue::Value(expr),
        })
    }

    fn check_const_decl(
        &mut self,
        span: Span,
        constant: hir::ConstDecl,
    ) -> TypeCheckResult<tir::ConstDecl> {
        match constant.value {
            hir::ConstValue::Struct { fields } => {
                self.check_struct_const_decl(constant.name, constant.sym, fields)
            }
            hir::ConstValue::Enum { members, .. } => {
                self.check_enum_const_decl(constant.name, constant.sym, members)
            }
            hir::ConstValue::Union { members } => {
                self.check_union_const_decl(constant.name, constant.sym, members)
            }
            hir::ConstValue::Proc { params, block, .. } => {
                self.check_proc_const_decl(span, constant.name, constant.sym, params, block)
            }
            hir::ConstValue::ExternalProc { name, params, .. } => {
                self.check_extern_proc_const_decl(constant.name, constant.sym, name, params)
            }
            hir::ConstValue::Value(expr) => {
                self.check_value_const_decl(constant.name, constant.sym, constant.hint, expr)
            }
        }
    }

    fn check_var_decl(&mut self, span: Span, var: hir::VarDecl) -> TypeCheckResult<tir::VarDecl> {
        match var.value {
            Some(value) => {
                let expectation = match var.hint {
                    Some(hint) => Some(Expectation {
                        span: Some(hint.span),
                        ty: self.infer_type_hint(&hint)?,
                    }),
                    None => None,
                };

                let value = self.infer_expr(value, expectation)?;

                let value_ty = self.type_table.get_type(value.ty);
                if value_ty.is_comptime() {
                    return Err(TypeCheckError::ComptimeOnly {
                        ty: value_ty.to_string(&self.type_table),
                        src: self.named_source(value.span.file),
                        span: value.span.span,
                    });
                }

                self.symbol_types.insert(var.sym, value.ty);

                Ok(tir::VarDecl {
                    name: var.name,
                    sym: var.sym,
                    ty: value.ty,
                    value: Some(value),
                })
            }
            None => {
                let ty = match var.hint {
                    Some(hint) => self.infer_type_hint(&hint)?,
                    None => {
                        return Err(TypeCheckError::TypeHintNeeded {
                            src: self.named_source(span.file),
                            span: span.span,
                        });
                    }
                };

                self.symbol_types.insert(var.sym, ty);

                Ok(tir::VarDecl {
                    name: var.name,
                    sym: var.sym,
                    ty,
                    value: None,
                })
            }
        }
    }

    fn check_decl(&mut self, decl: hir::Decl) -> TypeCheckResult<tir::Decl> {
        match decl.kind {
            hir::DeclKind::Const(constant) => Ok(tir::Decl {
                span: decl.span,
                kind: tir::DeclKind::Const(self.check_const_decl(decl.span, constant)?),
                init: decl.init,
            }),
            hir::DeclKind::Var(var) => Ok(tir::Decl {
                span: decl.span,
                kind: tir::DeclKind::Var(self.check_var_decl(decl.span, var)?),
                init: decl.init,
            }),
        }
    }

    fn register_builtins(&mut self, builtins: &ResolvedBuiltins) {
        for (symbol, builtin) in builtins {
            let comptime_primitive = match builtin {
                Builtin::S8 => ComptimePrimitive::S8,
                Builtin::S16 => ComptimePrimitive::S16,
                Builtin::S32 => ComptimePrimitive::S32,
                Builtin::S64 => ComptimePrimitive::S64,
                Builtin::U8 => ComptimePrimitive::U8,
                Builtin::U16 => ComptimePrimitive::U16,
                Builtin::U32 => ComptimePrimitive::U32,
                Builtin::U64 => ComptimePrimitive::U64,
                Builtin::F32 => ComptimePrimitive::F32,
                Builtin::F64 => ComptimePrimitive::F64,
                Builtin::Bool => ComptimePrimitive::Bool,
                Builtin::Void => ComptimePrimitive::Void,
            };

            self.symbol_types.insert(
                *symbol,
                self.type_table
                    .intern_type(Type::Comptime(Comptime::Primitive(comptime_primitive))),
            );
        }
    }

    pub fn check_program(
        mut self,
        program: hir::Program,
    ) -> Result<TypeCheckResults, TypeCheckError> {
        let mut declarations = vec![];
        let directives = vec![];

        // 1) Register all builtins
        self.register_builtins(self.resolved_builtins);

        // 2) Register all constants
        for decl in &program.declarations {
            if let hir::DeclKind::Const(constant) = &decl.kind {
                self.register_const_decl(decl.span, constant)?;
            }
        }

        // 3) Infer all constant inner types
        for decl in &program.declarations {
            if let hir::DeclKind::Const(constant) = &decl.kind {
                self.infer_const_decl(constant)?;
            }
        }

        // 4) Typecheck bodies
        for decl in program.declarations {
            declarations.push(self.check_decl(decl)?);
        }

        Ok(TypeCheckResults {
            types_table: self.type_table,
            tir: tir::Program {
                declarations,
                directives,
            },
        })
    }
}
