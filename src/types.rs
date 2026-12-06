use std::collections::{HashMap, HashSet};

use crate::ast::{BinaryOp, FloatSuffix, IntSuffix, ParamMode, UnaryOp};
use crate::span::{suggest_closest, Diagnostic, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VarId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    Int,
    I8,
    I16,
    I32,
    U8,
    U16,
    U32,
    U64,
    Float,
    F32,
    Bool,
    Nil,
    Never,
    String,
    StrView,
    Vec(Box<Type>),
    Slice(Box<Type>),
    Array(Box<Type>, usize),
    Box(Box<Type>),
    Map(Box<Type>, Box<Type>),
    Pool(Box<Type>),
    Handle(Box<Type>),
    Arena,
    ArenaRef(Box<Type>),
    ArenaSlice(Box<Type>),
    ArenaStr,
    ArenaMark,
    Mutex(Box<Type>),
    Thread(Box<Type>),
    Chan(Box<Type>),
    Fn {
        params: Vec<(ParamMode, Type)>,
        ret: Box<Type>,
    },
    OwnedFn {
        params: Vec<(ParamMode, Type)>,
        ret: Box<Type>,
    },
    WaitGroup,
    Adt { name: String, args: Vec<Type> },
    Param(String),
    Var(u32),
}

impl Type {
    pub fn display(&self) -> String {
        self.display_inner(false)
    }

    pub fn display_inferred(&self) -> String {
        self.display_inner(true)
    }

    fn display_inner(&self, hide_vars: bool) -> String {
        match self {
            Type::Int => "Int".into(),
            Type::I8 => "I8".into(),
            Type::I16 => "I16".into(),
            Type::I32 => "I32".into(),
            Type::U8 => "U8".into(),
            Type::U16 => "U16".into(),
            Type::U32 => "U32".into(),
            Type::U64 => "U64".into(),
            Type::Float => "Float".into(),
            Type::F32 => "F32".into(),
            Type::Bool => "Bool".into(),
            Type::Nil => "Nil".into(),
            Type::Never => "Never".into(),
            Type::String => "String".into(),
            Type::StrView => "StrView".into(),
            Type::Vec(inner) => format!("Vec({})", inner.display_inner(hide_vars)),
            Type::Slice(inner) => format!("Slice({})", inner.display_inner(hide_vars)),
            Type::Array(inner, len) => format!("[{}; {}]", inner.display_inner(hide_vars), len),
            Type::Box(inner) => format!("Box({})", inner.display_inner(hide_vars)),
            Type::Map(k, v) => format!(
                "Map({}, {})",
                k.display_inner(hide_vars),
                v.display_inner(hide_vars)
            ),
            Type::Pool(inner) => format!("Pool({})", inner.display_inner(hide_vars)),
            Type::Handle(inner) => format!("Handle({})", inner.display_inner(hide_vars)),
            Type::Arena => "Arena".into(),
            Type::ArenaRef(inner) => format!("ArenaRef({})", inner.display_inner(hide_vars)),
            Type::ArenaSlice(inner) => format!("ArenaSlice({})", inner.display_inner(hide_vars)),
            Type::ArenaStr => "ArenaStr".into(),
            Type::ArenaMark => "ArenaMark".into(),
            Type::Mutex(inner) => format!("Mutex({})", inner.display_inner(hide_vars)),
            Type::Thread(inner) => format!("Thread({})", inner.display_inner(hide_vars)),
            Type::Chan(inner) => format!("Chan({})", inner.display_inner(hide_vars)),
            Type::Fn { params, ret } | Type::OwnedFn { params, ret } => {
                let ps: Vec<String> = params
                    .iter()
                    .map(|(m, t)| match m {
                        ParamMode::Owned => t.display_inner(hide_vars),
                        ParamMode::Ref => format!("&{}", t.display_inner(hide_vars)),
                        ParamMode::Mut => format!("mut {}", t.display_inner(hide_vars)),
                    })
                    .collect();
                let prefix = if matches!(self, Type::OwnedFn { .. }) {
                    "Fn"
                } else {
                    "fn"
                };
                format!("{}({}) -> {}", prefix, ps.join(", "), ret.display_inner(hide_vars))
            }
            Type::WaitGroup => "WaitGroup".into(),
            Type::Adt { name, args } => {
                if args.is_empty() {
                    name.clone()
                } else {
                    let parts: Vec<String> =
                        args.iter().map(|a| a.display_inner(hide_vars)).collect();
                    format!("{}({})", name, parts.join(", "))
                }
            }
            Type::Param(p) => p.clone(),
            Type::Var(id) => {
                if hide_vars {
                    "_".into()
                } else {
                    format!("?t{}", id)
                }
            }
        }
    }

    pub fn is_signed_int(&self) -> bool {
        matches!(self, Type::I8 | Type::I16 | Type::I32 | Type::Int)
    }

