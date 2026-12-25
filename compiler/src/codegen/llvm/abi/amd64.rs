use std::{process::id, ptr};

use crate::{
    codegen::llvm::{
        CodeGenerator, CodegenResult,
        abi::generic::{Class, PassMode, classify},
    },
    tycheck::{
        tir::ProcParam,
        ty::{Type, TypeId},
    },
};
use inkwell::{
    AddressSpace,
    module::Linkage,
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum, FunctionType},
    values::{BasicMetadataValueEnum, BasicValueEnum, FunctionValue},
};

struct RawExternFunctionData<'llvm> {
    function: FunctionValue<'llvm>,
    params: Vec<PassMode<'llvm>>,
    result: Option<PassMode<'llvm>>,
}

impl<'llvm, 'a> CodeGenerator<'llvm, 'a> {
    /// Merges classes into single value
    /// Adapted from: https://github.com/inko-lang/inko/blob/main/compiler/src/llvm/abi/generic.rs#L61
    fn merge_classes(classes: &[Class]) -> Class {
        let mut size = 0;
        let mut is_float = true;

        for class in classes {
            match class {
                Class::Int(n) => {
                    size += n;
                    is_float = false;
                }
                Class::Float(n) | Class::Padding(n) => size += n,
            }
        }

        assert!(size <= 8);

        match (is_float, size) {
            (true, _) => Class::Float(size),
            (false, _) => Class::Int(size),
        }
    }

    pub(crate) fn split_classes_to_chunks(classes: Vec<Class>) -> (Class, Class) {
        let mut size = 0;

        let split = classes
            .iter()
            .position(|class| {
                size += class.size();
                size >= 8
            })
            .expect("bug: invalid size for struct")
            + 1;

        assert_eq!(size, 8, "bug: field crosses chunk boundary");

        let chunk_1 = &classes[..split];
        let chunk_2 = &classes[split..];

        (Self::merge_classes(&chunk_1), Self::merge_classes(&chunk_2))
    }

    fn pass_mode_of(&mut self, ty: BasicTypeEnum<'llvm>) -> PassMode<'llvm> {
        let size = self.target_data.get_abi_size(&ty);

        if (size == 0) || (!ty.is_struct_type() && !ty.is_array_type()) {
            return PassMode::Direct;
        }

        match size {
            0..=8 => {
                let mut classes = Vec::new();
                classify(&self.target_data, ty, &mut classes);

                PassMode::Coerce(
                    Self::merge_classes(&classes)
                        .to_llvm_type(&self.ctxt)
                        .expect("bug: got `padding` class for struct"),
                )
            }
            9..=16 => {
                let mut classes = Vec::new();
                classify(&self.target_data, ty, &mut classes);

                let (a, b) = Self::split_classes_to_chunks(classes);

                let struct_fields = &[
                    a.to_llvm_type(self.ctxt)
                        .expect("bug: no value for abi class"),
                    b.to_llvm_type(self.ctxt)
                        .expect("bug: no value for abi class"),
                ];
                let struct_type = self.ctxt.struct_type(struct_fields, false);

                PassMode::Coerce(struct_type.into())
            }
            _ => PassMode::Indirect,
        }
    }

    fn reinterpret(
        &mut self,
        value: BasicValueEnum<'llvm>,
        from_ty: BasicTypeEnum<'llvm>,
        to_ty: BasicTypeEnum<'llvm>,
    ) -> CodegenResult<BasicValueEnum<'llvm>> {
        let ptr = self.create_entry_block_alloca(from_ty, "value_to_reinterpret")?;
        self.builder.build_store(ptr, value)?;
        let value = self.builder.build_load(to_ty, ptr, "reintrepreted_value")?;

        Ok(value)
    }

    fn prepare_raw_extern(
        &mut self,
        name: &str,
        ty: FunctionType<'llvm>,
    ) -> RawExternFunctionData<'llvm> {
        let param_tys = ty
            .get_param_types()
            .into_iter()
            .map(|ty| ty.try_into().expect("bug: meta param type found"))
            .collect::<Vec<_>>();
        let result_ty = ty
            .get_return_type()
            .map(|ty| ty.try_into().expect("bug: meta param type found"));

        let param_modes: Vec<_> = param_tys.iter().map(|ty| self.pass_mode_of(*ty)).collect();
        let result_mode = result_ty.map(|ty| self.pass_mode_of(ty));

        let ptr_ty = self.ctxt.ptr_type(AddressSpace::default());
        let mut c_params: Vec<BasicMetadataTypeEnum> = Vec::new();

        let result_ty = match result_mode {
            Some(mode) => match mode {
                PassMode::Direct => result_ty,
                PassMode::Indirect => {
                    c_params.push(ptr_ty.into());
                    None
                }
                PassMode::Coerce(ty) => Some(ty),
            },
            None => None,
        };

        for (ty, mode) in param_tys.iter().zip(&param_modes) {
            c_params.push(match mode {
                PassMode::Direct => (*ty).into(),
                PassMode::Indirect => ptr_ty.into(),
                PassMode::Coerce(ty) => (*ty).into(),
            });
        }

        let fn_type = match result_ty {
            Some(ty) => ty.fn_type(&c_params, false),
            None => self.ctxt.void_type().fn_type(&c_params, false),
        };

        let function = self
            .module
            .add_function(name, fn_type, Some(Linkage::External));

        RawExternFunctionData {
            function,
            params: param_modes,
            result: result_mode,
        }
    }

    pub fn prepare_extern_wrapper(
        &mut self,
        name: &str,
        params: &[TypeId],
        result: TypeId,
    ) -> CodegenResult<FunctionValue<'llvm>> {
        let ptr_ty = self.ctxt.ptr_type(AddressSpace::default());

        let wrapper_ty = self.make_fn_type(result, &params);
        let wrapper_fn = self.module.add_function(
            &format!("{name}_wrapper"),
            wrapper_ty,
            Some(Linkage::Internal),
        );

        let extern_fn_data = self.prepare_raw_extern(name, wrapper_ty);

        
        let saved_block = self.builder.get_insert_block();

        let entry = self.ctxt.append_basic_block(wrapper_fn, "entry");
        self.builder.position_at_end(entry);

        let mut args: Vec<BasicMetadataValueEnum<'llvm>> = Vec::new();

        if let Some(return_mode) = extern_fn_data.result {
            let result = if matches!(return_mode, PassMode::Indirect) {
                let ret_ptr = self.create_entry_block_alloca(ptr_ty.into(), "return_ptr")?;
                args.push(ret_ptr.into());

                self.builder
                    .build_direct_call(extern_fn_data.function, &args, "raw_result");
                let result = self.builder.build_load(
                    wrapper_ty.get_return_type().expect(
                        "bug: no phyiscal return type for wrapper function when return mode exists",
                    ),
                    ret_ptr,
                    name,
                )?;

                Some(result)
            } else {
                self.builder
                    .build_direct_call(extern_fn_data.function, &args, "raw_result")?
                    .into()
            };
        } else {
            self.builder
                .build_direct_call(extern_fn_data.function, &args, "raw_result");
        }

        if let Some(saved_block) = saved_block {
            self.builder.position_at_end(saved_block);
        }

        wrapper_fn
    }
}
