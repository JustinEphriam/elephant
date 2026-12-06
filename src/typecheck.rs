use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::span::{suggest_closest, Diagnostic, Span};
use crate::types::*;

#[derive(Debug, Clone)]
struct FnSig {
    type_params: Vec<String>,
    param_names: Vec<String>,
    params: Vec<(ParamMode, Type)>,
    param_defaults: Vec<Option<Expr>>,
    ret_type: Type,
    builtin: Option<BuiltinFn>,
    require_copy_param: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Cap {
    Eq,
    Hash,
    Clone,
}

impl Cap {
    fn adjective(self) -> &'static str {
        match self {
            Cap::Eq => "comparable with `==`",
            Cap::Hash => "hashable",
            Cap::Clone => "cloneable",
        }
    }
}

#[derive(Debug, Clone)]
struct CapReq {
    cap: Cap,
    span: Span,
    reason: String,
    via: Option<String>,
    hops: Vec<(String, Span)>,
}

#[derive(Debug, Clone)]
struct CallEdge {
    caller: String,
    callee: String,
    inst: Vec<Type>,
    span: Span,
}

#[derive(Debug, Clone)]
struct BindingInfo {
    id: VarId,
    ty: Type,
    mode: ParamMode,
    mutable: bool,
}

struct Unifier {
    next_var: u32,
    bindings: HashMap<u32, Type>,
    int_vars: HashSet<u32>,
    float_vars: HashSet<u32>,
    var_origins: HashMap<u32, (String, Span)>,
}

impl Unifier {
    fn new() -> Self {
        Self {
            next_var: 0,
            bindings: HashMap::new(),
            int_vars: HashSet::new(),
            float_vars: HashSet::new(),
            var_origins: HashMap::new(),
        }
    }

    fn fresh_var(&mut self) -> Type {
        let id = self.next_var;
        self.next_var += 1;
        Type::Var(id)
    }

    fn fresh_var_with_origin(&mut self, desc: impl Into<String>, span: Span) -> Type {
        let id = self.next_var;
        self.next_var += 1;
        self.var_origins.insert(id, (desc.into(), span));
        Type::Var(id)
    }

    fn fresh_int_var(&mut self) -> Type {
        let id = self.next_var;
        self.next_var += 1;
        self.int_vars.insert(id);
        Type::Var(id)
    }

    fn fresh_float_var(&mut self) -> Type {
        let id = self.next_var;
        self.next_var += 1;
        self.float_vars.insert(id);
        Type::Var(id)
    }

    fn is_int_var(&mut self, ty: &Type) -> bool {
        match self.resolve(ty) {
            Type::Var(id) => self.int_vars.contains(&id),
            _ => false,
        }
    }

    fn is_float_var(&mut self, ty: &Type) -> bool {
        match self.resolve(ty) {
            Type::Var(id) => self.float_vars.contains(&id),
            _ => false,
        }
    }

    fn default_numeric_vars(&mut self) {
        let int_ids: Vec<u32> = self.int_vars.iter().copied().collect();
        for id in int_ids {
            if let Type::Var(rid) = self.resolve(&Type::Var(id)) {
                self.bindings.insert(rid, Type::Int);
            }
        }
        let float_ids: Vec<u32> = self.float_vars.iter().copied().collect();
        for id in float_ids {
            if let Type::Var(rid) = self.resolve(&Type::Var(id)) {
                self.bindings.insert(rid, Type::Float);
            }
        }
    }

    fn resolve(&mut self, ty: &Type) -> Type {
        match ty {
            Type::Var(id) => {
                if let Some(bound) = self.bindings.get(id).cloned() {
                    let r = self.resolve(&bound);
                    self.bindings.insert(*id, r.clone());
                    r
                } else {
                    Type::Var(*id)
                }
            }
            Type::Vec(inner) => Type::Vec(Box::new(self.resolve(inner))),
            Type::Slice(inner) => Type::Slice(Box::new(self.resolve(inner))),
            Type::Array(inner, len) => Type::Array(Box::new(self.resolve(inner)), *len),
            Type::Box(inner) => Type::Box(Box::new(self.resolve(inner))),
            Type::Map(k, v) => Type::Map(Box::new(self.resolve(k)), Box::new(self.resolve(v))),
            Type::Pool(inner) => Type::Pool(Box::new(self.resolve(inner))),
            Type::Handle(inner) => Type::Handle(Box::new(self.resolve(inner))),
            Type::ArenaRef(inner) => Type::ArenaRef(Box::new(self.resolve(inner))),
            Type::ArenaSlice(inner) => Type::ArenaSlice(Box::new(self.resolve(inner))),
            Type::Mutex(inner) => Type::Mutex(Box::new(self.resolve(inner))),
            Type::Thread(inner) => Type::Thread(Box::new(self.resolve(inner))),
            Type::Chan(inner) => Type::Chan(Box::new(self.resolve(inner))),
            Type::Fn { params, ret } => Type::Fn {
                params: params
                    .iter()
                    .map(|(m, t)| (*m, self.resolve(t)))
                    .collect(),
                ret: Box::new(self.resolve(ret)),
            },
            Type::OwnedFn { params, ret } => Type::OwnedFn {
                params: params
                    .iter()
                    .map(|(m, t)| (*m, self.resolve(t)))
                    .collect(),
                ret: Box::new(self.resolve(ret)),
            },
            Type::Adt { name, args } => Type::Adt {
                name: name.clone(),
                args: args.iter().map(|a| self.resolve(a)).collect(),
            },
            _ => ty.clone(),
        }
    }

    fn occurs(&mut self, var_id: u32, ty: &Type) -> bool {
        let r = self.resolve(ty);
        match r {
            Type::Var(id) => id == var_id,
            Type::Vec(inner)
            | Type::Slice(inner)
            | Type::Array(inner, _)
            | Type::Box(inner)
            | Type::Pool(inner)
            | Type::Handle(inner)
            | Type::ArenaRef(inner)
            | Type::ArenaSlice(inner)
            | Type::Mutex(inner)
            | Type::Thread(inner)
            | Type::Chan(inner) => {
                self.occurs(var_id, &inner)
            }
            Type::Map(k, v) => self.occurs(var_id, &k) || self.occurs(var_id, &v),
            Type::Fn { params, ret } | Type::OwnedFn { params, ret } => {
                params.iter().any(|(_, t)| self.occurs(var_id, t))
                    || self.occurs(var_id, &ret)
            }
            Type::Adt { args, .. } => args.iter().any(|a| self.occurs(var_id, a)),
            _ => false,
        }
    }

    fn unify(&mut self, a: &Type, b: &Type, span: Span) -> Result<(), Diagnostic> {
        let ra = self.resolve(a);
        let rb = self.resolve(b);
        match (ra, rb) {
            (Type::Never, _) | (_, Type::Never) => Ok(()),
            (Type::Var(x), Type::Var(y)) if x == y => Ok(()),
            (Type::Var(x), Type::Var(y)) => {
                if self.int_vars.contains(&x) && self.float_vars.contains(&y) {
                    return Err(type_mismatch_diag(&Type::Int, &Type::Float, span));
                }
                if self.float_vars.contains(&x) && self.int_vars.contains(&y) {
                    return Err(type_mismatch_diag(&Type::Float, &Type::Int, span));
                }
                if self.int_vars.contains(&x) {
                    self.int_vars.insert(y);
                }
                if self.float_vars.contains(&x) {
                    self.float_vars.insert(y);
                }
                if let Some(origin) = self.var_origins.get(&x).cloned() {
                    self.var_origins.entry(y).or_insert(origin);
                }
                self.bindings.insert(x, Type::Var(y));
                Ok(())
            }
            (Type::Var(x), other) => {
                if self.occurs(x, &other) {
                    return Err(Diagnostic::new(
                        format!("infinite type detected unifying ?t{} with {}", x, other.display()),
                        span,
                    ));
                }
                if self.int_vars.contains(&x) && !other.is_int() {
                    return Err(type_mismatch_diag(&Type::Int, &other, span));
                }
                if self.float_vars.contains(&x) && !other.is_float() {
                    return Err(type_mismatch_diag(&Type::Float, &other, span));
                }
                self.bindings.insert(x, other);
                Ok(())
            }
            (other, Type::Var(y)) => {
                if self.occurs(y, &other) {
                    return Err(Diagnostic::new(
                        format!("infinite type detected unifying {} with ?t{}", other.display(), y),
                        span,
                    ));
                }
                if self.int_vars.contains(&y) && !other.is_int() {
                    return Err(type_mismatch_diag(&other, &Type::Int, span));
                }
                if self.float_vars.contains(&y) && !other.is_float() {
                    return Err(type_mismatch_diag(&other, &Type::Float, span));
                }
                self.bindings.insert(y, other);
                Ok(())
            }
            (Type::Int, Type::Int)
            | (Type::I8, Type::I8)
            | (Type::I16, Type::I16)
            | (Type::I32, Type::I32)
            | (Type::U8, Type::U8)
            | (Type::U16, Type::U16)
            | (Type::U32, Type::U32)
            | (Type::U64, Type::U64)
            | (Type::Float, Type::Float)
            | (Type::F32, Type::F32)
            | (Type::Bool, Type::Bool)
            | (Type::Nil, Type::Nil)
            | (Type::String, Type::String)
            | (Type::StrView, Type::StrView)
            | (Type::Arena, Type::Arena)
            | (Type::ArenaStr, Type::ArenaStr)
            | (Type::ArenaMark, Type::ArenaMark)
            | (Type::WaitGroup, Type::WaitGroup) => Ok(()),
            (Type::Param(p1), Type::Param(p2)) if p1 == p2 => Ok(()),
            (Type::Vec(i1), Type::Vec(i2)) => self.unify(&i1, &i2, span),
            (Type::Slice(i1), Type::Slice(i2)) => self.unify(&i1, &i2, span),
            (Type::Array(e1, n1), Type::Array(e2, n2)) if n1 == n2 => self.unify(&e1, &e2, span),
            (Type::Box(i1), Type::Box(i2)) => self.unify(&i1, &i2, span),
            (Type::Pool(i1), Type::Pool(i2)) => self.unify(&i1, &i2, span),
            (Type::Handle(i1), Type::Handle(i2)) => self.unify(&i1, &i2, span),
            (Type::ArenaRef(i1), Type::ArenaRef(i2)) => self.unify(&i1, &i2, span),
            (Type::ArenaSlice(i1), Type::ArenaSlice(i2)) => self.unify(&i1, &i2, span),
            (Type::Mutex(i1), Type::Mutex(i2)) => self.unify(&i1, &i2, span),
            (Type::Thread(i1), Type::Thread(i2)) => self.unify(&i1, &i2, span),
            (Type::Chan(i1), Type::Chan(i2)) => self.unify(&i1, &i2, span),
            (Type::Map(k1, v1), Type::Map(k2, v2)) => {
                self.unify(&k1, &k2, span)?;
                self.unify(&v1, &v2, span)
            }
            (
                Type::Fn {
                    params: p1,
                    ret: r1,
                },
                Type::Fn {
                    params: p2,
                    ret: r2,
                },
            ) if p1.len() == p2.len()
                && p1.iter().zip(p2.iter()).all(|((m1, _), (m2, _))| m1 == m2) =>
            {
                for ((_, t1), (_, t2)) in p1.iter().zip(p2.iter()) {
                    self.unify(t1, t2, span)?;
                }
                self.unify(&r1, &r2, span)
            }
            (
                Type::OwnedFn {
                    params: p1,
                    ret: r1,
                },
                Type::OwnedFn {
                    params: p2,
                    ret: r2,
                },
            ) if p1.len() == p2.len()
                && p1.iter().zip(p2.iter()).all(|((m1, _), (m2, _))| m1 == m2) =>
            {
                for ((_, t1), (_, t2)) in p1.iter().zip(p2.iter()) {
                    self.unify(t1, t2, span)?;
                }
                self.unify(&r1, &r2, span)
            }
            (
                Type::Adt { name: n1, args: a1 },
                Type::Adt { name: n2, args: a2 },
            ) if n1 == n2 && a1.len() == a2.len() => {
                for (x, y) in a1.iter().zip(a2.iter()) {
                    self.unify(x, y, span)?;
                }
                Ok(())
            }
            (x, y) => Err(type_mismatch_diag(&x, &y, span)),
        }
    }
}

fn first_unresolved_var(ty: &Type) -> Option<u32> {
    match ty {
        Type::Var(id) => Some(*id),
        Type::Vec(inner)
        | Type::Slice(inner)
        | Type::Array(inner, _)
        | Type::Box(inner)
        | Type::Pool(inner)
        | Type::Handle(inner)
        | Type::ArenaRef(inner)
        | Type::ArenaSlice(inner)
        | Type::Mutex(inner)
        | Type::Thread(inner)
        | Type::Chan(inner) => first_unresolved_var(inner),
        Type::Map(k, v) => first_unresolved_var(k).or_else(|| first_unresolved_var(v)),
        Type::Fn { params, ret } | Type::OwnedFn { params, ret } => params
            .iter()
            .find_map(|(_, t)| first_unresolved_var(t))
            .or_else(|| first_unresolved_var(ret)),
        Type::Adt { args, .. } => args.iter().find_map(first_unresolved_var),
        _ => None,
    }
}

fn ty_contains(ty: &Type, pred: &dyn Fn(&Type) -> bool) -> bool {
    if pred(ty) {
        return true;
    }
    match ty {
        Type::Vec(inner)
        | Type::Slice(inner)
        | Type::Array(inner, _)
        | Type::Box(inner)
        | Type::Pool(inner)
        | Type::Handle(inner)
        | Type::ArenaRef(inner)
        | Type::ArenaSlice(inner)
        | Type::Mutex(inner)
        | Type::Thread(inner)
        | Type::Chan(inner) => ty_contains(inner, pred),
        Type::Map(k, v) => ty_contains(k, pred) || ty_contains(v, pred),
        Type::Fn { params, ret } | Type::OwnedFn { params, ret } => {
            params.iter().any(|(_, t)| ty_contains(t, pred)) || ty_contains(ret, pred)
        }
        Type::Adt { args, .. } => args.iter().any(|a| ty_contains(a, pred)),
        _ => false,
    }
}

fn numeric_cast_name(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Int => Some("int"),
        Type::I8 => Some("i8"),
        Type::I16 => Some("i16"),
        Type::I32 => Some("i32"),
        Type::U8 => Some("u8"),
        Type::U16 => Some("u16"),
        Type::U32 => Some("u32"),
        Type::U64 => Some("u64"),
        Type::Float => Some("float"),
        Type::F32 => Some("f32"),
        _ => None,
    }
}

fn type_mismatch_diag(expected: &Type, found: &Type, span: Span) -> Diagnostic {
    let mut diag = Diagnostic::new(
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.display(),
            found.display()
        ),
        span,
    );
    if expected.is_numeric() && found.is_numeric() {
        if let Some(cast) = numeric_cast_name(expected) {
            return diag.with_help(format!(
                "Elephant has no implicit numeric conversions; convert explicitly with `{}(...)`",
                cast
            ));
        }
    }
    match (expected, found) {
        (Type::String, Type::StrView) => {
            diag = diag.with_help("convert the `StrView` to an owned `String` with `str.to_string(...)`");
        }
        (Type::StrView, Type::String) => {
            diag = diag.with_help("borrow the `String` as a `StrView` with `str.as_view(&...)`");
        }
        (Type::Vec(e1), Type::Slice(e2)) if e1 == e2 => {
            diag = diag.with_help("copy the `Slice` into an owned `Vec` with `slice.to_vec(...)`");
        }
        (Type::Slice(e1), Type::Vec(e2)) if e1 == e2 => {
            diag = diag.with_help("borrow the `Vec` as a `Slice` with `vec.as_slice(&...)`");
        }
        (Type::String, other) if other.is_numeric() || matches!(other, Type::Bool) => {
            diag = diag.with_help(
                "format values as `String` using string interpolation `\"${...}\"` or `str.from_int(...)`",
            );
        }
        (Type::Adt { name, args }, other)
            if name == "Option" && args.len() == 1 && &args[0] == other =>
        {
            diag = diag.with_help("wrap the value in `Some(...)`");
        }
        (other, Type::Adt { name, args })
            if name == "Option" && args.len() == 1 && &args[0] == other =>
        {
            diag = diag.with_help("unwrap the `Option` using `case`, `let Some(...) else`, or `?`");
        }
        (Type::Adt { name, args }, other)
            if name == "Result" && args.len() == 2 && &args[0] == other =>
        {
            diag = diag.with_help("wrap the value in `Ok(...)`");
        }
        (other, Type::Adt { name, args })
            if name == "Result" && args.len() == 2 && &args[0] == other =>
        {
            diag = diag.with_help("handle the `Result` using `case`, `let Ok(...) else`, or `?`");
        }
        (Type::Nil, other) if *other != Type::Nil => {
            diag = diag.with_help("end the expression with `;` or assign it to `_` if `Nil` is expected");
        }
        _ => {}
    }
    diag
}

fn cap_help(ty: &Type, cap: Cap) -> &'static str {
    match cap {
        Cap::Hash => {
            if ty_contains(ty, &|t| matches!(t, Type::Float | Type::F32)) {
                "floating-point types are not hashable because `NaN != NaN`; use integer keys or format into a `String`"
            } else if ty_contains(ty, &|t| matches!(t, Type::StrView)) {
                "`StrView` is a borrowed view and cannot be a `Map` key; convert with `str.to_string(...)`"
            } else {
                "`Map` keys must be integers, `Bool`, `String`, or ADTs/records of hashable fields"
            }
        }
        Cap::Eq => "`==` / `!=` supports primitives, `String`, `StrView`, `Vec`, `Option`, `Result`, and comparable ADTs",
        Cap::Clone => "`Thread` and `Arena` values represent unique runtime resources and cannot be cloned",
    }
}

pub fn typecheck_module(module: &Module) -> Result<TypedModule, Diagnostic> {
    let mut env = TypeEnv::new();

    for td in &module.types {
        if env.types.contains_key(&td.name)
            || matches!(
                td.name.as_str(),
                "Int"
                    | "I8"
                    | "I16"
                    | "I32"
                    | "I64"
                    | "U8"
                    | "Byte"
                    | "U16"
                    | "U32"
                    | "U64"
                    | "Float"
                    | "F32"
                    | "F64"
                    | "Bool"
                    | "Nil"
                    | "String"
                    | "StrView"
                    | "Vec"
                    | "Slice"
                    | "Box"
                    | "Map"
                    | "Thread"
                    | "Chan"
                    | "Arena"
                    | "ArenaRef"
                    | "ArenaSlice"
                    | "ArenaStr"
                    | "ArenaMark"
                    | "WaitGroup"
                    | "Fn"
            )
        {
            return Err(Diagnostic::new(
                format!("type `{}` is already defined", td.name),
                td.span,
            ));
        }
        let mut seen_params = HashSet::new();
        for p in &td.type_params {
            if !seen_params.insert(p.clone()) {
                return Err(Diagnostic::new(
                    format!("duplicate type parameter `{}` in type `{}`", p, td.name),
                    td.span,
                ));
            }
        }
        env.types.insert(
            td.name.clone(),
            TypeSig {
                name: td.name.clone(),
                type_params: td.type_params.clone(),
                variants: Vec::new(),
                span: td.span,
            },
        );
    }

    for td in &module.types {
        for v in &td.variants {
            if env.constructors.contains_key(&v.name) {
                return Err(Diagnostic::new(
                    format!("constructor `{}` is already defined", v.name),
                    v.span,
                ));
            }
            env.constructors
                .insert(v.name.clone(), (td.name.clone(), 0));
        }
    }

    let mut fns: HashMap<String, FnSig> = HashMap::new();
    register_builtins(&mut fns);

    let mut const_defs: HashMap<String, &ConstDef> = HashMap::new();
    for c in &module.consts {
        if const_defs.contains_key(&c.name)
            || env.constructors.contains_key(&c.name)
            || fns.contains_key(&c.name)
            || matches!(
                c.name.as_str(),
                "Int"
                    | "I8"
                    | "I16"
                    | "I32"
                    | "I64"
                    | "U8"
                    | "Byte"
                    | "U16"
                    | "U32"
                    | "U64"
                    | "Float"
                    | "F32"
                    | "F64"
                    | "Bool"
                    | "Nil"
                    | "String"
                    | "StrView"
                    | "Vec"
                    | "Slice"
                    | "Box"
                    | "Map"
                    | "Thread"
                    | "Chan"
                    | "Arena"
                    | "ArenaRef"
                    | "ArenaSlice"
                    | "ArenaStr"
                    | "ArenaMark"
                    | "WaitGroup"
                    | "Fn"
            )
        {
            return Err(Diagnostic::new(
                format!("constant `{}` collides with an existing definition", c.name),
                c.span,
            ));
        }
        const_defs.insert(c.name.clone(), c);
    }

    let mut consts: HashMap<String, (Type, ConstVal)> = HashMap::new();
    let mut visiting_consts: HashSet<String> = HashSet::new();
    for c in &module.consts {
        eval_const_by_name(&c.name, &const_defs, &env, &mut visiting_consts, &mut consts)?;
    }

    for td in &module.types {
        let param_set: HashSet<String> = td.type_params.iter().cloned().collect();
        let mut variants = Vec::new();
        for v in &td.variants {
            let mut field_names = Vec::new();
            let mut fields = Vec::new();
            let mut seen_fields = HashSet::new();
            for f in &v.fields {
                if let Some(fnm) = &f.name {
                    if !seen_fields.insert(fnm.clone()) {
                        return Err(Diagnostic::new(
                            format!("duplicate field `{}` in variant `{}`", fnm, v.name),
                            f.span,
                        ));
                    }
                }
                field_names.push(f.name.clone());
                let field_ty = resolve_type_expr(&f.ty, &env, &consts, &param_set)?;
                if field_ty.contains_view() {
                    return Err(Diagnostic::new(
                        format!(
                            "view type `{}` cannot be stored in a type field",
                            field_ty.display()
                        ),
                        f.span,
                    ));
                }
                fields.push(field_ty);
            }
            let vidx = variants.len();
            env.constructors.insert(v.name.clone(), (td.name.clone(), vidx));
            variants.push(VariantSig {
                name: v.name.clone(),
                field_names,
                fields,
                span: v.span,
            });
        }
        if let Some(sig) = env.types.get_mut(&td.name) {
            sig.variants = variants;
        }
    }

    env.check_no_direct_cycles()?;

    for td in &module.types {
        if let Some(sig) = env.types.get(&td.name) {
            for v in &sig.variants {
                for f in &v.fields {
                    check_no_chan_of_thread(f, &env, v.span)?;
                }
            }
        }
    }

    for f in &module.functions {
        if fns.contains_key(&f.name) {
            return Err(Diagnostic::new(
                format!("function `{}` is already defined", f.name),
                f.span,
            ));
        }
        let mut type_params = Vec::new();
        let mut type_param_set = HashSet::new();
        for p in &f.params {
            collect_type_params(&p.ty, &mut type_params, &mut type_param_set);
        }
        if let Some(ret) = &f.ret_type {
            collect_type_params(ret, &mut type_params, &mut type_param_set);
        }

        let mut params = Vec::new();
        let mut param_names = Vec::new();
        let mut param_defaults = Vec::new();
        let mut seen_default = false;
        for p in &f.params {
            let ty = resolve_type_expr(&p.ty, &env, &consts, &type_param_set)?;
            if p.mode != ParamMode::Owned && ty.is_second_class() {
                return Err(Diagnostic::new(
                    format!(
                        "second-class type `{}` is already a borrow; pass it by value without `&` or `mut`",
                        ty.display()
                    ),
                    p.span,
                ));
            }
            check_no_chan_of_thread(&ty, &env, p.span)?;
            if let Some(_) = &p.default {
                if p.mode == ParamMode::Mut {
                    return Err(Diagnostic::new(
                        format!("mutable `mut` parameter `{}` cannot have a default value", p.name),
                        p.span,
                    ));
                }
                seen_default = true;
            } else if seen_default {
                return Err(Diagnostic::new(
                    format!(
                        "required parameter `{}` cannot follow a parameter with a default value",
                        p.name
                    ),
                    p.span,
                ));
            }
            params.push((p.mode, ty));
            param_names.push(p.name.clone());
            param_defaults.push(p.default.clone());
        }
        let ret_type = match &f.ret_type {
            Some(rt) => {
                let ty = resolve_type_expr(rt, &env, &consts, &type_param_set)?;
                if ty.contains_view() {
                    return Err(Diagnostic::new(
                        format!(
                            "cannot return second-class view type `{}` from a function",
                            ty.display()
                        ),
                        rt.span,
                    ));
                }
                check_no_chan_of_thread(&ty, &env, rt.span)?;
                ty
            }
            None => Type::Nil,
        };
        fns.insert(
            f.name.clone(),
            FnSig {
                type_params,
                param_names,
                params,
                param_defaults,
                ret_type,
                builtin: None,
                require_copy_param: None,
            },
        );
    }

    let mut checker = Checker {
        env: &env,
        fns: &fns,
        consts: &consts,
        unifier: Unifier::new(),
        next_var_id: 1,
        scopes: Vec::new(),
        current_ret_type: Type::Nil,
        copy_checks: Vec::new(),
        map_key_checks: Vec::new(),
        eq_checks: Vec::new(),
        clone_checks: Vec::new(),
        current_fn: String::new(),
        cap_reqs: HashMap::new(),
        pending_calls: Vec::new(),
        call_edges: Vec::new(),
        chan_elem_checks: Vec::new(),
        mutex_elem_checks: Vec::new(),
        arena_elem_checks: Vec::new(),
        scope_escape_checks: Vec::new(),
        no_view_checks: Vec::new(),
        int_lit_checks: Vec::new(),
        int_op_checks: Vec::new(),
        num_op_checks: Vec::new(),
        neg_checks: Vec::new(),
        num_cast_checks: Vec::new(),
        loop_depth: 0,
        in_defer: false,
        thread_scope_depth: None,
        spawn_frames: Vec::new(),
        closure_frames: Vec::new(),
        owned_closure_frames: Vec::new(),
        non_clonable_fn_vars: HashSet::new(),
        allow_once_closure_move: false,
        str_lit_vars: HashSet::new(),
    };

    let mut typed_fns = Vec::new();
    for f in &module.functions {
        let typed = checker.check_function(f)?;
        typed_fns.push(typed);
    }

    let mut typed_tests = Vec::with_capacity(module.tests.len());
    for (idx, t) in module.tests.iter().enumerate() {
        let syn_fn = FnDef {
            is_pub: false,
            name: format!("__el_test_{}", idx),
            params: Vec::new(),
            ret_type: None,
            body: t.body.clone(),
            span: t.span,
        };
        let typed = checker.check_fn_with_sig(
            &syn_fn,
            FnSig {
                type_params: Vec::new(),
                param_names: Vec::new(),
                params: Vec::new(),
                param_defaults: Vec::new(),
                ret_type: Type::Nil,
                builtin: None,
                require_copy_param: None,
            },
        )?;
        typed_tests.push(TypedTest {
            name: t.name.clone(),
            is_root: t.is_root,
            func: typed,
        });
    }

    checker.check_capabilities()?;

    Ok(TypedModule {
        env,
        functions: typed_fns,
        tests: typed_tests,
    })
}

fn collect_params(ty: &Type, out: &mut Vec<String>) {
    match ty {
        Type::Param(p) => {
            if !out.contains(p) {
                out.push(p.clone());
            }
        }
        Type::Vec(inner)
        | Type::Slice(inner)
        | Type::Array(inner, _)
        | Type::Box(inner)
        | Type::Pool(inner)
        | Type::Handle(inner)
        | Type::ArenaRef(inner)
        | Type::ArenaSlice(inner)
        | Type::Mutex(inner)
        | Type::Thread(inner)
        | Type::Chan(inner) => collect_params(inner, out),
        Type::Map(k, v) => {
            collect_params(k, out);
            collect_params(v, out);
        }
        Type::Fn { params, ret } | Type::OwnedFn { params, ret } => {
            for (_, t) in params {
                collect_params(t, out);
            }
            collect_params(ret, out);
        }
        Type::Adt { args, .. } => {
            for a in args {
                collect_params(a, out);
            }
        }
        _ => {}
    }
}

fn collect_type_params(te: &TypeExpr, out: &mut Vec<String>, seen: &mut HashSet<String>) {
    if te.array_len.is_none() && te.fn_sig.is_none() {
        let first = te.name.as_bytes().first().copied().unwrap_or(b'A');
        if first.is_ascii_lowercase() && te.args.is_empty() && te.name != "Nil" {
            if seen.insert(te.name.clone()) {
                out.push(te.name.clone());
            }
        }
    }
    for a in &te.args {
        collect_type_params(a, out, seen);
    }
    if let Some((fparams, fret)) = &te.fn_sig {
        for (_, pty) in fparams {
            collect_type_params(pty, out, seen);
        }
        collect_type_params(fret, out, seen);
    }
}

fn resolve_array_len(
    len: &ArrayLen,
    consts: &HashMap<String, (Type, ConstVal)>,
    fallback_span: Span,
) -> Result<usize, Diagnostic> {
    match len {
        ArrayLen::Int(n) => {
            if *n == 0 {
                return Err(Diagnostic::new(
                    "fixed-size array length must be at least 1",
                    fallback_span,
                ));
            }
            Ok(*n)
        }
        ArrayLen::Const { module, name, span } => {
            if let Some(pkg) = module {
                return Err(Diagnostic::new(
                    format!("unknown package `{}` for constant `{}`", pkg, name),
                    *span,
                ));
            }
            let Some((_, val)) = consts.get(name) else {
                return Err(Diagnostic::new(
                    format!("unknown constant `{}` in array length", name),
                    *span,
                ));
            };
            let ConstVal::Int(n, _) = val else {
                return Err(Diagnostic::new(
                    format!("array length constant `{}` must have type `Int`", name),
                    *span,
                ));
            };
            if *n < 1 {
                return Err(Diagnostic::new(
                    format!("array length constant `{}` must be at least 1", name),
                    *span,
                ));
            }
            Ok(*n as usize)
        }
    }
}

fn resolve_type_expr(
    te: &TypeExpr,
    env: &TypeEnv,
    consts: &HashMap<String, (Type, ConstVal)>,
    allowed_params: &HashSet<String>,
) -> Result<Type, Diagnostic> {
    if let Some(alen) = &te.array_len {
        let elem = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
        if elem.contains_view() {
            return Err(Diagnostic::new(
                format!(
                    "view type `{}` cannot be stored inside fixed-size array",
                    elem.display()
                ),
                te.args[0].span,
            ));
        }
        let n = resolve_array_len(alen, consts, te.span)?;
        return Ok(Type::Array(Box::new(elem), n));
    }
    if let Some((fparams, fret)) = &te.fn_sig {
        let mut params = Vec::with_capacity(fparams.len());
        for (mode, pte) in fparams {
            let pty = resolve_type_expr(pte, env, consts, allowed_params)?;
            if *mode != ParamMode::Owned && pty.is_second_class() {
                return Err(Diagnostic::new(
                    format!(
                        "second-class type `{}` is already a borrow; pass it by value without `&` or `mut`",
                        pty.display()
                    ),
                    pte.span,
                ));
            }
            params.push((*mode, pty));
        }
        let ret = resolve_type_expr(fret, env, consts, allowed_params)?;
        if ret.contains_second_class() {
            return Err(Diagnostic::new(
                format!(
                    "cannot return second-class type `{}` from a closure",
                    ret.display()
                ),
                fret.span,
            ));
        }
        if te.name == "__OwnedFn" {
            return Ok(Type::OwnedFn {
                params,
                ret: Box::new(ret),
            });
        }
        return Ok(Type::Fn {
            params,
            ret: Box::new(ret),
        });
    }
    if let Some(pkg) = &te.module {
        return Err(Diagnostic::new(
            format!("unknown package `{}` for type `{}`", pkg, te.name),
            te.span,
        ));
    }
    let first = te.name.as_bytes().first().copied().unwrap_or(b'A');
    if first.is_ascii_lowercase() {
        if !te.args.is_empty() {
            return Err(Diagnostic::new(
                format!("type parameter `{}` cannot take type arguments", te.name),
                te.span,
            ));
        }
        if allowed_params.contains(&te.name) {
            return Ok(Type::Param(te.name.clone()));
        }
        return Err(Diagnostic::new(
            format!("unknown type parameter `{}`", te.name),
            te.span,
        ));
    }

    match te.name.as_str() {
        "Int" | "I64" => expect_arity(te, 0).map(|_| Type::Int),
        "I8" => expect_arity(te, 0).map(|_| Type::I8),
        "I16" => expect_arity(te, 0).map(|_| Type::I16),
        "I32" => expect_arity(te, 0).map(|_| Type::I32),
        "U8" | "Byte" => expect_arity(te, 0).map(|_| Type::U8),
        "U16" => expect_arity(te, 0).map(|_| Type::U16),
        "U32" => expect_arity(te, 0).map(|_| Type::U32),
        "U64" => expect_arity(te, 0).map(|_| Type::U64),
        "Float" | "F64" => expect_arity(te, 0).map(|_| Type::Float),
        "F32" => expect_arity(te, 0).map(|_| Type::F32),
        "Bool" => expect_arity(te, 0).map(|_| Type::Bool),
        "Nil" => expect_arity(te, 0).map(|_| Type::Nil),
        "String" => expect_arity(te, 0).map(|_| Type::String),
        "StrView" => expect_arity(te, 0).map(|_| Type::StrView),
        "Arena" => expect_arity(te, 0).map(|_| Type::Arena),
        "ArenaStr" => expect_arity(te, 0).map(|_| Type::ArenaStr),
        "ArenaMark" => expect_arity(te, 0).map(|_| Type::ArenaMark),
        "WaitGroup" => expect_arity(te, 0).map(|_| Type::WaitGroup),
        "Slice" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            if inner.contains_view() {
                return Err(Diagnostic::new(
                    "cannot nest a view type inside `Slice`",
                    te.args[0].span,
                ));
            }
            Ok(Type::Slice(Box::new(inner)))
        }
        "Vec" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "Vec", te.args[0].span)?;
            Ok(Type::Vec(Box::new(inner)))
        }
        "Box" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "Box", te.args[0].span)?;
            Ok(Type::Box(Box::new(inner)))
        }
        "Pool" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "Pool", te.args[0].span)?;
            Ok(Type::Pool(Box::new(inner)))
        }
        "Handle" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "Handle", te.args[0].span)?;
            Ok(Type::Handle(Box::new(inner)))
        }
        "ArenaRef" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "ArenaRef", te.args[0].span)?;
            Ok(Type::ArenaRef(Box::new(inner)))
        }
        "ArenaSlice" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "ArenaSlice", te.args[0].span)?;
            Ok(Type::ArenaSlice(Box::new(inner)))
        }
        "Mutex" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "Mutex", te.args[0].span)?;
            Ok(Type::Mutex(Box::new(inner)))
        }
        "Thread" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "Thread", te.args[0].span)?;
            Ok(Type::Thread(Box::new(inner)))
        }
        "Chan" => {
            expect_arity(te, 1)?;
            let inner = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            reject_view_in_container(&inner, "Chan", te.args[0].span)?;
            Ok(Type::Chan(Box::new(inner)))
        }
        "Map" => {
            expect_arity(te, 2)?;
            let key = resolve_type_expr(&te.args[0], env, consts, allowed_params)?;
            let val = resolve_type_expr(&te.args[1], env, consts, allowed_params)?;
            reject_view_in_container(&key, "Map", te.args[0].span)?;
            reject_view_in_container(&val, "Map", te.args[1].span)?;
            if !env.is_hashable_type_allowing_params(&key) {
                return Err(Diagnostic::new(
                    format!(
                        "`Map` key type `{}` is not hashable",
                        key.display()
                    ),
                    te.args[0].span,
                ));
            }
            Ok(Type::Map(Box::new(key), Box::new(val)))
        }
        name => {
            let sig = env.types.get(name).ok_or_else(|| {
                Diagnostic::new(format!("unknown type `{}`", name), te.span)
            })?;
            expect_arity(te, sig.type_params.len())?;
            let mut args = Vec::new();
            for a in &te.args {
                let resolved_arg = resolve_type_expr(a, env, consts, allowed_params)?;
                reject_view_in_container(&resolved_arg, name, a.span)?;
                args.push(resolved_arg);
            }
            Ok(Type::Adt {
                name: name.to_string(),
                args,
            })
        }
    }
}

fn reject_view_in_container(ty: &Type, container: &str, span: Span) -> Result<(), Diagnostic> {
    if ty.contains_view() {
        return Err(Diagnostic::new(
            format!(
                "view type `{}` cannot be stored inside `{}`",
                ty.display(),
                container
            ),
            span,
        ));
    }
    Ok(())
}

fn expect_arity(te: &TypeExpr, expected: usize) -> Result<(), Diagnostic> {
    if te.args.len() != expected {
        return Err(Diagnostic::new(
            format!(
                "type `{}` expects {} type argument(s), found {}",
                te.name,
                expected,
                te.args.len()
            ),
            te.span,
        ));
    }
    Ok(())
}