    pub fn is_unsigned_int(&self) -> bool {
        matches!(self, Type::U8 | Type::U16 | Type::U32 | Type::U64)
    }

    pub fn is_int(&self) -> bool {
        self.is_signed_int() || self.is_unsigned_int()
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Type::F32 | Type::Float)
    }

    pub fn is_numeric(&self) -> bool {
        self.is_int() || self.is_float()
    }

    pub fn int_range(&self) -> Option<(i128, i128)> {
        match self {
            Type::I8 => Some((i8::MIN as i128, i8::MAX as i128)),
            Type::I16 => Some((i16::MIN as i128, i16::MAX as i128)),
            Type::I32 => Some((i32::MIN as i128, i32::MAX as i128)),
            Type::Int => Some((i64::MIN as i128, i64::MAX as i128)),
            Type::U8 => Some((0, u8::MAX as i128)),
            Type::U16 => Some((0, u16::MAX as i128)),
            Type::U32 => Some((0, u32::MAX as i128)),
            Type::U64 => Some((0, u64::MAX as i128)),
            _ => None,
        }
    }

    pub fn int_bit_width(&self) -> Option<u32> {
        match self {
            Type::I8 | Type::U8 => Some(8),
            Type::I16 | Type::U16 => Some(16),
            Type::I32 | Type::U32 => Some(32),
            Type::Int | Type::U64 => Some(64),
            _ => None,
        }
    }

    pub fn from_int_suffix(suffix: IntSuffix) -> Type {
        match suffix {
            IntSuffix::I8 => Type::I8,
            IntSuffix::I16 => Type::I16,
            IntSuffix::I32 => Type::I32,
            IntSuffix::I64 => Type::Int,
            IntSuffix::U8 => Type::U8,
            IntSuffix::U16 => Type::U16,
            IntSuffix::U32 => Type::U32,
            IntSuffix::U64 => Type::U64,
        }
    }

    pub fn from_float_suffix(suffix: FloatSuffix) -> Type {
        match suffix {
            FloatSuffix::F32 => Type::F32,
            FloatSuffix::F64 => Type::Float,
        }
    }

    pub fn is_view(&self) -> bool {
        matches!(self, Type::StrView | Type::Slice(_))
    }

    pub fn is_fn(&self) -> bool {
        matches!(self, Type::Fn { .. })
    }

    pub fn is_owned_fn(&self) -> bool {
        matches!(self, Type::OwnedFn { .. })
    }

    pub fn is_second_class(&self) -> bool {
        self.is_view() || self.is_fn()
    }

    pub fn contains_view(&self) -> bool {
        self.contains_second_class()
    }

    pub fn contains_second_class(&self) -> bool {
        match self {
            Type::StrView | Type::Slice(_) | Type::Fn { .. } => true,
            Type::Vec(inner)
            | Type::Array(inner, _)
            | Type::Box(inner)
            | Type::Pool(inner)
            | Type::Handle(inner)
            | Type::ArenaRef(inner)
            | Type::ArenaSlice(inner)
            | Type::Mutex(inner)
            | Type::Thread(inner)
            | Type::Chan(inner) => inner.contains_second_class(),
            Type::Map(k, v) => k.contains_second_class() || v.contains_second_class(),
            Type::Adt { args, .. } => args.iter().any(|a| a.contains_second_class()),
            Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Float
            | Type::F32
            | Type::Bool
            | Type::Nil
            | Type::Never
            | Type::String
            | Type::Arena
            | Type::ArenaStr
            | Type::ArenaMark
            | Type::WaitGroup
            | Type::OwnedFn { .. }
            | Type::Param(_)
            | Type::Var(_) => false,
        }
    }

    pub fn substitute(&self, map: &HashMap<String, Type>) -> Type {
        match self {
            Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Float
            | Type::F32
            | Type::Bool
            | Type::Nil
            | Type::Never
            | Type::String
            | Type::StrView
            | Type::Arena
            | Type::ArenaStr
            | Type::ArenaMark
            | Type::WaitGroup
            | Type::Var(_) => {
                self.clone()
            }
            Type::Vec(inner) => Type::Vec(Box::new(inner.substitute(map))),
            Type::Slice(inner) => Type::Slice(Box::new(inner.substitute(map))),
            Type::Array(inner, len) => Type::Array(Box::new(inner.substitute(map)), *len),
            Type::Box(inner) => Type::Box(Box::new(inner.substitute(map))),
            Type::Map(k, v) => Type::Map(Box::new(k.substitute(map)), Box::new(v.substitute(map))),
            Type::Pool(inner) => Type::Pool(Box::new(inner.substitute(map))),
            Type::Handle(inner) => Type::Handle(Box::new(inner.substitute(map))),
            Type::ArenaRef(inner) => Type::ArenaRef(Box::new(inner.substitute(map))),
            Type::ArenaSlice(inner) => Type::ArenaSlice(Box::new(inner.substitute(map))),
            Type::Mutex(inner) => Type::Mutex(Box::new(inner.substitute(map))),
            Type::Thread(inner) => Type::Thread(Box::new(inner.substitute(map))),
            Type::Chan(inner) => Type::Chan(Box::new(inner.substitute(map))),
            Type::Fn { params, ret } => Type::Fn {
                params: params
                    .iter()
                    .map(|(m, t)| (*m, t.substitute(map)))
                    .collect(),
                ret: Box::new(ret.substitute(map)),
            },
            Type::OwnedFn { params, ret } => Type::OwnedFn {
                params: params
                    .iter()
                    .map(|(m, t)| (*m, t.substitute(map)))
                    .collect(),
                ret: Box::new(ret.substitute(map)),
            },
            Type::Adt { name, args } => Type::Adt {
                name: name.clone(),
                args: args.iter().map(|a| a.substitute(map)).collect(),
            },
            Type::Param(p) => map.get(p).cloned().unwrap_or_else(|| self.clone()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct VariantSig {
    pub name: String,
    pub field_names: Vec<Option<String>>,
    pub fields: Vec<Type>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypeSig {
    pub name: String,
    pub type_params: Vec<String>,
    pub variants: Vec<VariantSig>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypeEnv {
    pub types: HashMap<String, TypeSig>,
    pub constructors: HashMap<String, (String, usize)>,
}

impl TypeEnv {
    pub fn new() -> Self {
        let mut env = Self {
            types: HashMap::new(),
            constructors: HashMap::new(),
        };
        env.insert_builtin_adts();
        env
    }

    fn insert_builtin_adts(&mut self) {
        let option = TypeSig {
            name: "Option".into(),
            type_params: vec!["a".into()],
            variants: vec![
                VariantSig {
                    name: "Some".into(),
                    field_names: vec![None],
                    fields: vec![Type::Param("a".into())],
                    span: Span::default(),
                },
                VariantSig {
                    name: "None".into(),
                    field_names: vec![],
                    fields: vec![],
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let result = TypeSig {
            name: "Result".into(),
            type_params: vec!["ok".into(), "err".into()],
            variants: vec![
                VariantSig {
                    name: "Ok".into(),
                    field_names: vec![None],
                    fields: vec![Type::Param("ok".into())],
                    span: Span::default(),
                },
                VariantSig {
                    name: "Err".into(),
                    field_names: vec![None],
                    fields: vec![Type::Param("err".into())],
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let dir_entry = TypeSig {
            name: "DirEntry".into(),
            type_params: vec![],
            variants: vec![VariantSig {
                name: "DirEntry".into(),
                field_names: vec![Some("name".into()), Some("is_dir".into())],
                fields: vec![Type::String, Type::Bool],
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let cmd_output = TypeSig {
            name: "CmdOutput".into(),
            type_params: vec![],
            variants: vec![VariantSig {
                name: "CmdOutput".into(),
                field_names: vec![
                    Some("status".into()),
                    Some("stdout".into()),
                    Some("stderr".into()),
                ],
                fields: vec![Type::Int, Type::String, Type::String],
                span: Span::default(),
            }],
            span: Span::default(),
        };
        for sig in [option, result, dir_entry, cmd_output] {
            for (idx, v) in sig.variants.iter().enumerate() {
                self.constructors.insert(v.name.clone(), (sig.name.clone(), idx));
            }
            self.types.insert(sig.name.clone(), sig);
        }
    }

    pub fn is_copy(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.is_copy_inner(ty, &mut visiting)
    }

    pub fn is_eq_type(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.supports_structural_inner(ty, false, false, false, &mut visiting)
    }

    pub fn is_eq_type_allowing_params(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.supports_structural_inner(ty, false, true, false, &mut visiting)
    }

    pub fn is_eq_type_pending(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.supports_structural_inner(ty, false, true, true, &mut visiting)
    }

    pub fn is_hashable_type(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.supports_structural_inner(ty, true, false, false, &mut visiting)
    }

    pub fn is_hashable_type_allowing_params(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.supports_structural_inner(ty, true, true, false, &mut visiting)
    }

    pub fn is_hashable_type_pending(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.supports_structural_inner(ty, true, true, true, &mut visiting)
    }

    fn supports_structural_inner(
        &self,
        ty: &Type,
        require_hash: bool,
        allow_params: bool,
        allow_vars: bool,
        visiting: &mut HashSet<Type>,
    ) -> bool {
        match ty {
            Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Bool
            | Type::Nil
            | Type::Never
            | Type::String
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::ArenaStr
            | Type::ArenaMark => true,
            Type::Float | Type::F32 | Type::StrView => !require_hash,
            Type::Param(_) => allow_params,
            Type::Var(_) => allow_vars,
            Type::Arena | Type::Thread(_) | Type::Chan(_) | Type::Mutex(_) | Type::WaitGroup | Type::Fn { .. } | Type::OwnedFn { .. } => false,
            Type::Slice(inner) => {
                !require_hash
                    && self.supports_structural_inner(
                        inner,
                        require_hash,
                        allow_params,
                        allow_vars,
                        visiting,
                    )
            }
            Type::Vec(inner) | Type::Array(inner, _) | Type::Box(inner) | Type::Pool(inner) => self
                .supports_structural_inner(inner, require_hash, allow_params, allow_vars, visiting),
            Type::Map(k, v) => {
                self.supports_structural_inner(k, require_hash, allow_params, allow_vars, visiting)
                    && self.supports_structural_inner(
                        v,
                        require_hash,
                        allow_params,
                        allow_vars,
                        visiting,
                    )
            }
            Type::Adt { name, args } => {
                if !visiting.insert(ty.clone()) {
                    return true;
                }
                let res = if let Some(sig) = self.types.get(name) {
                    let sub: HashMap<String, Type> = sig
                        .type_params
                        .iter()
                        .cloned()
                        .zip(args.iter().cloned())
                        .collect();
                    sig.variants.iter().all(|v| {
                        v.fields.iter().all(|f| {
                            let cf = f.substitute(&sub);
                            self.supports_structural_inner(
                                &cf,
                                require_hash,
                                allow_params,
                                allow_vars,
                                visiting,
                            )
                        })
                    })
                } else {
                    false
                };
                visiting.remove(ty);
                res
            }
        }
    }

    pub fn contains_thread(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.contains_thread_inner(ty, &mut visiting)
    }

    fn contains_thread_inner(&self, ty: &Type, visiting: &mut HashSet<String>) -> bool {
        match ty {
            Type::Thread(_) => true,
            Type::Vec(inner)
            | Type::Slice(inner)
            | Type::Array(inner, _)
            | Type::Box(inner)
            | Type::Pool(inner)
            | Type::Mutex(inner)
            | Type::Chan(inner) => {
                self.contains_thread_inner(inner, visiting)
            }
            Type::Handle(_) | Type::Arena | Type::ArenaRef(_) | Type::ArenaSlice(_) | Type::ArenaStr | Type::ArenaMark => false,
            Type::Map(k, v) => {
                self.contains_thread_inner(k, visiting) || self.contains_thread_inner(v, visiting)
            }
            Type::Adt { name, args } => {
                if !visiting.insert(name.clone()) {
                    return false;
                }
                let mut found = args.iter().any(|a| self.contains_thread_inner(a, visiting));
                if !found {
                    if let Some(sig) = self.types.get(name) {
                        let sub: HashMap<String, Type> = sig
                            .type_params
                            .iter()
                            .cloned()
                            .zip(args.iter().cloned())
                            .collect();
                        found = sig.variants.iter().any(|v| {
                            v.fields.iter().any(|f| {
                                let concrete = f.substitute(&sub);
                                self.contains_thread_inner(&concrete, visiting)
                            })
                        });
                    }
                }
                visiting.remove(name);
                found
            }
            _ => false,
        }
    }

    pub fn contains_arena(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.contains_arena_inner(ty, &mut visiting)
    }

    fn contains_arena_inner(&self, ty: &Type, visiting: &mut HashSet<String>) -> bool {
        match ty {
            Type::Arena => true,
            Type::Vec(inner)
            | Type::Slice(inner)
            | Type::Array(inner, _)
            | Type::Box(inner)
            | Type::Pool(inner)
            | Type::Mutex(inner)
            | Type::Thread(inner)
            | Type::Chan(inner) => self.contains_arena_inner(inner, visiting),
            Type::Handle(_) | Type::ArenaRef(_) | Type::ArenaSlice(_) | Type::ArenaStr | Type::ArenaMark => false,
            Type::Map(k, v) => {
                self.contains_arena_inner(k, visiting) || self.contains_arena_inner(v, visiting)
            }
            Type::Adt { name, args } => {
                if !visiting.insert(name.clone()) {
                    return false;
                }
                let mut found = args.iter().any(|a| self.contains_arena_inner(a, visiting));
                if !found {
                    if let Some(sig) = self.types.get(name) {
                        let sub: HashMap<String, Type> = sig
                            .type_params
                            .iter()
                            .cloned()
                            .zip(args.iter().cloned())
                            .collect();
                        found = sig.variants.iter().any(|v| {
                            v.fields.iter().any(|f| {
                                let concrete = f.substitute(&sub);
                                self.contains_arena_inner(&concrete, visiting)
                            })
                        });
                    }
                }
                visiting.remove(name);
                found
            }
            _ => false,
        }
    }

    pub fn lookup_record_field(
        &self,
        ty: &Type,
        field: &str,
        span: Span,
    ) -> Result<(usize, Type), Diagnostic> {
        let Type::Adt { name, args } = ty else {
            return Err(Diagnostic::new(
                format!("type `{}` has no field `{}`", ty.display(), field),
                span,
            ));
        };
        let sig = self.types.get(name).ok_or_else(|| {
            Diagnostic::new(format!("unknown type `{}`", name), span)
        })?;
        if sig.variants.len() != 1 {
            return Err(Diagnostic::new(
                format!(
                    "cannot access field `{}` on multi-variant type `{}`; use `case` instead",
                    field, name
                ),
                span,
            ));
        }
        let variant = &sig.variants[0];
        let Some(idx) = variant
            .field_names
            .iter()
            .position(|fnm| fnm.as_deref() == Some(field))
        else {
            let mut diag = Diagnostic::new(
                format!("record `{}` has no field `{}`", name, field),
                span,
            );
            if let Some(sug) =
                suggest_closest(field, variant.field_names.iter().flatten().map(|s| s.as_str()))
            {
                diag = diag.with_help(format!("did you mean `{}`?", sug));
            }
            return Err(diag);
        };
        let sub: HashMap<String, Type> = sig
            .type_params
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect();
        Ok((idx, variant.fields[idx].substitute(&sub)))
    }

    fn is_copy_inner(&self, ty: &Type, visiting: &mut HashSet<String>) -> bool {
        match ty {
            Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Float
            | Type::F32
            | Type::Bool
            | Type::Nil
            | Type::Never
            | Type::StrView
            | Type::Slice(_)
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::ArenaStr
            | Type::ArenaMark
            | Type::Fn { .. } => true,
            Type::Array(inner, _) => self.is_copy_inner(inner, visiting),
            Type::String
            | Type::Vec(_)
            | Type::Box(_)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Arena
            | Type::Mutex(_)
            | Type::Thread(_)
            | Type::Chan(_)
            | Type::WaitGroup
            | Type::OwnedFn { .. }
            | Type::Param(_)
            | Type::Var(_) => false,
            Type::Adt { name, args } => {
                if !visiting.insert(name.clone()) {
                    return false;
                }
                let res = if let Some(sig) = self.types.get(name) {
                    let sub: HashMap<String, Type> = sig
                        .type_params
                        .iter()
                        .cloned()
                        .zip(args.iter().cloned())
                        .collect();
                    sig.variants.iter().all(|v| {
                        v.fields.iter().all(|f| {
                            let concrete = f.substitute(&sub);
                            self.is_copy_inner(&concrete, visiting)
                        })
                    })
                } else {
                    false
                };
                visiting.remove(name);
                res
            }
        }
    }

    pub fn check_no_direct_cycles(&self) -> Result<(), Diagnostic> {
        let mut state: HashMap<String, u8> = HashMap::new();
        for (name, sig) in &self.types {
            if state.get(name).copied().unwrap_or(0) == 0 {
                self.dfs_cycle(name, sig.span, &mut state)?;
            }
        }
        Ok(())
    }

    fn dfs_cycle(
        &self,
        name: &str,
        origin_span: Span,
        state: &mut HashMap<String, u8>,
    ) -> Result<(), Diagnostic> {
        state.insert(name.to_string(), 1);
        if let Some(sig) = self.types.get(name) {
            for v in &sig.variants {
                for f in &v.fields {
                    self.check_field_cycle(f, v.span, origin_span, state)?;
                }
            }
        }
        state.insert(name.to_string(), 2);
        Ok(())
    }

    fn check_field_cycle(
        &self,
        ty: &Type,
        field_span: Span,
        origin_span: Span,
        state: &mut HashMap<String, u8>,
    ) -> Result<(), Diagnostic> {
        match ty {
            Type::Box(_)
            | Type::Vec(_)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Handle(_)
            | Type::Arena
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::ArenaStr
            | Type::ArenaMark
            | Type::Mutex(_)
            | Type::Thread(_)
            | Type::Chan(_) => Ok(()),
            Type::Array(inner, _) => self.check_field_cycle(inner, field_span, origin_span, state),
            Type::Adt { name, args } => {
                match state.get(name).copied().unwrap_or(0) {
                    1 => {
                        return Err(Diagnostic::new(
                            format!(
                                "recursive type `{}` has infinite size without indirection; wrap recursive fields in `Box(...)`",
                                name
                            ),
                            field_span,
                        )
                        .with_note("type defined here", origin_span));
                    }
                    0 => {
                        let next_span = self.types.get(name).map(|s| s.span).unwrap_or(field_span);
                        self.dfs_cycle(name, next_span, state)?;
                    }
                    _ => {}
                }
                for a in args {
                    self.check_field_cycle(a, field_span, origin_span, state)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinFn {
    Clone,
    MemSwap,
    MemReplace,
    VecNew,
    VecPush,
    VecWith,
    VecPop,
    VecLen,
    VecWithCapacity,
    VecGet,
    VecGetClone,
    VecSet,
    VecClear,
    VecReserve,
    VecCapacity,
    VecIsEmpty,
    VecExtendSlice,
    VecAppend,
    VecReverse,
    VecTruncate,
    VecRemove,
    VecSwapRemove,
    VecInsert,
    VecContains,
    VecSortBy,
    VecEach,
    VecMap,
    VecFilter,
    VecFold,
    VecAny,
    VecAll,
    VecFind,
    VecFindIndex,
    VecAsSlice,
    VecSlice,
    ArrAsSlice,
    ArrSlice,
    BoxNew,
    BoxUnbox,
    StrLen,
    StrIsEmpty,
    StrConcat,
    StrEq,
    StrStartsWith,
    StrEndsWith,
    StrPush,
    StrByteAt,
    StrPushByte,
    StrCountByte,
    StrFindByte,
    StrFindSub,
    StrRfindByte,
    StrRfindSub,
    StrToLower,
    StrToUpper,
    StrContains,
    StrReplace,
    StrTrimStart,
    StrTrimEnd,
    StrStripPrefix,
    StrStripSuffix,
    StrRepeat,
    StrJoin,
    StrPushInt,
    StrPushU64,
    StrPushFloat,
    StrPushRepeat,
    CharIsAlpha,
    CharIsDigit,
    CharIsAlnum,
    CharIsHexDigit,
    CharIsWhitespace,
    CharIsUpper,
    CharIsLower,
    CharToLower,
    CharToUpper,
    StrCmp,
    StrTrim,
    StrSplit,
    StrLines,
    StrEachSplit,
    StrEachLine,
    StrWithCapacity,
    StrAsView,
    StrView,
    StrToString,
    StrClear,
    StrReserve,
    StrCapacity,
    SliceLen,
    SliceIsEmpty,
    SliceSub,
    SliceGet,
    SliceGetClone,
    SliceToVec,
    IoPrintln,
    IoPrint,
    IoEprint,
    IoEprintln,
    IoReadLine,
    IoReadAllStdin,
    IoPrintlnInt,
    IntToString,
    IntToFloat,
    IntMin,
    IntMax,
    IntAbs,
    IntClamp,
    IntParseHex,
    IntParseRadix,
    U64ToString,
    U64Parse,
    U64ParseHex,
    U64ParseRadix,
    FloatToString,
    FloatFormat,
    FloatMin,
    FloatMax,
    FloatAbs,
    FloatClamp,
    BoolToString,
    IntParse,
    FloatParse,
    FsReadFile,
    FsReadFileInto,
    FsWriteFile,
    FsExists,
    FsIsDir,
    FsIsFile,
    FsIsRealDir,
    FsListDir,
    FsReadDir,
    FsMkdir,
    FsMkdirAll,
    FsRemove,
    FsRemoveAll,
    FsRename,
    FsAppendFile,
    FsCanonicalize,
    TimeNowSecs,
    TimeSleepMs,
    PathJoin,
    PathDirname,
    PathBasename,
    PathStem,
    PathExt,
    PathIsAbs,
    PathNormalize,
    OsArgs,
    OsExec,
    OsExecCapture,
    OsEnvGet,
    OsCwd,
    OsTempDir,
    OsPid,
    OsExit,
    MapNew,
    MapWithCapacity,
    MapSet,
    MapHas,
    MapGet,
    MapGetClone,
    MapRemove,
    MapClear,
    MapLen,
    MapIsEmpty,
    MapKeys,
    MapValues,
    MapEach,
    MapUpdate,
    PoolNew,
    PoolWithCapacity,
    PoolInsert,
    PoolRemove,
    PoolContains,
    PoolGet,
    PoolGetClone,
    PoolSet,
    PoolLen,
    PoolIsEmpty,
    PoolHandles,
    PoolClear,
    ArenaNew,
    ArenaWithCapacity,
    ArenaFixed,
    ArenaAlloc,
    ArenaTryAlloc,
    ArenaGet,
    ArenaGetClone,
    ArenaSet,
    ArenaContains,
    ArenaAllocSlice,
    ArenaTryAllocSlice,
    ArenaAllocRepeat,
    ArenaTryAllocRepeat,
    ArenaSlice,
    ArenaSliceLen,
    ArenaSliceGet,
    ArenaSliceGetClone,
    ArenaSliceSet,
    ArenaAllocStr,
    ArenaTryAllocStr,
    ArenaConcatStr,
    ArenaStr,
    ArenaMark,
    ArenaRewind,
    ArenaScope,
    ArenaReset,
    ArenaClear,
    ArenaBytesUsed,
    ArenaBytesAllocated,
    ArenaChunkCount,
    MutexNew,
    MutexWith,
    MutexTryWith,
    MutexGet,
    MutexGetClone,
    MutexSet,
    MutexReplace,
    ThreadJoin,
    ThreadCpuCount,
    ChanNew,
    ChanUnbounded,
    ChanSend,
    ChanRecv,
    ChanClose,
    WgNew,
    WgAdd,
    WgDone,
    WgWait,
    Debug,
    Echo,
    Display,
    NumCast,
    BitAnd,
    BitOr,
    BitXor,
    BitNot,
    BitShl,
    BitShr,
    Assert,
    AssertEq,
    AssertNe,
    OptionIsSome,
    OptionIsNone,
    OptionTake,
    OptionUnwrapOr,
    OptionMap,
    OptionAndThen,
    OptionOrElse,
    OptionUnwrapOrElse,
    OptionOkOr,
    OptionOkOrElse,
    ResultIsOk,
    ResultIsErr,
    ResultUnwrapOr,
    ResultOk,
    ResultErr,
    ResultMap,
    ResultMapErr,
    ResultAndThen,
    ResultUnwrapOrElse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    Copy,
    Move,
    Ref,
}

#[derive(Debug, Clone)]
pub struct TypedSpawnCapture {
    pub outer_id: VarId,
    pub inner_id: VarId,
    pub name: String,
    pub ty: Type,
    pub outer_mode: ParamMode,
    pub capture_mode: CaptureMode,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosureCaptureMode {
    Ref,
    Mut,
    Move,
}

#[derive(Debug, Clone)]
pub struct TypedClosureCapture {
    pub outer_id: VarId,
    pub inner_id: VarId,
    pub name: String,
    pub ty: Type,
    pub outer_mode: ParamMode,
    pub capture_mode: ClosureCaptureMode,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypedOwnedClosureCapture {
    pub outer_id: VarId,
    pub inner_id: VarId,
    pub name: String,
    pub ty: Type,
    pub outer_mode: ParamMode,
    pub capture_mode: CaptureMode,
    pub mutable: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Callee {
    User { name: String, type_args: Vec<Type> },
    Builtin { kind: BuiltinFn, type_args: Vec<Type> },
    ClosureVar { id: VarId, name: String, mode: ParamMode },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgPassMode {
    Move,
    BorrowRef,
    BorrowMut,
    TempBorrow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewCoercion {
    None,
    StrToView,
    VecToSlice,
    ArrToSlice(usize),
}

#[derive(Debug, Clone)]
pub struct TypedCallArg {
    pub expr: TypedExpr,
    pub pass_mode: ArgPassMode,
    pub deref_box: bool,
    pub view_coercion: ViewCoercion,
    pub param_mode: ParamMode,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypedParam {
    pub id: VarId,
    pub name: String,
    pub mode: ParamMode,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypedFn {
    pub is_pub: bool,
    pub name: String,
    pub type_params: Vec<String>,
    pub params: Vec<TypedParam>,
    pub ret_type: Type,
    pub body: TypedBlock,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypedTest {
    pub name: String,
    pub is_root: bool,
    pub func: TypedFn,
}

#[derive(Debug, Clone)]
pub struct TypedModule {
    pub env: TypeEnv,
    pub functions: Vec<TypedFn>,
    pub tests: Vec<TypedTest>,
}

#[derive(Debug, Clone)]
pub struct TypedBlock {
    pub stmts: Vec<TypedStmt>,
    pub tail: Option<Box<TypedExpr>>,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexKind {
    Vec,
    Array(usize),
    Slice,
    Map,
    Pool,
    Arena,
    StringByte,
    StrViewByte,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForIterKind {
    Vec,
    Array(usize),
    Slice,
    Pool,
}

#[derive(Debug, Clone)]
pub enum TypedPlaceStep {
    Field {
        field_idx: usize,
        field_name: String,
        field_ty: Type,
    },
    Index {
        index: Box<TypedExpr>,
        index_borrow: Option<ArgPassMode>,
        kind: IndexKind,
        container_ty: Type,
        elem_ty: Type,
    },
}

#[derive(Debug, Clone)]
pub enum TypedStmt {
    Let {
        id: VarId,
        name: String,
        mutable: bool,
        ty: Type,
        value: TypedExpr,
        span: Span,
    },
    Assign {
        target_id: VarId,
        target_name: String,
        root_mode: ParamMode,
        steps: Vec<TypedPlaceStep>,
        value: TypedExpr,
        span: Span,
    },
    While {
        cond: TypedExpr,
        body: TypedBlock,
        span: Span,
    },
    ForRange {
        var_id: VarId,
        var_name: String,
        start: TypedExpr,
        end: TypedExpr,
        inclusive: bool,
        body: TypedBlock,
        span: Span,
    },
    ForVec {
        var_id: VarId,
        var_name: String,
        var_mode: ParamMode,
        elem_ty: Type,
        iter: TypedExpr,
        borrowed: bool,
        iter_kind: ForIterKind,
        iter_var: Option<VarId>,
        body: TypedBlock,
        span: Span,
    },
    Defer {
        expr: TypedExpr,
        span: Span,
    },
    Expr(TypedExpr),
}

#[derive(Debug, Clone)]
pub struct TypedExpr {
    pub kind: TypedExprKind,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryKind {
    Result,
    Option,
}

#[derive(Debug, Clone)]
pub enum TypedExprKind {
    Int(i128),
    Float(f64),
    Bool(bool),
    Nil,
    String(String),
    StrViewLit(String),
    ArrayLit {
        elem_ty: Type,
        elems: Vec<TypedExpr>,
    },
    ArrayRepeat {
        elem_ty: Type,
        value: Box<TypedExpr>,
        len: usize,
    },
    Index {
        target: Box<TypedExpr>,
        index: Box<TypedExpr>,
        index_borrow: Option<ArgPassMode>,
        kind: IndexKind,
    },
    Var {
        id: VarId,
        name: String,
        mode: ParamMode,
    },
    Unary {
        op: UnaryOp,
        expr: Box<TypedExpr>,
    },
    Try {
        expr: Box<TypedExpr>,
        kind: TryKind,
        ret_type: Type,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<TypedExpr>,
        rhs: Box<TypedExpr>,
        lhs_borrow: Option<ArgPassMode>,
        rhs_borrow: Option<ArgPassMode>,
    },
    Call {
        callee: Callee,
        args: Vec<TypedCallArg>,
    },
    FieldAccess {
        target: Box<TypedExpr>,
        field_idx: usize,
        field_name: String,
    },
    Constructor {
        type_name: String,
        type_args: Vec<Type>,
        variant_idx: usize,
        variant_name: String,
        args: Vec<TypedExpr>,
    },
    Case {
        scrutinee: Box<TypedExpr>,
        scrutinee_borrowed: bool,
        scrutinee_var: Option<VarId>,
        arms: Vec<TypedCaseArm>,
    },
    If {
        cond: Box<TypedExpr>,
        then_branch: TypedBlock,
        else_branch: Option<Box<TypedExpr>>,
    },
    Block(TypedBlock),
    Spawn {
        captures: Vec<TypedSpawnCapture>,
        body: TypedBlock,
    },
    Closure {
        captures: Vec<TypedClosureCapture>,
        params: Vec<TypedParam>,
        ret_type: Type,
        body: TypedBlock,
    },
    OwnedClosure {
        captures: Vec<TypedOwnedClosureCapture>,
        params: Vec<TypedParam>,
        ret_type: Type,
        body: TypedBlock,
    },
    OwnedClosureCall {
        callee: Box<TypedExpr>,
        is_place: bool,
        args: Vec<TypedCallArg>,
    },
    ThreadScope {
        body: TypedBlock,
    },
    Break,
    Continue,
    Return(Option<Box<TypedExpr>>),
}

#[derive(Debug, Clone)]
pub struct TypedCaseArm {
    pub pattern: TypedPattern,
    pub body: TypedExpr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypedPattern {
    pub kind: TypedPatternKind,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TypedPatternKind {
    Wildcard,
    Var {
        id: VarId,
        name: String,
        mode: ParamMode,
    },
    Int(i128),
    IntRange {
        start: i128,
        end: i128,
        inclusive: bool,
    },
    Bool(bool),
    Nil,
    Or(Vec<TypedPattern>),
    Constructor {
        type_name: String,
        type_args: Vec<Type>,
        variant_idx: usize,
        variant_name: String,
        args: Vec<TypedPattern>,
        borrowed: bool,
    },
}

pub fn extract_typed_place(expr: &TypedExpr) -> Option<(VarId, String, ParamMode, Vec<usize>)> {
    let mut rev_path = Vec::new();
    let mut cur = expr;
    loop {
        match &cur.kind {
            TypedExprKind::Var { id, name, mode } => {
                rev_path.reverse();
                return Some((*id, name.clone(), *mode, rev_path));
            }
            TypedExprKind::FieldAccess {
                target, field_idx, ..
            } => {
                rev_path.push(*field_idx);
                cur = target;
            }
            TypedExprKind::Index { target, kind, .. } => {
                if matches!(kind, IndexKind::StringByte | IndexKind::StrViewByte) {
                    return None;
                }
                rev_path.clear();
                cur = target;
            }
            _ => return None,
        }
    }
}
