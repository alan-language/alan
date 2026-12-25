// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Based on the Inko compiler: https://github.com/inko-lang/inko
//      and following article: https://yorickpeterse.com/articles/the-mess-that-is-handling-structure-arguments-and-returns-in-llvm/
// Changes: adapted to ants types
//

use inkwell::{context::Context, targets::TargetData, types::BasicTypeEnum};
use std::num::NonZeroU32;

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum PassMode<'llvm> {
    /// Pass value `as is`
    Direct,
    /// Store value in memory and pass `byval`
    Indirect,
    /// Coerce value to specified type
    Coerce(BasicTypeEnum<'llvm>),
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Class {
    Int(u64),
    Float(u64),
    Padding(u64),
}

impl Class {
    pub fn size(self) -> u64 {
        match self {
            Class::Int(n) | Class::Float(n) | Class::Padding(n) => n,
        }
    }

    pub fn to_llvm_type(self, ctxt: &Context) -> Option<BasicTypeEnum<'_>> {
        match self {
            Class::Int(bytes) => Some(
                ctxt.custom_width_int_type(
                    NonZeroU32::new(bytes as u32 * 8).expect("bug: zero-sized integer class"),
                )
                .expect("bug: invalid size for integer class")
                .into(),
            ),
            Class::Float(4) => Some(ctxt.f32_type().into()),
            Class::Float(_) => Some(ctxt.f64_type().into()),
            Class::Padding(_) => None,
        }
    }

    pub(crate) fn is_float(self) -> bool {
        matches!(self, Class::Float(_))
    }
}

pub(crate) fn classify(target_data: &TargetData, typ: BasicTypeEnum, classes: &mut Vec<Class>) {
    match typ {
        BasicTypeEnum::StructType(t) => {
            let mut pos = 0;

            for (i, field) in t.get_field_types_iter().enumerate() {
                let offset = target_data
                    .offset_of_element(&t, i as u32)
                    .expect("bug: no offset for struct field");

                // Padding between fields
                if offset > pos {
                    classes.push(Class::Padding(offset - pos));
                }

                classify(target_data, field, classes);
                pos = offset + target_data.get_abi_size(&field);
            }

            // Trailing padding ...
            let size = target_data.get_abi_size(&t);
            if size > pos {
                classes.push(Class::Padding(size - pos));
            }
        }
        BasicTypeEnum::ArrayType(t) => {
            let field = t.get_element_type();

            for _ in 0..t.len() {
                classify(target_data, field, classes);
            }
        }
        BasicTypeEnum::FloatType(t) => classes.push(Class::Float(target_data.get_abi_size(&t))),
        BasicTypeEnum::IntType(t) => classes.push(Class::Int(target_data.get_abi_size(&t))),
        BasicTypeEnum::PointerType(t) => classes.push(Class::Int(target_data.get_abi_size(&t))),
        BasicTypeEnum::VectorType(_) | BasicTypeEnum::ScalableVectorType(_) => {
            panic!("vector types are not yet supported")
        }
    }
}