fn register_builtins(fns: &mut HashMap<String, FnSig>) {
    let a = || Type::Param("a".into());
    let b = || Type::Param("b".into());
    let k = || Type::Param("k".into());
    let v = || Type::Param("v".into());
    let vec_a = || Type::Vec(Box::new(a()));
    let vec_k = || Type::Vec(Box::new(k()));
    let vec_v = || Type::Vec(Box::new(v()));
    let slice_a = || Type::Slice(Box::new(a()));
    let box_a = || Type::Box(Box::new(a()));
    let thread_a = || Type::Thread(Box::new(a()));
    let chan_a = || Type::Chan(Box::new(a()));
    let pool_a = || Type::Pool(Box::new(a()));
    let handle_a = || Type::Handle(Box::new(a()));
    let vec_handle_a = || Type::Vec(Box::new(handle_a()));
    let arena_ref_a = || Type::ArenaRef(Box::new(a()));
    let arena_slice_a = || Type::ArenaSlice(Box::new(a()));
    let mutex_a = || Type::Mutex(Box::new(a()));
    let map_kv = || Type::Map(Box::new(k()), Box::new(v()));
    let opt = |t: Type| Type::Adt {
        name: "Option".into(),
        args: vec![t],
    };
    let res = |ok: Type, err: Type| Type::Adt {
        name: "Result".into(),
        args: vec![ok, err],
    };

    let mut add = |name: &str,
                   type_params: Vec<&str>,
                   params: Vec<(ParamMode, Type)>,
                   ret_type: Type,
                   kind: BuiltinFn,
                   require_copy_param: Option<usize>| {
        fns.insert(
            name.into(),
            FnSig {
                type_params: type_params.into_iter().map(String::from).collect(),
                param_names: Vec::new(),
                params,
                param_defaults: Vec::new(),
                ret_type,
                builtin: Some(kind),
                require_copy_param,
            },
        );
    };

    add("clone", vec!["a"], vec![(ParamMode::Ref, a())], a(), BuiltinFn::Clone, None);
    add(
        "mem.swap",
        vec!["a"],
        vec![(ParamMode::Mut, a()), (ParamMode::Mut, a())],
        Type::Nil,
        BuiltinFn::MemSwap,
        None,
    );
    add(
        "mem.replace",
        vec!["a"],
        vec![(ParamMode::Mut, a()), (ParamMode::Owned, a())],
        a(),
        BuiltinFn::MemReplace,
        None,
    );

    add("vec.new", vec!["a"], vec![], vec_a(), BuiltinFn::VecNew, None);
    add(
        "vec.with_capacity",
        vec!["a"],
        vec![(ParamMode::Owned, Type::Int)],
        vec_a(),
        BuiltinFn::VecWithCapacity,
        None,
    );
    add(
        "vec.push",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a()), (ParamMode::Owned, a())],
        Type::Nil,
        BuiltinFn::VecPush,
        None,
    );
    add(
        "vec.with",
        vec!["a"],
        vec![(ParamMode::Owned, vec_a()), (ParamMode::Owned, a())],
        vec_a(),
        BuiltinFn::VecWith,
        None,
    );
    add(
        "vec.pop",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a())],
        opt(a()),
        BuiltinFn::VecPop,
        None,
    );
    add(
        "vec.len",
        vec!["a"],
        vec![(ParamMode::Ref, vec_a())],
        Type::Int,
        BuiltinFn::VecLen,
        None,
    );
    add(
        "vec.get",
        vec!["a"],
        vec![(ParamMode::Ref, vec_a()), (ParamMode::Owned, Type::Int)],
        opt(a()),
        BuiltinFn::VecGet,
        Some(0),
    );
    add(
        "vec.get_clone",
        vec!["a"],
        vec![(ParamMode::Ref, vec_a()), (ParamMode::Owned, Type::Int)],
        opt(a()),
        BuiltinFn::VecGetClone,
        None,
    );
    add(
        "vec.set",
        vec!["a"],
        vec![
            (ParamMode::Mut, vec_a()),
            (ParamMode::Owned, Type::Int),
            (ParamMode::Owned, a()),
        ],
        Type::Nil,
        BuiltinFn::VecSet,
        None,
    );
    add(
        "vec.clear",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a())],
        Type::Nil,
        BuiltinFn::VecClear,
        None,
    );
    add(
        "vec.reserve",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a()), (ParamMode::Owned, Type::Int)],
        Type::Nil,
        BuiltinFn::VecReserve,
        None,
    );
    add(
        "vec.capacity",
        vec!["a"],
        vec![(ParamMode::Ref, vec_a())],
        Type::Int,
        BuiltinFn::VecCapacity,
        None,
    );
    add(
        "vec.is_empty",
        vec!["a"],
        vec![(ParamMode::Ref, vec_a())],
        Type::Bool,
        BuiltinFn::VecIsEmpty,
        None,
    );
    add(
        "vec.extend_slice",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a()), (ParamMode::Owned, slice_a())],
        Type::Nil,
        BuiltinFn::VecExtendSlice,
        None,
    );
    add(
        "vec.append",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a()), (ParamMode::Owned, vec_a())],
        Type::Nil,
        BuiltinFn::VecAppend,
        None,
    );
    add(
        "vec.reverse",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a())],
        Type::Nil,
        BuiltinFn::VecReverse,
        None,
    );
    add(
        "vec.truncate",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a()), (ParamMode::Owned, Type::Int)],
        Type::Nil,
        BuiltinFn::VecTruncate,
        None,
    );
    add(
        "vec.remove",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a()), (ParamMode::Owned, Type::Int)],
        a(),
        BuiltinFn::VecRemove,
        None,
    );
    add(
        "vec.swap_remove",
        vec!["a"],
        vec![(ParamMode::Mut, vec_a()), (ParamMode::Owned, Type::Int)],
        a(),
        BuiltinFn::VecSwapRemove,
        None,
    );
    add(
        "vec.insert",
        vec!["a"],
        vec![
            (ParamMode::Mut, vec_a()),
            (ParamMode::Owned, Type::Int),
            (ParamMode::Owned, a()),
        ],
        Type::Nil,
        BuiltinFn::VecInsert,
        None,
    );
    add(
        "vec.contains",
        vec!["a"],
        vec![(ParamMode::Owned, slice_a()), (ParamMode::Ref, a())],
        Type::Bool,
        BuiltinFn::VecContains,
        None,
    );
    add(
        "vec.sort_by",
        vec!["a"],
        vec![
            (ParamMode::Mut, vec_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, a()), (ParamMode::Ref, a())],
                    ret: Box::new(Type::Int),
                },
            ),
        ],
        Type::Nil,
        BuiltinFn::VecSortBy,
        None,
    );
    add(
        "vec.each",
        vec!["a"],
        vec![
            (ParamMode::Owned, slice_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, a())],
                    ret: Box::new(Type::Nil),
                },
            ),
        ],
        Type::Nil,
        BuiltinFn::VecEach,
        None,
    );
    add(
        "vec.map",
        vec!["a", "b"],
        vec![
            (ParamMode::Owned, slice_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, a())],
                    ret: Box::new(b()),
                },
            ),
        ],
        Type::Vec(Box::new(b())),
        BuiltinFn::VecMap,
        None,
    );
    add(
        "vec.filter",
        vec!["a"],
        vec![
            (ParamMode::Owned, slice_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, a())],
                    ret: Box::new(Type::Bool),
                },
            ),
        ],
        vec_a(),
        BuiltinFn::VecFilter,
        None,
    );
    add(
        "vec.fold",
        vec!["a", "b"],
        vec![
            (ParamMode::Owned, slice_a()),
            (ParamMode::Owned, b()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, b()), (ParamMode::Ref, a())],
                    ret: Box::new(b()),
                },
            ),
        ],
        b(),
        BuiltinFn::VecFold,
        None,
    );
    add(
        "vec.any",
        vec!["a"],
        vec![
            (ParamMode::Owned, slice_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, a())],
                    ret: Box::new(Type::Bool),
                },
            ),
        ],
        Type::Bool,
        BuiltinFn::VecAny,
        None,
    );
    add(
        "vec.all",
        vec!["a"],
        vec![
            (ParamMode::Owned, slice_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, a())],
                    ret: Box::new(Type::Bool),
                },
            ),
        ],
        Type::Bool,
        BuiltinFn::VecAll,
        None,
    );
    add(
        "vec.find",
        vec!["a"],
        vec![
            (ParamMode::Owned, slice_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, a())],
                    ret: Box::new(Type::Bool),
                },
            ),
        ],
        opt(a()),
        BuiltinFn::VecFind,
        None,
    );
    add(
        "vec.find_index",
        vec!["a"],
        vec![
            (ParamMode::Owned, slice_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, a())],
                    ret: Box::new(Type::Bool),
                },
            ),
        ],
        opt(Type::Int),
        BuiltinFn::VecFindIndex,
        None,
    );
    add(
        "vec.as_slice",
        vec!["a"],
        vec![(ParamMode::Ref, vec_a())],
        slice_a(),
        BuiltinFn::VecAsSlice,
        None,
    );
    add(
        "vec.slice",
        vec!["a"],
        vec![
            (ParamMode::Ref, vec_a()),
            (ParamMode::Owned, Type::Int),
            (ParamMode::Owned, Type::Int),
        ],
        slice_a(),
        BuiltinFn::VecSlice,
        None,
    );

    add(
        "slice.len",
        vec!["a"],
        vec![(ParamMode::Owned, slice_a())],
        Type::Int,
        BuiltinFn::SliceLen,
        None,
    );
    add(
        "slice.is_empty",
        vec!["a"],
        vec![(ParamMode::Owned, slice_a())],
        Type::Bool,
        BuiltinFn::SliceIsEmpty,
        None,
    );
    add(
        "slice.sub",
        vec!["a"],
        vec![
            (ParamMode::Owned, slice_a()),
            (ParamMode::Owned, Type::Int),
            (ParamMode::Owned, Type::Int),
        ],
        slice_a(),
        BuiltinFn::SliceSub,
        None,
    );
    add(
        "slice.get",
        vec!["a"],
        vec![(ParamMode::Owned, slice_a()), (ParamMode::Owned, Type::Int)],
        opt(a()),
        BuiltinFn::SliceGet,
        Some(0),
    );
    add(
        "slice.get_clone",
        vec!["a"],
        vec![(ParamMode::Owned, slice_a()), (ParamMode::Owned, Type::Int)],
        opt(a()),
        BuiltinFn::SliceGetClone,
        None,
    );
    add(
        "slice.to_vec",
        vec!["a"],
        vec![(ParamMode::Owned, slice_a())],
        vec_a(),
        BuiltinFn::SliceToVec,
        None,
    );

    add(
        "box.new",
        vec!["a"],
        vec![(ParamMode::Owned, a())],
        box_a(),
        BuiltinFn::BoxNew,
        None,
    );
    add(
        "box.unbox",
        vec!["a"],
        vec![(ParamMode::Owned, box_a())],
        a(),
        BuiltinFn::BoxUnbox,
        None,
    );

    add("str.len", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::Int, BuiltinFn::StrLen, None);
    add("str.is_empty", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::Bool, BuiltinFn::StrIsEmpty, None);
    add(
        "str.concat",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::String,
        BuiltinFn::StrConcat,
        None,
    );
    add(
        "str.eq",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::Bool,
        BuiltinFn::StrEq,
        None,
    );
    add(
        "str.starts_with",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::Bool,
        BuiltinFn::StrStartsWith,
        None,
    );
    add(
        "str.ends_with",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::Bool,
        BuiltinFn::StrEndsWith,
        None,
    );
    add(
        "str.push",
        vec![],
        vec![(ParamMode::Mut, Type::String), (ParamMode::Owned, Type::StrView)],
        Type::Nil,
        BuiltinFn::StrPush,
        None,
    );
    add(
        "str.byte_at",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::Int)],
        opt(Type::Int),
        BuiltinFn::StrByteAt,
        None,
    );
    add(
        "str.push_byte",
        vec![],
        vec![(ParamMode::Mut, Type::String), (ParamMode::Owned, Type::Int)],
        Type::Nil,
        BuiltinFn::StrPushByte,
        None,
    );
    add(
        "str.count_byte",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::Int)],
        Type::Int,
        BuiltinFn::StrCountByte,
        None,
    );
    add(
        "str.find_byte",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::Int),
            (ParamMode::Owned, Type::Int),
        ],
        opt(Type::Int),
        BuiltinFn::StrFindByte,
        None,
    );
    add(
        "str.find_sub",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::Int),
        ],
        opt(Type::Int),
        BuiltinFn::StrFindSub,
        None,
    );
    add(
        "str.rfind_byte",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::Int)],
        opt(Type::Int),
        BuiltinFn::StrRfindByte,
        None,
    );
    add(
        "str.rfind_sub",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::StrView),
        ],
        opt(Type::Int),
        BuiltinFn::StrRfindSub,
        None,
    );
    add(
        "str.to_lower",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::String,
        BuiltinFn::StrToLower,
        None,
    );
    add(
        "str.to_upper",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::String,
        BuiltinFn::StrToUpper,
        None,
    );
    add(
        "str.contains",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::Bool,
        BuiltinFn::StrContains,
        None,
    );
    add(
        "str.replace",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::StrView),
        ],
        Type::String,
        BuiltinFn::StrReplace,
        None,
    );
    add(
        "str.trim_start",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::StrView,
        BuiltinFn::StrTrimStart,
        None,
    );
    add(
        "str.trim_end",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::StrView,
        BuiltinFn::StrTrimEnd,
        None,
    );
    add(
        "str.strip_prefix",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::StrView,
        BuiltinFn::StrStripPrefix,
        None,
    );
    add(
        "str.strip_suffix",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::StrView,
        BuiltinFn::StrStripSuffix,
        None,
    );
    add(
        "str.repeat",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::Int)],
        Type::String,
        BuiltinFn::StrRepeat,
        None,
    );
    add(
        "str.join",
        vec![],
        vec![
            (ParamMode::Owned, Type::Slice(Box::new(Type::String))),
            (ParamMode::Owned, Type::StrView),
        ],
        Type::String,
        BuiltinFn::StrJoin,
        None,
    );
    add(
        "str.push_int",
        vec![],
        vec![(ParamMode::Mut, Type::String), (ParamMode::Owned, Type::Int)],
        Type::Nil,
        BuiltinFn::StrPushInt,
        None,
    );
    add(
        "str.push_u64",
        vec![],
        vec![(ParamMode::Mut, Type::String), (ParamMode::Owned, Type::U64)],
        Type::Nil,
        BuiltinFn::StrPushU64,
        None,
    );
    add(
        "str.push_float",
        vec![],
        vec![(ParamMode::Mut, Type::String), (ParamMode::Owned, Type::Float)],
        Type::Nil,
        BuiltinFn::StrPushFloat,
        None,
    );
    add(
        "str.push_repeat",
        vec![],
        vec![
            (ParamMode::Mut, Type::String),
            (ParamMode::Owned, Type::Int),
            (ParamMode::Owned, Type::Int),
        ],
        Type::Nil,
        BuiltinFn::StrPushRepeat,
        None,
    );
    add("char.is_alpha", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Bool, BuiltinFn::CharIsAlpha, None);
    add("char.is_digit", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Bool, BuiltinFn::CharIsDigit, None);
    add("char.is_alnum", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Bool, BuiltinFn::CharIsAlnum, None);
    add("char.is_hex_digit", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Bool, BuiltinFn::CharIsHexDigit, None);
    add("char.is_whitespace", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Bool, BuiltinFn::CharIsWhitespace, None);
    add("char.is_upper", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Bool, BuiltinFn::CharIsUpper, None);
    add("char.is_lower", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Bool, BuiltinFn::CharIsLower, None);
    add("char.to_lower", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Int, BuiltinFn::CharToLower, None);
    add("char.to_upper", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Int, BuiltinFn::CharToUpper, None);
    add(
        "str.cmp",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::Int,
        BuiltinFn::StrCmp,
        None,
    );
    add(
        "str.trim",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::StrView,
        BuiltinFn::StrTrim,
        None,
    );
    add(
        "str.split",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::Vec(Box::new(Type::String)),
        BuiltinFn::StrSplit,
        None,
    );
    add(
        "str.lines",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::Vec(Box::new(Type::String)),
        BuiltinFn::StrLines,
        None,
    );
    add(
        "str.each_split",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::StrView),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, Type::StrView)],
                    ret: Box::new(Type::Nil),
                },
            ),
        ],
        Type::Nil,
        BuiltinFn::StrEachSplit,
        None,
    );
    add(
        "str.each_line",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, Type::StrView)],
                    ret: Box::new(Type::Nil),
                },
            ),
        ],
        Type::Nil,
        BuiltinFn::StrEachLine,
        None,
    );
    add(
        "str.with_capacity",
        vec![],
        vec![(ParamMode::Owned, Type::Int)],
        Type::String,
        BuiltinFn::StrWithCapacity,
        None,
    );
    add(
        "str.as_view",
        vec![],
        vec![(ParamMode::Ref, Type::String)],
        Type::StrView,
        BuiltinFn::StrAsView,
        None,
    );
    add(
        "str.view",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::Int),
            (ParamMode::Owned, Type::Int),
        ],
        Type::StrView,
        BuiltinFn::StrView,
        None,
    );
    add(
        "str.to_string",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::String,
        BuiltinFn::StrToString,
        None,
    );
    add(
        "str.clear",
        vec![],
        vec![(ParamMode::Mut, Type::String)],
        Type::Nil,
        BuiltinFn::StrClear,
        None,
    );
    add(
        "str.reserve",
        vec![],
        vec![(ParamMode::Mut, Type::String), (ParamMode::Owned, Type::Int)],
        Type::Nil,
        BuiltinFn::StrReserve,
        None,
    );
    add(
        "str.capacity",
        vec![],
        vec![(ParamMode::Ref, Type::String)],
        Type::Int,
        BuiltinFn::StrCapacity,
        None,
    );

    add("io.println", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::Nil, BuiltinFn::IoPrintln, None);
    add("io.print", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::Nil, BuiltinFn::IoPrint, None);
    add("io.eprint", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::Nil, BuiltinFn::IoEprint, None);
    add("io.eprintln", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::Nil, BuiltinFn::IoEprintln, None);
    add("io.read_line", vec![], vec![], opt(Type::String), BuiltinFn::IoReadLine, None);
    add("io.read_all_stdin", vec![], vec![], res(Type::String, Type::String), BuiltinFn::IoReadAllStdin, None);
    add("io.println_int", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Nil, BuiltinFn::IoPrintlnInt, None);

    add("int.to_string", vec![], vec![(ParamMode::Owned, Type::Int)], Type::String, BuiltinFn::IntToString, None);
    add("int.to_float", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Float, BuiltinFn::IntToFloat, None);
    add("int.min", vec![], vec![(ParamMode::Owned, Type::Int), (ParamMode::Owned, Type::Int)], Type::Int, BuiltinFn::IntMin, None);
    add("int.max", vec![], vec![(ParamMode::Owned, Type::Int), (ParamMode::Owned, Type::Int)], Type::Int, BuiltinFn::IntMax, None);
    add("int.abs", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Int, BuiltinFn::IntAbs, None);
    add("int.clamp", vec![], vec![(ParamMode::Owned, Type::Int), (ParamMode::Owned, Type::Int), (ParamMode::Owned, Type::Int)], Type::Int, BuiltinFn::IntClamp, None);
    add("int.parse_hex", vec![], vec![(ParamMode::Owned, Type::StrView)], res(Type::Int, Type::String), BuiltinFn::IntParseHex, None);
    add("int.parse_radix", vec![], vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::Int)], res(Type::Int, Type::String), BuiltinFn::IntParseRadix, None);
    add("u64.to_string", vec![], vec![(ParamMode::Owned, Type::U64)], Type::String, BuiltinFn::U64ToString, None);
    add("u64.parse", vec![], vec![(ParamMode::Owned, Type::StrView)], res(Type::U64, Type::String), BuiltinFn::U64Parse, None);
    add("u64.parse_hex", vec![], vec![(ParamMode::Owned, Type::StrView)], res(Type::U64, Type::String), BuiltinFn::U64ParseHex, None);
    add("u64.parse_radix", vec![], vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::Int)], res(Type::U64, Type::String), BuiltinFn::U64ParseRadix, None);
    add("float.to_string", vec![], vec![(ParamMode::Owned, Type::Float)], Type::String, BuiltinFn::FloatToString, None);
    add("float.min", vec![], vec![(ParamMode::Owned, Type::Float), (ParamMode::Owned, Type::Float)], Type::Float, BuiltinFn::FloatMin, None);
    add("float.max", vec![], vec![(ParamMode::Owned, Type::Float), (ParamMode::Owned, Type::Float)], Type::Float, BuiltinFn::FloatMax, None);
    add("float.abs", vec![], vec![(ParamMode::Owned, Type::Float)], Type::Float, BuiltinFn::FloatAbs, None);
    add("float.clamp", vec![], vec![(ParamMode::Owned, Type::Float), (ParamMode::Owned, Type::Float), (ParamMode::Owned, Type::Float)], Type::Float, BuiltinFn::FloatClamp, None);
    add(
        "float.format",
        vec![],
        vec![(ParamMode::Owned, Type::Float), (ParamMode::Owned, Type::Int)],
        Type::String,
        BuiltinFn::FloatFormat,
        None,
    );
    add("bool.to_string", vec![], vec![(ParamMode::Owned, Type::Bool)], Type::String, BuiltinFn::BoolToString, None);
    add(
        "int.parse",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::Int, Type::String),
        BuiltinFn::IntParse,
        None,
    );
    add(
        "float.parse",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::Float, Type::String),
        BuiltinFn::FloatParse,
        None,
    );

    add(
        "fs.read_file",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::String, Type::String),
        BuiltinFn::FsReadFile,
        None,
    );
    add(
        "fs.read_file_into",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Mut, Type::String)],
        res(Type::Nil, Type::String),
        BuiltinFn::FsReadFileInto,
        None,
    );
    add(
        "fs.write_file",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        res(Type::Nil, Type::String),
        BuiltinFn::FsWriteFile,
        None,
    );
    add(
        "fs.exists",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::Bool,
        BuiltinFn::FsExists,
        None,
    );
    add(
        "fs.is_dir",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::Bool,
        BuiltinFn::FsIsDir,
        None,
    );
    add(
        "fs.is_file",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::Bool,
        BuiltinFn::FsIsFile,
        None,
    );
    add(
        "fs.is_real_dir",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        Type::Bool,
        BuiltinFn::FsIsRealDir,
        None,
    );
    add(
        "fs.list_dir",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::Vec(Box::new(Type::String)), Type::String),
        BuiltinFn::FsListDir,
        None,
    );
    add(
        "fs.read_dir",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(
            Type::Vec(Box::new(Type::Adt {
                name: "DirEntry".into(),
                args: vec![],
            })),
            Type::String,
        ),
        BuiltinFn::FsReadDir,
        None,
    );
    add(
        "fs.mkdir",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::Nil, Type::String),
        BuiltinFn::FsMkdir,
        None,
    );
    add(
        "fs.mkdir_all",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::Nil, Type::String),
        BuiltinFn::FsMkdirAll,
        None,
    );
    add(
        "fs.remove",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::Nil, Type::String),
        BuiltinFn::FsRemove,
        None,
    );
    add(
        "fs.remove_all",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::Nil, Type::String),
        BuiltinFn::FsRemoveAll,
        None,
    );
    add(
        "fs.rename",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        res(Type::Nil, Type::String),
        BuiltinFn::FsRename,
        None,
    );
    add(
        "fs.append_file",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        res(Type::Nil, Type::String),
        BuiltinFn::FsAppendFile,
        None,
    );
    add(
        "fs.canonicalize",
        vec![],
        vec![(ParamMode::Owned, Type::StrView)],
        res(Type::String, Type::String),
        BuiltinFn::FsCanonicalize,
        None,
    );
    add("time.now_secs", vec![], vec![], Type::Float, BuiltinFn::TimeNowSecs, None);
    add("time.sleep_ms", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Nil, BuiltinFn::TimeSleepMs, None);

    add(
        "path.join",
        vec![],
        vec![(ParamMode::Owned, Type::StrView), (ParamMode::Owned, Type::StrView)],
        Type::String,
        BuiltinFn::PathJoin,
        None,
    );
    add("path.dirname", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::StrView, BuiltinFn::PathDirname, None);
    add("path.basename", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::StrView, BuiltinFn::PathBasename, None);
    add("path.stem", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::StrView, BuiltinFn::PathStem, None);
    add("path.ext", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::StrView, BuiltinFn::PathExt, None);
    add("path.is_abs", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::Bool, BuiltinFn::PathIsAbs, None);
    add("path.normalize", vec![], vec![(ParamMode::Owned, Type::StrView)], Type::String, BuiltinFn::PathNormalize, None);

    add(
        "os.args",
        vec![],
        vec![],
        Type::Vec(Box::new(Type::String)),
        BuiltinFn::OsArgs,
        None,
    );
    add(
        "os.exec",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::Slice(Box::new(Type::String))),
        ],
        res(Type::Int, Type::String),
        BuiltinFn::OsExec,
        None,
    );
    add(
        "os.exec_capture",
        vec![],
        vec![
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::Slice(Box::new(Type::String))),
        ],
        res(
            Type::Adt {
                name: "CmdOutput".into(),
                args: vec![],
            },
            Type::String,
        ),
        BuiltinFn::OsExecCapture,
        None,
    );
    add("os.env_get", vec![], vec![(ParamMode::Owned, Type::StrView)], opt(Type::String), BuiltinFn::OsEnvGet, None);
    add("os.cwd", vec![], vec![], res(Type::String, Type::String), BuiltinFn::OsCwd, None);
    add("os.temp_dir", vec![], vec![], Type::String, BuiltinFn::OsTempDir, None);
    add("os.pid", vec![], vec![], Type::Int, BuiltinFn::OsPid, None);
    add("os.exit", vec![], vec![(ParamMode::Owned, Type::Int)], Type::Nil, BuiltinFn::OsExit, None);

    let ok_p = || Type::Param("ok".into());
    let err_p = || Type::Param("err".into());
    let e_p = || Type::Param("e".into());
    let e2_p = || Type::Param("e2".into());
    add(
        "option.is_some",
        vec!["a"],
        vec![(ParamMode::Ref, opt(a()))],
        Type::Bool,
        BuiltinFn::OptionIsSome,
        None,
    );
    add(
        "option.is_none",
        vec!["a"],
        vec![(ParamMode::Ref, opt(a()))],
        Type::Bool,
        BuiltinFn::OptionIsNone,
        None,
    );
    add(
        "option.take",
        vec!["a"],
        vec![(ParamMode::Mut, opt(a()))],
        opt(a()),
        BuiltinFn::OptionTake,
        None,
    );
    add(
        "option.unwrap_or",
        vec!["a"],
        vec![(ParamMode::Owned, opt(a())), (ParamMode::Owned, a())],
        a(),
        BuiltinFn::OptionUnwrapOr,
        None,
    );
    add(
        "option.map",
        vec!["a", "b"],
        vec![
            (ParamMode::Owned, opt(a())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, a())],
                    ret: Box::new(b()),
                },
            ),
        ],
        opt(b()),
        BuiltinFn::OptionMap,
        None,
    );
    add(
        "option.and_then",
        vec!["a", "b"],
        vec![
            (ParamMode::Owned, opt(a())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, a())],
                    ret: Box::new(opt(b())),
                },
            ),
        ],
        opt(b()),
        BuiltinFn::OptionAndThen,
        None,
    );
    add(
        "option.or_else",
        vec!["a"],
        vec![
            (ParamMode::Owned, opt(a())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![],
                    ret: Box::new(opt(a())),
                },
            ),
        ],
        opt(a()),
        BuiltinFn::OptionOrElse,
        None,
    );
    add(
        "option.unwrap_or_else",
        vec!["a"],
        vec![
            (ParamMode::Owned, opt(a())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![],
                    ret: Box::new(a()),
                },
            ),
        ],
        a(),
        BuiltinFn::OptionUnwrapOrElse,
        None,
    );
    add(
        "option.ok_or",
        vec!["a", "e"],
        vec![(ParamMode::Owned, opt(a())), (ParamMode::Owned, e_p())],
        res(a(), e_p()),
        BuiltinFn::OptionOkOr,
        None,
    );
    add(
        "option.ok_or_else",
        vec!["a", "e"],
        vec![
            (ParamMode::Owned, opt(a())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![],
                    ret: Box::new(e_p()),
                },
            ),
        ],
        res(a(), e_p()),
        BuiltinFn::OptionOkOrElse,
        None,
    );
    add(
        "result.is_ok",
        vec!["ok", "err"],
        vec![(ParamMode::Ref, res(ok_p(), err_p()))],
        Type::Bool,
        BuiltinFn::ResultIsOk,
        None,
    );
    add(
        "result.is_err",
        vec!["ok", "err"],
        vec![(ParamMode::Ref, res(ok_p(), err_p()))],
        Type::Bool,
        BuiltinFn::ResultIsErr,
        None,
    );
    add(
        "result.unwrap_or",
        vec!["ok", "err"],
        vec![(ParamMode::Owned, res(ok_p(), err_p())), (ParamMode::Owned, ok_p())],
        ok_p(),
        BuiltinFn::ResultUnwrapOr,
        None,
    );
    add(
        "result.ok",
        vec!["ok", "err"],
        vec![(ParamMode::Owned, res(ok_p(), err_p()))],
        opt(ok_p()),
        BuiltinFn::ResultOk,
        None,
    );
    add(
        "result.err",
        vec!["ok", "err"],
        vec![(ParamMode::Owned, res(ok_p(), err_p()))],
        opt(err_p()),
        BuiltinFn::ResultErr,
        None,
    );
    add(
        "result.map",
        vec!["ok", "err", "b"],
        vec![
            (ParamMode::Owned, res(ok_p(), err_p())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, ok_p())],
                    ret: Box::new(b()),
                },
            ),
        ],
        res(b(), err_p()),
        BuiltinFn::ResultMap,
        None,
    );
    add(
        "result.map_err",
        vec!["ok", "err", "e2"],
        vec![
            (ParamMode::Owned, res(ok_p(), err_p())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, err_p())],
                    ret: Box::new(e2_p()),
                },
            ),
        ],
        res(ok_p(), e2_p()),
        BuiltinFn::ResultMapErr,
        None,
    );
    add(
        "result.and_then",
        vec!["ok", "err", "b"],
        vec![
            (ParamMode::Owned, res(ok_p(), err_p())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, ok_p())],
                    ret: Box::new(res(b(), err_p())),
                },
            ),
        ],
        res(b(), err_p()),
        BuiltinFn::ResultAndThen,
        None,
    );
    add(
        "result.unwrap_or_else",
        vec!["ok", "err"],
        vec![
            (ParamMode::Owned, res(ok_p(), err_p())),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, err_p())],
                    ret: Box::new(ok_p()),
                },
            ),
        ],
        ok_p(),
        BuiltinFn::ResultUnwrapOrElse,
        None,
    );

    add("map.new", vec!["k", "v"], vec![], map_kv(), BuiltinFn::MapNew, None);
    add(
        "map.with_capacity",
        vec!["k", "v"],
        vec![(ParamMode::Owned, Type::Int)],
        map_kv(),
        BuiltinFn::MapWithCapacity,
        None,
    );
    add(
        "map.set",
        vec!["k", "v"],
        vec![
            (ParamMode::Mut, map_kv()),
            (ParamMode::Owned, k()),
            (ParamMode::Owned, v()),
        ],
        Type::Nil,
        BuiltinFn::MapSet,
        None,
    );
    add(
        "map.has",
        vec!["k", "v"],
        vec![(ParamMode::Ref, map_kv()), (ParamMode::Ref, k())],
        Type::Bool,
        BuiltinFn::MapHas,
        None,
    );
    add(
        "map.get",
        vec!["k", "v"],
        vec![(ParamMode::Ref, map_kv()), (ParamMode::Ref, k())],
        opt(v()),
        BuiltinFn::MapGet,
        Some(1),
    );
    add(
        "map.get_clone",
        vec!["k", "v"],
        vec![(ParamMode::Ref, map_kv()), (ParamMode::Ref, k())],
        opt(v()),
        BuiltinFn::MapGetClone,
        None,
    );
    add(
        "map.remove",
        vec!["k", "v"],
        vec![(ParamMode::Mut, map_kv()), (ParamMode::Ref, k())],
        opt(v()),
        BuiltinFn::MapRemove,
        None,
    );
    add(
        "map.clear",
        vec!["k", "v"],
        vec![(ParamMode::Mut, map_kv())],
        Type::Nil,
        BuiltinFn::MapClear,
        None,
    );
    add(
        "map.len",
        vec!["k", "v"],
        vec![(ParamMode::Ref, map_kv())],
        Type::Int,
        BuiltinFn::MapLen,
        None,
    );
    add(
        "map.is_empty",
        vec!["k", "v"],
        vec![(ParamMode::Ref, map_kv())],
        Type::Bool,
        BuiltinFn::MapIsEmpty,
        None,
    );
    add(
        "map.keys",
        vec!["k", "v"],
        vec![(ParamMode::Ref, map_kv())],
        vec_k(),
        BuiltinFn::MapKeys,
        None,
    );
    add(
        "map.values",
        vec!["k", "v"],
        vec![(ParamMode::Ref, map_kv())],
        vec_v(),
        BuiltinFn::MapValues,
        None,
    );
    add(
        "map.each",
        vec!["k", "v"],
        vec![
            (ParamMode::Ref, map_kv()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Ref, k()), (ParamMode::Ref, v())],
                    ret: Box::new(Type::Nil),
                },
            ),
        ],
        Type::Nil,
        BuiltinFn::MapEach,
        None,
    );
    add(
        "map.update",
        vec!["k", "v"],
        vec![
            (ParamMode::Mut, map_kv()),
            (ParamMode::Owned, k()),
            (ParamMode::Owned, v()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Owned, v())],
                    ret: Box::new(v()),
                },
            ),
        ],
        Type::Nil,
        BuiltinFn::MapUpdate,
        None,
    );

    add("pool.new", vec!["a"], vec![], pool_a(), BuiltinFn::PoolNew, None);
    add(
        "pool.with_capacity",
        vec!["a"],
        vec![(ParamMode::Owned, Type::Int)],
        pool_a(),
        BuiltinFn::PoolWithCapacity,
        None,
    );
    add(
        "pool.insert",
        vec!["a"],
        vec![(ParamMode::Mut, pool_a()), (ParamMode::Owned, a())],
        handle_a(),
        BuiltinFn::PoolInsert,
        None,
    );
    add(
        "pool.remove",
        vec!["a"],
        vec![(ParamMode::Mut, pool_a()), (ParamMode::Owned, handle_a())],
        opt(a()),
        BuiltinFn::PoolRemove,
        None,
    );
    add(
        "pool.contains",
        vec!["a"],
        vec![(ParamMode::Ref, pool_a()), (ParamMode::Owned, handle_a())],
        Type::Bool,
        BuiltinFn::PoolContains,
        None,
    );
    add(
        "pool.get",
        vec!["a"],
        vec![(ParamMode::Ref, pool_a()), (ParamMode::Owned, handle_a())],
        opt(a()),
        BuiltinFn::PoolGet,
        Some(0),
    );
    add(
        "pool.get_clone",
        vec!["a"],
        vec![(ParamMode::Ref, pool_a()), (ParamMode::Owned, handle_a())],
        opt(a()),
        BuiltinFn::PoolGetClone,
        None,
    );
    add(
        "pool.set",
        vec!["a"],
        vec![
            (ParamMode::Mut, pool_a()),
            (ParamMode::Owned, handle_a()),
            (ParamMode::Owned, a()),
        ],
        Type::Bool,
        BuiltinFn::PoolSet,
        None,
    );
    add(
        "pool.len",
        vec!["a"],
        vec![(ParamMode::Ref, pool_a())],
        Type::Int,
        BuiltinFn::PoolLen,
        None,
    );
    add(
        "pool.is_empty",
        vec!["a"],
        vec![(ParamMode::Ref, pool_a())],
        Type::Bool,
        BuiltinFn::PoolIsEmpty,
        None,
    );
    add(
        "pool.handles",
        vec!["a"],
        vec![(ParamMode::Ref, pool_a())],
        vec_handle_a(),
        BuiltinFn::PoolHandles,
        None,
    );
    add(
        "pool.clear",
        vec!["a"],
        vec![(ParamMode::Mut, pool_a())],
        Type::Nil,
        BuiltinFn::PoolClear,
        None,
    );

    add("arena.new", vec![], vec![], Type::Arena, BuiltinFn::ArenaNew, None);
    add(
        "arena.with_capacity",
        vec![],
        vec![(ParamMode::Owned, Type::Int)],
        Type::Arena,
        BuiltinFn::ArenaWithCapacity,
        None,
    );
    add(
        "arena.fixed",
        vec![],
        vec![(ParamMode::Owned, Type::Int)],
        Type::Arena,
        BuiltinFn::ArenaFixed,
        None,
    );
    add(
        "arena.alloc",
        vec!["a"],
        vec![(ParamMode::Mut, Type::Arena), (ParamMode::Owned, a())],
        arena_ref_a(),
        BuiltinFn::ArenaAlloc,
        None,
    );
    add(
        "arena.try_alloc",
        vec!["a"],
        vec![(ParamMode::Mut, Type::Arena), (ParamMode::Owned, a())],
        opt(arena_ref_a()),
        BuiltinFn::ArenaTryAlloc,
        None,
    );
    add(
        "arena.get",
        vec!["a"],
        vec![(ParamMode::Ref, Type::Arena), (ParamMode::Owned, arena_ref_a())],
        opt(a()),
        BuiltinFn::ArenaGet,
        Some(0),
    );
    add(
        "arena.get_clone",
        vec!["a"],
        vec![(ParamMode::Ref, Type::Arena), (ParamMode::Owned, arena_ref_a())],
        opt(a()),
        BuiltinFn::ArenaGetClone,
        None,
    );
    add(
        "arena.set",
        vec!["a"],
        vec![
            (ParamMode::Mut, Type::Arena),
            (ParamMode::Owned, arena_ref_a()),
            (ParamMode::Owned, a()),
        ],
        Type::Bool,
        BuiltinFn::ArenaSet,
        None,
    );
    add(
        "arena.contains",
        vec!["a"],
        vec![(ParamMode::Ref, Type::Arena), (ParamMode::Owned, arena_ref_a())],
        Type::Bool,
        BuiltinFn::ArenaContains,
        None,
    );
    add(
        "arena.alloc_slice",
        vec!["a"],
        vec![(ParamMode::Mut, Type::Arena), (ParamMode::Owned, slice_a())],
        arena_slice_a(),
        BuiltinFn::ArenaAllocSlice,
        None,
    );
    add(
        "arena.try_alloc_slice",
        vec!["a"],
        vec![(ParamMode::Mut, Type::Arena), (ParamMode::Owned, slice_a())],
        opt(arena_slice_a()),
        BuiltinFn::ArenaTryAllocSlice,
        None,
    );
    add(
        "arena.alloc_repeat",
        vec!["a"],
        vec![
            (ParamMode::Mut, Type::Arena),
            (ParamMode::Owned, a()),
            (ParamMode::Owned, Type::Int),
        ],
        arena_slice_a(),
        BuiltinFn::ArenaAllocRepeat,
        Some(0),
    );
    add(
        "arena.try_alloc_repeat",
        vec!["a"],
        vec![
            (ParamMode::Mut, Type::Arena),
            (ParamMode::Owned, a()),
            (ParamMode::Owned, Type::Int),
        ],
        opt(arena_slice_a()),
        BuiltinFn::ArenaTryAllocRepeat,
        Some(0),
    );
    add(
        "arena.slice",
        vec!["a"],
        vec![(ParamMode::Ref, Type::Arena), (ParamMode::Owned, arena_slice_a())],
        slice_a(),
        BuiltinFn::ArenaSlice,
        None,
    );
    add(
        "arena.slice_len",
        vec!["a"],
        vec![(ParamMode::Ref, Type::Arena), (ParamMode::Owned, arena_slice_a())],
        Type::Int,
        BuiltinFn::ArenaSliceLen,
        None,
    );
    add(
        "arena.slice_get",
        vec!["a"],
        vec![
            (ParamMode::Ref, Type::Arena),
            (ParamMode::Owned, arena_slice_a()),
            (ParamMode::Owned, Type::Int),
        ],
        opt(a()),
        BuiltinFn::ArenaSliceGet,
        Some(0),
    );
    add(
        "arena.slice_get_clone",
        vec!["a"],
        vec![
            (ParamMode::Ref, Type::Arena),
            (ParamMode::Owned, arena_slice_a()),
            (ParamMode::Owned, Type::Int),
        ],
        opt(a()),
        BuiltinFn::ArenaSliceGetClone,
        None,
    );
    add(
        "arena.slice_set",
        vec!["a"],
        vec![
            (ParamMode::Mut, Type::Arena),
            (ParamMode::Owned, arena_slice_a()),
            (ParamMode::Owned, Type::Int),
            (ParamMode::Owned, a()),
        ],
        Type::Bool,
        BuiltinFn::ArenaSliceSet,
        None,
    );
    add(
        "arena.alloc_str",
        vec![],
        vec![(ParamMode::Mut, Type::Arena), (ParamMode::Owned, Type::StrView)],
        Type::ArenaStr,
        BuiltinFn::ArenaAllocStr,
        None,
    );
    add(
        "arena.try_alloc_str",
        vec![],
        vec![(ParamMode::Mut, Type::Arena), (ParamMode::Owned, Type::StrView)],
        opt(Type::ArenaStr),
        BuiltinFn::ArenaTryAllocStr,
        None,
    );
    add(
        "arena.concat_str",
        vec![],
        vec![
            (ParamMode::Mut, Type::Arena),
            (ParamMode::Owned, Type::StrView),
            (ParamMode::Owned, Type::StrView),
        ],
        Type::ArenaStr,
        BuiltinFn::ArenaConcatStr,
        None,
    );
    add(
        "arena.str",
        vec![],
        vec![(ParamMode::Ref, Type::Arena), (ParamMode::Owned, Type::ArenaStr)],
        Type::StrView,
        BuiltinFn::ArenaStr,
        None,
    );
    add(
        "arena.mark",
        vec![],
        vec![(ParamMode::Mut, Type::Arena)],
        Type::ArenaMark,
        BuiltinFn::ArenaMark,
        None,
    );
    add(
        "arena.rewind",
        vec![],
        vec![(ParamMode::Mut, Type::Arena), (ParamMode::Owned, Type::ArenaMark)],
        Type::Nil,
        BuiltinFn::ArenaRewind,
        None,
    );
    add(
        "arena.scope",
        vec!["b"],
        vec![
            (ParamMode::Mut, Type::Arena),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Mut, Type::Arena)],
                    ret: Box::new(b()),
                },
            ),
        ],
        b(),
        BuiltinFn::ArenaScope,
        None,
    );
    add(
        "arena.reset",
        vec![],
        vec![(ParamMode::Mut, Type::Arena)],
        Type::Nil,
        BuiltinFn::ArenaReset,
        None,
    );
    add(
        "arena.clear",
        vec![],
        vec![(ParamMode::Mut, Type::Arena)],
        Type::Nil,
        BuiltinFn::ArenaClear,
        None,
    );
    add(
        "arena.bytes_used",
        vec![],
        vec![(ParamMode::Ref, Type::Arena)],
        Type::Int,
        BuiltinFn::ArenaBytesUsed,
        None,
    );
    add(
        "arena.bytes_allocated",
        vec![],
        vec![(ParamMode::Ref, Type::Arena)],
        Type::Int,
        BuiltinFn::ArenaBytesAllocated,
        None,
    );
    add(
        "arena.chunk_count",
        vec![],
        vec![(ParamMode::Ref, Type::Arena)],
        Type::Int,
        BuiltinFn::ArenaChunkCount,
        None,
    );

    add(
        "mutex.new",
        vec!["a"],
        vec![(ParamMode::Owned, a())],
        mutex_a(),
        BuiltinFn::MutexNew,
        None,
    );
    add(
        "mutex.with",
        vec!["a", "b"],
        vec![
            (ParamMode::Ref, mutex_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Mut, a())],
                    ret: Box::new(b()),
                },
            ),
        ],
        b(),
        BuiltinFn::MutexWith,
        None,
    );
    add(
        "mutex.try_with",
        vec!["a", "b"],
        vec![
            (ParamMode::Ref, mutex_a()),
            (
                ParamMode::Owned,
                Type::Fn {
                    params: vec![(ParamMode::Mut, a())],
                    ret: Box::new(b()),
                },
            ),
        ],
        opt(b()),
        BuiltinFn::MutexTryWith,
        None,
    );
    add(
        "mutex.get",
        vec!["a"],
        vec![(ParamMode::Ref, mutex_a())],
        a(),
        BuiltinFn::MutexGet,
        Some(0),
    );
    add(
        "mutex.get_clone",
        vec!["a"],
        vec![(ParamMode::Ref, mutex_a())],
        a(),
        BuiltinFn::MutexGetClone,
        None,
    );
    add(
        "mutex.set",
        vec!["a"],
        vec![(ParamMode::Ref, mutex_a()), (ParamMode::Owned, a())],
        Type::Nil,
        BuiltinFn::MutexSet,
        None,
    );
    add(
        "mutex.replace",
        vec!["a"],
        vec![(ParamMode::Ref, mutex_a()), (ParamMode::Owned, a())],
        a(),
        BuiltinFn::MutexReplace,
        None,
    );

    add(
        "thread.join",
        vec!["a"],
        vec![(ParamMode::Owned, thread_a())],
        a(),
        BuiltinFn::ThreadJoin,
        None,
    );
    add(
        "thread.cpu_count",
        vec![],
        vec![],
        Type::Int,
        BuiltinFn::ThreadCpuCount,
        None,
    );

    add(
        "chan.new",
        vec!["a"],
        vec![(ParamMode::Owned, Type::Int)],
        chan_a(),
        BuiltinFn::ChanNew,
        None,
    );
    add(
        "chan.unbounded",
        vec!["a"],
        vec![],
        chan_a(),
        BuiltinFn::ChanUnbounded,
        None,
    );
    add(
        "chan.send",
        vec!["a"],
        vec![(ParamMode::Ref, chan_a()), (ParamMode::Owned, a())],
        Type::Bool,
        BuiltinFn::ChanSend,
        None,
    );
    add(
        "chan.recv",
        vec!["a"],
        vec![(ParamMode::Ref, chan_a())],
        opt(a()),
        BuiltinFn::ChanRecv,
        None,
    );
    add(
        "chan.close",
        vec!["a"],
        vec![(ParamMode::Ref, chan_a())],
        Type::Nil,
        BuiltinFn::ChanClose,
        None,
    );

    add(
        "wg.new",
        vec![],
        vec![],
        Type::WaitGroup,
        BuiltinFn::WgNew,
        None,
    );
    add(
        "wg.add",
        vec![],
        vec![(ParamMode::Ref, Type::WaitGroup), (ParamMode::Owned, Type::Int)],
        Type::Nil,
        BuiltinFn::WgAdd,
        None,
    );
    add(
        "wg.done",
        vec![],
        vec![(ParamMode::Ref, Type::WaitGroup)],
        Type::Nil,
        BuiltinFn::WgDone,
        None,
    );
    add(
        "wg.wait",
        vec![],
        vec![(ParamMode::Ref, Type::WaitGroup)],
        Type::Nil,
        BuiltinFn::WgWait,
        None,
    );

    add(
        "debug",
        vec!["a"],
        vec![(ParamMode::Ref, a())],
        Type::String,
        BuiltinFn::Debug,
        None,
    );
    add(
        "echo",
        vec!["a"],
        vec![(ParamMode::Ref, a())],
        Type::Nil,
        BuiltinFn::Echo,
        None,
    );
}

