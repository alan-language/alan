pub mod abi;
pub mod errors;

use crate::{
    codegen::llvm::errors::CodegenError,
    parse::ast::{AssignOp, BinOp, FieldAccess, Lit, UnOp},
    resolve::symbol::SymbolId,
    tycheck::{
        tir::{
            Block, CaseArm, ConstDecl, ConstValue, Decl, DeclKind, DeferKind, EnumMember, Expr,
            ExprKind, IntrinsicField, ProcParam, Program, Stmt, StmtKind, StructFieldInit, VarDecl,
        },
        ty::{
            StructId,
            Type::{self},
            TypeId, TypeTable,
        },
    },
    util::NoHashMap,
};
use inkwell::{
    AddressSpace,
    basic_block::BasicBlock,
    builder::Builder,
    context::Context,
    module::{Linkage, Module},
    targets::{TargetData, TargetMachine},
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum, FunctionType, StructType},
    values::{BasicMetadataValueEnum, BasicValueEnum, FunctionValue, PointerValue, ValueKind},
};
use nohash_hasher::BuildNoHashHasher;
use thin_vec::ThinVec;

pub type CodegenResult<T> = Result<T, CodegenError>;

pub enum SymbolValue<'llvm> {
    Func(FunctionValue<'llvm>),
    Var(PointerValue<'llvm>),
}

pub struct CodegenResults<'llvm> {
    pub machine: TargetMachine,
    pub module: Module<'llvm>,
}

#[derive(Debug, Clone, Copy)]
pub struct LoopCtxt<'llvm> {
    scope_depth: usize,
    break_block: BasicBlock<'llvm>,
    continue_block: BasicBlock<'llvm>,
}

#[derive(Default, Clone)]
pub struct ScopeCtxt {
    defers: Vec<DeferKind>,
}

pub struct FunctionCtxt<'llvm> {
    scopes: Vec<ScopeCtxt>,
    loops: Vec<LoopCtxt<'llvm>>,
    value: FunctionValue<'llvm>,
}

pub struct CodeGenerator<'llvm, 'a> {
    ctxt: &'llvm Context,
    builder: Builder<'llvm>,
    module: Module<'llvm>,
    target_data: TargetData,

    types: &'a TypeTable,

    ty_to_llvm: NoHashMap<TypeId, BasicTypeEnum<'llvm>>,
    sym_to_llvm: NoHashMap<SymbolId, SymbolValue<'llvm>>,

    functions: Vec<FunctionCtxt<'llvm>>,
}

impl<'llvm, 'a> CodeGenerator<'llvm, 'a> {
    pub fn new(
        ctxt: &'llvm Context,
        module_name: &str,
        types: &'a TypeTable,
        target_data: TargetData,
    ) -> Self {
        let module = ctxt.create_module(module_name);
        let builder = ctxt.create_builder();

        Self {
            ctxt,
            module,
            builder,
            target_data,
            types,
            ty_to_llvm: NoHashMap::with_capacity_and_hasher(
                types.types().len(),
                BuildNoHashHasher::new(),
            ),
            sym_to_llvm: NoHashMap::with_hasher(BuildNoHashHasher::new()),
            functions: Vec::new(),
        }
    }

