use crate::{impl_display_for_id, impl_no_hash, lex::span::Span, resolve::symbol::SymbolId};
use std::fmt::Display;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeId(pub u32);

impl_no_hash!(TypeId);
impl_display_for_id!(TypeId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StructId(pub u32);

impl_no_hash!(StructId);
impl_display_for_id!(StructId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EnumId(pub u32);

impl_no_hash!(EnumId);
impl_display_for_id!(EnumId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UnionId(pub u32);

impl_no_hash!(UnionId);
impl_display_for_id!(UnionId);

#[derive(Debug, Clone, Eq)]
pub enum Type {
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
    Never,
    Ptr(TypeId),
    Proc { params: Vec<TypeId>, result: TypeId },
    Tuple(Vec<TypeId>),
    Slice(TypeId),
    Array { ty: TypeId, len: usize },
    Struct(StructId),
    Enum(EnumId),
    Union(UnionId),
    Comptime(Comptime),
    INVALID,
}

impl PartialEq for Type {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (_, Self::Never) => true,
            (Self::Never, _) => true,
            (
                Self::Array {
                    ty: l_ty,
                    len: l_len,
                },
                Self::Array {
                    ty: r_ty,
                    len: r_len,
                },
            ) => l_ty == r_ty && l_len == r_len,
            (
                Self::Proc {
                    params: l_params,
                    result: l_result,
                },
                Self::Proc {
                    params: r_params,
                    result: r_result,
                },
            ) => l_params == r_params && l_result == r_result,
            (Self::Ptr(l0), Self::Ptr(r0)) => l0 == r0,
            (Self::Slice(l0), Self::Slice(r0)) => l0 == r0,
            (Self::Tuple(l0), Self::Tuple(r0)) => l0 == r0,
            (Self::Struct(l0), Self::Struct(r0)) => l0 == r0,
            (Self::Enum(l0), Self::Enum(r0)) => l0 == r0,
            (Self::Union(l0), Self::Union(r0)) => l0 == r0,
            (Self::Comptime(l0), Self::Comptime(r0)) => l0 == r0,
            _ => core::mem::discriminant(self) == core::mem::discriminant(other),
        }
    }
}

impl Type {
    pub fn to_string(&self, tt: &TypeTable) -> String {
        match self {
            Type::S8 => "s8".to_owned(),
            Type::S16 => "s16".to_owned(),
            Type::S32 => "s32".to_owned(),
            Type::S64 => "s64".to_owned(),
            Type::U8 => "u8".to_owned(),
            Type::U16 => "u16".to_owned(),
            Type::U32 => "u32".to_owned(),
            Type::U64 => "u64".to_owned(),
            Type::F32 => "f32".to_owned(),
            Type::F64 => "f64".to_owned(),
            Type::Bool => "bool".to_owned(),
            Type::Void => "void".to_owned(),
            Type::Never => "!".to_owned(),
            Type::Array { ty, len } => format!("[{}]{}", len, tt.get_type(*ty).to_string(tt)),
            Type::Proc { params, result } => {
                format!(
                    "|{}| {}",
                    params
                        .iter()
                        .map(|ty| tt.get_type(*ty).to_string(tt))
                        .collect::<Vec<_>>()
                        .join(","),
                    tt.get_type(*result).to_string(tt)
                )
            }
            Type::Ptr(ty) => format!("*{}", tt.get_type(*ty).to_string(tt)),
            Type::Slice(ty) => format!("[]{}", tt.get_type(*ty).to_string(tt)),
            Type::Tuple(tys) => format!(
                "({})",
                tys.iter()
                    .map(|ty| tt.get_type(*ty).to_string(tt))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Type::Struct(id) => tt.get_struct(*id).name.clone(),
            Type::Enum(id) => tt.get_enum(*id).name.clone(),
            Type::Union(id) => tt.get_union(*id).name.clone(),
            Type::Comptime(comptime) => match comptime {
                Comptime::Struct(id) => format!("@{}", tt.get_struct(*id).name),
                Comptime::Enum(id) => format!("@{}", tt.get_enum(*id).name),
                Comptime::Union(id) => format!("@{}", tt.get_union(*id).name),
                Comptime::Primitive(primitive) => match primitive {
                    ComptimePrimitive::S8 => "@s8",
                    ComptimePrimitive::S16 => "@s16",
                    ComptimePrimitive::S32 => "@s32",
                    ComptimePrimitive::S64 => "@s64",
                    ComptimePrimitive::U8 => "@u8",
                    ComptimePrimitive::U16 => "@u16",
                    ComptimePrimitive::U32 => "@u32",
                    ComptimePrimitive::U64 => "@u64",
                    ComptimePrimitive::F32 => "@f32",
                    ComptimePrimitive::F64 => "@f64",
                    ComptimePrimitive::Bool => "@bool",
                    ComptimePrimitive::Void => "@void",
                    ComptimePrimitive::Never => "@never",
                }
                .to_owned(),
            },
            Type::INVALID => unreachable!(),
        }
    }

    pub fn is_int(&self) -> bool {
        matches!(
            self,
            Type::S8
                | Type::S16
                | Type::S32
                | Type::S64
                | Type::U8
                | Type::U16
                | Type::U32
                | Type::U64
        )
    }

    pub fn is_signed(&self) -> bool {
        matches!(self, Type::S8 | Type::S16 | Type::S32 | Type::S64)
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Type::F32 | Type::F64)
    }

    pub fn is_num(&self) -> bool {
        matches!(
            self,
            Type::S8
                | Type::S16
                | Type::S32
                | Type::S64
                | Type::U8
                | Type::U16
                | Type::U32
                | Type::U64
                | Type::F32
                | Type::F64
        )
    }

    pub fn is_bool(&self) -> bool {
        matches!(self, Type::Bool)
    }

    pub fn is_comptime(&self) -> bool {
        matches!(self, Type::Comptime(_))
    }

    pub fn is_enum(&self) -> bool {
        matches!(self, Type::Enum(_))
    }

    pub fn is_ptr(&self) -> bool {
        matches!(self, Type::Ptr(_))
    }

    pub fn is_slice(&self) -> bool {
        matches!(self, Type::Slice(_))
    }

    pub fn is_array(&self) -> bool {
        matches!(self, Type::Array { .. })
    }

    pub fn is_proc(&self) -> bool {
        matches!(self, Type::Proc { .. })
    }

    pub fn is_void(&self) -> bool {
        matches!(self, Type::Void)
    }

    pub fn inner_ty(&self) -> TypeId {
        match self {
            Type::Ptr(ty) | Type::Slice(ty) | Type::Array { ty, .. } => *ty,
            _ => panic!("bug: no inner type"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructField {
    pub name: String,
    pub span: Span,
    pub ty: TypeId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Struct {
    pub name: String,
    pub span: Span,
    pub fields: Vec<StructField>,
}

impl Struct {
    pub fn field(&self, name: &str) -> Option<&StructField> {
        self.fields.iter().find(|f| f.name == name)
    }

    pub fn field_idx(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enum {
    pub name: String,
    pub span: Span,
    pub repr: TypeId,
    pub members: Vec<SymbolId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnionMember {
    pub name: String,
    pub span: Span,
    pub ty: TypeId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Union {
    pub name: String,
    pub span: Span,
    pub members: Vec<UnionMember>,
}

impl Union {
    pub fn member(&self, name: &str) -> Option<&UnionMember> {
        self.members.iter().find(|f| f.name == name)
    }

    pub fn member_idx(&self, name: &str) -> Option<usize> {
        self.members.iter().position(|f| f.name == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComptimePrimitive {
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
    Never,
}

impl Display for ComptimePrimitive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ComptimePrimitive::S8 => write!(f, "@s8"),
            ComptimePrimitive::S16 => write!(f, "@s16"),
            ComptimePrimitive::S32 => write!(f, "@s32"),
            ComptimePrimitive::S64 => write!(f, "@s64"),
            ComptimePrimitive::U8 => write!(f, "@u8"),
            ComptimePrimitive::U16 => write!(f, "@u16"),
            ComptimePrimitive::U32 => write!(f, "@u32"),
            ComptimePrimitive::U64 => write!(f, "@u64"),
            ComptimePrimitive::F32 => write!(f, "@f32"),
            ComptimePrimitive::F64 => write!(f, "@f64"),
            ComptimePrimitive::Bool => write!(f, "@bool"),
            ComptimePrimitive::Void => write!(f, "@void"),
            ComptimePrimitive::Never => write!(f, "@never"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comptime {
    Struct(StructId),
    Enum(EnumId),
    Union(UnionId),
    Primitive(ComptimePrimitive),
}

pub struct TypeTable {
    types: Vec<Type>,
    structs: Vec<Struct>,
    enums: Vec<Enum>,
    unions: Vec<Union>,
}

impl TypeTable {
    pub fn new() -> Self {
        Self {
            types: vec![],
            structs: vec![],
            enums: vec![],
            unions: vec![],
        }
    }

    pub fn eq(&self, l: TypeId, r: TypeId) -> bool {
        self.get_type(l) == self.get_type(r)
    }

    pub fn types(&self) -> &[Type] {
        &self.types
    }

    pub fn structs(&self) -> &[Struct] {
        &self.structs
    }

    pub fn enums(&self) -> &[Enum] {
        &self.enums
    }

    pub fn unions(&self) -> &[Union] {
        &self.unions
    }

    pub fn intern_type(&mut self, ty: Type) -> TypeId {
        match self.types.iter().position(|t| t == &ty) {
            Some(id) => TypeId(id as u32),
            None => {
                self.types.push(ty);
                TypeId(self.types.len() as u32 - 1)
            }
        }
    }

    pub fn get_type(&self, id: TypeId) -> &Type {
        &self.types[id.0 as usize]
    }

    pub fn intern_struct(&mut self, s: Struct) -> StructId {
        self.structs.push(s);
        StructId(self.structs.len() as u32 - 1)
    }

    pub fn get_struct(&self, id: StructId) -> &Struct {
        &self.structs[id.0 as usize]
    }

    pub fn get_struct_mut(&mut self, id: StructId) -> &mut Struct {
        &mut self.structs[id.0 as usize]
    }

    pub fn intern_enum(&mut self, e: Enum) -> EnumId {
        self.enums.push(e);
        EnumId(self.enums.len() as u32 - 1)
    }

    pub fn get_enum(&self, id: EnumId) -> &Enum {
        &self.enums[id.0 as usize]
    }

    pub fn get_enum_mut(&mut self, id: EnumId) -> &mut Enum {
        &mut self.enums[id.0 as usize]
    }

    pub fn intern_union(&mut self, e: Union) -> UnionId {
        self.unions.push(e);
        UnionId(self.unions.len() as u32 - 1)
    }

    pub fn get_union(&self, id: UnionId) -> &Union {
        &self.unions[id.0 as usize]
    }

    pub fn get_union_mut(&mut self, id: UnionId) -> &mut Union {
        &mut self.unions[id.0 as usize]
    }

    pub fn s8(&mut self) -> TypeId {
        self.intern_type(Type::S8)
    }

    pub fn s16(&mut self) -> TypeId {
        self.intern_type(Type::S16)
    }

    pub fn s32(&mut self) -> TypeId {
        self.intern_type(Type::S32)
    }

    pub fn s64(&mut self) -> TypeId {
        self.intern_type(Type::S64)
    }

    pub fn u8(&mut self) -> TypeId {
        self.intern_type(Type::U8)
    }

    pub fn u16(&mut self) -> TypeId {
        self.intern_type(Type::U16)
    }

    pub fn u32(&mut self) -> TypeId {
        self.intern_type(Type::U32)
    }

    pub fn u64(&mut self) -> TypeId {
        self.intern_type(Type::U64)
    }

    pub fn f32(&mut self) -> TypeId {
        self.intern_type(Type::F32)
    }

    pub fn f64(&mut self) -> TypeId {
        self.intern_type(Type::F64)
    }

    pub fn bool(&mut self) -> TypeId {
        self.intern_type(Type::Bool)
    }

    pub fn void(&mut self) -> TypeId {
        self.intern_type(Type::Void)
    }

    pub fn never(&mut self) -> TypeId {
        self.intern_type(Type::Never)
    }

    pub fn ptr(&mut self, ty: TypeId) -> TypeId {
        self.intern_type(Type::Ptr(ty))
    }

    pub fn proc(&mut self, params: Vec<TypeId>, result: TypeId) -> TypeId {
        self.intern_type(Type::Proc { params, result })
    }

    pub fn tuple(&mut self, tys: Vec<TypeId>) -> TypeId {
        self.intern_type(Type::Tuple(tys))
    }

    pub fn slice(&mut self, ty: TypeId) -> TypeId {
        self.intern_type(Type::Slice(ty))
    }

    pub fn array(&mut self, ty: TypeId, len: usize) -> TypeId {
        self.intern_type(Type::Array { ty, len })
    }

    pub fn string(&mut self) -> TypeId {
        let u8 = self.u8();
        self.slice(u8)
    }

    pub fn struct_(&mut self, id: StructId) -> TypeId {
        self.intern_type(Type::Struct(id))
    }

    pub fn enum_(&mut self, id: EnumId) -> TypeId {
        self.intern_type(Type::Enum(id))
    }

    pub fn union_(&mut self, id: UnionId) -> TypeId {
        self.intern_type(Type::Union(id))
    }

    pub fn invalid(&mut self) -> TypeId {
        self.intern_type(Type::INVALID)
    }
}

impl Default for TypeTable {
    fn default() -> Self {
        Self::new()
    }
}
