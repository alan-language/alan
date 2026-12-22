pub mod errors;

use crate::{
    ctxt::{CompileCtxt, source_map::FileId},
    lex::span::Span,
    repr::errors::{Marker, ReprError},
    tycheck::ty::{Comptime, StructId, Type, TypeId, TypeTable, UnionId},
    util::NoHashMap,
};
use miette::NamedSource;
use nohash_hasher::BuildNoHashHasher;
use std::sync::Arc;

pub type ReprResult<T> = Result<T, ReprError>;

#[derive(Clone, Copy)]
enum State {
    InProgress,
    Known,
}

#[derive(Clone, Copy)]
enum ReprStackElement {
    Struct(StructId),
    Union(UnionId),
}

pub struct ReprChecker<'a> {
    ctxt: &'a CompileCtxt,
    types: &'a TypeTable,
    structs: NoHashMap<StructId, State>,
    unions: NoHashMap<UnionId, State>,
    stack: Vec<ReprStackElement>,
}

impl<'a> ReprChecker<'a> {
    pub fn new(ctxt: &'a CompileCtxt, types: &'a TypeTable) -> Self {
        Self {
            ctxt,
            types,
            structs: NoHashMap::with_capacity_and_hasher(
                types.structs().len(),
                BuildNoHashHasher::new(),
            ),
            unions: NoHashMap::with_capacity_and_hasher(
                types.unions().len(),
                BuildNoHashHasher::new(),
            ),
            stack: Vec::new(),
        }
    }

    fn named_source(&self, file: FileId) -> Arc<NamedSource<String>> {
        self.ctxt.source_map.get(file).clone()
    }

    fn stack_element_info(&self, element: ReprStackElement) -> (String, Span) {
        match element {
            ReprStackElement::Struct(id) => {
                let struct_ = self.types.get_struct(id);
                (struct_.name.clone(), struct_.span)
            }
            ReprStackElement::Union(id) => {
                let union_ = self.types.get_union(id);
                (union_.name.clone(), union_.span)
            }
        }
    }

    fn stack_to_markers(&self) -> Vec<Marker> {
        self.stack
            .windows(2)
            .map(|s| {
                let (from_name, from_span) = self.stack_element_info(s[0]);
                let (to_name, _) = self.stack_element_info(s[1]);

                Marker::Ref {
                    from: from_name,
                    to: to_name,
                    src: self.named_source(from_span.file),
                    span: from_span.span,
                }
            })
            .collect()
    }

    fn check_struct_repr(&mut self, span: Span, id: StructId) -> ReprResult<()> {
        if let Some(state) = self.structs.get(&id) {
            match state {
                State::InProgress => {
                    self.stack.push(ReprStackElement::Struct(id));
                    return Err(ReprError::InfiniteSize {
                        name: self.types.get_struct(id).name.clone(),
                        markers: self.stack_to_markers(),
                    });
                }
                State::Known => return Ok(()),
            }
        }

        self.stack.push(ReprStackElement::Struct(id));
        self.structs.insert(id, State::InProgress);

        let struct_ = self.types.get_struct(id);
        for field in &struct_.fields {
            self.check_type_repr(span, field.ty)?;
        }

        self.stack.pop();
        self.structs.insert(id, State::Known);

        Ok(())
    }

    fn check_union_repr(&mut self, span: Span, id: UnionId) -> ReprResult<()> {
        if let Some(state) = self.unions.get(&id) {
            match state {
                State::InProgress => {
                    self.stack.push(ReprStackElement::Union(id));
                    return Err(ReprError::InfiniteSize {
                        name: self.types.get_union(id).name.clone(),
                        markers: self.stack_to_markers(),
                    });
                }
                State::Known => return Ok(()),
            }
        }

        self.stack.push(ReprStackElement::Union(id));
        self.unions.insert(id, State::InProgress);

        let struct_ = self.types.get_union(id);
        for member in &struct_.members {
            self.check_type_repr(span, member.ty)?;
        }

        self.stack.pop();
        self.unions.insert(id, State::Known);

        Ok(())
    }

    fn check_type_repr(&mut self, span: Span, ty: TypeId) -> ReprResult<()> {
        match self.types.get_type(ty) {
            Type::Tuple(types) => {
                for ty in types {
                    self.check_type_repr(span, *ty)?;
                }

                Ok(())
            }
            Type::Array { ty, .. } => self.check_type_repr(span, *ty),
            Type::Struct(id) => self.check_struct_repr(span, *id),
            Type::Union(id) => self.check_union_repr(span, *id),
            Type::Comptime(ct) => match ct {
                Comptime::Struct(id) => self.check_struct_repr(span, *id),
                _ => Ok(()),
            },
            _ => Ok(()),
        }
    }

    pub fn check(mut self) -> ReprResult<()> {
        for (i, s) in self.types.structs().iter().enumerate() {
            self.check_struct_repr(s.span, StructId(i as u32))?;
        }
        for (i, u) in self.types.unions().iter().enumerate() {
            self.check_union_repr(u.span, UnionId(i as u32))?;
        }

        Ok(())
    }
}