    fn empty_struct_type(&mut self) -> BasicTypeEnum<'llvm> {
        self.ctxt.struct_type(&[], false).into()
    }

    fn has_current_function(&self) -> bool {
        self.functions.len() > 0
    }

    fn current_function(&self) -> &FunctionCtxt<'llvm> {
        self.functions
            .last()
            .expect("bug: no current function in codegen")
    }

    fn current_function_mut(&mut self) -> &mut FunctionCtxt<'llvm> {
        self.functions
            .last_mut()
            .expect("bug: no current function in codegen")
    }

    fn new_block(&self, name: &str) -> BasicBlock<'llvm> {
        self.ctxt
            .append_basic_block(self.current_function().value, name)
    }

    fn is_terminated(&self) -> bool {
        match self.builder.get_insert_block() {
            Some(block) => match block.get_last_instruction() {
                Some(instruction) => instruction.is_terminator(),
                None => false,
            },
            None => panic!("bug: no block in `is_terminated`"),
        }
    }

    fn push_function(&mut self, function: FunctionValue<'llvm>) {
        self.functions.push(FunctionCtxt {
            scopes: Vec::new(),
            loops: Vec::new(),
            value: function,
        });
    }

    fn pop_function(&mut self) {
        let _ = self.functions.pop();
    }

    #[allow(unused)]
    fn current_scope(&self) -> &ScopeCtxt {
        self.current_function()
            .scopes
            .last()
            .expect("bug: no current scope in codegen")
    }

    fn current_scope_mut(&mut self) -> &mut ScopeCtxt {
        self.current_function_mut()
            .scopes
            .last_mut()
            .expect("bug: no current scope in codegen")
    }

    fn push_scope(&mut self) {
        self.current_function_mut()
            .scopes
            .push(ScopeCtxt::default());
    }

    fn pop_scope(&mut self) {
        let _ = self.current_function_mut().scopes.pop();
    }

    fn current_loop(&self) -> LoopCtxt<'llvm> {
        *self
            .current_function()
            .loops
            .last()
            .expect("bug: no current loop in codegen")
    }

    fn push_loop(
        &mut self,
        scope_depth: usize,
        break_bb: BasicBlock<'llvm>,
        continue_bb: BasicBlock<'llvm>,
    ) {
        self.current_function_mut().loops.push(LoopCtxt {
            scope_depth,
            break_block: break_bb,
            continue_block: continue_bb,
        });
    }

    fn pop_loop(&mut self) {
        let _ = self.current_function_mut().loops.pop();
    }

    fn create_entry_block_alloca(
        &self,
        ty: BasicTypeEnum<'llvm>,
        name: &str,
    ) -> CodegenResult<PointerValue<'llvm>> {
        let builder = self.ctxt.create_builder();
        let entry_block = self
            .current_function()
            .value
            .get_first_basic_block()
            .unwrap();

        match entry_block.get_first_instruction() {
            Some(first_instr) => builder.position_before(&first_instr),
            None => builder.position_at_end(entry_block),
        }

        Ok(builder.build_alloca(ty, name)?)
    }

    fn lower_type(&mut self, id: TypeId) -> BasicTypeEnum<'llvm> {
        if let Some(ty) = self.ty_to_llvm.get(&id) {
            return *ty;
        }

        let llvm_ty: BasicTypeEnum<'llvm> = match self.types.get_type(id) {
            Type::S8 | Type::U8 => self.ctxt.i8_type().into(),
            Type::S16 | Type::U16 => self.ctxt.i16_type().into(),
            Type::S32 | Type::U32 => self.ctxt.i32_type().into(),
            Type::S64 | Type::U64 => self.ctxt.i64_type().into(),
            Type::F32 => self.ctxt.f32_type().into(),
            Type::F64 => self.ctxt.f64_type().into(),
            Type::Bool => self.ctxt.bool_type().into(),
            Type::Void | Type::Never => self.empty_struct_type(),
            Type::Ptr(_) | Type::Proc { .. } => self.ctxt.ptr_type(AddressSpace::default()).into(),
            Type::Tuple(ids) => {
                let tys: Vec<_> = ids.iter().map(|id| self.lower_type(*id)).collect();
                self.ctxt.struct_type(&tys, false).into()
            }
            Type::Slice(_) => self
                .ctxt
                .struct_type(
                    &[
                        self.ctxt.i64_type().into(),
                        self.ctxt.ptr_type(AddressSpace::default()).into(),
                    ],
                    false,
                )
                .into(),
            Type::Array { ty, len } => {
                let elem = self.lower_type(*ty);
                elem.array_type(*len as u32).into()
            }
            Type::Struct(struct_id) => {
                // Note: an opaque first, because struct body can infer itself
                let struct_name = &self.types.get_struct(*struct_id).name;
                let struct_ = self.ctxt.opaque_struct_type(&struct_name);

                let fields = self
                    .types
                    .get_struct(*struct_id)
                    .fields
                    .iter()
                    .map(|f| self.lower_type(f.ty))
                    .collect::<Vec<_>>();

                struct_.set_body(&fields, false);

                struct_.into()
            }
            Type::Enum(enum_id) => {
                let repr = self.types.get_enum(*enum_id).repr;
                self.lower_type(repr)
            }
            Type::Comptime(_) | Type::INVALID => unreachable!(),
        };

        self.ty_to_llvm.insert(id, llvm_ty);

        llvm_ty
    }

    fn lower_lit(&mut self, ty: TypeId, lit: Lit) -> BasicValueEnum<'llvm> {
        match lit {
            Lit::Int(token) => self
                .lower_type(ty)
                .into_int_type()
                .const_int(
                    token
                        .lexeme
                        .parse()
                        .expect("bug: invalid int during codegen"),
                    false,
                )
                .into(),
            Lit::Float(token) => self
                .lower_type(ty)
                .into_float_type()
                .const_float(
                    token
                        .lexeme
                        .parse()
                        .expect("bug: invalid int during codegen"),
                )
                .into(),
            Lit::Bool(token) => self
                .lower_type(ty)
                .into_int_type()
                .const_int(
                    token
                        .lexeme
                        .parse::<bool>()
                        .expect("bug: invalid int during codegen") as u64,
                    false,
                )
                .into(),
            Lit::String(token) => {
                let chars = token.lexeme.as_bytes();
                let str = self.ctxt.const_string(&chars, true);

                let str_global = self.module.add_global(str.get_type(), None, "string");
                str_global.set_initializer(&str);
                str_global.set_constant(true);

                let slice = self.ctxt.const_struct(
                    &[
                        self.ctxt
                            .i64_type()
                            .const_int(chars.len() as u64, false)
                            .into(),
                        str_global.as_pointer_value().into(),
                    ],
                    false,
                );

                slice.into()
            }
            Lit::Char(token) => self
                .lower_type(ty)
                .into_int_type()
                .const_int(
                    token
                        .lexeme
                        .chars()
                        .next()
                        .expect("bug: empty char literal during codegen")
                        as u64,
                    false,
                )
                .into(),
            Lit::Nil => self.lower_type(ty).into_pointer_type().const_null().into(),
        }
    }

    fn lower_tuple_expr(
        &mut self,
        ty: TypeId,
        elements: ThinVec<Expr>,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let struct_ = self.lower_type(ty).into_struct_type();
        let mut value = struct_.get_undef();

        for (i, el) in elements.into_iter().enumerate() {
            let expr = self.lower_expr(el)?.unwrap();
            value = self
                .builder
                .build_insert_value(value, expr, i as u32, "tuple")
                .unwrap()
                .into_struct_value();
        }

        Ok(value.into())
    }

    fn lower_array_expr(
        &mut self,
        ty: TypeId,
        elements: ThinVec<Expr>,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let ty = self.lower_type(ty).into_array_type();
        let mut value = ty.get_undef();

        for (i, el) in elements.into_iter().enumerate() {
            let expr = self.lower_expr(el)?.unwrap();
            value = self
                .builder
                .build_insert_value(value, expr, i as u32, "tuple")
                .unwrap()
                .into_array_value();
        }

        Ok(value.into())
    }

    fn lower_struct_expr(
        &mut self,
        ty: TypeId,
        struct_id: StructId,
        fields: ThinVec<StructFieldInit>,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let ty = self.lower_type(ty).into_struct_type();
        let mut value = ty.get_undef();

        for field in fields.into_iter() {
            let idx = self
                .types
                .get_struct(struct_id)
                .field_idx(&field.name)
                .expect("bug: no field found after type check");
            let expr = self.lower_expr(field.value)?.unwrap();

            value = self
                .builder
                .build_insert_value(value, expr, idx as u32, "tuple")
                .unwrap()
                .into_struct_value();
        }

        Ok(value.into())
    }

    fn lower_int_bin_expr(
        &mut self,
        ty: TypeId,
        lhs: BasicValueEnum<'llvm>,
        rhs: BasicValueEnum<'llvm>,
        op: BinOp,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let lhs = lhs.into_int_value();
        let rhs = rhs.into_int_value();

        Ok(match op {
            BinOp::Add => self.builder.build_int_add(lhs, rhs, "add"),
            BinOp::Sub => self.builder.build_int_sub(lhs, rhs, "sub"),
            BinOp::Mul => self.builder.build_int_mul(lhs, rhs, "mul"),
            BinOp::Div => {
                if self.types.get_type(ty).is_signed() {
                    self.builder.build_int_signed_div(lhs, rhs, "signed_div")
                } else {
                    self.builder
                        .build_int_unsigned_div(lhs, rhs, "unsigned_div")
                }
            }
            BinOp::Rem => {
                if self.types.get_type(ty).is_signed() {
                    self.builder.build_int_signed_rem(lhs, rhs, "signed_div")
                } else {
                    self.builder
                        .build_int_unsigned_rem(lhs, rhs, "unsigned_div")
                }
            }
            BinOp::Band => self.builder.build_and(lhs, rhs, "bitwise and"),
            BinOp::Bor => self.builder.build_or(lhs, rhs, "bitwise or"),
            BinOp::Xor => self.builder.build_xor(lhs, rhs, "bitwise or"),
            BinOp::And => self.builder.build_and(lhs, rhs, "and"),
            BinOp::Or => self.builder.build_or(lhs, rhs, "or"),
            BinOp::Shl => self.builder.build_left_shift(lhs, rhs, "shl"),
            BinOp::Shr => {
                if self.types.get_type(ty).is_signed() {
                    self.builder.build_right_shift(lhs, rhs, true, "shr")
                } else {
                    self.builder.build_right_shift(lhs, rhs, false, "shr")
                }
            }
            BinOp::Eq => self
                .builder
                .build_int_compare(inkwell::IntPredicate::EQ, lhs, rhs, "eq"),
            BinOp::Ne => self
                .builder
                .build_int_compare(inkwell::IntPredicate::NE, lhs, rhs, "eq"),
            BinOp::Lt => {
                if self.types.get_type(ty).is_signed() {
                    self.builder
                        .build_int_compare(inkwell::IntPredicate::SLT, lhs, rhs, "slt")
                } else {
                    self.builder
                        .build_int_compare(inkwell::IntPredicate::ULT, lhs, rhs, "ult")
                }
            }
            BinOp::Le => {
                if self.types.get_type(ty).is_signed() {
                    self.builder
                        .build_int_compare(inkwell::IntPredicate::SLE, lhs, rhs, "sle")
                } else {
                    self.builder
                        .build_int_compare(inkwell::IntPredicate::ULE, lhs, rhs, "ule")
                }
            }
            BinOp::Gt => {
                if self.types.get_type(ty).is_signed() {
                    self.builder
                        .build_int_compare(inkwell::IntPredicate::SGT, lhs, rhs, "sgt")
                } else {
                    self.builder
                        .build_int_compare(inkwell::IntPredicate::UGT, lhs, rhs, "ugt")
                }
            }
            BinOp::Ge => {
                if self.types.get_type(ty).is_signed() {
                    self.builder
                        .build_int_compare(inkwell::IntPredicate::SGE, lhs, rhs, "sge")
                } else {
                    self.builder
                        .build_int_compare(inkwell::IntPredicate::UGE, lhs, rhs, "uge")
                }
            }
        }?
        .into())
    }

    fn lower_float_bin_expr(
        &mut self,
        lhs: BasicValueEnum<'llvm>,
        rhs: BasicValueEnum<'llvm>,
        op: BinOp,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let lhs = lhs.into_float_value();
        let rhs = rhs.into_float_value();

        Ok(match op {
            BinOp::Add => self.builder.build_float_add(lhs, rhs, "fadd")?.into(),
            BinOp::Sub => self.builder.build_float_sub(lhs, rhs, "fsub")?.into(),
            BinOp::Mul => self.builder.build_float_mul(lhs, rhs, "fmul")?.into(),
            BinOp::Div => self.builder.build_float_div(lhs, rhs, "fdiv")?.into(),
            BinOp::Rem => self.builder.build_float_rem(lhs, rhs, "frem")?.into(),
            BinOp::Eq => self
                .builder
                .build_float_compare(inkwell::FloatPredicate::OEQ, lhs, rhs, "feq")?
                .into(),
            BinOp::Ne => self
                .builder
                .build_float_compare(inkwell::FloatPredicate::UNE, lhs, rhs, "fne")?
                .into(),
            BinOp::Lt => self
                .builder
                .build_float_compare(inkwell::FloatPredicate::OLT, lhs, rhs, "flt")?
                .into(),
            BinOp::Le => self
                .builder
                .build_float_compare(inkwell::FloatPredicate::OLE, lhs, rhs, "fle")?
                .into(),
            BinOp::Gt => self
                .builder
                .build_float_compare(inkwell::FloatPredicate::OGT, lhs, rhs, "fgt")?
                .into(),
            BinOp::Ge => self
                .builder
                .build_float_compare(inkwell::FloatPredicate::OGE, lhs, rhs, "fge")?
                .into(),
            _ => unreachable!(),
        })
    }

    fn lower_ptr_bin_expr(
        &mut self,
        lhs: BasicValueEnum<'llvm>,
        rhs: BasicValueEnum<'llvm>,
        op: BinOp,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let lhs = self.builder.build_ptr_to_int(
            lhs.into_pointer_value(),
            self.ctxt.i64_type(),
            "ptr_to_int",
        )?;
        let rhs = self.builder.build_ptr_to_int(
            rhs.into_pointer_value(),
            self.ctxt.i64_type(),
            "ptr_to_int",
        )?;

        Ok(match op {
            BinOp::Eq => self
                .builder
                .build_int_compare(inkwell::IntPredicate::EQ, lhs, rhs, "eq")?
                .into(),
            BinOp::Ne => self
                .builder
                .build_int_compare(inkwell::IntPredicate::NE, lhs, rhs, "ne")?
                .into(),
            _ => unreachable!(),
        })
    }

    fn lower_bin_expr_on_llvm_values(
        &mut self,
        ty: TypeId,
        lhs: BasicValueEnum<'llvm>,
        rhs: BasicValueEnum<'llvm>,
        op: BinOp,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        match self.types.get_type(ty) {
            Type::S8
            | Type::S16
            | Type::S32
            | Type::S64
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Bool
            | Type::Enum(_) => self.lower_int_bin_expr(ty, lhs, rhs, op),
            Type::F32 | Type::F64 => self.lower_float_bin_expr(lhs, rhs, op),
            Type::Ptr(_) | Type::Proc { .. } => self.lower_ptr_bin_expr(lhs, rhs, op),
            Type::Void
            | Type::Never
            | Type::INVALID
            | Type::Tuple(_)
            | Type::Slice(_)
            | Type::Array { .. }
            | Type::Struct(_)
            | Type::Comptime(_) => unreachable!(),
        }
    }

    fn lower_bin_expr(
        &mut self,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        op: BinOp,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let ty = lhs.ty;

        let lhs = self
            .lower_expr(*lhs)?
            .expect("bug: no value for lhs of binary expr");
        let rhs = self
            .lower_expr(*rhs)?
            .expect("bug: no value for rhs of binary expr");

        self.lower_bin_expr_on_llvm_values(ty, lhs, rhs, op)
    }

    fn lower_neg_un_expr(&mut self, value: Box<Expr>) -> CodegenResult<BasicValueEnum<'llvm>> {
        let value = self
            .lower_expr(*value)?
            .expect("bug: no value under unary expr");

        if value.is_int_value() {
            Ok(self
                .builder
                .build_int_neg(value.into_int_value(), "neg")?
                .into())
        } else {
            Ok(self
                .builder
                .build_float_neg(value.into_float_value(), "neg")?
                .into())
        }
    }

    fn lower_not_un_expr(&mut self, value: Box<Expr>) -> CodegenResult<BasicValueEnum<'llvm>> {
        let value = self
            .lower_expr(*value)?
            .expect("bug: no value under unary expr")
            .into_int_value();

        Ok(self.builder.build_not(value, "neg")?.into())
    }

    fn lower_address_of_expr(&mut self, value: Box<Expr>) -> CodegenResult<BasicValueEnum<'llvm>> {
        Ok(self.lower_place(*value)?.into())
    }

    fn lower_un_expr(
        &mut self,
        value: Box<Expr>,
        op: UnOp,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        match op {
            UnOp::Neg => self.lower_neg_un_expr(value),
            UnOp::Not => self.lower_not_un_expr(value),
            UnOp::AddressOf => self.lower_address_of_expr(value),
        }
    }

    fn lower_cast_expr(
        &mut self,
        value: Box<Expr>,
        ty: TypeId,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let from_ty = self.types.get_type(value.ty);

        let is_value_ty_signed = from_ty.is_signed();
        let is_target_ty_signed = self.types.get_type(ty).is_signed();

        let value = self
            .lower_expr(*value)?
            .expect("bug: no value for lhs in cast expr");

        let to_ty = self.types.get_type(ty);
        let to_ty_lowered = self.lower_type(ty);

        Ok(match (value, to_ty_lowered) {
            (BasicValueEnum::IntValue(value), BasicTypeEnum::IntType(to_ty)) => self
                .builder
                .build_int_cast_sign_flag(value, to_ty, is_value_ty_signed, "int_to_int")?
                .into(),
            (BasicValueEnum::IntValue(value), BasicTypeEnum::FloatType(to_ty)) => {
                if is_value_ty_signed {
                    self.builder
                        .build_signed_int_to_float(value, to_ty, "signed_int_to_float")?
                        .into()
                } else {
                    self.builder
                        .build_unsigned_int_to_float(value, to_ty, "unsigned_int_to_float")?
                        .into()
                }
            }
            (BasicValueEnum::FloatValue(value), BasicTypeEnum::FloatType(to_ty)) => self
                .builder
                .build_float_cast(value, to_ty, "float_to_float")?
                .into(),
            (BasicValueEnum::FloatValue(value), BasicTypeEnum::IntType(to_ty)) => {
                if is_target_ty_signed {
                    self.builder
                        .build_float_to_signed_int(value, to_ty, "float_to_signed_int")?
                        .into()
                } else {
                    self.builder
                        .build_float_to_unsigned_int(value, to_ty, "float_to_unsigned_int")?
                        .into()
                }
            }
            (BasicValueEnum::PointerValue(value), BasicTypeEnum::IntType(to_ty)) => self
                .builder
                .build_ptr_to_int(value, to_ty, "ptr_to_int")?
                .into(),
            (BasicValueEnum::PointerValue(value), BasicTypeEnum::PointerType(to_ty)) => self
                .builder
                .build_pointer_cast(value, to_ty, "ptr_to_ptr")?
                .into(),
            (BasicValueEnum::PointerValue(ptr), BasicTypeEnum::StructType(_)) => {
                assert!(matches!(to_ty, Type::Slice(_)));

                let array_len = match self.types.get_type(from_ty.inner_ty()) {
                    Type::Array { len, .. } => len,
                    _ => panic!(
                        "bug: invalid underlying type inside pointer for `ptr` to `slice` cast"
                    ),
                };

                let struct_ty: StructType = self
                    .ctxt
                    .struct_type(
                        &[
                            self.ctxt.i64_type().into(),
                            self.ctxt.ptr_type(AddressSpace::default()).into(),
                        ],
                        false,
                    )
                    .into();

                let value = struct_ty.get_undef();

                let value = self
                    .builder
                    .build_insert_value(
                        value,
                        self.ctxt.i64_type().const_int(*array_len as u64, false),
                        0,
                        "slice.len",
                    )
                    .unwrap();
                let value = self
                    .builder
                    .build_insert_value(value, ptr, 1, "slice.data")
                    .unwrap();

                value.into_struct_value().into()
            }
            _ => unreachable!(),
        })
    }

    fn make_fn_type(&mut self, result: TypeId, params: &[TypeId]) -> FunctionType<'llvm> {
        let params: Vec<BasicMetadataTypeEnum> = params
            .iter()
            .map(|p| self.lower_type(*p).into())
            .collect::<Vec<_>>();

        match self.types.get_type(result) {
            Type::Void | Type::Never => self.ctxt.void_type().fn_type(&params, false),
            _ => self.lower_type(result).fn_type(&params, false),
        }
    }

    fn lower_call(
        &mut self,
        value: Box<Expr>,
        args: ThinVec<Expr>,
    ) -> CodegenResult<Option<BasicValueEnum<'llvm>>> {
        let callee_ty = value.ty;

        let value = self
            .lower_expr(*value)?
            .expect("bug: no value for callee")
            .into_pointer_value();

        let args = args
            .into_iter()
            .map(|a| {
                self.lower_expr(a)
                    .map(|v| v.expect("bug: no value for function argument").into())
            })
            .collect::<CodegenResult<Vec<BasicMetadataValueEnum>>>()?;

        let callee_ty = match self.types.get_type(callee_ty) {
            Type::Proc { params, result } => self.make_fn_type(*result, params),
            _ => unreachable!(),
        };

        match self
            .builder
            .build_indirect_call(callee_ty, value, &args, "indirect_call")?
            .try_as_basic_value()
        {
            ValueKind::Basic(value) => Ok(Some(value)),
            ValueKind::Instruction(_) => Ok(None),
        }
    }

    fn lower_size_of_expr(&mut self, ty: TypeId) -> CodegenResult<BasicValueEnum<'llvm>> {
        let ty = self.lower_type(ty);
        let size = self.target_data.get_abi_size(&ty);

        Ok(self.ctxt.i64_type().const_int(size, false).into())
    }

    fn lower_id_expr(&mut self, ty: TypeId, sym: SymbolId) -> CodegenResult<BasicValueEnum<'llvm>> {
        match *self
            .sym_to_llvm
            .get(&sym)
            .expect(&format!("bug: no llvm type for symbol `{sym}`"))
        {
            SymbolValue::Func(func) => Ok(func.as_global_value().as_pointer_value().into()),
            SymbolValue::Var(ptr) => {
                let ty = self.lower_type(ty);
                Ok(self.builder.build_load(ty, ptr, "load_ptr")?)
            }
        }
    }

    fn lower_place_expr(&mut self, expr: Expr) -> CodegenResult<BasicValueEnum<'llvm>> {
        let ty = self.lower_type(expr.ty);
        let place = self.lower_place(expr)?;

        Ok(self.builder.build_load(ty, place, "load_ptr")?)
    }

    fn lower_proc_expr(
        &mut self,
        params: Vec<ProcParam>,
        result: TypeId,
        block: Block,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let param_tys = params.iter().map(|p| p.ty).collect::<Vec<_>>();
        let fn_type = self.make_fn_type(result, &param_tys);

        let function = self.module.add_function("anonymous", fn_type, None);

        let saved_block = self.builder.get_insert_block();

        let entry = self.ctxt.append_basic_block(function, "entry");
        self.builder.position_at_end(entry);

        self.push_function(function);

        for (i, param) in params.into_iter().enumerate() {
            let ty = self.lower_type(param.ty);

            let ptr = self.create_entry_block_alloca(ty, &format!("param_{:?}", &param.sym))?;
            let value = self
                .current_function()
                .value
                .get_nth_param(i as u32)
                .expect("bug: no value for param given");

            self.builder.build_store(ptr, value)?;
            self.sym_to_llvm.insert(param.sym, SymbolValue::Var(ptr));
        }

        self.lower_block(block)?;
        if !self.is_terminated() {
            if matches!(self.types.get_type(result), Type::Void) {
                self.builder.build_return(None)?;
            } else {
                self.builder.build_unreachable()?;
            }
        }
        self.pop_function();

        if let Some(saved_block) = saved_block {
            self.builder.position_at_end(saved_block);
        }

        Ok(function.as_global_value().as_pointer_value().into())
    }

    fn lower_expr(&mut self, expr: Expr) -> CodegenResult<Option<BasicValueEnum<'llvm>>> {
        match expr.kind {
            ExprKind::Lit(lit) => Ok(Some(self.lower_lit(expr.ty, lit))),
            ExprKind::Tuple(elements) => Ok(Some(self.lower_tuple_expr(expr.ty, elements)?)),
            ExprKind::Array(elements) => Ok(Some(self.lower_array_expr(expr.ty, elements)?)),
            ExprKind::Struct { id, fields } => {
                Ok(Some(self.lower_struct_expr(expr.ty, id, fields)?))
            }
            ExprKind::Bin { lhs, rhs, op } => Ok(Some(self.lower_bin_expr(lhs, rhs, op)?)),
            ExprKind::Un { value, op } => Ok(Some(self.lower_un_expr(value, op)?)),
            ExprKind::Cast { value, ty } => Ok(Some(self.lower_cast_expr(value, ty)?)),
            ExprKind::Id(sym) => Ok(Some(self.lower_id_expr(expr.ty, sym)?)),
            ExprKind::Field { .. } | ExprKind::IntrinsicField { .. } | ExprKind::Index { .. } => {
                Ok(Some(self.lower_place_expr(expr)?))
            }
            ExprKind::Call { value, args } => self.lower_call(value, args),
            ExprKind::SizeOf(ty) => Ok(Some(self.lower_size_of_expr(ty)?)),
            ExprKind::Proc {
                params,
                result,
                block,
            } => Ok(Some(self.lower_proc_expr(params, result, block)?)),
        }
    }

    fn lower_id_place(&mut self, id: SymbolId) -> CodegenResult<PointerValue<'llvm>> {
        match *self
            .sym_to_llvm
            .get(&id)
            .expect(&format!("bug: no llvm type for symbol `{id}`"))
        {
            SymbolValue::Func(_) => unreachable!(),
            SymbolValue::Var(ptr) => Ok(ptr),
        }
    }

    fn lower_field_place(
        &mut self,
        value: Box<Expr>,
        access_kind: FieldAccess,
    ) -> CodegenResult<PointerValue<'llvm>> {
        match access_kind {
            FieldAccess::Name(name) => {
                let field_idx = match self.types.get_type(value.ty) {
                    Type::Struct(struct_id) => self
                        .types
                        .get_struct(*struct_id)
                        .field_idx(&name)
                        .expect("bug: no index for field found"),
                    _ => panic!("bug: non-struct value in field expr"),
                };

                let struct_ty = self.lower_type(value.ty).into_struct_type();
                let struct_value = self.lower_place(*value)?;

                Ok(self.builder.build_struct_gep(
                    struct_ty,
                    struct_value,
                    field_idx as u32,
                    &name,
                )?)
            }
            FieldAccess::Deref => {
                // Note: lower expr does a single load, so everything is pretty OK ^~^
                let value = self
                    .lower_expr(*value)?
                    .expect("bug: no value in deref field expr");
                Ok(value.into_pointer_value())
            }
        }
    }

    fn lower_intrinsic_field_place(
        &mut self,
        value: Box<Expr>,
        field: IntrinsicField,
    ) -> CodegenResult<PointerValue<'llvm>> {
        match field {
            IntrinsicField::Len => match self.types.get_type(value.ty) {
                Type::Array { len, .. } => {
                    let _ = self.lower_place(*value)?;

                    let array_len = self.ctxt.i64_type().const_int(*len as u64, false);
                    let global = self
                        .module
                        .add_global(self.ctxt.i64_type(), None, "array_len");
                    global.set_initializer(&array_len);

                    Ok(global.as_pointer_value())
                }
                Type::Slice(_) => {
                    let slice_ty = self.lower_type(value.ty);
                    let value = self.lower_place(*value)?;

                    Ok(self
                        .builder
                        .build_struct_gep(slice_ty, value, 0, "slice_len")?)
                }
                _ => unreachable!(),
            },
            IntrinsicField::Data => match self.types.get_type(value.ty) {
                Type::Slice(_) => {
                    let slice_ty = self.lower_type(value.ty);
                    let value = self.lower_place(*value)?;

                    Ok(self
                        .builder
                        .build_struct_gep(slice_ty, value, 1, "slice_data")?)
                }
                _ => unreachable!(),
            },
        }
    }

    fn lower_array_index_place(
        &mut self,
        value: Box<Expr>,
        index: Box<Expr>,
        elem_ty: TypeId,
    ) -> CodegenResult<PointerValue<'llvm>> {
        let elem_ty = self.lower_type(elem_ty);
        let array_ptr = self.lower_place(*value)?;

        let index = self
            .lower_expr(*index)?
            .expect("bug: no value for index in index expr")
            .into_int_value();

        unsafe {
            Ok(self
                .builder
                .build_in_bounds_gep(elem_ty, array_ptr, &[index], "index")?)
        }
    }

    fn lower_ptr_index_place(
        &mut self,
        value: Box<Expr>,
        index: Box<Expr>,
        elem_ty: TypeId,
    ) -> CodegenResult<PointerValue<'llvm>> {
        let elem_ty = self.lower_type(elem_ty);
        let ptr_ty = self.lower_type(value.ty);

        let ptr_to_ptr = self.lower_place(*value)?;
        let ptr = self
            .builder
            .build_load(ptr_ty, ptr_to_ptr, "load_ptr_to_ptr")?
            .into_pointer_value();

        let index = self
            .lower_expr(*index)?
            .expect("bug: no value for index in index expr")
            .into_int_value();

        unsafe {
            Ok(self
                .builder
                .build_in_bounds_gep(elem_ty, ptr, &[index], "index")?)
        }
    }

    fn lower_slice_index_place(
        &mut self,
        value: Box<Expr>,
        index: Box<Expr>,
        elem_ty: TypeId,
    ) -> CodegenResult<PointerValue<'llvm>> {
        let slice_ty = self.lower_type(value.ty);
        let elem_ty = self.lower_type(elem_ty);

        let slice_ptr = self.lower_place(*value)?;

        let ptr_to_data_field =
            self.builder
                .build_struct_gep(slice_ty, slice_ptr, 1, "slice.data.ptr")?;
        let ptr_to_data = self
            .builder
            .build_load(
                self.ctxt.ptr_type(AddressSpace::default()),
                ptr_to_data_field,
                "slice.data",
            )?
            .into_pointer_value();

        let index = self
            .lower_expr(*index)?
            .expect("bug: no value for index in index expr")
            .into_int_value();

        unsafe {
            Ok(self
                .builder
                .build_in_bounds_gep(elem_ty, ptr_to_data, &[index], "index")?)
        }
    }

    fn lower_index_place(
        &mut self,
        value: Box<Expr>,
        index: Box<Expr>,
    ) -> CodegenResult<PointerValue<'llvm>> {
        match self.types.get_type(value.ty) {
            Type::Array { ty, .. } => self.lower_array_index_place(value, index, *ty),
            Type::Ptr(ty) => self.lower_ptr_index_place(value, index, *ty),
            Type::Slice(ty) => self.lower_slice_index_place(value, index, *ty),
            _ => unreachable!(),
        }
    }

    fn lower_place(&mut self, expr: Expr) -> CodegenResult<PointerValue<'llvm>> {
        match expr.kind {
            ExprKind::Id(id) => self.lower_id_place(id),
            ExprKind::Field { value, kind } => self.lower_field_place(value, kind),
            ExprKind::IntrinsicField { value, field } => {
                self.lower_intrinsic_field_place(value, field)
            }
            ExprKind::Index { value, index } => self.lower_index_place(value, index),
            _ => {
                let value = self.lower_expr(expr)?.expect("bug: no value for place");
                let tmp = self.create_entry_block_alloca(value.get_type(), "tmp_place_alloca")?;
                self.builder.build_store(tmp, value)?;
                Ok(tmp)
            }
        }
    }

    fn lower_assign_stmt(&mut self, target: Expr, op: AssignOp, value: Expr) -> CodegenResult<()> {
        let target_ty = target.ty;
        let target_ty_lowered = self.lower_type(target_ty);

        let target = self.lower_place(target)?;

        let old_value = self
            .builder
            .build_load(target_ty_lowered, target, "old_value")?;

        let value = self
            .lower_expr(value)?
            .expect("bug: no value in rhs of assign");

        let new_value = match op {
            AssignOp::Default => value,
            AssignOp::Add => {
                self.lower_bin_expr_on_llvm_values(target_ty, old_value, value, BinOp::Add)?
            }
            AssignOp::Sub => {
                self.lower_bin_expr_on_llvm_values(target_ty, old_value, value, BinOp::Sub)?
            }
            AssignOp::Mul => {
                self.lower_bin_expr_on_llvm_values(target_ty, old_value, value, BinOp::Mul)?
            }
            AssignOp::Div => {
                self.lower_bin_expr_on_llvm_values(target_ty, old_value, value, BinOp::Div)?
            }
            AssignOp::Rem => {
                self.lower_bin_expr_on_llvm_values(target_ty, old_value, value, BinOp::Rem)?
            }
            AssignOp::Band => {
                self.lower_bin_expr_on_llvm_values(target_ty, old_value, value, BinOp::Band)?
            }
            AssignOp::Bor => {
                self.lower_bin_expr_on_llvm_values(target_ty, old_value, value, BinOp::Bor)?
            }
            AssignOp::Xor => {
                self.lower_bin_expr_on_llvm_values(target_ty, old_value, value, BinOp::Xor)?
            }
        };

        self.builder.build_store(target, new_value)?;

        Ok(())
    }

    fn lower_if_stmt(
        &mut self,
        condition: Expr,
        then: Block,
        else_: Option<Box<Stmt>>,
    ) -> CodegenResult<()> {
        let then_bb = self.new_block("then_block");
        let else_bb = self.new_block("else_block");
        let continue_bb = self.new_block("continue_block");

        let condition = self
            .lower_expr(condition)?
            .expect("bug: no condition value");

        self.builder
            .build_conditional_branch(condition.into_int_value(), then_bb, else_bb)
            .unwrap();

        self.builder.position_at_end(then_bb);
        self.lower_block(then)?;
        if !self.is_terminated() {
            self.builder.build_unconditional_branch(continue_bb)?;
        }

        match else_ {
            Some(else_) => {
                self.builder.position_at_end(else_bb);
                self.lower_stmt(*else_)?;
                if !self.is_terminated() {
                    self.builder.build_unconditional_branch(continue_bb)?;
                }
            }
            None => {
                self.builder.position_at_end(else_bb);
                self.builder.build_unconditional_branch(continue_bb)?;
            }
        }

        self.builder.position_at_end(continue_bb);
        Ok(())
    }

    fn lower_case_stmt(
        &mut self,
        value: Expr,
        arms: Vec<CaseArm>,
        else_: Option<Block>,
    ) -> CodegenResult<()> {
        let switchable_value = self.lower_expr(value)?.expect("bug: no switchable value");
        let continue_bb = self.new_block("continue_block");

        for arm in arms {
            let arm_value_ty = arm.value.ty;
            let arm_value = self.lower_expr(arm.value)?.expect("bug: no value for case");

            let condition = self
                .lower_bin_expr_on_llvm_values(
                    arm_value_ty,
                    switchable_value,
                    arm_value,
                    BinOp::Eq,
                )?
                .into_int_value();

            let arm_bb = self.new_block("arm_block");
            let next_bb = self.new_block("next_block");

            self.builder
                .build_conditional_branch(condition, arm_bb, next_bb)?;

            self.builder.position_at_end(arm_bb);
            self.lower_block(arm.then)?;
            if !self.is_terminated() {
                self.builder.build_unconditional_branch(continue_bb)?;
            }

            self.builder.position_at_end(next_bb);
        }

        if let Some(else_) = else_ {
            self.lower_block(else_)?;
        }
        if !self.is_terminated() {
            self.builder.build_unconditional_branch(continue_bb)?;
        }

        self.builder.position_at_end(continue_bb);
        Ok(())
    }

    fn lower_while_stmt(&mut self, condition: Expr, block: Block) -> CodegenResult<()> {
        let loop_bb = self.new_block("loop_block");
        let step_bb = self.new_block("step_block");
        let merge_bb = self.new_block("merge_block");

        self.push_loop(self.current_function().scopes.len(), merge_bb, step_bb);

        let condition_value = self
            .lower_expr(condition.clone())?
            .expect("bug: no value for condition")
            .into_int_value();
        if !self.is_terminated() {
            self.builder
                .build_conditional_branch(condition_value, loop_bb, merge_bb)
                .unwrap();
        }

        self.builder.position_at_end(loop_bb);
        self.lower_block(block)?;
        if !self.is_terminated() {
            self.builder.build_unconditional_branch(step_bb)?;
        }

        self.builder.position_at_end(step_bb);
        let condition_value = self
            .lower_expr(condition.clone())?
            .expect("bug: no value for condition")
            .into_int_value();
        self.builder
            .build_conditional_branch(condition_value, loop_bb, merge_bb)
            .unwrap();

        self.pop_loop();

        self.builder.position_at_end(merge_bb);
        Ok(())
    }

    fn lower_for_stmt(
        &mut self,
        init: Stmt,
        condition: Expr,
        step: Stmt,
        block: Block,
    ) -> CodegenResult<()> {
        let loop_bb = self.new_block("loop_block");
        let step_bb = self.new_block("step_block");
        let merge_bb = self.new_block("merge_block");

        self.lower_stmt(init)?;

        self.push_loop(self.current_function().scopes.len(), merge_bb, step_bb);

        let condition_value = self
            .lower_expr(condition.clone())?
            .expect("bug: no value for condition")
            .into_int_value();
        if !self.is_terminated() {
            self.builder
                .build_conditional_branch(condition_value, loop_bb, merge_bb)
                .unwrap();
        }

        self.builder.position_at_end(loop_bb);
        self.lower_block(block)?;
        if !self.is_terminated() {
            self.builder.build_unconditional_branch(step_bb)?;
        }

        self.builder.position_at_end(step_bb);
        self.lower_stmt(step)?;
        let condition_value = self
            .lower_expr(condition.clone())?
            .expect("bug: no value for condition")
            .into_int_value();
        if !self.is_terminated() {
            self.builder
                .build_conditional_branch(condition_value, loop_bb, merge_bb)
                .unwrap();
        }

        self.pop_loop();

        self.builder.position_at_end(merge_bb);
        Ok(())
    }

    fn lower_return_stmt(&mut self, value: Option<Expr>) -> CodegenResult<()> {
        match value {
            Some(value) => {
                let value = self
                    .lower_expr(value)?
                    .expect("bug: no value for return expr");

                self.insert_defers_execution_shim(0)?;
                self.builder.build_return(Some(&value))?;

                Ok(())
            }
            None => {
                self.insert_defers_execution_shim(0)?;
                self.builder.build_return(None)?;

                Ok(())
            }
        }
    }

    fn lower_continue_stmt(&mut self) -> CodegenResult<()> {
        let current_loop = self.current_loop();

        self.insert_defers_execution_shim(current_loop.scope_depth)?;
        self.builder
            .build_unconditional_branch(self.current_loop().continue_block)?;

        Ok(())
    }

    fn lower_break_stmt(&mut self) -> CodegenResult<()> {
        let current_loop = self.current_loop();

        self.insert_defers_execution_shim(current_loop.scope_depth)?;
        self.builder
            .build_unconditional_branch(current_loop.break_block)?;

        Ok(())
    }

    fn lower_defer_stmt(&mut self, kind: DeferKind) -> CodegenResult<()> {
        self.current_scope_mut().defers.push(kind);

        Ok(())
    }

    fn lower_stmt(&mut self, stmt: Stmt) -> CodegenResult<()> {
        match stmt.kind {
            StmtKind::Decl(decl) => self.lower_decl(decl),
            StmtKind::Assign { target, op, value } => self.lower_assign_stmt(target, op, value),
            StmtKind::If {
                condition,
                then,
                else_,
            } => self.lower_if_stmt(condition, then, else_),
            StmtKind::Case { value, arms, else_ } => self.lower_case_stmt(value, arms, else_),
            StmtKind::While { condition, block } => self.lower_while_stmt(condition, block),
            StmtKind::For {
                init,
                condition,
                step,
                block,
            } => self.lower_for_stmt(*init, condition, *step, block),
            StmtKind::Block(block) => self.lower_block(block),
            StmtKind::Return(value) => self.lower_return_stmt(value),
            StmtKind::Defer(kind) => self.lower_defer_stmt(kind),
            StmtKind::Break => self.lower_break_stmt(),
            StmtKind::Continue => self.lower_continue_stmt(),
            StmtKind::Expr(expr) => {
                let _ = self.lower_expr(expr)?;
                Ok(())
            }
        }
    }

    fn insert_defers_execution_shim(&mut self, from: usize) -> CodegenResult<()> {
        let scopes = self.current_function().scopes[from..].to_vec();

        for scope in scopes.into_iter().rev() {
            for defer in scope.defers.into_iter().rev() {
                match defer {
                    DeferKind::Single(stmt) => self.lower_stmt(*stmt)?,
                    DeferKind::Block(block) => {
                        self.lower_block(block)?;
                    }
                }
            }
        }

        Ok(())
    }

    fn lower_block(&mut self, block: Block) -> CodegenResult<()> {
        self.push_scope();

        for stmt in &block.stmts {
            if let StmtKind::Decl(decl) = &stmt.kind {
                self.register_decl(decl)?;
            }
        }

        for stmt in block.stmts {
            if self.is_terminated() {
                break;
            }

            self.lower_stmt(stmt)?;
        }

        if !self.is_terminated() {
            // Note: only current block scope
            let current = self.current_function().scopes.len() - 1;
            self.insert_defers_execution_shim(current)?;
        }

        self.pop_scope();

        Ok(())
    }

    fn lower_proc(
        &mut self,
        sym: SymbolId,
        params: Vec<ProcParam>,
        result: TypeId,
        block: Block,
    ) -> CodegenResult<()> {
        let function = match self
            .sym_to_llvm
            .get(&sym)
            .expect("bug: no function value for registered function")
        {
            SymbolValue::Func(func) => *func,
            SymbolValue::Var(_) => panic!("bug: variables is binded by the function's symbol id"),
        };

        let saved_block = self.builder.get_insert_block();

        let entry = self.ctxt.append_basic_block(function, "entry");
        self.builder.position_at_end(entry);

        self.push_function(function);

        for (i, param) in params.into_iter().enumerate() {
            let ty = self.lower_type(param.ty);

            let ptr = self.create_entry_block_alloca(ty, &format!("param_{:?}", &param.sym))?;
            let value = self
                .current_function()
                .value
                .get_nth_param(i as u32)
                .expect("bug: no value for param given");

            self.builder.build_store(ptr, value)?;
            self.sym_to_llvm.insert(param.sym, SymbolValue::Var(ptr));
        }

        self.lower_block(block)?;
        if !self.is_terminated() {
            if matches!(self.types.get_type(result), Type::Void) {
                self.builder.build_return(None)?;
            } else {
                self.builder.build_unreachable()?;
            }
        }
        self.pop_function();

        if let Some(saved_block) = saved_block {
            self.builder.position_at_end(saved_block);
        }

        Ok(())
    }

    fn eval_un_const(&mut self, value: &Expr, op: UnOp) -> CodegenResult<BasicValueEnum<'llvm>> {
        match op {
            UnOp::Neg => {
                let value = self.eval_const_expr(value)?;
                Ok(value.into_int_value().const_neg().into())
            }
            op => panic!("bug: non-const unary op `{op:?}` in constant expression"),
        }
    }

    fn eval_array_const(
        &mut self,
        ty: TypeId,
        elements: &[Expr],
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let ty = self.lower_type(ty).into_array_type();
        let elem_ty = ty.get_element_type();

        let elements = elements
            .into_iter()
            .map(|e| Ok(self.eval_const_expr(e)?))
            .collect::<CodegenResult<ThinVec<BasicValueEnum<'llvm>>>>()?;

        Ok(match elem_ty {
            BasicTypeEnum::ArrayType(array_type) => array_type
                .const_array(
                    &elements
                        .into_iter()
                        .map(|e| e.into_array_value())
                        .collect::<Vec<_>>(),
                )
                .into(),
            BasicTypeEnum::FloatType(float_type) => float_type
                .const_array(
                    &elements
                        .into_iter()
                        .map(|e| e.into_float_value())
                        .collect::<Vec<_>>(),
                )
                .into(),
            BasicTypeEnum::IntType(int_type) => int_type
                .const_array(
                    &elements
                        .into_iter()
                        .map(|e| e.into_int_value())
                        .collect::<Vec<_>>(),
                )
                .into(),
            BasicTypeEnum::PointerType(pointer_type) => pointer_type
                .const_array(
                    &elements
                        .into_iter()
                        .map(|e| e.into_pointer_value())
                        .collect::<Vec<_>>(),
                )
                .into(),
            BasicTypeEnum::StructType(struct_type) => struct_type
                .const_array(
                    &elements
                        .into_iter()
                        .map(|e| e.into_struct_value())
                        .collect::<Vec<_>>(),
                )
                .into(),
            _ => unreachable!(),
        })
    }

    fn eval_struct_const(
        &mut self,
        ty: TypeId,
        struct_id: StructId,
        fields: &[StructFieldInit],
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let ty = self.lower_type(ty).into_struct_type();

        let mut prepared_fields: Vec<BasicValueEnum<'llvm>> = ty
            .get_field_types()
            .into_iter()
            .map(|ty| ty.const_zero())
            .collect();

        for field in fields {
            let idx = self
                .types
                .get_struct(struct_id)
                .field_idx(&field.name)
                .expect("bug: no field found after type check");
            let expr = self.eval_const_expr(&field.value)?;

            prepared_fields[idx] = expr;
        }

        Ok(ty.const_named_struct(&prepared_fields).into())
    }

    fn eval_const_expr(&mut self, value: &Expr) -> CodegenResult<BasicValueEnum<'llvm>> {
        match &value.kind {
            ExprKind::Lit(lit) => Ok(self.lower_lit(value.ty, lit.clone())),
            ExprKind::Un { value, op } => self.eval_un_const(value, *op),
            ExprKind::Array(elements) => self.eval_array_const(value.ty, elements),
            ExprKind::Struct { id, fields } => self.eval_struct_const(value.ty, *id, fields),
            _ => unreachable!(),
        }
    }

    fn lower_const_decl(&mut self, const_decl: ConstDecl) -> CodegenResult<()> {
        match const_decl.value {
            ConstValue::Proc {
                params,
                block,
                result,
                ..
            } => self.lower_proc(const_decl.sym, params, result, block),
            // Note: we already registered external procedure in first register pass
            ConstValue::ExternalProc { .. } => Ok(()),
            _ => Ok(()),
        }
    }

    fn lower_local_var_decl(&mut self, var_decl: VarDecl) -> CodegenResult<()> {
        let var_ty = self.lower_type(var_decl.ty);
        let var = self.create_entry_block_alloca(var_ty, &format!("var_{:?}", &var_decl.sym))?;

        self.sym_to_llvm.insert(var_decl.sym, SymbolValue::Var(var));

        match var_decl.value {
            Some(value) => {
                let value = self
                    .lower_expr(value)?
                    .expect("bug: no value for variable with value specified");
                self.builder.build_store(var, value)?;
            }
            None => {
                let value = var_ty.const_zero();
                self.builder.build_store(var, value)?;
            }
        }

        Ok(())
    }

    fn lower_var_decl(&mut self, var_decl: VarDecl) -> CodegenResult<()> {
        if self.has_current_function() {
            self.lower_local_var_decl(var_decl)
        } else {
            unreachable!()
        }
    }

    fn lower_decl(&mut self, decl: Decl) -> CodegenResult<()> {
        match decl.kind {
            DeclKind::Const(const_decl) => self.lower_const_decl(const_decl),
            DeclKind::Var(var_decl) => self.lower_var_decl(var_decl),
        }
    }

    fn register_proc(
        &mut self,
        name: &str,
        sym: SymbolId,
        params: &[ProcParam],
        result: TypeId,
        linkage: Option<Linkage>,
    ) -> CodegenResult<()> {
        let param_tys = params.iter().map(|p| p.ty).collect::<Vec<_>>();
        let fn_type = self.make_fn_type(result, &param_tys);

        let function = self.module.add_function(&name, fn_type, linkage);

        self.sym_to_llvm.insert(sym, SymbolValue::Func(function));

        Ok(())
    }

    fn register_enum_const(&mut self, repr: TypeId, members: Vec<EnumMember>) -> CodegenResult<()> {
        let is_repr_signed = self.types.get_type(repr).is_signed();
        let repr = self.lower_type(repr);

        for (idx, member) in members.into_iter().enumerate() {
            let value = match member.value {
                Some(value) => self.eval_const_expr(&value)?.into_int_value(),
                None => repr.into_int_type().const_int(idx as u64, is_repr_signed),
            };

            let global = self.module.add_global(value.get_type(), None, "value");
            global.set_initializer(&value);
            global.set_constant(true);

            self.sym_to_llvm
                .insert(member.sym, SymbolValue::Var(global.as_pointer_value()));
        }

        Ok(())
    }

    fn register_value_const(&mut self, sym: SymbolId, value: &Expr) -> CodegenResult<()> {
        let value = self.eval_const_expr(&value)?;

        let global = self.module.add_global(value.get_type(), None, "value");
        global.set_initializer(&value);
        global.set_constant(true);

        self.sym_to_llvm
            .insert(sym, SymbolValue::Var(global.as_pointer_value()));

        Ok(())
    }

    fn register_const_decl(&mut self, const_decl: &ConstDecl) -> CodegenResult<()> {
        match &const_decl.value {
            ConstValue::Proc { params, result, .. } => {
                self.register_proc(&const_decl.name, const_decl.sym, params, *result, None)
            }
            ConstValue::ExternalProc {
                name,
                params,
                result,
            } => self.register_proc(
                name,
                const_decl.sym,
                params,
                *result,
                Some(Linkage::External),
            ),
            ConstValue::Enum { repr, members } => {
                self.register_enum_const(*repr, members.to_owned())
            }
            ConstValue::Value(value) => self.register_value_const(const_decl.sym, value),
            _ => Ok(()),
        }
    }

    fn register_decl(&mut self, decl: &Decl) -> CodegenResult<()> {
        match &decl.kind {
            DeclKind::Const(const_decl) => self.register_const_decl(const_decl),
            DeclKind::Var(_) => Ok(()),
        }
    }

    pub fn lower_program(mut self, program: Program) -> CodegenResult<Module<'llvm>> {
        for decl in &program.declarations {
            self.register_decl(decl)?;
        }

        for decl in program.declarations {
            self.lower_decl(decl)?;
        }

        Ok(self.module)
    }
}