struct SpawnFrame {
    base_scope_depth: usize,
    enclosing_thread_scope_depth: Option<usize>,
    captures: Vec<TypedSpawnCapture>,
    captured_map: HashMap<VarId, BindingInfo>,
}

struct ClosureFrame {
    base_scope_depth: usize,
    allow_once_move: bool,
    mutated_names: HashSet<String>,
    moved_names: HashSet<String>,
    captures: Vec<TypedClosureCapture>,
    captured_map: HashMap<VarId, BindingInfo>,
}

struct OwnedClosureFrame {
    base_scope_depth: usize,
    captures: Vec<TypedOwnedClosureCapture>,
    captured_map: HashMap<VarId, BindingInfo>,
}

struct Checker<'a> {
    env: &'a TypeEnv,
    fns: &'a HashMap<String, FnSig>,
    consts: &'a HashMap<String, (Type, ConstVal)>,
    unifier: Unifier,
    next_var_id: u32,
    scopes: Vec<HashMap<String, BindingInfo>>,
    current_ret_type: Type,
    copy_checks: Vec<(Type, Span, &'static str)>,
    map_key_checks: Vec<(Type, Span)>,
    eq_checks: Vec<(Type, Span)>,
    clone_checks: Vec<(Type, Span)>,
    current_fn: String,
    cap_reqs: HashMap<(String, String), Vec<CapReq>>,
    pending_calls: Vec<(String, Vec<Type>, Span)>,
    call_edges: Vec<CallEdge>,
    chan_elem_checks: Vec<(Type, Span)>,
    mutex_elem_checks: Vec<(Type, Span)>,
    arena_elem_checks: Vec<(Type, Span)>,
    scope_escape_checks: Vec<(Type, Span, &'static str)>,
    no_view_checks: Vec<(Type, Span, &'static str)>,
    int_lit_checks: Vec<(Type, i128, Span)>,
    int_op_checks: Vec<(Type, Span, &'static str)>,
    num_op_checks: Vec<(Type, Span, &'static str)>,
    neg_checks: Vec<(Type, Span)>,
    num_cast_checks: Vec<(Type, Span)>,
    loop_depth: usize,
    in_defer: bool,
    thread_scope_depth: Option<usize>,
    spawn_frames: Vec<SpawnFrame>,
    closure_frames: Vec<ClosureFrame>,
    owned_closure_frames: Vec<OwnedClosureFrame>,
    non_clonable_fn_vars: HashSet<VarId>,
    allow_once_closure_move: bool,
    str_lit_vars: HashSet<VarId>,
}

impl<'a> Checker<'a> {
    fn fresh_var_id(&mut self) -> VarId {
        let id = VarId(self.next_var_id);
        self.next_var_id += 1;
        id
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn pop_scope_bindings(&mut self) -> HashMap<String, BindingInfo> {
        self.scopes.pop().unwrap_or_default()
    }

    fn insert_binding(&mut self, name: String, info: BindingInfo) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, info);
        }
    }

    fn lookup_binding_with_depth(&self, name: &str) -> Option<(usize, BindingInfo)> {
        for (idx, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(info) = scope.get(name) {
                return Some((idx, info.clone()));
            }
        }
        None
    }

    fn lookup_or_capture_binding(&mut self, name: &str, span: Span) -> Option<BindingInfo> {
        let (decl_idx, orig_info) = self.lookup_binding_with_depth(name)?;
        if self.spawn_frames.is_empty()
            && self.closure_frames.is_empty()
            && self.owned_closure_frames.is_empty()
        {
            return Some(orig_info);
        }
        let mut cur_info = orig_info;
        let mut cur_origin_depth = decl_idx;
        let mut si = 0usize;
        let mut ci = 0usize;
        let mut oi = 0usize;
        loop {
            let mut next_kind: Option<u8> = None;
            let mut next_depth = usize::MAX;
            if let Some(sf) = self.spawn_frames.get(si) {
                next_kind = Some(0);
                next_depth = sf.base_scope_depth;
            }
            if let Some(cf) = self.closure_frames.get(ci) {
                if cf.base_scope_depth < next_depth {
                    next_kind = Some(1);
                    next_depth = cf.base_scope_depth;
                }
            }
            if let Some(of) = self.owned_closure_frames.get(oi) {
                if of.base_scope_depth < next_depth {
                    next_kind = Some(2);
                }
            }
            match next_kind {
                None => break,
                Some(0) => {
                    let base_depth = self.spawn_frames[si].base_scope_depth;
                    if cur_origin_depth >= base_depth {
                        si += 1;
                        continue;
                    }
                    if let Some(existing) =
                        self.spawn_frames[si].captured_map.get(&cur_info.id).cloned()
                    {
                        cur_info = existing;
                        cur_origin_depth = base_depth;
                        si += 1;
                        continue;
                    }
                    let resolved_ty = self.unifier.resolve(&cur_info.ty);
                    let is_copy = self.env.is_copy(&resolved_ty);
                    let can_ref = self.spawn_frames[si]
                        .enclosing_thread_scope_depth
                        .is_some_and(|tsd| cur_origin_depth < tsd);
                    let (capture_mode, inner_mode) = if is_copy {
                        (CaptureMode::Copy, ParamMode::Owned)
                    } else if can_ref {
                        (CaptureMode::Ref, ParamMode::Ref)
                    } else {
                        (CaptureMode::Move, ParamMode::Owned)
                    };
                    let inner_id = self.fresh_var_id();
                    let cap = TypedSpawnCapture {
                        outer_id: cur_info.id,
                        inner_id,
                        name: name.to_string(),
                        ty: cur_info.ty.clone(),
                        outer_mode: cur_info.mode,
                        capture_mode,
                        span,
                    };
                    let inner_info = BindingInfo {
                        id: inner_id,
                        ty: cur_info.ty.clone(),
                        mode: inner_mode,
                        mutable: capture_mode == CaptureMode::Move && cur_info.mutable,
                    };
                    if self.str_lit_vars.contains(&cur_info.id) {
                        self.str_lit_vars.insert(inner_id);
                    }
                    self.spawn_frames[si].captures.push(cap);
                    self.spawn_frames[si]
                        .captured_map
                        .insert(cur_info.id, inner_info.clone());
                    cur_info = inner_info;
                    cur_origin_depth = base_depth;
                    si += 1;
                }
                Some(1) => {
                    let base_depth = self.closure_frames[ci].base_scope_depth;
                    if cur_origin_depth >= base_depth {
                        ci += 1;
                        continue;
                    }
                    if let Some(existing) = self.closure_frames[ci]
                        .captured_map
                        .get(&cur_info.id)
                        .cloned()
                    {
                        cur_info = existing;
                        cur_origin_depth = base_depth;
                        ci += 1;
                        continue;
                    }
                    let resolved_ty = self.unifier.resolve(&cur_info.ty);
                    let can_move = self.closure_frames[ci].allow_once_move
                        && cur_info.mode == ParamMode::Owned
                        && !self.env.is_copy(&resolved_ty)
                        && !resolved_ty.is_second_class()
                        && self.closure_frames[ci].moved_names.contains(name);
                    let is_mut =
                        resolved_ty.is_fn() || self.closure_frames[ci].mutated_names.contains(name);
                    let (capture_mode, inner_mode) = if can_move {
                        (ClosureCaptureMode::Move, ParamMode::Owned)
                    } else if is_mut {
                        (ClosureCaptureMode::Mut, ParamMode::Mut)
                    } else {
                        (ClosureCaptureMode::Ref, ParamMode::Ref)
                    };
                    let inner_id = self.fresh_var_id();
                    let cap = TypedClosureCapture {
                        outer_id: cur_info.id,
                        inner_id,
                        name: name.to_string(),
                        ty: cur_info.ty.clone(),
                        outer_mode: cur_info.mode,
                        capture_mode,
                        span,
                    };
                    let inner_info = BindingInfo {
                        id: inner_id,
                        ty: cur_info.ty.clone(),
                        mode: inner_mode,
                        mutable: capture_mode == ClosureCaptureMode::Mut
                            || (capture_mode == ClosureCaptureMode::Move && cur_info.mutable),
                    };
                    if self.str_lit_vars.contains(&cur_info.id) {
                        self.str_lit_vars.insert(inner_id);
                    }
                    self.closure_frames[ci].captures.push(cap);
                    self.closure_frames[ci]
                        .captured_map
                        .insert(cur_info.id, inner_info.clone());
                    cur_info = inner_info;
                    cur_origin_depth = base_depth;
                    ci += 1;
                }
                _ => {
                    let base_depth = self.owned_closure_frames[oi].base_scope_depth;
                    if cur_origin_depth >= base_depth {
                        oi += 1;
                        continue;
                    }
                    if let Some(existing) = self.owned_closure_frames[oi]
                        .captured_map
                        .get(&cur_info.id)
                        .cloned()
                    {
                        cur_info = existing;
                        cur_origin_depth = base_depth;
                        oi += 1;
                        continue;
                    }
                    let resolved_ty = self.unifier.resolve(&cur_info.ty);
                    let is_copy = self.env.is_copy(&resolved_ty);
                    let capture_mode = if is_copy {
                        CaptureMode::Copy
                    } else {
                        CaptureMode::Move
                    };
                    let inner_mode = if cur_info.mutable {
                        ParamMode::Mut
                    } else {
                        ParamMode::Ref
                    };
                    let inner_id = self.fresh_var_id();
                    let cap = TypedOwnedClosureCapture {
                        outer_id: cur_info.id,
                        inner_id,
                        name: name.to_string(),
                        ty: cur_info.ty.clone(),
                        outer_mode: cur_info.mode,
                        capture_mode,
                        mutable: cur_info.mutable,
                        span,
                    };
                    let inner_info = BindingInfo {
                        id: inner_id,
                        ty: cur_info.ty.clone(),
                        mode: inner_mode,
                        mutable: cur_info.mutable,
                    };
                    if self.str_lit_vars.contains(&cur_info.id) {
                        self.str_lit_vars.insert(inner_id);
                    }
                    self.owned_closure_frames[oi].captures.push(cap);
                    self.owned_closure_frames[oi]
                        .captured_map
                        .insert(cur_info.id, inner_info.clone());
                    cur_info = inner_info;
                    cur_origin_depth = base_depth;
                    oi += 1;
                }
            }
        }
        Some(cur_info)
    }

    fn cannot_infer_diag(
        &self,
        msg: String,
        resolved: &Type,
        span: Span,
        help: &str,
    ) -> Diagnostic {
        let mut diag = Diagnostic::new(msg, span);
        if let Some(vid) = first_unresolved_var(resolved) {
            if let Some((desc, origin_span)) = self.unifier.var_origins.get(&vid) {
                if *origin_span != span {
                    diag = diag.with_note(desc.clone(), *origin_span);
                }
            }
        }
        diag.with_help(help)
    }

    fn suggest_var(&self, name: &str) -> Option<String> {
        let candidates = self
            .scopes
            .iter()
            .flat_map(|s| s.keys().map(|k| k.as_str()))
            .chain(self.consts.keys().map(|k| k.as_str()));
        suggest_closest(name, candidates).map(|s| s.to_string())
    }

    fn suggest_fn(&self, name: &str) -> Option<String> {
        const SPECIAL_FNS: &[&str] = &[
            "assert",
            "assert_eq",
            "assert_ne",
            "int",
            "float",
            "i8",
            "i16",
            "i32",
            "u8",
            "u16",
            "u32",
            "u64",
            "f32",
            "bit.and",
            "bit.or",
            "bit.xor",
            "bit.not",
            "bit.shl",
            "bit.shr",
            "arr.as_slice",
            "arr.slice",
        ];
        let candidates = self
            .fns
            .keys()
            .map(|k| k.as_str())
            .chain(SPECIAL_FNS.iter().copied());
        suggest_closest(name, candidates).map(|s| s.to_string())
    }

    fn note_cap_reqs(&mut self, ty: &Type, cap: Cap, span: Span, reason: &str) {
        let mut params = Vec::new();
        collect_params(ty, &mut params);
        for p in params {
            let reqs = self
                .cap_reqs
                .entry((self.current_fn.clone(), p))
                .or_default();
            if !reqs.iter().any(|r| r.cap == cap) {
                reqs.push(CapReq {
                    cap,
                    span,
                    reason: reason.to_string(),
                    via: None,
                    hops: Vec::new(),
                });
            }
        }
    }

    fn cap_holds(&self, ty: &Type, cap: Cap) -> bool {
        match cap {
            Cap::Eq => self.env.is_eq_type_allowing_params(ty),
            Cap::Hash => self.env.is_hashable_type_allowing_params(ty),
            Cap::Clone => !self.env.contains_thread(ty) && !self.env.contains_arena(ty),
        }
    }

    fn check_capabilities(&mut self) -> Result<(), Diagnostic> {
        let edges = self.call_edges.clone();
        loop {
            let mut changed = false;
            for edge in &edges {
                let Some(sig) = self.fns.get(&edge.callee) else {
                    continue;
                };
                let type_params = sig.type_params.clone();
                for (idx, pname) in type_params.iter().enumerate() {
                    let Some(reqs) = self
                        .cap_reqs
                        .get(&(edge.callee.clone(), pname.clone()))
                        .cloned()
                    else {
                        continue;
                    };
                    let Some(inst) = edge.inst.get(idx) else {
                        continue;
                    };
                    let mut inst_params = Vec::new();
                    collect_params(inst, &mut inst_params);
                    for req in &reqs {
                        for p in &inst_params {
                            let entry = self
                                .cap_reqs
                                .entry((edge.caller.clone(), p.clone()))
                                .or_default();
                            if !entry.iter().any(|r| r.cap == req.cap) {
                                let mut hops = Vec::with_capacity(1 + req.hops.len());
                                hops.push((edge.callee.clone(), edge.span));
                                hops.extend(req.hops.iter().cloned());
                                entry.push(CapReq {
                                    cap: req.cap,
                                    span: req.span,
                                    reason: req.reason.clone(),
                                    via: Some(edge.callee.clone()),
                                    hops,
                                });
                                changed = true;
                            }
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for edge in &edges {
            let Some(sig) = self.fns.get(&edge.callee) else {
                continue;
            };
            for (idx, pname) in sig.type_params.iter().enumerate() {
                let Some(reqs) = self.cap_reqs.get(&(edge.callee.clone(), pname.clone())) else {
                    continue;
                };
                let Some(inst) = edge.inst.get(idx) else {
                    continue;
                };
                for req in reqs {
                    if !self.cap_holds(inst, req.cap) {
                        let via = match &req.via {
                            Some(v) => format!(" (via `{}`)", v),
                            None => String::new(),
                        };
                        let mut diag = Diagnostic::new(
                            format!(
                                "`{}` is not {}; required by `{}` for type parameter `{}` because of {}{}",
                                inst.display(),
                                req.cap.adjective(),
                                edge.callee,
                                pname,
                                req.reason,
                                via
                            ),
                            edge.span,
                        );
                        for (hop_callee, hop_span) in &req.hops {
                            diag = diag.with_note(
                                format!("propagated through call to `{}` here", hop_callee),
                                *hop_span,
                            );
                        }
                        diag = diag
                            .with_note("capability required here", req.span)
                            .with_help(cap_help(inst, req.cap));
                        return Err(diag);
                    }
                }
            }
        }
        Ok(())
    }

    fn check_function(&mut self, f: &FnDef) -> Result<TypedFn, Diagnostic> {
        let sig = self.fns.get(&f.name).unwrap().clone();
        self.check_fn_with_sig(f, sig)
    }

    fn check_fn_with_sig(&mut self, f: &FnDef, sig: FnSig) -> Result<TypedFn, Diagnostic> {
        self.unifier = Unifier::new();
        self.scopes.clear();
        self.copy_checks.clear();
        self.map_key_checks.clear();
        self.eq_checks.clear();
        self.clone_checks.clear();
        self.pending_calls.clear();
        self.current_fn = f.name.clone();
        self.chan_elem_checks.clear();
        self.mutex_elem_checks.clear();
        self.arena_elem_checks.clear();
        self.scope_escape_checks.clear();
        self.no_view_checks.clear();
        self.int_lit_checks.clear();
        self.int_op_checks.clear();
        self.num_op_checks.clear();
        self.neg_checks.clear();
        self.num_cast_checks.clear();
        self.loop_depth = 0;
        self.thread_scope_depth = None;
        self.spawn_frames.clear();
        self.closure_frames.clear();
        self.owned_closure_frames.clear();
        self.non_clonable_fn_vars.clear();
        self.allow_once_closure_move = false;
        self.str_lit_vars.clear();

        self.current_ret_type = sig.ret_type.clone();
        self.push_scope();
        for (p, (mode, ty)) in f.params.iter().zip(sig.params.iter()) {
            if let Some(def) = &p.default {
                let saved_scopes = std::mem::take(&mut self.scopes);
                self.push_scope();
                let res = self.check_call_arg(def, *mode, ty);
                self.scopes = saved_scopes;
                res?;
            }
        }

        let mut typed_params = Vec::new();
        let mut param_names = HashSet::new();
        for (p, (mode, ty)) in f.params.iter().zip(sig.params.iter()) {
            if !param_names.insert(p.name.clone()) {
                return Err(Diagnostic::new(
                    format!("duplicate parameter `{}`", p.name),
                    p.span,
                ));
            }
            let id = self.fresh_var_id();
            self.insert_binding(
                p.name.clone(),
                BindingInfo {
                    id,
                    ty: ty.clone(),
                    mode: *mode,
                    mutable: *mode == ParamMode::Mut,
                },
            );
            typed_params.push(TypedParam {
                id,
                name: p.name.clone(),
                mode: *mode,
                ty: ty.clone(),
                span: p.span,
            });
        }

        let mut body = self.check_block(&f.body, Some(&sig.ret_type))?;
        self.pop_scope();

        self.unifier.default_numeric_vars();

        for (ty, val, span) in self.int_lit_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if resolved != Type::Never {
                check_int_range(&resolved, val, span)?;
            }
        }

        for (ty, span, op) in self.int_op_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if !resolved.is_int() && resolved != Type::Never {
                return Err(Diagnostic::new(
                    format!("`{}` requires an integer type, found `{}`", op, resolved.display()),
                    span,
                ));
            }
        }

        for (ty, span, op) in self.num_op_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if !resolved.is_numeric() && resolved != Type::Never {
                return Err(Diagnostic::new(
                    format!("`{}` requires a numeric type, found `{}`", op, resolved.display()),
                    span,
                ));
            }
        }

        for (ty, span) in self.neg_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if !resolved.is_signed_int() && !resolved.is_float() && resolved != Type::Never {
                return Err(Diagnostic::new(
                    format!("cannot negate value of type `{}`", resolved.display()),
                    span,
                ));
            }
        }

        for (ty, span) in self.num_cast_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if !resolved.is_numeric() && resolved != Type::Never {
                return Err(Diagnostic::new(
                    format!("numeric conversion requires a numeric argument, found `{}`", resolved.display()),
                    span,
                ));
            }
        }

        for (ty, span, fn_name) in self.copy_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if matches!(resolved, Type::Var(_)) {
                return Err(self.cannot_infer_diag(
                    format!(
                        "cannot infer element type here (inferred `{}`); add a type annotation",
                        resolved.display_inferred()
                    ),
                    &resolved,
                    span,
                    "give the container or binding an explicit element type, e.g. `Vec(Int)`",
                ));
            }
            if !self.env.is_copy(&resolved) {
                return Err(Diagnostic::new(
                    format!(
                        "`{}` requires a Copy value type, but `{}` is an owned Move type; use `get_clone` instead",
                        fn_name,
                        resolved.display()
                    ),
                    span,
                ));
            }
        }

        for (kty, span) in self.map_key_checks.clone() {
            let resolved = self.unifier.resolve(&kty);
            if contains_unresolved_var(&resolved) {
                return Err(self.cannot_infer_diag(
                    format!(
                        "cannot infer `Map` key type here (inferred `{}`); add a type annotation",
                        resolved.display_inferred()
                    ),
                    &resolved,
                    span,
                    "specify the `Map` key type, e.g. `let m: Map(String, Int) = map.new()`",
                ));
            }
            if !self.env.is_hashable_type_allowing_params(&resolved) {
                return Err(Diagnostic::new(
                    format!(
                        "`Map` key type `{}` is not hashable",
                        resolved.display()
                    ),
                    span,
                )
                .with_help(cap_help(&resolved, Cap::Hash)));
            }
            self.note_cap_reqs(&resolved, Cap::Hash, span, "`Map` key");
        }

        for (ty, span) in self.eq_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if contains_unresolved_var(&resolved) {
                return Err(self.cannot_infer_diag(
                    format!(
                        "cannot infer type for `==` / `!=` here (inferred `{}`); add a type annotation",
                        resolved.display_inferred()
                    ),
                    &resolved,
                    span,
                    "annotate one of the compared values with a concrete type",
                ));
            }
            if !self.env.is_eq_type_allowing_params(&resolved) {
                return Err(Diagnostic::new(
                    format!("`==` / `!=` is not supported for type `{}`", resolved.display()),
                    span,
                )
                .with_help(cap_help(&resolved, Cap::Eq)));
            }
            self.note_cap_reqs(&resolved, Cap::Eq, span, "`==` / `!=`");
        }

        for (ty, span) in self.clone_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if self.env.contains_thread(&resolved) {
                return Err(Diagnostic::new(
                    format!(
                        "cannot `clone` value of type `{}` containing `Thread`; threads represent unique join handles",
                        resolved.display()
                    ),
                    span,
                )
                .with_help(cap_help(&resolved, Cap::Clone)));
            }
            if self.env.contains_arena(&resolved) {
                return Err(Diagnostic::new(
                    format!(
                        "cannot `clone` value of type `{}` containing `Arena`; arenas represent unique allocation regions",
                        resolved.display()
                    ),
                    span,
                )
                .with_help(cap_help(&resolved, Cap::Clone)));
            }
            self.note_cap_reqs(&resolved, Cap::Clone, span, "`clone`");
        }

        for (callee, inst, span) in std::mem::take(&mut self.pending_calls) {
            let inst: Vec<Type> = inst.iter().map(|t| self.unifier.resolve(t)).collect();
            self.call_edges.push(CallEdge {
                caller: f.name.clone(),
                callee,
                inst,
                span,
            });
        }

        for (ty, span) in self.chan_elem_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if self.env.contains_thread(&resolved) {
                return Err(Diagnostic::new(
                    format!(
                        "`Chan` cannot hold values of type `{}` containing `Thread`",
                        resolved.display()
                    ),
                    span,
                ));
            }
        }

        for (ty, span) in self.mutex_elem_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if self.env.contains_thread(&resolved) {
                return Err(Diagnostic::new(
                    format!(
                        "`Mutex` cannot hold values of type `{}` containing `Thread`",
                        resolved.display()
                    ),
                    span,
                ));
            }
        }

        for (ty, span) in self.arena_elem_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if self.env.contains_thread(&resolved) {
                return Err(Diagnostic::new(
                    format!(
                        "`Arena` cannot hold values of type `{}` containing `Thread`",
                        resolved.display()
                    ),
                    span,
                ));
            }
        }

        for (ty, span, label) in self.scope_escape_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if self.env.contains_thread(&resolved) {
                return Err(Diagnostic::new(
                    format!(
                        "{} of type `{}` cannot contain `Thread` and escape `thread.scope`",
                        label,
                        resolved.display()
                    ),
                    span,
                ));
            }
        }

        for (ty, span, label) in self.no_view_checks.clone() {
            let resolved = self.unifier.resolve(&ty);
            if resolved.contains_view() {
                return Err(Diagnostic::new(
                    format!(
                        "second-class view type `{}` cannot instantiate `{}`",
                        resolved.display(),
                        label
                    ),
                    span,
                ));
            }
        }

        self.resolve_block(&mut body)?;

        Ok(TypedFn {
            is_pub: f.is_pub,
            name: f.name.clone(),
            type_params: sig.type_params,
            params: typed_params,
            ret_type: sig.ret_type,
            body,
            span: f.span,
        })
    }

    fn check_block(
        &mut self,
        block: &Block,
        expected: Option<&Type>,
    ) -> Result<TypedBlock, Diagnostic> {
        self.check_block_slice(&block.stmts, block.tail.as_deref(), block.span, expected)
    }

    fn check_block_slice(
        &mut self,
        stmts: &[Stmt],
        tail: Option<&Expr>,
        block_span: Span,
        expected: Option<&Type>,
    ) -> Result<TypedBlock, Diagnostic> {
        self.push_scope();
        let mut typed_stmts = Vec::new();
        let mut stmts_diverge = false;

        for (idx, s) in stmts.iter().enumerate() {
            if let Stmt::LetPat {
                pattern,
                value,
                span,
            } = s
            {
                let effective_val = if let ExprKind::Var(v) = &value.kind {
                    if v.starts_with("__destruct_param_")
                        && self
                            .lookup_or_capture_binding(v, value.span)
                            .is_some_and(|info| info.mode == ParamMode::Ref)
                    {
                        Some(Expr {
                            kind: ExprKind::Borrow {
                                mutable: false,
                                inner: Box::new(value.clone()),
                            },
                            span: value.span,
                        })
                    } else {
                        None
                    }
                } else {
                    None
                };
                let scrut_input = effective_val.as_ref().unwrap_or(value);
                let (scrut_t, scrut_borrowed, scrut_var) =
                    self.check_case_scrutinee(scrut_input, "`let` destructuring")?;
                let scrut_ty = scrut_t.ty.clone();

                self.push_scope();
                let typed_pat = self.check_pattern(pattern, &scrut_ty, scrut_borrowed)?;
                let check_arm = TypedCaseArm {
                    pattern: typed_pat.clone(),
                    body: TypedExpr {
                        kind: TypedExprKind::Nil,
                        ty: Type::Nil,
                        span: *span,
                    },
                    span: *span,
                };
                if let Err(err) = self.check_exhaustiveness(&scrut_ty, &[check_arm], *span) {
                    self.pop_scope();
                    return Err(Diagnostic::new(
                        format!(
                            "refutable pattern in `let` destructuring ({})",
                            err.message
                        ),
                        *span,
                    )
                    .with_help("use `let <pattern> = <expr> else { ... }` or `case` for multi-variant patterns"));
                }
                let rest_block =
                    self.check_block_slice(&stmts[idx + 1..], tail, block_span, expected)?;
                self.pop_scope();

                if let Some(ref te) = rest_block.tail {
                    self.reject_raw_borrow_expr(te)?;
                }

                let arm0_diverges = stmts_diverge || typed_block_diverges(&rest_block);
                let arm0_ty = rest_block.ty.clone();
                let case_ty = if arm0_diverges {
                    Type::Never
                } else {
                    arm0_ty.clone()
                };
                let rest_span = rest_block.span;

                let case_expr = TypedExpr {
                    kind: TypedExprKind::Case {
                        scrutinee: Box::new(scrut_t),
                        scrutinee_borrowed: scrut_borrowed,
                        scrutinee_var: scrut_var,
                        arms: vec![TypedCaseArm {
                            pattern: typed_pat,
                            body: TypedExpr {
                                kind: TypedExprKind::Block(rest_block),
                                ty: arm0_ty,
                                span: rest_span,
                            },
                            span: *span,
                        }],
                    },
                    ty: case_ty,
                    span: block_span,
                };

                if let Some(exp) = expected {
                    self.unifier.unify(exp, &case_expr.ty, case_expr.span)?;
                }

                let final_ty = if arm0_diverges {
                    Type::Never
                } else {
                    self.unifier.resolve(&case_expr.ty)
                };
                return Ok(TypedBlock {
                    stmts: typed_stmts,
                    tail: Some(Box::new(case_expr)),
                    ty: final_ty,
                    span: block_span,
                });
            }

            if let Stmt::LetElse {
                pattern,
                value,
                else_body,
                span,
            } = s
            {
                let (scrut_t, scrut_borrowed, scrut_var) =
                    self.check_case_scrutinee(value, "`let ... else`")?;
                let scrut_ty = scrut_t.ty.clone();

                let else_typed = self.check_block(else_body, None)?;
                if !typed_block_diverges(&else_typed) {
                    return Err(Diagnostic::new(
                        "`else` branch of `let ... else` must diverge (using `return`, `break`, or `continue`)",
                        else_body.span,
                    ));
                }

                self.push_scope();
                let typed_pat = self.check_pattern(pattern, &scrut_ty, scrut_borrowed)?;
                let rest_block =
                    self.check_block_slice(&stmts[idx + 1..], tail, block_span, expected)?;
                self.pop_scope();

                if let Some(ref te) = rest_block.tail {
                    self.reject_raw_borrow_expr(te)?;
                }

                let arm0_diverges = stmts_diverge || typed_block_diverges(&rest_block);
                let arm0_ty = rest_block.ty.clone();
                let case_ty = if arm0_diverges {
                    Type::Never
                } else {
                    arm0_ty.clone()
                };
                let rest_span = rest_block.span;
                let else_span = else_typed.span;

                let case_expr = TypedExpr {
                    kind: TypedExprKind::Case {
                        scrutinee: Box::new(scrut_t),
                        scrutinee_borrowed: scrut_borrowed,
                        scrutinee_var: scrut_var,
                        arms: vec![
                            TypedCaseArm {
                                pattern: typed_pat,
                                body: TypedExpr {
                                    kind: TypedExprKind::Block(rest_block),
                                    ty: arm0_ty,
                                    span: rest_span,
                                },
                                span: *span,
                            },
                            TypedCaseArm {
                                pattern: TypedPattern {
                                    kind: TypedPatternKind::Wildcard,
                                    ty: self.unifier.resolve(&scrut_ty),
                                    span: else_span,
                                },
                                body: TypedExpr {
                                    kind: TypedExprKind::Block(else_typed),
                                    ty: Type::Never,
                                    span: else_span,
                                },
                                span: else_span,
                            },
                        ],
                    },
                    ty: case_ty,
                    span: block_span,
                };

                if let Some(exp) = expected {
                    self.unifier.unify(exp, &case_expr.ty, case_expr.span)?;
                }

                let final_ty = if arm0_diverges {
                    Type::Never
                } else {
                    self.unifier.resolve(&case_expr.ty)
                };
                self.pop_scope();
                return Ok(TypedBlock {
                    stmts: typed_stmts,
                    tail: Some(Box::new(case_expr)),
                    ty: final_ty,
                    span: block_span,
                });
            }

            let ts = self.check_stmt(s)?;
            if typed_stmt_diverges(&ts) {
                stmts_diverge = true;
            }
            typed_stmts.push(ts);
        }

        let (typed_tail, ty) = if let Some(tail_expr) = tail {
            let te = self.check_expr_expected(tail_expr, expected)?;
            let is_nil_exp =
                expected.is_some_and(|exp| matches!(self.unifier.resolve(exp), Type::Nil));
            if is_nil_exp && self.is_discardable_bool_expr(&te) {
                if matches!(
                    &te.kind,
                    TypedExprKind::Call {
                        callee: Callee::Builtin { .. },
                        ..
                    }
                ) {
                    typed_stmts.push(TypedStmt::Expr(te));
                    let ty = if stmts_diverge { Type::Never } else { Type::Nil };
                    self.pop_scope();
                    return Ok(TypedBlock {
                        stmts: typed_stmts,
                        tail: None,
                        ty,
                        span: block_span,
                    });
                }
                let coerced = self.coerce_discardable_bool_to_nil(te);
                let ty = if stmts_diverge { Type::Never } else { Type::Nil };
                self.pop_scope();
                return Ok(TypedBlock {
                    stmts: typed_stmts,
                    tail: Some(Box::new(coerced)),
                    ty,
                    span: block_span,
                });
            }
            if let Some(exp) = expected {
                self.unifier.unify(exp, &te.ty, te.span)?;
            }
            let ty = if stmts_diverge || typed_expr_diverges(&te) {
                Type::Never
            } else {
                self.unifier.resolve(&te.ty)
            };
            (Some(Box::new(te)), ty)
        } else {
            let block_ty = if stmts_diverge { Type::Never } else { Type::Nil };
            if let Some(exp) = expected {
                self.unifier.unify(exp, &block_ty, block_span)?;
            }
            (None, block_ty)
        };

        self.pop_scope();
        Ok(TypedBlock {
            stmts: typed_stmts,
            tail: typed_tail,
            ty,
            span: block_span,
        })
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<TypedStmt, Diagnostic> {
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            } => {
                let ann_opt = if let Some(te) = ty {
                    let mut allowed = HashSet::new();
                    Some(resolve_type_expr_in_fn(te, self.env, self.consts, &mut allowed)?)
                } else {
                    None
                };
                let mut val = self.check_expr_expected(value, ann_opt.as_ref())?;
                let is_plain_str_lit = matches!(val.kind, TypedExprKind::String(_));
                self.reject_raw_borrow_expr(&val)?;
                if let Some(ann) = ann_opt {
                    if ann == Type::StrView {
                        if let TypedExprKind::String(s) = val.kind {
                            val = TypedExpr {
                                kind: TypedExprKind::StrViewLit(s),
                                ty: Type::StrView,
                                span: val.span,
                            };
                        }
                    }
                    self.unifier.unify(&ann, &val.ty, *span)?;
                }
                val.ty = self.unifier.resolve(&val.ty);
                if val.ty.is_fn() {
                    return Err(Diagnostic::new(
                        "closures are second-class and can only be passed directly as function call arguments",
                        *span,
                    ));
                }
                if *mutable && val.ty.contains_second_class() {
                    return Err(Diagnostic::new(
                        format!(
                            "cannot declare mutable binding of second-class type `{}`",
                            val.ty.display()
                        ),
                        *span,
                    ));
                }
                check_no_chan_of_thread(&val.ty, self.env, *span)?;
                let id = self.fresh_var_id();
                if !*mutable && is_plain_str_lit && val.ty == Type::String {
                    self.str_lit_vars.insert(id);
                }
                let is_non_clonable_fn = match &val.kind {
                    TypedExprKind::OwnedClosure { captures, .. } => captures.iter().any(|c| {
                        let r = self.unifier.resolve(&c.ty);
                        self.env.contains_thread(&r) || self.env.contains_arena(&r)
                    }),
                    TypedExprKind::Var { id: src_id, .. } => {
                        self.non_clonable_fn_vars.contains(src_id)
                    }
                    _ => false,
                };
                if is_non_clonable_fn {
                    self.non_clonable_fn_vars.insert(id);
                }
                self.insert_binding(
                    name.clone(),
                    BindingInfo {
                        id,
                        ty: val.ty.clone(),
                        mode: ParamMode::Owned,
                        mutable: *mutable,
                    },
                );
                Ok(TypedStmt::Let {
                    id,
                    name: name.clone(),
                    mutable: *mutable,
                    ty: val.ty.clone(),
                    value: val,
                    span: *span,
                })
            }
            Stmt::Assign {
                target,
                value,
                span,
            } => {
                let info = self
                    .lookup_or_capture_binding(&target.root, target.span)
                    .ok_or_else(|| {
                        let mut diag =
                            Diagnostic::new(format!("undefined variable `{}`", target.root), target.span);
                        if let Some(sug) = self.suggest_var(&target.root) {
                            diag = diag.with_help(format!("did you mean `{}`?", sug));
                        }
                        diag
                    })?;
                if info.mode == ParamMode::Ref {
                    return Err(Diagnostic::new(
                        format!("cannot mutate through shared `&` borrow `{}`", target.root),
                        *span,
                    ));
                }
                let mut cur_ty = self.unifier.resolve(&info.ty);
                let mut steps = Vec::with_capacity(target.steps.len());
                for step in &target.steps {
                    match step {
                        PlaceStep::Field(field_name) => {
                            let (field_idx, field_ty) =
                                self.env.lookup_record_field(&cur_ty, field_name, target.span)?;
                            let resolved_fty = self.unifier.resolve(&field_ty);
                            steps.push(TypedPlaceStep::Field {
                                field_idx,
                                field_name: field_name.clone(),
                                field_ty: resolved_fty.clone(),
                            });
                            cur_ty = resolved_fty;
                        }
                        PlaceStep::Index(idx_expr) => {
                            let container_ty = self.unifier.resolve(&cur_ty);
                            let (index_t, index_borrow, kind, elem_ty) =
                                self.check_index_op(&container_ty, idx_expr, target.span)?;
                            if matches!(kind, IndexKind::StringByte | IndexKind::StrViewByte) {
                                return Err(Diagnostic::new(
                                    "cannot mutate bytes of `String` or `StrView` via indexing",
                                    *span,
                                ));
                            }
                            if kind == IndexKind::Slice {
                                return Err(Diagnostic::new(
                                    "cannot assign through immutable `Slice`",
                                    *span,
                                ));
                            }
                            let resolved_elem = self.unifier.resolve(&elem_ty);
                            steps.push(TypedPlaceStep::Index {
                                index: Box::new(index_t),
                                index_borrow,
                                kind,
                                container_ty,
                                elem_ty: resolved_elem.clone(),
                            });
                            cur_ty = resolved_elem;
                        }
                    }
                }
                let val = self.check_expr_expected(value, Some(&cur_ty))?;
                self.reject_raw_borrow_expr(&val)?;
                self.unifier.unify(&cur_ty, &val.ty, val.span)?;
                Ok(TypedStmt::Assign {
                    target_id: info.id,
                    target_name: target.root.clone(),
                    root_mode: info.mode,
                    steps,
                    value: val,
                    span: *span,
                })
            }
            Stmt::LetElse { .. } | Stmt::LetPat { .. } => unreachable!("handled in check_block_slice"),
            Stmt::While { cond, body, span } => {
                let cond_t = self.check_expr(cond)?;
                self.unifier.unify(&Type::Bool, &cond_t.ty, cond_t.span)?;
                self.loop_depth += 1;
                let body_res = self.check_block(body, Some(&Type::Nil));
                self.loop_depth -= 1;
                let body_t = body_res?;
                Ok(TypedStmt::While {
                    cond: cond_t,
                    body: body_t,
                    span: *span,
                })
            }
            Stmt::WhileLet {
                pattern,
                scrutinee,
                body,
                span,
            } => {
                let (scrut_t, scrut_borrowed, scrut_var) =
                    self.check_case_scrutinee(scrutinee, "`while let`")?;
                let scrut_ty = scrut_t.ty.clone();
                let scrut_span = scrutinee.span;

                self.push_scope();
                let typed_pat = self.check_pattern(pattern, &scrut_ty, scrut_borrowed)?;
                self.loop_depth += 1;
                let body_res = self.check_block(body, Some(&Type::Nil));
                self.loop_depth -= 1;
                self.pop_scope();
                let typed_body = body_res?;
                let body_span = typed_body.span;
                let arm_ty = typed_body.ty.clone();

                let case_expr = TypedExpr {
                    kind: TypedExprKind::Case {
                        scrutinee: Box::new(scrut_t),
                        scrutinee_borrowed: scrut_borrowed,
                        scrutinee_var: scrut_var,
                        arms: vec![
                            TypedCaseArm {
                                pattern: typed_pat,
                                body: TypedExpr {
                                    kind: TypedExprKind::Block(typed_body),
                                    ty: arm_ty,
                                    span: body_span,
                                },
                                span: *span,
                            },
                            TypedCaseArm {
                                pattern: TypedPattern {
                                    kind: TypedPatternKind::Wildcard,
                                    ty: self.unifier.resolve(&scrut_ty),
                                    span: scrut_span,
                                },
                                body: TypedExpr {
                                    kind: TypedExprKind::Break,
                                    ty: Type::Never,
                                    span: scrut_span,
                                },
                                span: scrut_span,
                            },
                        ],
                    },
                    ty: Type::Nil,
                    span: *span,
                };

                Ok(TypedStmt::While {
                    cond: TypedExpr {
                        kind: TypedExprKind::Bool(true),
                        ty: Type::Bool,
                        span: *span,
                    },
                    body: TypedBlock {
                        stmts: vec![TypedStmt::Expr(case_expr)],
                        tail: None,
                        ty: Type::Nil,
                        span: *span,
                    },
                    span: *span,
                })
            }
            Stmt::For {
                var,
                var_span,
                iter,
                body,
                span,
            } => self.check_for(var, *var_span, iter, body, *span),
            Stmt::Defer { expr, span } => {
                let prev_in_defer = self.in_defer;
                let prev_loop_depth = self.loop_depth;
                self.in_defer = true;
                self.loop_depth = 0;
                let expr_res = self.check_expr(expr);
                self.in_defer = prev_in_defer;
                self.loop_depth = prev_loop_depth;
                let expr_t = expr_res?;
                self.reject_raw_borrow_expr(&expr_t)?;
                Ok(TypedStmt::Defer {
                    expr: expr_t,
                    span: *span,
                })
            }
            Stmt::Expr(expr) => {
                let e = self.check_expr(expr)?;
                Ok(TypedStmt::Expr(e))
            }
        }
    }

    fn reject_raw_borrow_expr(&mut self, expr: &TypedExpr) -> Result<(), Diagnostic> {
        let resolved = self.unifier.resolve(&expr.ty);
        if self.env.is_copy(&resolved) {
            return Ok(());
        }
        match &expr.kind {
            TypedExprKind::Var { name, mode, .. } if *mode != ParamMode::Owned => {
                return Err(Diagnostic::new(
                    format!(
                        "cannot move owned value `{}` out of a `{}` borrow; use `clone(&{})` to make an owned copy",
                        name,
                        if *mode == ParamMode::Ref { "&" } else { "mut" },
                        name
                    ),
                    expr.span,
                )
                .with_help(format!("call `clone(&{})` to create an owned copy", name)));
            }
            TypedExprKind::FieldAccess { field_name, .. } => {
                return Err(Diagnostic::new(
                    format!(
                        "cannot move owned field `{}` out of record; borrow it with `&` or use `clone(&...)` or `case`",
                        field_name
                    ),
                    expr.span,
                ));
            }
            _ => {}
        }
        Ok(())
    }

    fn check_expr_expected(
        &mut self,
        expr: &Expr,
        expected: Option<&Type>,
    ) -> Result<TypedExpr, Diagnostic> {
        match &expr.kind {
            ExprKind::OwnedClosure {
                params,
                ret_type,
                body,
            } => self.check_owned_closure_expr(params, ret_type.as_ref(), body, expected, expr.span),
            ExprKind::Block(block) => {
                let tb = self.check_block(block, expected)?;
                let ty = tb.ty.clone();
                Ok(TypedExpr {
                    kind: TypedExprKind::Block(tb),
                    ty,
                    span: expr.span,
                })
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => self.check_if_expected(cond, then_branch, else_branch.as_deref(), expected, expr.span),
            _ => self.check_expr(expr),
        }
    }

    fn check_expr(&mut self, expr: &Expr) -> Result<TypedExpr, Diagnostic> {
        match &expr.kind {
            ExprKind::Int(v, suffix) => {
                let ty = match suffix {
                    Some(s) => {
                        let t = Type::from_int_suffix(*s);
                        check_int_range(&t, *v as i128, expr.span)?;
                        t
                    }
                    None => {
                        let t = self.unifier.fresh_int_var();
                        self.int_lit_checks.push((t.clone(), *v as i128, expr.span));
                        t
                    }
                };
                Ok(TypedExpr {
                    kind: TypedExprKind::Int(*v as i128),
                    ty,
                    span: expr.span,
                })
            }
            ExprKind::Float(v, suffix) => {
                let ty = match suffix {
                    Some(s) => Type::from_float_suffix(*s),
                    None => self.unifier.fresh_float_var(),
                };
                Ok(TypedExpr {
                    kind: TypedExprKind::Float(*v),
                    ty,
                    span: expr.span,
                })
            }
            ExprKind::Bool(v) => Ok(TypedExpr {
                kind: TypedExprKind::Bool(*v),
                ty: Type::Bool,
                span: expr.span,
            }),
            ExprKind::Nil => Ok(TypedExpr {
                kind: TypedExprKind::Nil,
                ty: Type::Nil,
                span: expr.span,
            }),
            ExprKind::String(s) => Ok(TypedExpr {
                kind: TypedExprKind::String(s.clone()),
                ty: Type::String,
                span: expr.span,
            }),
            ExprKind::Var(name) => {
                if let Some(info) = self.lookup_or_capture_binding(name, expr.span) {
                    Ok(TypedExpr {
                        kind: TypedExprKind::Var {
                            id: info.id,
                            name: name.clone(),
                            mode: info.mode,
                        },
                        ty: info.ty,
                        span: expr.span,
                    })
                } else if let Some((_, val)) = self.consts.get(name) {
                    Ok(const_val_to_typed_expr(val, expr.span))
                } else {
                    let mut diag =
                        Diagnostic::new(format!("undefined variable `{}`", name), expr.span);
                    if let Some(sug) = self.suggest_var(name) {
                        diag = diag.with_help(format!("did you mean `{}`?", sug));
                    }
                    Err(diag)
                }
            }
            ExprKind::Borrow { .. } => Err(Diagnostic::new(
                "borrows (`&` / `mut`) can only appear as function call arguments or `case` scrutinees",
                expr.span,
            )),
            ExprKind::Unary { op, expr: inner } => {
                if *op == UnaryOp::Neg {
                    if let ExprKind::Int(v, suffix) = &inner.kind {
                        let neg_val = -(*v as i128);
                        let ty = match suffix {
                            Some(s) => {
                                let t = Type::from_int_suffix(*s);
                                if !t.is_signed_int() {
                                    return Err(Diagnostic::new(
                                        format!("cannot negate unsigned integer type `{}`", t.display()),
                                        expr.span,
                                    ));
                                }
                                check_int_range(&t, neg_val, expr.span)?;
                                t
                            }
                            None => {
                                let t = self.unifier.fresh_int_var();
                                self.int_lit_checks.push((t.clone(), neg_val, expr.span));
                                self.neg_checks.push((t.clone(), expr.span));
                                t
                            }
                        };
                        return Ok(TypedExpr {
                            kind: TypedExprKind::Int(neg_val),
                            ty,
                            span: expr.span,
                        });
                    }
                }
                let inner_t = self.check_expr(inner)?;
                match op {
                    UnaryOp::Not => {
                        self.unifier.unify(&Type::Bool, &inner_t.ty, inner_t.span)?;
                        Ok(TypedExpr {
                            kind: TypedExprKind::Unary {
                                op: *op,
                                expr: Box::new(inner_t),
                            },
                            ty: Type::Bool,
                            span: expr.span,
                        })
                    }
                    UnaryOp::Neg => {
                        let r = self.unifier.resolve(&inner_t.ty);
                        if r.is_signed_int() || r.is_float() || r == Type::Never {
                            Ok(TypedExpr {
                                kind: TypedExprKind::Unary {
                                    op: *op,
                                    expr: Box::new(inner_t),
                                },
                                ty: r,
                                span: expr.span,
                            })
                        } else if matches!(r, Type::Var(_)) {
                            self.neg_checks.push((r.clone(), expr.span));
                            Ok(TypedExpr {
                                kind: TypedExprKind::Unary {
                                    op: *op,
                                    expr: Box::new(inner_t),
                                },
                                ty: r,
                                span: expr.span,
                            })
                        } else {
                            Err(Diagnostic::new(
                                format!("cannot negate value of type `{}`", r.display()),
                                expr.span,
                            ))
                        }
                    }
                }
            }
            ExprKind::Binary { op, lhs, rhs } => self.check_binary(*op, lhs, rhs, expr.span),
            ExprKind::StringInterp(parts) => self.check_string_interp(parts, expr.span),
            ExprKind::ArrayLit(elems) => self.check_array_lit(elems, expr.span),
            ExprKind::ArrayRepeat { value, len } => {
                self.check_array_repeat(value, len, expr.span)
            }
            ExprKind::Index { target, index } => self.check_index_expr(target, index, expr.span),
            ExprKind::Call { callee, args } => self.check_call(callee, args, expr.span),
            ExprKind::FieldAccess { target, field } => {
                self.check_field_access(target, field, expr.span)
            }
            ExprKind::Constructor { module, name, args } => {
                if let Some(pkg) = module {
                    return Err(Diagnostic::new(
                        format!("unknown package `{}` for constructor `{}`", pkg, name),
                        expr.span,
                    ));
                }
                if args.is_empty() {
                    if let Some((_, val)) = self.consts.get(name) {
                        return Ok(const_val_to_typed_expr(val, expr.span));
                    }
                }
                self.check_constructor(name, args, expr.span)
            }
            ExprKind::Case { scrutinee, arms } => self.check_case(scrutinee, arms, expr.span),
            ExprKind::Try(inner) => self.check_try(inner, expr.span),
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => self.check_if_expected(cond, then_branch, else_branch.as_deref(), None, expr.span),
            ExprKind::Block(block) => {
                let tb = self.check_block(block, None)?;
                let ty = tb.ty.clone();
                Ok(TypedExpr {
                    kind: TypedExprKind::Block(tb),
                    ty,
                    span: expr.span,
                })
            }
            ExprKind::Spawn(block) => self.check_spawn_expr(block, expr.span),
            ExprKind::Closure { .. } => Err(Diagnostic::new(
                "closures can only be passed directly as function call arguments",
                expr.span,
            )),
            ExprKind::OwnedClosure {
                params,
                ret_type,
                body,
            } => self.check_owned_closure_expr(params, ret_type.as_ref(), body, None, expr.span),
            ExprKind::ThreadScope(block) => self.check_thread_scope_expr(block, expr.span),
            ExprKind::Break => {
                if self.loop_depth == 0 {
                    return Err(Diagnostic::new(
                        "`break` can only be used inside a loop",
                        expr.span,
                    ));
                }
                Ok(TypedExpr {
                    kind: TypedExprKind::Break,
                    ty: Type::Never,
                    span: expr.span,
                })
            }
            ExprKind::Continue => {
                if self.loop_depth == 0 {
                    return Err(Diagnostic::new(
                        "`continue` can only be used inside a loop",
                        expr.span,
                    ));
                }
                Ok(TypedExpr {
                    kind: TypedExprKind::Continue,
                    ty: Type::Never,
                    span: expr.span,
                })
            }
            ExprKind::Return(value) => self.check_return_expr(value.as_deref(), expr.span),
        }
    }

    fn check_array_lit(&mut self, elems: &[Expr], span: Span) -> Result<TypedExpr, Diagnostic> {
        let elem_ty = self.unifier.fresh_var();
        let mut typed_elems = Vec::with_capacity(elems.len());
        for e in elems {
            let te = self.check_expr(e)?;
            self.reject_raw_borrow_expr(&te)?;
            self.unifier.unify(&elem_ty, &te.ty, te.span)?;
            typed_elems.push(te);
        }
        let resolved_elem = self.unifier.resolve(&elem_ty);
        self.no_view_checks.push((
            resolved_elem.clone(),
            span,
            "fixed-size array",
        ));
        let len = typed_elems.len();
        Ok(TypedExpr {
            kind: TypedExprKind::ArrayLit {
                elem_ty: resolved_elem.clone(),
                elems: typed_elems,
            },
            ty: Type::Array(Box::new(resolved_elem), len),
            span,
        })
    }

    fn check_array_repeat(
        &mut self,
        value: &Expr,
        len: &ArrayLen,
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let count = resolve_array_len(len, self.consts, span)?;
        let val_t = self.check_expr(value)?;
        self.reject_raw_borrow_expr(&val_t)?;
        let elem_ty = self.unifier.resolve(&val_t.ty);
        self.no_view_checks.push((
            elem_ty.clone(),
            val_t.span,
            "fixed-size array",
        ));
        self.copy_checks.push((
            elem_ty.clone(),
            val_t.span,
            "array repeat `[val; N]`",
        ));
        Ok(TypedExpr {
            kind: TypedExprKind::ArrayRepeat {
                elem_ty: elem_ty.clone(),
                value: Box::new(val_t),
                len: count,
            },
            ty: Type::Array(Box::new(elem_ty), count),
            span,
        })
    }

    fn check_index_expr(
        &mut self,
        target: &Expr,
        index: &Expr,
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let target_t = self.check_expr(target)?;
        let (index_t, index_borrow, kind, elem_ty) =
            self.check_index_op(&target_t.ty, index, span)?;
        Ok(TypedExpr {
            kind: TypedExprKind::Index {
                target: Box::new(target_t),
                index: Box::new(index_t),
                index_borrow,
                kind,
            },
            ty: elem_ty,
            span,
        })
    }

    fn check_field_access(
        &mut self,
        target: &Expr,
        field: &str,
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let target_t = self.check_expr(target)?;
        let resolved_target = self.unifier.resolve(&target_t.ty);
        let (field_idx, field_ty) = self.env.lookup_record_field(&resolved_target, field, span)?;
        Ok(TypedExpr {
            kind: TypedExprKind::FieldAccess {
                target: Box::new(target_t),
                field_idx,
                field_name: field.to_string(),
            },
            ty: field_ty,
            span,
        })
    }

    fn check_spawn_expr(&mut self, block: &Block, span: Span) -> Result<TypedExpr, Diagnostic> {
        let prev_ret = self.current_ret_type.clone();
        let prev_loop = self.loop_depth;
        let prev_in_defer = self.in_defer;
        let prev_ts = self.thread_scope_depth;
        let spawn_ret = self.unifier.fresh_var();
        self.current_ret_type = spawn_ret.clone();
        self.loop_depth = 0;
        self.in_defer = false;
        self.thread_scope_depth = None;
        self.spawn_frames.push(SpawnFrame {
            base_scope_depth: self.scopes.len(),
            enclosing_thread_scope_depth: prev_ts,
            captures: Vec::new(),
            captured_map: HashMap::new(),
        });
        let body_res = self.check_block(block, Some(&spawn_ret));
        let frame = self.spawn_frames.pop().unwrap();
        self.current_ret_type = prev_ret;
        self.loop_depth = prev_loop;
        self.in_defer = prev_in_defer;
        self.thread_scope_depth = prev_ts;
        let body = body_res?;
        let ret_resolved = self.unifier.resolve(&spawn_ret);
        Ok(TypedExpr {
            kind: TypedExprKind::Spawn {
                captures: frame.captures,
                body,
            },
            ty: Type::Thread(Box::new(ret_resolved)),
            span,
        })
    }

    fn check_thread_scope_expr(
        &mut self,
        block: &Block,
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let prev_ts = self.thread_scope_depth;
        self.thread_scope_depth = Some(self.scopes.len());
        let body_res = self.check_block(block, None);
        self.thread_scope_depth = prev_ts;
        let tb = body_res?;
        let ty = tb.ty.clone();
        self.scope_escape_checks
            .push((ty.clone(), span, "`thread.scope` result"));
        Ok(TypedExpr {
            kind: TypedExprKind::ThreadScope { body: tb },
            ty,
            span,
        })
    }

    fn check_return_expr(
        &mut self,
        value: Option<&Expr>,
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        if self.in_defer {
            return Err(Diagnostic::new("cannot `return` inside `defer`", span));
        }
        let expected = self.current_ret_type.clone();
        if self.thread_scope_depth.is_some() && self.spawn_frames.is_empty() {
            self.scope_escape_checks.push((
                expected.clone(),
                span,
                "early `return` inside `thread.scope`",
            ));
        }
        let val_t = if let Some(val_expr) = value {
            let e = self.check_expr_expected(val_expr, Some(&expected))?;
            self.reject_raw_borrow_expr(&e)?;
            self.unifier.unify(&expected, &e.ty, e.span)?;
            Some(Box::new(e))
        } else {
            self.unifier.unify(&expected, &Type::Nil, span)?;
            None
        };
        Ok(TypedExpr {
            kind: TypedExprKind::Return(val_t),
            ty: Type::Never,
            span,
        })
    }

    fn check_index_op(
        &mut self,
        target_ty: &Type,
        index: &Expr,
        span: Span,
    ) -> Result<(TypedExpr, Option<ArgPassMode>, IndexKind, Type), Diagnostic> {
        let resolved = self.unifier.resolve(target_ty);
        match resolved {
            Type::Vec(elem) => {
                let idx_t = self.check_expr(index)?;
                self.unifier.unify(&Type::Int, &idx_t.ty, idx_t.span)?;
                Ok((idx_t, None, IndexKind::Vec, *elem))
            }
            Type::Array(elem, n) => {
                let idx_t = self.check_expr(index)?;
                self.unifier.unify(&Type::Int, &idx_t.ty, idx_t.span)?;
                Ok((idx_t, None, IndexKind::Array(n), *elem))
            }
            Type::String => {
                let idx_t = self.check_expr(index)?;
                self.unifier.unify(&Type::Int, &idx_t.ty, idx_t.span)?;
                Ok((idx_t, None, IndexKind::StringByte, Type::Int))
            }
            Type::StrView => {
                let idx_t = self.check_expr(index)?;
                self.unifier.unify(&Type::Int, &idx_t.ty, idx_t.span)?;
                Ok((idx_t, None, IndexKind::StrViewByte, Type::Int))
            }
            Type::Slice(elem) => {
                let idx_t = self.check_expr(index)?;
                self.unifier.unify(&Type::Int, &idx_t.ty, idx_t.span)?;
                Ok((idx_t, None, IndexKind::Slice, *elem))
            }
            Type::Map(k, v) => {
                let arg = self.check_call_arg(index, ParamMode::Ref, &k)?;
                Ok((arg.expr, Some(arg.pass_mode), IndexKind::Map, *v))
            }
            Type::Pool(elem) => {
                let idx_t = self.check_expr(index)?;
                let expected_handle = Type::Handle(elem.clone());
                self.unifier.unify(&expected_handle, &idx_t.ty, idx_t.span)?;
                Ok((idx_t, None, IndexKind::Pool, *elem))
            }
            Type::Arena => {
                let idx_t = self.check_expr(index)?;
                let elem = self.unifier.fresh_var();
                let expected_ref = Type::ArenaRef(Box::new(elem.clone()));
                self.unifier.unify(&expected_ref, &idx_t.ty, idx_t.span)?;
                let resolved_elem = self.unifier.resolve(&elem);
                Ok((idx_t, None, IndexKind::Arena, resolved_elem))
            }
            other => Err(Diagnostic::new(
                format!("cannot index into value of type `{}`", other.display()),
                span,
            )),
        }
    }

    fn check_string_interp(
        &mut self,
        parts: &[InterpPart],
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let single_part = parts.len() == 1;
        let mut typed_parts = Vec::with_capacity(parts.len());
        for part in parts {
            match part {
                InterpPart::Lit(s) => {
                    if single_part {
                        typed_parts.push(TypedExpr {
                            kind: TypedExprKind::String(s.clone()),
                            ty: Type::String,
                            span,
                        });
                    } else {
                        typed_parts.push(TypedExpr {
                            kind: TypedExprKind::StrViewLit(s.clone()),
                            ty: Type::StrView,
                            span,
                        });
                    }
                }
                InterpPart::Expr(e) => {
                    let inner_expr = match &e.kind {
                        ExprKind::Borrow { mutable: true, .. } => {
                            return Err(Diagnostic::new(
                                "cannot use `mut` borrow inside string interpolation",
                                e.span,
                            ));
                        }
                        ExprKind::Borrow {
                            mutable: false,
                            inner,
                        } => inner.as_ref(),
                        _ => e,
                    };
                    let inner_t = self.check_expr(inner_expr)?;
                    let arg_ty = self.unifier.fresh_var();
                    let (deref_box, effective_ty) = self.maybe_deref_box(&inner_t.ty, &arg_ty);
                    let r_eff = self.unifier.resolve(&effective_ty);
                    let disp_ty = if r_eff == Type::Never {
                        Type::Nil
                    } else {
                        self.unifier.unify(&arg_ty, &r_eff, e.span)?;
                        arg_ty
                    };
                    let pass_mode = if extract_typed_place(&inner_t).is_some() {
                        ArgPassMode::BorrowRef
                    } else {
                        ArgPassMode::TempBorrow
                    };
                    typed_parts.push(TypedExpr {
                        kind: TypedExprKind::Call {
                            callee: Callee::Builtin {
                                kind: BuiltinFn::Display,
                                type_args: vec![disp_ty],
                            },
                            args: vec![TypedCallArg {
                                expr: inner_t,
                                pass_mode,
                                deref_box,
                                view_coercion: ViewCoercion::None,
                                param_mode: ParamMode::Ref,
                                span: e.span,
                            }],
                        },
                        ty: Type::String,
                        span: e.span,
                    });
                }
            }
        }
        let mut iter = typed_parts.into_iter();
        let Some(mut acc) = iter.next() else {
            return Ok(TypedExpr {
                kind: TypedExprKind::String(String::new()),
                ty: Type::String,
                span,
            });
        };
        for next in iter {
            let lhs_borrow = if acc.ty == Type::StrView {
                None
            } else {
                Some(ArgPassMode::TempBorrow)
            };
            let rhs_borrow = if next.ty == Type::StrView {
                None
            } else {
                Some(ArgPassMode::TempBorrow)
            };
            acc = TypedExpr {
                kind: TypedExprKind::Binary {
                    op: BinaryOp::Concat,
                    lhs: Box::new(acc),
                    rhs: Box::new(next),
                    lhs_borrow,
                    rhs_borrow,
                },
                ty: Type::String,
                span,
            };
        }
        Ok(acc)
    }

    fn check_concat_operand(
        &mut self,
        expr: TypedExpr,
    ) -> Result<(TypedExpr, Option<ArgPassMode>), Diagnostic> {
        if let TypedExprKind::String(s) = expr.kind {
            return Ok((
                TypedExpr {
                    kind: TypedExprKind::StrViewLit(s),
                    ty: Type::StrView,
                    span: expr.span,
                },
                None,
            ));
        }
        let resolved = self.unifier.resolve(&expr.ty);
        if resolved == Type::StrView {
            return Ok((expr, None));
        }
        self.unifier.unify(&Type::String, &expr.ty, expr.span)?;
        let mode = classify_auto_borrow(&expr);
        Ok((expr, Some(mode)))
    }

    fn check_binary(
        &mut self,
        op: BinaryOp,
        lhs: &Expr,
        rhs: &Expr,
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let lhs_t = self.check_expr(lhs)?;
        let rhs_t = self.check_expr(rhs)?;

        match op {
            BinaryOp::Concat => {
                let (lhs_out, lhs_borrow) = self.check_concat_operand(lhs_t)?;
                let (rhs_out, rhs_borrow) = self.check_concat_operand(rhs_t)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        lhs: Box::new(lhs_out),
                        rhs: Box::new(rhs_out),
                        lhs_borrow,
                        rhs_borrow,
                    },
                    ty: Type::String,
                    span,
                })
            }
            BinaryOp::And | BinaryOp::Or => {
                self.unifier.unify(&Type::Bool, &lhs_t.ty, lhs_t.span)?;
                self.unifier.unify(&Type::Bool, &rhs_t.ty, rhs_t.span)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        lhs: Box::new(lhs_t),
                        rhs: Box::new(rhs_t),
                        lhs_borrow: None,
                        rhs_borrow: None,
                    },
                    ty: Type::Bool,
                    span,
                })
            }
            BinaryOp::Eq | BinaryOp::NotEq => {
                let lt = self.unifier.resolve(&lhs_t.ty);
                let rt = self.unifier.resolve(&rhs_t.ty);
                if (lt == Type::StrView && rt == Type::String)
                    || (lt == Type::String && rt == Type::StrView)
                {
                    let (lhs_out, lhs_borrow) = self.check_concat_operand(lhs_t)?;
                    let (rhs_out, rhs_borrow) = self.check_concat_operand(rhs_t)?;
                    return Ok(TypedExpr {
                        kind: TypedExprKind::Binary {
                            op,
                            lhs: Box::new(lhs_out),
                            rhs: Box::new(rhs_out),
                            lhs_borrow,
                            rhs_borrow,
                        },
                        ty: Type::Bool,
                        span,
                    });
                }
                self.unifier.unify(&lhs_t.ty, &rhs_t.ty, span)?;
                let r = self.unifier.resolve(&lhs_t.ty);
                match r {
                    _ if r.is_numeric()
                        || matches!(r, Type::Bool | Type::StrView | Type::Never)
                        || self.unifier.is_int_var(&r)
                        || self.unifier.is_float_var(&r) =>
                    {
                        Ok(TypedExpr {
                            kind: TypedExprKind::Binary {
                                op,
                                lhs: Box::new(lhs_t),
                                rhs: Box::new(rhs_t),
                                lhs_borrow: None,
                                rhs_borrow: None,
                            },
                            ty: Type::Bool,
                            span,
                        })
                    }
                    _ if self.env.is_eq_type_pending(&r) => {
                        self.eq_checks.push((r, span));
                        let lhs_mode = classify_auto_borrow(&lhs_t);
                        let rhs_mode = classify_auto_borrow(&rhs_t);
                        Ok(TypedExpr {
                            kind: TypedExprKind::Binary {
                                op,
                                lhs: Box::new(lhs_t),
                                rhs: Box::new(rhs_t),
                                lhs_borrow: Some(lhs_mode),
                                rhs_borrow: Some(rhs_mode),
                            },
                            ty: Type::Bool,
                            span,
                        })
                    }
                    _ => Err(Diagnostic::new(
                        format!("`==` / `!=` is not supported for type `{}`", r.display()),
                        span,
                    )),
                }
            }
            BinaryOp::Lt | BinaryOp::LtEq | BinaryOp::Gt | BinaryOp::GtEq => {
                let lt = self.unifier.resolve(&lhs_t.ty);
                let rt = self.unifier.resolve(&rhs_t.ty);
                let is_str = |t: &Type| matches!(t, Type::String | Type::StrView);
                if is_str(&lt) && is_str(&rt) {
                    let (lhs_out, lhs_borrow) = self.check_concat_operand(lhs_t)?;
                    let (rhs_out, rhs_borrow) = self.check_concat_operand(rhs_t)?;
                    return Ok(TypedExpr {
                        kind: TypedExprKind::Binary {
                            op,
                            lhs: Box::new(lhs_out),
                            rhs: Box::new(rhs_out),
                            lhs_borrow,
                            rhs_borrow,
                        },
                        ty: Type::Bool,
                        span,
                    });
                }
                self.unifier.unify(&lhs_t.ty, &rhs_t.ty, span)?;
                let r = self.unifier.resolve(&lhs_t.ty);
                if !r.is_numeric() && r != Type::Never {
                    if matches!(r, Type::Var(_)) {
                        self.num_op_checks.push((r, span, "comparison operator"));
                    } else {
                        return Err(Diagnostic::new(
                            format!("comparison operator requires a numeric type, found `{}`", r.display()),
                            span,
                        ));
                    }
                }
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        lhs: Box::new(lhs_t),
                        rhs: Box::new(rhs_t),
                        lhs_borrow: None,
                        rhs_borrow: None,
                    },
                    ty: Type::Bool,
                    span,
                })
            }
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div => {
                self.unifier.unify(&lhs_t.ty, &rhs_t.ty, span)?;
                let r = self.unifier.resolve(&lhs_t.ty);
                if !r.is_numeric() && r != Type::Never {
                    if matches!(r, Type::Var(_)) {
                        self.num_op_checks.push((r.clone(), span, "arithmetic operator"));
                    } else {
                        return Err(Diagnostic::new(
                            format!("arithmetic operator requires a numeric type, found `{}`", r.display()),
                            span,
                        ));
                    }
                }
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        lhs: Box::new(lhs_t),
                        rhs: Box::new(rhs_t),
                        lhs_borrow: None,
                        rhs_borrow: None,
                    },
                    ty: r,
                    span,
                })
            }
            BinaryOp::Mod => {
                self.unifier.unify(&lhs_t.ty, &rhs_t.ty, span)?;
                let r = self.unifier.resolve(&lhs_t.ty);
                if !r.is_int() && r != Type::Never {
                    if matches!(r, Type::Var(_)) {
                        self.int_op_checks.push((r.clone(), span, "%"));
                    } else {
                        return Err(Diagnostic::new(
                            format!("`%` requires an integer type, found `{}`", r.display()),
                            span,
                        ));
                    }
                }
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        lhs: Box::new(lhs_t),
                        rhs: Box::new(rhs_t),
                        lhs_borrow: None,
                        rhs_borrow: None,
                    },
                    ty: r,
                    span,
                })
            }
        }
    }

    fn require_int_type(
        &mut self,
        ty: &Type,
        op_label: &'static str,
        noun: &str,
        span: Span,
    ) -> Result<(), Diagnostic> {
        if !ty.is_int() && *ty != Type::Never {
            if matches!(ty, Type::Var(_)) {
                self.int_op_checks.push((ty.clone(), span, op_label));
            } else {
                return Err(Diagnostic::new(
                    format!("`{}` {} integer type, found `{}`", op_label, noun, ty.display()),
                    span,
                ));
            }
        }
        Ok(())
    }

    fn reject_call_labels(args: &[CallArg], msg: &str) -> Result<(), Diagnostic> {
        for a in args {
            if let Some((_, lbl_span)) = &a.label {
                return Err(Diagnostic::new(msg, *lbl_span));
            }
        }
        Ok(())
    }

    fn resolve_user_call_args(
        &self,
        fn_name: &str,
        sig: &FnSig,
        args: &[CallArg],
        span: Span,
    ) -> Result<Vec<Expr>, Diagnostic> {
        let has_labels = args.iter().any(|a| a.label.is_some());
        let has_defaults = sig.param_defaults.iter().any(|d| d.is_some());
        if !has_labels && !has_defaults {
            if args.len() != sig.params.len() {
                return Err(Diagnostic::new(
                    format!(
                        "function `{}` expects {} argument(s), found {}",
                        fn_name,
                        sig.params.len(),
                        args.len()
                    ),
                    span,
                ));
            }
            return Ok(args.iter().map(|a| a.value.clone()).collect());
        }
        if sig.param_names.is_empty() {
            Self::reject_call_labels(
                args,
                "labeled arguments are only supported on user-defined functions",
            )?;
            return Err(Diagnostic::new(
                format!(
                    "function `{}` expects {} argument(s), found {}",
                    fn_name,
                    sig.params.len(),
                    args.len()
                ),
                span,
            ));
        }

        let mut slots: Vec<Option<Expr>> = vec![None; sig.params.len()];
        let mut seen_labeled = false;
        let mut pos_idx = 0usize;
        for arg in args {
            if let Some((lbl, lbl_span)) = &arg.label {
                seen_labeled = true;
                let idx = sig
                    .param_names
                    .iter()
                    .position(|n| n == lbl && !n.starts_with("__destruct_param_"))
                    .ok_or_else(|| {
                        let mut diag = Diagnostic::new(
                            format!("function `{}` has no parameter `{}`", fn_name, lbl),
                            *lbl_span,
                        );
                        let cands = sig
                            .param_names
                            .iter()
                            .filter(|n| !n.starts_with("__destruct_param_"))
                            .map(|s| s.as_str());
                        if let Some(sug) = suggest_closest(lbl, cands) {
                            diag = diag.with_help(format!("did you mean `{}`?", sug));
                        }
                        diag
                    })?;
                if slots[idx].is_some() {
                    return Err(Diagnostic::new(
                        format!("duplicate argument `{}` in call to `{}`", lbl, fn_name),
                        *lbl_span,
                    ));
                }
                slots[idx] = Some(arg.value.clone());
            } else {
                if seen_labeled {
                    return Err(Diagnostic::new(
                        "positional argument cannot follow a labeled argument",
                        arg.value.span,
                    ));
                }
                if pos_idx >= sig.params.len() {
                    return Err(Diagnostic::new(
                        format!(
                            "function `{}` takes at most {} argument(s), found {}",
                            fn_name,
                            sig.params.len(),
                            args.len()
                        ),
                        arg.value.span,
                    ));
                }
                slots[pos_idx] = Some(arg.value.clone());
                pos_idx += 1;
            }
        }

        let mut resolved = Vec::with_capacity(sig.params.len());
        for i in 0..sig.params.len() {
            if let Some(expr) = slots[i].take() {
                resolved.push(expr);
            } else if let Some(Some(def)) = sig.param_defaults.get(i) {
                resolved.push(def.clone());
            } else {
                return Err(Diagnostic::new(
                    format!(
                        "missing required argument `{}` in call to `{}`",
                        sig.param_names[i], fn_name
                    ),
                    span,
                ));
            }
        }
        Ok(resolved)
    }

    fn check_bit_call(
        &mut self,
        fn_name: &str,
        args: &[CallArg],
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        Self::reject_call_labels(
            args,
            "labeled arguments are only supported on user-defined functions",
        )?;
        let (kind, expected_args, op_label) = match fn_name {
            "bit.not" => (BuiltinFn::BitNot, 1, "bit.not"),
            "bit.and" => (BuiltinFn::BitAnd, 2, "bit.and"),
            "bit.or" => (BuiltinFn::BitOr, 2, "bit.or"),
            "bit.xor" => (BuiltinFn::BitXor, 2, "bit.xor"),
            "bit.shl" => (BuiltinFn::BitShl, 2, "bit.shl"),
            "bit.shr" => (BuiltinFn::BitShr, 2, "bit.shr"),
            _ => unreachable!(),
        };
        if args.len() != expected_args {
            return Err(Diagnostic::new(
                format!(
                    "function `{}` expects {} argument(s), found {}",
                    fn_name,
                    expected_args,
                    args.len()
                ),
                span,
            ));
        }

        if kind == BuiltinFn::BitNot {
            let ty_var = self.unifier.fresh_var();
            let arg = self.check_call_arg(&args[0].value, ParamMode::Owned, &ty_var)?;
            let r = self.unifier.resolve(&ty_var);
            self.require_int_type(&r, op_label, "requires an", args[0].value.span)?;
            let res_ty = if arg.expr.ty == Type::Never { Type::Never } else { r };
            return Ok(TypedExpr {
                kind: TypedExprKind::Call {
                    callee: Callee::Builtin {
                        kind,
                        type_args: Vec::new(),
                    },
                    args: vec![arg],
                },
                ty: res_ty,
                span,
            });
        }

        if matches!(kind, BuiltinFn::BitShl | BuiltinFn::BitShr) {
            let lhs_var = self.unifier.fresh_var();
            let rhs_var = self.unifier.fresh_var();
            let a0 = self.check_call_arg(&args[0].value, ParamMode::Owned, &lhs_var)?;
            let a1 = self.check_call_arg(&args[1].value, ParamMode::Owned, &rhs_var)?;
            let l = self.unifier.resolve(&lhs_var);
            let r = self.unifier.resolve(&rhs_var);
            self.require_int_type(&l, op_label, "requires an", args[0].value.span)?;
            self.require_int_type(&r, op_label, "shift amount must be an", args[1].value.span)?;
            let res_ty = if a0.expr.ty == Type::Never || a1.expr.ty == Type::Never {
                Type::Never
            } else {
                l
            };
            return Ok(TypedExpr {
                kind: TypedExprKind::Call {
                    callee: Callee::Builtin {
                        kind,
                        type_args: Vec::new(),
                    },
                    args: vec![a0, a1],
                },
                ty: res_ty,
                span,
            });
        }

        let ty_var = self.unifier.fresh_var();
        let a0 = self.check_call_arg(&args[0].value, ParamMode::Owned, &ty_var)?;
        let a1 = self.check_call_arg(&args[1].value, ParamMode::Owned, &ty_var)?;
        let r = self.unifier.resolve(&ty_var);
        self.require_int_type(&r, op_label, "requires an", span)?;
        let res_ty = if a0.expr.ty == Type::Never || a1.expr.ty == Type::Never {
            Type::Never
        } else {
            r
        };
        Ok(TypedExpr {
            kind: TypedExprKind::Call {
                callee: Callee::Builtin {
                    kind,
                    type_args: Vec::new(),
                },
                args: vec![a0, a1],
            },
            ty: res_ty,
            span,
        })
    }

    fn resolve_callee_name(&self, callee: &Expr) -> Result<String, Diagnostic> {
        match &callee.kind {
            ExprKind::Var(name) => Ok(name.clone()),
            ExprKind::FieldAccess { target, field } => {
                if let ExprKind::Var(mod_name) = &target.kind {
                    Ok(format!("{}.{}", mod_name, field))
                } else {
                    Err(Diagnostic::new("invalid function call target", callee.span))
                }
            }
            _ => Err(Diagnostic::new("invalid function call target", callee.span)),
        }
    }

    fn check_call(
        &mut self,
        callee: &Expr,
        args: &[CallArg],
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        if let Some(res) = self.try_check_closure_var_call(callee, args, span)? {
            return Ok(res);
        }
        let fn_name = self.resolve_callee_name(callee)?;
        if fn_name == "arr.as_slice" || fn_name == "arr.slice" {
            return self.check_arr_slice_call(&fn_name, args, span);
        }
        if fn_name == "assert" {
            return self.check_assert_call(args, span);
        }
        if fn_name == "assert_eq" || fn_name == "assert_ne" {
            return self.check_assert_eq_call(&fn_name, args, span);
        }
        if matches!(
            fn_name.as_str(),
            "bit.and" | "bit.or" | "bit.xor" | "bit.not" | "bit.shl" | "bit.shr"
        ) {
            return self.check_bit_call(&fn_name, args, span);
        }
        if let Some(target_ty) = numeric_cast_target(&fn_name) {
            Self::reject_call_labels(
                args,
                "labeled arguments are only supported on user-defined functions",
            )?;
            if args.len() != 1 {
                return Err(Diagnostic::new(
                    format!(
                        "function `{}` expects 1 argument, found {}",
                        fn_name,
                        args.len()
                    ),
                    span,
                ));
            }
            let src_var = self.unifier.fresh_var();
            let arg = self.check_call_arg(&args[0].value, ParamMode::Owned, &src_var)?;
            let resolved_src = self.unifier.resolve(&src_var);
            if !resolved_src.is_numeric() && resolved_src != Type::Never {
                if matches!(resolved_src, Type::Var(_)) {
                    self.num_cast_checks.push((resolved_src, args[0].value.span));
                } else {
                    return Err(Diagnostic::new(
                        format!(
                            "`{}` expects a numeric argument, found `{}`",
                            fn_name,
                            resolved_src.display()
                        ),
                        args[0].value.span,
                    ));
                }
            }
            return Ok(TypedExpr {
                kind: TypedExprKind::Call {
                    callee: Callee::Builtin {
                        kind: BuiltinFn::NumCast,
                        type_args: vec![target_ty.clone()],
                    },
                    args: vec![arg],
                },
                ty: target_ty,
                span,
            });
        }
        let sig = self
            .fns
            .get(&fn_name)
            .ok_or_else(|| {
                let mut diag = Diagnostic::new(format!("unknown function `{}`", fn_name), callee.span);
                if let Some(sug) = self.suggest_fn(&fn_name) {
                    diag = diag.with_help(format!("did you mean `{}`?", sug));
                }
                diag
            })?
            .clone();

        let ordered_args = self.resolve_user_call_args(&fn_name, &sig, args, span)?;

        let mut sub = HashMap::new();
        let mut inst_vars = Vec::new();
        for tp in &sig.type_params {
            let fv = self.unifier.fresh_var_with_origin(
                format!("unresolved type parameter `{}` introduced by call to `{}`", tp, fn_name),
                span,
            );
            sub.insert(tp.clone(), fv.clone());
            inst_vars.push(fv);
        }

        let is_once_closure_callee = matches!(
            sig.builtin,
            Some(
                BuiltinFn::MutexWith
                    | BuiltinFn::MutexTryWith
                    | BuiltinFn::ArenaScope
                    | BuiltinFn::OptionMap
                    | BuiltinFn::OptionAndThen
                    | BuiltinFn::OptionOrElse
                    | BuiltinFn::OptionUnwrapOrElse
                    | BuiltinFn::OptionOkOrElse
                    | BuiltinFn::ResultMap
                    | BuiltinFn::ResultMapErr
                    | BuiltinFn::ResultAndThen
                    | BuiltinFn::ResultUnwrapOrElse
                    | BuiltinFn::MapUpdate
            )
        );
        let mut typed_args = Vec::new();
        for (arg_expr, (param_mode, param_ty_raw)) in ordered_args.iter().zip(sig.params.iter()) {
            let expected_ty = param_ty_raw.substitute(&sub);
            let prev_once = self.allow_once_closure_move;
            self.allow_once_closure_move =
                is_once_closure_callee && matches!(param_ty_raw, Type::Fn { .. });
            let typed_arg_res = self.check_call_arg(arg_expr, *param_mode, &expected_ty);
            self.allow_once_closure_move = prev_once;
            typed_args.push(typed_arg_res?);
        }

        if matches!(sig.builtin, Some(BuiltinFn::Clone)) {
            if let Some(arg) = typed_args.first() {
                let non_clonable = match &arg.expr.kind {
                    TypedExprKind::Var { id, .. } => self.non_clonable_fn_vars.contains(id),
                    TypedExprKind::OwnedClosure { captures, .. } => captures.iter().any(|c| {
                        let r = self.unifier.resolve(&c.ty);
                        self.env.contains_thread(&r) || self.env.contains_arena(&r)
                    }),
                    _ => false,
                };
                if non_clonable {
                    return Err(Diagnostic::new(
                        "cannot `clone` `Fn` closure because it captures a non-clonable `Thread` or `Arena`",
                        span,
                    ));
                }
            }
        }
        self.record_call_checks(&sig, &inst_vars, span);
        if sig.builtin.is_none() && !inst_vars.is_empty() {
            self.pending_calls
                .push((fn_name.clone(), inst_vars.clone(), span));
        }

        let ret_ty = sig.ret_type.substitute(&sub);
        let callee_t = match sig.builtin {
            Some(kind) => Callee::Builtin {
                kind,
                type_args: inst_vars,
            },
            None => Callee::User {
                name: fn_name,
                type_args: inst_vars,
            },
        };

        Ok(TypedExpr {
            kind: TypedExprKind::Call {
                callee: callee_t,
                args: typed_args,
            },
            ty: ret_ty,
            span,
        })
    }

    fn try_check_closure_var_call(
        &mut self,
        callee: &Expr,
        args: &[CallArg],
        span: Span,
    ) -> Result<Option<TypedExpr>, Diagnostic> {
        if let ExprKind::Var(var_name) = &callee.kind {
            let Some(info) = self.lookup_or_capture_binding(var_name, callee.span) else {
                return Ok(None);
            };
            let resolved_cal = self.unifier.resolve(&info.ty);
            match resolved_cal {
                Type::Fn { params, ret } => {
                    Self::reject_call_labels(
                        args,
                        "labeled arguments are not supported on closure calls",
                    )?;
                    if args.len() != params.len() {
                        return Err(Diagnostic::new(
                            format!(
                                "closure `{}` expects {} argument(s), found {}",
                                var_name,
                                params.len(),
                                args.len()
                            ),
                            span,
                        ));
                    }
                    let mut typed_args = Vec::with_capacity(args.len());
                    for (arg, (pmode, pty)) in args.iter().zip(params.iter()) {
                        typed_args.push(self.check_call_arg(&arg.value, *pmode, pty)?);
                    }
                    return Ok(Some(TypedExpr {
                        kind: TypedExprKind::Call {
                            callee: Callee::ClosureVar {
                                id: info.id,
                                name: var_name.clone(),
                                mode: info.mode,
                            },
                            args: typed_args,
                        },
                        ty: *ret,
                        span,
                    }));
                }
                Type::OwnedFn { params, ret } => {
                    Self::reject_call_labels(
                        args,
                        "labeled arguments are not supported on closure calls",
                    )?;
                    if args.len() != params.len() {
                        return Err(Diagnostic::new(
                            format!(
                                "closure `{}` expects {} argument(s), found {}",
                                var_name,
                                params.len(),
                                args.len()
                            ),
                            span,
                        ));
                    }
                    let mut typed_args = Vec::with_capacity(args.len());
                    for (arg, (pmode, pty)) in args.iter().zip(params.iter()) {
                        typed_args.push(self.check_call_arg(&arg.value, *pmode, pty)?);
                    }
                    let callee_t = TypedExpr {
                        kind: TypedExprKind::Var {
                            id: info.id,
                            name: var_name.clone(),
                            mode: info.mode,
                        },
                        ty: Type::OwnedFn {
                            params: params.clone(),
                            ret: ret.clone(),
                        },
                        span: callee.span,
                    };
                    return Ok(Some(TypedExpr {
                        kind: TypedExprKind::OwnedClosureCall {
                            callee: Box::new(callee_t),
                            is_place: true,
                            args: typed_args,
                        },
                        ty: *ret,
                        span,
                    }));
                }
                _ => return Ok(None),
            }
        }

        let should_try_expr = match &callee.kind {
            ExprKind::FieldAccess { target, field } => {
                if let ExprKind::Var(mod_name) = &target.kind {
                    let local_ty = self
                        .lookup_binding_with_depth(mod_name)
                        .map(|(_, info)| info.ty.clone())
                        .or_else(|| self.consts.get(mod_name).map(|c| c.0.clone()));
                    let Some(lty) = local_ty else {
                        return Ok(None);
                    };
                    let qname = format!("{}.{}", mod_name, field);
                    let is_known_mod_fn = self.fns.contains_key(&qname)
                        || matches!(
                            qname.as_str(),
                            "arr.as_slice"
                                | "arr.slice"
                                | "bit.and"
                                | "bit.or"
                                | "bit.xor"
                                | "bit.not"
                                | "bit.shl"
                                | "bit.shr"
                        );
                    if is_known_mod_fn {
                        let resolved_lty = self.unifier.resolve(&lty);
                        let has_field = matches!(
                            &resolved_lty,
                            Type::Adt { name, .. }
                                if self.env.types.get(name).is_some_and(|sig| {
                                    sig.variants.len() == 1
                                        && sig
                                            .variants[0]
                                            .field_names
                                            .iter()
                                            .any(|fnm| fnm.as_deref() == Some(field.as_str()))
                                })
                        );
                        if !has_field {
                            return Ok(None);
                        }
                    }
                }
                true
            }
            ExprKind::Index { .. }
            | ExprKind::Call { .. }
            | ExprKind::Block(_)
            | ExprKind::If { .. }
            | ExprKind::Case { .. }
            | ExprKind::OwnedClosure { .. } => true,
            _ => false,
        };
        if !should_try_expr {
            return Ok(None);
        }

        let callee_t = self.check_expr(callee)?;
        let resolved_cal = self.unifier.resolve(&callee_t.ty);
        let Type::OwnedFn { params, ret } = resolved_cal else {
            return Err(Diagnostic::new(
                format!(
                    "expected function value of type `Fn(...)`, found `{}`",
                    resolved_cal.display()
                ),
                callee.span,
            ));
        };
        Self::reject_call_labels(
            args,
            "labeled arguments are not supported on closure calls",
        )?;
        if args.len() != params.len() {
            return Err(Diagnostic::new(
                format!(
                    "closure expects {} argument(s), found {}",
                    params.len(),
                    args.len()
                ),
                span,
            ));
        }
        let mut typed_args = Vec::with_capacity(args.len());
        for (arg, (pmode, pty)) in args.iter().zip(params.iter()) {
            typed_args.push(self.check_call_arg(&arg.value, *pmode, pty)?);
        }
        let is_place = extract_typed_place(&callee_t).is_some();
        Ok(Some(TypedExpr {
            kind: TypedExprKind::OwnedClosureCall {
                callee: Box::new(callee_t),
                is_place,
                args: typed_args,
            },
            ty: *ret,
            span,
        }))
    }

    fn record_call_checks(&mut self, sig: &FnSig, inst_vars: &[Type], span: Span) {
        if let Some(idx) = sig.require_copy_param {
            if let Some(ty) = inst_vars.get(idx) {
                let label = match sig.builtin {
                    Some(BuiltinFn::MapGet) => "map.get",
                    Some(BuiltinFn::SliceGet) => "slice.get",
                    Some(BuiltinFn::PoolGet) => "pool.get",
                    Some(BuiltinFn::ArenaGet) => "arena.get",
                    Some(BuiltinFn::ArenaAllocRepeat) => "arena.alloc_repeat",
                    Some(BuiltinFn::ArenaTryAllocRepeat) => "arena.try_alloc_repeat",
                    Some(BuiltinFn::ArenaSliceGet) => "arena.slice_get",
                    Some(BuiltinFn::MutexGet) => "mutex.get",
                    _ => "vec.get",
                };
                self.copy_checks.push((ty.clone(), span, label));
            }
        }
        let check_no_views = match sig.builtin {
            None => true,
            Some(BuiltinFn::Debug | BuiltinFn::Echo | BuiltinFn::Display) => false,
            Some(_) => !inst_vars.is_empty(),
        };
        if check_no_views {
            let label = match sig.builtin {
                None => "generic function",
                Some(BuiltinFn::Clone) => "clone",
                Some(BuiltinFn::MemSwap) => "mem.swap",
                Some(BuiltinFn::MemReplace) => "mem.replace",
                Some(BuiltinFn::ArenaScope) => "arena.scope",
                Some(_) => "container or slice operation",
            };
            for tv in inst_vars {
                self.no_view_checks.push((tv.clone(), span, label));
            }
        }
        if matches!(
            sig.builtin,
            Some(
                BuiltinFn::MapNew
                    | BuiltinFn::MapWithCapacity
                    | BuiltinFn::MapSet
                    | BuiltinFn::MapHas
                    | BuiltinFn::MapGet
                    | BuiltinFn::MapGetClone
                    | BuiltinFn::MapRemove
                    | BuiltinFn::MapClear
                    | BuiltinFn::MapLen
                    | BuiltinFn::MapIsEmpty
                    | BuiltinFn::MapKeys
                    | BuiltinFn::MapValues
                    | BuiltinFn::MapEach
                    | BuiltinFn::MapUpdate
            )
        ) {
            if let Some(kty) = inst_vars.first() {
                self.map_key_checks.push((kty.clone(), span));
            }
        }
        if matches!(sig.builtin, Some(BuiltinFn::VecContains)) {
            if let Some(ty) = inst_vars.first() {
                self.eq_checks.push((ty.clone(), span));
            }
        }
        if matches!(
            sig.builtin,
            Some(
                BuiltinFn::Clone
                    | BuiltinFn::PoolGetClone
                    | BuiltinFn::VecGetClone
                    | BuiltinFn::VecExtendSlice
                    | BuiltinFn::VecFilter
                    | BuiltinFn::VecFind
                    | BuiltinFn::MutexGetClone
                    | BuiltinFn::SliceGetClone
                    | BuiltinFn::SliceToVec
                    | BuiltinFn::ArenaGetClone
                    | BuiltinFn::ArenaSliceGetClone
                    | BuiltinFn::ArenaAllocSlice
                    | BuiltinFn::ArenaTryAllocSlice
            )
        ) {
            if let Some(ty) = inst_vars.first() {
                self.clone_checks.push((ty.clone(), span));
            }
        }
        if matches!(sig.builtin, Some(BuiltinFn::MapGetClone | BuiltinFn::MapValues)) {
            if let Some(ty) = inst_vars.get(1) {
                self.clone_checks.push((ty.clone(), span));
            }
        }
        if matches!(
            sig.builtin,
            Some(
                BuiltinFn::ArenaAlloc
                    | BuiltinFn::ArenaTryAlloc
                    | BuiltinFn::ArenaAllocSlice
                    | BuiltinFn::ArenaTryAllocSlice
                    | BuiltinFn::ArenaAllocRepeat
                    | BuiltinFn::ArenaTryAllocRepeat
                    | BuiltinFn::ArenaSet
                    | BuiltinFn::ArenaSliceSet
            )
        ) {
            if let Some(ety) = inst_vars.first() {
                self.arena_elem_checks.push((ety.clone(), span));
            }
        }
        if matches!(
            sig.builtin,
            Some(
                BuiltinFn::ChanNew
                    | BuiltinFn::ChanUnbounded
                    | BuiltinFn::ChanSend
                    | BuiltinFn::ChanRecv
                    | BuiltinFn::ChanClose
            )
        ) {
            if let Some(ety) = inst_vars.first() {
                self.chan_elem_checks.push((ety.clone(), span));
            }
        }
        if matches!(
            sig.builtin,
            Some(
                BuiltinFn::MutexNew
                    | BuiltinFn::MutexWith
                    | BuiltinFn::MutexTryWith
                    | BuiltinFn::MutexGet
                    | BuiltinFn::MutexGetClone
                    | BuiltinFn::MutexSet
                    | BuiltinFn::MutexReplace
            )
        ) {
            if let Some(ety) = inst_vars.first() {
                self.mutex_elem_checks.push((ety.clone(), span));
            }
        }
    }

    fn check_arr_slice_call(
        &mut self,
        fn_name: &str,
        args: &[CallArg],
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        Self::reject_call_labels(
            args,
            "labeled arguments are only supported on user-defined functions",
        )?;
        let is_range = fn_name == "arr.slice";
        let expected_len = if is_range { 3 } else { 1 };
        if args.len() != expected_len {
            return Err(Diagnostic::new(
                format!(
                    "function `{}` expects {} argument(s), found {}",
                    fn_name,
                    expected_len,
                    args.len()
                ),
                span,
            ));
        }
        let arr_var = self.unifier.fresh_var();
        let arr_arg = self.check_call_arg(&args[0].value, ParamMode::Ref, &arr_var)?;
        let resolved_arr = self.unifier.resolve(&arr_var);
        let Type::Array(elem_ty, n) = resolved_arr else {
            return Err(Diagnostic::new(
                format!(
                    "`{}` expects a fixed-size array `[T; N]`, found `{}`",
                    fn_name,
                    resolved_arr.display()
                ),
                args[0].value.span,
            ));
        };
        let mut typed_args = vec![arr_arg];
        if is_range {
            typed_args.push(self.check_call_arg(&args[1].value, ParamMode::Owned, &Type::Int)?);
            typed_args.push(self.check_call_arg(&args[2].value, ParamMode::Owned, &Type::Int)?);
        }
        let kind = if is_range {
            BuiltinFn::ArrSlice
        } else {
            BuiltinFn::ArrAsSlice
        };
        Ok(TypedExpr {
            kind: TypedExprKind::Call {
                callee: Callee::Builtin {
                    kind,
                    type_args: vec![Type::Array(elem_ty.clone(), n)],
                },
                args: typed_args,
            },
            ty: Type::Slice(elem_ty),
            span,
        })
    }

    fn check_assert_call(
        &mut self,
        args: &[CallArg],
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        Self::reject_call_labels(
            args,
            "labeled arguments are only supported on user-defined functions",
        )?;
        if args.len() != 1 && args.len() != 2 {
            return Err(Diagnostic::new(
                format!("function `assert` expects 1 or 2 arguments, found {}", args.len()),
                span,
            ));
        }
        let cond_arg = self.check_call_arg(&args[0].value, ParamMode::Owned, &Type::Bool)?;
        let mut typed_args = vec![cond_arg];
        if args.len() == 2 {
            typed_args.push(self.check_call_arg(&args[1].value, ParamMode::Owned, &Type::StrView)?);
        }
        Ok(TypedExpr {
            kind: TypedExprKind::Call {
                callee: Callee::Builtin {
                    kind: BuiltinFn::Assert,
                    type_args: Vec::new(),
                },
                args: typed_args,
            },
            ty: Type::Nil,
            span,
        })
    }

    fn check_assert_eq_operand(
        &mut self,
        fn_name: &str,
        arg: &Expr,
    ) -> Result<TypedExpr, Diagnostic> {
        match &arg.kind {
            ExprKind::Borrow { mutable: true, .. } => Err(Diagnostic::new(
                format!("cannot use `mut` borrow in `{}`", fn_name),
                arg.span,
            )),
            ExprKind::Borrow {
                mutable: false,
                inner,
            } => self.check_expr(inner),
            _ => self.check_expr(arg),
        }
    }

    fn to_assert_str_view_arg(&self, expr: TypedExpr) -> TypedCallArg {
        let span = expr.span;
        if let TypedExprKind::String(s) = expr.kind {
            return TypedCallArg {
                expr: TypedExpr {
                    kind: TypedExprKind::StrViewLit(s),
                    ty: Type::StrView,
                    span,
                },
                pass_mode: ArgPassMode::Move,
                deref_box: false,
                view_coercion: ViewCoercion::None,
                param_mode: ParamMode::Owned,
                span,
            };
        }
        if expr.ty == Type::StrView {
            return TypedCallArg {
                expr,
                pass_mode: ArgPassMode::Move,
                deref_box: false,
                view_coercion: ViewCoercion::None,
                param_mode: ParamMode::Owned,
                span,
            };
        }
        let pass_mode = classify_auto_borrow(&expr);
        TypedCallArg {
            expr,
            pass_mode,
            deref_box: false,
            view_coercion: ViewCoercion::StrToView,
            param_mode: ParamMode::Owned,
            span,
        }
    }

    fn check_assert_eq_call(
        &mut self,
        fn_name: &str,
        args: &[CallArg],
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        Self::reject_call_labels(
            args,
            "labeled arguments are only supported on user-defined functions",
        )?;
        if args.len() != 2 {
            return Err(Diagnostic::new(
                format!("function `{}` expects 2 argument(s), found {}", fn_name, args.len()),
                span,
            ));
        }
        let kind = if fn_name == "assert_eq" {
            BuiltinFn::AssertEq
        } else {
            BuiltinFn::AssertNe
        };
        let lhs_t = self.check_assert_eq_operand(fn_name, &args[0].value)?;
        let rhs_t = self.check_assert_eq_operand(fn_name, &args[1].value)?;
        let lt = self.unifier.resolve(&lhs_t.ty);
        let rt = self.unifier.resolve(&rhs_t.ty);
        if (lt == Type::StrView && rt == Type::String)
            || (lt == Type::String && rt == Type::StrView)
        {
            let a0 = self.to_assert_str_view_arg(lhs_t);
            let a1 = self.to_assert_str_view_arg(rhs_t);
            return Ok(TypedExpr {
                kind: TypedExprKind::Call {
                    callee: Callee::Builtin {
                        kind,
                        type_args: vec![Type::StrView],
                    },
                    args: vec![a0, a1],
                },
                ty: Type::Nil,
                span,
            });
        }
        self.unifier.unify(&lhs_t.ty, &rhs_t.ty, span)?;
        let eq_ty = if self.unifier.resolve(&lhs_t.ty) == Type::Never {
            rhs_t.ty.clone()
        } else {
            lhs_t.ty.clone()
        };
        let r = self.unifier.resolve(&eq_ty);
        if !(r.is_numeric()
            || matches!(r, Type::Bool | Type::StrView | Type::Never)
            || self.unifier.is_int_var(&r)
            || self.unifier.is_float_var(&r))
        {
            if self.env.is_eq_type_pending(&r) {
                self.eq_checks.push((r.clone(), span));
            } else {
                return Err(Diagnostic::new(
                    format!("`{}` is not supported for type `{}`", fn_name, r.display()),
                    span,
                ));
            }
        }
        let typed_args = if r == Type::StrView {
            vec![
                TypedCallArg {
                    span: lhs_t.span,
                    expr: lhs_t,
                    pass_mode: ArgPassMode::Move,
                    deref_box: false,
                    view_coercion: ViewCoercion::None,
                    param_mode: ParamMode::Owned,
                },
                TypedCallArg {
                    span: rhs_t.span,
                    expr: rhs_t,
                    pass_mode: ArgPassMode::Move,
                    deref_box: false,
                    view_coercion: ViewCoercion::None,
                    param_mode: ParamMode::Owned,
                },
            ]
        } else {
            let m0 = classify_auto_borrow(&lhs_t);
            let m1 = classify_auto_borrow(&rhs_t);
            vec![
                TypedCallArg {
                    span: lhs_t.span,
                    expr: lhs_t,
                    pass_mode: m0,
                    deref_box: false,
                    view_coercion: ViewCoercion::None,
                    param_mode: ParamMode::Ref,
                },
                TypedCallArg {
                    span: rhs_t.span,
                    expr: rhs_t,
                    pass_mode: m1,
                    deref_box: false,
                    view_coercion: ViewCoercion::None,
                    param_mode: ParamMode::Ref,
                },
            ]
        };
        Ok(TypedExpr {
            kind: TypedExprKind::Call {
                callee: Callee::Builtin {
                    kind,
                    type_args: vec![eq_ty],
                },
                args: typed_args,
            },
            ty: Type::Nil,
            span,
        })
    }

    fn check_call_arg(
        &mut self,
        arg: &Expr,
        param_mode: ParamMode,
        expected_ty: &Type,
    ) -> Result<TypedCallArg, Diagnostic> {
        if param_mode == ParamMode::Owned {
            let resolved_exp = self.unifier.resolve(expected_ty);
            if resolved_exp == Type::StrView {
                return self.check_str_view_call_arg(arg, expected_ty);
            }
            if let Type::Slice(elem_expected) = resolved_exp {
                return self.check_slice_call_arg(arg, expected_ty, &elem_expected);
            }
        }
        match (param_mode, &arg.kind) {
            (ParamMode::Owned, ExprKind::Borrow { mutable, .. }) => Err(Diagnostic::new(
                format!(
                    "parameter expects an owned value, not a `{}` borrow",
                    if *mutable { "mut" } else { "&" }
                ),
                arg.span,
            )),
            (ParamMode::Owned, ExprKind::Closure { params, ret_type, body }) => {
                self.check_closure_expr(params, ret_type.as_ref(), body, expected_ty, arg.span)
            }
            (ParamMode::Owned, _) => {
                let expr_t = self.check_expr_expected(arg, Some(expected_ty))?;
                self.reject_raw_borrow_expr(&expr_t)?;
                self.unifier.unify(expected_ty, &expr_t.ty, arg.span)?;
                Ok(TypedCallArg {
                    expr: expr_t,
                    pass_mode: ArgPassMode::Move,
                    deref_box: false,
                    view_coercion: ViewCoercion::None,
                    param_mode,
                    span: arg.span,
                })
            }
            (ParamMode::Ref, _) => self.check_ref_call_arg(arg, expected_ty),
            (ParamMode::Mut, _) => self.check_mut_call_arg(arg, expected_ty),
        }
    }

    fn check_str_view_call_arg(
        &mut self,
        arg: &Expr,
        expected_ty: &Type,
    ) -> Result<TypedCallArg, Diagnostic> {
        match &arg.kind {
            ExprKind::Borrow { mutable: true, .. } => Err(Diagnostic::new(
                "parameter expects `StrView`, not a `mut` borrow",
                arg.span,
            )),
            ExprKind::String(s) => Ok(TypedCallArg {
                expr: TypedExpr {
                    kind: TypedExprKind::StrViewLit(s.clone()),
                    ty: Type::StrView,
                    span: arg.span,
                },
                pass_mode: ArgPassMode::Move,
                deref_box: false,
                view_coercion: ViewCoercion::None,
                param_mode: ParamMode::Owned,
                span: arg.span,
            }),
            ExprKind::Borrow {
                mutable: false,
                inner,
            } => {
                if let ExprKind::String(s) = &inner.kind {
                    return Ok(TypedCallArg {
                        expr: TypedExpr {
                            kind: TypedExprKind::StrViewLit(s.clone()),
                            ty: Type::StrView,
                            span: arg.span,
                        },
                        pass_mode: ArgPassMode::Move,
                        deref_box: false,
                        view_coercion: ViewCoercion::None,
                        param_mode: ParamMode::Owned,
                        span: arg.span,
                    });
                }
                let inner_t = self.check_expr(inner)?;
                let (deref_box, effective_ty) = self.maybe_deref_box(&inner_t.ty, &Type::String);
                self.unifier.unify(&Type::String, &effective_ty, arg.span)?;
                let pass_mode = if extract_typed_place(&inner_t).is_some() {
                    ArgPassMode::BorrowRef
                } else {
                    ArgPassMode::TempBorrow
                };
                Ok(TypedCallArg {
                    expr: inner_t,
                    pass_mode,
                    deref_box,
                    view_coercion: ViewCoercion::StrToView,
                    param_mode: ParamMode::Owned,
                    span: arg.span,
                })
            }
            _ => {
                let expr_t = self.check_expr(arg)?;
                let resolved = self.unifier.resolve(&expr_t.ty);
                if resolved == Type::StrView {
                    return Ok(TypedCallArg {
                        expr: expr_t,
                        pass_mode: ArgPassMode::Move,
                        deref_box: false,
                        view_coercion: ViewCoercion::None,
                        param_mode: ParamMode::Owned,
                        span: arg.span,
                    });
                }
                let (deref_box, effective_ty) = self.maybe_deref_box(&expr_t.ty, &Type::String);
                if self.unifier.resolve(&effective_ty) == Type::String {
                    if !deref_box {
                        if let TypedExprKind::String(s) = expr_t.kind {
                            return Ok(TypedCallArg {
                                expr: TypedExpr {
                                    kind: TypedExprKind::StrViewLit(s),
                                    ty: Type::StrView,
                                    span: arg.span,
                                },
                                pass_mode: ArgPassMode::Move,
                                deref_box: false,
                                view_coercion: ViewCoercion::None,
                                param_mode: ParamMode::Owned,
                                span: arg.span,
                            });
                        }
                    }
                    if let Some((id, name, mode, path)) = extract_typed_place(&expr_t) {
                        if mode == ParamMode::Owned && !(path.is_empty() && self.str_lit_vars.contains(&id)) {
                            let hint = if path.is_empty() {
                                format!(
                                    "cannot pass owned variable `{}` to `StrView` parameter without `&` (write `&{}`)",
                                    name, name
                                )
                            } else {
                                "cannot pass owned record field to `StrView` parameter without `&`".into()
                            };
                            return Err(Diagnostic::new(hint, arg.span));
                        }
                        return Ok(TypedCallArg {
                            expr: expr_t,
                            pass_mode: ArgPassMode::BorrowRef,
                            deref_box,
                            view_coercion: ViewCoercion::StrToView,
                            param_mode: ParamMode::Owned,
                            span: arg.span,
                        });
                    }
                    return Ok(TypedCallArg {
                        expr: expr_t,
                        pass_mode: ArgPassMode::TempBorrow,
                        deref_box,
                        view_coercion: ViewCoercion::StrToView,
                        param_mode: ParamMode::Owned,
                        span: arg.span,
                    });
                }
                self.reject_raw_borrow_expr(&expr_t)?;
                self.unifier.unify(expected_ty, &expr_t.ty, arg.span)?;
                Ok(TypedCallArg {
                    expr: expr_t,
                    pass_mode: ArgPassMode::Move,
                    deref_box: false,
                    view_coercion: ViewCoercion::None,
                    param_mode: ParamMode::Owned,
                    span: arg.span,
                })
            }
        }
    }

    fn check_slice_call_arg(
        &mut self,
        arg: &Expr,
        expected_ty: &Type,
        elem_expected: &Type,
    ) -> Result<TypedCallArg, Diagnostic> {
        match &arg.kind {
            ExprKind::Borrow { mutable: true, .. } => Err(Diagnostic::new(
                "parameter expects `Slice`, not a `mut` borrow",
                arg.span,
            )),
            ExprKind::Borrow {
                mutable: false,
                inner,
            } => {
                let inner_t = self.check_expr(inner)?;
                let (deref_box, effective_ty) = self.maybe_deref_box(&inner_t.ty, expected_ty);
                let vc = match self.unifier.resolve(&effective_ty) {
                    Type::Vec(elem_actual) => {
                        self.unifier.unify(elem_expected, &elem_actual, arg.span)?;
                        ViewCoercion::VecToSlice
                    }
                    Type::Array(elem_actual, n) => {
                        self.unifier.unify(elem_expected, &elem_actual, arg.span)?;
                        ViewCoercion::ArrToSlice(n)
                    }
                    _ => {
                        self.unifier.unify(expected_ty, &effective_ty, arg.span)?;
                        ViewCoercion::None
                    }
                };
                let pass_mode = if extract_typed_place(&inner_t).is_some() {
                    ArgPassMode::BorrowRef
                } else {
                    ArgPassMode::TempBorrow
                };
                Ok(TypedCallArg {
                    expr: inner_t,
                    pass_mode,
                    deref_box,
                    view_coercion: vc,
                    param_mode: ParamMode::Owned,
                    span: arg.span,
                })
            }
            _ => {
                let expr_t = self.check_expr(arg)?;
                if let Type::Slice(elem_actual) = self.unifier.resolve(&expr_t.ty) {
                    self.unifier.unify(elem_expected, &elem_actual, arg.span)?;
                    return Ok(TypedCallArg {
                        expr: expr_t,
                        pass_mode: ArgPassMode::Move,
                        deref_box: false,
                        view_coercion: ViewCoercion::None,
                        param_mode: ParamMode::Owned,
                        span: arg.span,
                    });
                }
                let (deref_box, effective_ty) = self.maybe_deref_box(&expr_t.ty, expected_ty);
                let vc = match self.unifier.resolve(&effective_ty) {
                    Type::Vec(elem_actual) => {
                        self.unifier.unify(elem_expected, &elem_actual, arg.span)?;
                        Some(ViewCoercion::VecToSlice)
                    }
                    Type::Array(elem_actual, n) => {
                        self.unifier.unify(elem_expected, &elem_actual, arg.span)?;
                        Some(ViewCoercion::ArrToSlice(n))
                    }
                    _ => None,
                };
                if let Some(vc) = vc {
                    if let Some((_, name, mode, path)) = extract_typed_place(&expr_t) {
                        if mode == ParamMode::Owned {
                            let hint = if path.is_empty() {
                                format!(
                                    "cannot pass owned variable `{}` to `Slice` parameter without `&` (write `&{}`)",
                                    name, name
                                )
                            } else {
                                "cannot pass owned record field to `Slice` parameter without `&`".into()
                            };
                            return Err(Diagnostic::new(hint, arg.span));
                        }
                        return Ok(TypedCallArg {
                            expr: expr_t,
                            pass_mode: ArgPassMode::BorrowRef,
                            deref_box,
                            view_coercion: vc,
                            param_mode: ParamMode::Owned,
                            span: arg.span,
                        });
                    }
                    return Ok(TypedCallArg {
                        expr: expr_t,
                        pass_mode: ArgPassMode::TempBorrow,
                        deref_box,
                        view_coercion: vc,
                        param_mode: ParamMode::Owned,
                        span: arg.span,
                    });
                }
                self.reject_raw_borrow_expr(&expr_t)?;
                self.unifier.unify(expected_ty, &expr_t.ty, arg.span)?;
                Ok(TypedCallArg {
                    expr: expr_t,
                    pass_mode: ArgPassMode::Move,
                    deref_box: false,
                    view_coercion: ViewCoercion::None,
                    param_mode: ParamMode::Owned,
                    span: arg.span,
                })
            }
        }
    }

    fn check_ref_call_arg(
        &mut self,
        arg: &Expr,
        expected_ty: &Type,
    ) -> Result<TypedCallArg, Diagnostic> {
        match &arg.kind {
            ExprKind::Borrow { mutable: true, .. } => Err(Diagnostic::new(
                "expected `&` shared borrow, found `mut` exclusive borrow",
                arg.span,
            )),
            ExprKind::Borrow {
                mutable: false,
                inner,
            } => {
                let inner_t = self.check_expr(inner)?;
                let (deref_box, effective_ty) = self.maybe_deref_box(&inner_t.ty, expected_ty);
                self.unifier.unify(expected_ty, &effective_ty, arg.span)?;
                let pass_mode = if extract_typed_place(&inner_t).is_some() {
                    ArgPassMode::BorrowRef
                } else {
                    ArgPassMode::TempBorrow
                };
                Ok(TypedCallArg {
                    expr: inner_t,
                    pass_mode,
                    deref_box,
                    view_coercion: ViewCoercion::None,
                    param_mode: ParamMode::Ref,
                    span: arg.span,
                })
            }
            _ => {
                let inner_t = self.check_expr(arg)?;
                let (deref_box, effective_ty) = self.maybe_deref_box(&inner_t.ty, expected_ty);
                self.unifier.unify(expected_ty, &effective_ty, arg.span)?;
                if let Some((_, name, mode, path)) = extract_typed_place(&inner_t) {
                    let is_copy = self.env.is_copy(&self.unifier.resolve(&inner_t.ty));
                    if mode == ParamMode::Owned && !is_copy {
                        let hint = if path.is_empty() {
                            format!(
                                "cannot pass owned variable `{}` to `&` parameter without `&` (write `&{}`)",
                                name, name
                            )
                        } else {
                            "cannot pass owned record field to `&` parameter without `&`".into()
                        };
                        return Err(Diagnostic::new(hint, arg.span));
                    }
                    let pass_mode = if mode == ParamMode::Owned {
                        ArgPassMode::TempBorrow
                    } else {
                        ArgPassMode::BorrowRef
                    };
                    Ok(TypedCallArg {
                        expr: inner_t,
                        pass_mode,
                        deref_box,
                        view_coercion: ViewCoercion::None,
                        param_mode: ParamMode::Ref,
                        span: arg.span,
                    })
                } else {
                    Ok(TypedCallArg {
                        expr: inner_t,
                        pass_mode: ArgPassMode::TempBorrow,
                        deref_box,
                        view_coercion: ViewCoercion::None,
                        param_mode: ParamMode::Ref,
                        span: arg.span,
                    })
                }
            }
        }
    }

    fn check_mut_call_arg(
        &mut self,
        arg: &Expr,
        expected_ty: &Type,
    ) -> Result<TypedCallArg, Diagnostic> {
        match &arg.kind {
            ExprKind::Borrow { mutable: false, .. } => Err(Diagnostic::new(
                "expected `mut` exclusive borrow, found `&` shared borrow",
                arg.span,
            )),
            ExprKind::Borrow {
                mutable: true,
                inner,
            } => {
                let inner_t = self.check_expr(inner)?;
                let Some((_, _, mode, _)) = extract_typed_place(&inner_t) else {
                    return Err(Diagnostic::new(
                        "`mut` borrow must target a variable or record field",
                        arg.span,
                    ));
                };
                if mode == ParamMode::Ref {
                    return Err(Diagnostic::new(
                        "cannot take `mut` borrow from a shared `&` parameter",
                        arg.span,
                    ));
                }
                let (deref_box, effective_ty) = self.maybe_deref_box(&inner_t.ty, expected_ty);
                self.unifier.unify(expected_ty, &effective_ty, arg.span)?;
                Ok(TypedCallArg {
                    expr: inner_t,
                    pass_mode: ArgPassMode::BorrowMut,
                    deref_box,
                    view_coercion: ViewCoercion::None,
                    param_mode: ParamMode::Mut,
                    span: arg.span,
                })
            }
            _ => {
                let inner_t = self.check_expr(arg)?;
                if matches!(extract_typed_place(&inner_t), Some((_, _, ParamMode::Mut, _))) {
                    let (deref_box, effective_ty) = self.maybe_deref_box(&inner_t.ty, expected_ty);
                    self.unifier.unify(expected_ty, &effective_ty, arg.span)?;
                    Ok(TypedCallArg {
                        expr: inner_t,
                        pass_mode: ArgPassMode::BorrowMut,
                        deref_box,
                        view_coercion: ViewCoercion::None,
                        param_mode: ParamMode::Mut,
                        span: arg.span,
                    })
                } else {
                    Err(Diagnostic::new(
                        "exclusive `mut` parameter requires `mut <place>` at call site",
                        arg.span,
                    ))
                }
            }
        }
    }

    fn maybe_deref_box(&mut self, arg_ty: &Type, expected_ty: &Type) -> (bool, Type) {
        let r_arg = self.unifier.resolve(arg_ty);
        let r_exp = self.unifier.resolve(expected_ty);
        if let Type::Box(inner) = &r_arg {
            if !matches!(r_exp, Type::Box(_)) {
                return (true, (**inner).clone());
            }
        }
        (false, r_arg)
    }

    fn check_closure_expr(
        &mut self,
        params: &[ClosureParam],
        ret_type: Option<&TypeExpr>,
        body: &Block,
        expected_ty: &Type,
        span: Span,
    ) -> Result<TypedCallArg, Diagnostic> {
        let resolved_expected = self.unifier.resolve(expected_ty);
        let Type::Fn {
            params: exp_params,
            ret: exp_ret,
        } = resolved_expected
        else {
            return Err(Diagnostic::new(
                format!(
                    "closure cannot be passed for parameter of type `{}`",
                    resolved_expected.display()
                ),
                span,
            ));
        };
        if params.len() != exp_params.len() {
            return Err(Diagnostic::new(
                format!(
                    "closure expects {} parameter(s), found {}",
                    exp_params.len(),
                    params.len()
                ),
                span,
            ));
        }

        let allow_once_move = self.allow_once_closure_move;
        self.allow_once_closure_move = false;

        let mut mutated_names = HashSet::new();
        let initial_shadowed: HashSet<String> = params.iter().map(|p| p.name.clone()).collect();
        collect_mutated_vars_in_block(body, &initial_shadowed, &mut mutated_names);
        let mut moved_names = HashSet::new();
        if allow_once_move {
            collect_moved_vars_in_block(body, &initial_shadowed, true, &mut moved_names);
        }

        let prev_ret = self.current_ret_type.clone();
        let prev_loop = self.loop_depth;
        let prev_in_defer = self.in_defer;
        let prev_ts = self.thread_scope_depth;
        self.current_ret_type = (*exp_ret).clone();
        self.loop_depth = 0;
        self.in_defer = false;
        self.thread_scope_depth = None;

        self.closure_frames.push(ClosureFrame {
            base_scope_depth: self.scopes.len(),
            allow_once_move,
            mutated_names,
            moved_names,
            captures: Vec::new(),
            captured_map: HashMap::new(),
        });
        self.push_scope();

        let mut typed_params = Vec::with_capacity(params.len());
        let mut seen_names = HashSet::new();
        for (cp, (exp_mode, exp_pty)) in params.iter().zip(exp_params.iter()) {
            if !seen_names.insert(cp.name.clone()) {
                self.pop_scope();
                self.closure_frames.pop();
                self.current_ret_type = prev_ret;
                self.loop_depth = prev_loop;
                self.in_defer = prev_in_defer;
                self.thread_scope_depth = prev_ts;
                return Err(Diagnostic::new(
                    format!("duplicate closure parameter `{}`", cp.name),
                    cp.span,
                ));
            }
            if let Some(te) = &cp.ty {
                let cp_mode = cp.mode.unwrap_or(ParamMode::Owned);
                if cp_mode != *exp_mode {
                    self.pop_scope();
                    self.closure_frames.pop();
                    self.current_ret_type = prev_ret;
                    self.loop_depth = prev_loop;
                    self.in_defer = prev_in_defer;
                    self.thread_scope_depth = prev_ts;
                    return Err(Diagnostic::new(
                        format!(
                            "closure parameter `{}` mode mismatch with expected function signature",
                            cp.name
                        ),
                        cp.span,
                    ));
                }
                let mut allowed = HashSet::new();
                let ann = resolve_type_expr_in_fn(te, self.env, self.consts, &mut allowed)?;
                self.unifier.unify(exp_pty, &ann, cp.span)?;
            }
            let pid = self.fresh_var_id();
            let pty = self.unifier.resolve(exp_pty);
            self.insert_binding(
                cp.name.clone(),
                BindingInfo {
                    id: pid,
                    ty: pty.clone(),
                    mode: *exp_mode,
                    mutable: *exp_mode == ParamMode::Mut,
                },
            );
            typed_params.push(TypedParam {
                id: pid,
                name: cp.name.clone(),
                mode: *exp_mode,
                ty: pty,
                span: cp.span,
            });
        }

        if let Some(rte) = ret_type {
            let mut allowed = HashSet::new();
            let ann_ret = resolve_type_expr_in_fn(rte, self.env, self.consts, &mut allowed)?;
            self.unifier.unify(&exp_ret, &ann_ret, rte.span)?;
        }

        let body_res = self.check_block(body, Some(&exp_ret));
        self.pop_scope();
        let frame = self.closure_frames.pop().unwrap();
        self.current_ret_type = prev_ret;
        self.loop_depth = prev_loop;
        self.in_defer = prev_in_defer;
        self.thread_scope_depth = prev_ts;

        let typed_body = body_res?;
        let captures = frame.captures;
        let final_ret = self.unifier.resolve(&exp_ret);
        let final_params: Vec<(ParamMode, Type)> = typed_params
            .iter()
            .map(|p| (p.mode, self.unifier.resolve(&p.ty)))
            .collect();
        Ok(TypedCallArg {
            expr: TypedExpr {
                kind: TypedExprKind::Closure {
                    captures,
                    params: typed_params,
                    ret_type: final_ret.clone(),
                    body: typed_body,
                },
                ty: Type::Fn {
                    params: final_params,
                    ret: Box::new(final_ret),
                },
                span,
            },
            pass_mode: ArgPassMode::Move,
            deref_box: false,
            view_coercion: ViewCoercion::None,
            param_mode: ParamMode::Owned,
            span,
        })
    }

    fn check_owned_closure_expr(
        &mut self,
        params: &[ClosureParam],
        ret_type: Option<&TypeExpr>,
        body: &Block,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let resolved_exp = expected.map(|e| self.unifier.resolve(e));
        let exp_sig = match resolved_exp {
            Some(Type::OwnedFn {
                params: exp_params,
                ret: exp_ret,
            }) => {
                if params.len() != exp_params.len() {
                    return Err(Diagnostic::new(
                        format!(
                            "`Fn` closure expects {} parameter(s), found {}",
                            exp_params.len(),
                            params.len()
                        ),
                        span,
                    ));
                }
                Some((exp_params, *exp_ret))
            }
            _ => None,
        };

        let exp_ret = if let Some((_, ref r)) = exp_sig {
            r.clone()
        } else if let Some(rte) = ret_type {
            let mut allowed = HashSet::new();
            let ann = resolve_type_expr_in_fn(rte, self.env, self.consts, &mut allowed)?;
            if ann.contains_second_class() {
                return Err(Diagnostic::new(
                    format!(
                        "cannot return second-class type `{}` from a closure",
                        ann.display()
                    ),
                    rte.span,
                ));
            }
            ann
        } else {
            self.unifier.fresh_var()
        };

        let prev_ret = self.current_ret_type.clone();
        let prev_loop = self.loop_depth;
        let prev_in_defer = self.in_defer;
        let prev_ts = self.thread_scope_depth;
        self.current_ret_type = exp_ret.clone();
        self.loop_depth = 0;
        self.in_defer = false;
        self.thread_scope_depth = None;

        self.owned_closure_frames.push(OwnedClosureFrame {
            base_scope_depth: self.scopes.len(),
            captures: Vec::new(),
            captured_map: HashMap::new(),
        });
        self.push_scope();

        let mut typed_params = Vec::with_capacity(params.len());
        let mut seen_names = HashSet::new();
        for (idx, cp) in params.iter().enumerate() {
            if !seen_names.insert(cp.name.clone()) {
                self.pop_scope();
                self.owned_closure_frames.pop();
                self.current_ret_type = prev_ret;
                self.loop_depth = prev_loop;
                self.in_defer = prev_in_defer;
                self.thread_scope_depth = prev_ts;
                return Err(Diagnostic::new(
                    format!("duplicate closure parameter `{}`", cp.name),
                    cp.span,
                ));
            }
            let (pmode, pty) = match (&exp_sig, &cp.ty) {
                (Some((exp_params, _)), Some(te)) => {
                    let (em, et) = &exp_params[idx];
                    let cm = cp.mode.unwrap_or(ParamMode::Owned);
                    if cm != *em {
                        self.pop_scope();
                        self.owned_closure_frames.pop();
                        self.current_ret_type = prev_ret;
                        self.loop_depth = prev_loop;
                        self.in_defer = prev_in_defer;
                        self.thread_scope_depth = prev_ts;
                        return Err(Diagnostic::new(
                            format!(
                                "closure parameter `{}` mode mismatch with expected function signature",
                                cp.name
                            ),
                            cp.span,
                        ));
                    }
                    let mut allowed = HashSet::new();
                    let ann = resolve_type_expr_in_fn(te, self.env, self.consts, &mut allowed)?;
                    self.unifier.unify(et, &ann, cp.span)?;
                    (cm, self.unifier.resolve(et))
                }
                (Some((exp_params, _)), None) => {
                    let (em, et) = &exp_params[idx];
                    (*em, self.unifier.resolve(et))
                }
                (None, Some(te)) => {
                    let cm = cp.mode.unwrap_or(ParamMode::Owned);
                    let mut allowed = HashSet::new();
                    let ann = resolve_type_expr_in_fn(te, self.env, self.consts, &mut allowed)?;
                    if cm != ParamMode::Owned && ann.is_second_class() {
                        self.pop_scope();
                        self.owned_closure_frames.pop();
                        self.current_ret_type = prev_ret;
                        self.loop_depth = prev_loop;
                        self.in_defer = prev_in_defer;
                        self.thread_scope_depth = prev_ts;
                        return Err(Diagnostic::new(
                            format!(
                                "second-class type `{}` is already a borrow; pass it by value without `&` or `mut`",
                                ann.display()
                            ),
                            te.span,
                        ));
                    }
                    (cm, ann)
                }
                (None, None) => {
                    self.pop_scope();
                    self.owned_closure_frames.pop();
                    self.current_ret_type = prev_ret;
                    self.loop_depth = prev_loop;
                    self.in_defer = prev_in_defer;
                    self.thread_scope_depth = prev_ts;
                    return Err(Diagnostic::new(
                        format!(
                            "cannot infer type for `Fn` closure parameter `{}`; add a type annotation",
                            cp.name
                        ),
                        cp.span,
                    ));
                }
            };
            let pid = self.fresh_var_id();
            self.insert_binding(
                cp.name.clone(),
                BindingInfo {
                    id: pid,
                    ty: pty.clone(),
                    mode: pmode,
                    mutable: pmode == ParamMode::Mut,
                },
            );
            typed_params.push(TypedParam {
                id: pid,
                name: cp.name.clone(),
                mode: pmode,
                ty: pty,
                span: cp.span,
            });
        }

        if let (Some(_), Some(rte)) = (&exp_sig, ret_type) {
            let mut allowed = HashSet::new();
            let ann_ret = resolve_type_expr_in_fn(rte, self.env, self.consts, &mut allowed)?;
            self.unifier.unify(&exp_ret, &ann_ret, rte.span)?;
        }

        let body_res = self.check_block(body, Some(&exp_ret));
        self.pop_scope();
        let frame = self.owned_closure_frames.pop().unwrap();
        self.current_ret_type = prev_ret;
        self.loop_depth = prev_loop;
        self.in_defer = prev_in_defer;
        self.thread_scope_depth = prev_ts;

        let typed_body = body_res?;
        let mut captures = frame.captures;
        for cap in &mut captures {
            let rty = self.unifier.resolve(&cap.ty);
            if rty.contains_second_class() {
                return Err(Diagnostic::new(
                    format!(
                        "escaping `Fn` closure cannot capture second-class value `{}` of type `{}`",
                        cap.name,
                        rty.display()
                    ),
                    cap.span,
                )
                .with_help("convert views to owned `String` or `Vec` before capturing in `Fn`"));
            }
            if !self.env.is_copy(&rty) && cap.outer_mode != ParamMode::Owned {
                return Err(Diagnostic::new(
                    format!(
                        "escaping `Fn` closure cannot capture borrowed value `{}` by move",
                        cap.name
                    ),
                    cap.span,
                )
                .with_help(format!(
                    "call `clone(&{})` into a local variable before capturing",
                    cap.name
                )));
            }
            cap.ty = rty;
        }
        let final_ret = self.unifier.resolve(&exp_ret);
        let final_params: Vec<(ParamMode, Type)> = typed_params
            .iter()
            .map(|p| (p.mode, self.unifier.resolve(&p.ty)))
            .collect();
        Ok(TypedExpr {
            kind: TypedExprKind::OwnedClosure {
                captures,
                params: typed_params,
                ret_type: final_ret.clone(),
                body: typed_body,
            },
            ty: Type::OwnedFn {
                params: final_params,
                ret: Box::new(final_ret),
            },
            span,
        })
    }

    fn resolve_ctor_slots<'b>(
        ctor_name: &str,
        variant: &VariantSig,
        labels: impl Iterator<Item = (Option<&'b (String, Span)>, Span)>,
        arg_count: usize,
        allow_omitted: bool,
        is_pattern: bool,
        span: Span,
    ) -> Result<(Vec<usize>, Vec<Option<usize>>), Diagnostic> {
        let items: Vec<(Option<&'b (String, Span)>, Span)> = labels.collect();
        let any_labeled = items.iter().any(|(lbl, _)| lbl.is_some());
        if !any_labeled && !allow_omitted && arg_count != variant.fields.len() {
            let noun = if is_pattern { "field(s)" } else { "argument(s)" };
            return Err(Diagnostic::new(
                format!(
                    "constructor `{}` expects {} {}, found {}",
                    ctor_name,
                    variant.fields.len(),
                    noun,
                    arg_count
                ),
                span,
            ));
        }
        let mut arg_to_field = Vec::with_capacity(items.len());
        let mut field_to_arg = vec![None; variant.fields.len()];
        let mut seen_labeled = false;
        let mut pos_idx = 0usize;
        for (arg_idx, (label, item_span)) in items.iter().enumerate() {
            let field_idx = if let Some((lbl, lbl_span)) = label {
                seen_labeled = true;
                let idx = variant
                    .field_names
                    .iter()
                    .position(|fnm| fnm.as_deref() == Some(lbl.as_str()))
                    .ok_or_else(|| {
                        let mut diag = Diagnostic::new(
                            format!("constructor `{}` has no field `{}`", ctor_name, lbl),
                            *lbl_span,
                        );
                        if let Some(sug) = suggest_closest(
                            lbl,
                            variant.field_names.iter().flatten().map(|s| s.as_str()),
                        ) {
                            diag = diag.with_help(format!("did you mean `{}`?", sug));
                        }
                        diag
                    })?;
                if field_to_arg[idx].is_some() {
                    let ctx = if is_pattern { "pattern for" } else { "constructor" };
                    return Err(Diagnostic::new(
                        format!("duplicate field `{}` in {} `{}`", lbl, ctx, ctor_name),
                        *lbl_span,
                    ));
                }
                idx
            } else {
                if seen_labeled {
                    let msg = if is_pattern {
                        "positional field pattern cannot follow a labeled field pattern"
                    } else {
                        "positional argument cannot follow a labeled argument"
                    };
                    return Err(Diagnostic::new(msg, *item_span));
                }
                if pos_idx >= variant.fields.len() {
                    let msg = if is_pattern {
                        format!(
                            "constructor `{}` expects at most {} field(s)",
                            ctor_name,
                            variant.fields.len()
                        )
                    } else {
                        format!(
                            "constructor `{}` expects {} argument(s), found {}",
                            ctor_name,
                            variant.fields.len(),
                            arg_count
                        )
                    };
                    return Err(Diagnostic::new(msg, *item_span));
                }
                let idx = pos_idx;
                pos_idx += 1;
                idx
            };
            field_to_arg[field_idx] = Some(arg_idx);
            arg_to_field.push(field_idx);
        }
        if !allow_omitted {
            for (i, slot) in field_to_arg.iter().enumerate() {
                if slot.is_none() {
                    let fname = variant
                        .field_names
                        .get(i)
                        .and_then(|o| o.as_deref())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("#{}", i));
                    let msg = if is_pattern {
                        format!(
                            "missing field `{}` in pattern for `{}` (use `..` to ignore remaining fields)",
                            fname, ctor_name
                        )
                    } else {
                        format!("missing field `{}` in constructor `{}`", fname, ctor_name)
                    };
                    return Err(Diagnostic::new(msg, span));
                }
            }
        }
        Ok((arg_to_field, field_to_arg))
    }

    fn check_constructor(
        &mut self,
        name: &str,
        args: &[ConstructorArg],
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let (type_name, vidx) = self
            .env
            .constructors
            .get(name)
            .cloned()
            .ok_or_else(|| Diagnostic::new(format!("unknown constructor `{}`", name), span))?;
        let sig = self.env.types.get(&type_name).unwrap().clone();
        let variant = &sig.variants[vidx];
        let (arg_to_field, field_to_arg) = Self::resolve_ctor_slots(
            name,
            variant,
            args.iter().map(|a| (a.label.as_ref(), a.value.span)),
            args.len(),
            false,
            false,
            span,
        )?;

        let mut sub = HashMap::new();
        let mut type_args = Vec::new();
        for tp in &sig.type_params {
            let fv = self.unifier.fresh_var_with_origin(
                format!("unresolved type parameter `{}` introduced by constructor `{}`", tp, name),
                span,
            );
            sub.insert(tp.clone(), fv.clone());
            type_args.push(fv);
        }
        for tv in &type_args {
            self.no_view_checks.push((tv.clone(), span, "type constructor"));
        }

        let mut checked_by_arg: Vec<Option<TypedExpr>> = Vec::with_capacity(args.len());
        for (arg_idx, a) in args.iter().enumerate() {
            let expected = variant.fields[arg_to_field[arg_idx]].substitute(&sub);
            let ta = self.check_expr_expected(&a.value, Some(&expected))?;
            self.reject_raw_borrow_expr(&ta)?;
            self.unifier.unify(&expected, &ta.ty, ta.span)?;
            checked_by_arg.push(Some(ta));
        }

        let mut typed_args = Vec::with_capacity(variant.fields.len());
        for slot in field_to_arg {
            let arg_idx = slot.unwrap();
            typed_args.push(checked_by_arg[arg_idx].take().unwrap());
        }

        Ok(TypedExpr {
            kind: TypedExprKind::Constructor {
                type_name,
                type_args,
                variant_idx: vidx,
                variant_name: name.to_string(),
                args: typed_args,
            },
            ty: Type::Adt {
                name: sig.name.clone(),
                args: sig.type_params.iter().map(|tp| sub[tp].clone()).collect(),
            },
            span,
        })
    }

    fn check_try(&mut self, inner: &Expr, span: Span) -> Result<TypedExpr, Diagnostic> {
        if self.in_defer {
            return Err(Diagnostic::new(
                "cannot use `?` inside `defer`",
                span,
            ));
        }
        let inner_t = self.check_expr(inner)?;
        self.reject_raw_borrow_expr(&inner_t)?;
        let inner_ty = self.unifier.resolve(&inner_t.ty);
        match inner_ty {
            Type::Adt { ref name, ref args } if name == "Result" && args.len() == 2 => {
                if self.thread_scope_depth.is_some() && self.spawn_frames.is_empty() {
                    self.scope_escape_checks.push((
                        self.current_ret_type.clone(),
                        span,
                        "early return via `?` inside `thread.scope`",
                    ));
                }
                let ok_ty = args[0].clone();
                let err_ty = args[1].clone();
                let fresh_ok = self.unifier.fresh_var_with_origin(
                    "unresolved `Result` ok type introduced by `?`",
                    span,
                );
                let expected_ret = Type::Adt {
                    name: "Result".into(),
                    args: vec![fresh_ok, err_ty.clone()],
                };
                self.unifier
                    .unify(&expected_ret, &self.current_ret_type.clone(), span)
                    .map_err(|_| {
                        let cur = self.unifier.resolve(&self.current_ret_type);
                        Diagnostic::new(
                            format!(
                                "`?` on `Result` requires enclosing function to return `Result(_, {})`, found `{}`",
                                err_ty.display(),
                                cur.display()
                            ),
                            span,
                        )
                    })?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Try {
                        expr: Box::new(inner_t),
                        kind: TryKind::Result,
                        ret_type: self.current_ret_type.clone(),
                    },
                    ty: ok_ty,
                    span,
                })
            }
            Type::Adt { ref name, ref args } if name == "Option" && args.len() == 1 => {
                if self.thread_scope_depth.is_some() && self.spawn_frames.is_empty() {
                    self.scope_escape_checks.push((
                        self.current_ret_type.clone(),
                        span,
                        "early return via `?` inside `thread.scope`",
                    ));
                }
                let some_ty = args[0].clone();
                let fresh_some = self.unifier.fresh_var_with_origin(
                    "unresolved `Option` element type introduced by `?`",
                    span,
                );
                let expected_ret = Type::Adt {
                    name: "Option".into(),
                    args: vec![fresh_some],
                };
                self.unifier
                    .unify(&expected_ret, &self.current_ret_type.clone(), span)
                    .map_err(|_| {
                        let cur = self.unifier.resolve(&self.current_ret_type);
                        Diagnostic::new(
                            format!(
                                "`?` on `Option` requires enclosing function to return `Option(_)`, found `{}`",
                                cur.display()
                            ),
                            span,
                        )
                    })?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Try {
                        expr: Box::new(inner_t),
                        kind: TryKind::Option,
                        ret_type: self.current_ret_type.clone(),
                    },
                    ty: some_ty,
                    span,
                })
            }
            other => Err(Diagnostic::new(
                format!("`?` operator requires `Result` or `Option`, found `{}`", other.display()),
                span,
            )),
        }
    }

    fn check_for(
        &mut self,
        var: &str,
        _var_span: Span,
        iter: &ForIter,
        body: &Block,
        span: Span,
    ) -> Result<TypedStmt, Diagnostic> {
        match iter {
            ForIter::Range {
                start,
                end,
                inclusive,
            } => {
                let start_t = self.check_expr(start)?;
                self.unifier.unify(&Type::Int, &start_t.ty, start_t.span)?;
                let end_t = self.check_expr(end)?;
                self.unifier.unify(&Type::Int, &end_t.ty, end_t.span)?;

                let var_id = self.fresh_var_id();
                self.push_scope();
                if var != "_" {
                    self.insert_binding(
                        var.to_string(),
                        BindingInfo {
                            id: var_id,
                            ty: Type::Int,
                            mode: ParamMode::Owned,
                            mutable: false,
                        },
                    );
                }
                self.loop_depth += 1;
                let body_res = self.check_block(body, Some(&Type::Nil));
                self.loop_depth -= 1;
                self.pop_scope();
                let body_t = body_res?;
                Ok(TypedStmt::ForRange {
                    var_id,
                    var_name: var.to_string(),
                    start: start_t,
                    end: end_t,
                    inclusive: *inclusive,
                    body: body_t,
                    span,
                })
            }
            ForIter::Collection(iter_expr) => {
                let mut elem_ty = self.unifier.fresh_var_with_origin(
                    "unresolved element type introduced by `for` loop",
                    iter_expr.span,
                );
                let expected_vec = Type::Vec(Box::new(elem_ty.clone()));
                let (iter_t, borrowed, iter_kind, iter_var) = match &iter_expr.kind {
                    ExprKind::Borrow { mutable: true, .. } => {
                        return Err(Diagnostic::new(
                            "`for` loop only supports `&vec`/`&arr` (borrowed) or `vec`/`slice` (owned/view), not `mut`",
                            iter_expr.span,
                        ));
                    }
                    ExprKind::Borrow {
                        mutable: false,
                        inner,
                    } => {
                        let it = self.check_expr(inner)?;
                        let resolved_it = self.unifier.resolve(&it.ty);
                        let iter_kind = match resolved_it {
                            Type::Array(arr_elem, n) => {
                                elem_ty = *arr_elem;
                                ForIterKind::Array(n)
                            }
                            Type::Slice(slice_elem) => {
                                elem_ty = *slice_elem;
                                ForIterKind::Slice
                            }
                            Type::Pool(pool_elem) => {
                                elem_ty = *pool_elem;
                                ForIterKind::Pool
                            }
                            _ => {
                                self.unifier.unify(&expected_vec, &it.ty, it.span)?;
                                ForIterKind::Vec
                            }
                        };
                        let iv = if iter_kind == ForIterKind::Slice {
                            None
                        } else {
                            extract_typed_place(&it).map(|(id, ..)| id)
                        };
                        (it, true, iter_kind, iv)
                    }
                    _ => {
                        let it = self.check_expr(iter_expr)?;
                        let resolved_it = self.unifier.resolve(&it.ty);
                        let borrowed_var = match extract_typed_place(&it) {
                            Some((id, _, mode, _)) if mode != ParamMode::Owned => Some(id),
                            _ => None,
                        };
                        match resolved_it {
                            Type::Array(arr_elem, n) => {
                                if borrowed_var.is_none() {
                                    return Err(Diagnostic::new(
                                        "use `for x in &arr` to iterate over a fixed-size array",
                                        iter_expr.span,
                                    ));
                                }
                                elem_ty = *arr_elem;
                                (it, true, ForIterKind::Array(n), borrowed_var)
                            }
                            Type::Slice(slice_elem) => {
                                elem_ty = *slice_elem;
                                (it, true, ForIterKind::Slice, None)
                            }
                            Type::Pool(pool_elem) => {
                                if borrowed_var.is_none() {
                                    return Err(Diagnostic::new(
                                        "use `for x in &pool` to iterate over a `Pool`, or iterate over `pool.handles(&pool)`",
                                        iter_expr.span,
                                    ));
                                }
                                elem_ty = *pool_elem;
                                (it, true, ForIterKind::Pool, borrowed_var)
                            }
                            _ => {
                                self.unifier.unify(&expected_vec, &it.ty, it.span)?;
                                if let Some(vid) = borrowed_var {
                                    (it, true, ForIterKind::Vec, Some(vid))
                                } else {
                                    (it, false, ForIterKind::Vec, None)
                                }
                            }
                        }
                    }
                };

                let resolved_elem = self.unifier.resolve(&elem_ty);
                let var_mode = if borrowed && !self.env.is_copy(&resolved_elem) {
                    ParamMode::Ref
                } else {
                    ParamMode::Owned
                };

                let var_id = self.fresh_var_id();
                self.push_scope();
                if var != "_" {
                    self.insert_binding(
                        var.to_string(),
                        BindingInfo {
                            id: var_id,
                            ty: resolved_elem.clone(),
                            mode: var_mode,
                            mutable: false,
                        },
                    );
                }
                self.loop_depth += 1;
                let body_res = self.check_block(body, Some(&Type::Nil));
                self.loop_depth -= 1;
                self.pop_scope();
                let body_t = body_res?;

                Ok(TypedStmt::ForVec {
                    var_id,
                    var_name: var.to_string(),
                    var_mode,
                    elem_ty: resolved_elem,
                    iter: iter_t,
                    borrowed,
                    iter_kind,
                    iter_var,
                    body: body_t,
                    span,
                })
            }
        }
    }

    fn check_if_expected(
        &mut self,
        cond: &Expr,
        then_branch: &Block,
        else_branch: Option<&Expr>,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        let cond_t = self.check_expr(cond)?;
        self.unifier.unify(&Type::Bool, &cond_t.ty, cond_t.span)?;

        if let Some(eb) = else_branch {
            let prop_exp = expected.filter(|e| matches!(self.unifier.resolve(e), Type::OwnedFn { .. }));
            let res_ty = self.unifier.fresh_var();
            let mut then_t = self.check_block(then_branch, prop_exp)?;
            if let Some(tail) = &then_t.tail {
                self.reject_raw_borrow_expr(tail)?;
            }
            let mut else_t = self.check_expr_expected(eb, prop_exp)?;
            self.reject_raw_borrow_expr(&else_t)?;
            let then_ty = self.unifier.resolve(&then_t.ty);
            let else_ty = self.unifier.resolve(&else_t.ty);
            if matches!(then_ty, Type::Nil) && self.is_discardable_bool_expr(&else_t) {
                else_t = self.coerce_discardable_bool_to_nil(else_t);
            } else if matches!(else_ty, Type::Nil)
                && then_t
                    .tail
                    .as_deref()
                    .is_some_and(|t| self.is_discardable_bool_expr(t))
            {
                then_t = self.coerce_discardable_bool_block_to_nil(then_t);
            }
            self.unifier.unify(&res_ty, &then_t.ty, then_t.span)?;
            self.unifier.unify(&res_ty, &else_t.ty, else_t.span)?;
            let final_ty = if typed_block_diverges(&then_t) && typed_expr_diverges(&else_t) {
                Type::Never
            } else {
                res_ty
            };
            Ok(TypedExpr {
                kind: TypedExprKind::If {
                    cond: Box::new(cond_t),
                    then_branch: then_t,
                    else_branch: Some(Box::new(else_t)),
                },
                ty: final_ty,
                span,
            })
        } else {
            let then_t = self.check_block(then_branch, Some(&Type::Nil))?;
            Ok(TypedExpr {
                kind: TypedExprKind::If {
                    cond: Box::new(cond_t),
                    then_branch: then_t,
                    else_branch: None,
                },
                ty: Type::Nil,
                span,
            })
        }
    }

    fn check_case_scrutinee(
        &mut self,
        scrutinee: &Expr,
        ctx: &str,
    ) -> Result<(TypedExpr, bool, Option<VarId>), Diagnostic> {
        match &scrutinee.kind {
            ExprKind::Borrow { mutable: true, .. } => Err(Diagnostic::new(
                format!(
                    "{} scrutinee only supports shared borrow `&x` or owned value",
                    ctx
                ),
                scrutinee.span,
            )),
            ExprKind::Borrow {
                mutable: false,
                inner,
            } => {
                let inner_t = self.check_expr(inner)?;
                let var = extract_typed_place(&inner_t).map(|(id, ..)| id);
                Ok((inner_t, true, var))
            }
            _ => {
                let s = self.check_expr(scrutinee)?;
                let borrowed_var = match extract_typed_place(&s) {
                    Some((id, _, mode, _)) if mode != ParamMode::Owned => Some(id),
                    _ => None,
                };
                if let Some(vid) = borrowed_var {
                    Ok((s, true, Some(vid)))
                } else {
                    Ok((s, false, None))
                }
            }
        }
    }

    fn check_case(
        &mut self,
        scrutinee: &Expr,
        arms: &[CaseArm],
        span: Span,
    ) -> Result<TypedExpr, Diagnostic> {
        if arms.is_empty() {
            return Err(Diagnostic::new("`case` expression must have at least one arm", span));
        }

        let (scrut_t, scrut_borrowed, scrut_var) =
            self.check_case_scrutinee(scrutinee, "`case`")?;

        let result_ty = self.unifier.fresh_var();
        let mut typed_arms = Vec::new();
        for arm in arms {
            self.push_scope();
            let typed_pat = self.check_pattern(&arm.pattern, &scrut_t.ty, scrut_borrowed)?;
            let body_t = self.check_expr(&arm.body)?;
            self.reject_raw_borrow_expr(&body_t)?;
            self.pop_scope();
            typed_arms.push(TypedCaseArm {
                pattern: typed_pat,
                body: body_t,
                span: arm.span,
            });
        }

        let mut any_nil = false;
        let mut all_nil_or_discard = true;
        for arm in &typed_arms {
            if typed_expr_diverges(&arm.body) {
                continue;
            }
            let rty = self.unifier.resolve(&arm.body.ty);
            if matches!(rty, Type::Nil) {
                any_nil = true;
            } else if !self.is_discardable_bool_expr(&arm.body) {
                all_nil_or_discard = false;
                break;
            }
        }
        if any_nil && all_nil_or_discard {
            for arm in &mut typed_arms {
                if !typed_expr_diverges(&arm.body)
                    && matches!(self.unifier.resolve(&arm.body.ty), Type::Bool)
                {
                    let old_body = std::mem::replace(
                        &mut arm.body,
                        TypedExpr {
                            kind: TypedExprKind::Nil,
                            ty: Type::Nil,
                            span: arm.span,
                        },
                    );
                    arm.body = self.coerce_discardable_bool_to_nil(old_body);
                }
            }
        }

        for arm in &typed_arms {
            self.unifier.unify(&result_ty, &arm.body.ty, arm.body.span)?;
        }

        self.check_exhaustiveness(&scrut_t.ty, &typed_arms, span)?;

        let final_ty = if typed_arms.iter().all(|a| typed_expr_diverges(&a.body)) {
            Type::Never
        } else {
            result_ty
        };

        Ok(TypedExpr {
            kind: TypedExprKind::Case {
                scrutinee: Box::new(scrut_t),
                scrutinee_borrowed: scrut_borrowed,
                scrutinee_var: scrut_var,
                arms: typed_arms,
            },
            ty: final_ty,
            span,
        })
    }

    fn check_pattern(
        &mut self,
        pat: &Pattern,
        expected_ty: &Type,
        borrowed: bool,
    ) -> Result<TypedPattern, Diagnostic> {
        let resolved_exp = self.unifier.resolve(expected_ty);
        match &pat.kind {
            PatternKind::Wildcard => Ok(TypedPattern {
                kind: TypedPatternKind::Wildcard,
                ty: resolved_exp,
                span: pat.span,
            }),
            PatternKind::Var(name) => {
                let id = self.fresh_var_id();
                let mode = if borrowed && !self.env.is_copy(&resolved_exp) {
                    ParamMode::Ref
                } else {
                    ParamMode::Owned
                };
                self.insert_binding(
                    name.clone(),
                    BindingInfo {
                        id,
                        ty: resolved_exp.clone(),
                        mode,
                        mutable: false,
                    },
                );
                Ok(TypedPattern {
                    kind: TypedPatternKind::Var {
                        id,
                        name: name.clone(),
                        mode,
                    },
                    ty: resolved_exp,
                    span: pat.span,
                })
            }
            PatternKind::Int(v, suffix) => {
                let pat_ty = match suffix {
                    Some(s) => {
                        let t = Type::from_int_suffix(*s);
                        check_int_range(&t, *v, pat.span)?;
                        self.unifier.unify(&t, &resolved_exp, pat.span)?;
                        t
                    }
                    None => {
                        let t = self.unifier.fresh_int_var();
                        self.unifier.unify(&t, &resolved_exp, pat.span)?;
                        self.int_lit_checks.push((t.clone(), *v, pat.span));
                        t
                    }
                };
                Ok(TypedPattern {
                    kind: TypedPatternKind::Int(*v),
                    ty: pat_ty,
                    span: pat.span,
                })
            }
            PatternKind::Bool(v) => {
                self.unifier.unify(&Type::Bool, &resolved_exp, pat.span)?;
                Ok(TypedPattern {
                    kind: TypedPatternKind::Bool(*v),
                    ty: Type::Bool,
                    span: pat.span,
                })
            }
            PatternKind::Nil => {
                self.unifier.unify(&Type::Nil, &resolved_exp, pat.span)?;
                Ok(TypedPattern {
                    kind: TypedPatternKind::Nil,
                    ty: Type::Nil,
                    span: pat.span,
                })
            }
            PatternKind::Const { module, name } => {
                if let Some(pkg) = module {
                    return Err(Diagnostic::new(
                        format!("unknown package `{}` for constant `{}`", pkg, name),
                        pat.span,
                    ));
                }
                self.check_const_pattern(name, &resolved_exp, pat.span)
            }
            PatternKind::Range {
                start,
                end,
                inclusive,
            } => {
                let start_t = self.check_pattern(start, &resolved_exp, borrowed)?;
                let end_t = self.check_pattern(end, &resolved_exp, borrowed)?;
                let (TypedPatternKind::Int(sv), TypedPatternKind::Int(ev)) =
                    (&start_t.kind, &end_t.kind)
                else {
                    return Err(Diagnostic::new(
                        "range pattern bounds must be integer literals, character literals, or integer constants",
                        pat.span,
                    ));
                };
                if (*inclusive && *sv > *ev) || (!*inclusive && *sv >= *ev) {
                    return Err(Diagnostic::new(
                        format!(
                            "empty range pattern: `{}` {} `{}`",
                            sv,
                            if *inclusive { "..=" } else { "..<" },
                            ev
                        ),
                        pat.span,
                    ));
                }
                self.unifier.unify(&start_t.ty, &end_t.ty, pat.span)?;
                Ok(TypedPattern {
                    kind: TypedPatternKind::IntRange {
                        start: *sv,
                        end: *ev,
                        inclusive: *inclusive,
                    },
                    ty: self.unifier.resolve(&start_t.ty),
                    span: pat.span,
                })
            }
            PatternKind::Or(alts) => {
                self.push_scope();
                let first_pat = self.check_pattern(&alts[0], &resolved_exp, borrowed)?;
                let b0 = self.pop_scope_bindings();
                let mut typed_alts = Vec::with_capacity(alts.len());
                typed_alts.push(first_pat);

                for alt in &alts[1..] {
                    self.push_scope();
                    let mut pi = self.check_pattern(alt, &resolved_exp, borrowed)?;
                    let bi = self.pop_scope_bindings();

                    let mut missing: Vec<&String> = b0.keys().filter(|k| !bi.contains_key(*k)).collect();
                    missing.sort();
                    if let Some(m) = missing.first() {
                        return Err(Diagnostic::new(
                            format!("variable `{}` is not bound in all alternatives of `|` pattern", m),
                            alt.span,
                        ));
                    }
                    let mut extra: Vec<&String> = bi.keys().filter(|k| !b0.contains_key(*k)).collect();
                    extra.sort();
                    if let Some(e) = extra.first() {
                        return Err(Diagnostic::new(
                            format!("variable `{}` is not bound in all alternatives of `|` pattern", e),
                            alt.span,
                        ));
                    }

                    let mut id_remap = HashMap::with_capacity(bi.len());
                    for (vname, info_i) in &bi {
                        let info_0 = &b0[vname];
                        self.unifier.unify(&info_0.ty, &info_i.ty, alt.span)?;
                        id_remap.insert(info_i.id, (info_0.id, info_0.mode));
                    }
                    remap_typed_pattern_vars(&mut pi, &id_remap);
                    typed_alts.push(pi);
                }

                for (vname, info_0) in b0 {
                    self.insert_binding(vname, info_0);
                }

                Ok(TypedPattern {
                    kind: TypedPatternKind::Or(typed_alts),
                    ty: self.unifier.resolve(&resolved_exp),
                    span: pat.span,
                })
            }
            PatternKind::Constructor {
                module,
                name,
                args,
                has_rest,
            } => {
                if module.is_none() && args.is_empty() && !has_rest && self.consts.contains_key(name) {
                    return self.check_const_pattern(name, &resolved_exp, pat.span);
                }
                if let Some(pkg) = module {
                    return Err(Diagnostic::new(
                        format!("unknown package `{}` for constructor `{}`", pkg, name),
                        pat.span,
                    ));
                }
                let (type_name, vidx) = self
                    .env
                    .constructors
                    .get(name)
                    .cloned()
                    .ok_or_else(|| {
                        Diagnostic::new(format!("unknown constructor `{}` in pattern", name), pat.span)
                    })?;
                let sig = self.env.types.get(&type_name).unwrap().clone();
                let variant = &sig.variants[vidx];
                let (_, field_to_arg) = Self::resolve_ctor_slots(
                    name,
                    variant,
                    args.iter().map(|a| (a.label.as_ref(), a.pattern.span)),
                    args.len(),
                    *has_rest,
                    true,
                    pat.span,
                )?;

                let mut sub = HashMap::new();
                let mut type_args = Vec::new();
                for tp in &sig.type_params {
                    let fv = self.unifier.fresh_var();
                    sub.insert(tp.clone(), fv.clone());
                    type_args.push(fv);
                }

                let adt_ty = Type::Adt {
                    name: sig.name.clone(),
                    args: type_args.clone(),
                };
                self.unifier.unify(&adt_ty, &resolved_exp, pat.span)?;

                let mut typed_args = Vec::with_capacity(variant.fields.len());
                for (i, fty) in variant.fields.iter().enumerate() {
                    let concrete_fty = fty.substitute(&sub);
                    if let Some(arg_idx) = field_to_arg[i] {
                        typed_args.push(self.check_pattern(
                            &args[arg_idx].pattern,
                            &concrete_fty,
                            borrowed,
                        )?);
                    } else {
                        typed_args.push(TypedPattern {
                            kind: TypedPatternKind::Wildcard,
                            ty: self.unifier.resolve(&concrete_fty),
                            span: pat.span,
                        });
                    }
                }

                Ok(TypedPattern {
                    kind: TypedPatternKind::Constructor {
                        type_name,
                        type_args,
                        variant_idx: vidx,
                        variant_name: name.to_string(),
                        args: typed_args,
                        borrowed,
                    },
                    ty: self.unifier.resolve(&adt_ty),
                    span: pat.span,
                })
            }
        }
    }

    fn check_const_pattern(
        &mut self,
        name: &str,
        resolved_exp: &Type,
        span: Span,
    ) -> Result<TypedPattern, Diagnostic> {
        let Some((cty, cval)) = self.consts.get(name) else {
            return Err(Diagnostic::new(
                format!("unknown constant `{}` in pattern", name),
                span,
            ));
        };
        let (cty, cval) = (cty.clone(), cval.clone());
        match cval {
            ConstVal::Int(n, _) => {
                self.unifier.unify(&cty, resolved_exp, span)?;
                Ok(TypedPattern {
                    kind: TypedPatternKind::Int(n),
                    ty: cty,
                    span,
                })
            }
            ConstVal::Bool(b) => {
                self.unifier.unify(&Type::Bool, resolved_exp, span)?;
                Ok(TypedPattern {
                    kind: TypedPatternKind::Bool(b),
                    ty: Type::Bool,
                    span,
                })
            }
            ConstVal::Nil => {
                self.unifier.unify(&Type::Nil, resolved_exp, span)?;
                Ok(TypedPattern {
                    kind: TypedPatternKind::Nil,
                    ty: Type::Nil,
                    span,
                })
            }
            ConstVal::Float(_, _) | ConstVal::String(_) => Err(Diagnostic::new(
                format!(
                    "constant `{}` of type `{}` cannot be used in a pattern",
                    name,
                    cty.display()
                ),
                span,
            )),
        }
    }

    fn check_exhaustiveness(
        &mut self,
        scrut_ty: &Type,
        arms: &[TypedCaseArm],
        span: Span,
    ) -> Result<(), Diagnostic> {
        let r = self.unifier.resolve(scrut_ty);
        let has_catchall = arms
            .iter()
            .any(|a| is_irrefutable_pattern(&a.pattern, self.env));
        if has_catchall {
            return Ok(());
        }

        match r {
            Type::Bool => {
                let mut seen_true = false;
                let mut seen_false = false;
                for a in arms {
                    mark_covered_bool(&a.pattern, &mut seen_true, &mut seen_false);
                }
                if !seen_true || !seen_false {
                    return Err(Diagnostic::new(
                        "non-exhaustive `case` on `Bool`: missing `True` or `False`",
                        span,
                    ));
                }
                Ok(())
            }
            Type::Nil => {
                if arms.iter().any(|a| has_nil_pattern(&a.pattern)) {
                    Ok(())
                } else {
                    Err(Diagnostic::new("non-exhaustive `case` on `Nil`", span))
                }
            }
            Type::Adt { name, .. } => {
                let sig = self.env.types.get(&name).unwrap();
                let mut covered = vec![false; sig.variants.len()];
                for a in arms {
                    mark_covered_adt(&a.pattern, self.env, &mut covered);
                }
                let missing: Vec<&str> = sig
                    .variants
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !covered[*i])
                    .map(|(_, v)| v.name.as_str())
                    .collect();
                if !missing.is_empty() {
                    return Err(Diagnostic::new(
                        format!(
                            "non-exhaustive `case` on `{}`: missing pattern(s) {}",
                            name,
                            missing.join(", ")
                        ),
                        span,
                    ));
                }
                Ok(())
            }
            _ => Err(Diagnostic::new(
                format!(
                    "non-exhaustive `case` on `{}`: add a wildcard `_ -> ...` arm",
                    r.display()
                ),
                span,
            )),
        }
    }

    fn resolve_ty_strict(&mut self, ty: &Type, span: Span) -> Result<Type, Diagnostic> {
        let r = self.unifier.resolve(ty);
        if contains_unresolved_var(&r) {
            return Err(self.cannot_infer_diag(
                format!(
                    "cannot infer concrete type (inferred `{}`); add a type annotation",
                    r.display_inferred()
                ),
                &r,
                span,
                "add an explicit type annotation on the `let` binding, e.g. `let x: Vec(Int) = vec.new()`",
            ));
        }
        Ok(r)
    }

    fn resolve_block(&mut self, block: &mut TypedBlock) -> Result<(), Diagnostic> {
        for s in &mut block.stmts {
            self.resolve_stmt(s)?;
        }
        if let Some(tail) = &mut block.tail {
            self.resolve_expr(tail)?;
        }
        block.ty = self.resolve_ty_strict(&block.ty, block.span)?;
        Ok(())
    }

    fn resolve_stmt(&mut self, stmt: &mut TypedStmt) -> Result<(), Diagnostic> {
        match stmt {
            TypedStmt::Let { ty, value, span, .. } => {
                self.resolve_expr(value)?;
                *ty = self.resolve_ty_strict(ty, *span)?;
            }
            TypedStmt::Assign { steps, value, span, .. } => {
                for step in steps {
                    match step {
                        TypedPlaceStep::Field { field_ty, .. } => {
                            *field_ty = self.resolve_ty_strict(field_ty, *span)?;
                        }
                        TypedPlaceStep::Index {
                            index,
                            container_ty,
                            elem_ty,
                            ..
                        } => {
                            self.resolve_expr(index)?;
                            *container_ty = self.resolve_ty_strict(container_ty, *span)?;
                            *elem_ty = self.resolve_ty_strict(elem_ty, *span)?;
                        }
                    }
                }
                self.resolve_expr(value)?;
            }
            TypedStmt::While { cond, body, .. } => {
                self.resolve_expr(cond)?;
                self.resolve_block(body)?;
            }
            TypedStmt::ForRange {
                start, end, body, ..
            } => {
                self.resolve_expr(start)?;
                self.resolve_expr(end)?;
                self.resolve_block(body)?;
            }
            TypedStmt::ForVec {
                var_id,
                var_mode,
                elem_ty,
                iter,
                borrowed,
                body,
                span,
                ..
            } => {
                self.resolve_expr(iter)?;
                *elem_ty = self.resolve_ty_strict(elem_ty, *span)?;
                self.resolve_block(body)?;
                if *borrowed && self.env.is_copy(elem_ty) && *var_mode == ParamMode::Ref {
                    *var_mode = ParamMode::Owned;
                    let set = HashSet::from([*var_id]);
                    fix_owned_modes_in_block(body, &set);
                }
            }
            TypedStmt::Defer { expr, .. } => self.resolve_expr(expr)?,
            TypedStmt::Expr(e) => self.resolve_expr(e)?,
        }
        Ok(())
    }

    fn resolve_expr(&mut self, expr: &mut TypedExpr) -> Result<(), Diagnostic> {
        match &mut expr.kind {
            TypedExprKind::Int(_)
            | TypedExprKind::Float(_)
            | TypedExprKind::Bool(_)
            | TypedExprKind::Nil
            | TypedExprKind::String(_)
            | TypedExprKind::StrViewLit(_)
            | TypedExprKind::Var { .. } => {}
            TypedExprKind::Unary { expr: inner, .. } => self.resolve_expr(inner)?,
            TypedExprKind::Try {
                expr: inner,
                ret_type,
                ..
            } => {
                self.resolve_expr(inner)?;
                *ret_type = self.resolve_ty_strict(ret_type, expr.span)?;
            }
            TypedExprKind::Binary { lhs, rhs, .. } => {
                self.resolve_expr(lhs)?;
                self.resolve_expr(rhs)?;
            }
            TypedExprKind::Call { callee, args } => {
                for a in args {
                    self.resolve_expr(&mut a.expr)?;
                }
                expr.ty = self.resolve_ty_strict(&expr.ty, expr.span)?;
                match callee {
                    Callee::User { type_args, .. } | Callee::Builtin { type_args, .. } => {
                        for ta in type_args {
                            *ta = self.resolve_ty_strict(ta, expr.span)?;
                        }
                    }
                    Callee::ClosureVar { .. } => {}
                }
            }
            TypedExprKind::ArrayLit { elem_ty, elems } => {
                *elem_ty = self.resolve_ty_strict(elem_ty, expr.span)?;
                for e in elems {
                    self.resolve_expr(e)?;
                }
            }
            TypedExprKind::ArrayRepeat { elem_ty, value, .. } => {
                *elem_ty = self.resolve_ty_strict(elem_ty, expr.span)?;
                self.resolve_expr(value)?;
            }
            TypedExprKind::Index { target, index, .. } => {
                self.resolve_expr(target)?;
                self.resolve_expr(index)?;
            }
            TypedExprKind::FieldAccess { target, .. } => {
                self.resolve_expr(target)?;
            }
            TypedExprKind::Constructor {
                type_args, args, ..
            } => {
                for a in args {
                    self.resolve_expr(a)?;
                }
                expr.ty = self.resolve_ty_strict(&expr.ty, expr.span)?;
                for ta in type_args {
                    *ta = self.resolve_ty_strict(ta, expr.span)?;
                }
            }
            TypedExprKind::Case {
                scrutinee,
                scrutinee_borrowed,
                arms,
                ..
            } => {
                self.resolve_expr(scrutinee)?;
                let sb = *scrutinee_borrowed;
                for arm in arms {
                    self.resolve_pattern(&mut arm.pattern)?;
                    if sb {
                        let mut to_owned = HashSet::new();
                        fix_copy_pattern_vars(&mut arm.pattern, self.env, &mut to_owned);
                        if !to_owned.is_empty() {
                            fix_owned_modes_in_expr(&mut arm.body, &to_owned);
                        }
                    }
                    self.resolve_expr(&mut arm.body)?;
                }
            }
            TypedExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.resolve_expr(cond)?;
                self.resolve_block(then_branch)?;
                if let Some(eb) = else_branch {
                    self.resolve_expr(eb)?;
                }
            }
            TypedExprKind::Block(b) => self.resolve_block(b)?,
            TypedExprKind::Spawn { captures, body } => {
                self.resolve_block(body)?;
                let mut to_owned = HashSet::new();
                for cap in captures {
                    cap.ty = self.resolve_ty_strict(&cap.ty, cap.span)?;
                    if cap.ty.contains_view() {
                        return Err(Diagnostic::new(
                            format!(
                                "cannot capture second-class view `{}` in `spawn`",
                                cap.name
                            ),
                            cap.span,
                        ));
                    }
                    if self.env.is_copy(&cap.ty) && cap.capture_mode != CaptureMode::Copy {
                        cap.capture_mode = CaptureMode::Copy;
                        to_owned.insert(cap.inner_id);
                    }
                }
                if !to_owned.is_empty() {
                    fix_owned_modes_in_block(body, &to_owned);
                }
            }
            TypedExprKind::Closure {
                captures,
                params,
                ret_type,
                body,
            } => {
                for cap in captures {
                    cap.ty = self.resolve_ty_strict(&cap.ty, cap.span)?;
                }
                for p in params {
                    p.ty = self.resolve_ty_strict(&p.ty, p.span)?;
                }
                *ret_type = self.resolve_ty_strict(ret_type, expr.span)?;
                self.resolve_block(body)?;
            }
            TypedExprKind::OwnedClosure {
                captures,
                params,
                ret_type,
                body,
            } => {
                for cap in captures {
                    cap.ty = self.resolve_ty_strict(&cap.ty, cap.span)?;
                    if cap.ty.contains_second_class() {
                        return Err(Diagnostic::new(
                            format!(
                                "escaping `Fn` closure cannot capture second-class value `{}` of type `{}`",
                                cap.name,
                                cap.ty.display()
                            ),
                            cap.span,
                        )
                        .with_help("convert views to owned `String` or `Vec` before capturing in `Fn`"));
                    }
                    if !self.env.is_copy(&cap.ty) && cap.outer_mode != ParamMode::Owned {
                        return Err(Diagnostic::new(
                            format!(
                                "escaping `Fn` closure cannot capture borrowed value `{}` by move",
                                cap.name
                            ),
                            cap.span,
                        )
                        .with_help(format!(
                            "call `clone(&{})` into a local variable before capturing",
                            cap.name
                        )));
                    }
                }
                for p in params {
                    p.ty = self.resolve_ty_strict(&p.ty, p.span)?;
                }
                *ret_type = self.resolve_ty_strict(ret_type, expr.span)?;
                self.resolve_block(body)?;
            }
            TypedExprKind::OwnedClosureCall { callee, args, .. } => {
                self.resolve_expr(callee)?;
                for a in args {
                    self.resolve_expr(&mut a.expr)?;
                }
            }
            TypedExprKind::ThreadScope { body } => self.resolve_block(body)?,
            TypedExprKind::Break | TypedExprKind::Continue => {}
            TypedExprKind::Return(Some(v)) => self.resolve_expr(v)?,
            TypedExprKind::Return(None) => {}
        }
        expr.ty = self.resolve_ty_strict(&expr.ty, expr.span)?;
        Ok(())
    }

    fn resolve_pattern(&mut self, pat: &mut TypedPattern) -> Result<(), Diagnostic> {
        pat.ty = self.resolve_ty_strict(&pat.ty, pat.span)?;
        match &mut pat.kind {
            TypedPatternKind::Constructor {
                type_args, args, ..
            } => {
                for ta in type_args {
                    *ta = self.resolve_ty_strict(ta, pat.span)?;
                }
                for a in args {
                    self.resolve_pattern(a)?;
                }
            }
            TypedPatternKind::Or(alts) => {
                for alt in alts {
                    self.resolve_pattern(alt)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn resolve_type_expr_in_fn(
    te: &TypeExpr,
    env: &TypeEnv,
    consts: &HashMap<String, (Type, ConstVal)>,
    allowed_params: &mut HashSet<String>,
) -> Result<Type, Diagnostic> {
    collect_type_params(te, &mut Vec::new(), allowed_params);
    resolve_type_expr(te, env, consts, allowed_params)
}

fn contains_unresolved_var(ty: &Type) -> bool {
    match ty {
        Type::Var(_) => true,
        Type::Vec(inner)
        | Type::Slice(inner)
        | Type::Array(inner, _)
        | Type::Box(inner)
        | Type::Pool(inner)
        | Type::Handle(inner)
        | Type::ArenaRef(inner)
        | Type::ArenaSlice(inner)
        | Type::Mutex(inner)
        | Type::Thread(inner)
        | Type::Chan(inner) => contains_unresolved_var(inner),
        Type::Map(k, v) => contains_unresolved_var(k) || contains_unresolved_var(v),
        Type::Fn { params, ret } => {
            params.iter().any(|(_, t)| contains_unresolved_var(t)) || contains_unresolved_var(ret)
        }
        Type::Adt { args, .. } => args.iter().any(contains_unresolved_var),
        _ => false,
    }
}

fn check_no_chan_of_thread(ty: &Type, env: &TypeEnv, span: Span) -> Result<(), Diagnostic> {
    let mut visiting = HashSet::new();
    check_no_chan_of_thread_inner(ty, env, span, &mut visiting)
}

fn check_no_chan_of_thread_inner(
    ty: &Type,
    env: &TypeEnv,
    span: Span,
    visiting: &mut HashSet<String>,
) -> Result<(), Diagnostic> {
    match ty {
        Type::Chan(inner) => {
            if env.contains_thread(inner) {
                return Err(Diagnostic::new(
                    format!(
                        "`Chan` cannot hold values of type `{}` containing `Thread`",
                        inner.display()
                    ),
                    span,
                ));
            }
            check_no_chan_of_thread_inner(inner, env, span, visiting)
        }
        Type::Mutex(inner) => {
            if env.contains_thread(inner) {
                return Err(Diagnostic::new(
                    format!(
                        "`Mutex` cannot hold values of type `{}` containing `Thread`",
                        inner.display()
                    ),
                    span,
                ));
            }
            check_no_chan_of_thread_inner(inner, env, span, visiting)
        }
        Type::Vec(inner)
        | Type::Slice(inner)
        | Type::Array(inner, _)
        | Type::Box(inner)
        | Type::Pool(inner)
        | Type::Thread(inner) => {
            check_no_chan_of_thread_inner(inner, env, span, visiting)
        }
        Type::Map(k, v) => {
            check_no_chan_of_thread_inner(k, env, span, visiting)?;
            check_no_chan_of_thread_inner(v, env, span, visiting)
        }
        Type::Adt { name, args } => {
            for a in args {
                check_no_chan_of_thread_inner(a, env, span, visiting)?;
            }
            if !visiting.insert(name.clone()) {
                return Ok(());
            }
            if let Some(sig) = env.types.get(name) {
                let sub: HashMap<String, Type> = sig
                    .type_params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();
                for v in &sig.variants {
                    for f in &v.fields {
                        let cf = f.substitute(&sub);
                        check_no_chan_of_thread_inner(&cf, env, span, visiting)?;
                    }
                }
            }
            visiting.remove(name);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn fix_owned_modes_in_block(block: &mut TypedBlock, to_owned: &HashSet<VarId>) {
    for s in &mut block.stmts {
        match s {
            TypedStmt::Let { value, .. } => fix_owned_modes_in_expr(value, to_owned),
            TypedStmt::Assign {
                target_id,
                root_mode,
                steps,
                value,
                ..
            } => {
                if to_owned.contains(target_id) {
                    *root_mode = ParamMode::Owned;
                }
                for step in steps {
                    if let TypedPlaceStep::Index { index, .. } = step {
                        fix_owned_modes_in_expr(index, to_owned);
                    }
                }
                fix_owned_modes_in_expr(value, to_owned);
            }
            TypedStmt::While { cond, body, .. } => {
                fix_owned_modes_in_expr(cond, to_owned);
                fix_owned_modes_in_block(body, to_owned);
            }
            TypedStmt::ForRange {
                start, end, body, ..
            } => {
                fix_owned_modes_in_expr(start, to_owned);
                fix_owned_modes_in_expr(end, to_owned);
                fix_owned_modes_in_block(body, to_owned);
            }
            TypedStmt::ForVec { iter, body, .. } => {
                fix_owned_modes_in_expr(iter, to_owned);
                fix_owned_modes_in_block(body, to_owned);
            }
            TypedStmt::Defer { expr, .. } => fix_owned_modes_in_expr(expr, to_owned),
            TypedStmt::Expr(e) => fix_owned_modes_in_expr(e, to_owned),
        }
    }
    if let Some(tail) = &mut block.tail {
        fix_owned_modes_in_expr(tail, to_owned);
    }
}

fn fix_owned_modes_in_expr(expr: &mut TypedExpr, to_owned: &HashSet<VarId>) {
    match &mut expr.kind {
        TypedExprKind::Var { id, mode, .. } => {
            if to_owned.contains(id) {
                *mode = ParamMode::Owned;
            }
        }
        TypedExprKind::Unary { expr: inner, .. }
        | TypedExprKind::Try { expr: inner, .. } => fix_owned_modes_in_expr(inner, to_owned),
        TypedExprKind::Binary { lhs, rhs, .. } => {
            fix_owned_modes_in_expr(lhs, to_owned);
            fix_owned_modes_in_expr(rhs, to_owned);
        }
        TypedExprKind::Call { args, .. } => {
            for a in args {
                fix_owned_modes_in_expr(&mut a.expr, to_owned);
            }
        }
        TypedExprKind::OwnedClosureCall { callee, args, .. } => {
            fix_owned_modes_in_expr(callee, to_owned);
            for a in args {
                fix_owned_modes_in_expr(&mut a.expr, to_owned);
            }
        }
        TypedExprKind::ArrayLit { elems, .. } => {
            for e in elems {
                fix_owned_modes_in_expr(e, to_owned);
            }
        }
        TypedExprKind::ArrayRepeat { value, .. } => fix_owned_modes_in_expr(value, to_owned),
        TypedExprKind::Index { target, index, .. } => {
            fix_owned_modes_in_expr(target, to_owned);
            fix_owned_modes_in_expr(index, to_owned);
        }
        TypedExprKind::FieldAccess { target, .. } => fix_owned_modes_in_expr(target, to_owned),
        TypedExprKind::Constructor { args, .. } => {
            for a in args {
                fix_owned_modes_in_expr(a, to_owned);
            }
        }
        TypedExprKind::Case {
            scrutinee, arms, ..
        } => {
            fix_owned_modes_in_expr(scrutinee, to_owned);
            for arm in arms {
                fix_owned_modes_in_expr(&mut arm.body, to_owned);
            }
        }
        TypedExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            fix_owned_modes_in_expr(cond, to_owned);
            fix_owned_modes_in_block(then_branch, to_owned);
            if let Some(eb) = else_branch {
                fix_owned_modes_in_expr(eb, to_owned);
            }
        }
        TypedExprKind::Block(b) | TypedExprKind::ThreadScope { body: b } => {
            fix_owned_modes_in_block(b, to_owned);
        }
        TypedExprKind::Spawn { captures, body } => {
            for c in captures {
                if to_owned.contains(&c.outer_id) {
                    c.outer_mode = ParamMode::Owned;
                }
            }
            fix_owned_modes_in_block(body, to_owned);
        }
        TypedExprKind::Closure { captures, body, .. } => {
            for c in captures {
                if to_owned.contains(&c.outer_id) {
                    c.outer_mode = ParamMode::Owned;
                }
            }
            fix_owned_modes_in_block(body, to_owned);
        }
        TypedExprKind::OwnedClosure { captures, body, .. } => {
            for c in captures {
                if to_owned.contains(&c.outer_id) {
                    c.outer_mode = ParamMode::Owned;
                }
            }
            fix_owned_modes_in_block(body, to_owned);
        }
        TypedExprKind::Return(Some(v)) => {
            fix_owned_modes_in_expr(v, to_owned);
        }
        _ => {}
    }
}

fn collect_moved_vars_in_block(
    block: &Block,
    outer_shadowed: &HashSet<String>,
    tail_is_value: bool,
    out: &mut HashSet<String>,
) {
    let mut shadowed = outer_shadowed.clone();
    for s in &block.stmts {
        match s {
            Stmt::Let { name, value, .. } => {
                collect_moved_vars_in_expr(value, &shadowed, true, out);
                shadowed.insert(name.clone());
            }
            Stmt::LetElse {
                pattern,
                value,
                else_body,
                ..
            } => {
                let val_moves = !matches!(value.kind, ExprKind::Borrow { .. });
                collect_moved_vars_in_expr(value, &shadowed, val_moves, out);
                collect_moved_vars_in_block(else_body, &shadowed, false, out);
                collect_pattern_bound_names(pattern, &mut shadowed);
            }
            Stmt::LetPat { pattern, value, .. } => {
                let val_moves = !matches!(value.kind, ExprKind::Borrow { .. });
                collect_moved_vars_in_expr(value, &shadowed, val_moves, out);
                collect_pattern_bound_names(pattern, &mut shadowed);
            }
            Stmt::Assign { target, value, .. } => {
                for step in &target.steps {
                    if let PlaceStep::Index(idx) = step {
                        collect_moved_vars_in_expr(idx, &shadowed, false, out);
                    }
                }
                collect_moved_vars_in_expr(value, &shadowed, true, out);
            }
            Stmt::While { cond, body, .. } => {
                collect_moved_vars_in_expr(cond, &shadowed, false, out);
                collect_moved_vars_in_block(body, &shadowed, false, out);
            }
            Stmt::WhileLet {
                pattern,
                scrutinee,
                body,
                ..
            } => {
                let s_moves = !matches!(scrutinee.kind, ExprKind::Borrow { .. });
                collect_moved_vars_in_expr(scrutinee, &shadowed, s_moves, out);
                let mut inner_shadowed = shadowed.clone();
                collect_pattern_bound_names(pattern, &mut inner_shadowed);
                collect_moved_vars_in_block(body, &inner_shadowed, false, out);
            }
            Stmt::For {
                var, iter, body, ..
            } => {
                match iter {
                    ForIter::Range { start, end, .. } => {
                        collect_moved_vars_in_expr(start, &shadowed, false, out);
                        collect_moved_vars_in_expr(end, &shadowed, false, out);
                    }
                    ForIter::Collection(c) => {
                        let c_moves = !matches!(c.kind, ExprKind::Borrow { .. });
                        collect_moved_vars_in_expr(c, &shadowed, c_moves, out);
                    }
                }
                let mut inner_shadowed = shadowed.clone();
                inner_shadowed.insert(var.clone());
                collect_moved_vars_in_block(body, &inner_shadowed, false, out);
            }
            Stmt::Defer { expr, .. } => {
                collect_moved_vars_in_expr(expr, &shadowed, false, out);
            }
            Stmt::Expr(expr) => {
                collect_moved_vars_in_expr(expr, &shadowed, true, out);
            }
        }
    }
    if let Some(t) = &block.tail {
        collect_moved_vars_in_expr(t, &shadowed, tail_is_value, out);
    }
}

fn collect_moved_vars_in_expr(
    expr: &Expr,
    shadowed: &HashSet<String>,
    in_value_pos: bool,
    out: &mut HashSet<String>,
) {
    match &expr.kind {
        ExprKind::Var(name) => {
            if in_value_pos && !shadowed.contains(name) {
                out.insert(name.clone());
            }
        }
        ExprKind::Borrow { inner, .. } => {
            collect_moved_vars_in_expr(inner, shadowed, false, out);
        }
        ExprKind::StringInterp(parts) => {
            for p in parts {
                if let InterpPart::Expr(e) = p {
                    collect_moved_vars_in_expr(e, shadowed, false, out);
                }
            }
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                collect_moved_vars_in_expr(e, shadowed, true, out);
            }
        }
        ExprKind::ArrayRepeat { value, .. } => {
            collect_moved_vars_in_expr(value, shadowed, true, out);
        }
        ExprKind::Index { target, index } => {
            collect_moved_vars_in_expr(target, shadowed, false, out);
            collect_moved_vars_in_expr(index, shadowed, false, out);
        }
        ExprKind::Unary { expr: inner, .. } | ExprKind::FieldAccess { target: inner, .. } => {
            collect_moved_vars_in_expr(inner, shadowed, false, out);
        }
        ExprKind::Try(inner) => {
            collect_moved_vars_in_expr(inner, shadowed, true, out);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            collect_moved_vars_in_expr(lhs, shadowed, false, out);
            collect_moved_vars_in_expr(rhs, shadowed, false, out);
        }
        ExprKind::Call { callee, args } => {
            collect_moved_vars_in_expr(callee, shadowed, false, out);
            let auto_borrows =
                matches!(&callee.kind, ExprKind::Var(n) if n == "assert_eq" || n == "assert_ne");
            for a in args {
                collect_moved_vars_in_expr(&a.value, shadowed, !auto_borrows, out);
            }
        }
        ExprKind::Constructor { args, .. } => {
            for a in args {
                collect_moved_vars_in_expr(&a.value, shadowed, true, out);
            }
        }
        ExprKind::Case { scrutinee, arms } => {
            let s_moves = !matches!(scrutinee.kind, ExprKind::Borrow { .. });
            collect_moved_vars_in_expr(scrutinee, shadowed, s_moves, out);
            for arm in arms {
                let mut inner_shadowed = shadowed.clone();
                collect_pattern_bound_names(&arm.pattern, &mut inner_shadowed);
                collect_moved_vars_in_expr(&arm.body, &inner_shadowed, in_value_pos, out);
            }
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_moved_vars_in_expr(cond, shadowed, false, out);
            collect_moved_vars_in_block(then_branch, shadowed, in_value_pos, out);
            if let Some(eb) = else_branch {
                collect_moved_vars_in_expr(eb, shadowed, in_value_pos, out);
            }
        }
        ExprKind::Block(b) | ExprKind::ThreadScope(b) => {
            collect_moved_vars_in_block(b, shadowed, in_value_pos, out);
        }
        ExprKind::Spawn(b) => {
            collect_moved_vars_in_block(b, shadowed, true, out);
        }
        ExprKind::Closure { params, body, .. }
        | ExprKind::OwnedClosure { params, body, .. } => {
            let mut inner_shadowed = shadowed.clone();
            for p in params {
                inner_shadowed.insert(p.name.clone());
            }
            collect_moved_vars_in_block(body, &inner_shadowed, true, out);
        }
        ExprKind::Return(Some(v)) => collect_moved_vars_in_expr(v, shadowed, true, out),
        ExprKind::Int(..)
        | ExprKind::Float(..)
        | ExprKind::Bool(_)
        | ExprKind::Nil
        | ExprKind::String(_)
        | ExprKind::Break
        | ExprKind::Continue
        | ExprKind::Return(None) => {}
    }
}

fn collect_mutated_vars_in_block(
    block: &Block,
    outer_shadowed: &HashSet<String>,
    out: &mut HashSet<String>,
) {
    let mut shadowed = outer_shadowed.clone();
    for s in &block.stmts {
        match s {
            Stmt::Let { name, value, .. } => {
                collect_mutated_vars_in_expr(value, &shadowed, out);
                shadowed.insert(name.clone());
            }
            Stmt::LetElse {
                pattern,
                value,
                else_body,
                ..
            } => {
                collect_mutated_vars_in_expr(value, &shadowed, out);
                collect_mutated_vars_in_block(else_body, &shadowed, out);
                collect_pattern_bound_names(pattern, &mut shadowed);
            }
            Stmt::LetPat { pattern, value, .. } => {
                collect_mutated_vars_in_expr(value, &shadowed, out);
                collect_pattern_bound_names(pattern, &mut shadowed);
            }
            Stmt::Assign { target, value, .. } => {
                if !shadowed.contains(&target.root) {
                    out.insert(target.root.clone());
                }
                for step in &target.steps {
                    if let PlaceStep::Index(idx) = step {
                        collect_mutated_vars_in_expr(idx, &shadowed, out);
                    }
                }
                collect_mutated_vars_in_expr(value, &shadowed, out);
            }
            Stmt::While { cond, body, .. } => {
                collect_mutated_vars_in_expr(cond, &shadowed, out);
                collect_mutated_vars_in_block(body, &shadowed, out);
            }
            Stmt::WhileLet {
                pattern,
                scrutinee,
                body,
                ..
            } => {
                collect_mutated_vars_in_expr(scrutinee, &shadowed, out);
                let mut inner_shadowed = shadowed.clone();
                collect_pattern_bound_names(pattern, &mut inner_shadowed);
                collect_mutated_vars_in_block(body, &inner_shadowed, out);
            }
            Stmt::For {
                var, iter, body, ..
            } => {
                match iter {
                    ForIter::Range { start, end, .. } => {
                        collect_mutated_vars_in_expr(start, &shadowed, out);
                        collect_mutated_vars_in_expr(end, &shadowed, out);
                    }
                    ForIter::Collection(c) => {
                        collect_mutated_vars_in_expr(c, &shadowed, out);
                    }
                }
                let mut inner_shadowed = shadowed.clone();
                inner_shadowed.insert(var.clone());
                collect_mutated_vars_in_block(body, &inner_shadowed, out);
            }
            Stmt::Defer { expr, .. } | Stmt::Expr(expr) => {
                collect_mutated_vars_in_expr(expr, &shadowed, out);
            }
        }
    }
    if let Some(t) = &block.tail {
        collect_mutated_vars_in_expr(t, &shadowed, out);
    }
}

fn collect_pattern_bound_names(pat: &Pattern, out: &mut HashSet<String>) {
    match &pat.kind {
        PatternKind::Var(name) => {
            out.insert(name.clone());
        }
        PatternKind::Constructor { args, .. } => {
            for a in args {
                collect_pattern_bound_names(&a.pattern, out);
            }
        }
        PatternKind::Or(alts) => {
            for alt in alts {
                collect_pattern_bound_names(alt, out);
            }
        }
        PatternKind::Wildcard
        | PatternKind::Int(..)
        | PatternKind::Bool(_)
        | PatternKind::Nil
        | PatternKind::Const { .. }
        | PatternKind::Range { .. } => {}
    }
}

fn expr_place_root(mut expr: &Expr) -> Option<&str> {
    loop {
        match &expr.kind {
            ExprKind::Var(name) => return Some(name.as_str()),
            ExprKind::FieldAccess { target, .. } | ExprKind::Index { target, .. } => {
                expr = target;
            }
            _ => return None,
        }
    }
}

fn collect_mutated_vars_in_expr(
    expr: &Expr,
    shadowed: &HashSet<String>,
    out: &mut HashSet<String>,
) {
    match &expr.kind {
        ExprKind::Borrow { mutable, inner } => {
            if *mutable {
                if let Some(root) = expr_place_root(inner) {
                    if !shadowed.contains(root) {
                        out.insert(root.to_string());
                    }
                }
            }
            collect_mutated_vars_in_expr(inner, shadowed, out);
        }
        ExprKind::StringInterp(parts) => {
            for p in parts {
                if let InterpPart::Expr(e) = p {
                    collect_mutated_vars_in_expr(e, shadowed, out);
                }
            }
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                collect_mutated_vars_in_expr(e, shadowed, out);
            }
        }
        ExprKind::ArrayRepeat { value, .. } => collect_mutated_vars_in_expr(value, shadowed, out),
        ExprKind::Index { target, index } => {
            collect_mutated_vars_in_expr(target, shadowed, out);
            collect_mutated_vars_in_expr(index, shadowed, out);
        }
        ExprKind::Unary { expr: inner, .. }
        | ExprKind::Try(inner)
        | ExprKind::FieldAccess { target: inner, .. } => {
            collect_mutated_vars_in_expr(inner, shadowed, out);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            collect_mutated_vars_in_expr(lhs, shadowed, out);
            collect_mutated_vars_in_expr(rhs, shadowed, out);
        }
        ExprKind::Call { callee, args } => {
            collect_mutated_vars_in_expr(callee, shadowed, out);
            for a in args {
                collect_mutated_vars_in_expr(&a.value, shadowed, out);
            }
        }
        ExprKind::Constructor { args, .. } => {
            for a in args {
                collect_mutated_vars_in_expr(&a.value, shadowed, out);
            }
        }
        ExprKind::Case { scrutinee, arms } => {
            collect_mutated_vars_in_expr(scrutinee, shadowed, out);
            for arm in arms {
                let mut inner_shadowed = shadowed.clone();
                collect_pattern_bound_names(&arm.pattern, &mut inner_shadowed);
                collect_mutated_vars_in_expr(&arm.body, &inner_shadowed, out);
            }
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_mutated_vars_in_expr(cond, shadowed, out);
            collect_mutated_vars_in_block(then_branch, shadowed, out);
            if let Some(eb) = else_branch {
                collect_mutated_vars_in_expr(eb, shadowed, out);
            }
        }
        ExprKind::Block(b) | ExprKind::Spawn(b) | ExprKind::ThreadScope(b) => {
            collect_mutated_vars_in_block(b, shadowed, out);
        }
        ExprKind::Closure { params, body, .. }
        | ExprKind::OwnedClosure { params, body, .. } => {
            let mut inner_shadowed = shadowed.clone();
            for p in params {
                inner_shadowed.insert(p.name.clone());
            }
            collect_mutated_vars_in_block(body, &inner_shadowed, out);
        }
        ExprKind::Return(Some(v)) => collect_mutated_vars_in_expr(v, shadowed, out),
        ExprKind::Int(..)
        | ExprKind::Float(..)
        | ExprKind::Bool(_)
        | ExprKind::Nil
        | ExprKind::String(_)
        | ExprKind::Var(_)
        | ExprKind::Break
        | ExprKind::Continue
        | ExprKind::Return(None) => {}
    }
}

fn typed_expr_diverges(expr: &TypedExpr) -> bool {
    match &expr.kind {
        TypedExprKind::Break | TypedExprKind::Continue | TypedExprKind::Return(_) => true,
        TypedExprKind::Block(b) | TypedExprKind::ThreadScope { body: b } => typed_block_diverges(b),
        TypedExprKind::Case {
            scrutinee, arms, ..
        } => typed_expr_diverges(scrutinee) || arms.iter().all(|a| typed_expr_diverges(&a.body)),
        TypedExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            typed_expr_diverges(cond)
                || (typed_block_diverges(then_branch)
                    && else_branch.as_ref().is_some_and(|e| typed_expr_diverges(e)))
        }
        TypedExprKind::Unary { expr: inner, .. }
        | TypedExprKind::FieldAccess { target: inner, .. }
        | TypedExprKind::Try { expr: inner, .. } => typed_expr_diverges(inner),
        TypedExprKind::Binary { op, lhs, rhs, .. } => {
            typed_expr_diverges(lhs)
                || (!matches!(op, BinaryOp::And | BinaryOp::Or) && typed_expr_diverges(rhs))
        }
        TypedExprKind::ArrayLit { elems, .. } => elems.iter().any(typed_expr_diverges),
        TypedExprKind::ArrayRepeat { value, .. } => typed_expr_diverges(value),
        TypedExprKind::Index { target, index, .. } => {
            typed_expr_diverges(target) || typed_expr_diverges(index)
        }
        TypedExprKind::Call { args, .. } => args.iter().any(|a| typed_expr_diverges(&a.expr)),
        TypedExprKind::OwnedClosureCall { callee, args, .. } => {
            typed_expr_diverges(callee) || args.iter().any(|a| typed_expr_diverges(&a.expr))
        }
        TypedExprKind::Constructor { args, .. } => args.iter().any(typed_expr_diverges),
        _ => false,
    }
}

fn typed_stmt_diverges(stmt: &TypedStmt) -> bool {
    match stmt {
        TypedStmt::Let { value, .. } | TypedStmt::Expr(value) => typed_expr_diverges(value),
        TypedStmt::Assign { steps, value, .. } => {
            typed_expr_diverges(value)
                || steps.iter().any(|s| {
                    matches!(s, TypedPlaceStep::Index { index, .. } if typed_expr_diverges(index))
                })
        }
        TypedStmt::While { cond, .. } => typed_expr_diverges(cond),
        TypedStmt::ForRange { start, end, .. } => {
            typed_expr_diverges(start) || typed_expr_diverges(end)
        }
        TypedStmt::ForVec { iter, .. } => typed_expr_diverges(iter),
        TypedStmt::Defer { .. } => false,
    }
}

fn typed_block_diverges(block: &TypedBlock) -> bool {
    for s in &block.stmts {
        if typed_stmt_diverges(s) {
            return true;
        }
    }
    block
        .tail
        .as_ref()
        .is_some_and(|t| typed_expr_diverges(t))
}

impl<'a> Checker<'a> {
    fn is_discardable_bool_expr(&mut self, expr: &TypedExpr) -> bool {
        if !matches!(self.unifier.resolve(&expr.ty), Type::Bool) {
            return false;
        }
        match &expr.kind {
            TypedExprKind::Call {
                callee: Callee::Builtin { .. },
                ..
            } => true,
            TypedExprKind::Block(b) => b
                .tail
                .as_deref()
                .is_some_and(|t| self.is_discardable_bool_expr(t)),
            TypedExprKind::If {
                then_branch,
                else_branch: Some(eb),
                ..
            } => {
                let then_ok = typed_block_diverges(then_branch)
                    || matches!(self.unifier.resolve(&then_branch.ty), Type::Nil)
                    || then_branch
                        .tail
                        .as_deref()
                        .is_some_and(|t| self.is_discardable_bool_expr(t));
                let else_ok = typed_expr_diverges(eb)
                    || matches!(self.unifier.resolve(&eb.ty), Type::Nil)
                    || self.is_discardable_bool_expr(eb);
                then_ok && else_ok
            }
            TypedExprKind::Case { arms, .. } => arms.iter().all(|a| {
                typed_expr_diverges(&a.body)
                    || matches!(self.unifier.resolve(&a.body.ty), Type::Nil)
                    || self.is_discardable_bool_expr(&a.body)
            }),
            _ => false,
        }
    }

    fn coerce_discardable_bool_block_to_nil(&mut self, mut block: TypedBlock) -> TypedBlock {
        if let Some(tail) = block.tail.take() {
            if matches!(
                &tail.kind,
                TypedExprKind::Call {
                    callee: Callee::Builtin { .. },
                    ..
                }
            ) {
                block.stmts.push(TypedStmt::Expr(*tail));
            } else {
                block.tail = Some(Box::new(self.coerce_discardable_bool_to_nil(*tail)));
            }
        }
        block.ty = if typed_block_diverges(&block) {
            Type::Never
        } else {
            Type::Nil
        };
        block
    }

    fn coerce_discardable_bool_to_nil(&mut self, expr: TypedExpr) -> TypedExpr {
        let span = expr.span;
        match expr.kind {
            TypedExprKind::Call { .. } => TypedExpr {
                kind: TypedExprKind::Block(TypedBlock {
                    stmts: vec![TypedStmt::Expr(expr)],
                    tail: None,
                    ty: Type::Nil,
                    span,
                }),
                ty: Type::Nil,
                span,
            },
            TypedExprKind::Block(b) => {
                let nb = self.coerce_discardable_bool_block_to_nil(b);
                let ty = nb.ty.clone();
                TypedExpr {
                    kind: TypedExprKind::Block(nb),
                    ty,
                    span,
                }
            }
            TypedExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let nt = if matches!(self.unifier.resolve(&then_branch.ty), Type::Bool) {
                    self.coerce_discardable_bool_block_to_nil(then_branch)
                } else {
                    then_branch
                };
                let ne = else_branch.map(|eb| {
                    if matches!(self.unifier.resolve(&eb.ty), Type::Bool) {
                        Box::new(self.coerce_discardable_bool_to_nil(*eb))
                    } else {
                        eb
                    }
                });
                TypedExpr {
                    kind: TypedExprKind::If {
                        cond,
                        then_branch: nt,
                        else_branch: ne,
                    },
                    ty: Type::Nil,
                    span,
                }
            }
            TypedExprKind::Case {
                scrutinee,
                scrutinee_borrowed,
                scrutinee_var,
                arms,
            } => {
                let narms = arms
                    .into_iter()
                    .map(|mut a| {
                        if matches!(self.unifier.resolve(&a.body.ty), Type::Bool) {
                            a.body = self.coerce_discardable_bool_to_nil(a.body);
                        }
                        a
                    })
                    .collect();
                TypedExpr {
                    kind: TypedExprKind::Case {
                        scrutinee,
                        scrutinee_borrowed,
                        scrutinee_var,
                        arms: narms,
                    },
                    ty: Type::Nil,
                    span,
                }
            }
            other => TypedExpr {
                kind: other,
                ty: expr.ty,
                span,
            },
        }
    }
}

fn remap_typed_pattern_vars(
    pat: &mut TypedPattern,
    remap: &HashMap<VarId, (VarId, ParamMode)>,
) {
    match &mut pat.kind {
        TypedPatternKind::Var { id, mode, .. } => {
            if let Some(&(target_id, target_mode)) = remap.get(id) {
                *id = target_id;
                *mode = target_mode;
            }
        }
        TypedPatternKind::Constructor { args, .. } => {
            for a in args {
                remap_typed_pattern_vars(a, remap);
            }
        }
        TypedPatternKind::Or(alts) => {
            for alt in alts {
                remap_typed_pattern_vars(alt, remap);
            }
        }
        _ => {}
    }
}

fn fix_copy_pattern_vars(pat: &mut TypedPattern, env: &TypeEnv, to_owned: &mut HashSet<VarId>) {
    match &mut pat.kind {
        TypedPatternKind::Var { id, mode, .. } => {
            if *mode == ParamMode::Ref && env.is_copy(&pat.ty) {
                *mode = ParamMode::Owned;
                to_owned.insert(*id);
            }
        }
        TypedPatternKind::Constructor { args, .. } => {
            for a in args {
                fix_copy_pattern_vars(a, env, to_owned);
            }
        }
        TypedPatternKind::Or(alts) => {
            for alt in alts {
                fix_copy_pattern_vars(alt, env, to_owned);
            }
        }
        _ => {}
    }
}

fn mark_covered_bool(pat: &TypedPattern, seen_true: &mut bool, seen_false: &mut bool) {
    match &pat.kind {
        TypedPatternKind::Bool(true) => *seen_true = true,
        TypedPatternKind::Bool(false) => *seen_false = true,
        TypedPatternKind::Or(alts) => {
            for alt in alts {
                mark_covered_bool(alt, seen_true, seen_false);
            }
        }
        _ => {}
    }
}

fn has_nil_pattern(pat: &TypedPattern) -> bool {
    match &pat.kind {
        TypedPatternKind::Nil => true,
        TypedPatternKind::Or(alts) => alts.iter().any(has_nil_pattern),
        _ => false,
    }
}

fn mark_covered_adt(pat: &TypedPattern, env: &TypeEnv, covered: &mut [bool]) {
    match &pat.kind {
        TypedPatternKind::Constructor {
            variant_idx, args, ..
        } => {
            if args.iter().all(|sub| is_irrefutable_pattern(sub, env)) {
                covered[*variant_idx] = true;
            }
        }
        TypedPatternKind::Or(alts) => {
            for alt in alts {
                mark_covered_adt(alt, env, covered);
            }
        }
        _ => {}
    }
}

fn is_irrefutable_pattern(pat: &TypedPattern, env: &TypeEnv) -> bool {
    match &pat.kind {
        TypedPatternKind::Wildcard | TypedPatternKind::Var { .. } | TypedPatternKind::Nil => true,
        TypedPatternKind::Or(alts) => alts.iter().any(|alt| is_irrefutable_pattern(alt, env)),
        TypedPatternKind::Constructor {
            type_name, args, ..
        } => {
            env.types
                .get(type_name)
                .is_some_and(|sig| sig.variants.len() == 1)
                && args.iter().all(|sub| is_irrefutable_pattern(sub, env))
        }
        TypedPatternKind::Int(_)
        | TypedPatternKind::IntRange { .. }
        | TypedPatternKind::Bool(_) => false,
    }
}

fn classify_auto_borrow(expr: &TypedExpr) -> ArgPassMode {
    if extract_typed_place(expr).is_some() {
        ArgPassMode::BorrowRef
    } else {
        ArgPassMode::TempBorrow
    }
}

fn check_int_range(ty: &Type, val: i128, span: Span) -> Result<(), Diagnostic> {
    if let Some((min, max)) = ty.int_range() {
        if val < min || val > max {
            return Err(Diagnostic::new(
                format!(
                    "integer literal `{}` out of range for `{}` ({}..={})",
                    val,
                    ty.display(),
                    min,
                    max
                ),
                span,
            ));
        }
    }
    Ok(())
}

fn numeric_cast_target(name: &str) -> Option<Type> {
    match name {
        "i8" => Some(Type::I8),
        "i16" => Some(Type::I16),
        "i32" => Some(Type::I32),
        "i64" | "int" => Some(Type::Int),
        "u8" | "byte" => Some(Type::U8),
        "u16" => Some(Type::U16),
        "u32" => Some(Type::U32),
        "u64" => Some(Type::U64),
        "f32" => Some(Type::F32),
        "f64" | "float" => Some(Type::Float),
        _ => None,
    }
}

#[derive(Debug, Clone)]
enum ConstVal {
    Int(i128, Option<Type>),
    Float(f64, Option<Type>),
    Bool(bool),
    Nil,
    String(String),
}

impl ConstVal {
    fn ty(&self) -> Type {
        match self {
            ConstVal::Int(_, Some(t)) => t.clone(),
            ConstVal::Int(_, None) => Type::Int,
            ConstVal::Float(_, Some(t)) => t.clone(),
            ConstVal::Float(_, None) => Type::Float,
            ConstVal::Bool(_) => Type::Bool,
            ConstVal::Nil => Type::Nil,
            ConstVal::String(_) => Type::String,
        }
    }
}

fn const_val_to_typed_expr(val: &ConstVal, span: Span) -> TypedExpr {
    let kind = match val {
        ConstVal::Int(v, _) => TypedExprKind::Int(*v),
        ConstVal::Float(v, _) => TypedExprKind::Float(*v),
        ConstVal::Bool(v) => TypedExprKind::Bool(*v),
        ConstVal::Nil => TypedExprKind::Nil,
        ConstVal::String(s) => TypedExprKind::String(s.clone()),
    };
    TypedExpr {
        kind,
        ty: val.ty(),
        span,
    }
}

fn eval_const_by_name(
    name: &str,
    defs: &HashMap<String, &ConstDef>,
    env: &TypeEnv,
    visiting: &mut HashSet<String>,
    resolved: &mut HashMap<String, (Type, ConstVal)>,
) -> Result<(Type, ConstVal), Diagnostic> {
    if let Some(pair) = resolved.get(name) {
        return Ok(pair.clone());
    }
    let cd = defs
        .get(name)
        .copied()
        .ok_or_else(|| Diagnostic::new(format!("unknown constant `{}`", name), Span::default()))?;
    if !visiting.insert(name.to_string()) {
        return Err(Diagnostic::new(
            format!("cyclic const definition involving `{}`", name),
            cd.span,
        ));
    }
    let mut val = eval_const_expr(&cd.value, defs, env, visiting, resolved)?;
    visiting.remove(name);
    let ty = if let Some(te) = &cd.ty {
        let ann = resolve_type_expr(te, env, resolved, &HashSet::new())?;
        if ann.contains_view() {
            return Err(Diagnostic::new(
                format!(
                    "cannot use second-class view type `{}` in `const`",
                    ann.display()
                ),
                te.span,
            ));
        }
        match &mut val {
            ConstVal::Int(n, ty_opt @ None) if ann.is_int() => {
                check_int_range(&ann, *n, cd.span)?;
                *ty_opt = Some(ann.clone());
                ann
            }
            ConstVal::Float(_, ty_opt @ None) if ann.is_float() => {
                *ty_opt = Some(ann.clone());
                ann
            }
            _ => {
                let actual = val.ty();
                if ann != actual {
                    return Err(Diagnostic::new(
                        format!(
                            "type mismatch in const `{}`: expected `{}`, found `{}`",
                            name,
                            ann.display(),
                            actual.display()
                        ),
                        cd.span,
                    ));
                }
                if let ConstVal::Int(n, _) = &val {
                    check_int_range(&ann, *n, cd.span)?;
                }
                ann
            }
        }
    } else {
        if let ConstVal::Int(n, None) = val {
            check_int_range(&Type::Int, n, cd.span)?;
            val = ConstVal::Int(n, Some(Type::Int));
        } else if let ConstVal::Float(f, None) = val {
            val = ConstVal::Float(f, Some(Type::Float));
        }
        val.ty()
    };
    resolved.insert(name.to_string(), (ty.clone(), val.clone()));
    Ok((ty, val))
}

fn merge_const_num_types(
    ta: Option<Type>,
    tb: Option<Type>,
    span: Span,
) -> Result<Option<Type>, Diagnostic> {
    match (ta, tb) {
        (None, None) => Ok(None),
        (Some(t), None) | (None, Some(t)) => Ok(Some(t)),
        (Some(a), Some(b)) if a == b => Ok(Some(a)),
        (Some(a), Some(b)) => Err(Diagnostic::new(
            format!(
                "type mismatch in const expression: `{}` vs `{}`",
                a.display(),
                b.display()
            ),
            span,
        )),
    }
}

fn mask_const_int(val: i128, ty: &Type) -> i128 {
    match ty {
        Type::I8 => (val as i8) as i128,
        Type::I16 => (val as i16) as i128,
        Type::I32 => (val as i32) as i128,
        Type::Int => (val as i64) as i128,
        Type::U8 => (val as u8) as i128,
        Type::U16 => (val as u16) as i128,
        Type::U32 => (val as u32) as i128,
        Type::U64 => (val as u64) as i128,
        _ => val,
    }
}

fn cast_const_val(val: ConstVal, target: &Type, span: Span) -> Result<ConstVal, Diagnostic> {
    let as_i128 = match val {
        ConstVal::Int(n, _) => Some(n),
        ConstVal::Float(f, _) => {
            if target.is_float() {
                let fv = if *target == Type::F32 {
                    (f as f32) as f64
                } else {
                    f
                };
                return Ok(ConstVal::Float(fv, Some(target.clone())));
            }
            Some(f as i128)
        }
        other => {
            return Err(Diagnostic::new(
                format!("cannot cast `{}` in const expression", other.ty().display()),
                span,
            ));
        }
    };
    let n = as_i128.unwrap();
    if target.is_float() {
        let fv = if *target == Type::F32 {
            (n as f32) as f64
        } else {
            n as f64
        };
        return Ok(ConstVal::Float(fv, Some(target.clone())));
    }
    Ok(ConstVal::Int(mask_const_int(n, target), Some(target.clone())))
}

fn eval_const_bit_call(
    op: &str,
    args: &[CallArg],
    span: Span,
    defs: &HashMap<String, &ConstDef>,
    env: &TypeEnv,
    visiting: &mut HashSet<String>,
    resolved: &mut HashMap<String, (Type, ConstVal)>,
) -> Result<ConstVal, Diagnostic> {
    let expected = if op == "not" { 1 } else { 2 };
    if args.len() != expected
        && matches!(op, "not" | "and" | "or" | "xor" | "shl" | "shr")
    {
        return Err(Diagnostic::new(
            format!("function `bit.{}` expects {} argument(s), found {}", op, expected, args.len()),
            span,
        ));
    }
    match op {
        "not" => match eval_const_expr(&args[0].value, defs, env, visiting, resolved)? {
            ConstVal::Int(n, ty_opt) => {
                let t = ty_opt.clone().unwrap_or(Type::Int);
                Ok(ConstVal::Int(mask_const_int(!n, &t), ty_opt))
            }
            other => Err(Diagnostic::new(
                format!("`bit.not` requires an integer type, found `{}`", other.ty().display()),
                args[0].value.span,
            )),
        },
        "and" | "or" | "xor" => {
            let lv = eval_const_expr(&args[0].value, defs, env, visiting, resolved)?;
            let rv = eval_const_expr(&args[1].value, defs, env, visiting, resolved)?;
            match (lv, rv) {
                (ConstVal::Int(a, ta), ConstVal::Int(b, tb)) => {
                    let ty_opt = merge_const_num_types(ta, tb, span)?;
                    let val = match op {
                        "and" => a & b,
                        "or" => a | b,
                        "xor" => a ^ b,
                        _ => unreachable!(),
                    };
                    if let Some(ref ty) = ty_opt {
                        check_int_range(ty, val, span)?;
                    }
                    Ok(ConstVal::Int(val, ty_opt))
                }
                (l, r) => Err(Diagnostic::new(
                    format!(
                        "invalid operands `{}` and `{}` for `bit.{}` in const expression",
                        l.ty().display(),
                        r.ty().display(),
                        op
                    ),
                    span,
                )),
            }
        }
        "shl" | "shr" => {
            let lv = eval_const_expr(&args[0].value, defs, env, visiting, resolved)?;
            let rv = eval_const_expr(&args[1].value, defs, env, visiting, resolved)?;
            match (lv, rv) {
                (ConstVal::Int(a, ta), ConstVal::Int(b, _)) => {
                    let check_ty = ta.clone().unwrap_or(Type::Int);
                    let width = check_ty.int_bit_width().unwrap_or(64) as i128;
                    if b < 0 || b >= width {
                        return Err(Diagnostic::new(
                            format!("shift amount `{}` out of range for `{}`", b, check_ty.display()),
                            span,
                        ));
                    }
                    let res = if op == "shl" {
                        a.checked_shl(b as u32)
                    } else {
                        a.checked_shr(b as u32)
                    }
                    .ok_or_else(|| Diagnostic::new("integer overflow in const expression", span))?;
                    let final_val = if let Some(ref ty) = ta {
                        mask_const_int(res, ty)
                    } else {
                        res
                    };
                    Ok(ConstVal::Int(final_val, ta))
                }
                (l, r) => Err(Diagnostic::new(
                    format!(
                        "invalid operands `{}` and `{}` for `bit.{}` in const expression",
                        l.ty().display(),
                        r.ty().display(),
                        op
                    ),
                    span,
                )),
            }
        }
        _ => Err(Diagnostic::new(
            "expression is not a compile-time constant",
            span,
        )),
    }
}

fn eval_const_expr(
    expr: &Expr,
    defs: &HashMap<String, &ConstDef>,
    env: &TypeEnv,
    visiting: &mut HashSet<String>,
    resolved: &mut HashMap<String, (Type, ConstVal)>,
) -> Result<ConstVal, Diagnostic> {
    match &expr.kind {
        ExprKind::Int(v, suffix) => {
            let ty_opt = suffix.map(Type::from_int_suffix);
            if let Some(ref ty) = ty_opt {
                check_int_range(ty, *v as i128, expr.span)?;
            }
            Ok(ConstVal::Int(*v as i128, ty_opt))
        }
        ExprKind::Float(v, suffix) => {
            Ok(ConstVal::Float(*v, suffix.map(Type::from_float_suffix)))
        }
        ExprKind::Bool(v) => Ok(ConstVal::Bool(*v)),
        ExprKind::Nil => Ok(ConstVal::Nil),
        ExprKind::String(s) => Ok(ConstVal::String(s.clone())),
        ExprKind::Var(name) => {
            if defs.contains_key(name) {
                Ok(eval_const_by_name(name, defs, env, visiting, resolved)?.1)
            } else {
                Err(Diagnostic::new(
                    format!("undefined constant `{}` in const expression", name),
                    expr.span,
                ))
            }
        }
        ExprKind::Constructor { module: None, name, args } if args.is_empty() => {
            if defs.contains_key(name) {
                Ok(eval_const_by_name(name, defs, env, visiting, resolved)?.1)
            } else {
                Err(Diagnostic::new(
                    "expression is not a compile-time constant",
                    expr.span,
                ))
            }
        }
        ExprKind::Call { callee, args } => {
            if let ExprKind::Var(fn_name) = &callee.kind {
                if let Some(target_ty) = numeric_cast_target(fn_name) {
                    if args.len() != 1 {
                        return Err(Diagnostic::new(
                            format!("function `{}` expects 1 argument, found {}", fn_name, args.len()),
                            expr.span,
                        ));
                    }
                    let inner = eval_const_expr(&args[0].value, defs, env, visiting, resolved)?;
                    return cast_const_val(inner, &target_ty, expr.span);
                }
            } else if let ExprKind::FieldAccess { target, field } = &callee.kind {
                if let ExprKind::Var(m) = &target.kind {
                    if m == "bit" {
                        return eval_const_bit_call(
                            field,
                            args,
                            expr.span,
                            defs,
                            env,
                            visiting,
                            resolved,
                        );
                    }
                }
            }
            Err(Diagnostic::new(
                "expression is not a compile-time constant",
                expr.span,
            ))
        }
        ExprKind::Unary { op, expr: inner } => {
            if *op == UnaryOp::Neg {
                if let ExprKind::Int(v, suffix) = &inner.kind {
                    let neg = -(*v as i128);
                    let ty_opt = suffix.map(Type::from_int_suffix);
                    if let Some(ref ty) = ty_opt {
                        if !ty.is_signed_int() {
                            return Err(Diagnostic::new(
                                format!("cannot negate unsigned integer `{}` in const expression", ty.display()),
                                expr.span,
                            ));
                        }
                        check_int_range(ty, neg, expr.span)?;
                    }
                    return Ok(ConstVal::Int(neg, ty_opt));
                }
            }
            let v = eval_const_expr(inner, defs, env, visiting, resolved)?;
            match (op, v) {
                (UnaryOp::Neg, ConstVal::Int(n, ty_opt)) => {
                    if let Some(ref ty) = ty_opt {
                        if !ty.is_signed_int() {
                            return Err(Diagnostic::new(
                                format!("cannot negate unsigned integer `{}` in const expression", ty.display()),
                                expr.span,
                            ));
                        }
                    }
                    let neg = n
                        .checked_neg()
                        .ok_or_else(|| Diagnostic::new("integer overflow in const expression", expr.span))?;
                    if let Some(ref ty) = ty_opt {
                        check_int_range(ty, neg, expr.span)?;
                    }
                    Ok(ConstVal::Int(neg, ty_opt))
                }
                (UnaryOp::Neg, ConstVal::Float(f, ty_opt)) => Ok(ConstVal::Float(-f, ty_opt)),
                (UnaryOp::Not, ConstVal::Bool(b)) => Ok(ConstVal::Bool(!b)),
                (_, other) => Err(Diagnostic::new(
                    format!("invalid unary operand `{}` in const expression", other.ty().display()),
                    expr.span,
                )),
            }
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let lv = eval_const_expr(lhs, defs, env, visiting, resolved)?;
            let rv = eval_const_expr(rhs, defs, env, visiting, resolved)?;
            match (op, lv, rv) {
                (
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod,
                    ConstVal::Int(a, ta),
                    ConstVal::Int(b, tb),
                ) => {
                    let ty_opt = merge_const_num_types(ta, tb, expr.span)?;
                    let val = match op {
                        BinaryOp::Add => a.checked_add(b),
                        BinaryOp::Sub => a.checked_sub(b),
                        BinaryOp::Mul => a.checked_mul(b),
                        BinaryOp::Div => {
                            if b == 0 {
                                return Err(Diagnostic::new("division by zero in const expression", expr.span));
                            }
                            a.checked_div(b)
                        }
                        BinaryOp::Mod => {
                            if b == 0 {
                                return Err(Diagnostic::new("modulo by zero in const expression", expr.span));
                            }
                            a.checked_rem(b)
                        }
                        _ => unreachable!(),
                    }
                    .ok_or_else(|| Diagnostic::new("integer overflow in const expression", expr.span))?;
                    if let Some(ref ty) = ty_opt {
                        check_int_range(ty, val, expr.span)?;
                    }
                    Ok(ConstVal::Int(val, ty_opt))
                }
                (
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div,
                    ConstVal::Float(a, ta),
                    ConstVal::Float(b, tb),
                ) => {
                    let ty_opt = merge_const_num_types(ta, tb, expr.span)?;
                    let v = match op {
                        BinaryOp::Add => a + b,
                        BinaryOp::Sub => a - b,
                        BinaryOp::Mul => a * b,
                        BinaryOp::Div => a / b,
                        _ => unreachable!(),
                    };
                    Ok(ConstVal::Float(v, ty_opt))
                }
                (BinaryOp::Concat, ConstVal::String(a), ConstVal::String(b)) => {
                    Ok(ConstVal::String(format!("{}{}", a, b)))
                }
                (
                    BinaryOp::Eq
                    | BinaryOp::NotEq
                    | BinaryOp::Lt
                    | BinaryOp::LtEq
                    | BinaryOp::Gt
                    | BinaryOp::GtEq,
                    ConstVal::Int(a, ta),
                    ConstVal::Int(b, tb),
                ) => {
                    let _ = merge_const_num_types(ta, tb, expr.span)?;
                    let res = match op {
                        BinaryOp::Eq => a == b,
                        BinaryOp::NotEq => a != b,
                        BinaryOp::Lt => a < b,
                        BinaryOp::LtEq => a <= b,
                        BinaryOp::Gt => a > b,
                        BinaryOp::GtEq => a >= b,
                        _ => unreachable!(),
                    };
                    Ok(ConstVal::Bool(res))
                }
                (
                    BinaryOp::Eq
                    | BinaryOp::NotEq
                    | BinaryOp::Lt
                    | BinaryOp::LtEq
                    | BinaryOp::Gt
                    | BinaryOp::GtEq,
                    ConstVal::Float(a, ta),
                    ConstVal::Float(b, tb),
                ) => {
                    let _ = merge_const_num_types(ta, tb, expr.span)?;
                    let res = match op {
                        BinaryOp::Eq => a == b,
                        BinaryOp::NotEq => a != b,
                        BinaryOp::Lt => a < b,
                        BinaryOp::LtEq => a <= b,
                        BinaryOp::Gt => a > b,
                        BinaryOp::GtEq => a >= b,
                        _ => unreachable!(),
                    };
                    Ok(ConstVal::Bool(res))
                }
                (BinaryOp::Eq, ConstVal::Bool(a), ConstVal::Bool(b)) => Ok(ConstVal::Bool(a == b)),
                (BinaryOp::NotEq, ConstVal::Bool(a), ConstVal::Bool(b)) => Ok(ConstVal::Bool(a != b)),
                (BinaryOp::And, ConstVal::Bool(a), ConstVal::Bool(b)) => Ok(ConstVal::Bool(a && b)),
                (BinaryOp::Or, ConstVal::Bool(a), ConstVal::Bool(b)) => Ok(ConstVal::Bool(a || b)),
                (BinaryOp::Eq, ConstVal::String(a), ConstVal::String(b)) => Ok(ConstVal::Bool(a == b)),
                (BinaryOp::NotEq, ConstVal::String(a), ConstVal::String(b)) => Ok(ConstVal::Bool(a != b)),
                (BinaryOp::Eq, ConstVal::Nil, ConstVal::Nil) => Ok(ConstVal::Bool(true)),
                (BinaryOp::NotEq, ConstVal::Nil, ConstVal::Nil) => Ok(ConstVal::Bool(false)),
                (_, l, r) => Err(Diagnostic::new(
                    format!(
                        "invalid binary operands `{}` and `{}` in const expression",
                        l.ty().display(),
                        r.ty().display()
                    ),
                    expr.span,
                )),
            }
        }
        _ => Err(Diagnostic::new(
            "expression is not a compile-time constant",
            expr.span,
        )),
    }
}
